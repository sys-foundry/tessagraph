//! Acronym expansion covers **titles**, not only bodies.

// Test crates: unwrap/expect/panic are normal mechanisms there — debt
// documented in (archived internal migration notes).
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
    write(&root, "ABR-0001", "---\nid: ABR-0001\nkind: acronym\ntitle: Engine control unit\nstatus: draft\nrevision: 1\nattrs:\n  short: UCM\n---\n\ncontroller\n");
    write(&root, "REQ-0001", "---\nid: REQ-0001\nkind: requirement\ntitle: The UCM must start in under 2 s\nstatus: draft\nrevision: 1\ndoc: SRS\nsection: 1.1\n---\n\nThe UCM then reports its state on the bus.\n");

    let p = tessagraph_core::store::Project::load(&root).expect("project");
    let out = root.join("out");
    std::fs::create_dir_all(&out).ok();
    let pdf = tessagraph_core::render::render_doc(&p, "SRS", &out).expect("render");
    assert!(pdf.exists(), "the PDF must be produced");

    let text = std::process::Command::new("pdftotext")
        .arg(&pdf)
        .arg("-")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();
    if text.is_empty() {
        eprintln!("pdftotext missing: textual verification skipped");
        let _ = std::fs::remove_dir_all(&root);
        return;
    }
    assert!(
        text.contains("Engine control unit (UCM)"),
        "the title must be expanded: {text:.800}"
    );
    // Only once in the whole document: the first occurrence is in the title.
    assert_eq!(
        text.matches("Engine control unit (UCM)").count(),
        1,
        "the acronym must be expanded only once"
    );
    let _ = std::fs::remove_dir_all(&root);
}
