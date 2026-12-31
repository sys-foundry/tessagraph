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
    App::new(
        Index::open_memory(&project.root).expect("index"),
        project,
        Default::default(),
    )
    .expect("app state")
}

#[test]
fn item_create_rejette_payload_et_titre_vide() {
    let app = app_for("ic");
    assert!(crate::item_create(&app, "not json").is_err());
    assert!(crate::item_create(&app, &json!({"title": "   "}).to_string()).is_err());
    // An attribute alone does not make an item, a title does.
    assert!(crate::item_create(&app, &json!({"attrs": {"priority": "must"}}).to_string()).is_err());
    assert!(crate::item_create(&app, &json!({"title": "Ok"}).to_string()).is_ok());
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

#[test]
fn settings_change_the_name_and_the_colour_and_nothing_else() {
    let app = app_for("settings");
    let path = Project::config_path(&app.root);
    let before = format!(
        "# Kept\n{}\nunknown_setting: 1\n",
        std::fs::read_to_string(&path).unwrap()
    );
    std::fs::write(&path, &before).unwrap();
    let read = |app: &App| -> Value { serde_json::from_str(&crate::settings_json(app).unwrap()).unwrap() };
    assert_eq!(read(&app)["accent"], "blue");
    crate::save_settings(&app, &json!({"name": "Braking", "accent": "plum"}).to_string()).unwrap();
    crate::invalidate_project(&app);
    let now = read(&app);
    assert_eq!(
        (now["name"].as_str(), now["accent"].as_str()),
        (Some("Braking"), Some("plum"))
    );
    let after = std::fs::read_to_string(&path).unwrap();
    assert!(
        after.contains("# Kept") && after.contains("unknown_setting: 1"),
        "{after}"
    );
    for bad in [
        json!({"name": " "}),
        json!({"name": "a\nb"}),
        json!({"accent": "red;}"}),
        json!({"accent": 3}),
    ] {
        assert!(crate::save_settings(&app, &bad.to_string()).is_err(), "{bad}");
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), after);
}

#[test]
fn the_types_added_by_a_project_can_be_created() {
    let app = app_for("types");
    let mut schema: Value = serde_json::from_str(&crate::schema_json(&app)).unwrap();
    schema["types"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "need", "label": "Need", "prefix": "BES"}));
    crate::save_schema(&app, &schema.to_string()).unwrap();
    crate::invalidate_project(&app);
    let boot: Value = serde_json::from_str(&crate::bootstrap(&app).unwrap()).unwrap();
    let kinds = boot["kinds"].as_array().unwrap();
    assert!(
        kinds.iter().any(|k| k["kind"] == "need" && k["prefix"] == "BES"),
        "{kinds:?}"
    );
    let config = Project::load(&app.root).unwrap().config;
    assert_eq!(config.prefix(tessagraph_core::model::Kind::new("need")), "BES");
}

fn edited_schema(app: &App, edit: impl FnOnce(&mut Value)) -> anyhow::Result<String> {
    let mut schema: Value = serde_json::from_str(&crate::schema_json(app)).unwrap();
    edit(&mut schema);
    let saved = crate::save_schema(app, &schema.to_string());
    crate::invalidate_project(app);
    saved
}

#[test]
fn saving_the_types_leaves_the_prefixes_nobody_changed() {
    let app = app_for("prefix");
    edited_schema(&app, |_| ()).unwrap();
    let path = Project::config_path(&app.root);
    let config = std::fs::read_to_string(&path).unwrap();
    let by_hand = config.replace("requirement: REQ", "requirement: SYS");
    assert_ne!(config, by_hand);
    std::fs::write(&path, &by_hand).unwrap();
    crate::invalidate_project(&app);
    edited_schema(&app, |s| s["branding"]["footer"] = json!("Internal")).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), by_hand);
}

#[test]
fn a_prefix_never_leads_out_of_the_project() {
    let app = app_for("escape");
    let path = Project::config_path(&app.root);
    let before = std::fs::read_to_string(&path).unwrap();
    for bad in ["/tmp/out", "../out", "a/b", "a\\b", ".hidden", "A B", "A\nB"] {
        let saved = edited_schema(&app, |s| s["types"][0]["prefix"] = json!(bad));
        assert!(saved.is_err(), "{bad:?}");
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    edited_schema(&app, |s| s["types"][0]["prefix"] = json!("SYS-É_1.a")).unwrap();
}

#[test]
fn the_icon_of_a_type_is_a_name() {
    let app = app_for("icon");
    for bad in ["../secret", "a/b", "Car", "a b", "<svg>"] {
        let saved = edited_schema(&app, |s| s["types"][0]["icon"] = json!(bad));
        assert!(saved.is_err(), "{bad:?}");
    }
    // Unknown here, and kept: another version may draw it.
    edited_schema(&app, |s| s["types"][0]["icon"] = json!("not-drawn-yet")).unwrap();
    let boot: Value = serde_json::from_str(&crate::bootstrap(&app).unwrap()).unwrap();
    assert_eq!(boot["kinds"][0]["icon"], "not-drawn-yet");
    let file = std::fs::read_to_string(app.root.join(".tessagraph/schema.yaml")).unwrap();
    assert!(file.contains("icon: not-drawn-yet"), "{file}");
}

#[test]
fn a_relation_added_to_the_types_can_be_chosen() {
    let app = app_for("rels");
    let rows = |app: &App| -> Vec<Value> {
        let v: Value = serde_json::from_str(&crate::linkrels_json(app).unwrap()).unwrap();
        v["rows"].as_array().unwrap().clone()
    };
    let before = rows(&app);
    edited_schema(&app, |s| {
        let links = s["links"].as_array_mut().unwrap();
        links.push(json!({"id": "refined_by", "label": "Refined by", "from": ["requirement", "arch"], "to": ["testcase"]}));
        links.push(json!({"id": "see", "label": "See", "from": ["risk"], "to": []}));
    })
    .unwrap();
    let after = rows(&app);
    assert_eq!(after.len(), before.len() + 3);
    for row in [
        json!({"rel": "refined_by", "label": "Refined by", "from": "requirement", "to": "testcase"}),
        json!({"rel": "refined_by", "label": "Refined by", "from": "arch", "to": "testcase"}),
        json!({"rel": "see", "label": "See", "from": "risk", "to": ""}),
    ] {
        assert!(after.contains(&row), "{row} in {after:?}");
    }
}

#[test]
fn a_relation_seen_in_the_files_is_declared_only_when_it_is_changed() {
    let app = app_for("observed");
    let item = std::fs::read_dir(app.root.join("items"))
        .unwrap()
        .map(|f| f.unwrap().path())
        .find(|p| p.extension().is_some_and(|e| e == "md"))
        .unwrap();
    let text = std::fs::read_to_string(&item).unwrap();
    let text = text.replacen("links: []", "links:\n- rel: whispers_to\n  to: NOBODY-1", 1);
    assert!(text.contains("whispers_to"));
    std::fs::write(&item, text).unwrap();
    crate::state::look(&app).unwrap();
    let declared = || {
        let project = Project::load(&app.root).unwrap();
        assert!(project.schema.link("whispers_to").is_some());
        !project.schema.adopted.contains("whispers_to")
    };
    let mut schema: Value = serde_json::from_str(&crate::schema_json(&app)).unwrap();
    assert!(schema["links"].to_string().contains("whispers_to"));
    schema["branding"]["footer"] = json!("Internal");
    crate::save_schema(&app, &schema.to_string()).unwrap();
    assert!(!declared(), "a new footer declares no relation");
    for link in schema["links"].as_array_mut().unwrap() {
        if link["id"] == "whispers_to" {
            link["label"] = json!("Tells quietly");
        }
    }
    crate::save_schema(&app, &schema.to_string()).unwrap();
    assert!(declared());
}
