//! v0.1.0 — tabular debt closed: an item coming from `tables/*.csv` answers
//! 409 (`TableLocked`) to any PATCH, with an explicit message, and the API
//! exposes the provenance (`readonly: true`). No project file moves.

use crate::{item_json, patch_item, search::SearchState, trace::TraceState, App};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tessagraph_core::store::Project;
use tessagraph_index::Index;

fn corpus() -> anyhow::Result<PathBuf> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let root = std::env::temp_dir().join(format!("tessagraph-t409-{nanos}"));
    std::fs::create_dir_all(root.join("items"))?;
    std::fs::create_dir_all(root.join("tables"))?;
    Project::init(&root, "Test", "TST")?;
    std::fs::write(
        root.join("items").join("TST-0001.md"),
        "---\nid: TST-0001\nkind: requirement\ntitle: Requirement\nstatus: draft\ndoc: SRS\n---\n\nBody.\n",
    )?;
    std::fs::write(
        root.join("tables").join("io.csv"),
        "id,kind,title,status,doc\nIO-0001,signal,I/O signal 1,draft,IOM\n",
    )?;
    Ok(root)
}

fn app_for(root: &Path) -> anyhow::Result<App> {
    let project = Project::load(root)?;
    let mut index = Index::open_memory(&project.root)?;
    index.sync()?;
    Ok(App {
        root: project.root.clone(),
        index: Mutex::new(index),
        load_lock: Mutex::new(()),
        hub: Default::default(),
        schema: Mutex::new(project.schema.clone()),
        trace: Mutex::new(TraceState::from_project(&project)),
        search: Mutex::new(SearchState::from_project(&project)?),
        project_cache: std::sync::Mutex::new(None),
    })
}

#[test]
fn patch_sur_objet_tabulaire_repond_409() -> anyhow::Result<()> {
    let root = corpus()?;
    let app = app_for(&root)?;
    let outcome = patch_item(&app, "IO-0001", &json!({"actor": "test", "title": "X"}));
    assert!(outcome.is_err(), "a PATCH on a table item must fail cleanly");
    let Some(err) = outcome.err() else {
        return Ok(());
    };
    let locked = err.downcast_ref::<crate::TableLocked>();
    assert!(locked.is_some(), "TableLocked error expected, got: {err}");
    if let Some(t) = locked {
        assert!(
            t.to_string().contains("CSV/TOML table"),
            "explicit message expected, got: {t}"
        );
    }
    // The disk did not move: the source CSV stays intact.
    let csv = std::fs::read_to_string(root.join("tables").join("io.csv"))?;
    assert!(
        csv.starts_with("id,kind,title"),
        "the source CSV must stay intact: {csv}"
    );
    Ok(())
}

#[test]
fn objet_md_reste_editable_et_tabulaire_expose_readonly() -> anyhow::Result<()> {
    let root = corpus()?;
    let app = app_for(&root)?;
    // The table item exposes its provenance…
    let body = item_json(&app, "IO-0001", true)?;
    assert!(body.contains("\"readonly\":true"), "response: {body}");
    // …the plain Markdown item stays editable (readonly absent/false).
    let md = item_json(&app, "TST-0001", true)?;
    assert!(
        md.contains("\"readonly\":false"),
        "a .md item must not be locked: {md}"
    );
    // And its PATCH still goes through (status applied, no 409).
    let patch = patch_item(&app, "TST-0001", &json!({"actor": "test", "title": "New title"}));
    assert!(patch.is_ok(), "PATCH .md must stay possible: {patch:?}");
    Ok(())
}
