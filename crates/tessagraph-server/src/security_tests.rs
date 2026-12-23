//! Preuves sécurité & entrées hostiles (v1.86.0) : path traversal rejeté
//! proprement (erreur contextuelle → 400/404 côté route, jamais de panic ni
//! d'accès hors racine), caractères spéciaux Typst & Unicode composés en PDF
//! valides, verrou optimiste documenté (deux PATCH sur la même révision).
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
                "---\nid: TST-000{i}\nkind: requirement\ntitle: Objet {i}\nstatus: draft\ndoc: SRS\n---\n\nCorps de l'objet {i}.\n"
            ),
        )
        .unwrap();
    }
    std::fs::write(
        root.join(".tessagraph/docs/SRS.yaml"),
        "id: SRS\ntitle: Exigences\n",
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

/// Ensemble récursif (chemin relatif, taille) des fichiers sous la racine —
/// comparé avant/après les opérations hostiles : RIEN ne doit bouger.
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
        // GET /api/item/<id> : erreur contextuelle (=> 400 côté route).
        assert!(item_json(&app, id, true).is_err(), "GET hostile accepté : {id}");
        // PATCH : l'objet n'existe pas, refus — aucune écriture hors racine.
        let patch = json!({"actor": "test", "base_revision": 1, "title": "x"});
        assert!(
            patch_item(&app, id, &patch).is_err(),
            "PATCH hostile accepté : {id}"
        );
        // Id de document hostile → composition refusée (jamais de panic).
        assert!(
            diagram_pdf_bytes(&app, id, PaperFormat::A3).is_err(),
            "doc hostile accepté : {id}"
        );
        // from/to de redline hostiles → référence invalide refusée.
        assert!(
            crate::redline_pdf_bytes(&app, "SRS", id, "worktree").is_err(),
            "from hostile accepté : {id}"
        );
        assert!(
            crate::redline_pdf_bytes(&app, "SRS", "worktree", id).is_err(),
            "to hostile accepté : {id}"
        );
    }
    // Noms de baseline hostiles (`POST /api/baselines`) : refusés par la
    // garde `safe_name` — pas d'écriture hors de `baselines/`.
    for name in ["../../evil", "/etc/passwd", "..", "a/b"] {
        let body = json!({"name": name}).to_string();
        assert!(
            crate::create_baseline(&app, &body).is_err(),
            "baseline hostile acceptée : {name}"
        );
    }
    let after = file_set(&root);
    assert_eq!(before, after, "les entrées hostiles ont modifié l'arbre");
    // Aucun fichier « secret »/« passwd » apparu à côté du projet.
    let parent = root.parent().unwrap();
    let leaked = std::fs::read_dir(parent)
        .unwrap()
        .filter_map(|e| e.ok())
        .any(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            n.contains("secret") || n.contains("passwd")
        });
    assert!(!leaked, "traversal : fichier apparu hors de la racine projet");
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn caracteres_typst_et_unicode_composes_en_pdf_valides() {
    let root = corpus();
    let app = app_for(&root);
    let nasty = "# [ ] $ ~ \\ @ <script>alert(1)</script> « éàüΩ »";
    // Objet hostile : titre, section et corps piégés (écrits sur disque, le
    // composeur recharge le projet depuis les fichiers).
    std::fs::write(
        root.join("items").join("TST-0900.md"),
        format!(
            "---\nid: TST-0900\nkind: requirement\ntitle: \"{nasty}\"\nstatus: draft\ndoc: SRS\nsection: \"{nasty}\"\n---\n\nCorps {nasty} — fin.\n"
        ),
    )
    .unwrap();
    // Schémas → diagram.pdf (composeur Typst, échappement `esc_typst`).
    let bytes = diagram_pdf_bytes(&app, "SRS", PaperFormat::A3).unwrap();
    assert!(bytes.starts_with(b"%PDF"), "diagram.pdf invalide");
    // Export document → export.pdf : composition directe, LE MÊME chemin
    // que la route (`doc_view` → chrome échappé → `export_document_pdf`).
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
    .expect("export.pdf doit composer sans erreur");
    let bytes = std::fs::read(&pdf).unwrap();
    assert!(bytes.starts_with(b"%PDF"), "export.pdf invalide");
    // Redline → redline.pdf (diff incluant l'objet hostile).
    let bytes = crate::redline_pdf_bytes(&app, "SRS", "worktree", "worktree").unwrap();
    assert!(bytes.starts_with(b"%PDF"), "redline.pdf invalide");
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn verrou_optimiste_deux_patchs_meme_revision() {
    let root = corpus();
    let app = app_for(&root);
    let p1 = json!({"actor": "alice", "base_revision": 1, "title": "Premier"});
    let out1 = patch_item(&app, "TST-0001", &p1).unwrap();
    let v1: Value = serde_json::from_str(&out1).unwrap();
    assert_eq!(
        v1["revision"].as_u64(),
        Some(2),
        "révision non incrémentée : {out1}"
    );
    // Second PATCH avec la MÊME base (1) : l'éditeur concurrent reçoit un
    // refus explicite (Conflict → 409 côté route) ou un bras `conflicts`
    // documenté — jamais un écrasement silencieux.
    let p2 = json!({"actor": "bob", "base_revision": 1, "title": "Second"});
    match patch_item(&app, "TST-0001", &p2) {
        Err(e) => {
            let msg = format!("{e:#}").to_lowercase();
            assert!(
                msg.contains("conflit")
                    || msg.contains("conflict")
                    || msg.contains("revision")
                    || msg.contains("409")
                    || msg.contains("moved"),
                "refus non explicite : {msg}"
            );
        }
        Ok(out) => {
            let v: Value = serde_json::from_str(&out).unwrap();
            let has_conflicts = v["conflicts"].as_array().map(|c| !c.is_empty()).unwrap_or(false);
            assert!(
                has_conflicts || v["ok"].as_bool() == Some(false),
                "écrasement silencieux d'un éditeur concurrent : {out}"
            );
        }
    }
    // Le disque porte le titre du premier éditeur (aucun écrasement).
    let txt = std::fs::read_to_string(root.join("items").join("TST-0001.md")).unwrap();
    assert!(txt.contains("Premier"), "titre du 1er éditeur perdu : {txt}");
    std::fs::remove_dir_all(&root).unwrap();
}
