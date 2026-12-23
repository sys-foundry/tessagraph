//! v0.1.7 — preuve du redline JSON (`GET /api/doc/{id}/redline`) : diff
//! révision VCS → arbre de travail cohérent (compteurs, deltas de champs,
//! segments mot-à-mot), erreur explicite si la référence est invalide.

#![allow(clippy::unwrap_used)]

use crate::{redline_json, search::SearchState, trace::TraceState, App};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use tessagraph_core::store::Project;
use tessagraph_index::Index;

fn git(root: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?} : {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn corpus() -> (PathBuf, String) {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let root = std::env::temp_dir().join(format!("tessagraph-redlinejson-{nanos}"));
    std::fs::create_dir_all(root.join("items")).unwrap();
    std::fs::create_dir_all(root.join(".tessagraph/docs")).unwrap();
    Project::init(&root, "Test", "TST").unwrap();
    std::fs::write(
        root.join(".tessagraph/docs/SRS.yaml"),
        "id: SRS\ntitle: Exigences\n",
    )
    .unwrap();
    let item = root.join("items/TST-0001.md");
    std::fs::write(
        &item,
        "---\nid: TST-0001\nkind: requirement\ntitle: Objet 1\nstatus: draft\ndoc: SRS\n---\n\nCorps initial de l'objet.\n",
    )
    .unwrap();
    git(&root, &["init"]);
    git(&root, &["add", "-A"]);
    git(
        &root,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-m",
            "init",
        ],
    );
    let rev = git(&root, &["rev-parse", "HEAD"]).trim().to_string();
    // État courant modifié : titre (delta de champ) + corps (segments).
    std::fs::write(
        &item,
        "---\nid: TST-0001\nkind: requirement\ntitle: Objet 1 rebaptisé\nstatus: draft\ndoc: SRS\n---\n\nCorps modifié de l'objet.\n",
    )
    .unwrap();
    (root, rev)
}

fn app_for(root: &Path) -> App {
    let project = Project::load(root).unwrap();
    App {
        root: project.root.clone(),
        index: Mutex::new(Index::open_memory(&project.root).unwrap()),
        load_lock: Mutex::new(()),
        hub: Default::default(),
        schema: Mutex::new(project.schema.clone()),
        trace: Mutex::new(TraceState::from_project(&project)),
        search: Mutex::new(SearchState::from_project(&project).unwrap()),
        project_cache: std::sync::Mutex::new(None),
    }
}

#[test]
fn redline_json_entre_revision_et_worktree() {
    let (root, rev) = corpus();
    let app = app_for(&root);
    let v: serde_json::Value =
        serde_json::from_str(&redline_json(&app, "SRS", &rev, "worktree").unwrap()).unwrap();
    assert_eq!(v["doc_id"], "SRS");
    assert!(v["counts"]["changed"].as_u64().unwrap() >= 1, "compteurs : {v}");
    let ch = v["changed"].as_array().unwrap();
    assert!(ch
        .iter()
        .any(|c| c["id"] == "TST-0001" && !c["fields"].as_array().unwrap().is_empty()));
    let segs = &ch[0]["segments"];
    assert!(
        segs.as_array()
            .unwrap()
            .iter()
            .any(|s| s["op"] == "insert" || s["op"] == "delete"),
        "segments mot-à-mot : {segs}"
    );
    // worktree → worktree : diff vide cohérent.
    let v2: serde_json::Value =
        serde_json::from_str(&redline_json(&app, "SRS", "worktree", "worktree").unwrap()).unwrap();
    assert_eq!(v2["counts"]["added"], 0);
    assert_eq!(v2["counts"]["removed"], 0);
    assert_eq!(v2["counts"]["changed"], 0);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn redline_json_reference_invalide_explicite() {
    let (root, _) = corpus();
    let app = app_for(&root);
    let err = redline_json(&app, "SRS", "rev-inexistante", "worktree")
        .unwrap_err()
        .to_string();
    assert!(err.contains("invalide"), "message : {err}");
    std::fs::remove_dir_all(&root).unwrap();
}
