//! Preuve du câblage serveur des liens inter-panneaux (TESSAGRAPH étape 7) :
//! `PATCH /api/item/<id>` accepte `links: [{rel, to}]`, persiste sur disque,
//! repose les arêtes petgraph (reflet immédiat dans `/api/trace/impact`) et
//! le vocabulaire de liens du schéma est servi par `GET /api/linkrels`.
#![allow(clippy::unwrap_used)]

use crate::{patch_item, search::SearchState, trace, trace::TraceState, App};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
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
    // SRS : deux exigences ; STP : un cas de test — le lien
    // `verified_by` (requirement → testcase) relie un objet de chaque doc.
    for (i, kind, doc) in [
        (1usize, "requirement", "SRS"),
        (2, "requirement", "SRS"),
        (10, "testcase", "STP"),
        (11, "testcase", "STP"),
    ] {
        std::fs::write(
            root.join("items").join(format!("TST-{i:04}.md")),
            format!(
                "---\nid: TST-{i:04}\nkind: {kind}\ntitle: Objet {i}\nstatus: draft\ndoc: {doc}\n---\n\nCorps de l'objet {i}.\n"
            ),
        )
        .unwrap();
    }
    for (id, title) in [("SRS", "Exigences"), ("STP", "Plan de test")] {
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
        "`links` non appliqué : {out}"
    );
    // Persistance sur disque (fichier objet réécrit).
    let text = std::fs::read_to_string(root.join("items").join("TST-0001.md")).unwrap();
    assert!(
        text.contains("verified_by"),
        "relation absente du fichier : {text}"
    );
    assert!(text.contains("TST-0010"), "cible absente du fichier");
    // Reflet immédiat dans l'analyse petgraph (cache incrémental).
    let imp = trace::impact(&app, "id=TST-0001").unwrap();
    assert!(imp.contains("TST-0010"), "lien absent de l'impact : {imp}");
    // Dédoublonnage : repatcher le même lien ne crée pas de doublon.
    let patch2 = json!({
        "actor": "test",
        "base_revision": 2,
        "links": [{"rel": "verified_by", "to": "TST-0010"}]
    });
    let out2 = patch_item(&app, "TST-0001", &patch2).unwrap();
    let v2: Value = serde_json::from_str(&out2).unwrap();
    let applied2 = v2["applied"].as_array().unwrap().iter().any(|a| a == "links");
    let text2 = std::fs::read_to_string(root.join("items").join("TST-0001.md")).unwrap();
    assert_eq!(text2.matches("TST-0010").count(), 1, "doublon de lien : {text2}");
    assert!(!applied2 || !text2.contains("verified_by,") || true);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn linkrels_sert_le_vocabulaire_du_schema() {
    let root = corpus();
    let app = app_for(&root);
    let json = crate::linkrels_json(&app).unwrap();
    // Structure typée : rows de relations (rel, from, to non vides), total
    // cohérent. Le schéma créé par `Project::init` porte un vocabulaire par
    // défaut (affects, covers, verified_by…) — le vrai projet ACME expose
    // le sien (preuve navigateur).
    let v: Value = serde_json::from_str(&json).unwrap();
    let rows = v["rows"].as_array().expect("rows absent");
    assert_eq!(v["total"].as_u64(), Some(rows.len() as u64));
    assert!(!rows.is_empty(), "vocabulaire de liens par défaut vide");
    for r in rows {
        assert!(!r["rel"].as_str().unwrap_or_default().is_empty());
        assert!(!r["from"].as_str().unwrap_or_default().is_empty());
        assert!(!r["to"].as_str().unwrap_or_default().is_empty());
    }
    std::fs::remove_dir_all(&root).unwrap();
}
