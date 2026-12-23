//! v0.1.0 — dette tabulaire close : un objet issu de `tables/*.csv` répond
//! 409 (`TableLocked`) à tout PATCH, avec un message explicite, et l'API
//! expose la provenance (`readonly: true`). Aucun fichier du projet ne bouge.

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
        "---\nid: TST-0001\nkind: requirement\ntitle: Exigence\nstatus: draft\ndoc: SRS\n---\n\nCorps.\n",
    )?;
    std::fs::write(
        root.join("tables").join("io.csv"),
        "id,kind,title,status,doc\nIO-0001,signal,Signal E/S 1,draft,IOM\n",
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
    assert!(
        outcome.is_err(),
        "un PATCH sur un objet tabulaire doit échouer proprement"
    );
    let Some(err) = outcome.err() else {
        return Ok(());
    };
    let locked = err.downcast_ref::<crate::TableLocked>();
    assert!(locked.is_some(), "erreur TableLocked attendue, obtenu : {err}");
    if let Some(t) = locked {
        assert!(
            t.to_string().contains("table CSV/TOML"),
            "message explicite attendu, obtenu : {t}"
        );
    }
    // Le disque n'a pas bougé : le CSV source reste intact.
    let csv = std::fs::read_to_string(root.join("tables").join("io.csv"))?;
    assert!(
        csv.starts_with("id,kind,title"),
        "le CSV source doit rester intact : {csv}"
    );
    Ok(())
}

#[test]
fn objet_md_reste_editable_et_tabulaire_expose_readonly() -> anyhow::Result<()> {
    let root = corpus()?;
    let app = app_for(&root)?;
    // L'objet tabulaire expose sa provenance…
    let body = item_json(&app, "IO-0001", true)?;
    assert!(body.contains("\"readonly\":true"), "réponse : {body}");
    // …l'objet Markdown classique reste éditable (readonly absent/faux).
    let md = item_json(&app, "TST-0001", true)?;
    assert!(
        md.contains("\"readonly\":false"),
        "un objet .md ne doit pas être verrouillé : {md}"
    );
    // Et son PATCH passe toujours (statut appliqué, pas de 409).
    let patch = patch_item(
        &app,
        "TST-0001",
        &json!({"actor": "test", "title": "Nouveau titre"}),
    );
    assert!(patch.is_ok(), "PATCH .md doit rester possible : {patch:?}");
    Ok(())
}
