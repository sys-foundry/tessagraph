//! The VCS seam, exercised against a **real** git repository.
//!
//! These tests define the contract any future engine must honor
//! (including a potential in-process `jj-lib` backend, see ADR-006).

// Test crates: unwrap/expect/panic are normal mechanisms there — debt
// documented in (archived internal migration notes).
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::process::Command;
use tessagraph_core::vcs::Backend;

fn git(dir: &Path, args: &[&str]) -> bool {
    Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(tag: &str) -> Option<Repo> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("tessagraph-vcs-{tag}-{nanos}"));
        std::fs::create_dir_all(&dir).ok()?;
        if !git(&dir, &["init", "-q"]) {
            return None; // git missing: the test skips itself rather than failing wrongly
        }
        git(&dir, &["config", "user.email", "test@example.invalid"]);
        git(&dir, &["config", "user.name", "Test"]);
        Some(Repo { dir })
    }

    fn write(&self, name: &str, body: &str) {
        std::fs::write(self.dir.join(name), body).expect("cannot write the test file");
    }

    fn commit(&self, msg: &str) {
        assert!(git(&self.dir, &["add", "-A"]), "git add failed");
        assert!(git(&self.dir, &["commit", "-q", "-m", msg]), "git commit failed");
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn detecte_le_moteur_et_ignore_un_repertoire_ordinaire() {
    let Some(repo) = Repo::new("detect") else {
        eprintln!("git missing: test skipped");
        return;
    };
    assert_eq!(Backend::detect(&repo.dir), Some(Backend::Git));

    let plain = std::env::temp_dir().join("tessagraph-vcs-plain");
    std::fs::create_dir_all(&plain).expect("cannot create the directory");
    assert_eq!(
        Backend::detect(&plain),
        None,
        "outside a repository, no engine must be detected"
    );
    let _ = std::fs::remove_dir_all(&plain);
}

#[test]
fn capture_la_revision_et_detecte_un_arbre_sale() {
    let Some(repo) = Repo::new("capture") else {
        eprintln!("git missing: test skipped");
        return;
    };
    repo.write("a.md", "version 1\n");
    repo.commit("premier");

    let (rev1, dirty1) = Backend::Git.capture(&repo.dir).expect("capture should succeed");
    assert_eq!(rev1.len(), 40, "a git commit id is 40 hex chars: {rev1}");
    assert!(
        rev1.chars().all(|c| c.is_ascii_hexdigit()),
        "non-hexadecimal identifier: {rev1}"
    );
    assert!(!dirty1, "a committed tree is not dirty");

    // Uncommitted change -> dirty, same revision.
    repo.write("a.md", "version 2 non commitee\n");
    let (rev2, dirty2) = Backend::Git
        .capture(&repo.dir)
        .expect("capture should still succeed");
    assert_eq!(rev1, rev2, "modifying a file does not change the revision");
    assert!(dirty2, "an uncommitted change must be reported as dirty");
}

#[test]
fn restaure_un_fichier_depuis_une_revision() {
    let Some(repo) = Repo::new("restore") else {
        eprintln!("git missing: test skipped");
        return;
    };
    repo.write("a.md", "initial content\n");
    repo.commit("initial");
    let (rev, _) = Backend::Git.capture(&repo.dir).expect("capture should succeed");

    repo.write("a.md", "modified content\n");
    repo.commit("modification");
    assert_eq!(
        std::fs::read_to_string(repo.dir.join("a.md")).unwrap(),
        "modified content\n"
    );

    let out = Backend::Git
        .restore(&repo.dir, &rev, "a.md")
        .expect("restore should run");
    assert!(
        out.status.success(),
        "restore failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(repo.dir.join("a.md")).unwrap(),
        "initial content\n",
        "the file must return to the revision's state"
    );
}
