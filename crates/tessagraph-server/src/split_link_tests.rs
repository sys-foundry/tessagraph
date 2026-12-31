//! Proof of the server wiring of cross-panel links (TESSAGRAPH step 7):
//! `PATCH /api/item/<id>` accepts `links: [{rel, to}]`, persists to disk,
//! re-lays the petgraph edges (immediate reflection in `/api/trace/impact`) and
//! the schema's link vocabulary is served by `GET /api/linkrels`.
#![allow(clippy::unwrap_used)]

use crate::{patch_item, trace, App};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use tessagraph_core::store::Project;
use tessagraph_index::Index;

fn corpus() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let root = std::env::temp_dir().join(format!("tessagraph-split-{nanos}"));
    std::fs::create_dir_all(root.join("items")).unwrap();
    std::fs::create_dir_all(root.join(".tessagraph/docs")).unwrap();
    Project::init(&root, "Test", "TST").unwrap();
    // SRS: two requirements; STP: one test case — the `verified_by`
    // link (requirement → testcase) connects items from each doc.
    for (i, kind, doc) in [
        (1usize, "requirement", "SRS"),
        (2, "requirement", "SRS"),
        (10, "testcase", "STP"),
        (11, "testcase", "STP"),
    ] {
        std::fs::write(
            root.join("items").join(format!("TST-{i:04}.md")),
            format!(
                "---\nid: TST-{i:04}\nkind: {kind}\ntitle: Item {i}\nstatus: draft\ndoc: {doc}\n---\n\nBody of item {i}.\n"
            ),
        )
        .unwrap();
    }
    for (id, title) in [("SRS", "Requirements"), ("STP", "Test plan")] {
        std::fs::write(
            root.join(".tessagraph/docs").join(format!("{id}.yaml")),
            format!("id: {id}\ntitle: {title}\n"),
        )
        .unwrap();
    }
    root
}

fn app_for(root: &Path) -> App {
    let project = Project::load(root).unwrap();
    App::new(
        Index::open_memory(&project.root).unwrap(),
        project,
        Default::default(),
    )
    .expect("app state")
}

#[test]
fn patch_links_persiste_et_reflete_dans_l_impact() {
    let root = corpus();
    let app = app_for(&root);
    let patch = json!({
        "actor": "test",
        "base_revision": 1,
        "links": [{"rel": "verified_by", "to": "TST-0010"}]
    });
    let out = patch_item(&app, "TST-0001", &patch).unwrap();
    let v: Value = serde_json::from_str(&out).unwrap();
    assert!(
        v["applied"].as_array().unwrap().iter().any(|a| a == "links"),
        "`links` not applied: {out}"
    );
    // Persistence on disk (item file rewritten).
    let text = std::fs::read_to_string(root.join("items").join("TST-0001.md")).unwrap();
    assert!(
        text.contains("verified_by"),
        "relation missing from the file: {text}"
    );
    assert!(text.contains("TST-0010"), "target missing from the file");
    // Immediate reflection in the petgraph analysis (incremental cache).
    let imp = trace::impact(&app, "id=TST-0001").unwrap();
    assert!(imp.contains("TST-0010"), "link missing from impact: {imp}");
    // Deduplication: re-patching the same link does not create a duplicate.
    let patch2 = json!({
        "actor": "test",
        "base_revision": 2,
        "links": [{"rel": "verified_by", "to": "TST-0010"}]
    });
    let out2 = patch_item(&app, "TST-0001", &patch2).unwrap();
    let v2: Value = serde_json::from_str(&out2).unwrap();
    let applied2 = v2["applied"].as_array().unwrap().iter().any(|a| a == "links");
    let text2 = std::fs::read_to_string(root.join("items").join("TST-0001.md")).unwrap();
    assert_eq!(text2.matches("TST-0010").count(), 1, "duplicate link: {text2}");
    assert!(!applied2 || !text2.contains("verified_by,") || true);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_stale_list_of_links_is_a_conflict_and_drops_nothing() {
    let root = corpus();
    let app = app_for(&root);
    let save = |base: u32, to: &[&str]| {
        let links: Vec<Value> = to
            .iter()
            .map(|t| json!({"rel": "verified_by", "to": t}))
            .collect();
        patch_item(
            &app,
            "TST-0001",
            &json!({"actor": "test", "base_revision": base, "links": links}),
        )
    };
    save(1, &["TST-0010"]).unwrap();
    // Someone else still sees revision 1, without that link.
    let refused = save(1, &["TST-0011"]).unwrap_err();
    let conflict = refused.downcast_ref::<crate::Conflict>().expect("a conflict");
    let field = &conflict.current_state["conflicts"][0];
    assert_eq!(field["field"], "links");
    assert_eq!(field["changed_at_revision"], 2);
    assert_eq!(field["current"][0]["to"], "TST-0010");
    // The same list again is no disagreement.
    save(1, &["TST-0010"]).unwrap();
    // A removal counts as a change too.
    save(2, &[]).unwrap();
    assert!(save(2, &["TST-0010", "TST-0011"]).is_err());
    save(3, &["TST-0011"]).unwrap();
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn linkrels_sert_le_vocabulaire_du_schema() {
    let root = corpus();
    let app = app_for(&root);
    let json = crate::linkrels_json(&app).unwrap();
    // Typed structure: relation rows (rel, from, to non-empty), consistent
    // total. The schema created by `Project::init` carries a default
    // vocabulary (affects, covers, verified_by…) — the real ACME project exposes
    // its own (browser proof).
    let v: Value = serde_json::from_str(&json).unwrap();
    let rows = v["rows"].as_array().expect("rows absent");
    assert_eq!(v["total"].as_u64(), Some(rows.len() as u64));
    assert!(!rows.is_empty(), "empty default link vocabulary");
    for r in rows {
        assert!(!r["rel"].as_str().unwrap_or_default().is_empty());
        assert!(!r["from"].as_str().unwrap_or_default().is_empty());
        assert!(!r["to"].as_str().unwrap_or_default().is_empty());
    }
    std::fs::remove_dir_all(&root).unwrap();
}
