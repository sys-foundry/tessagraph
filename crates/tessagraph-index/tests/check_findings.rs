//! Coverage of SQL validation (`Index::check`): the nine finding codes
//! findings (E-L001…E-L005, E-A001, W-O001, E-R001, W-R002) et de `raw`
//! (Null/Integer/Real/Text conversions). Real project in a temp directory.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::PathBuf;
use tessagraph_core::model::Kind;
use tessagraph_core::store::Project;
use tessagraph_index::Index;

fn racine(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "tsg-chk-{tag}-{}-{}",
        std::process::id(),
        std::time::UNIX_EPOCH.elapsed().expect("clock").as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&d);
    Project::init(&d, "Check", "CHK").expect("init");
    d
}

fn item(id: &str, kind: &str, title: &str, status: &str, owner: &str, extra: &str) -> String {
    format!(
        "---\nid: {id}\nkind: {kind}\ntitle: {title}\nstatus: {status}\nrevision: 1\nowner: {owner}\n{extra}\n---\n\nCorps de {id}.\n"
    )
}

fn seed(root: &std::path::Path, id: &str, contenu: &str) {
    std::fs::write(root.join("items").join(format!("{id}.md")), contenu).expect("seed");
}

#[test]
fn check_couvre_tous_les_codes_findings_et_raw_toutes_les_colonnes() {
    let root = racine("codes");
    let project = Project::load(&root).expect("load");
    let mut cfg = project.config.clone();
    // required attribute to trigger E-A001 on requirements
    cfg.required_attrs
        .insert("requirement".to_string(), vec!["priorite".to_string()]);

    let fwd = cfg.rels_between(Kind::Requirement(), Kind::Testcase());
    let rel = fwd.first().copied().expect("req→tc relation declared");

    // E-R001: `must` without a test
    seed(
        &root,
        "REQ-0001",
        &item(
            "REQ-0001",
            "requirement",
            "Must without test",
            "approved",
            "alice",
            "attrs:\n  priority: must",
        ),
    );
    // W-R002: `must` covered but not verified
    seed(
        &root,
        "REQ-0002",
        &item(
            "REQ-0002",
            "requirement",
            "Must couvert",
            "approved",
            "alice",
            &format!("attrs:\n  priority: must\nlinks:\n  - rel: {rel}\n    to: TC-0001"),
        ),
    );
    // E-L001 (relation inconnue) + E-L003 (cible inexistante)
    seed(
        &root,
        "REQ-0003",
        &item(
            "REQ-0003",
            "requirement",
            "Broken links",
            "draft",
            "alice",
            "links:\n  - rel: rel_inconnue\n    to: NOPE-9999",
        ),
    );
    // E-L004: rel req→tc but target kind is requirement
    seed(
        &root,
        "REQ-0004",
        &item(
            "REQ-0004",
            "requirement",
            "Mauvais type cible",
            "draft",
            "alice",
            &format!("links:\n  - rel: {rel}\n    to: REQ-0005"),
        ),
    );
    seed(
        &root,
        "REQ-0005",
        &item("REQ-0005", "requirement", "Cible req", "draft", "alice", ""),
    );
    // E-L005: active → obsolete
    seed(
        &root,
        "REQ-0006",
        &item(
            "REQ-0006",
            "requirement",
            "Toward obsolete",
            "draft",
            "alice",
            &format!("attrs:\n  priority: must\nlinks:\n  - rel: {rel}\n    to: TC-0009"),
        ),
    );
    seed(
        &root,
        "TC-0009",
        &item("TC-0009", "testcase", "Obsolete case", "obsolete", "alice", ""),
    );
    // E-L002: req→tc relation from a testcase
    seed(
        &root,
        "TC-0002",
        &item(
            "TC-0002",
            "testcase",
            "Mauvaise source",
            "draft",
            "alice",
            &format!("links:\n  - rel: {rel}\n    to: TC-0001"),
        ),
    );
    seed(
        &root,
        "TC-0001",
        &item("TC-0001", "testcase", "Cas standard", "draft", "alice", ""),
    );
    // W-O001: frozen without an owner
    seed(
        &root,
        "REQ-0007",
        &item(
            "REQ-0007",
            "requirement",
            "Frozen without owner",
            "approved",
            "",
            "",
        ),
    );

    let mut idx = Index::open_memory(&root).expect("in-memory index");
    idx.sync().expect("sync");

    let findings = idx.check(&cfg).expect("check");
    let codes: Vec<&str> = findings.iter().map(|f| f.code).collect();
    for attendu in [
        "E-L001", "E-L002", "E-L003", "E-L004", "E-L005", "E-A001", "W-O001", "E-R001", "W-R002",
    ] {
        assert!(codes.contains(&attendu), "{attendu} missing from {codes:?}");
    }

    // raw: Null / Integer / Real / Text conversions + invalid SQL rejected
    let (cols, rows) = idx
        .raw("SELECT id, NULL AS n, 7 AS i, 2.5 AS f, title FROM items ORDER BY id LIMIT 1")
        .expect("raw");
    assert!(cols.contains(&"id".to_string()), "{cols:?}");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0][1], "—", "NULL rendered");
    assert_eq!(rows[0][2], "7", "integer rendered");
    assert_eq!(rows[0][3], "2.5", "real returned");
    assert!(idx.raw("DELETE FROM items").is_err(), "raw SQL is read-only");
    assert!(
        idx.raw("SELECT giberrish FROM table_absente").is_err(),
        "invalid SQL rejected"
    );
    let _ = std::fs::remove_dir_all(&root);
}
