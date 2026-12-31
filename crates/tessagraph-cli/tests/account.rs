//! `tessagraph account`, and the options of `serve` about accounts.

#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tg-account-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tessagraph"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}

fn account(dir: &Path, args: &[&str]) -> String {
    let mut all = vec!["account", "--accounts", "accounts.sqlite"];
    all.extend(args);
    let out = run(dir, &all);
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

/// What the command says when it refuses.
fn refusal(dir: &Path, args: &[&str]) -> String {
    let out = run(dir, args);
    assert!(!out.status.success(), "{args:?} was accepted");
    String::from_utf8(out.stderr).unwrap()
}

#[test]
fn accounts_roles_and_journal() {
    let dir = folder("all");
    let added = account(
        &dir,
        &["add", "alice", "--admin", "--url", "https://alm.example.org/"],
    );
    assert!(added.contains("\nhttps://alm.example.org/#invite="), "{added}");
    account(&dir, &["add", "bob", "--name", "Bob B."]);
    assert!(account(&dir, &["invite", "bob"]).contains("http://localhost:7801/#invite="));

    account(&dir, &["grant", "bob", "brakes", "author"]);
    account(&dir, &["grant", "testers", "brakes", "reader", "--group"]);
    let roles = account(&dir, &["roles", "brakes"]);
    assert!(
        roles.contains("bob\tauthor") && roles.contains("testers (group)\treader"),
        "{roles}"
    );
    account(&dir, &["revoke", "testers", "brakes", "--group"]);
    assert!(!account(&dir, &["roles", "brakes"]).contains("testers"));

    account(&dir, &["admin", "bob"]);
    account(&dir, &["admin", "bob", "--remove"]);
    account(&dir, &["disable", "bob"]);
    let list = account(&dir, &["list"]);
    assert!(list.contains("alice\talice\tadministrator, invited"), "{list}");
    assert!(list.contains("bob\tBob B.\tinvited, blocked"), "{list}");
    account(&dir, &["enable", "bob"]);
    assert!(!account(&dir, &["list"]).contains("blocked"));

    let journal = account(&dir, &["journal", "--limit", "1"]);
    assert_eq!(journal.lines().count(), 2, "{journal}");
    assert!(journal.contains("(command line)"), "{journal}");
    assert_eq!(account(&dir, &["journal", "--csv"]).lines().count(), 11);
    assert!(account(&dir, &["journal", "--verify"]).starts_with("10 entries, unbroken"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_mistyped_file_creates_nothing() {
    let dir = folder("typo");
    assert!(refusal(&dir, &["account", "--accounts", "acounts.sqlite", "list"]).contains("no accounts file"));
    assert!(refusal(&dir, &["serve", "--accounts", "acounts.sqlite"]).contains("no accounts file"));
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_shared_server_needs_accounts() {
    let dir = folder("shared");
    assert!(run(&dir, &["init", "Demo"]).status.success());
    for shared in [["--host", "0.0.0.0"], ["--allow-host", "alm.example.org"]] {
        let said = refusal(&dir, &["serve", "--port", "0", shared[0], shared[1]]);
        assert!(said.contains("--no-auth"), "{said}");
    }
    // Half a declaration of the identity provider is a mistake.
    let half = [
        "serve",
        "--accounts",
        "x",
        "--oidc-issuer",
        "https://idm.example.org",
    ];
    assert!(refusal(&dir, &half).contains("--oidc-client-id"));
    // The accounts file would be committed with the project.
    let inside = ["account", "--accounts", "accounts.sqlite", "add", "alice"];
    assert!(refusal(&dir, &inside).contains("outside the project"));
    let _ = std::fs::remove_dir_all(&dir);
}
