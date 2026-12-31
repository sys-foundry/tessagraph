//! Decisions taken in the web interface, and links whose target has changed.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use serde_json::{json, Value};
use tessagraph_core::store::Project;
use tessagraph_index::Index;
use tiny_http::{Method, TestRequest};

use crate::{add_approval, comments_json, link_state, patch_item, suspects_json, App};

fn app(tag: &str) -> App {
    let root = std::env::temp_dir().join(format!("tsg-review-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    Project::init(&root, "Test", "TST").unwrap();
    for (id, kind) in [
        ("REQ-0001", "requirement"),
        ("TC-0001", "testcase"),
        ("TC-0002", "testcase"),
    ] {
        std::fs::write(
            root.join("items").join(format!("{id}.md")),
            format!("---\nid: {id}\nkind: {kind}\ntitle: {id}\nstatus: draft\nrevision: 1\n---\n\nText of {id}.\n"),
        )
        .unwrap();
    }
    let project = Project::load(&root).unwrap();
    let mut index = Index::open_memory(&project.root).unwrap();
    index.sync().unwrap();
    App::new(index, project, Default::default()).unwrap()
}

fn value(text: String) -> Value {
    serde_json::from_str(&text).unwrap()
}

fn patch(app: &App, id: &str, patch: Value) {
    patch_item(app, id, &patch).unwrap();
    crate::invalidate_project(app);
}

fn state(app: &App) -> Value {
    value(link_state::states(app, "REQ-0001").unwrap())["rows"].clone()
}

fn suspects(app: &App) -> Value {
    value(suspects_json(app).unwrap())
}

/// A link raises the revision of its source: the digest of the decision tells
/// that apart from a change of the text.
#[test]
fn a_decision_keeps_the_digest_of_the_text_it_is_about() {
    use tessagraph_core::model::Accepted;
    let app = app("content");
    let decision = json!({"item": "REQ-0001", "meaning": "approved", "revision": 1});
    add_approval(&app, &decision).unwrap();
    let decided = || -> Accepted {
        let seen = value(comments_json(&app, "REQ-0001").unwrap());
        seen["approvals"][0]["content"].as_str().unwrap().parse().unwrap()
    };
    let now = || Accepted::of(crate::cached_project(&app).unwrap().get("REQ-0001").unwrap());
    assert_eq!(decided(), now());

    let links = json!([{"rel": "verified_by", "to": "TC-0001"}]);
    patch(&app, "REQ-0001", json!({"links": links, "base_revision": 1}));
    assert_eq!((decided().revision, now().revision), (1, 2));
    assert_eq!(decided().digest, now().digest);

    patch(&app, "REQ-0001", json!({"title": "Other", "base_revision": 2}));
    assert_ne!(decided().digest, now().digest);
}

#[test]
fn a_decision_reaches_the_approvals_and_the_sealed_file() {
    let app = app("decision");
    let decide = |meaning: &str, revision: u32| {
        add_approval(
            &app,
            &json!({"item": "REQ-0001", "actor": "zoe", "meaning": meaning, "revision": revision}),
        )
        .map_err(|e| e.to_string())
    };
    decide("Approved", 1).unwrap();
    let seen = value(comments_json(&app, "REQ-0001").unwrap());
    assert_eq!(seen["approvals"][0]["meaning"], "approved");
    let sealed = value(crate::dossier_json(&app).unwrap());
    assert_eq!(sealed["counts"]["decided"], 1);

    assert!(decide("maybe", 1).unwrap_err().contains("unknown decision"));
    patch(&app, "REQ-0001", json!({"title": "Other", "base_revision": 1}));
    for stale in [0, 1, 3] {
        assert!(
            decide("approved", stale)
                .unwrap_err()
                .contains("is at revision 2"),
            "{stale}"
        );
    }
    decide("rejected", 2).unwrap();
    let unknown = json!({"item": "REQ-9999", "meaning": "approved", "revision": 1});
    assert!(add_approval(&app, &unknown).is_err());
}

#[test]
fn a_link_made_here_follows_its_target() {
    let app = app("link");
    let to = |ids: &[&str]| {
        let links: Vec<Value> = ids
            .iter()
            .map(|id| json!({"rel": "verified_by", "to": id}))
            .collect();
        json!({ "links": links })
    };
    patch(&app, "REQ-0001", to(&["TC-0001"]));
    assert_eq!(state(&app)[0]["state"], "accepted");
    assert_eq!(suspects(&app)["total"], 0);

    patch(&app, "TC-0001", json!({"body_md": "New steps."}));
    assert_eq!(state(&app)[0]["state"], "changed");
    assert_eq!(suspects(&app)["total"], 1);
    // Another link, or another edit of the source, does not clear the warning.
    patch(&app, "REQ-0001", to(&["TC-0001", "TC-0002"]));
    patch(&app, "REQ-0001", json!({"title": "Other"}));
    let rows = state(&app);
    assert_eq!(
        (&rows[0]["state"], &rows[1]["state"]),
        (&json!("changed"), &json!("accepted"))
    );

    let accept = |to: &str, seen: &str| {
        let body = json!({"item": "REQ-0001", "rel": "verified_by", "to": to, "seen": seen, "actor": "zoe"});
        let answer = link_state::accept(&app, &body.to_string());
        crate::invalidate_project(&app);
        answer.map_err(|e| e.to_string())
    };
    let read = rows[0]["current"].as_str().unwrap().to_string();
    patch(&app, "TC-0001", json!({"body_md": "Newer steps."}));
    assert!(accept("TC-0001", &read)
        .unwrap_err()
        .contains("has changed since you read it"));
    let read = state(&app)[0]["current"].as_str().unwrap().to_string();
    let done = value(accept("TC-0001", &read).unwrap());
    assert_eq!(done["revision"], 5);
    assert_eq!(state(&app)[0]["state"], "accepted");
    assert_eq!(suspects(&app)["total"], 0);
    // Again: nothing to change, no new revision.
    assert_eq!(value(accept("TC-0001", &read).unwrap())["revision"], 5);
    assert!(accept("REQ-0001", &read).unwrap_err().contains("has no link"));

    let history = value(crate::history_json(&app, "REQ-0001").unwrap());
    assert_eq!(history["revisions"][0]["actor"], "zoe");
    assert_eq!(history["revisions"][0]["changes"], 1);

    let file = app.root.join("items/TC-0001.md");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replace("status: draft", "status: obsolete")).unwrap();
    crate::invalidate_project(&app);
    assert!(accept("TC-0001", &read)
        .unwrap_err()
        .contains("nothing to accept"));
}

#[test]
fn a_link_written_by_hand_is_announced_as_not_checked() {
    let app = app("hand");
    let file = app.root.join("items/REQ-0001.md");
    let text = std::fs::read_to_string(&file).unwrap();
    let text = text.replace(
        "revision: 1\n",
        "revision: 1\nlinks:\n- rel: verified_by\n  to: TC-0001\n",
    );
    std::fs::write(&file, text).unwrap();
    crate::invalidate_project(&app);
    assert_eq!(state(&app)[0]["state"], "unrecorded");
    assert_eq!(suspects(&app)["total"], 0);
    assert_eq!(suspects(&app)["unrecorded"], json!({"files": 1, "tables": 0}));
}

#[test]
fn the_routes_answer() {
    let app = app("routes");
    for (method, path, body) in [
        (Method::Get, "/api/links/state?id=REQ-0001", ""),
        (Method::Get, "/api/links/state?id=NONE", ""),
        (Method::Post, "/api/links/accept", "{}"),
    ] {
        let request = TestRequest::new()
            .with_method(method)
            .with_path(path)
            .with_body(body);
        crate::handle_inner(&app, request.into(), None).unwrap();
    }
}

/// The files of a large project are looked at in the background only.
#[test]
fn a_decision_on_a_large_project_is_about_what_the_files_hold() {
    let app = std::sync::Arc::new(app("large"));
    app.watch();
    patch(
        &app,
        "REQ-0001",
        json!({"links": [{"rel": "verified_by", "to": "TC-0001"}]}),
    );
    let read = state(&app)[0]["current"].as_str().unwrap().to_string();
    app.pretend_large(false);
    let edit = |id: &str, from: &str, to: &str| {
        let file = app.root.join("items").join(format!("{id}.md"));
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, text.replace(from, to)).unwrap();
    };
    edit("TC-0001", "Text of", "Longer text of");
    let body = json!({"item": "REQ-0001", "rel": "verified_by", "to": "TC-0001", "seen": read});
    let error = link_state::accept(&app, &body.to_string())
        .unwrap_err()
        .to_string();
    assert!(error.contains("has changed since you read it"), "{error}");

    edit("REQ-0001", "revision: 2", "revision: 12");
    let decision = json!({"item": "REQ-0001", "meaning": "approved", "revision": 2});
    let error = add_approval(&app, &decision).unwrap_err().to_string();
    assert!(error.contains("is at revision 12"), "{error}");

    // The acceptance is served at once, without a look at the files.
    let body = json!({"item": "REQ-0001", "rel": "verified_by", "to": "TC-0001",
        "seen": state(&app)[0]["current"]});
    link_state::accept(&app, &body.to_string()).unwrap();
    assert_eq!(state(&app)[0]["state"], "accepted");
    assert_eq!(cached_revision(&app), 13);
    std::fs::remove_dir_all(&app.root).unwrap();
}

fn cached_revision(app: &App) -> u32 {
    crate::cached_project(app)
        .unwrap()
        .get("REQ-0001")
        .unwrap()
        .revision
}
