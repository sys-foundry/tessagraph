//! CLI coverage v1.18.1: subcommands offline / without PostgreSQL,
//! driven like a user would (the binary via `CARGO_BIN_EXE_tessagraph`,
//! same mechanism as `cli_integration.rs`) on a scaffolded project in a
//! temporary directory. Covered here: matrix, query/index, gate,
//! stats, baselines, collections, pid, testrun, offline exports
//! (.xlsx / self-contained HTML), suspects/acr/links/doc.
//! Deliberately EXCLUDED: serve, pg*, bench, render* (Typst
//! composition), PostgreSQL subcommands.

// Test crates: unwrap/expect/panic are normal mechanisms there; the
// slices/arithmetic below are bounded by construction — documented
// ANSSI debt in MIGRATION_TESSAGRAPH.md.
#![allow(
    clippy::expect_used,
    clippy::panic,
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_tessagraph")
}

struct Sandbox {
    dir: PathBuf,
}

impl Sandbox {
    fn new(tag: &str) -> Sandbox {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock before the epoch")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("tessagraph-sub-{tag}-{nanos}"));
        std::fs::create_dir_all(&dir).expect("cannot create the sandbox directory");
        Sandbox { dir }
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(bin())
            .args(args)
            .current_dir(&self.dir)
            .env("NO_COLOR", "1")
            .output()
            .unwrap_or_else(|e| panic!("cannot spawn {}: {e}", bin()))
    }

    fn ok(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "`tessagraph {}` failed ({}):\nstdout: {}\nstderr: {}",
            args.join(" "),
            out.status,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).to_string()
    }

    fn path(&self) -> &Path {
        &self.dir
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Extracts the first `ABC-0001` identifier from an output.
fn find_id(s: &str) -> Option<String> {
    let c: Vec<char> = s.chars().collect();
    for i in 0..c.len() {
        if !c[i].is_ascii_uppercase() {
            continue;
        }
        for len in (2..=4usize).rev() {
            let sep = match c.get(i + len) {
                Some('-') => i + len,
                _ => continue,
            };
            if !(i..sep).all(|k| c[k].is_ascii_uppercase()) {
                continue;
            }
            let d0 = sep + 1;
            if d0 + 4 <= c.len()
                && (d0..d0 + 4).all(|k| c[k].is_ascii_digit())
                && c.get(d0 + 4).map(|x| !x.is_ascii_digit()).unwrap_or(true)
            {
                return Some(c[i..d0 + 4].iter().collect());
            }
        }
    }
    None
}

/// No command may panic: a clean refusal, nothing more.
fn assert_no_panic(out: &Output, what: &str) {
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!all.contains("panicked at"), "{what} panicked:\n{all}");
    assert!(
        !all.contains("RUST_BACKTRACE"),
        "{what} emitted a backtrace:\n{all}"
    );
    assert!(out.status.code().is_some(), "{what} killed by a signal: {out:?}");
}

fn init_project(sb: &Sandbox) {
    let out = sb.ok(&["init", "--key", "TST", "Test project"]);
    assert!(out.contains("TST"), "init must name the key: {out}");
    assert!(sb.path().join("items").is_dir(), "init must create items/");
}

/// Creates a requirement (first kind accepted by the default configuration).
fn create_item(sb: &Sandbox, title: &str) -> String {
    let mut last = String::new();
    for kind in ["req", "requirement", "stakeholder", "risk", "tc"] {
        let out = sb.run(&["new", kind, title]);
        if out.status.success() {
            let stdout = String::from_utf8_lossy(&out.stdout).to_string();
            return find_id(&stdout)
                .unwrap_or_else(|| panic!("`new {kind}` succeeded without an id: {stdout}"));
        }
        last = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    panic!("no item kind accepted by the default configuration:\n{last}");
}

#[test]
fn matrix_affiche_la_tracabilite_en_table_et_csv() {
    let sb = Sandbox::new("matrix");
    init_project(&sb);
    // `matrix` traces requirements against TEST CASES: without a tc in the
    // repository, the command refuses cleanly (exit 1, "no test case").
    let _req = create_item(&sb, "Braking requirement");
    let _tc = sb.ok(&["new", "tc", "Brake case"]);

    create_item(&sb, "Matrixed requirement");
    // Table format: header with dimensions (even with an empty matrix).
    let out_table = sb.ok(&["matrix"]);
    assert!(out_table.contains("rows x"), "{out_table}");
    // Csv format: non-empty output (at least the header).
    let out_csv = sb.ok(&["matrix", "--format", "csv"]);
    assert!(!out_csv.trim().is_empty(), "empty csv: {out_csv}");
}

#[test]
fn query_et_index_repondent_sur_le_projet_peuple() {
    let sb = Sandbox::new("query");
    init_project(&sb);
    let id = create_item(&sb, "Indexed requirement");
    sb.ok(&["index", "sync"]);
    let status = sb.ok(&["index", "status"]);
    assert!(status.contains("items"), "index status: {status}");
    // Typed query: the created item is visible.
    let rows = sb.ok(&["query", "--kind", "requirement"]);
    assert!(rows.contains(&id), "{rows}");
    // Raw SQL (read-only): the item is in the items table.
    let sql = sb.ok(&["query", "--sql", "SELECT id FROM items"]);
    assert!(sql.contains(&id), "{sql}");
    // Rebuild: the index is rebuilt and the item stays findable.
    sb.ok(&["index", "rebuild"]);
    let rows = sb.ok(&["query", "--text", "Indexed"]);
    assert!(rows.contains(&id), "after rebuild: {rows}");
}

#[test]
fn gate_et_stats_informent_sans_paniquer() {
    let sb = Sandbox::new("gate");
    init_project(&sb);
    create_item(&sb, "Requirement to cover");
    // The gate may legitimately fail (incomplete coverage): exit 0 or 1,
    // never a panic or crash.
    let gate = sb.run(&["gate"]);
    assert_no_panic(&gate, "gate");
    assert!(
        matches!(gate.status.code(), Some(0) | Some(1)),
        "gate exit {:?}",
        gate.status.code()
    );
    let tout = format!(
        "{}{}",
        String::from_utf8_lossy(&gate.stdout),
        String::from_utf8_lossy(&gate.stderr)
    );
    assert!(tout.contains("Release gate"), "{tout}");
    // Stats: project + item count.
    let stats = sb.ok(&["stats"]);
    assert!(stats.contains("items"), "{stats}");
    assert!(stats.contains("Test project"), "{stats}");
}

#[test]
fn cycle_baseline_complete_sans_derive() {
    let sb = Sandbox::new("baseline");
    init_project(&sb);
    let id = create_item(&sb, "Frozen requirement");
    sb.ok(&["baseline", "create", "milestone-1"]);
    let list = sb.ok(&["baseline", "list"]);
    assert!(list.contains("milestone-1"), "{list}");
    let show = sb.ok(&["baseline", "show", "milestone-1"]);
    assert!(show.contains(&id), "{show}");
    // Immediate verification: no drift, exit 0.
    let ver = sb.ok(&["baseline", "verify", "milestone-1"]);
    assert!(ver.contains("unchanged") || ver.contains("intact"), "{ver}");
    let diff = sb.ok(&["baseline", "diff", "milestone-1"]);
    assert!(diff.contains("no change"), "{diff}");
    // A change of structure alone is said too.
    let docs = sb.path().join(".tessagraph/docs");
    std::fs::create_dir_all(&docs).unwrap();
    std::fs::write(docs.join("NEW.yaml"), "id: NEW\ntitle: New\n").unwrap();
    let diff = sb.ok(&["baseline", "diff", "milestone-1"]);
    assert!(diff.contains("document NEW added"), "{diff}");
}

#[test]
fn collections_explicites_membres_et_listing() {
    let sb = Sandbox::new("collection");
    init_project(&sb);
    let id = create_item(&sb, "Collection member");
    sb.ok(&["collection", "new", "col-1", "Review", "--ids", &id]);
    let list = sb.ok(&["collection", "list"]);
    assert!(list.contains("col-1"), "{list}");
    let members = sb.ok(&["collection", "members", "col-1"]);
    assert!(members.contains(&id), "{members}");
    let show = sb.ok(&["collection", "show", "col-1"]);
    assert!(show.contains("Review"), "{show}");
}

#[test]
fn pid_migre_puis_liste_les_identifiants_projet() {
    let sb = Sandbox::new("pid");
    init_project(&sb);
    let a = create_item(&sb, "First requirement");
    let b = create_item(&sb, "Second requirement");
    // A hand-written item WITHOUT a pid: migration assigns one to it.
    std::fs::write(
        sb.path().join("items").join("REQ-0099.md"),
        "---\nid: REQ-0099\nkind: requirement\ntitle: Item without pid\nstatus: draft\nrevision: 1\n---\n\nNo project identifier.\n",
    )
    .unwrap();
    let mig = sb.ok(&["pid", "migrate"]);
    assert!(mig.contains('1'), "a single pid to assign: {mig}");
    let list = sb.ok(&["pid", "list"]);
    assert!(list.contains(&a), "{list}");
    assert!(list.contains(&b), "{list}");
    assert!(list.contains("REQ-0099"), "{list}");
}

#[test]
fn testrun_enregistre_et_liste_les_executions() {
    let sb = Sandbox::new("testrun");
    init_project(&sb);
    // A test case (the `tc` of the default configuration).
    let out = sb.ok(&["new", "tc", "Nominal test case"]);
    let tc = find_id(&out).expect("test case id");
    // Recording a run (default verdict: passed).
    let run = sb.ok(&["testrun", "record", &tc]);
    assert!(!run.trim().is_empty(), "silent record: {run}");
    let tr_file = std::fs::read_dir(sb.path().join("items"))
        .expect("items/ readable")
        .filter_map(|e| e.ok())
        .any(|e| e.file_name().to_string_lossy().starts_with("TR-"));
    assert!(tr_file, "no run file created");
    let list = sb.ok(&["testrun", "list"]);
    assert!(list.contains(&tc), "the case does not appear: {list}");
    let filtered = sb.ok(&["testrun", "list", "--case", &tc]);
    assert!(filtered.contains(&tc), "{filtered}");
    // Unknown verdict: clean refusal.
    let bad = sb.run(&["testrun", "record", &tc, "--verdict", "maybe"]);
    assert_no_panic(&bad, "invalid verdict");
    assert!(!bad.status.success(), "invalid verdict accepted");
}

#[test]
fn exports_hors_ligne_xlsx_et_ui_html() {
    let sb = Sandbox::new("export");
    init_project(&sb);
    create_item(&sb, "Exported requirement");
    // Excel export: valid .xlsx file (PK signature, OPC zip).
    let x = sb.ok(&["export-xlsx", "SRS", "--out", "out/export.xlsx"]);
    assert!(x.contains("export.xlsx"), "{x}");
    let bytes = std::fs::read(sb.path().join("out/export.xlsx")).expect("xlsx readable");
    assert!(bytes.starts_with(b"PK"), "an .xlsx workbook starts with PK");
    // Self-contained UI export: a single HTML file embedding the data.
    let ui = sb.ok(&["ui", "--out", "ui.html"]);
    assert!(ui.contains("ui.html"), "{ui}");
    let html = std::fs::read_to_string(sb.path().join("ui.html")).expect("html readable");
    assert!(
        html.contains("<html") || html.contains("<!DOCTYPE"),
        "non-HTML UI export: {:.120}",
        html
    );
}

#[test]
fn suspects_acr_links_et_doc_repondent_a_vide() {
    let sb = Sandbox::new("divers");
    init_project(&sb);
    create_item(&sb, "Clean requirement");
    let s = sb.ok(&["suspects"]);
    assert!(!s.is_empty(), "suspects silent");
    let sj = sb.ok(&["suspects", "--json"]);
    assert!(sj.trim_start().starts_with('['), "expected JSON: {sj}");
    let _ = sb.ok(&["acr", "list"]);
    let _ = sb.ok(&["links", "check"]);
    let doc = sb.ok(&["doc", "list"]);
    assert!(!doc.contains("panicked"), "{doc}");
}
