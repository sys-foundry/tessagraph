//! Le point de couture VCS, exercé sur un **vrai** dépôt git.
//!
//! Ces tests définissent le contrat que devra respecter tout moteur futur
//! (dont un éventuel backend `jj-lib` en processus, cf. ADR-006).

// Crates de tests : unwrap/expect/panic y sont des mécanismes normaux — dette
// ANSSI documentée dans MIGRATION_TESSAGRAPH.md.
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
            return None; // git absent : le test s'ignore plutôt que d'échouer à tort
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
        eprintln!("git absent : test ignoré");
        return;
    };
    assert_eq!(Backend::detect(&repo.dir), Some(Backend::Git));

    let plain = std::env::temp_dir().join("tessagraph-vcs-plain");
    std::fs::create_dir_all(&plain).expect("cannot create the directory");
    assert_eq!(
        Backend::detect(&plain),
        None,
        "hors dépôt, aucun moteur ne doit être détecté"
    );
    let _ = std::fs::remove_dir_all(&plain);
}

#[test]
fn capture_la_revision_et_detecte_un_arbre_sale() {
    let Some(repo) = Repo::new("capture") else {
        eprintln!("git absent : test ignoré");
        return;
    };
    repo.write("a.md", "version 1\n");
    repo.commit("premier");

    let (rev1, dirty1) = Backend::Git.capture(&repo.dir).expect("capture should succeed");
    assert_eq!(
        rev1.len(),
        40,
        "un identifiant de commit git fait 40 caracteres hexa : {rev1}"
    );
    assert!(
        rev1.chars().all(|c| c.is_ascii_hexdigit()),
        "identifiant non hexadécimal : {rev1}"
    );
    assert!(!dirty1, "un arbre vien commité n'est pas sale");

    // Modification non commitée -> sale, même révision.
    repo.write("a.md", "version 2 non commitee\n");
    let (rev2, dirty2) = Backend::Git
        .capture(&repo.dir)
        .expect("capture should still succeed");
    assert_eq!(rev1, rev2, "modifier un fichier ne change pas la révision");
    assert!(
        dirty2,
        "une modification non commitée doit être signalée comme sale"
    );
}

#[test]
fn restaure_un_fichier_depuis_une_revision() {
    let Some(repo) = Repo::new("restore") else {
        eprintln!("git absent : test ignoré");
        return;
    };
    repo.write("a.md", "contenu initial\n");
    repo.commit("initial");
    let (rev, _) = Backend::Git.capture(&repo.dir).expect("capture should succeed");

    repo.write("a.md", "contenu modifie\n");
    repo.commit("modification");
    assert_eq!(
        std::fs::read_to_string(repo.dir.join("a.md")).unwrap(),
        "contenu modifie\n"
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
        "contenu initial\n",
        "le fichier doit revenir à l'état de la révision"
    );
}
