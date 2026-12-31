//! v0.1.1 — proofs of the Excel import (`POST /api/import/xlsx`): a
//! valid workbook becomes a re-ingested `tables/<name>.csv` (visible in the
//! project's items AND in the rebuilt tantivy index); a hostile name
//! (`../evil`) or a non-ZIP file answers a clean error and writes
//! NOTHING to disk. The core is tested directly (`import_xlsx_core`,
//! same validation as the route) — the HTTP shell only reads the
//! bounded body and serialises the errors.

use crate::{import_xlsx_core, validate_table_name, App};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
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
        "---\nid: TST-0001\nkind: requirement\ntitle: Requirement\nstatus: draft\ndoc: SRS\n---\n\nBody.\n",
    )?;
    Ok(root)
}

fn app_for(root: &Path) -> anyhow::Result<App> {
    let project = Project::load(root)?;
    let mut index = Index::open_memory(&project.root)?;
    index.sync()?;
    App::new(index, project, Default::default())
}

fn classeur_valide() -> anyhow::Result<Vec<u8>> {
    let rows = vec![tessagraph_core::xlsx::XlsxRow {
        id: "IMP-0001".into(),
        uid: "IMP-0001".into(),
        pid: String::new(),
        kind: "requirement".into(),
        title: "Imported item aau".into(),
        status: "draft".into(),
        revision: 1,
        owner: "qa".into(),
        doc: String::new(),
        section: "1. Scope".into(),
        context: String::new(),
        body: "Imported body.\n\nRationale: test.".into(),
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
    assert_eq!(n, 1, "one workbook row must be imported");
    // The CSV is on disk, in tables/, alongside the existing corpus.
    let csv = root.join("tables").join("imported.csv");
    assert!(csv.is_file(), "tables/imported.csv must exist after import");
    // The items are visible in a full project reload.
    let project = Project::load(&root)?;
    assert!(
        project.items.contains_key("IMP-0001"),
        "the imported item must be ingested by Project::load"
    );
    // And in the tantivy index rebuilt by the import (server state up to date).
    let guard = app.index.lock().unwrap_or_else(|e| e.into_inner());
    let rows = guard.query(&Query {
        limit: 2000,
        ..Default::default()
    })?;
    assert!(
        rows.iter().any(|r| r.id == "IMP-0001"),
        "the imported item must be visible in the rebuilt index"
    );
    Ok(())
}

#[test]
fn nom_hostile_ou_non_zip_refuse_sans_ecriture() -> anyhow::Result<()> {
    let root = corpus()?;
    let app = app_for(&root)?;
    // Hostile names: traversal, separators, empty, unicode.
    for hostile in ["../evil", "a/b", "", "名字", "nom.spaced"] {
        assert!(
            !validate_table_name(hostile),
            "hostile name \"{hostile}\" must be refused"
        );
    }
    assert!(validate_table_name("io-signals_2"), "sane name accepted");
    // Traversal: refused BEFORE any write — nothing leaves tables/.
    let bytes = classeur_valide()?;
    assert!(import_xlsx_core(&app, "../evil", &bytes).is_err());
    assert!(!root.join("tables").join("evil.csv").exists());
    // Non-ZIP file: clean refusal, no partial CSV.
    assert!(import_xlsx_core(&app, "bad", b"not a workbook").is_err());
    assert!(!root.join("tables").join("bad.csv").exists());
    // The original corpus did not move.
    let project = Project::load(&root)?;
    assert!(
        !project.items.contains_key("IMP-0001"),
        "no item may be ingested after a refusal"
    );
    Ok(())
}

#[test]
fn a_failed_refresh_brings_the_former_table_back() -> anyhow::Result<()> {
    let root = corpus()?;
    let csv = root.join("tables").join("imported.csv");
    let bytes = classeur_valide()?;
    let import =
        |refresh: anyhow::Result<()>| tessagraph_core::xlsx::import_into_project(&csv, &bytes, || refresh);
    assert!(import(Err(anyhow::anyhow!("index locked"))).is_err());
    assert!(!csv.exists(), "there was no table before");
    let former = "id,title\nOLD-0001,Former\n";
    std::fs::write(&csv, former)?;
    assert!(import(Err(anyhow::anyhow!("index locked"))).is_err());
    assert_eq!(std::fs::read_to_string(&csv)?, former);
    assert_eq!(import(Ok(()))?, 1);
    std::fs::remove_dir_all(&root)?;
    Ok(())
}

#[test]
fn import_en_doublon_refuse_et_nettoie() -> anyhow::Result<()> {
    let root = corpus()?;
    let app = app_for(&root)?;
    // `TST-0001` already exists as a Markdown item — the workbook import
    // must fail CLEANLY and remove the CSV from disk (otherwise the whole
    // project stays unreadable: defect found by the 0.1.1 browser proof).
    let rows = vec![tessagraph_core::xlsx::XlsxRow {
        id: "TST-0001".into(),
        uid: "TST-0001".into(),
        pid: String::new(),
        kind: "requirement".into(),
        title: "Duplicate".into(),
        status: "draft".into(),
        revision: 1,
        owner: "qa".into(),
        doc: String::new(),
        section: String::new(),
        context: String::new(),
        body: "Body.".into(),
        links: Vec::new(),
        attrs: BTreeMap::new(),
    }];
    let bytes = tessagraph_core::xlsx::export_rows(&rows, "Test")?;
    assert!(
        import_xlsx_core(&app, "doublon", &bytes).is_err(),
        "an id duplicate must refuse the import"
    );
    assert!(
        !root.join("tables").join("doublon.csv").exists(),
        "the refused CSV must be removed from disk"
    );
    // Recovery: a valid import starts again from healthy states.
    let n = import_xlsx_core(&app, "imported", &classeur_valide()?)?;
    assert_eq!(n, 1, "the next import must succeed after the refusal");
    Ok(())
}
