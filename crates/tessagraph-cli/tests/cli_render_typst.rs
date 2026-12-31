//! Coverage of the CLI Typst branches: PDF rendering (simple document, --all,
//! --draft with watermark, --repair-templates) and the ISO 7200 diagram
//! (SVG folios + PDF). The typst binary is installed by the CI and present
//! in the sandbox — rendering is exercised for real.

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
        "tsg-typ-{tag}-{}-{}",
        std::process::id(),
        std::time::UNIX_EPOCH.elapsed().expect("clock").as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("mkdir");
    d
}

/// Scaffolded project with a `must` requirement traced to a test case
/// (`doc: SRS`) — enough to render a document and draw a graph.
fn projet(tag: &str) -> PathBuf {
    let root = sandbox(tag);
    let r = root.to_str().expect("utf8").to_string();
    let o = run(&["--root", &r, "init"]);
    assert!(o.status.success(), "init: {}", sortie(&o));
    std::fs::write(
        root.join("items").join("REQ-0001.md"),
        "---\nid: REQ-0001\nkind: requirement\ntitle: Braking\nstatus: draft\nrevision: 1\nowner: a\ndoc: SRS\nsection: \"1\"\nattrs:\n  priority: must\nlinks:\n  - rel: verified_by\n    to: TC-0001\n---\n\nThe system must brake.\n",
    )
    .expect("seed REQ");
    std::fs::write(
        root.join("items").join("TC-0001.md"),
        "---\nid: TC-0001\nkind: testcase\ntitle: Brake test\nstatus: draft\nrevision: 1\nowner: b\ndoc: SRS\nsection: \"1\"\n---\n\nTest case.\n",
    )
    .expect("seed TC");
    root
}

fn pdf_non_vide(p: &Path) -> bool {
    p.is_file() && std::fs::metadata(p).map(|m| m.len() > 100).unwrap_or(false)
}

fn pdfs_de(d: &Path, out: &mut Vec<std::path::PathBuf>) {
    if let Ok(entries) = std::fs::read_dir(d) {
        for e in entries.flatten() {
            let chemin = e.path();
            if chemin.is_dir() {
                pdfs_de(&chemin, out);
            } else if chemin.extension().and_then(|x| x.to_str()) == Some("pdf") {
                out.push(chemin);
            }
        }
    }
}

/// `doc import <id>`: creates `.tessagraph/docs/<id>.yaml`, required by all
/// renders (lesson from previous cycles). Syntax variants tried.
fn doc_import(r: &str, id: &str) -> bool {
    for variante in [vec!["doc", "import", id], vec!["doc", "new", id]] {
        let mut args = vec!["--root".to_string(), r.to_string()];
        args.extend(variante.iter().map(|s| s.to_string()));
        let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        let o = run(&refs);
        if o.status.success() {
            return true;
        }
    }
    false
}

#[test]
fn rendus_typst_document_all_draft_et_repair() {
    let root = projet("doc");
    let r = root.to_str().expect("utf8").to_string();
    let out = root.join("out");

    // rendering requires the document spec (doc import creates .tessagraph/docs/SRS.yaml)
    assert!(doc_import(&r, "SRS"), "doc import SRS required for any render");

    // simple document
    let o = run(&["--root", &r, "render", "SRS", "-o", out.to_str().expect("utf8")]);
    assert!(o.status.success(), "render SRS: {}", sortie(&o));
    let mut produits = Vec::new();
    pdfs_de(&out, &mut produits);
    assert!(
        produits.iter().any(|p| pdf_non_vide(p)),
        "at least one non-empty PDF expected in {:?}",
        out
    );

    // watermarked draft (-draft suffix)
    let o = run(&[
        "--root",
        &r,
        "render",
        "SRS",
        "--draft",
        "-o",
        out.to_str().expect("utf8"),
    ]);
    assert!(o.status.success(), "render --draft: {}", sortie(&o));

    // every declared document
    let o = run(&["--root", &r, "render", "--all", "-o", out.to_str().expect("utf8")]);
    assert!(o.status.success(), "render --all: {}", sortie(&o));

    // template reinstallation (no doc nor --all → immediate return)
    let o = run(&["--root", &r, "render", "--repair-templates"]);
    assert!(o.status.success(), "render --repair-templates: {}", sortie(&o));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn rendu_diagramme_folios_svg_et_pdf() {
    let root = projet("diag");
    let r = root.to_str().expect("utf8").to_string();
    let out = root.join("out");
    let svgdir = root.join("svgs");
    assert!(doc_import(&r, "SRS"), "doc import SRS required for the diagram");
    let o = run(&[
        "--root",
        &r,
        "render-diagram",
        "SRS",
        "-o",
        out.join("diag.pdf").to_str().expect("utf8"),
        "--svg-dir",
        svgdir.to_str().expect("utf8"),
    ]);
    assert!(o.status.success(), "render-diagram: {}", sortie(&o));
    assert!(pdf_non_vide(&out.join("diag.pdf")), "diag.pdf expected");
    assert!(
        std::fs::read_dir(&svgdir).map(|d| d.count() > 0).unwrap_or(false),
        "at least one folio SVG expected in {svgdir:?}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn redline_pdf_entre_deux_baselines() {
    let root = projet("red");
    let r = root.to_str().expect("utf8").to_string();
    assert!(doc_import(&r, "SRS"), "doc import SRS required for the redline");
    // the baseline must capture a VCS revision: git commit the project first
    for args in [
        vec!["init", "-q"],
        vec!["add", "-A"],
        vec![
            "-c",
            "user.email=t@t.local",
            "-c",
            "user.name=t",
            "commit",
            "-q",
            "-m",
            "state A",
            "--allow-empty",
        ],
    ] {
        let mut cmd = Command::new("git");
        cmd.current_dir(&root).args(&args);
        let o = cmd.output().expect("git");
        assert!(o.status.success(), "git {:?} : {}", args, sortie(&o));
    }
    // baseline creation syntax: variants tried
    let mut bl_a = false;
    for variante in [
        vec!["baseline", "create", "BL-A"],
        vec!["baselines", "create", "BL-A"],
        vec!["baseline", "BL-A"],
    ] {
        let mut args = vec!["--root".to_string(), r.clone()];
        args.extend(variante.iter().map(|s| s.to_string()));
        let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        let o = run(&refs);
        if o.status.success() {
            bl_a = true;
            break;
        }
    }
    assert!(bl_a, "no variant of `baseline create BL-A` succeeded");
    let o = run(&[
        "--root",
        &r,
        "render-redline",
        "SRS",
        "--from",
        "BL-A",
        "--to",
        "worktree",
        "-o",
        root.join("red.pdf").to_str().expect("utf8"),
    ]);
    assert!(o.status.success(), "render-redline: {}", sortie(&o));
    assert!(pdf_non_vide(&root.join("red.pdf")), "red.pdf expected");
    let _ = std::fs::remove_dir_all(&root);
}
