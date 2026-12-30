//! Fourth coverage wave: static routes of `handle_inner` (web bundle,
//! Word view /ui, aggrid.js, uidmap) and `projects_delete` (multi-project
//! trash). Dummy `TestRequest`s — no port nor network.

#![allow(
    clippy::expect_used,
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::{App, Index, ProjectEntry, Registry};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tessagraph_core::store::Project;

fn nanos_unique() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos()
}

fn build_app(tag: &str) -> App {
    let root: PathBuf = std::env::temp_dir().join(format!("tsg-stat-{tag}-{}", nanos_unique()));
    Project::init(&root, "Test", "TST").expect("init");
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

fn route(app: &App, req: tiny_http::Request) {
    crate::handle_inner(app, req, None).expect("route must answer without error");
}

fn get(app: &App, path: &str) {
    route(
        app,
        tiny_http::TestRequest::new()
            .with_method(tiny_http::Method::Get)
            .with_path(path)
            .into(),
    );
}

#[test]
fn routes_statiques_repondent_sans_panic() {
    let app = build_app("stat");
    get(&app, "/api/uidmap");
    get(&app, "/api/aggrid.js");
    // UI bundle: present or 404 JSON, the route answers in both cases
    get(&app, "/ui");
    get(&app, "/typst-wysiwyg/inexistant.js");
    // web bundle: index (embedded) or 404, missing sub-resource → 404
    get(&app, "/");
    get(&app, "/assets/inexistant.js");
}

fn req_projects(id: &str) -> tiny_http::Request {
    tiny_http::TestRequest::new()
        .with_method(tiny_http::Method::Get)
        .with_path(&format!("/api/projects?id={id}"))
        .into()
}

fn registry_multi(tag: &str, ids: &[&str]) -> (Registry, PathBuf) {
    let dir = std::env::temp_dir().join(format!("tsg-reg-{tag}-{}", nanos_unique()));
    std::fs::create_dir_all(&dir).expect("mkdir");
    let mut map = std::collections::HashMap::new();
    for id in ids {
        let root = dir.join(id);
        Project::init(&root, id, &id.to_uppercase()).expect("init project");
        let app = Arc::new(build_app(&format!("{tag}-{id}")));
        map.insert(
            (*id).to_string(),
            ProjectEntry {
                app,
                name: (*id).to_string(),
            },
        );
    }
    let default_id = ids.first().expect("at least one project").to_string();
    (
        Registry {
            multi: true,
            dir: Some(dir.clone()),
            default_id,
            projects: std::sync::RwLock::new(map),
        },
        dir,
    )
}

#[test]
fn projects_delete_refus_puis_suppression_en_corbeille() {
    // mono mode: explicit refusal (409), nothing to check on disk
    let reg_mono = Registry {
        multi: false,
        dir: None,
        default_id: "tst".to_string(),
        projects: std::sync::RwLock::new(std::collections::HashMap::new()),
    };
    crate::projects_delete(&reg_mono, req_projects("autre")).expect("mono refusal");

    let (reg, dir) = registry_multi("multi", &["aaa", "bbb"]);
    // invalid slug → 400
    crate::projects_delete(&reg, req_projects("../evil")).expect("invalid slug");
    // default project → 409
    crate::projects_delete(&reg, req_projects("aaa")).expect("default protected");
    // unknown → 404
    crate::projects_delete(&reg, req_projects("zzz")).expect("unknown");
    assert!(dir.join("bbb").is_dir(), "bbb must still exist");

    // success: directory moved to trash, entry removed from the registry
    crate::projects_delete(&reg, req_projects("bbb")).expect("deletion");
    assert!(!dir.join("bbb").is_dir(), "bbb must no longer be in place");
    let corbeille: Vec<String> = std::fs::read_dir(&dir)
        .expect("lire dir")
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with("bbb.deleted-"))
        .collect();
    assert_eq!(corbeille.len(), 1, "{corbeille:?}");
    assert!(reg.projects.read().expect("lock").get("bbb").is_none());
    let _ = std::fs::remove_dir_all(&dir);
}
