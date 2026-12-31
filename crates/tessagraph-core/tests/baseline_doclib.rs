//! Core business coverage: baselines (create/save/load/list/diff/
//! verify/restore) and the document library (place/remove/roundtrip).
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]

use std::path::PathBuf;
use tessagraph_core::baseline::{self, Scope};
use tessagraph_core::store::Project;

const ITEM_V1: &str = "---\nid: REQ-0001\nkind: requirement\ntitle: Braking\nstatus: draft\nrevision: 1\nowner: chassis\nlinks: []\n---\n\nThe system must brake.\n";

fn project(tag: &str) -> (PathBuf, Project) {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock")
        .as_nanos();
    let root = std::env::temp_dir().join(format!("tsg-cov-{tag}-{nanos}"));
    Project::init(&root, "Test", "TST").expect("init");
    std::fs::write(root.join("items").join("REQ-0001.md"), ITEM_V1).expect("write item");
    let p = Project::load(&root).expect("load");
    (root, p)
}

#[test]
fn baseline_cycle_complet() {
    let (root, p) = project("bl");

    // Creation + persistance + relecture.
    let b = baseline::create(&p, "B1", Scope::Repo).expect("create");
    // Consistent creation: the baseline checksums match the project state.
    assert!(baseline::verify(&p, &b).expect("verify").is_empty());
    baseline::save(&p, &b).expect("save");
    let b2 = baseline::load(&p, "B1").expect("load");
    assert_eq!(baseline::list(&p).expect("list").len(), 1);
    // Consistent checksums: nothing moved.
    assert!(baseline::verify(&p, &b2).expect("verify").is_empty());

    // Modification hors baseline : diff + verify signalent.
    std::fs::write(
        root.join("items").join("REQ-0001.md"),
        ITEM_V1.replace("Braking", "Braking V2"),
    )
    .expect("write v2");
    let p2 = Project::load(&root).expect("load v2");
    let d = baseline::diff(&p2, &b2).expect("diff");
    assert!(!d.is_empty(), "the title change must be detected");
    assert!(!baseline::verify(&p2, &b2).expect("verify").is_empty());

    // Without a VCS reference (project outside git/jj), restore is refused cleanly:
    // the baseline cannot overwrite files without a safety net.
    let refused = baseline::restore(&p2, &b2, true);
    assert!(
        refused.is_err(),
        "restore without VCS must be refused: {refused:?}"
    );
}

#[test]
fn safe_name_refuse_les_traversees() {
    for hostile in ["../../etc/passwd", "a/b", "..", "c:\\win"] {
        let safe = baseline::safe_name(hostile);
        assert!(!safe.contains('/'), "{hostile} -> {safe}");
        assert!(!safe.contains('\\'), "{hostile} -> {safe}");
        assert_ne!(safe, "..");
    }
}

/// The example project is what a newcomer opens first: its documents and
/// collections name objects and baselines that exist.
#[test]
fn the_example_project_is_consistent() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/acme-aeb");
    let p = Project::load(&root).expect("load");
    let findings = tessagraph_core::doclib::check(&p).expect("check");
    assert!(findings.is_empty(), "{findings:?}");
    for doc in tessagraph_core::doclib::list_documents(&root).expect("documents") {
        assert_eq!(doc.unplaced(&p), Vec::<String>::new(), "{}", doc.id);
        assert_eq!(doc.release, None, "{}: the example has no baseline", doc.id);
    }
    for c in tessagraph_core::doclib::list_collections(&root).expect("collections") {
        assert_eq!(c.release, None, "{}: the example has no baseline", c.id);
    }
}
