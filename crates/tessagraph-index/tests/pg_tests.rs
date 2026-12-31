// Integration tests accept explicit panics (`expect`) and
// indexing accesses bounded by construction — same exemption as `pg.rs` itself.
#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic
)]

//! Integration tests for the PostgreSQL backend (`tessagraph-index::pg`).
//!
//! Enabled only when `TESSAGRAPH_PG_URL` points to a reachable server
//! (CI service `postgres:16`, local instance) — silently
//! ignored otherwise, so environments without PostgreSQL are not penalized.
//! PostgreSQL. Every test starts from empty tables (drop + re-DDL) and the
//! tests serialize through a global mutex: they share the same database.

use std::sync::{Mutex, MutexGuard};
use tessagraph_index::pg::{config_only, PgStore};

static PG_LOCK: Mutex<()> = Mutex::new(());

/// Test database, or `None` when `TESSAGRAPH_PG_URL` is absent (tests skipped).
/// The mutex guard is returned to serialize tests on the database.
fn fresh() -> Option<(PgStore, MutexGuard<'static, ()>)> {
    let url = match std::env::var("TESSAGRAPH_PG_URL") {
        Ok(u) if !u.is_empty() => u,
        _ => {
            eprintln!("pg tests skipped: TESSAGRAPH_PG_URL absent");
            return None;
        }
    };
    let guard = PG_LOCK.lock().unwrap_or_else(|p| p.into_inner());
    let s = PgStore::connect(&url).expect("connexion PostgreSQL de test");
    {
        let mut c = s.client();
        for t in [
            "attrs",
            "links",
            "comments",
            "approvals",
            "audit",
            "accounts",
            "items",
        ] {
            let sql = format!("DROP TABLE IF EXISTS {t} CASCADE");
            c.execute(sql.as_str(), &[]).expect("drop table");
        }
    }
    drop(s); // release the client before recreating the schema
    let s = PgStore::connect(&url).expect("PostgreSQL reconnection (DDL recreated)");
    Some((s, guard))
}

fn item_md(id: &str, kind: &str, title: &str, status: &str, extra: &str) -> String {
    format!(
        "---\nid: {id}\nkind: {kind}\ntitle: {title}\nstatus: {status}\nrevision: 1\nowner: alice\ndoc: SRS{extra}\n---\n\nCorps de {id}.\n"
    )
}

fn ecrire_item(root: &std::path::Path, id: &str, contenu: &str) {
    std::fs::write(root.join("items").join(format!("{id}.md")), contenu).expect("item write");
}

fn racine(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("tessagraph-pg-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("items")).expect("items/ creation");
    d
}

fn qry(
    kind: Option<&str>,
    status: Option<&str>,
    text: Option<&str>,
    sort: &str,
    desc: bool,
    limit: usize,
    offset: usize,
) -> tessagraph_index::Query {
    tessagraph_index::Query {
        kind: kind.map(str::to_string),
        status: status.map(str::to_string),
        text: text.map(str::to_string),
        id: None,
        doc_kinds: Vec::new(),
        doc: None,
        sort: sort.to_string(),
        desc,
        limit,
        offset,
    }
}

#[test]
fn connect_ddl_idempotent_et_comptage_vide() {
    let Some((_s, _g)) = fresh() else { return };
    // fresh() already connected twice: the DDL is re-runnable without error.
}

#[test]
fn sync_upsert_modification_et_purge() {
    let Some((mut s, _g)) = fresh() else { return };
    let root = racine("sync");
    ecrire_item(
        &root,
        "REQ-0001",
        &item_md("REQ-0001", "requirement", "Braking", "draft", ""),
    );
    std::fs::write(root.join("items").join("note.md"), "no front matter").expect("note");

    let st = s.sync(&root).expect("initial sync");
    assert_eq!((st.scanned, st.parsed, st.unchanged, st.deleted), (2, 1, 0, 0));
    assert_eq!(s.count().expect("count"), 1);

    // intact + unparseable file always scanned but never parsed
    let st = s.sync(&root).expect("sync resumed");
    assert_eq!((st.scanned, st.parsed, st.unchanged), (2, 0, 1));

    // change (size + mtime) → reindexing
    ecrire_item(
        &root,
        "REQ-0001",
        &item_md("REQ-0001", "requirement", "Reinforced braking", "draft", ""),
    );
    let st = s.sync(&root).expect("sync changed");
    assert_eq!((st.parsed, st.unchanged), (1, 0));
    let rows = s
        .query(&qry(None, None, Some("Reinforced"), "id", false, 100, 0))
        .expect("query texte");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].title, "Reinforced braking");

    // file gone → purge
    std::fs::remove_file(root.join("items").join("REQ-0001.md")).expect("suppression");
    let st = s.sync(&root).expect("sync purge");
    assert_eq!(st.deleted, 1);
    assert_eq!(s.count().expect("count post-purge"), 0);

    // root without an items directory → no error; the index now being
    // empty, stale detection has nothing to purge
    let st = s.sync(&root.join("absent")).expect("sync empty root");
    assert_eq!((st.scanned, st.deleted), (0, 0));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn query_filtres_tri_et_pagination() {
    let Some((mut s, _g)) = fresh() else { return };
    let root = racine("query");
    ecrire_item(
        &root,
        "REQ-0001",
        &item_md("REQ-0001", "requirement", "Braking", "draft", ""),
    );
    ecrire_item(
        &root,
        "REQ-0002",
        &item_md("REQ-0002", "requirement", "Direction", "draft", ""),
    );
    ecrire_item(
        &root,
        "TST-0001",
        &item_md("TST-0001", "testcase", "Test braking", "verified", ""),
    );
    s.sync(&root).expect("sync");

    assert_eq!(
        s.query(&qry(None, None, None, "id", false, 100, 0))
            .expect("all")
            .len(),
        3
    );
    assert_eq!(
        s.query(&qry(Some("requirement"), None, None, "id", false, 100, 0))
            .expect("kind")
            .len(),
        2
    );
    let verifiees = s
        .query(&qry(None, Some("verified"), None, "id", false, 100, 0))
        .expect("status");
    assert_eq!(verifiees.len(), 1);
    assert_eq!(verifiees[0].id, "TST-0001");
    let texte = s
        .query(&qry(None, None, Some("direction"), "id", false, 100, 0))
        .expect("texte");
    assert_eq!(texte.len(), 1);
    assert_eq!(texte[0].id, "REQ-0002");

    // sort by title descending
    let desc = s
        .query(&qry(None, None, None, "title", true, 100, 0))
        .expect("title sort");
    assert_eq!(desc[0].title, "Test braking");
    // pagination: sort by id asc, 1 result starting from the 2nd
    let page = s
        .query(&qry(None, None, None, "id", false, 1, 1))
        .expect("pagination");
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].id, "REQ-0002");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn attrs_et_links_persistes_puis_purges() {
    let Some((mut s, _g)) = fresh() else { return };
    let root = racine("attrs");
    let extra = "\nattrs:\n  priority: must\nlinks:\n  - rel: verified_by\n    to: TST-0001";
    ecrire_item(
        &root,
        "REQ-0001",
        &item_md("REQ-0001", "requirement", "Braking", "draft", extra),
    );
    ecrire_item(
        &root,
        "TST-0001",
        &item_md("TST-0001", "testcase", "Test", "draft", ""),
    );
    s.sync(&root).expect("sync");

    let rows = s
        .query(&qry(Some("requirement"), None, None, "id", false, 100, 0))
        .expect("req");
    assert_eq!(rows[0].attrs.get("priority").map(String::as_str), Some("must"));
    assert_eq!(
        rows[0].links,
        vec![("verified_by".to_string(), "TST-0001".to_string())]
    );

    // rewrite without attrs or links → purge then empty reinsertion
    ecrire_item(
        &root,
        "REQ-0001",
        &item_md("REQ-0001", "requirement", "Braking", "draft", ""),
    );
    s.sync(&root).expect("sync 2");
    let rows = s
        .query(&qry(Some("requirement"), None, None, "id", false, 100, 0))
        .expect("req 2");
    assert!(rows[0].attrs.is_empty());
    assert!(rows[0].links.is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn kind_counts_et_status_histogramme() {
    let Some((mut s, _g)) = fresh() else { return };
    let root = racine("counts");
    ecrire_item(
        &root,
        "REQ-0001",
        &item_md("REQ-0001", "requirement", "One", "draft", ""),
    );
    ecrire_item(
        &root,
        "REQ-0002",
        &item_md("REQ-0002", "requirement", "Deux", "draft", ""),
    );
    ecrire_item(
        &root,
        "TST-0001",
        &item_md("TST-0001", "testcase", "Test", "verified", ""),
    );
    s.sync(&root).expect("sync");

    let kc = s.kind_counts().expect("kind_counts");
    assert_eq!(kc.get("requirement"), Some(&2));
    assert_eq!(kc.get("testcase"), Some(&1));

    let hist = s.status_histogram().expect("histogram");
    assert_eq!(hist.get("draft"), Some(&2));
    assert_eq!(hist.get("verified"), Some(&1));
    assert_eq!(hist.len(), tessagraph_core::model::Status::all().len());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn couverture_requirements_must_fwd_et_bwd() {
    let Some((mut s, _g)) = fresh() else { return };
    let root = racine("cov");
    tessagraph_core::store::Project::init(&root, "PgCov", "PGC").expect("init projet");
    let cfg = config_only(&root).expect("config only");
    let fwd = cfg.rels_between(
        tessagraph_core::model::Kind::Requirement(),
        tessagraph_core::model::Kind::Testcase(),
    );
    let bwd = cfg.rels_between(
        tessagraph_core::model::Kind::Testcase(),
        tessagraph_core::model::Kind::Requirement(),
    );
    if fwd.is_empty() && bwd.is_empty() {
        eprintln!("config without a requirement↔testcase relation: case skipped");
        return;
    }
    let rel = fwd
        .first()
        .or(bwd.first())
        .map(|s| s.to_string())
        .unwrap_or_default();
    let rel_b = bwd.first().map(|s| s.to_string()).unwrap_or_else(|| rel.clone());

    let l = format!("\nattrs:\n  priority: must\nlinks:\n  - rel: {rel}\n    to: TST-0001");
    ecrire_item(
        &root,
        "REQ-0001",
        &item_md("REQ-0001", "requirement", "One", "draft", &l),
    );
    ecrire_item(
        &root,
        "REQ-0002",
        &item_md(
            "REQ-0002",
            "requirement",
            "Deux",
            "draft",
            "\nattrs:\n  priority: must",
        ),
    );
    // obsolete: excluded from the total; without `must` priority: excluded too
    let l3 = format!("\nattrs:\n  priority: must\nlinks:\n  - rel: {rel}\n    to: TST-0002");
    ecrire_item(
        &root,
        "REQ-0003",
        &item_md("REQ-0003", "requirement", "Trois", "obsolete", &l3),
    );
    let l4 = format!("\nlinks:\n  - rel: {rel}\n    to: TST-0002");
    ecrire_item(
        &root,
        "REQ-0004",
        &item_md("REQ-0004", "requirement", "Quatre", "draft", &l4),
    );
    ecrire_item(
        &root,
        "TST-0001",
        &item_md("TST-0001", "testcase", "Test one", "draft", ""),
    );
    ecrire_item(
        &root,
        "TST-0002",
        &item_md("TST-0002", "testcase", "Test deux", "verified", ""),
    );
    s.sync(&root).expect("sync");

    let cov = s.coverage(&cfg).expect("coverage");
    assert_eq!((cov.total, cov.covered, cov.verified), (2, 1, 0));

    // TST-0001 moves to verified → REQ-0001 verified
    ecrire_item(
        &root,
        "TST-0001",
        &item_md("TST-0001", "testcase", "Test one", "verified", ""),
    );
    s.sync(&root).expect("sync 2");
    let cov = s.coverage(&cfg).expect("coverage 2");
    assert_eq!((cov.total, cov.covered, cov.verified), (2, 1, 1));

    // backward path (bwd): one verified testcase covers REQ-0002
    let lb = format!("\nlinks:\n  - rel: {rel_b}\n    to: REQ-0002");
    ecrire_item(
        &root,
        "TST-0003",
        &item_md("TST-0003", "testcase", "Test trois", "verified", &lb),
    );
    s.sync(&root).expect("sync 3");
    let cov = s.coverage(&cfg).expect("coverage 3");
    assert_eq!((cov.total, cov.covered, cov.verified), (2, 2, 2));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn gouvernance_comptes_commentaires_approbations_audit() {
    let Some((s, _g)) = fresh() else { return };

    s.ensure_account("alice", "Alice", "author").expect("account");
    s.ensure_account("alice", "Alice D.", "reviewer")
        .expect("count updated");
    {
        let mut c = s.client();
        let n: String = c
            .query_one(
                "SELECT name || '/' || role FROM accounts WHERE login = 'alice'",
                &[],
            )
            .expect("account read")
            .get(0);
        assert_eq!(n, "Alice D./reviewer");
    }

    let uid = s.add_comment("REQ-0001", "alice", "To clarify").expect("comment");
    assert!(uid > 0);
    let cs = s.comments("REQ-0001").expect("comments read");
    assert_eq!(cs.len(), 1);
    assert_eq!(
        (cs[0].0.as_str(), cs[0].1.as_str(), cs[0].3),
        ("alice", "To clarify", false)
    );

    s.approve("REQ-0001", "bob", "approved", 1, Some("BL-1"))
        .expect("approbation");
    s.approve("REQ-0001", "bob", "approved", 1, Some("BL-1"))
        .expect("deduplicated");
    let ap = s.approvals("REQ-0001").expect("approvals read");
    assert_eq!(ap.len(), 1);
    assert_eq!(
        (ap[0].0.as_str(), ap[0].1.as_str(), ap[0].2),
        ("bob", "approved", 1)
    );

    // audit trail: comment + approval, most recent first
    let trail = s.audit_trail(10).expect("audit trail");
    assert!(trail.len() >= 2);
    assert_eq!(trail[0].2, "approved");
    // entry with NULL item_id → returned as an empty string (COALESCE)
    {
        let mut c = s.client();
        c.execute(
            "INSERT INTO audit(actor, action, item_id, detail) VALUES ('sys', 'purge', NULL, '')",
            &[],
        )
        .expect("insert brute");
    }
    let trail = s.audit_trail(1).expect("last entry");
    assert_eq!(trail[0].2, "purge");
    assert_eq!(trail[0].3, "");

    // append-only: UPDATE and DELETE rejected by the trigger
    {
        let mut c = s.client();
        assert!(c.execute("UPDATE audit SET actor = 'x'", &[]).is_err());
        assert!(c.execute("DELETE FROM audit", &[]).is_err());
    }
}

#[test]
fn reindex_path_rafraichit_un_fichier() {
    let Some((mut s, _g)) = fresh() else { return };
    let root = racine("reindex");
    let chemin = root.join("items").join("REQ-0001.md");
    ecrire_item(
        &root,
        "REQ-0001",
        &item_md("REQ-0001", "requirement", "Braking", "draft", ""),
    );
    s.reindex_path(&chemin).expect("reindex");
    assert_eq!(s.count().expect("count"), 1);

    // errors: missing file, invalid front matter
    assert!(s.reindex_path(&root.join("items").join("absent.md")).is_err());
    std::fs::write(root.join("items").join("invalid.md"), "no front matter").expect("invalid");
    assert!(s.reindex_path(&root.join("items").join("invalid.md")).is_err());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn config_only_erreur_sur_racine_absente() {
    assert!(config_only(std::path::Path::new("/nonexistent-tessagraph-pg")).is_err());
}

#[test]
fn tables_filters_and_invalid_files() {
    let Some((mut s, _g)) = fresh() else { return };
    let root = std::env::temp_dir().join(format!("tessagraph-pg-tables-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("items")).unwrap();
    std::fs::create_dir_all(root.join("tables")).unwrap();
    let file = root.join("items/REQ-0001.md");
    std::fs::write(&file, item_md("REQ-0001", "requirement", "A", "draft", "")).unwrap();
    std::fs::write(
        root.join("tables/t.csv"),
        "id,kind,title\nREQ-0002,requirement,B\nTC-0001,testcase,C\n",
    )
    .unwrap();
    assert_eq!(s.sync(&root).unwrap().parsed, 3);
    let warm = s.sync(&root).unwrap();
    assert_eq!((warm.parsed, warm.unchanged, warm.deleted), (0, 3, 0));

    let ids = |s: &PgStore, q: tessagraph_index::Query| -> Vec<String> {
        s.query(&q).unwrap().into_iter().map(|r| r.id).collect()
    };
    let by_id = tessagraph_index::Query {
        id: Some("REQ-0002".into()),
        ..Default::default()
    };
    assert_eq!(ids(&s, by_id), ["REQ-0002"]);
    let by_doc = tessagraph_index::Query {
        doc: Some("srs".into()),
        doc_kinds: vec!["requirement".into()],
        ..Default::default()
    };
    assert_eq!(ids(&s, by_doc), ["REQ-0001", "REQ-0002"]);

    // An invalid table changes nothing, an invalid file leaves the index.
    std::fs::write(root.join("tables/bad.csv"), "id,kind,title\n,requirement,x\n").unwrap();
    assert!(s.sync(&root).is_err());
    assert_eq!(s.count().unwrap(), 3);
    std::fs::remove_dir_all(root.join("tables")).unwrap();
    std::fs::write(&file, "broken").unwrap();
    assert_eq!(s.sync(&root).unwrap().deleted, 3);
    assert_eq!(s.count().unwrap(), 0);
    std::fs::remove_dir_all(&root).unwrap();
}
