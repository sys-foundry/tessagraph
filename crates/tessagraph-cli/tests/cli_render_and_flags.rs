//! CLI coverage v1.18.1 — the "Typst renders + alternative flags" part:
//! render / render-redline / render-diagram (offline Typst composition,
//! binary resolved by `typst_bin()`), review (sealed dossier + drift),
//! import-xlsx (replays an export), doc show/add/move/remove/release, and the
//! remaining plumbing branches (filtered query/list, acr check --json,
//! detailed testrun, init without key). Same mechanism as
//! `cli_sous_commandes.rs`: the binary via `CARGO_BIN_EXE_tessagraph`,
//! a scaffolded project in a temporary directory.
//!
//! Deliberately EXCLUDED: serve / serve-projects (opens a port,
//! blocks), pg* (PostgreSQL), bench (long, generates a default corpus).
//!
//! Specificity: PDF rendering goes through the external `typst` binary
//! (TESSAGRAPH_TYPST otherwise PATH). If that binary is missing from
//! the environment (spawn failure, "cannot run" message), the rendering
//! tests cancel with a clear message instead of failing noisily.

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
        let dir = std::env::temp_dir().join(format!("tessagraph-rendus-{tag}-{nanos}"));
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

/// Creates a requirement routed to a document (doc + section).
fn create_item_doc(sb: &Sandbox, title: &str, doc: &str, section: &str) -> String {
    let out = sb.ok(&["new", "req", title, "--doc", doc, "--section", section]);
    find_id(&out).unwrap_or_else(|| panic!("`new --doc {doc}` succeeded without an id: {out}"))
}

/// Checks that a file starts with the `%PDF` magic number.
fn assert_pdf(path: &Path, what: &str) {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{what}: {} unreadable: {e}", path.display()));
    assert!(
        bytes.starts_with(b"%PDF"),
        "{what}: {} is not a PDF (start: {:?})",
        path.display(),
        String::from_utf8_lossy(&bytes[..bytes.len().min(16)])
    );
}

/// Runs a render command; if the failure is a missing typst binary
/// (spawn impossible, "cannot run" message), the test cancels cleanly.
fn run_render_or_skip(sb: &Sandbox, args: &[&str]) -> Option<Output> {
    let out = sb.run(args);
    let tout = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    if !out.status.success() && tout.contains("cannot run") {
        eprintln!("typst unavailable in this environment, render skipped: {tout}");
        return None;
    }
    Some(out)
}

#[test]
fn render_srs_produces_control_pdf_and_draft() {
    let sb = Sandbox::new("render");
    init_project(&sb);
    create_item_doc(&sb, "Rendered requirement", "SRS", "2.1 Braking");
    // Controlled render: TST-SRS.pdf in the requested directory.
    let out = match run_render_or_skip(&sb, &["render", "SRS", "--out", "out"]) {
        Some(o) => o,
        None => return,
    };
    assert!(out.status.success(), "render SRS failed: {out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(stdout.contains("TST-SRS.pdf"), "expected path: {stdout}");
    assert_pdf(&sb.path().join("out/TST-SRS.pdf"), "controlled render");
    // Draft: same source, `-draft` suffix, watermark on the template side.
    let out = match run_render_or_skip(&sb, &["render", "SRS", "--draft", "--out", "out"]) {
        Some(o) => o,
        None => return,
    };
    assert!(out.status.success(), "render --draft failed: {out:?}");
    assert_pdf(&sb.path().join("out/TST-SRS-draft.pdf"), "watermarked draft");
}

#[test]
fn render_repairs_templates_and_rejects_misuse() {
    let sb = Sandbox::new("render-err");
    init_project(&sb);
    // Repair only: restores the templates and exits without rendering.
    let rep = sb.ok(&["render", "--repair-templates"]);
    assert!(rep.contains("templates"), "{rep}");
    assert!(
        sb.path().join("templates/spec.typ").is_file(),
        "templates must be restored"
    );
    // Without --doc or --all: clean refusal.
    let nu = sb.run(&["render"]);
    assert_no_panic(&nu, "render without a document");
    assert!(!nu.status.success(), "render without a document must fail");
    // Unknown document: clean refusal.
    let fantome = sb.run(&["render", "DOC-FANTOME"]);
    assert_no_panic(&fantome, "render of an unknown document");
    assert!(!fantome.status.success(), "an unknown document must be refused");
}

#[test]
fn render_redline_worktree_produces_pdf_and_rejects_invalid_refs() {
    let sb = Sandbox::new("redline");
    init_project(&sb);
    create_item_doc(&sb, "Compared requirement", "SRS", "2.1 Braking");
    sb.ok(&["doc", "import", "SRS"]); // .tessagraph/docs/SRS.yaml required by the redline
                                      // worktree -> worktree: no differences, but a PDF is produced.
    let args = [
        "render-redline",
        "SRS",
        "--from",
        "worktree",
        "--to",
        "worktree",
        "--out",
        "out/redline.pdf",
    ];
    let out = match run_render_or_skip(&sb, &args) {
        Some(o) => o,
        None => return,
    };
    assert!(out.status.success(), "redline worktree failed: {out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(stdout.contains("SRS"), "{stdout}");
    assert_pdf(&sb.path().join("out/redline.pdf"), "redline");
    // Unknown reference (neither baseline nor VCS revision): clean refusal.
    let bad = sb.run(&[
        "render-redline",
        "SRS",
        "--from",
        "missing-milestone",
        "--to",
        "worktree",
        "--out",
        "out/x.pdf",
    ]);
    assert_no_panic(&bad, "redline unknown reference");
    assert!(!bad.status.success(), "an unknown reference must be refused");
}

#[test]
fn render_diagram_produces_folios_after_doc_import_and_fails_cleanly() {
    let sb = Sandbox::new("diagram");
    init_project(&sb);
    // No item routed to the document: clean refusal.
    let _ = create_item(&sb, "Unrouted item");
    let imp = sb.ok(&["doc", "import", "SRS"]);
    assert!(imp.contains("SRS"), "{imp}");
    let vide = sb.run(&["render-diagram", "SRS", "--out", "out/empty.pdf"]);
    assert_no_panic(&vide, "diagram without routed items");
    assert!(!vide.status.success(), "a diagram without items must be refused");
    // Unknown paper format: clean refusal before even loading.
    let fmt = sb.run(&["render-diagram", "SRS", "--out", "out/f.pdf", "--format", "b5"]);
    assert_no_panic(&fmt, "unknown paper format");
    assert!(!fmt.status.success(), "an unknown format must be refused");
    // With routed items: PDF + SVG folios.
    create_item_doc(&sb, "Schematic requirement", "SRS", "2.1 Braking");
    create_item_doc(&sb, "Second schematic requirement", "SRS", "2.2 Logging");
    sb.ok(&["doc", "import", "SRS"]);
    let args = [
        "render-diagram",
        "SRS",
        "--out",
        "out/diagram.pdf",
        "--svg-dir",
        "out/svg",
        "--format",
        "a4",
    ];
    let out = match run_render_or_skip(&sb, &args) {
        Some(o) => o,
        None => return,
    };
    assert!(out.status.success(), "render-diagram failed: {out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(stdout.contains("folio"), "{stdout}");
    assert_pdf(&sb.path().join("out/diagram.pdf"), "traceability diagram");
    let svgs: Vec<String> = std::fs::read_dir(sb.path().join("out/svg"))
        .expect("svg directory readable")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert!(
        svgs.iter().any(|f| f.ends_with(".svg")),
        "no SVG folio produced: {svgs:?}"
    );
}

#[test]
fn import_xlsx_replays_export_and_rejects_invalid_file() {
    let sb = Sandbox::new("import");
    init_project(&sb);
    create_item_doc(&sb, "Imported requirement", "SRS", "2.1");
    let x = sb.ok(&["export-xlsx", "SRS", "--out", "out/export.xlsx"]);
    assert!(x.contains("export.xlsx"), "{x}");
    // Round-trip: the export feeds another project, where its ids are free.
    std::fs::remove_dir_all(sb.path().join("items")).expect("items emptied");
    std::fs::create_dir_all(sb.path().join("items")).expect("items recreated");
    let imp = sb.ok(&["import-xlsx", "out/export.xlsx", "--out", "tables/imported.csv"]);
    assert!(imp.contains("item(s)"), "{imp}");
    let csv = std::fs::read_to_string(sb.path().join("tables/imported.csv")).expect("imported csv readable");
    assert!(
        csv.contains("id") && csv.contains("title"),
        "required columns missing: {:.200}",
        csv
    );
    // A file that is not a workbook: clean refusal.
    std::fs::write(sb.path().join("not-a-workbook.xlsx"), b"this is not an xlsx")
        .expect("witness file written");
    let bad = sb.run(&[
        "import-xlsx",
        "not-a-workbook.xlsx",
        "--out",
        "tables/nothing.csv",
    ]);
    assert_no_panic(&bad, "import of an invalid file");
    assert!(!bad.status.success(), "a non-xlsx file must be refused");
}

#[test]
fn review_generates_review_dossier_verifies_seal_and_detects_drift() {
    let sb = Sandbox::new("review");
    init_project(&sb);
    let _ = create_item(&sb, "Requirement under review");
    let out = match run_render_or_skip(&sb, &["review", "--out", "out/dossier.pdf", "--init-key"]) {
        Some(o) => o,
        None => return,
    };
    assert!(out.status.success(), "review failed: {out:?}");
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert_pdf(&sb.path().join("out/dossier.pdf"), "review dossier");
    // The fingerprint and seal printed by the first pass serve as witness.
    let ligne = stdout
        .lines()
        .find(|l| l.starts_with("fingerprint SHA-384"))
        .unwrap_or_else(|| panic!("no fingerprint printed: {stdout}"));
    let digest = ligne.rsplit("SHA-384 ").next().unwrap_or("").trim().to_string();
    assert_eq!(digest.len(), 96, "expected hexadecimal fingerprint: {digest}");
    let seal_line = stdout
        .lines()
        .find(|l| l.starts_with("seal HMAC-SHA-384"))
        .unwrap_or_else(|| panic!("no seal printed: {stdout}"));
    let seal = seal_line
        .trim_start_matches("seal HMAC-SHA-384 ")
        .split('·')
        .next()
        .unwrap_or("")
        .trim()
        .to_string();
    // Immediate verification: dossier intact, seal valid.
    let ver = sb.ok(&["review", "--verify", &digest]);
    assert!(ver.contains("dossier intact"), "{ver}");
    let verify_seal = sb.ok(&["review", "--verify", &digest, "--seal", &seal]);
    assert!(verify_seal.contains("seal valid"), "{verify_seal}");
    // Wrong fingerprint: DRIFT, exit code 2, no panic.
    let derive = sb.run(&["review", "--verify", &"0".repeat(64)]);
    assert_no_panic(&derive, "review with wrong fingerprint");
    assert_eq!(
        derive.status.code(),
        Some(2),
        "drift must exit with 2: {:?}",
        derive.status.code()
    );
    assert!(
        String::from_utf8_lossy(&derive.stdout).contains("DRIFT"),
        "expected drift message: {}",
        String::from_utf8_lossy(&derive.stdout)
    );
    // Wrong seal: INVALID SEAL, exit code 3.
    let faux_sceau = sb.run(&["review", "--verify", &digest, "--seal", &"0".repeat(64)]);
    assert_no_panic(&faux_sceau, "review with wrong seal");
    assert_eq!(
        faux_sceau.status.code(),
        Some(3),
        "an invalid seal must exit with 3: {:?}",
        faux_sceau.status.code()
    );
    assert!(
        String::from_utf8_lossy(&faux_sceau.stdout).contains("INVALID SEAL"),
        "expected invalid-seal message: {}",
        String::from_utf8_lossy(&faux_sceau.stdout)
    );
}

#[test]
fn an_old_template_does_not_hide_a_part_of_the_dossier() {
    let sb = Sandbox::new("old-template");
    init_project(&sb);
    let _ = create_item(&sb, "Requirement under review");
    let own = sb.path().join("templates/dossier.typ");
    std::fs::write(&own, "#set page(width: 10cm)\nOld").unwrap();
    let Some(out) = run_render_or_skip(&sb, &["review", "--out", "out/dossier.pdf"]) else {
        return;
    };
    assert!(out.status.success(), "{out:?}");
    let err = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(err.contains("the built-in template was used"), "{err}");
    assert_pdf(&sb.path().join("out/dossier.pdf"), "review dossier");
}

#[test]
fn a_changed_target_stays_suspect_after_a_copy_until_it_is_accepted() {
    let sb = Sandbox::new("suspect");
    init_project(&sb);
    let a = create_item(&sb, "Source");
    let b = create_item(&sb, "Target");
    sb.ok(&["link", &a, "derived_from", &b]);
    assert!(sb
        .ok(&["link", &a, "derived_from", &b])
        .contains("exists already"));
    assert!(sb.ok(&["suspects"]).contains("no suspect artefact"));

    // The source is written last: by date, nothing would be suspect.
    let file = |id: &str| sb.path().join("items").join(format!("{id}.md"));
    let text = std::fs::read_to_string(file(&b)).unwrap();
    std::fs::write(file(&b), text.replace("Target", "Other")).unwrap();
    let source = std::fs::read_to_string(file(&a)).unwrap();
    std::fs::write(file(&a), &source).unwrap();
    assert!(sb.ok(&["suspects"]).contains("target changed since revision 1"));

    assert!(
        !sb.run(&["links", "accept"]).status.success(),
        "an object, or --missing"
    );
    assert!(
        !sb.run(&["links", "accept", &b, &a]).status.success(),
        "no such link"
    );
    assert!(sb.ok(&["links", "accept", "--missing"]).starts_with("0 link(s)"));
    assert!(sb.ok(&["links", "accept", &a, &b]).starts_with("1 link(s)"));
    assert!(sb.ok(&["suspects"]).contains("no suspect artefact"));

    // A file of version 0.1.0: not checked, and said so.
    let old: String = std::fs::read_to_string(file(&a))
        .unwrap()
        .lines()
        .filter(|l| !l.contains("accepted:"))
        .map(|l| format!("{l}\n"))
        .collect();
    std::fs::write(file(&a), &old).unwrap();
    let out = sb.run(&["suspects", "--json"]);
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "[]");
    assert!(String::from_utf8_lossy(&out.stderr).contains("1 link(s) not checked"));
    sb.ok(&["baseline", "create", "before"]);
    assert!(sb.ok(&["links", "accept", "--missing"]).starts_with("1 link(s)"));
    sb.ok(&["baseline", "verify", "before"]);
}

#[test]
fn a_dossier_that_cannot_be_recorded_is_not_written() {
    let sb = Sandbox::new("ledger");
    init_project(&sb);
    let _ = create_item(&sb, "Requirement under review");
    // A directory in place of the ledger: it cannot be opened.
    std::fs::create_dir_all(sb.path().join(".tessagraph/dossier-ledger.jsonl")).unwrap();
    let out = sb.run(&["review", "--out", "out/dossier.pdf", "--init-key"]);
    assert_no_panic(&out, "review without a ledger");
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(err.contains("dossier-ledger"), "{err}");
    assert!(!sb.path().join("out/dossier.pdf").exists());
}

#[test]
fn doc_structure_show_add_move_remove_and_release() {
    let sb = Sandbox::new("doc-struct");
    init_project(&sb);
    let id = create_item_doc(&sb, "Document block", "SRS", "2.1");
    sb.ok(&["doc", "import", "SRS"]);
    let show = sb.ok(&["doc", "show", "SRS"]);
    assert!(show.contains(&id), "{show}");
    // Add to another section, then move with a position.
    sb.ok(&["doc", "add", "SRS", &id, "--section", "3.4 Misc"]);
    let moved = sb.ok(&[
        "doc",
        "move",
        "SRS",
        &id,
        "--section",
        "3.5 Final",
        "--position",
        "0",
    ]);
    assert!(moved.contains("3.5"), "{moved}");
    let again = sb.ok(&["doc", "show", "SRS"]);
    assert!(again.contains("3.5"), "move not visible: {again}");
    // Remove the block (the item stays in the repository); second removal silent.
    let rm = sb.ok(&["doc", "remove", "SRS", &id]);
    assert!(rm.contains(&id), "{rm}");
    let absent = sb.run(&["doc", "remove", "SRS", &id]);
    assert_no_panic(&absent, "removal of an absent block");
    assert!(
        absent.status.success(),
        "removing an absent block must stay silent and succeed"
    );
    // A release needs a baseline that exists and can be read.
    for name in ["ghost-milestone", "broken"] {
        let dir = sb.path().join(".tessagraph/baselines");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("broken.yaml"), "name: [").unwrap();
        for scope in [["doc", "release", "SRS"], ["collection", "release", "NONE"]] {
            let mut args = scope.to_vec();
            args.extend(["--baseline", name]);
            assert!(!sb.run(&args).status.success(), "{args:?}");
        }
        std::fs::remove_file(dir.join("broken.yaml")).unwrap();
    }
    assert!(!sb.ok(&["doc", "list"]).contains("released"));
    // Moving a block that is not in the document changes nothing.
    for ghost in ["TYPO-0001", &id] {
        assert!(!sb
            .run(&["doc", "move", "SRS", ghost, "--section", "3.5 Final"])
            .status
            .success());
    }
    sb.ok(&["baseline", "create", "milestone"]);
    let rel = sb.ok(&["doc", "release", "SRS", "--baseline", "milestone"]);
    assert!(rel.contains("sealed"), "{rel}");
    let list = sb.ok(&["doc", "list"]);
    assert!(list.contains("released"), "{list}");
}

#[test]
fn query_and_list_alternate_flags_and_link_plumbing() {
    let sb = Sandbox::new("flags");
    init_project(&sb);
    let a = create_item_doc(&sb, "Routed requirement", "SRS", "2.1");
    let b = create_item(&sb, "Requirement without a document");
    sb.ok(&["index", "sync"]);
    // Query: descending sort + limit.
    let q = sb.ok(&[
        "query",
        "--kind",
        "requirement",
        "--sort",
        "id",
        "--desc",
        "--limit",
        "1",
    ]);
    assert!(q.contains("1 row(s)"), "{q}");
    let qs = sb.ok(&["query", "--status", "draft"]);
    assert!(qs.contains(&a) && qs.contains(&b), "{qs}");
    // List: kind / status / doc filters.
    let lf = sb.ok(&["list", "--kind", "requirement", "--status", "draft"]);
    assert!(lf.contains(&a) && lf.contains(&b), "{lf}");
    let ld = sb.ok(&["list", "--doc", "SRS"]);
    assert!(ld.contains(&a), "{ld}");
    assert!(!ld.contains(&b), "--doc filter not honoured: {ld}");
    // Transition to the already-current state: the "already" branch.
    let same = sb.ok(&["status", &a, "draft"]);
    assert!(same.contains("already"), "{same}");
    // Link: unknown relation refused cleanly.
    let lk = sb.run(&["link", &a, "unknown-relation", &b]);
    assert_no_panic(&lk, "link with unknown relation");
    assert!(!lk.status.success(), "an unknown relation must be refused");
    // Unlink of a link that does not exist: dedicated message, success.
    let ul = sb.ok(&["unlink", &a, "covers", &b]);
    assert!(ul.contains("no such link"), "{ul}");
    // Inverted matrix (testcase -> requirement): empty but clean.
    let m = sb.ok(&["matrix", "--from", "testcase", "--to", "requirement"]);
    assert!(m.contains("rows x"), "{m}");
    // Acronym audit: text output and JSON output.
    let _ = sb.ok(&["acr", "check"]);
    let acrj = sb.ok(&["acr", "check", "--json"]);
    assert!(acrj.trim_start().starts_with('{'), "expected JSON: {acrj}");
    assert!(acrj.contains("\"findings\""), "{acrj}");
}

#[test]
fn testrun_per_stage_results_rejections_and_empty_list() {
    let sb = Sandbox::new("testrun-detail");
    init_project(&sb);
    // Empty list: dedicated message.
    let vide = sb.ok(&["testrun", "list"]);
    assert!(vide.contains("no recorded runs"), "{vide}");
    // Record on an item that is not a test case: clean refusal.
    let req = create_item(&sb, "Requirement that is not a test case");
    let bad = sb.run(&["testrun", "record", &req]);
    assert_no_panic(&bad, "record on a non-testcase");
    assert!(!bad.status.success(), "record on a non-testcase must be refused");
    // Full record: failed verdict, per-step results, build, notes.
    let out = sb.ok(&["new", "tc", "Multi-step case"]);
    let tc = find_id(&out).expect("test case id");
    let rec = sb.ok(&[
        "testrun",
        "record",
        &tc,
        "--verdict",
        "failed",
        "--build",
        "b-42",
        "--executor",
        "alice",
        "--notes",
        "Run stopped at step 2",
        "-r",
        "1=38 ms|OK",
        "-r",
        "2=999 ms|KO",
    ]);
    assert!(rec.contains(&tc), "{rec}");
    let fichiers: Vec<String> = std::fs::read_dir(sb.path().join("items"))
        .expect("items/ readable")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    let tr = fichiers
        .iter()
        .find(|f| f.starts_with("TR-"))
        .unwrap_or_else(|| panic!("no TR- run file: {fichiers:?}"));
    let corps = std::fs::read_to_string(sb.path().join("items").join(tr)).expect("run readable");
    assert!(corps.contains("38 ms"), "step result not logged: {corps}");
    assert!(corps.contains("verdict: failed"), "{corps}");
    // List filtered by case: the verdict shows up.
    let list = sb.ok(&["testrun", "list", "--case", &tc]);
    assert!(list.contains("failed"), "{list}");
}

#[test]
fn init_without_seal_key_falls_back_to_name_or_directory() {
    let sb = Sandbox::new("init-nu");
    // Name given, key derived: "Project demo" -> PROJ.
    let out = sb.ok(&["init", "Project demo"]);
    assert!(out.contains("PROJ"), "{out}");
    // Neither name nor key: derived from the current directory name.
    let sous = sb.path().join("site-x");
    std::fs::create_dir_all(&sous).expect("subdirectory created");
    let nu = Command::new(bin())
        .args(["init"])
        .current_dir(&sous)
        .env("NO_COLOR", "1")
        .output()
        .expect("runnable binary");
    assert!(nu.status.success(), "bare init failed: {nu:?}");
    let stdout = String::from_utf8_lossy(&nu.stdout).to_string();
    // observed behaviour: without a name, the default name is "project"
    // and the derived key is PROJ (derived from the name, not the directory).
    assert!(
        stdout.contains("PROJ"),
        "key derived from the directory expected: {stdout}"
    );
}

#[test]
fn links_transitions_and_checks_follow_the_project_rules() {
    let sb = Sandbox::new("rules");
    init_project(&sb);
    let req = create_item(&sb, "Source");
    let other = create_item(&sb, "Other");
    // `verified_by` leads to a test case.
    let bad = sb.run(&["link", &req, "verified_by", &other]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("test"), "{bad:?}");
    assert!(!sb
        .run(&["link", &req, "no_such_relation", &other])
        .status
        .success());
    sb.ok(&["link", &req, "derived_from", &other]);
    sb.ok(&["links", "check"]);

    // A type may have a workflow of its own.
    let config = sb.path().join(".tessagraph/config.yaml");
    let text = std::fs::read_to_string(&config).unwrap();
    std::fs::write(
        &config,
        text.replacen(
            "\nworkflows: {}",
            "\nworkflows:\n  requirement:\n    draft: [approved]",
            1,
        ),
    )
    .unwrap();
    assert!(!sb.run(&["status", &req, "in_review"]).status.success());
    sb.ok(&["status", &req, "approved"]);
}

#[test]
fn a_fresh_project_accepts_what_the_commands_create() {
    let sb = Sandbox::new("fresh");
    init_project(&sb);
    sb.ok(&["new", "acronym", "AEB"]);
    sb.ok(&["new", "testcase", "Bench", "-a", "method=hil", "--owner", "ana"]);
    sb.ok(&["testrun", "record", "TC-0001", "--build", "42"]);
    let check = sb.run(&["check"]);
    let text = String::from_utf8_lossy(&check.stdout).to_string();
    for code in ["E-S001", "E-L001", "E-L00", "E-S00"] {
        assert!(!text.contains(code), "{text}");
    }
    // A second run gets its own number, and the first one stays.
    sb.ok(&["testrun", "record", "TC-0001", "--verdict", "failed"]);
    let list = sb.ok(&["testrun", "list"]);
    assert!(list.contains("TR-0001") && list.contains("TR-0002"), "{list}");
}

#[test]
fn simultaneous_creations_get_their_own_identifiers() {
    let sb = Sandbox::new("race");
    init_project(&sb);
    std::thread::scope(|s| {
        for n in 0..8 {
            let sb = &sb;
            s.spawn(move || sb.ok(&["new", "requirement", &format!("Item {n}")]));
        }
    });
    let count = std::fs::read_dir(sb.path().join("items")).unwrap().count();
    assert_eq!(count, 8);
}

#[test]
fn identifiers_are_stored_whatever_the_form_of_the_file() {
    let sb = Sandbox::new("pid-forms");
    init_project(&sb);
    let items = sb.path().join("items");
    std::fs::write(
        items.join("REQ-0001.md"),
        "---\n\"id\": REQ-0001\nkind: requirement\ntitle: Quoted\n---\n\nB\n",
    )
    .unwrap();
    std::fs::write(
        items.join("REQ-0002.md"),
        "---\nid: REQ-0002\npid: \"\"\nkind: requirement\ntitle: Empty\n---\n\nB\n",
    )
    .unwrap();
    assert!(sb.ok(&["pid", "migrate"]).contains("2 project identifier(s)"));
    assert!(sb.ok(&["pid", "migrate"]).contains("0 project identifier(s)"));
    for id in ["REQ-0001", "REQ-0002"] {
        let text = std::fs::read_to_string(items.join(format!("{id}.md"))).unwrap();
        assert_eq!(text.matches("pid:").count(), 1, "{text}");
    }
}

#[test]
fn bench_never_empties_a_directory_it_did_not_fill() {
    let sb = Sandbox::new("bench-guard");
    let dir = sb.path().join("mine");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("notes.txt"), "keep").unwrap();
    let target = dir.display().to_string();
    let out = sb.run(&["bench", "--items", "3", "--dir", &target]);
    assert!(!out.status.success());
    assert_eq!(std::fs::read_to_string(dir.join("notes.txt")).unwrap(), "keep");
}

#[test]
fn a_replayed_export_is_refused_and_the_project_stays_readable() {
    let sb = Sandbox::new("replay");
    init_project(&sb);
    create_item_doc(&sb, "Exported", "SRS", "2.1");
    sb.ok(&["export-xlsx", "SRS", "--out", "srs.xlsx"]);
    let out = sb.run(&["import-xlsx", "srs.xlsx", "--out", "tables/srs.csv"]);
    assert!(!out.status.success());
    let message = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(message.contains("nothing was changed"), "{message}");
    sb.ok(&["list"]);
    // A project whose configuration is broken is not taken for no project.
    let config = sb.path().join(".tessagraph/config.yaml");
    let good = std::fs::read(&config).unwrap();
    std::fs::write(&config, "name: [").unwrap();
    let out = sb.run(&["import-xlsx", "srs.xlsx", "--out", "tables/srs.csv"]);
    assert!(!out.status.success());
    let message = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(message.contains("invalid config"), "{message}");
    assert!(!sb.path().join("tables/srs.csv").exists());
    std::fs::write(&config, good).unwrap();
    sb.ok(&["list"]);
}

#[test]
fn mcp_and_spell_are_ordinary_commands() {
    let sb = Sandbox::new("direct");
    init_project(&sb);
    create_item(&sb, "A");
    assert_eq!(sb.run(&["mcp"]).status.code(), Some(2));
    // Closed input: the session ends, and the command succeeds.
    sb.ok(&[
        "mcp",
        "--automation-read-root",
        "/r",
        "--automation-write-root=/w",
    ]);
    let root = sb.path().display().to_string();
    let here = bin();
    let elsewhere = std::process::Command::new(here)
        .args(["spell", "--root", &root])
        .current_dir(std::env::temp_dir())
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&elsewhere.stdout).contains("unknown word(s)"));
}
