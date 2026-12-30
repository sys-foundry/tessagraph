//! 5th wave of CLI coverage, offline and without PostgreSQL: bench
//! (generation + reuse of the corpus), suspects (text and JSON), links
//! check, testrun record/list — driven like a user would (binary via
//! an equivalent of `CARGO_BIN_EXE_tessagraph`).

#![allow(
    clippy::expect_used,
    clippy::panic,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use std::path::PathBuf;
use std::process::{Command, Output};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_tessagraph")
}

fn run(args: &[&str]) -> Output {
    Command::new(bin()).args(args).output().expect("CLI launch")
}

fn sortie(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn sandbox(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "tsg-cli5-{tag}-{}-{}",
        std::process::id(),
        std::time::UNIX_EPOCH.elapsed().expect("clock").as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("mkdir");
    d
}

/// Scaffolded project + a test case (`TC-0001`) for `testrun record`.
fn projet(tag: &str) -> PathBuf {
    let root = sandbox(tag);
    let out = run(&["--root", root.to_str().expect("utf8"), "init"]);
    assert!(out.status.success(), "init: {}", sortie(&out));
    std::fs::write(
        root.join("items").join("TC-0001.md"),
        "---\nid: TC-0001\nkind: testcase\ntitle: Brake test\nstatus: draft\nrevision: 1\nowner: alice\n---\n\nTest case.\n",
    )
    .expect("seed TC-0001");
    root
}

#[test]
fn suspects_texte_json_et_links_check() {
    let root = projet("sus");
    let r = root.to_str().expect("utf8").to_string();
    let o = run(&["--root", &r, "suspects"]);
    assert!(o.status.success(), "suspects: {}", sortie(&o));
    let o = run(&["--root", &r, "suspects", "--json"]);
    assert!(o.status.success(), "suspects --json: {}", sortie(&o));
    assert!(sortie(&o).contains('['), "expected JSON output: {}", sortie(&o));
    let o = run(&["--root", &r, "links", "check"]);
    assert!(o.status.success(), "links check: {}", sortie(&o));
}

#[test]
fn testrun_record_puis_list() {
    let root = projet("tr");
    let r = root.to_str().expect("utf8").to_string();
    let o = run(&["--root", &r, "testrun", "record", "TC-0001"]);
    assert!(o.status.success(), "record: {}", sortie(&o));
    assert!(
        root.join("items").join("TR-0001.md").is_file(),
        "TR-0001.md created"
    );
    let o = run(&["--root", &r, "testrun", "list"]);
    assert!(o.status.success(), "list: {}", sortie(&o));
    assert!(sortie(&o).contains("TC-0001"), "run listed: {}", sortie(&o));
}

#[test]
fn bench_genere_puis_reutilise_le_corpus() {
    let dir = sandbox("bench");
    let d = dir.to_str().expect("utf8").to_string();
    let o = run(&["bench", "--items", "40", "--dir", &d]);
    assert!(o.status.success(), "bench: {}", sortie(&o));
    let index = dir.join(".tessagraph/index.sqlite");
    std::fs::write(&index, "comments and approvals").expect("write");
    let o = run(&["bench", "--items", "40", "--dir", &d, "--reuse"]);
    assert!(o.status.success(), "bench --reuse: {}", sortie(&o));
    assert_eq!(
        std::fs::read(&index).expect("read"),
        b"comments and approvals",
        "the index of the repository is not the benchmark's"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
