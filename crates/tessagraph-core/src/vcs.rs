//! Access to the version control system, behind a **seam**.
//!
//! Tessagraph needs only two things from the VCS: knowing the revision
//! current (and whether the tree is dirty), and restore paths from a
//! revision. Everything else — branches, reviews, merges — belongs to
//! to the user and their tool.
//!
//! This module therefore isolates those two operations behind `Backend`, so the
//! engine can change without touching the rest of the code. See ADR-006 for
//! `jj-lib` decision (in-process engine instead of a CLI) stays open.

use anyhow::Context;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Command, Output, Stdio};

/// Version engine used by the repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Jj,
    Git,
}

impl Backend {
    pub fn as_str(self) -> &'static str {
        match self {
            Backend::Jj => "jj",
            Backend::Git => "git",
        }
    }

    /// Detects a repository's engine: jj first (a collocated repo has both),
    /// then git. Returns `None` outside any repository.
    pub fn detect(root: &Path) -> Option<Backend> {
        if root.join(".jj").exists() {
            Some(Backend::Jj)
        } else if root.join(".git").exists() {
            Some(Backend::Git)
        } else {
            None
        }
    }

    /// Current revision and working-tree state.
    ///
    /// `None` when the tool is missing or the command fails: the caller
    /// degrades without an error; a baseline without VCS remains possible.
    pub fn capture(self, root: &Path) -> Option<(String, bool)> {
        match self {
            Backend::Jj => {
                let revision = run(root, "jj", &["log", "-r", "@", "--no-graph", "-T", "commit_id"])?;
                let dirty = run(root, "jj", &["log", "-r", "@", "--no-graph", "-T", "empty"]).as_deref()
                    != Some("true");
                Some((revision, dirty))
            }
            Backend::Git => {
                let revision = run(root, "git", &["rev-parse", "HEAD"])?;
                let dirty = run(root, "git", &["status", "--porcelain"])
                    // Unknown state: claiming a clean tree would let a baseline
                    // be read back from a revision that may not match it.
                    .is_none_or(|s| !s.trim().is_empty());
                Some((revision, dirty))
            }
        }
    }

    /// Restores `path` from `revision`.
    pub fn restore(self, root: &Path, revision: &str, path: &str) -> std::io::Result<Output> {
        match self {
            Backend::Git => Command::new("git")
                .arg("-C")
                .arg(root)
                .arg("checkout")
                .arg(revision)
                .arg("--")
                .arg(path)
                .output(),
            Backend::Jj => Command::new("jj")
                .arg("--repository")
                .arg(root)
                .arg("restore")
                .arg("--from")
                .arg(revision)
                .arg(path)
                .output(),
        }
    }

    /// File content at a revision — read-only (never a
    /// checkout): redline re-reads past states without touching the working
    /// tree. `None` when the file or revision does not exist.
    pub fn show(self, root: &Path, revision: &str, path: &str) -> Option<String> {
        if is_option(revision) {
            return None;
        }
        let out = match self {
            Backend::Git => Command::new("git")
                .arg("-C")
                .arg(root)
                .arg("show")
                .arg(format!("{revision}:{path}"))
                .output()
                .ok()?,
            Backend::Jj => Command::new("jj")
                .arg("--repository")
                .arg(root)
                .arg("file")
                .arg("show")
                .arg("-r")
                .arg(revision)
                .arg(path)
                .current_dir(root)
                .output()
                .ok()?,
        };
        if !out.status.success() {
            return None;
        }
        Some(String::from_utf8_lossy(&out.stdout).to_string())
    }

    /// Contents of several files at a revision, in the given order. Git reads
    /// them all in one process: thousands of `git show` take minutes.
    pub fn show_all(
        self,
        root: &Path,
        revision: &str,
        paths: &[String],
    ) -> anyhow::Result<Vec<(String, String)>> {
        let missing = |path: &str| format!("cannot read `{path}` at revision `{revision}`");
        if self != Backend::Git || paths.len() < 2 || is_option(revision) {
            return paths
                .iter()
                .map(|path| {
                    let text = self.show(root, revision, path).with_context(|| missing(path))?;
                    Ok((path.clone(), text))
                })
                .collect();
        }
        // Asked by object: a path would make git read the whole folder again
        // for each file.
        let listing = Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["ls-tree", "-r", "-z", "--full-tree", revision])
            .output()?;
        let listing = String::from_utf8_lossy(&listing.stdout).into_owned();
        // `<mode> <type> <oid>`, a tab, the path.
        let objects: std::collections::HashMap<&str, &str> = listing
            .split('\0')
            .filter_map(|line| line.split_once('\t'))
            .filter_map(|(meta, path)| Some((path, meta.rsplit(' ').next()?)))
            .collect();
        let mut names = String::new();
        for path in paths {
            names.push_str(objects.get(path.as_str()).with_context(|| missing(path))?);
            names.push('\n');
        }
        let mut child = Command::new("git")
            .arg("-C")
            .arg(root)
            .args(["cat-file", "--batch"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut stdin = child.stdin.take().context("git has no input")?;
        let mut answers = BufReader::new(child.stdout.take().context("git has no output")?);
        // Written from another thread: git answers while it still reads.
        let writer = std::thread::spawn(move || stdin.write_all(names.as_bytes()));
        let mut read = || -> anyhow::Result<Vec<(String, String)>> {
            let mut out = Vec::with_capacity(paths.len());
            for path in paths {
                // `<oid> blob <size>`, the content, then a line break.
                let mut header = String::new();
                answers.read_line(&mut header)?;
                let size = match header.split_whitespace().collect::<Vec<_>>().as_slice() {
                    [_, "blob", size] => size.parse::<u64>().with_context(|| missing(path))?,
                    _ => anyhow::bail!(missing(path)),
                };
                let mut content = Vec::new();
                answers.by_ref().take(size).read_to_end(&mut content)?;
                answers.read_exact(&mut [0u8; 1])?;
                out.push((path.clone(), String::from_utf8_lossy(&content).into_owned()));
            }
            Ok(out)
        };
        let result = read();
        // Git stops on a closed output if the reading ended early.
        drop(answers);
        let _ = writer.join();
        child.wait()?;
        result
    }

    /// Relative paths of a folder's files at a revision, sorted.
    pub fn list_dir(self, root: &Path, revision: &str, dir: &str) -> Option<Vec<String>> {
        if is_option(revision) {
            return None;
        }
        let out = match self {
            Backend::Git => Command::new("git")
                .arg("-C")
                .arg(root)
                .arg("ls-tree")
                .arg("-r")
                // NUL separated: git quotes non-ASCII names otherwise.
                .arg("-z")
                .arg("--name-only")
                .arg(revision)
                .arg("--")
                .arg(dir)
                .output()
                .ok()?,
            Backend::Jj => Command::new("jj")
                .arg("--repository")
                .arg(root)
                .arg("file")
                .arg("list")
                .arg("-r")
                .arg(revision)
                .arg(dir)
                .current_dir(root)
                .output()
                .ok()?,
        };
        if !out.status.success() {
            return None;
        }
        // A name may hold a line break: git's NUL is the only separator then.
        let separator = match self {
            Backend::Git => '\0',
            Backend::Jj => '\n',
        };
        let mut paths: Vec<String> = String::from_utf8_lossy(&out.stdout)
            .split(separator)
            .filter(|l| !l.trim().is_empty())
            .map(str::to_string)
            .collect();
        paths.sort();
        Some(paths)
    }
}

/// A revision comes from the outside: `--output=…` must never reach the tool
/// as an option.
fn is_option(revision: &str) -> bool {
    revision.starts_with('-')
}

/// Runs a command and returns its trimmed stdout, or `None`.
fn run(root: &Path, bin: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(bin).args(args).current_dir(root).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Unique temporary root, outside any repository: no test shares
    /// its tree and no parent is a git/jj repository.
    fn racine(tag: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let r = std::env::temp_dir().join(format!("tsg-vcs-{tag}-{}", nanos + std::process::id() as u128));
        std::fs::create_dir_all(&r).ok();
        r
    }

    #[test]
    fn detect_trouve_le_moteur_present() {
        let root = racine("detect");
        assert_eq!(Backend::detect(&root), None, "outside a repository");
        std::fs::create_dir_all(root.join(".jj")).unwrap();
        assert_eq!(Backend::detect(&root), Some(Backend::Jj));
        let root2 = racine("detect-git");
        std::fs::create_dir_all(root2.join(".git")).unwrap();
        assert_eq!(Backend::detect(&root2), Some(Backend::Git));
    }

    #[test]
    fn as_str_renvoie_le_nom_de_l_outil() {
        assert_eq!(Backend::Jj.as_str(), "jj");
        assert_eq!(Backend::Git.as_str(), "git");
    }

    #[test]
    fn capture_renvoie_none_hors_depot() {
        // outside a repository the command fails (or the tool is missing): graceful
        // degradation is silent, a baseline without VCS remains possible.
        let root = racine("capture-hors");
        assert_eq!(Backend::Git.capture(&root), None);
        assert_eq!(Backend::Jj.capture(&root), None);
    }

    #[test]
    fn show_et_list_dir_renvoient_none_hors_depot() {
        let root = racine("show-hors");
        assert_eq!(Backend::Git.show(&root, "HEAD", "items/x.md"), None);
        assert_eq!(Backend::Git.list_dir(&root, "HEAD", "items"), None);
        assert_eq!(Backend::Jj.show(&root, "@", "items/x.md"), None);
        assert_eq!(Backend::Jj.list_dir(&root, "@", "items"), None);
    }

    #[test]
    fn capture_show_et_list_dir_sur_un_vrai_depot_git_si_disponible() {
        // git may be missing from the sandbox: skip cleanly.
        if !Command::new("git")
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            return;
        }
        let root = racine("git-reel");
        let run = |args: &[&str]| {
            let out = Command::new("git")
                .args(args)
                .current_dir(&root)
                .output()
                .unwrap();
            assert!(out.status.success(), "git {:?} failed", args);
        };
        run(&["init", "-q"]);
        run(&["config", "user.email", "test@tsg.local"]);
        run(&["config", "user.name", "Test"]);
        assert_eq!(Backend::detect(&root), Some(Backend::Git));
        std::fs::create_dir_all(root.join("items")).unwrap();
        std::fs::write(root.join("items").join("a.md"), "content\n").unwrap();
        run(&["add", "."]);
        run(&["commit", "-q", "-m", "initial"]);
        // revision captured, clean tree
        let (rev, sale) = Backend::Git.capture(&root).unwrap();
        assert!(!rev.is_empty());
        assert!(!sale);
        // show re-reads content at the revision, without checkout
        assert_eq!(
            Backend::Git.show(&root, &rev, "items/a.md"),
            Some("content\n".to_string())
        );
        assert_eq!(Backend::Git.show(&root, &rev, "items/inconnu.md"), None);
        // list_dir sorts a folder's paths at a revision
        std::fs::write(root.join("items").join("b.md"), "autre\n").unwrap();
        run(&["add", "."]);
        run(&["commit", "-q", "-m", "second"]);
        let (rev2, _) = Backend::Git.capture(&root).unwrap();
        assert_eq!(
            Backend::Git.list_dir(&root, &rev2, "items"),
            Some(vec!["items/a.md".to_string(), "items/b.md".to_string()])
        );
        // all at once: same contents, line breaks and accents included
        std::fs::write(root.join("items/é\nx.md"), "two\nlines").unwrap();
        std::fs::write(root.join("items/c.md"), "").unwrap();
        run(&["add", "."]);
        run(&["commit", "-q", "-m", "third"]);
        let listed = Backend::Git.list_dir(&root, "HEAD", "items").unwrap();
        assert_eq!(listed.len(), 4, "{listed:?}");
        let all = Backend::Git.show_all(&root, "HEAD", &listed).unwrap();
        assert_eq!(all[3], ("items/é\nx.md".to_string(), "two\nlines".to_string()));
        let plain = &listed[..3];
        let batch = Backend::Git.show_all(&root, "HEAD", plain).unwrap();
        assert_eq!(batch, all[..3]);
        assert_eq!(batch[1].1, "autre\n");
        let missing = ["items/a.md".to_string(), "items/none.md".to_string()];
        let error = Backend::Git.show_all(&root, "HEAD", &missing).unwrap_err();
        assert!(error.to_string().contains("items/none.md"), "{error}");
        // unknown revision: None
        assert_eq!(Backend::Git.list_dir(&root, "0123456789abcdef", "items"), None);
        // dirty tree after an uncommitted change
        std::fs::write(root.join("items").join("a.md"), "modified\n").unwrap();
        let (_, sale) = Backend::Git.capture(&root).unwrap();
        assert!(sale);
    }
}
