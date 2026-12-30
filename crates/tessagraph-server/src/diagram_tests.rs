//! Proofs of the `GET /api/doc/{id}/diagram.svg` endpoint (TESSAGRAPH step 4,
//! Schemas view of the Dioxus UI): typed graph via `tessagraph-layout`,
//! one SVG per folio, `data-folios` attribute, remote id on the
//! cross-references.
#![allow(clippy::unwrap_used)]

use crate::{search::SearchState, trace::TraceState, App};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tessagraph_core::store::Project;
use tessagraph_index::Index;

fn corpus() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let root = std::env::temp_dir().join(format!("tessagraph-diagram-{nanos}"));
    std::fs::create_dir_all(root.join("items")).unwrap();
    std::fs::create_dir_all(root.join(".tessagraph/docs")).unwrap();
    Project::init(&root, "Test", "TST").unwrap();
    for i in 1..=7 {
        // The TST-0003 → TST-0007 chain crosses the folio boundary
        // (6 items per folio): a pair of matched cross-references.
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
fn diagram_svg_sert_le_graphe_avec_id_distant() {
    let root = corpus();
    let app = app_for(&root);
    // Folio 1: blocks TST-0001..0006, the outgoing cross-reference shows the
    // remote TST-0007 and the abbreviated relation (cov).
    let svg = crate::diagram_svg(&app, "SRS", 1).unwrap();
    assert!(svg.starts_with("<svg"), "missing SVG header");
    assert!(
        svg.contains("data-folios=\"2\""),
        "folio count missing from the SVG"
    );
    for i in 1..=6 {
        assert!(svg.contains(&format!("TST-000{i}")), "block TST-000{i} missing");
    }
    assert!(
        svg.contains("TST-0007 (cov)"),
        "remote id missing from the cross-reference"
    );
    // Folio 2: the TST-0007 block.
    let svg2 = crate::diagram_svg(&app, "SRS", 2).unwrap();
    assert!(svg2.contains("TST-0007"), "folio 2 block missing");
    assert!(svg2.contains("data-folios=\"2\""));
    // Out-of-range folio: clamped to the last.
    let svg3 = crate::diagram_svg(&app, "SRS", 9).unwrap();
    assert!(svg3.contains("TST-0007"));
    std::fs::remove_dir_all(&root).unwrap();
}

// ===== v1.18.1 — the schema HTTP route (`GET /api/doc/{id}/diagram.svg`)
// answers for an explicit folio, a non-numeric folio (default 1) and an
// unknown document (404 JSON) — response dropped in the TestRequest sink,
// no socket.
use tiny_http::{Method, TestRequest};

#[test]
fn route_diagram_svg_folio_et_document_inconnu() {
    let root = corpus();
    let app = app_for(&root);
    let get = |path: &str| {
        crate::handle_inner(
            &app,
            TestRequest::new().with_method(Method::Get).with_path(path).into(),
            None,
        )
        .expect("route must answer without error")
    };
    get("/api/doc/SRS/diagram.svg");
    get("/api/doc/SRS/diagram.svg?folio=2");
    // Non-numeric folio: falls back to folio 1 (parse failure → default).
    get("/api/doc/SRS/diagram.svg?folio=abc");
    // Unknown document: clean 404 JSON (never a panic).
    get("/api/doc/INCONNU/diagram.svg");
    std::fs::remove_dir_all(&root).unwrap();
}
