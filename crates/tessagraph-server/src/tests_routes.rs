//! Read-route coverage: the server's JSON handlers are called directly
//! (same harness as tests_tables) on a real project.
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use crate::{baselines_json, bootstrap, suspects_json, workflow_json, App};
use std::path::PathBuf;
use std::sync::Mutex;
use tessagraph_core::store::Project;
use tessagraph_index::Index;

fn app_for(tag: &str) -> App {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let root: PathBuf = std::env::temp_dir().join(format!("tsg-routes-{tag}-{nanos}"));
    Project::init(&root, "Test", "TST").expect("init");
    std::fs::write(
        root.join("items").join("REQ-0001.md"),
        "---\nid: REQ-0001\nkind: requirement\ntitle: Braking\nstatus: draft\nrevision: 1\nowner: chassis\nlinks: []\n---\n\nThe system must brake.\n",
    )
    .expect("write item");
    let project = Project::load(&root).expect("load");
    App {
        root: project.root.clone(),
        index: Mutex::new(Index::open_memory(&project.root).expect("index")),
        load_lock: Mutex::new(()),
        hub: Default::default(),
        schema: Mutex::new(project.schema.clone()),
        trace: Mutex::new(crate::trace::TraceState::from_project(&project)),
        search: Mutex::new(crate::search::SearchState::from_project(&project).expect("search")),
        project_cache: std::sync::Mutex::new(Some(std::sync::Arc::new(project.clone()))),
    }
}

#[test]
fn bootstrap_expose_le_projet_et_les_objets() {
    let app = app_for("boot");
    let raw = bootstrap(&app).expect("bootstrap");
    // The harness writes the files directly (no POST /api/item):
    // the SQLite index is not ingested — we only guarantee here the
    // bootstrap envelope (project, workflow, docs); items go through the
    // dedicated read routes (tests_tables).
    assert!(raw.contains("TST"), "bootstrap exposes the project: {raw}");
    assert!(raw.contains("workflow"), "bootstrap exposes the workflow: {raw}");
}

#[test]
fn workflow_suspects_baselines_repondent() {
    let app = app_for("json");
    for (nom, v) in [
        ("workflow", workflow_json(&app).expect("workflow")),
        ("suspects", suspects_json(&app).expect("suspects")),
        ("baselines", baselines_json(&app).expect("baselines")),
    ] {
        let s = serde_json::to_string(&v).expect("serialize");
        assert!(!s.is_empty(), "{nom} must produce JSON");
    }
}

#[test]
fn corbeille_tous_types_roundtrip() {
    let app = app_for("trash");
    // Item (.md artefact, all kinds together).
    let v = crate::trash_move(&app, "item", "REQ-0001").expect("trash item");
    assert_eq!(v.get("trashed").and_then(|x| x.as_bool()), Some(true));
    assert!(!crate::trash_source_path(&app, "item", "REQ-0001")
        .expect("path")
        .exists());
    // Document (config docs): written directly, the way Document::save would.
    let doc_path = crate::trash_source_path(&app, "doc", "DOC-1").expect("doc path");
    std::fs::create_dir_all(doc_path.parent().expect("parent")).expect("mkdir docs");
    std::fs::write(&doc_path, "---\nid: DOC-1\ntitle: Spec\n---\n\nContenu.\n").expect("write doc");
    assert!(doc_path.exists(), "the document is written under config docs");
    crate::trash_move(&app, "doc", "DOC-1").expect("trash doc");
    assert!(!doc_path.exists());
    // The trash lists both kinds.
    let list = crate::trash_list(&app).expect("list");
    let kinds: Vec<String> = list
        .get("items")
        .and_then(|x| x.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|r| r.get("kind").and_then(|k| k.as_str()).map(String::from))
                .collect()
        })
        .unwrap_or_default();
    assert!(
        kinds.contains(&"item".to_string()),
        "item in the trash: {kinds:?}"
    );
    assert!(kinds.contains(&"doc".to_string()), "doc in the trash: {kinds:?}");
    // Restore, then collision refused.
    crate::trash_restore(&app, "item", "REQ-0001").expect("restore item");
    crate::trash_restore(&app, "doc", "DOC-1").expect("restore doc");
    assert!(
        crate::trash_restore(&app, "item", "REQ-0001").is_err(),
        "restoring a missing item refused"
    );
    // Trash again then restore again: the location is free.
    crate::trash_move(&app, "item", "REQ-0001").expect("trash 2");
    assert!(
        crate::trash_move(&app, "item", "REQ-0001").is_err(),
        "trash duplicate refused"
    );
    crate::trash_restore(&app, "item", "REQ-0001").expect("restore 2");
}

// ===== v1.18.1 — coverage of the remaining routes (uidmap, linkrels, grid,
// GET item + self-healing, PATCH 409/400/locked-table, trash, slugs,
// multi-project resolution). Same harness as above; HTTP requests
// go through `handle_inner` with dummy `tiny_http::Request`s
// (`TestRequest`): response dropped into a sink, NO port nor network.

use serde_json::{json, Value};
use tiny_http::{Method, TestRequest};

/// Runs a dummy request through the dispatch table: the response
/// goes into the `TestRequest` sink (no socket opened).
fn route(app: &App, req: tiny_http::Request) {
    crate::handle_inner(app, req, None).expect("route must answer without error");
}

fn get(app: &App, path: &str) {
    route(
        app,
        TestRequest::new().with_method(Method::Get).with_path(path).into(),
    );
}

fn patch(app: &App, path: &str, body: &'static str) {
    route(
        app,
        TestRequest::new()
            .with_method(Method::Patch)
            .with_path(path)
            .with_body(body)
            .into(),
    );
}

/// Nanosecond timestamp for unique temporary directories.
fn nanos_unique() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos()
}

/// Corpus with a CSV table item (`tables/io.csv`) — same ingestion as
/// tests_tables: the signal becomes a model item, locked for PATCH.
fn app_for_tables(tag: &str) -> App {
    let root: PathBuf = std::env::temp_dir().join(format!("tsg-routes-tbl-{tag}-{}", nanos_unique()));
    Project::init(&root, "Test", "TST").expect("init");
    std::fs::write(
        root.join("items").join("TST-0001.md"),
        "---\nid: TST-0001\nkind: requirement\ntitle: Requirement\nstatus: draft\nrevision: 1\n---\n\nBody.\n",
    )
    .expect("write item");
    std::fs::create_dir_all(
        (root.join("tables").join("io.csv"))
            .parent()
            .unwrap_or(std::path::Path::new(".")),
    )
    .expect("tables dir");
    std::fs::write(
        root.join("tables").join("io.csv"),
        "id,kind,title,status,doc\nIO-0001,signal,Signal E/S,draft,IOM\n",
    )
    .expect("write csv");
    let project = Project::load(&root).expect("load");
    let mut index = Index::open_memory(&project.root).expect("index");
    index.sync().expect("sync index");
    App {
        root: project.root.clone(),
        index: Mutex::new(index),
        load_lock: Mutex::new(()),
        hub: Default::default(),
        schema: Mutex::new(project.schema.clone()),
        trace: Mutex::new(crate::trace::TraceState::from_project(&project)),
        search: Mutex::new(crate::search::SearchState::from_project(&project).expect("search")),
        project_cache: std::sync::Mutex::new(Some(std::sync::Arc::new(project.clone()))),
    }
}

#[test]
fn valid_slug_table_de_cas() {
    // Valid: [a-z0-9][a-z0-9-]{0,63}.
    let long_ok = "a".repeat(64);
    for id in ["a", "z9", "0", "proj-1", "a-b-c", long_ok.as_str()] {
        assert!(crate::valid_slug(id), "valid slug refused: {id}");
    }
    // Invalid: empty, uppercase, leading dash, traversal, %, space,
    // non-ASCII, 65 characters.
    let long_ko = "a".repeat(65);
    for id in [
        "",
        "A",
        "-x",
        "../x",
        "a/b",
        "a b",
        "a%b",
        ".a",
        "a..b",
        "名字",
        long_ko.as_str(),
    ] {
        assert!(!crate::valid_slug(id), "invalid slug accepted: {id}");
    }
}

#[test]
fn trash_safe_id_table_de_cas() {
    // Valid: ordinary item identifiers.
    let limite = "x".repeat(128);
    for id in ["REQ-0001", "a", "0x", "a-b_c", limite.as_str()] {
        assert!(crate::trash_safe_id(id), "safe id refused: {id}");
    }
    // Invalid: empty, dots, traversal, backslash, %, leading dot, >128.
    let trop = "x".repeat(129);
    for id in [
        "",
        ".",
        "..",
        "a/b",
        "a\\b",
        "a..b",
        "a%b",
        ".hidden",
        trop.as_str(),
    ] {
        assert!(!crate::trash_safe_id(id), "hostile id accepted: {id}");
    }
}

#[test]
fn resolve_request_urls_scopees_et_erreurs() {
    // Multi registry: two scaffolded projects in a temp directory,
    // empty map — loading is on demand (`Registry::get`).
    let base = std::env::temp_dir().join(format!("tsg-reg-{}", nanos_unique()));
    std::fs::create_dir_all(&base).expect("mkdir base");
    for (id, name) in [("proj-a", "Project A"), ("proj-b", "Project B")] {
        std::fs::create_dir_all(base.join(id)).expect("mkdir project");
        Project::init(base.join(id), name, "TST").expect("init project");
    }
    let reg = crate::Registry {
        multi: true,
        dir: Some(base.clone()),
        default_id: "proj-a".to_string(),
        projects: std::sync::RwLock::new(Default::default()),
    };
    // Scoped URL: rewritten into the internal route, app = the right project.
    let (app, rew) =
        crate::resolve_request(&reg, "/api/p/proj-b/items?kind=requirement").expect("scoped URL refused");
    assert_eq!(rew, "/api/items?kind=requirement", "incorrect rewrite");
    assert_eq!(app.root, base.join("proj-b"), "wrong project resolved");
    // Unscoped URL: default project, URL intact.
    let (app, rew) = crate::resolve_request(&reg, "/api/bootstrap").expect("default refused");
    assert_eq!(rew, "/api/bootstrap");
    assert_eq!(app.root, base.join("proj-a"));
    // Invalid project id → 400 (never 500).
    for path in [
        "/api/p/../bootstrap",
        "/api/p/PROJ-A/bootstrap",
        "/api/p/a%20b/bootstrap",
    ] {
        let (code, msg) = match crate::resolve_request(&reg, path) {
            Err(e) => e,
            Ok(_) => panic!("accepted: {path}"),
        };
        assert_eq!(code, 400, "{path} : {msg}");
    }
    // Unknown project → 404.
    let (code, msg) = match crate::resolve_request(&reg, "/api/p/unknown/bootstrap") {
        Err(e) => e,
        Ok(_) => panic!("unknown project accepted"),
    };
    assert_eq!(code, 404, "{msg}");
    std::fs::remove_dir_all(&base).ok();
}

#[test]
fn corbeille_ids_hostiles_introuvables_et_collision() {
    let app = app_for("trash-err");
    // Hostile identifiers: explicit refusal, no writes.
    for id in ["", ".", "..", "../etc/passwd", "..\\win", "a%b", ".hidden", "a/b"] {
        let err = crate::trash_move(&app, "item", id).expect_err(&format!("hostile id accepted: {id}"));
        assert!(format!("{err}").contains("invalid identifier"), "{id} : {err}");
    }
    // Unknown kind: contextual error (never a panic).
    let err = crate::trash_move(&app, "widget", "REQ-0001").expect_err("unknown kind accepted");
    assert!(format!("{err}").contains("unknown"), "{err}");
    // Item not found.
    let err = crate::trash_move(&app, "item", "NOPE-9999").expect_err("missing id accepted");
    assert!(format!("{err}").contains("not found"), "{err}");
    // GET /api/trash on a missing trash: empty list, no error.
    let vide = crate::trash_list(&app).expect("list without trash");
    assert!(
        vide["items"].as_array().expect("items").is_empty(),
        "missing trash must give an empty list: {vide}"
    );
    // Restoring an item never trashed: refused.
    let err = crate::trash_restore(&app, "item", "REQ-0001").expect_err("restoring a missing item accepted");
    assert!(format!("{err}").contains("is not in the trash"), "{err}");
    // Collision: the source location was recreated in the meantime — the
    // restore is refused (ids are not reusable).
    crate::trash_move(&app, "item", "REQ-0001").expect("trash");
    std::fs::write(
        app.root.join("items").join("REQ-0001.md"),
        "---\nid: REQ-0001\nkind: requirement\ntitle: Reincarnated\nstatus: draft\n---\n\nRecreated.\n",
    )
    .expect("rewrite");
    let err = crate::trash_restore(&app, "item", "REQ-0001").expect_err("restore collision accepted");
    assert!(format!("{err}").contains("already exists"), "{err}");
    // Once the squatter is removed, the restore goes through.
    std::fs::remove_file(app.root.join("items").join("REQ-0001.md")).expect("rm");
    crate::trash_restore(&app, "item", "REQ-0001").expect("restore after cleanup");
}

#[test]
fn list_items_filtres_tri_et_pagination() {
    let app = app_for("list");
    std::fs::write(
        app.root.join("items").join("REQ-0002.md"),
        "---\nid: REQ-0002\nkind: testcase\ntitle: Secondary test\nstatus: draft\nrevision: 1\n---\n\nTest case.\n",
    )
    .expect("write item 2");
    // The harness opens the index WITHOUT ingestion: sync it to populate
    // the grid (same contract as the server boot).
    {
        let mut idx = app.index.lock().expect("lock index");
        idx.sync().expect("sync index");
    }
    let rows_of = |brute: &str| -> Vec<String> {
        let v: Value =
            serde_json::from_str(&crate::list_items(&app, brute).expect("list_items")).expect("json");
        v["items"]
            .as_array()
            .expect("items")
            .iter()
            .filter_map(|r| r["id"].as_str().map(String::from))
            .collect()
    };
    // No filter: both items, exact total.
    let v: Value = serde_json::from_str(&crate::list_items(&app, "").expect("list")).expect("json");
    assert_eq!(v["total"].as_u64(), Some(2), "{v}");
    assert_eq!(v["items"].as_array().map(|a| a.len()), Some(2));
    // Kind filter: a single item per kind.
    assert_eq!(rows_of("kind=requirement"), vec!["REQ-0001".to_string()]);
    assert_eq!(rows_of("kind=testcase"), vec!["REQ-0002".to_string()]);
    // Full-text filter on the title.
    assert_eq!(rows_of("q=Secondary"), vec!["REQ-0002".to_string()]);
    // Descending sort on the id.
    assert_eq!(
        rows_of("sort=id&desc=1"),
        vec!["REQ-0002".to_string(), "REQ-0001".to_string()]
    );
    // Pagination: one row but the total stays global; unknown
    // parameter ignored.
    let v: Value =
        serde_json::from_str(&crate::list_items(&app, "limit=1&unknown=x").expect("page")).expect("json");
    assert_eq!(v["total"].as_u64(), Some(2), "{v}");
    assert_eq!(v["items"].as_array().map(|a| a.len()), Some(1));
}

#[test]
fn item_inexistant_repond_404_puis_autoguerison() {
    let app = app_for("heal");
    // The harness index is empty: REQ-0001 exists on disk but not
    // in the index → first answer fails (404 on the route).
    assert!(crate::item_json(&app, "REQ-0001", true).is_err());
    // Item created outside the server while "the server is running".
    std::fs::write(
        app.root.join("items").join("REQ-0002.md"),
        "---\nid: REQ-0002\nkind: requirement\ntitle: Born outside the server\nstatus: draft\nrevision: 1\n---\n\nFreshly written.\n",
    )
    .expect("write item 2");
    // GET /api/item/REQ-0002: the self-healing path resyncs
    // the index once then answers 200 (response dropped in the sink).
    get(&app, "/api/item/REQ-0002");
    let corps = crate::item_json(&app, "REQ-0002", true).expect("self-healing missed");
    assert!(corps.contains("REQ-0002"), "{corps}");
    assert!(corps.contains("Born outside the server"), "{corps}");
    // Genuinely missing id: 404 even after the resync,
    // and the error stays visible at the business level.
    get(&app, "/api/item/NOPE-9999");
    assert!(crate::item_json(&app, "NOPE-9999", true).is_err());
}

#[test]
fn patch_conflit_revision_repond_409_avec_current_state() {
    let app = app_for("conflict");
    let p1 = json!({"actor": "alice", "base_revision": 1, "title": "First"});
    let out1 = crate::patch_item(&app, "REQ-0001", &p1).expect("patch 1");
    assert!(out1.contains("\"revision\":2"), "{out1}");
    // Second PATCH with the SAME base: the title moved at revision 2 →
    // typed Conflict (→ 409 on the route) with the current state field by field.
    let p2 = json!({"actor": "bob", "base_revision": 1, "title": "Second"});
    let err = crate::patch_item(&app, "REQ-0001", &p2).expect_err("conflict not detected");
    let c = err
        .downcast_ref::<crate::Conflict>()
        .expect("Conflict type expected");
    assert_eq!(c.expected, 1, "conflict expected revision");
    assert_eq!(c.current, 2, "conflict current revision");
    assert!(
        !c.current_state["conflicts"]
            .as_array()
            .expect("conflicts")
            .is_empty(),
        "current_state must carry the conflicting fields: {}",
        c.current_state
    );
    // The disk keeps the first editor's version.
    let txt = std::fs::read_to_string(app.root.join("items").join("REQ-0001.md")).expect("read");
    assert!(txt.contains("First"), "first editor's title lost: {txt}");
}

#[test]
fn patch_route_payload_invalide_repond_400_sans_ecriture() {
    let app = app_for("patch400");
    let avant = std::fs::read_to_string(app.root.join("items").join("REQ-0001.md")).expect("read");
    // Invalid JSON → 400 branch of the route (response dropped), no
    // disk write, no panic.
    patch(&app, "/api/item/REQ-0001", "this is not json");
    let apres = std::fs::read_to_string(app.root.join("items").join("REQ-0001.md")).expect("read");
    assert_eq!(avant, apres, "an invalid payload must write nothing");
}

#[test]
fn patch_route_applique_le_md_et_refuse_les_tables() {
    // .md item: the PATCH goes through the route and writes the disk.
    let app = app_for("patchok");
    patch(
        &app,
        "/api/item/REQ-0001",
        r#"{"actor":"zoe","base_revision":1,"title":"Route title"}"#,
    );
    let txt = std::fs::read_to_string(app.root.join("items").join("REQ-0001.md")).expect("read");
    assert!(txt.contains("Route title"), "{txt}");
    // CSV table item: the route answers 409 locked-table (response
    // dropped in the sink), the source CSV stays intact.
    let app_t = app_for_tables("patchcsv");
    let csv_avant = std::fs::read_to_string(app_t.root.join("tables").join("io.csv")).expect("csv");
    patch(&app_t, "/api/item/IO-0001", r#"{"actor":"zoe","title":"X"}"#);
    let csv_apres = std::fs::read_to_string(app_t.root.join("tables").join("io.csv")).expect("csv");
    assert_eq!(csv_avant, csv_apres, "the source CSV must stay intact");
    // At the business level: typed TableLocked error.
    let err = crate::patch_item(&app_t, "IO-0001", &json!({"actor":"zoe","title":"X"}))
        .expect_err("table item editable?");
    assert!(
        err.downcast_ref::<crate::TableLocked>().is_some(),
        "TableLocked expected: {err}"
    );
}

#[test]
fn uidmap_et_linkrels_repondent() {
    let app = app_for("uidmap");
    // GET /api/uidmap: the route answers (content dropped in the
    // TestRequest sink) — the cached project carries the item to map.
    get(&app, "/api/uidmap");
    let projet = crate::cached_project(&app).expect("cached project");
    assert!(projet.items.contains_key("REQ-0001"));
    // GET /api/linkrels: the default schema vocabulary is served
    // typed (rows + total consistent, each line rel/from/to filled).
    let v: Value = serde_json::from_str(&crate::linkrels_json(&app).expect("linkrels")).expect("json");
    let rows = v["rows"].as_array().expect("rows");
    assert!(!rows.is_empty(), "the default schema declares links: {v}");
    assert_eq!(v["total"].as_u64(), Some(rows.len() as u64), "{v}");
    for r in rows {
        assert!(!r["rel"].as_str().unwrap_or("").is_empty(), "rel missing: {r}");
        assert!(!r["from"].as_str().unwrap_or("").is_empty(), "from missing: {r}");
        assert!(!r["to"].as_str().unwrap_or("").is_empty(), "to missing: {r}");
    }
    let rels: Vec<&str> = rows.iter().filter_map(|r| r["rel"].as_str()).collect();
    assert!(rels.contains(&"covers"), "covers missing: {rels:?}");
}

// ===== v1.18.1 (cont.) — SSE Hub (replay, capping, presence), local
// images embedded as data: URIs, clean refusals of `item_create`, shared
// caches after creation, `load_app`, `body.typ`, multi-project scan and
// `serve_projects`. Same harness and helpers as above; pure
// unit tests, no socket opened.

use crate::Hub;

/// Scaffolded project with an `SRS` document and a `TST-0001` item attached.
fn app_avec_document(tag: &str) -> App {
    let root: PathBuf = std::env::temp_dir().join(format!("tsg-doc-{tag}-{}", nanos_unique()));
    Project::init(&root, "Test", "TST").expect("init");
    std::fs::create_dir_all(root.join(".tessagraph").join("docs")).expect("mkdir docs");
    std::fs::write(
        root.join(".tessagraph").join("docs").join("SRS.yaml"),
        "id: SRS\ntitle: Requirements\n",
    )
    .expect("write doc");
    std::fs::write(
        root.join("items").join("TST-0001.md"),
        "---\nid: TST-0001\nkind: requirement\ntitle: Braking\nstatus: draft\ndoc: SRS\n---\n\nThe system must brake.\n",
    )
    .expect("write item");
    let project = Project::load(&root).expect("load");
    App {
        root: project.root.clone(),
        index: Mutex::new(Index::open_memory(&project.root).expect("index")),
        load_lock: Mutex::new(()),
        hub: Default::default(),
        schema: Mutex::new(project.schema.clone()),
        trace: Mutex::new(crate::trace::TraceState::from_project(&project)),
        search: Mutex::new(crate::search::SearchState::from_project(&project).expect("search")),
        project_cache: std::sync::Mutex::new(Some(std::sync::Arc::new(project.clone()))),
    }
}

#[test]
fn hub_replay_subscribe_et_flux_live() {
    let hub = Hub::default();
    hub.publish("first".to_string());
    hub.publish("second".to_string());
    // since: all SSE-framed events, oldest to newest…
    let tous = hub.since(0);
    assert_eq!(tous.len(), 2, "{tous:?}");
    assert_eq!(tous[0], "id: 1\ndata: first\n\n");
    assert_eq!(tous[1], "id: 2\ndata: second\n\n");
    // …and nothing more after the last seen one.
    assert!(hub.since(2).is_empty(), "replay beyond the last event");
    // subscribe_at without cursor: no replay; with Some(1): only #2.
    let (_id, rx, replay) = hub.subscribe_at("alice".to_string(), None);
    assert!(replay.is_empty(), "replay without cursor");
    let (_id2, _rx2, replay1) = hub.subscribe_at("bob".to_string(), Some(1));
    assert_eq!(replay1, vec!["id: 2\ndata: second\n\n".to_string()]);
    // The live stream receives the next publish, already SSE-framed.
    hub.publish("third".to_string());
    let frame = rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("live stream received nothing");
    assert_eq!(frame, "id: 3\ndata: third\n\n");
}

#[test]
fn hub_log_borne_a_replay_cap_et_log_since() {
    let hub = Hub::default();
    let total = crate::REPLAY_CAP as u64 + 100;
    for i in 1..=total {
        hub.publish(format!("e{i}"));
    }
    // Only the last REPLAY_CAP events are kept for replay.
    let replay = hub.since(0);
    assert_eq!(replay.len(), crate::REPLAY_CAP, "the log must be capped");
    let first = total - crate::REPLAY_CAP as u64 + 1;
    assert!(
        replay[0].starts_with(&format!("id: {first}\n")),
        "oldest events must be evicted: {}",
        replay[0]
    );
    assert!(
        replay
            .last()
            .expect("log not empty")
            .contains(&format!("e{total}")),
        "the last event must be the most recent"
    );
    // log_since: events > seq, plus the log tip (long-poll cursor).
    let (events, tip) = hub.log_since(total - 2);
    assert_eq!(events.len(), 2, "{events:?}");
    assert_eq!(tip, total, "log tip");
}

#[test]
fn hub_presence_acteurs_broadcast_et_desabonnement() {
    let hub = Hub::default();
    let (id1, rx1, _) = hub.subscribe_at("alice".to_string(), None);
    let (id2, _rx2, _) = hub.subscribe_at("bob".to_string(), None);
    let (_id3, rx3, _) = hub.subscribe_at("alice".to_string(), None);
    assert_eq!(hub.count(), 3, "three clients connected");
    // Distinct actors: sorted and deduplicated.
    assert_eq!(hub.actors(), vec!["alice".to_string(), "bob".to_string()]);
    let presence = hub.presence_event();
    assert!(
        presence.contains("\"type\":\"presence\""),
        "presence type missing: {presence}"
    );
    assert!(
        presence.contains("alice") && presence.contains("bob"),
        "{presence}"
    );
    // Broadcast: raw payload → SSE-framed; `id:` frame → passed as-is.
    hub.broadcast("hello".to_string());
    assert_eq!(
        rx1.recv_timeout(std::time::Duration::from_secs(5))
            .expect("raw frame"),
        "data: hello\n\n"
    );
    hub.broadcast("id: 9\ndata: already framed\n\n".to_string());
    // rx3 received everything, in order: framed payload then raw frame.
    let f1 = rx3
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("frame 1");
    let f2 = rx3
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("frame 2");
    assert_eq!(f1, "data: hello\n\n");
    assert_eq!(f2, "id: 9\ndata: already framed\n\n");
    // Silent disconnect: the fallen receiver is purged at the next broadcast.
    drop(rx1);
    hub.broadcast("again".to_string());
    assert_eq!(hub.count(), 2, "the disconnected client must be purged");
    // Explicit unsubscription.
    hub.unsubscribe(id1);
    hub.unsubscribe(id2);
    assert_eq!(hub.count(), 1, "explicit unsubscription");
    assert_eq!(hub.actors(), vec!["alice".to_string()]);
}

#[test]
fn embed_local_images_integre_et_refuse_les_chemins_hostiles() {
    let root = std::env::temp_dir().join(format!("tsg-embed-{}", nanos_unique()));
    std::fs::create_dir_all(&root).expect("mkdir");
    std::fs::write(root.join("img.png"), b"PNG dummy").expect("write png");
    // No image reference: string intact.
    let brut = "<p>no image</p>";
    assert_eq!(crate::embed_local_images(brut, &root), brut);
    // Raw form: src="/img.png" → base64 data URI.
    let out = crate::embed_local_images(r#"<img src="/img.png" alt="d">"#, &root);
    assert!(
        out.starts_with(r#"<img src="data:image/png;base64,"#),
        "raw image not embedded: {out}"
    );
    // Escaped form (JSON of /api/doc): src=\"/img.png\" → escaped data URI.
    let out2 = crate::embed_local_images(r#"<img src=\"/img.png\" alt=\"d\">"#, &root);
    assert!(
        out2.contains(r#"src=\"data:image/png;base64,"#),
        "escaped image not embedded: {out2}"
    );
    // Hostile or missing: no replacement, string intact.
    for hostile in [
        r#"<img src="/../secret.png">"#, // traversal
        r#"<img src="/img.txt">"#,       // non-image extension
        r#"<img src="/absente.png">"#,   // missing file
    ] {
        assert_eq!(
            crate::embed_local_images(hostile, &root),
            hostile,
            "unexpected replacement: {hostile}"
        );
    }
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn vue_document_integre_les_images_locales_en_data_uri() {
    let app = app_avec_document("img");
    // Local image at the project root.
    std::fs::write(app.root.join("img.png"), b"PNG dummy").expect("write png");
    // Body referencing the image (absolute path server-side).
    std::fs::write(
        app.root.join("items").join("TST-0001.md"),
        "---\nid: TST-0001\nkind: requirement\ntitle: Freinage\nstatus: draft\ndoc: SRS\n---\n\n![drawing](/img.png)\n",
    )
    .expect("rewrite item");
    // The project cache is stale: invalidated then reloaded (write path).
    crate::invalidate_project(&app);
    let json = crate::doc_view_json(&app, "SRS").expect("doc json");
    assert!(
        json.contains(r#"src=\"/img.png\""#),
        "image not escaped in the JSON: {}",
        &json[..json.len().min(400)]
    );
    // Same composition as GET /api/doc/{id}: the JSON goes through
    // embed_local_images — the image becomes a data URI.
    let integree = crate::embed_local_images(&json, &app.root);
    assert!(
        integree.contains("data:image/png;base64,"),
        "local image not embedded in the document view"
    );
    // The route itself answers without error (response in the sink).
    get(&app, "/api/doc/SRS");
}

#[test]
fn item_create_refus_propres_avant_toute_ecriture() {
    let app = app_for("create-err");
    // Invalid JSON: explicit refusal before any side effect.
    let err = crate::item_create(&app, "not json").expect_err("invalid payload accepted");
    assert!(format!("{err}").contains("invalid payload"), "{err}");
    // Empty (or blank) title: "title is required" refusal.
    let err = crate::item_create(&app, r#"{"kind":"requirement","title":"   "}"#)
        .expect_err("empty title accepted");
    assert!(format!("{err}").contains("title is required"), "{err}");
    // No file was created: refusals stay side-effect free on disk.
    let n = std::fs::read_dir(app.root.join("items")).expect("items").count();
    assert_eq!(n, 1, "a creation refusal must write nothing");
    // The POST /api/item route answers 400 cleanly (never a panic),
    // response dropped in the TestRequest sink.
    route(
        &app,
        TestRequest::new()
            .with_method(Method::Post)
            .with_path("/api/item")
            .with_body("not json")
            .into(),
    );
    route(
        &app,
        TestRequest::new()
            .with_method(Method::Post)
            .with_path("/api/item")
            .with_body(r#"{"title":""}"#)
            .into(),
    );
}

#[test]
fn caches_partages_voient_l_objet_apres_creation() {
    let app = app_for("caches");
    // "Created" item: written to disk, the way the CLI subcommand
    // invoked by item_create does (unavailable from a unit test).
    std::fs::write(
        app.root.join("items").join("REQ-0002.md"),
        "---\nid: REQ-0002\nkind: requirement\ntitle: Secondary requirement\nstatus: draft\nrevision: 1\n---\n\nSecondary body.\n",
    )
    .expect("write item 2");
    // The typed item_create response carries the id: petgraph trace
    // and tantivy search see the item immediately.
    crate::caches_after_create(&app, r#"{"id":"REQ-0002"}"#);
    let imp = crate::trace::impact(&app, "id=REQ-0002").expect("impact");
    assert!(imp.contains("REQ-0002"), "item missing from the graph: {imp}");
    let hits = crate::search::search_all(&app, "q=Secondary").expect("search");
    assert!(hits.contains("REQ-0002"), "item missing from search: {hits}");
    // Response without a usable id: full rebuild, no panic
    // (rare path of caches_after_create).
    crate::caches_after_create(&app, "{}");
}

#[test]
fn load_app_peuple_index_et_etats_partages() {
    let root = std::env::temp_dir().join(format!("tsg-loadapp-{}", nanos_unique()));
    Project::init(&root, "Test", "TST").expect("init");
    std::fs::write(
        root.join("items").join("REQ-0001.md"),
        "---\nid: REQ-0001\nkind: requirement\ntitle: Braking\nstatus: draft\nrevision: 1\n---\n\nThe system must brake.\n",
    )
    .expect("write item");
    // load_app on a scaffolded project: the index fills at boot.
    let app = crate::load_app(root.clone()).expect("load_app");
    let total = {
        let idx = app.index.lock().expect("lock index");
        idx.query(&tessagraph_index::Query {
            limit: 100,
            ..Default::default()
        })
        .expect("query")
        .len()
    };
    assert_eq!(total, 1, "the index must see the item written before boot");
    // The shared search state is built at startup.
    let hits = crate::search::search_all(&app, "q=Braking").expect("search");
    assert!(hits.contains("REQ-0001"), "empty search at boot: {hits}");
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn route_body_typ_sert_le_corps_et_echoue_proprement() {
    let app = app_for("bodytyp");
    // The harness in-memory index is empty: a first GET on the item
    // triggers self-healing (index resync from disk).
    get(&app, "/api/item/REQ-0001");
    // Item body in Typst form: the route answers (response in the sink).
    get(&app, "/api/item/REQ-0001/body.typ");
    // Missing item: item_json fails → the route propagates the error (never a panic).
    let res = crate::handle_inner(
        &app,
        TestRequest::new()
            .with_method(Method::Get)
            .with_path("/api/item/NOPE-9999/body.typ")
            .into(),
        None,
    );
    assert!(res.is_err(), "body.typ of a missing item must fail");
}

#[test]
fn scan_projets_config_legacy_nom_quotes_et_ignores() {
    let base = std::env::temp_dir().join(format!("tsg-scan-{}", nanos_unique()));
    std::fs::create_dir_all(&base).expect("mkdir base");
    // Canonical project (.tessagraph/config.yaml created by the engine).
    let a = base.join("alpha");
    std::fs::create_dir_all(&a).expect("mkdir alpha");
    Project::init(&a, "Project Alpha", "TST").expect("init alpha");
    // Legacy project (.almcraft/config.yaml) with a quoted name.
    let b = base.join("beta");
    std::fs::create_dir_all(b.join(".almcraft")).expect("mkdir beta");
    std::fs::write(
        b.join(".almcraft").join("config.yaml"),
        "project: \"Name « quoted »\"\nkey: TST\n",
    )
    .expect("cfg beta");
    // Name in single quotes (canonical config).
    let d = base.join("delta");
    std::fs::create_dir_all(d.join(".tessagraph")).expect("mkdir delta");
    std::fs::write(
        d.join(".tessagraph").join("config.yaml"),
        "project: 'Single quotes'\nkey: TST\n",
    )
    .expect("cfg delta");
    // Directory without a `project:` line: the name falls back to the folder.
    let c = base.join("gamma");
    std::fs::create_dir_all(c.join(".tessagraph")).expect("mkdir gamma");
    std::fs::write(c.join(".tessagraph").join("config.yaml"), "key: TST\n").expect("cfg gamma");
    assert_eq!(crate::project_display_name(&c), "gamma", "fallback name");
    // Direct directory validation.
    assert!(crate::project_dir_valid(&a), "canonical project refused");
    assert!(crate::project_dir_valid(&b), "legacy project refused");
    assert!(
        !crate::project_dir_valid(&base.join("vide")),
        "no-config accepted"
    );
    // Ignored: no config, invalid slug, plain file.
    std::fs::create_dir_all(base.join("vide")).expect("mkdir vide");
    std::fs::create_dir_all(base.join("Sub_Reso")).expect("mkdir invalid slug");
    std::fs::write(base.join("file.txt"), "x").expect("write file");
    let projets = crate::scan_projects_dir(&base);
    let ids: Vec<String> = projets.iter().map(|(i, _)| i.clone()).collect();
    assert_eq!(
        ids,
        vec![
            "alpha".to_string(),
            "beta".to_string(),
            "delta".to_string(),
            "gamma".to_string()
        ],
        "scan filtered and sorted: {ids:?}"
    );
    for (id, name) in &projets {
        assert!(!name.is_empty(), "empty name for {id}");
    }
    // Quotes stripped from display names.
    assert_eq!(projets[1].1, "Name « quoted »", "double quotes");
    assert_eq!(projets[2].1, "Single quotes", "single quotes");
    std::fs::remove_dir_all(&base).ok();
}

#[test]
fn serve_projects_refuse_un_repertoire_sans_projet_valide() {
    let base = std::env::temp_dir().join(format!("tsg-serve-{}", nanos_unique()));
    std::fs::create_dir_all(&base).expect("mkdir base");
    // Empty directory: bail before any port opening.
    let err = crate::serve_projects(base.clone(), std::net::Ipv4Addr::LOCALHOST.into(), 0)
        .expect_err("empty directory accepted");
    assert!(
        format!("{err:#}").contains("no valid project"),
        "explicit message expected: {err:#}"
    );
    // Only subdirectories that are not projects.
    std::fs::create_dir_all(base.join("not-a-project")).expect("mkdir");
    assert!(
        crate::serve_projects(base.clone(), std::net::Ipv4Addr::LOCALHOST.into(), 0).is_err(),
        "directory without a valid project accepted"
    );
    std::fs::remove_dir_all(&base).ok();
}
