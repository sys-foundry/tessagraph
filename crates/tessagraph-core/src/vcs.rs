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

use std::path::Path;
use std::process::{Command, Output};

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
        let mut paths: Vec<String> = String::from_utf8_lossy(&out.stdout)
            .split(['\0', '\n'])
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
        // unknown revision: None
        assert_eq!(Backend::Git.list_dir(&root, "0123456789abcdef", "items"), None);
        // dirty tree after an uncommitted change
        std::fs::write(root.join("items").join("a.md"), "modified\n").unwrap();
        let (_, sale) = Backend::Git.capture(&root).unwrap();
        assert!(sale);
    }
}
