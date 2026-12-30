//! Tabular-ingestion proofs: a signal declared in CSV and linked to a
//! Markdown requirement must appear in petgraph (impact analysis) and in
//! tantivy (search), exactly like a `.md` item.

use crate::{search::SearchState, trace::TraceState, App};
use std::path::PathBuf;
use std::sync::Mutex;
use tessagraph_core::store::Project;
use tessagraph_index::Index;

fn corpus() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let root = std::env::temp_dir().join(format!("tessagraph-tables-srv-{nanos}"));
    std::fs::create_dir_all(root.join("items")).unwrap();
    std::fs::create_dir_all(root.join("tables")).unwrap();
    Project::init(&root, "Test", "TST").unwrap();
    std::fs::write(
        root.join("items").join("REQ-0001.md"),
        "---\nid: REQ-0001\nkind: requirement\ntitle: Emergency braking\nstatus: draft\n---\n\nThe system must brake.\n",
    )
    .unwrap();
    std::fs::write(
        root.join("tables").join("io.csv"),
        "id,kind,title,status,covers,attr.unit\nSIG-0001,signal,AVG wheel speed,approved,REQ-0001,km/h\n",
    )
    .unwrap();
    root
}

fn app_for(root: &std::path::Path) -> App {
    let project = Project::load(root).unwrap();
    // The CSV signal must be a normal model item, just like the .md.
    assert!(
        project.items.contains_key("SIG-0001"),
        "CSV signal missing from the in-memory model"
    );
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
fn signal_csv_dans_tantivy() {
    let root = corpus();
    let app = app_for(&root);
    let hits = crate::search::search_all(&app, "q=AVG").unwrap();
    assert!(
        hits.contains("SIG-0001"),
        "the CSV signal does not appear in tantivy: {hits}"
    );
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn signal_csv_dans_petgraph_impact() {
    let root = corpus();
    let app = app_for(&root);
    // The signal's impact reaches the Markdown requirement it covers.
    let impact = crate::trace::impact(&app, "id=SIG-0001").unwrap();
    assert!(
        impact.contains("REQ-0001"),
        "impact analysis does not see the CSV → .md link: {impact}"
    );
    std::fs::remove_dir_all(&root).unwrap();
}
