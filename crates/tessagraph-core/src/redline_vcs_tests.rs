//! v0.1.9 — `snapshot_from_vcs` must find the document in the revision
//! VCS qu'il vive sous `.tessagraph/docs/` (layout canonique) OU sous
//! `.almcraft/docs/` (existing projects) — never both required.

use crate::redline::snapshot_from_vcs;
use std::path::Path;
use std::process::Command;

fn git(root: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .expect("git must be available for the redline VCS tests");
    assert!(
        out.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

const DOC_YAML: &str =
    "id: SRS\ntitle: Spec logicielle\nsections:\n- id: s1\n  title: S1\n  items:\n  - REQ-0001\n";
const ITEM_MD: &str =
    "---\nid: REQ-0001\nkind: requirement\ntitle: Brake\nstatus: draft\n---\n\nThe system brakes.\n";

/// Prepares a temporary git repository whose document lives under `docs_dir`.
fn repo_with(docs_dir: &str) -> (std::path::PathBuf, String) {
    let root = std::env::temp_dir().join(format!(
        "tg-vcs-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(root.join(docs_dir)).unwrap();
    std::fs::create_dir_all(root.join("items")).unwrap();
    std::fs::write(root.join(docs_dir).join("SRS.yaml"), DOC_YAML).unwrap();
    std::fs::write(root.join("items/REQ-0001.md"), ITEM_MD).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    git(&root, &["add", "-A", "-f"]);
    git(
        &root,
        &[
            "-c",
            "user.email=t@local",
            "-c",
            "user.name=t",
            "commit",
            "-qm",
            "state",
        ],
    );
    let rev = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(&root)
        .output()
        .unwrap();
    let rev = String::from_utf8_lossy(&rev.stdout).trim().to_string();
    (root, rev)
}

#[test]
fn snapshot_vcs_trouve_le_doc_layout_canonique() {
    let (root, rev) = repo_with(".tessagraph/docs");
    let snap = snapshot_from_vcs(&root, "SRS", &rev).unwrap();
    assert_eq!(snap.doc_title, "Spec logicielle");
    assert!(snap.items.contains_key("REQ-0001"));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn snapshot_vcs_trouve_le_doc_layout_legacy() {
    let (root, rev) = repo_with(".almcraft/docs");
    let snap = snapshot_from_vcs(&root, "SRS", &rev).unwrap();
    assert_eq!(snap.doc_title, "Spec logicielle");
    assert!(snap.items.contains_key("REQ-0001"));
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn snapshot_vcs_message_explicite_si_absent_des_deux() {
    let (root, rev) = repo_with(".tessagraph/docs");
    let err = snapshot_from_vcs(&root, "NOPE", &rev).unwrap_err().to_string();
    assert!(err.contains("NOPE"), "{err}");
    assert!(
        err.contains(".tessagraph/docs") && err.contains(".almcraft/docs"),
        "{err}"
    );
    std::fs::remove_dir_all(&root).ok();
}
