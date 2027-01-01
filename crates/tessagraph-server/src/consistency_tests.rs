//! What every client sees stays in step with the files, whoever writes them:
//! another request, the command line, an editor or a refused import.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use crate::{cached_project, App};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use tessagraph_core::store::Project;
use tessagraph_index::Index;
use tiny_http::{Method, TestRequest};

fn md(id: &str, title: &str, extra: &str) -> String {
    format!("---\nid: {id}\nkind: requirement\ntitle: {title}\nstatus: draft\nrevision: 1\n{extra}---\n\nBody of {id}.\n")
}

fn write_item(root: &Path, id: &str, title: &str, extra: &str) {
    std::fs::write(root.join(format!("items/{id}.md")), md(id, title, extra)).unwrap();
}

fn app() -> App {
    static N: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "tsg-consistency-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&root);
    Project::init(&root, "Test", "TST").unwrap();
    std::fs::create_dir_all(root.join(".tessagraph/docs")).unwrap();
    write_item(&root, "REQ-0001", "Braking", "owner: ana\n");
    let project = Project::load(&root).unwrap();
    let mut index = Index::open(&root.join(Index::DEFAULT_PATH), &project.root).unwrap();
    index.sync().unwrap();
    App::new(index, project, Default::default()).unwrap()
}

fn send(app: &App, method: Method, path: &str, body: &Value) {
    let body: &'static str = Box::leak(body.to_string().into_boxed_str());
    let request = TestRequest::new()
        .with_method(method)
        .with_path(path)
        .with_body(body);
    crate::handle_inner(app, request.into(), None).unwrap();
}

fn items(app: &App, query: &str) -> Value {
    serde_json::from_str(&crate::list_items(app, query).unwrap()).unwrap()
}

fn item(app: &App, id: &str) -> Value {
    serde_json::from_str(&crate::item_json(app, id, true).unwrap()).unwrap()
}

#[test]
fn an_edit_made_outside_the_server_reaches_every_view() {
    let app = app();
    write_item(&app.root, "REQ-0001", "Emergency", "context: AEB\n");
    write_item(
        &app.root,
        "REQ-0002",
        "Second",
        "links:\n  - rel: derived_from\n    to: REQ-0001\n",
    );
    std::thread::sleep(std::time::Duration::from_millis(1_050));
    assert_eq!(cached_project(&app).unwrap().items["REQ-0001"].title, "Emergency");
    let grid = items(&app, "");
    assert_eq!(grid["total"], 2);
    assert_eq!(grid["items"][0]["title"], "Emergency");
    assert_eq!(grid["items"][0]["context"], "AEB");
    assert_eq!(item(&app, "REQ-0001")["context"], "AEB");
    assert!(crate::search::search_all(&app, "q=Emergency")
        .unwrap()
        .contains("REQ-0001"));
    assert!(crate::trace::impact(&app, "id=REQ-0001")
        .unwrap()
        .contains("REQ-0002"));

    // A file caught half written: the last valid state is served, writes refuse.
    std::fs::write(app.root.join("items/REQ-0002.md"), "---\nid: REQ").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1_050));
    assert_eq!(items(&app, "")["total"], 2);
    assert!(crate::patch_item(&app, "REQ-0001", &json!({"title": "x"})).is_err());

    // And an item removed outside disappears.
    std::fs::remove_file(app.root.join("items/REQ-0002.md")).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1_050));
    assert_eq!(items(&app, "")["total"], 1);
    std::fs::remove_dir_all(&app.root).unwrap();
}

#[test]
fn simultaneous_edits_of_two_fields_both_survive() {
    let app = app();
    let patches = [
        json!({"title": "New title", "base_revision": 1}),
        json!({"owner": "ben", "base_revision": 1}),
        json!({"section": "2. Safety", "base_revision": 1}),
        json!({"body_md": "New body", "base_revision": 1}),
    ];
    std::thread::scope(|s| {
        for patch in &patches {
            let app = &app;
            s.spawn(move || send(app, Method::Patch, "/api/item/REQ-0001", patch));
        }
    });
    let saved = &Project::load(&app.root).unwrap().items["REQ-0001"];
    assert_eq!(
        (saved.title.as_str(), saved.owner.as_str(), saved.section.as_str()),
        ("New title", "ben", "2. Safety")
    );
    assert_eq!(saved.body.trim(), "New body");
    assert_eq!(saved.revision, 5);
    // The answer has left: a reader sees the edit at once.
    assert_eq!(item(&app, "REQ-0001")["body_md"], "New body");
    std::fs::remove_dir_all(&app.root).unwrap();
}

#[test]
fn a_save_sent_again_is_not_a_conflict() {
    let app = app();
    let patch = json!({"title": "Once", "context": "aeb", "body_md": "B\n", "base_revision": 1});
    for _ in 0..2 {
        crate::patch_item(&app, "REQ-0001", &patch).unwrap();
    }
    assert_eq!(item(&app, "REQ-0001")["revision"], 2);
    let other = json!({"title": "Other", "base_revision": 1});
    assert!(crate::patch_item(&app, "REQ-0001", &other).is_err());
    std::fs::remove_dir_all(&app.root).unwrap();
}

#[test]
fn trash_follows_the_real_files_and_keeps_the_discussions() {
    let app = app();
    app.index
        .lock()
        .unwrap()
        .add_comment("REQ-0001", "ana", "why?", None)
        .unwrap();
    // An item outside the default place, a document, a table and its metadata.
    std::fs::create_dir_all(app.root.join("items/brakes")).unwrap();
    std::fs::write(
        app.root.join("items/brakes/REQ-0002.md"),
        md("REQ-0002", "Deep", ""),
    )
    .unwrap();
    std::fs::write(
        app.root.join(".tessagraph/docs/SRS.yaml"),
        "id: SRS\ntitle: Kept\n",
    )
    .unwrap();
    std::fs::create_dir_all(app.root.join("tables")).unwrap();
    std::fs::write(
        app.root.join("tables/io.csv"),
        "id,kind,title\nREQ-0009,requirement,Row\n",
    )
    .unwrap();
    std::fs::write(app.root.join("tables/io.meta.yaml"), "title: IO\n").unwrap();
    crate::refresh_app_states(&app).unwrap();

    assert!(
        crate::trash_move(&app, "item", "REQ-0009").is_err(),
        "a table row"
    );
    let entries = [("item", "REQ-0002"), ("doc", "SRS"), ("table", "io")];
    for (kind, id) in entries {
        crate::trash_move(&app, kind, id).unwrap();
    }
    assert_eq!(items(&app, "")["total"], 1);
    let list = crate::trash_list(&app).unwrap();
    assert_eq!(list["items"].as_array().unwrap().len(), 3, "{list}");
    for (kind, id) in entries {
        crate::trash_restore(&app, kind, id).unwrap();
    }
    assert_eq!(items(&app, "")["total"], 3);
    assert!(
        app.root.join("items/brakes/REQ-0002.md").is_file(),
        "back in place"
    );
    assert!(!app.root.join("trash/item/REQ-0002.origin").exists());
    assert!(app.root.join("tables/io.meta.yaml").is_file());
    assert_eq!(app.index.lock().unwrap().threads("REQ-0001").unwrap().len(), 1);

    // A flat item keeps its place too: the layout may change in the meantime.
    crate::trash_move(&app, "item", "REQ-0001").unwrap();
    let origin = std::fs::read_to_string(app.root.join("trash/item/REQ-0001.origin")).unwrap();
    assert_eq!(origin, "items/REQ-0001.md");
    crate::trash_restore(&app, "item", "REQ-0001").unwrap();
    assert!(app.root.join("items/REQ-0001.md").is_file());

    // Restoring what would break the project leaves it in the trash.
    crate::trash_move(&app, "table", "io").unwrap();
    write_item(&app.root, "REQ-0009", "Same id", "");
    assert!(crate::trash_restore(&app, "table", "io").is_err());
    assert!(app.root.join("trash/table/io.csv").is_file());
    assert_eq!(items(&app, "")["total"], 3);
    std::fs::remove_dir_all(&app.root).unwrap();
}

#[test]
fn a_title_edit_keeps_the_rest_of_the_document() {
    let app = app();
    std::fs::write(
        app.root.join(".tessagraph/docs/SRS.yaml"),
        "id: SRS\ntitle: Old\nstatus: approved\nattrs:\n  context: AEB\nparts:\n  - type: heading\n    title: Scope\n",
    )
    .unwrap();
    let before: Value = serde_json::from_str(&crate::doc_spec_json(&app, "SRS").unwrap()).unwrap();
    crate::save_doc_spec(&app, "SRS", r#"{"id":"SRS","title":"New"}"#).unwrap();
    let after: Value = serde_json::from_str(&crate::doc_spec_json(&app, "SRS").unwrap()).unwrap();
    assert_eq!(after["spec"]["title"], "New");
    for key in ["status", "attrs", "parts", "cards"] {
        assert_eq!(after["spec"][key], before["spec"][key], "{key}");
    }
    std::fs::remove_dir_all(&app.root).unwrap();
}

#[test]
fn a_refused_import_leaves_the_former_table() {
    let app = app();
    let csv = app.root.join("tables/io.csv");
    std::fs::create_dir_all(app.root.join("tables")).unwrap();
    let former = "id,kind,title\nREQ-0009,requirement,Row\n";
    std::fs::write(&csv, former).unwrap();
    crate::refresh_app_states(&app).unwrap();
    let project = Project::load(&app.root).unwrap();
    let doc = project.config.doc("SRS").unwrap().clone();
    // This workbook holds the ids of the project: they would exist twice.
    let duplicate = tessagraph_core::xlsx::export_doc(&project, &doc).unwrap();
    for body in [b"PK not a workbook".as_slice(), &duplicate] {
        assert!(crate::import_xlsx_core(&app, "io", body).is_err());
        assert_eq!(std::fs::read_to_string(&csv).unwrap(), former);
    }
    let huge = vec![b'P'; 10 * 1024 * 1024 + 1];
    assert!(crate::import_xlsx_route(&app, "name=io", &huge).is_err());
    assert_eq!(std::fs::read_to_string(&csv).unwrap(), former);
    assert_eq!(items(&app, "")["total"], 2);
    std::fs::remove_dir_all(&app.root).unwrap();
}

#[test]
fn an_update_that_stopped_half_way_is_done_again_in_full() {
    let app = app();
    write_item(&app.root, "REQ-0002", "Lamp", "");
    crate::refresh_app_states(&app).unwrap();
    // An index that refuses the new item stops the update.
    let broken = Index::open_memory(&app.root).unwrap();
    broken.connection().execute_batch("DROP TABLE items").unwrap();
    let index = std::mem::replace(&mut *app.index.lock().unwrap(), broken);
    write_item(&app.root, "REQ-0003", "Horn", "");
    assert!(crate::refresh_app_states(&app).is_err());
    *app.index.lock().unwrap() = index;
    // What a half-done update can leave: states of a version that is gone.
    let mut gone = Project::load(&app.root).unwrap();
    gone.items.clear();
    *app.trace.write().unwrap() = crate::trace::TraceState::from_project(&gone);
    *app.search.write().unwrap() =
        std::sync::Arc::new(crate::search::SearchState::from_project(&gone).unwrap());
    cached_project(&app).unwrap();
    assert!(crate::trace::impact(&app, "id=REQ-0002").is_ok());
    let found = crate::search::search_all(&app, "q=Lamp").unwrap();
    assert!(found.contains("REQ-0002"), "{found}");
    std::fs::remove_dir_all(&app.root).unwrap();
}

#[test]
fn totals_and_bodies_match_the_document_view() {
    let app = app();
    std::fs::create_dir_all(app.root.join("tables")).unwrap();
    std::fs::write(
        app.root.join("tables/io.csv"),
        "id,kind,title,body\nREQ-0009,requirement,Row,Text of the row\n",
    )
    .unwrap();
    write_item(&app.root, "REQ-0002", "a---b", "");
    crate::refresh_app_states(&app).unwrap();
    // The three are in the document through their kind alone.
    let grid = items(&app, "doc=srs&limit=2");
    assert_eq!(grid["items"].as_array().unwrap().len(), 2);
    assert_eq!(grid["total"], 3);
    assert!(grid["items"][0].get("body_md").is_none());
    let grid = items(&app, "bodies=1");
    assert_eq!(grid["items"][0]["body_md"], "Body of REQ-0001.");
    assert_eq!(item(&app, "REQ-0009")["body_md"], "Text of the row");
    assert_eq!(item(&app, "REQ-0002")["body_md"], "Body of REQ-0002.");
    std::fs::remove_dir_all(&app.root).unwrap();
}

#[test]
fn live_events_are_sent_as_they_were_framed() {
    use std::io::Read;
    let hub = crate::Hub::default();
    let (_id, rx, _) = hub.subscribe_at("ana".into(), None);
    hub.publish(r#"{"type":"edit"}"#.into());
    let mut stream = crate::SseStream {
        still_open: None,
        checked: std::time::Instant::now(),
        rx,
        buf: Vec::new(),
        pos: 0,
        primed: true,
    };
    let mut out = [0u8; 256];
    let n = stream.read(&mut out).unwrap();
    assert_eq!(
        std::str::from_utf8(&out[..n]).unwrap(),
        "id: 1\ndata: {\"type\":\"edit\"}\n\n"
    );
}

#[test]
fn events_are_numbered_in_the_order_they_are_sent() {
    let hub = crate::Hub::default();
    let (_id, rx, _) = hub.subscribe_at("ana".into(), None);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| (0..50).for_each(|_| hub.publish("{}".into())));
        }
    });
    let ids = |frames: Vec<String>| -> Vec<u64> {
        frames
            .iter()
            .map(|f| f[4..f.find('\n').unwrap()].parse().unwrap())
            .collect()
    };
    let expected: Vec<u64> = (1..=400).collect();
    assert_eq!(ids(rx.try_iter().collect()), expected);
    assert_eq!(ids(hub.since(0)), expected);
}

#[test]
fn a_statement_always_comes_with_its_own_revision() {
    let app = app();
    cached_project(&app).unwrap();
    // The index is ahead of the project that the server holds.
    let path = app.root.join("items/REQ-0001.md");
    std::fs::write(
        &path,
        md("REQ-0001", "Newer", "")
            .replace("revision: 1", "revision: 2")
            .replace("Body", "New body"),
    )
    .unwrap();
    app.index.lock().unwrap().sync().unwrap();
    let grid = items(&app, "bodies=1")["items"][0].clone();
    for seen in [grid, item(&app, "REQ-0001")] {
        let new = seen["revision"] == json!(2);
        assert_eq!(
            seen["body_md"].as_str().unwrap().starts_with("New body"),
            new,
            "{seen}"
        );
        assert_eq!(seen["title"] == json!("Newer"), new, "{seen}");
    }
}

#[cfg(unix)]
#[test]
fn a_change_behind_a_linked_file_or_during_the_start_is_seen() {
    let app = app();
    let source = app.root.join("source.md");
    std::fs::write(&source, md("REQ-0002", "Linked", "")).unwrap();
    std::os::unix::fs::symlink(&source, app.root.join("items/REQ-0002.md")).unwrap();
    crate::refresh_app_states(&app).unwrap();
    std::fs::write(&source, md("REQ-0002", "Linked and changed", "")).unwrap();
    crate::refresh_app_states(&app).unwrap();
    assert_eq!(item(&app, "REQ-0002")["title"], "Linked and changed");

    // The stamps of a start are those of the files before they were read.
    let before = crate::state::Files::of(&app.root).unwrap();
    let project = Project::load(&app.root).unwrap();
    let started = App::new(Index::open_memory(&app.root).unwrap(), project, before).unwrap();
    write_item(&app.root, "REQ-0001", "Changed meanwhile", "");
    std::thread::sleep(std::time::Duration::from_millis(1_100));
    assert_eq!(
        cached_project(&started).unwrap().items["REQ-0001"].title,
        "Changed meanwhile"
    );
}

#[test]
fn a_document_type_stays_in_its_folder() {
    let app = app();
    for id in ["../config", "a/b", ""] {
        assert!(crate::save_doctype(&app, id, r#"{"id":"x","label":"x","template":"spec"}"#).is_err());
    }
    crate::save_doctype(&app, "safety", r#"{"id":"x","label":"x","template":"spec"}"#).unwrap();
}

/// Every state that follows the edits, compared with the one built from the
/// files alone.
fn assert_like_new(app: &App) {
    let project = Project::load(&app.root).unwrap();
    let mut index = Index::open_memory(&app.root).unwrap();
    index.sync().unwrap();
    let fresh = App::new(index, project, Default::default()).unwrap();
    assert_eq!(
        cached_project(app).unwrap().items,
        cached_project(&fresh).unwrap().items
    );
    let sorted = |app: &App| {
        let mut v: Value = serde_json::from_str(&crate::trace::analysis(app, "").unwrap()).unwrap();
        v["orphans"]
            .as_array_mut()
            .unwrap()
            .sort_by_key(|id| id.to_string());
        v
    };
    assert_eq!(sorted(app), sorted(&fresh));
    for ask in [
        |app: &App| crate::bootstrap(app).unwrap(),
        |app: &App| crate::list_items(app, "bodies=1").unwrap(),
        |app: &App| crate::list_items(app, "doc=srs").unwrap(),
        |app: &App| crate::doc_view_json(app, "SRS").unwrap(),
        |app: &App| crate::doc_spec_json(app, "SRS").unwrap(),
        |app: &App| crate::schema_json(app),
    ] {
        assert_eq!(ask(app), ask(&fresh));
    }
    for word in ["Braking", "Lamp", "Horn", "Row", "must"] {
        let found = |app: &App| {
            let v: Value =
                serde_json::from_str(&crate::search::search_all(app, &format!("q={word}")).unwrap()).unwrap();
            let mut ids: Vec<String> = v["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["id"].to_string())
                .collect();
            ids.sort();
            ids
        };
        assert_eq!(found(app), found(&fresh), "{word}");
    }
}

#[test]
fn following_each_change_gives_the_state_of_a_new_start() {
    let app = app();
    let link = "links:\n  - rel: derived_from\n    to: REQ-0001\n";
    write_item(&app.root, "REQ-0002", "Lamp", link);
    write_item(
        &app.root,
        "REQ-0003",
        "Horn",
        "doc: SRS\nattrs:\n  priority: must\n",
    );
    crate::refresh_app_states(&app).unwrap();
    assert_like_new(&app);
    // Edits: the document, the state, an attribute, the links.
    for (id, patch) in [
        (
            "REQ-0002",
            json!({"title": "Horn", "attrs": {"priority": "must"}}),
        ),
        (
            "REQ-0003",
            json!({"status": "in_review", "attrs": {"priority": ""}}),
        ),
        (
            "REQ-0002",
            json!({"links": [{"rel": "derived_from", "to": "REQ-0003"}]}),
        ),
    ] {
        crate::patch_item(&app, id, &patch).unwrap();
        assert_like_new(&app);
    }
    // The target of a link leaves and returns; a table comes and goes.
    crate::trash_move(&app, "item", "REQ-0003").unwrap();
    assert_like_new(&app);
    crate::item_create(&app, r#"{"kind":"testcase","title":"Lamp","doc":"SRS"}"#).unwrap();
    assert_like_new(&app);
    crate::trash_restore(&app, "item", "REQ-0003").unwrap();
    assert_like_new(&app);
    std::fs::create_dir_all(app.root.join("tables")).unwrap();
    let csv = app.root.join("tables/io.csv");
    for rows in ["REQ-0009,requirement,Row\n", "REQ-0009,requirement,Lamp\n", ""] {
        std::fs::write(&csv, format!("id,kind,title\n{rows}")).unwrap();
        crate::refresh_app_states(&app).unwrap();
        assert_like_new(&app);
    }
    std::fs::remove_dir_all(&app.root).unwrap();
}

#[test]
fn a_large_project_is_looked_at_in_the_background() {
    let app = std::sync::Arc::new(app());
    app.watch();
    app.pretend_large(true);
    write_item(&app.root, "REQ-0002", "Lamp", "");
    let started = std::time::Instant::now();
    while cached_project(&app).unwrap().items.len() == 1 {
        assert!(started.elapsed().as_secs() < 20, "never followed");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // Its own writes do not wait for a look, and an item created outside is
    // found by its identifier.
    app.pretend_large(true);
    crate::patch_item(&app, "REQ-0001", &json!({"title": "Horn"})).unwrap();
    assert_eq!(item(&app, "REQ-0001")["title"], "Horn");
    write_item(&app.root, "REQ-0003", "Row", "");
    send(&app, Method::Get, "/api/item/REQ-0003", &json!({}));
    assert_eq!(item(&app, "REQ-0003")["title"], "Row");
    std::fs::remove_dir_all(&app.root).unwrap();
}

#[test]
fn a_large_project_writes_from_what_the_files_hold() {
    let app = std::sync::Arc::new(app());
    app.watch();
    // Neither item file is looked at when these requests come.
    let large = || app.pretend_large(false);
    // Created by a command: its two identifiers are taken.
    large();
    {
        let _lock = Project::lock(&app.root).unwrap();
        write_item(&app.root, "TC-0001", "Lamp", "pid: TST-0041\n");
    }
    let new = r#"{"kind":"requirement","title":"Horn","doc":"SRS"}"#;
    let id: Value = serde_json::from_str(&crate::item_create(&app, new).unwrap()).unwrap();
    let project = cached_project(&app).unwrap();
    let pid = project.items[id["id"].as_str().unwrap()].pid.clone();
    assert!(pid.ends_with("-0042"), "{pid}");
    // Its own creations follow each other without a look.
    large();
    write_item(&app.root, "REQ-0100", "Row", "");
    crate::item_create(&app, new).unwrap();
    assert!(!cached_project(&app).unwrap().items.contains_key("REQ-0100"));

    // A baseline freezes the files of now.
    send(&app, Method::Post, "/api/baselines", &json!({"name": "BL-1"}));
    let baselines = std::fs::read_dir(app.root.join(".tessagraph/baselines")).unwrap();
    let text: String = baselines
        .map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap())
        .collect();
    assert!(text.contains("REQ-0100"), "{text}");

    // The rules are those of the configuration of now.
    large();
    let config = Project::config_path(&app.root);
    let text = std::fs::read_to_string(&config).unwrap();
    std::fs::write(&config, text.replace("id: SRS", "id: SRS2")).unwrap();
    crate::patch_item(&app, "REQ-0001", &json!({"title": "Horn"})).unwrap();
    assert!(cached_project(&app).unwrap().config.doc("SRS2").is_some());
    std::fs::remove_dir_all(&app.root).unwrap();
}

#[test]
fn only_a_taken_name_makes_a_creation_start_again() {
    use anyhow::Context;
    let failed = |kind: std::io::ErrorKind| {
        let failure: std::io::Result<()> = Err(kind.into());
        failure.context("cannot create item REQ-0001").unwrap_err()
    };
    assert!(crate::is_taken(&failed(std::io::ErrorKind::AlreadyExists)));
    assert!(!crate::is_taken(&failed(std::io::ErrorKind::PermissionDenied)));
}

#[cfg(unix)]
#[test]
fn files_that_cannot_be_reached_are_not_gone() {
    use std::os::unix::fs::PermissionsExt;
    let app = app();
    // A link that leads to itself is no item, as at a start.
    std::os::unix::fs::symlink("REQ-0009.md", app.root.join("items/REQ-0009.md")).unwrap();
    crate::refresh_app_states(&app).unwrap();
    // No file can have this name: an error, not an absence.
    let long = app.root.join("items").join("x".repeat(400));
    assert!(crate::state::settle(&app, &[long]).is_err());

    let items = app.root.join("items");
    std::fs::set_permissions(&items, std::fs::Permissions::from_mode(0o000)).unwrap();
    // Nothing is closed to the administrator.
    if std::fs::read_dir(&items).is_err() {
        assert!(crate::refresh_app_states(&app).is_err());
        assert!(crate::patch_item(&app, "REQ-0001", &json!({"title": "Horn"})).is_err());
    }
    assert_eq!(cached_project(&app).unwrap().items.len(), 1);
    std::fs::set_permissions(&items, std::fs::Permissions::from_mode(0o755)).unwrap();
    crate::patch_item(&app, "REQ-0001", &json!({"title": "Horn"})).unwrap();
    std::fs::remove_dir_all(&app.root).unwrap();
}

#[test]
fn a_table_and_a_search_show_one_version() {
    let app = app();
    let held = crate::state::current(&app).unwrap();
    crate::item_create(&app, r#"{"kind":"requirement","title":"Horn","doc":"SRS"}"#).unwrap();
    let now = crate::state::current(&app).unwrap();
    assert_eq!((held.searcher.num_docs(), now.searcher.num_docs()), (1, 2));
    // The graph is ahead of the project for the time of an update.
    app.trace.write().unwrap().remove_item("REQ-0001");
    let table = crate::trace::linked(&app, "kind=requirement").unwrap();
    let table: Value = serde_json::from_str(&table).unwrap();
    assert_eq!(table["total"], 1);
    assert_eq!(table["items"].as_array().unwrap().len(), 1);
    std::fs::remove_dir_all(&app.root).unwrap();
}

#[test]
fn a_version_that_a_reader_holds_never_changes() {
    let app = app();
    let held = cached_project(&app).unwrap();
    crate::patch_item(&app, "REQ-0001", &json!({"title": "Horn"})).unwrap();
    assert_eq!(held.items["REQ-0001"].title, "Braking");
    assert_eq!(cached_project(&app).unwrap().items["REQ-0001"].title, "Horn");
}

#[test]
fn a_link_target_is_proposed_by_its_identifier_or_its_words() {
    let app = app();
    for n in 100..150 {
        write_item(&app.root, &format!("REQ-0{n}"), "Lamp", "");
    }
    write_item(&app.root, "TC-0001", "Braking distance", "");
    crate::refresh_app_states(&app).unwrap();
    let ids = |typed: &str| -> Vec<String> {
        let v: Value =
            serde_json::from_str(&crate::search::suggest(&app, &format!("q={typed}")).unwrap()).unwrap();
        let rows = v["rows"].as_array().unwrap();
        rows.iter()
            .map(|r| r["id"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(ids("req-014")[..2], ["REQ-0140", "REQ-0141"]);
    assert_eq!(ids("req-").len(), 20);
    write_item(&app.root, "sw-0001", "Row", "");
    crate::refresh_app_states(&app).unwrap();
    assert_eq!(ids("sw-0"), ["sw-0001"]);
    assert_eq!(ids("SW-0"), ["sw-0001"]);
    let mut found = ids("braking");
    found.sort();
    assert_eq!(found, ["REQ-0001", "TC-0001"]);
    assert!(ids("%22half").is_empty());
    assert!(ids("").is_empty());
}

#[test]
fn the_traceability_table_shows_both_directions_and_the_gaps() {
    let app = app();
    let links =
        "links:\n- {rel: covers, to: REQ-0100}\n- {rel: checks, to: REQ-0100}\n- {rel: covers, to: GONE-1}\n";
    write_item(&app.root, "REQ-0100", "Linked", "");
    write_item(&app.root, "REQ-0101", "Alone", "");
    let test = |links: &str| {
        let text = md("TC-0100", "Test", links).replace("kind: requirement", "kind: testcase");
        std::fs::write(app.root.join("items/TC-0100.md"), text).unwrap();
    };
    test(links);
    crate::refresh_app_states(&app).unwrap();
    let ask = |q: &str| -> Value { serde_json::from_str(&crate::trace::linked(&app, q).unwrap()).unwrap() };
    let row = |v: &Value, id: &str| {
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == id)
            .cloned()
    };

    let all = ask("kind=requirement&others=testcase");
    let one = row(&all, "REQ-0100").unwrap();
    assert_eq!(one["title"], "Linked");
    assert_eq!(one["linked"].as_array().unwrap().len(), 1);
    assert_eq!(one["linked"][0]["id"], "TC-0100");
    assert_eq!(row(&all, "REQ-0101").unwrap()["linked"], serde_json::json!([]));
    assert_eq!(
        row(&ask("kind=testcase&others=requirement"), "TC-0100").unwrap()["linked"][0]["id"],
        "REQ-0100"
    );

    let gaps = ask("kind=requirement&others=testcase&missing=1");
    assert_eq!(gaps["total"], all["missing"]);
    assert!(row(&gaps, "REQ-0100").is_none() && row(&gaps, "REQ-0101").is_some());
    let page = ask("kind=requirement&others=testcase&limit=1&offset=1");
    assert_eq!(page["total"], all["total"]);
    assert_eq!(page["items"], serde_json::json!([all["items"][1]]));

    // The link leaves: so does the neighbour.
    test("");
    crate::refresh_app_states(&app).unwrap();
    assert!(row(&ask("kind=requirement&others=testcase&missing=1"), "REQ-0100").is_some());
    assert!(crate::trace::linked(&app, "others=testcase").is_err());
}

/// A newer version takes over the project while this server runs.
#[test]
fn a_project_that_moved_to_a_newer_format_is_no_longer_written() {
    let app = app();
    let patch = |title: &str| {
        let body = json!({"title": title});
        send(&app, Method::Patch, "/api/item/REQ-0001", &body);
        std::fs::read_to_string(app.root.join("items/REQ-0001.md")).unwrap()
    };
    assert!(patch("Horn").contains("title: Horn"));
    let config = Project::config_path(&app.root);
    let text = std::fs::read_to_string(&config).unwrap();
    std::fs::write(&config, format!("format: 99\n{text}")).unwrap();
    assert!(!patch("Lamp").contains("Lamp"));
    assert!(Project::load(&app.root)
        .unwrap_err()
        .to_string()
        .contains("cannot open"));
    // What was served before still is.
    assert_eq!(item(&app, "REQ-0001")["title"], "Horn");
    std::fs::write(&config, text).unwrap();
    assert!(patch("Lamp").contains("title: Lamp"));
    std::fs::remove_dir_all(&app.root).unwrap();
}

#[test]
fn the_settings_of_a_large_project_show_at_once() {
    let app = std::sync::Arc::new(app());
    app.watch();
    app.pretend_large(false);
    write_item(&app.root, "REQ-0002", "Lamp", "");
    send(&app, Method::Put, "/api/settings", &json!({"accent": "plum"}));
    let settings: Value = serde_json::from_str(&crate::settings_json(&app).unwrap()).unwrap();
    assert_eq!(settings["accent"], "plum");
    let mut schema: Value = serde_json::from_str(&crate::schema_json(&app)).unwrap();
    schema["types"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "lamp", "label": "Lamp", "prefix": "LMP"}));
    send(&app, Method::Put, "/api/schema", &schema);
    let boot: Value = serde_json::from_str(&crate::bootstrap(&app).unwrap()).unwrap();
    let kinds = boot["kinds"].as_array().unwrap();
    assert!(kinds.iter().any(|k| k["prefix"] == "LMP"), "{boot}");
    // Neither read the objects again.
    assert!(!cached_project(&app).unwrap().items.contains_key("REQ-0002"));
}
