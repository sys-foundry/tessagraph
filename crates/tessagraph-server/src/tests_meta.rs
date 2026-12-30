//! Third coverage wave: metamodel, workflows, collections, templates,
//! baselines, comments, change feed, item creation/PATCH.
//! Direct handler calls (same principle as tests_routes) on a real
//! temporary project — no port nor network.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::{App, Index};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Mutex;
use tessagraph_core::store::Project;

fn nanos_unique() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos()
}

fn app_for(tag: &str) -> App {
    let root: PathBuf = std::env::temp_dir().join(format!("tsg-meta-{tag}-{}", nanos_unique()));
    Project::init(&root, "Test", "TST").expect("init");
    std::fs::write(
        root.join("items").join("REQ-0001.md"),
        "---\nid: REQ-0001\nkind: requirement\ntitle: Freinage\nstatus: draft\nrevision: 1\nowner: chassis\nlinks: []\n---\n\nThe system must brake.\n",
    )
    .expect("write item");
    let project = Project::load(&root).expect("load");
    App {
        root: project.root.clone(),
        index: Mutex::new(Index::open_memory(&project.root).expect("index")),
        load_lock: Mutex::new(()),
        hub: Default::default(),
        schema: Mutex::new(project.schema.clone()),
        trace: Mutex::new(crate::trace::TraceState::from_project(&project)),
        search: Mutex::new(crate::search::SearchState::from_project(&project).expect("search")),
        project_cache: std::sync::Mutex::new(Some(std::sync::Arc::new(project.clone()))),
    }
}

#[test]
fn item_create_rejette_payload_et_titre_vide() {
    let app = app_for("ic");
    assert!(crate::item_create(&app, "not json").is_err());
    // whitespace-only title: refused (the test harness cannot re-run
    // the CLI, so only the refusal path is checkable here)
    assert!(crate::item_create(&app, &json!({"title": "   "}).to_string()).is_err());
    // non-empty title: the subcommand is invoked (current_exe = the test
    // binary) and fails → explicit error, never a false success.
    assert!(crate::item_create(&app, &json!({"title": "Ok"}).to_string()).is_err());
}

#[test]
fn patch_item_applique_titre_corps_attrs_et_links() {
    let app = app_for("patch");
    let p = json!({
        "actor": "bob",
        "title": "Reinforced braking",
        "body_md": "New body.",
        "attrs": {"priority": "must"},
        "links": [{"rel": "verified_by", "to": "TST-0001"}],
    });
    let out = crate::patch_item(&app, "REQ-0001", &p).expect("patch complet");
    assert!(out.contains("\"revision\":2"), "{out}");
    let file = std::fs::read_to_string(app.root.join("items").join("REQ-0001.md")).expect("reread");
    assert!(file.contains("New body."), "{file}");
    // tabular item: lock (TableLocked), never edited via PATCH
    let err = crate::patch_item(&app, "NOPE-9999", &p).expect_err("id inconnu");
    let _ = err.to_string();
}

#[test]
fn schema_json_expose_types_counts_et_customisation() {
    let app = app_for("schema");
    let s: Value = serde_json::from_str(&crate::schema_json(&app)).expect("json schema");
    assert!(s["types"].as_array().expect("types").iter().count() > 0);
    assert!(s["counts"].is_object());
    assert_eq!(s["customised"], json!(false));
    assert!(s["file"].as_str().expect("path").contains("schema"));
}

#[test]
fn save_workflow_persiste_et_rejette_les_statuts_inconnus() {
    let app = app_for("wf");
    let ok = crate::save_workflow(&app, &json!({"default": {"draft": ["in_review"]}}).to_string())
        .expect("valid workflow");
    assert!(ok.contains("\"ok\":true"), "{ok}");
    assert!(crate::save_workflow(&app, &json!({"default": {"draft": ["zblorp"]}}).to_string()).is_err());
    // specific type then removal (null)
    let ok2 = crate::save_workflow(
        &app,
        &json!({"types": {"requirement": {"draft": ["in_review"]}}}).to_string(),
    )
    .expect("per-type workflow");
    assert!(ok2.contains("\"ok\":true"), "{ok2}");
    let ok3 = crate::save_workflow(&app, &json!({"types": {"requirement": null}}).to_string())
        .expect("workflow removal");
    assert!(ok3.contains("\"ok\":true"), "{ok3}");
}

#[test]
fn collections_creation_et_listage() {
    let app = app_for("coll");
    let out = crate::create_collection(
        &app,
        &json!({"id": "col1", "title": "Column", "ids": ["REQ-0001"]}).to_string(),
    )
    .expect("collection creation");
    assert!(out.contains("COL1"), "{out}");
    assert!(crate::create_collection(&app, &json!({"id": "  "}).to_string()).is_err());
    let liste: Value = serde_json::from_str(&crate::collections_json(&app).expect("list")).expect("json");
    let ids: Vec<&str> = liste["rows"]
        .as_array()
        .expect("rows")
        .iter()
        .filter_map(|r| r["id"].as_str())
        .collect();
    assert!(ids.contains(&"COL1"), "{ids:?}");
}

#[test]
fn bulk_status_reponses_et_cas_d_erreur() {
    let app = app_for("bulk");
    assert!(crate::bulk_status(&app, &json!({"ids": [], "status": "in_review"})).is_err());
    assert!(crate::bulk_status(&app, &json!({"ids": ["REQ-0001"]})).is_err());
    let out: Value = serde_json::from_str(
        &crate::bulk_status(&app, &json!({"ids": ["NOPE-9999"], "status": "in_review"})).expect("bulk"),
    )
    .expect("json");
    assert_eq!(out["ok"], json!(true));
    assert!(out["skipped"].as_array().expect("skipped").iter().count() > 0);
}

#[test]
fn add_comment_publie_et_rejette_les_manques() {
    let app = app_for("cmt");
    let out: Value = serde_json::from_str(
        &crate::add_comment(
            &app,
            &json!({"item": "REQ-0001", "body": "Hello", "actor": "bob"}),
        )
        .expect("comment"),
    )
    .expect("json");
    assert_eq!(out["ok"], json!(true));
    assert!(out["uid"].as_i64().expect("uid") > 0);
    assert!(crate::add_comment(&app, &json!({"body": "without item"})).is_err());
    assert!(crate::add_comment(&app, &json!({"item": "REQ-0001"})).is_err());
}

#[test]
fn changes_json_repond_un_curseur_meme_sans_evenement() {
    let app = app_for("lp");
    let out: Value = serde_json::from_str(&crate::changes_json(&app, "since=0&wait=50").expect("long poll"))
        .expect("json");
    assert!(out["cursor"].is_u64());
    assert!(out["events"].is_array());
}

#[test]
fn doctypes_et_docspec() {
    let app = app_for("dt");
    let d: Value = serde_json::from_str(&crate::doctypes_json(&app)).expect("json doctypes");
    assert!(d["types"].as_array().expect("types").iter().count() > 0);
    assert!(d["templates"].is_array());
    let spec = crate::doc_spec_json(&app, "SRS").expect("spec SRS");
    assert!(spec.contains("\"spec\""), "{spec}");
    assert!(crate::doc_spec_json(&app, "ZZZ").is_err());
}

#[test]
fn templates_lecture_ecriture_et_traversee_refusee() {
    let app = app_for("tpl");
    // write then read back
    let out = crate::write_template(&app, "path=notes.md", &json!({"content": "# Notes"}).to_string())
        .expect("template write");
    assert!(out.contains("\"ok\":true"), "{out}");
    let lu: Value =
        serde_json::from_str(&crate::read_template(&app, "path=notes.md").expect("read")).expect("json");
    assert_eq!(lu["exists"], json!(true));
    assert_eq!(lu["content"], json!("# Notes"));
    // missing: generated snippet
    let gen: Value = serde_json::from_str(&crate::read_template(&app, "path=absent.md").expect("generated"))
        .expect("json");
    assert_eq!(gen["exists"], json!(false));
    assert_eq!(gen["generated"], json!(true));
    // traversal refused on both sides
    assert!(crate::write_template(&app, "path=../evil.typ", &json!({"content": "x"}).to_string()).is_err());
    assert!(crate::read_template(&app, "path=../../etc/passwd").is_err());
}

#[test]
fn linkrels_baselines_creation_verification() {
    let app = app_for("bl");
    let rels: Value = serde_json::from_str(&crate::linkrels_json(&app).expect("linkrels")).expect("json");
    assert!(rels["rows"].is_array());
    let out = crate::create_baseline(&app, &json!({"name": "BL-1"}).to_string()).expect("baseline");
    assert!(out.contains("BL-1"), "{out}");
    assert!(crate::create_baseline(&app, &json!({"name": "  "}).to_string()).is_err());
    assert!(crate::create_baseline(&app, &json!({"name": "../../evil"}).to_string()).is_err());
    let verif: Value =
        serde_json::from_str(&crate::verify_baseline(&app, "BL-1").expect("verification")).expect("json");
    assert_eq!(verif["intact"], json!(true));
    assert!(crate::verify_baseline(&app, "INCONNUE").is_err());
    let liste: Value = serde_json::from_str(&crate::baselines_json(&app).expect("list")).expect("json");
    assert!(liste["rows"].as_array().expect("rows").iter().count() >= 1);
}
