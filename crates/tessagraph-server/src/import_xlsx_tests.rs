//! v0.1.1 — preuves de l'import Excel (`POST /api/import/xlsx`) : un
//! classeur valide devient `tables/<nom>.csv` réingéré (visible dans les
//! objets du projet ET dans l'index tantivy reconstruit) ; un nom hostile
//! (`../evil`) ou un fichier non-ZIP répond une erreur propre et n'écrit
//! RIEN sur le disque. Le cœur est testé directement (`import_xlsx_core`,
//! même validation que la route) — la coquille HTTP ne fait que lire le
//! corps borné et sérialiser les erreurs.

use crate::{import_xlsx_core, search::SearchState, trace::TraceState, validate_table_name, App};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tessagraph_core::store::Project;
use tessagraph_index::{Index, Query};

fn corpus() -> anyhow::Result<PathBuf> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let root = std::env::temp_dir().join(format!("tessagraph-ixlsx-{nanos}"));
    std::fs::create_dir_all(root.join("items"))?;
    std::fs::create_dir_all(root.join("tables"))?;
    Project::init(&root, "Test", "TST")?;
    std::fs::write(
        root.join("items").join("TST-0001.md"),
        "---\nid: TST-0001\nkind: requirement\ntitle: Exigence\nstatus: draft\ndoc: SRS\n---\n\nCorps.\n",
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

fn classeur_valide() -> anyhow::Result<Vec<u8>> {
    let rows = vec![tessagraph_core::xlsx::XlsxRow {
        id: "IMP-0001".into(),
        uid: "IMP-0001".into(),
        kind: "requirement".into(),
        title: "Objet importé éàü".into(),
        status: "draft".into(),
        revision: 1,
        owner: "qa".into(),
        section: "1. Portée".into(),
        context: String::new(),
        body: "Corps importé.\n\nRationale: test.".into(),
        links: Vec::new(),
        attrs: BTreeMap::new(),
    }];
    tessagraph_core::xlsx::export_rows(&rows, "Test")
}

#[test]
fn import_valide_ecrit_csv_et_reingere() -> anyhow::Result<()> {
    let root = corpus()?;
    let app = app_for(&root)?;
    let bytes = classeur_valide()?;
    let n = import_xlsx_core(&app, "imported", &bytes)?;
    assert_eq!(n, 1, "une ligne du classeur doit être importée");
    // Le CSV est sur disque, dans tables/, aux côtés du corpus existant.
    let csv = root.join("tables").join("imported.csv");
    assert!(csv.is_file(), "tables/imported.csv doit exister après import");
    // Les objets sont visibles dans une relecture complète du projet.
    let project = Project::load(&root)?;
    assert!(
        project.items.contains_key("IMP-0001"),
        "l'objet importé doit être ingéré par Project::load"
    );
    // Et dans l'index tantivy reconstruit par l'import (état serveur à jour).
    let guard = app.index.lock().unwrap_or_else(|e| e.into_inner());
    let rows = guard.query(&Query {
        limit: 2000,
        ..Default::default()
    })?;
    assert!(
        rows.iter().any(|r| r.id == "IMP-0001"),
        "l'objet importé doit être visible dans l'index reconstruit"
    );
    Ok(())
}

#[test]
fn nom_hostile_ou_non_zip_refuse_sans_ecriture() -> anyhow::Result<()> {
    let root = corpus()?;
    let app = app_for(&root)?;
    // Noms hostiles : traversal, séparateurs, vide, unicode.
    for hostile in ["../evil", "a/b", "", "café", "nom.spacé"] {
        assert!(
            !validate_table_name(hostile),
            "le nom hostile « {hostile} » doit être refusé"
        );
    }
    assert!(validate_table_name("io-signaux_2"), "nom sain accepté");
    // Traversal : refus AVANT toute écriture — rien ne sort de tables/.
    let bytes = classeur_valide()?;
    assert!(import_xlsx_core(&app, "../evil", &bytes).is_err());
    assert!(!root.join("tables").join("evil.csv").exists());
    // Fichier non-ZIP : refus propre, aucun CSV partiel.
    assert!(import_xlsx_core(&app, "bad", b"pas un classeur").is_err());
    assert!(!root.join("tables").join("bad.csv").exists());
    // Le corpus d'origine n'a pas bougé.
    let project = Project::load(&root)?;
    assert!(
        !project.items.contains_key("IMP-0001"),
        "aucun objet ne doit être ingéré après un refus"
    );
    Ok(())
}

#[test]
fn import_en_doublon_refuse_et_nettoie() -> anyhow::Result<()> {
    let root = corpus()?;
    let app = app_for(&root)?;
    // `TST-0001` existe déjà comme objet Markdown — l'import du classeur
    // doit échouer PROPREMENT et retirer le CSV du disque (sinon le projet
    // entier reste illisible : défaut trouvé par la preuve navigateur 0.1.1).
    let rows = vec![tessagraph_core::xlsx::XlsxRow {
        id: "TST-0001".into(),
        uid: "TST-0001".into(),
        kind: "requirement".into(),
        title: "Doublon".into(),
        status: "draft".into(),
        revision: 1,
        owner: "qa".into(),
        section: String::new(),
        context: String::new(),
        body: "Corps.".into(),
        links: Vec::new(),
        attrs: BTreeMap::new(),
    }];
    let bytes = tessagraph_core::xlsx::export_rows(&rows, "Test")?;
    assert!(
        import_xlsx_core(&app, "doublon", &bytes).is_err(),
        "un doublon d'id doit refuser l'import"
    );
    assert!(
        !root.join("tables").join("doublon.csv").exists(),
        "le CSV refusé doit être retiré du disque"
    );
    // Récupération : un import valide repart sur des états sains.
    let n = import_xlsx_core(&app, "imported", &classeur_valide()?)?;
    assert_eq!(n, 1, "l'import suivant doit réussir après le refus");
    Ok(())
}
