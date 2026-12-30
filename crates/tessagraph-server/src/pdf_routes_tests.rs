//! Proofs of the step-6 PDF routes: `GET /api/doc/{id}/diagram.pdf`
//! (Typst folios on ISO paper, `?format=a3|a4`) and
//! `GET /api/doc/{id}/redline.pdf` (redline diff between two references) —
//! each route composes a real PDF (`%PDF` signature), an invalid
//! reference produces an explicit error.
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
                "---\nid: TST-000{i}\nkind: requirement\ntitle: Item {i}\nstatus: draft\ndoc: SRS{links}\n---\n\nBody of item {i}.\n"
            ),
        )
        .unwrap();
    }
    std::fs::write(
        root.join(".tessagraph/docs/SRS.yaml"),
        "id: SRS\ntitle: Requirements\n",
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
    assert!(bytes.starts_with(b"%PDF"), "missing PDF signature");
    assert!(
        bytes.len() > 1_000,
        "suspiciously short PDF: {} bytes",
        bytes.len()
    );
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn diagram_pdf_compose_aussi_en_a4() {
    let root = corpus();
    let app = app_for(&root);
    let bytes = diagram_pdf_bytes(&app, "SRS", PaperFormat::A4).unwrap();
    assert!(bytes.starts_with(b"%PDF"), "missing PDF signature");
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn redline_pdf_worktree_contre_worktree_compose() {
    let root = corpus();
    let app = app_for(&root);
    let bytes = redline_pdf_bytes(&app, "SRS", "worktree", "worktree").unwrap();
    assert!(bytes.starts_with(b"%PDF"), "missing PDF signature");
    assert!(
        bytes.len() > 1_000,
        "suspiciously short PDF: {} bytes",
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
    assert!(msg.contains("invalid"), "explicit message expected, got: {msg}");
    let err_to = redline_pdf_bytes(&app, "SRS", "worktree", "baseline-inexistante").unwrap_err();
    assert!(
        err_to.to_string().contains("invalid"),
        "explicit message expected for `to`, got: {err_to}"
    );
    std::fs::remove_dir_all(&root).unwrap();
}

// ===== v1.18.1 — HTTP-level export routes (`handle_inner` + TestRequest,
// response dropped in the sink — no socket): export.xlsx, export.pdf
// (EFFECT: file composed under build/), diagram.pdf (?format=a3|a4, invalid
// format → 400) and redline.pdf (invalid reference → explicit 400 JSON).
use tiny_http::{Method, TestRequest};

fn route(app: &App, req: tiny_http::Request) {
    crate::handle_inner(app, req, None).expect("route must answer without error");
}

#[test]
fn route_export_xlsx_repond_pour_un_document_connu() {
    let root = corpus();
    let app = app_for(&root);
    // Excel export of a known document: the route answers (.xlsx bytes in
    // the sink, no temporary file on disk).
    route(
        &app,
        TestRequest::new()
            .with_method(Method::Get)
            .with_path("/api/doc/SRS/export.xlsx")
            .into(),
    );
    // Unknown document: contextual error (=> 400 server-side), never a panic.
    let res = crate::handle_inner(
        &app,
        TestRequest::new()
            .with_method(Method::Get)
            .with_path("/api/doc/INCONNU/export.xlsx")
            .into(),
        None,
    );
    assert!(res.is_err(), "export.xlsx of an unknown document must fail");
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn route_export_pdf_compose_le_fichier_sous_build() {
    let root = corpus();
    let app = app_for(&root);
    route(
        &app,
        TestRequest::new()
            .with_method(Method::Get)
            .with_path("/api/doc/SRS/export.pdf")
            .into(),
    );
    // Observable EFFECT: at least one signed PDF under the build directory.
    let build = tessagraph_core::store::config_dir(&root).join("build");
    let mut pdfs: Vec<PathBuf> = Vec::new();
    fn pdfs_sous(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                pdfs_sous(&p, out);
            } else if p.extension().map(|x| x == "pdf").unwrap_or(false) {
                out.push(p);
            }
        }
    }
    pdfs_sous(&build, &mut pdfs);
    assert!(!pdfs.is_empty(), "no PDF composed under {}", build.display());
    let bytes = std::fs::read(&pdfs[0]).unwrap();
    assert!(
        bytes.starts_with(b"%PDF"),
        "missing PDF signature in {:?}",
        pdfs[0]
    );
    // Unknown document: clean failure (never a panic).
    let res = crate::handle_inner(
        &app,
        TestRequest::new()
            .with_method(Method::Get)
            .with_path("/api/doc/INCONNU/export.pdf")
            .into(),
        None,
    );
    assert!(res.is_err(), "export.pdf of an unknown document must fail");
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn route_diagram_pdf_format_a4_et_format_invalide() {
    let root = corpus();
    let app = app_for(&root);
    // Explicit A4: the route composes and answers (PDF bytes in the sink).
    route(
        &app,
        TestRequest::new()
            .with_method(Method::Get)
            .with_path("/api/doc/SRS/diagram.pdf?format=a4")
            .into(),
    );
    // Unknown format → clean 400 JSON (parameter validation branch).
    route(
        &app,
        TestRequest::new()
            .with_method(Method::Get)
            .with_path("/api/doc/SRS/diagram.pdf?format=lettre")
            .into(),
    );
    // Unknown document → 404 JSON (diagram_pdf_bytes in error).
    route(
        &app,
        TestRequest::new()
            .with_method(Method::Get)
            .with_path("/api/doc/INCONNU/diagram.pdf")
            .into(),
    );
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn route_redline_pdf_ok_et_reference_invalide() {
    let root = corpus();
    let app = app_for(&root);
    // Redline worktree → worktree: the route composes and answers.
    route(
        &app,
        TestRequest::new()
            .with_method(Method::Get)
            .with_path("/api/doc/SRS/redline.pdf?from=worktree&to=worktree")
            .into(),
    );
    // Invalid reference → explicit 400 JSON (never a panic nor an empty PDF).
    route(
        &app,
        TestRequest::new()
            .with_method(Method::Get)
            .with_path("/api/doc/SRS/redline.pdf?from=baseline-inexistante&to=worktree")
            .into(),
    );
    std::fs::remove_dir_all(&root).unwrap();
}
