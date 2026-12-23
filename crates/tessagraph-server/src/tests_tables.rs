//! Preuves d'ingestion tabulaire : un signal déclaré en CSV et lié à une
//! exigence Markdown doit apparaître dans petgraph (analyse d'impact) et dans
//! tantivy (recherche), exactement comme un objet `.md`.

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
        "---\nid: REQ-0001\nkind: requirement\ntitle: Freinage d'urgence\nstatus: draft\n---\n\nLe système doit freiner.\n",
    )
    .unwrap();
    std::fs::write(
        root.join("tables").join("io.csv"),
        "id,kind,title,status,covers,attr.unit\nSIG-0001,signal,Vitesse roue AVG,approved,REQ-0001,km/h\n",
    )
    .unwrap();
    root
}

fn app_for(root: &std::path::Path) -> App {
    let project = Project::load(root).unwrap();
    // Le signal CSV doit être un objet modèle normal, au même titre que le .md.
    assert!(
        project.items.contains_key("SIG-0001"),
        "signal CSV absent du modèle en mémoire"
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
    let hits = crate::search::search_all(&app, "q=Vitesse").unwrap();
    assert!(
        hits.contains("SIG-0001"),
        "le signal CSV n'apparaît pas dans tantivy : {hits}"
    );
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn signal_csv_dans_petgraph_impact() {
    let root = corpus();
    let app = app_for(&root);
    // L'impact du signal atteint l'exigence Markdown qu'il couvre.
    let impact = crate::trace::impact(&app, "id=SIG-0001").unwrap();
    assert!(
        impact.contains("REQ-0001"),
        "l'analyse d'impact ne voit pas le lien CSV → .md : {impact}"
    );
    std::fs::remove_dir_all(&root).unwrap();
}
