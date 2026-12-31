//! Coverage of the `handle_inner` dispatch: every literal route
//! extracted from the code must answer without panicking (an explicit JSON
//! error at worst). Dummy `TestRequest`s — no port nor network.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::{App, Index};
use std::path::PathBuf;
use tessagraph_core::store::Project;

fn build_app(tag: &str) -> App {
    let root: PathBuf = std::env::temp_dir().join(format!(
        "tsg-disp-{tag}-{}-{}",
        std::process::id(),
        std::time::UNIX_EPOCH.elapsed().expect("clock").as_nanos()
    ));
    Project::init(&root, "Test", "TST").expect("init");
    std::fs::write(
        root.join("items").join("REQ-0001.md"),
        "---\nid: REQ-0001\nkind: requirement\ntitle: Freinage\nstatus: draft\nrevision: 1\nowner: a\ndoc: SRS\nsection: \"1\"\n---\n\nCorps.\n",
    )
    .expect("seed");
    let project = Project::load(&root).expect("load");
    App::new(
        Index::open_memory(&project.root).expect("index"),
        project,
        Default::default(),
    )
    .expect("app state")
}

#[test]
fn toutes_les_routes_litterales_repondent_sans_panic() {
    let app = build_app("disp");
    let routes = [
        "/api/aggrid.js",
        "/api/approvals",
        "/api/baselines",
        "/api/bootstrap",
        "/api/bulk",
        "/api/changes",
        "/api/collections",
        "/api/comments",
        "/api/comments/resolve",
        "/api/doctree",
        "/api/doctypes",
        // "/api/events" excluded: blocking long-poll (waits for an event, lib.rs:2878), covered by the dedicated tests; the literal sweep would hang there
        "/api/export/preview",
        "/api/history",
        "/api/history/diff",
        "/api/import/xlsx",
        "/api/item",
        "/api/items",
        "/api/linkrels",
        "/api/presentation",
        "/api/projects",
        "/api/review",
        "/api/review/dossier",
        "/api/review/dossier.pdf",
        "/api/schema",
        "/api/search",
        "/api/suspects",
        "/api/template",
        "/api/trace/analysis",
        "/api/trace/impact",
        "/api/trash",
        "/api/trash/restore",
        "/api/uidmap",
        "/api/workflow",
    ];
    for chemin in routes {
        let req = tiny_http::TestRequest::new()
            .with_method(tiny_http::Method::Get)
            .with_path(chemin)
            .into();
        // We only require no panic (test name and doc): an explicit JSON
        // error — missing parameter, invalid body — is an acceptable
        // result for a parameterless dummy request.
        let _ = crate::handle_inner(&app, req, None);
    }
}

#[test]
fn a_damaged_key_is_an_error_not_an_unsigned_dossier() {
    let app = build_app("key");
    let project = crate::cached_project(&app).unwrap();
    let signed: serde_json::Value = serde_json::from_str(&crate::dossier_json(&app).unwrap()).unwrap();
    assert!(signed["seal"].is_string());
    std::fs::write(tessagraph_core::seal::key_path(&project.root), "damaged").unwrap();
    let error = format!("{:#}", crate::dossier_json(&app).unwrap_err());
    assert!(error.contains("unusable key"), "{error}");
}
