//! L'expansion des acronymes couvre les **titres**, pas seulement les corps.

// Crates de tests : unwrap/expect/panic y sont des mécanismes normaux — dette
// ANSSI documentée dans MIGRATION_TESSAGRAPH.md.
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::path::PathBuf;

fn project() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let root = std::env::temp_dir().join(format!("tessagraph-act-{nanos}"));
    std::fs::create_dir_all(root.join("items")).expect("items/");
    tessagraph_core::store::Project::init(&root, "Titres", "TIT").expect("init");
    root
}

fn write(root: &std::path::Path, name: &str, body: &str) {
    std::fs::write(root.join("items").join(format!("{name}.md")), body).expect("write");
}

#[test]
fn le_titre_est_developpe_avant_le_corps() {
    let root = project();
    write(&root, "ABR-0001", "---\nid: ABR-0001\nkind: acronym\ntitle: Unité de contrôle moteur\nstatus: draft\nrevision: 1\nattrs:\n  short: UCM\n---\n\ncalculateur\n");
    write(&root, "REQ-0001", "---\nid: REQ-0001\nkind: requirement\ntitle: Le UCM doit demarrer en moins de 2 s\nstatus: draft\nrevision: 1\ndoc: SRS\nsection: 1.1\n---\n\nLe UCM signale ensuite son etat par le bus.\n");

    let p = tessagraph_core::store::Project::load(&root).expect("projet");
    let out = root.join("out");
    std::fs::create_dir_all(&out).ok();
    let pdf = tessagraph_core::render::render_doc(&p, "SRS", &out).expect("rendu");
    assert!(pdf.exists(), "le PDF doit être produit");

    let text = std::process::Command::new("pdftotext")
        .arg(&pdf)
        .arg("-")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();
    if text.is_empty() {
        eprintln!("pdftotext absent : vérification textuelle ignorée");
        let _ = std::fs::remove_dir_all(&root);
        return;
    }
    assert!(
        text.contains("Unité de contrôle moteur (UCM)"),
        "le titre doit être développé : {text:.800}"
    );
    // Une seule fois dans tout le document : la première occurrence est dans le titre.
    assert_eq!(
        text.matches("Unité de contrôle moteur (UCM)").count(),
        1,
        "l'acronyme ne doit être développé qu'une fois"
    );
    let _ = std::fs::remove_dir_all(&root);
}
