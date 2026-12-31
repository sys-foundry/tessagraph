//! Integration tests: the `tessagraph` **binary** is driven like a user
//! would drive it (init → new → list → check → status), in a temporary directory.
//!
//! The "integration" tier of the CI: they cross the CLI, the loading of the
//! configuration, file writing and the validation rules — everything the
//! `tessagraph-core` unit tests do not cover together.

// Test crates: unwrap/expect/panic are normal mechanisms there; the
// slices/arithmetic below are bounded by construction (prefix scans of
// identifiers) — ANSSI debt documented in MIGRATION_TESSAGRAPH.md.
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
        let dir = std::env::temp_dir().join(format!("tessagraph-it-{tag}-{nanos}"));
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
    assert!(
        out.status.code().is_some(),
        "{what} was killed by a signal: {out:?}"
    );
}

fn init_project(sb: &Sandbox) {
    let out = sb.ok(&["init", "--key", "TST", "Test project"]);
    assert!(out.contains("TST"), "init output should name the key: {out}");
    assert!(sb.path().join("items").is_dir(), "init must create items/");
    let cfg = sb.path().join(".tessagraph/config.yaml");
    assert!(cfg.is_file(), "init must create .tessagraph/config.yaml");
    let text = std::fs::read_to_string(&cfg).expect("config is readable");
    assert!(
        text.contains("TST"),
        "the project key must be written in the config"
    );
}

/// The first item kind accepted by the default configuration.
fn create_item(sb: &Sandbox, title: &str) -> String {
    let mut last = String::new();
    for kind in ["req", "requirement", "stakeholder", "risk", "tc"] {
        let out = sb.run(&["new", kind, title]);
        if out.status.success() {
            let stdout = String::from_utf8_lossy(&out.stdout).to_string();
            return find_id(&stdout)
                .unwrap_or_else(|| panic!("`new {kind}` succeeded but printed no id: {stdout}"));
        }
        last = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    panic!("no known object type accepted by the default configuration:\n{last}");
}

#[test]
fn init_puis_creation_puis_listage() {
    let sb = Sandbox::new("cycle");
    init_project(&sb);

    let first = create_item(&sb, "The system must brake in less than 120 ms");
    let second = create_item(&sb, "The system must log every braking event");
    assert_ne!(first, second, "two items must not share an identifier");

    let files: Vec<_> = std::fs::read_dir(sb.path().join("items"))
        .expect("items/ is readable")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(files.len(), 2, "one Markdown file per item, got {files:?}");
    assert!(
        files.iter().any(|f| f.starts_with(&first)),
        "the file name must carry the identifier: {files:?}"
    );

    let listed = sb.ok(&["list"]);
    assert!(
        listed.contains(&first) && listed.contains(&second),
        "list must show both items: {listed}"
    );
}

#[test]
fn check_est_deterministe_et_ne_panique_pas() {
    let sb = Sandbox::new("check");
    init_project(&sb);
    create_item(&sb, "Requirement verified by the CI");

    let a = sb.run(&["check"]);
    let b = sb.run(&["check"]);
    assert_no_panic(&a, "check");
    assert_eq!(
        a.status.code(),
        b.status.code(),
        "check must be deterministic (exit code)"
    );
    assert_eq!(a.stdout, b.stdout, "check must be deterministic (output)");
    assert!(
        matches!(a.status.code(), Some(0) | Some(1)),
        "check exits 0 (clean) or 1 (findings), got {:?}",
        a.status.code()
    );
    assert!(
        !a.stdout.is_empty() || !a.stderr.is_empty(),
        "check must say something"
    );
}

#[test]
fn transitions_invalides_sont_refusees_proprement() {
    let sb = Sandbox::new("workflow");
    init_project(&sb);
    let id = create_item(&sb, "Requirement whose lifecycle is tested");

    // Nonexistent state: refusal, nonzero code, no panic.
    let bogus = sb.run(&["status", &id, "state_that_does_not_exist"]);
    assert_no_panic(&bogus, "status (unknown state)");
    assert!(!bogus.status.success(), "an unknown state must be refused");

    // Nonexistent item: clean refusal.
    let ghost = sb.run(&["show", "TST-9999"]);
    assert_no_panic(&ghost, "show (unknown id)");
    assert!(!ghost.status.success(), "an unknown identifier must be refused");

    // And the real item is still there, intact.
    let listed = sb.ok(&["list"]);
    assert!(
        listed.contains(&id),
        "a refused transition must not destroy the item: {listed}"
    );
}

#[test]
fn erreurs_d_usage_ne_paniquent_pas() {
    let sb = Sandbox::new("usage");
    init_project(&sb);

    // Unknown subcommand.
    let unknown = sb.run(&["nonexistent-command"]);
    assert_no_panic(&unknown, "unknown subcommand");
    assert!(!unknown.status.success(), "an unknown subcommand must fail");

    // Missing required argument.
    let bare = sb.run(&["new"]);
    assert_no_panic(&bare, "new without arguments");
    assert!(!bare.status.success(), "missing arguments must fail");

    // `init` in an already-initialised project: explicit refusal, no overwrite.
    let again = sb.run(&["init", "--key", "TST", "Test project"]);
    assert_no_panic(&again, "double init");
    assert!(
        !again.status.success(),
        "re-initialising an existing project must be refused"
    );
}

#[test]
fn show_affiche_l_objet_existant() {
    let sb = Sandbox::new("show-ok");
    init_project(&sb);
    let id = create_item(&sb, "Displayable requirement");
    let out = sb.ok(&["show", &id]);
    assert!(
        out.contains("Displayable requirement"),
        "show prints the title: {out}"
    );
}

#[test]
fn titres_identiques_produisent_des_ids_distincts() {
    let sb = Sandbox::new("doublons");
    init_project(&sb);
    let a = create_item(&sb, "Same title");
    let b = create_item(&sb, "Same title");
    assert_ne!(a, b, "two creations same title -> distinct ids");
}

#[test]
fn titre_unicode_accepte_sans_panic() {
    let sb = Sandbox::new("unicode");
    init_project(&sb);
    let out = sb.run(&["new", "req", "Title — Ω漢字"]);
    assert_no_panic(&out, "new unicode");
    assert!(out.status.success(), "a unicode title must be accepted: {out:?}");
    let listed = sb.ok(&["list"]);
    assert!(!listed.is_empty());
}

#[test]
fn transition_valide_ne_detruit_pas_l_objet() {
    let sb = Sandbox::new("transition-ok");
    init_project(&sb);
    let id = create_item(&sb, "Requirement moving forward");
    let out = sb.run(&["status", &id, "in_review"]);
    assert_no_panic(&out, "status in_review");
    let listed = sb.ok(&["list"]);
    assert!(listed.contains(&id), "the item survives the transition: {listed}");
}
