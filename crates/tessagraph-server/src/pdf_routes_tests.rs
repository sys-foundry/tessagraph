//! Preuves des routes PDF de l'étape 6 : `GET /api/doc/{id}/diagram.pdf`
//! (folios Typst sur papier ISO, `?format=a3|a4`) et
//! `GET /api/doc/{id}/redline.pdf` (diff redline entre deux références) —
//! chaque route compose un vrai PDF (signature `%PDF`), une référence
//! invalide produit une erreur explicite.
#![allow(clippy::unwrap_used)]

use crate::{diagram_pdf_bytes, redline_pdf_bytes, search::SearchState, trace::TraceState, App};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tessagraph_core::store::Project;
use tessagraph_index::Index;
use tessagraph_typst::folio::PaperFormat;

fn corpus() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let root = std::env::temp_dir().join(format!("tessagraph-pdf-{nanos}"));
    std::fs::create_dir_all(root.join("items")).unwrap();
    std::fs::create_dir_all(root.join(".tessagraph/docs")).unwrap();
    Project::init(&root, "Test", "TST").unwrap();
    for i in 1..=7 {
        let links = if i == 3 {
            "\nlinks:\n  - rel: covers\n    to: TST-0007"
        } else {
            ""
        };
        std::fs::write(
            root.join("items").join(format!("TST-000{i}.md")),
            format!(
                "---\nid: TST-000{i}\nkind: requirement\ntitle: Objet {i}\nstatus: draft\ndoc: SRS{links}\n---\n\nCorps de l'objet {i}.\n"
            ),
        )
        .unwrap();
    }
    std::fs::write(
        root.join(".tessagraph/docs/SRS.yaml"),
        "id: SRS\ntitle: Exigences\n",
    )
    .unwrap();
    root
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
fn diagram_pdf_compose_des_folios_typst_en_a3() {
    let root = corpus();
    let app = app_for(&root);
    let bytes = diagram_pdf_bytes(&app, "SRS", PaperFormat::A3).unwrap();
    assert!(bytes.starts_with(b"%PDF"), "signature PDF absente");
    assert!(
        bytes.len() > 1_000,
        "PDF suspectement court : {} octets",
        bytes.len()
    );
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn diagram_pdf_compose_aussi_en_a4() {
    let root = corpus();
    let app = app_for(&root);
    let bytes = diagram_pdf_bytes(&app, "SRS", PaperFormat::A4).unwrap();
    assert!(bytes.starts_with(b"%PDF"), "signature PDF absente");
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn redline_pdf_worktree_contre_worktree_compose() {
    let root = corpus();
    let app = app_for(&root);
    let bytes = redline_pdf_bytes(&app, "SRS", "worktree", "worktree").unwrap();
    assert!(bytes.starts_with(b"%PDF"), "signature PDF absente");
    assert!(
        bytes.len() > 1_000,
        "PDF suspectement court : {} octets",
        bytes.len()
    );
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn redline_reference_invalide_erreur_explicite() {
    let root = corpus();
    let app = app_for(&root);
    let err = redline_pdf_bytes(&app, "SRS", "baseline-inexistante", "worktree").unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("invalide"), "message explicite attendu, eu : {msg}");
    let err_to = redline_pdf_bytes(&app, "SRS", "worktree", "baseline-inexistante").unwrap_err();
    assert!(
        err_to.to_string().contains("invalide"),
        "message explicite attendu pour `to`, eu : {err_to}"
    );
    std::fs::remove_dir_all(&root).unwrap();
}
