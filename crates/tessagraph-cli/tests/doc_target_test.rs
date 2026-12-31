//! v0.1.7 — creation attaches the item to the REQUESTED document: `new --doc
//! STP` writes `doc: STP`, the item is listed in STP and absent from SRS
//! (before, no `doc` was transmitted and the item stayed orphaned).

#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::process::Command;
use tessagraph_core::store::Project;

fn corpus() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let root = std::env::temp_dir().join(format!("tessagraph-doctarget-{nanos}"));
    std::fs::create_dir_all(root.join("items")).unwrap();
    Project::init(&root, "Test", "TST").unwrap();
    std::fs::create_dir_all(root.join(".tessagraph/docs")).unwrap();
    std::fs::write(
        root.join(".tessagraph/docs/SRS.yaml"),
        "id: SRS\ntitle: Requirements\n",
    )
    .unwrap();
    std::fs::write(
        root.join(".tessagraph/docs/STP.yaml"),
        "id: STP\ntitle: Test plan\n",
    )
    .unwrap();
    root
}

fn run(root: &Path, args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_tessagraph"))
        .arg("--root")
        .arg(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "cli {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).to_string()
}

#[test]
fn new_rattache_le_doc_demande() {
    let root = corpus();
    let out = run(&root, &["new", "requirement", "STP probe", "--doc", "STP"]);
    let id = out.split_whitespace().next().unwrap().to_string();
    assert!(id.starts_with("REQ-"), "unexpected id: {out}");
    let md = std::fs::read_to_string(root.join("items").join(format!("{id}.md"))).unwrap();
    assert!(md.contains("doc: STP"), "`doc: STP` missing from: {md}");
    let stp = run(&root, &["list", "--doc", "STP"]);
    assert!(stp.contains(&id), "{id} missing from `list --doc STP`: {stp}");
    let srs = run(&root, &["list", "--doc", "SRS"]);
    assert!(!srs.contains(&id), "{id} must not be in `list --doc SRS`: {srs}");
    std::fs::remove_dir_all(&root).unwrap();
}
