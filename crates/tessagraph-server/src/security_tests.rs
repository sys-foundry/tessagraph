//! Security & hostile-input proofs (v1.86.0): path traversal rejected
//! cleanly (contextual error → 400/404 on the route, never a panic nor
//! access outside the root), Typst special characters & Unicode composed into
//! valid PDFs, documented optimistic locking (two PATCHes on the same revision).
#![allow(clippy::unwrap_used)]

use crate::{diagram_pdf_bytes, item_json, patch_item, search::SearchState, trace::TraceState, App};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tessagraph_core::store::Project;
use tessagraph_index::Index;
use tessagraph_typst::folio::PaperFormat;

fn corpus() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let root = std::env::temp_dir().join(format!("tessagraph-sec-{nanos}"));
    std::fs::create_dir_all(root.join("items")).unwrap();
    std::fs::create_dir_all(root.join(".tessagraph/docs")).unwrap();
    Project::init(&root, "Test", "TST").unwrap();
    for i in 1..=3 {
        std::fs::write(
            root.join("items").join(format!("TST-000{i}.md")),
            format!(
                "---\nid: TST-000{i}\nkind: requirement\ntitle: Item {i}\nstatus: draft\ndoc: SRS\n---\n\nBody of item {i}.\n"
            ),
        )
        .unwrap();
    }
    std::fs::write(
        root.join(".tessagraph/docs/SRS.yaml"),
        "id: SRS\ntitle: Requirements\n",
    )
    .unwrap();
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

/// Recursive set (relative path, size) of files under the root —
/// compared before/after the hostile operations: NOTHING may move.
fn file_set(root: &Path) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    fn walk(dir: &Path, out: &mut Vec<(String, u64)>) {
        for e in std::fs::read_dir(dir).unwrap().filter_map(|e| e.ok()) {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else {
                let rel = p
                    .strip_prefix(dir.parent().unwrap())
                    .unwrap()
                    .display()
                    .to_string();
                let size = e.metadata().map(|m| m.len()).unwrap_or(0);
                out.push((rel, size));
            }
        }
    }
    walk(root, &mut out);
    out.sort();
    out
}

const HOSTILE_IDS: &[&str] = &[
    "../etc/passwd",
    "%2e%2e%2fetc%2fpasswd",
    "TST-0001/../../secret",
    "..\\windows\\system32",
    ".hidden",
    "a b/c",
    "TST-0001%00.md",
];

#[test]
fn path_traversal_rejete_sans_ecriture_hors_racine() {
    let root = corpus();
    let app = app_for(&root);
    let before = file_set(&root);
    for id in HOSTILE_IDS {
        // GET /api/item/<id>: contextual error (=> 400 on the route).
        assert!(item_json(&app, id, true).is_err(), "hostile GET accepted: {id}");
        // PATCH: the item does not exist, refusal — no write outside the root.
        let patch = json!({"actor": "test", "base_revision": 1, "title": "x"});
        assert!(
            patch_item(&app, id, &patch).is_err(),
            "hostile PATCH accepted: {id}"
        );
        // Hostile doc id → composition refused (never a panic).
        assert!(
            diagram_pdf_bytes(&app, id, PaperFormat::A3).is_err(),
            "hostile doc accepted: {id}"
        );
        // Hostile redline from/to → invalid reference refused.
        assert!(
            crate::redline_pdf_bytes(&app, "SRS", id, "worktree").is_err(),
            "hostile from accepted: {id}"
        );
        assert!(
            crate::redline_pdf_bytes(&app, "SRS", "worktree", id).is_err(),
            "hostile to accepted: {id}"
        );
    }
    // Hostile document ids on save: refused before any path is built.
    for id in ["../../evil", "..", "a/b", "/etc/evil"] {
        let body = json!({"title": "x"}).to_string();
        assert!(
            crate::save_doc_spec(&app, id, &body).is_err(),
            "hostile doc save accepted: {id}"
        );
    }
    // Hostile baseline names (`POST /api/baselines`): refused by the
    // `safe_name` guard — no write outside `baselines/`.
    for name in ["../../evil", "/etc/passwd", "..", "a/b"] {
        let body = json!({"name": name}).to_string();
        assert!(
            crate::create_baseline(&app, &body).is_err(),
            "hostile baseline accepted: {name}"
        );
    }
    let after = file_set(&root);
    assert_eq!(before, after, "hostile inputs modified the tree");
    // No "secret"/"passwd" file appeared next to the project.
    let parent = root.parent().unwrap();
    let leaked = std::fs::read_dir(parent)
        .unwrap()
        .filter_map(|e| e.ok())
        .any(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            n.contains("secret") || n.contains("passwd")
        });
    assert!(!leaked, "traversal: file appeared outside the project root");
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn caracteres_typst_et_unicode_composes_en_pdf_valides() {
    let root = corpus();
    let app = app_for(&root);
    let nasty = "# [ ] $ ~ \\ @ <script>alert(1)</script> « aauΩ »";
    // Hostile item: booby-trapped title, section and body (written to disk, the
    // composer reloads the project from the files).
    std::fs::write(
        root.join("items").join("TST-0900.md"),
        format!(
            "---\nid: TST-0900\nkind: requirement\ntitle: \"{nasty}\"\nstatus: draft\ndoc: SRS\nsection: \"{nasty}\"\n---\n\nBody {nasty} — end.\n"
        ),
    )
    .unwrap();
    // Schemas → diagram.pdf (Typst composer, `esc_typst` escaping).
    let bytes = diagram_pdf_bytes(&app, "SRS", PaperFormat::A3).unwrap();
    assert!(bytes.starts_with(b"%PDF"), "invalid diagram.pdf");
    // Document export → export.pdf: direct composition, THE SAME path
    // as the route (`doc_view` → escaped chrome → `export_document_pdf`).
    let project = Project::load(&root).unwrap();
    let view = crate::doc_view(&app, "SRS").unwrap();
    let chrome = tessagraph_typst::Chrome {
        header_left: String::new(),
        header_center: String::new(),
        header_right: String::new(),
        footer_left: String::new(),
        footer_center: String::new(),
        footer_right: tessagraph_typst::esc_typst(&tessagraph_typst::iso_stamp()),
    };
    let pdf = tessagraph_typst::export_document_pdf(
        &project.root,
        &project.build_dir(),
        "SRS",
        &view,
        &chrome,
        &tessagraph_core::render::typst_bin(),
    )
    .expect("export.pdf must compose without error");
    let bytes = std::fs::read(&pdf).unwrap();
    assert!(bytes.starts_with(b"%PDF"), "invalid export.pdf");
    // Redline → redline.pdf (diff including the hostile item).
    let bytes = crate::redline_pdf_bytes(&app, "SRS", "worktree", "worktree").unwrap();
    assert!(bytes.starts_with(b"%PDF"), "invalid redline.pdf");
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn verrou_optimiste_deux_patchs_meme_revision() {
    let root = corpus();
    let app = app_for(&root);
    let p1 = json!({"actor": "alice", "base_revision": 1, "title": "First"});
    let out1 = patch_item(&app, "TST-0001", &p1).unwrap();
    let v1: Value = serde_json::from_str(&out1).unwrap();
    assert_eq!(
        v1["revision"].as_u64(),
        Some(2),
        "revision not incremented: {out1}"
    );
    // Second PATCH with the SAME base (1): the concurrent editor gets an
    // explicit refusal (Conflict → 409 on the route) or a documented
    // `conflicts` arm — never a silent overwrite.
    let p2 = json!({"actor": "bob", "base_revision": 1, "title": "Second"});
    match patch_item(&app, "TST-0001", &p2) {
        Err(e) => {
            let msg = format!("{e:#}").to_lowercase();
            assert!(
                msg.contains("conflict")
                    || msg.contains("revision")
                    || msg.contains("409")
                    || msg.contains("moved"),
                "refusal not explicit: {msg}"
            );
        }
        Ok(out) => {
            let v: Value = serde_json::from_str(&out).unwrap();
            let has_conflicts = v["conflicts"].as_array().map(|c| !c.is_empty()).unwrap_or(false);
            assert!(
                has_conflicts || v["ok"].as_bool() == Some(false),
                "silent overwrite of a concurrent editor: {out}"
            );
        }
    }
    // The disk carries the first editor's title (no overwrite).
    let txt = std::fs::read_to_string(root.join("items").join("TST-0001.md")).unwrap();
    assert!(txt.contains("First"), "first editor's title lost: {txt}");
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn embedded_json_cannot_close_the_script_element() {
    let value = json!({"title": "</script><script>alert(1)</script>"});
    let text = crate::script_json(&value);
    assert!(!text.contains('<'), "{text}");
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), value);
}

#[cfg(unix)]
#[test]
fn linked_template_outside_the_project_is_refused() {
    let root = corpus();
    let app = app_for(&root);
    let outside = root.with_extension("outside.typ");
    std::fs::write(&outside, "untouched").unwrap();
    std::fs::create_dir_all(root.join("templates")).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("templates/evil.typ")).unwrap();
    assert!(crate::safe_template_path(&app, "evil.typ").is_err());
    assert!(crate::safe_template_path(&app, "../evil.typ").is_err());
    assert!(crate::safe_template_path(&app, "fine.typ").is_ok());
    std::fs::remove_file(&outside).unwrap();
    std::fs::remove_dir_all(&root).unwrap();
}
