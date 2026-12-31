// ANSSI 0.1.2: exception scoped to this file (historical 2021 core) —
// slices/casts bounded by render construction; `.get()`/
// `TryFrom` en 0.2.0. The rest of the crate is under strict gate.
#![allow(
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]
//! Document rendering: repository -> JSON -> Typst -> PDF.
//!
//! The Rust side never lays out a page. It produces a *document model* (the
//! data a requirements document is made of) and hands it to Typst, which is a
//! real typesetting engine: fast, deterministic, one static binary.

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::config::DocDef;
use crate::graph;
use crate::matrix;
use crate::md;
use crate::model::{Kind, Status};
use crate::store::Project;
use crate::validate;

/// The Typst binary to run: `TESSAGRAPH_TYPST`, then the copy the Debian
/// package installs, then `typst` on `PATH`.
pub fn typst_bin() -> String {
    std::env::var("TESSAGRAPH_TYPST").unwrap_or_else(|_| {
        std::env::current_exe()
            .ok()
            .and_then(|exe| bundled_typst(&exe))
            .unwrap_or_else(|| "typst".to_string())
    })
}

/// `<prefix>/lib/tessagraph/typst` for an executable in `<prefix>/bin`.
fn bundled_typst(exe: &Path) -> Option<String> {
    let path = exe.parent()?.parent()?.join("lib/tessagraph/typst");
    path.is_file().then(|| path.to_string_lossy().into_owned())
}

/// One render at a time in this process: the templates read shared files of the
/// build directory (`cards.typ`, the JSON model) that belong to one document.
static RENDER_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Longest run of words separated by periods that is looked up as one identifier.
const MAX_ID: usize = 128;

/// Replace every whole identifier found in `labels`, in one pass: `REQ-1000`
/// is left alone inside `REQ-10000`, and a label is never replaced again.
fn relabel_text(text: &str, labels: &std::collections::HashMap<String, String>) -> String {
    // A prefix may hold a period (`SYS.REQ-0001`): the longest match wins, else
    // the period separates two words.
    let word = |c: char| c.is_alphanumeric() || c == '-' || c == '_' || c == '.';
    let relabel = |token: &str| {
        // Punctuation glued to an identifier (`REQ-0001-`) is not part of it.
        let id = token.trim_matches(['-', '_', '.']);
        labels.get(id).map(|label| token.replacen(id, label, 1))
    };
    // The most words from the start that make an identifier, else the first one.
    let longest = |token: &str| {
        let ends: Vec<usize> = token
            .match_indices('.')
            .map(|(at, _)| at + 1)
            .take_while(|end| *end <= MAX_ID)
            .chain((token.len() <= MAX_ID).then_some(token.len()))
            .collect();
        ends.iter()
            .rev()
            .filter_map(|end| token.get(..*end))
            .find_map(|part| relabel(part).map(|label| (part.to_string(), Some(label))))
            .unwrap_or_else(|| {
                // One word is looked up whatever its length.
                let first = token.split_inclusive('.').next().unwrap_or(token);
                (first.to_string(), relabel(first))
            })
    };
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(word) {
        let (gap, tail) = rest.split_at(start);
        out.push_str(gap);
        let end = tail.find(|c| !word(c)).unwrap_or(tail.len());
        let (token, after) = tail.split_at(end);
        match relabel(token) {
            Some(label) => out.push_str(&label),
            None => {
                let mut left = token;
                while !left.is_empty() {
                    let (part, label) = longest(left);
                    out.push_str(label.as_deref().unwrap_or(&part));
                    left = left.strip_prefix(part.as_str()).unwrap_or_default();
                }
            }
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// R-25: systematic relabel — every canonical identifier in the document JSON
/// is replaced by its composed form (display template), consistently
/// (items, sections, matrix, links): the template never prints the raw ID.
fn relabel_canonical_ids(v: &mut serde_json::Value, map: &std::collections::HashMap<String, String>) {
    match v {
        serde_json::Value::String(s) => *s = relabel_text(s, map),
        serde_json::Value::Array(a) => {
            for x in a {
                relabel_canonical_ids(x, map);
            }
        }
        serde_json::Value::Object(o) => {
            for (_, x) in o.iter_mut() {
                relabel_canonical_ids(x, map);
            }
        }
        _ => {}
    }
}

/// Build the JSON document model consumed by the Typst templates.
pub fn document_json(p: &Project, doc_id: &str) -> Result<Value> {
    let doc = p
        .config
        .doc(doc_id)
        .with_context(|| format!("unknown document `{doc_id}`"))?
        .clone();

    // Process-verbal: for every test case, join the declared steps of the
    // procedure with the measured values of the latest run, and let the engine
    // judge each step when the expected result carries a measurable bound.
    let latest_runs = crate::suspect::latest_runs(p);
    let pv_of = |case_id: &str| -> Vec<Value> {
        let case = p.items.get(case_id);
        let steps: Vec<(String, String)> = case
            .and_then(|c| c.attrs.get("steps"))
            .map(|raw| {
                raw.lines()
                    .filter(|l| !l.trim().is_empty())
                    .map(|l| match l.split_once("=>") {
                        Some((a, e)) => (a.trim().to_string(), e.trim().to_string()),
                        None => (l.trim().to_string(), String::new()),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let latest = latest_runs.get(case_id);
        let measured: std::collections::BTreeMap<String, (String, String)> = latest
            .and_then(|r| r.attrs.get("results"))
            .map(|raw| {
                raw.lines()
                    .filter_map(|l| l.split_once('='))
                    .map(|(n, rest)| {
                        let mut bits = rest.split('|');
                        let v = bits.next().unwrap_or("").trim().to_string();
                        let c = bits.next().unwrap_or("").trim().to_ascii_uppercase();
                        (n.trim().to_string(), (v, c))
                    })
                    .collect()
            })
            .unwrap_or_default();
        steps
            .iter()
            .enumerate()
            .map(|(i, (action, expected))| {
                let key = (i + 1).to_string();
                let (value, declared) = measured.get(&key).cloned().unwrap_or_default();
                let auto = crate::conform::judge(expected, &value);
                json!({
                    "n": i + 1,
                    "action": action,
                    "expected": expected,
                    "measured": value,
                    "declared": declared,
                    "auto": match auto { Some(true) => "ok", Some(false) => "ko", None => "" },
                })
            })
            .collect()
    };

    let suspects = crate::suspect::suspect_ids(p);
    let items = p.doc_items(&doc);
    let known: HashSet<String> = items.iter().map(|i| i.id.clone()).collect();
    let reverse = graph::reverse_index(p);

    // Document structure: front matter / main body / appendices, each with its
    // own heading numbering (see docspec.rs). Grouping is driven by the
    // document's own YAML, not by the order items happen to be read in.
    let spec = crate::docspec::DocSpec::load_or_default(&p.root, &doc);
    let refs: Vec<&crate::model::WorkItem> = items.to_vec();
    let (parts, unassigned) = spec.assemble(&refs);

    // Outline number per artefact, from the document structure (not from the
    // heading numbering, which stays untouched).
    let mut outline_of: std::collections::HashMap<String, String> = Default::default();
    let mut caption_ctx: std::collections::HashMap<String, crate::md::Captions> = Default::default();
    // Document-level default only: each object carries its own context, so a
    // mutualised artefact (MUT) keeps its identity inside any document.
    let doc_context = spec.attr("context").trim().to_ascii_uppercase();
    let ctx_of = |item: &crate::model::WorkItem| -> String {
        let own = item.context.trim().to_ascii_uppercase();
        if own.is_empty() {
            doc_context.clone()
        } else {
            own
        }
    };
    for part in &parts {
        for sec in &part.sections {
            caption_ctx.insert(
                sec.number.clone() + "|" + &sec.label,
                crate::md::Captions::for_section(&sec.number),
            );
            for (i, id) in sec.items.iter().enumerate() {
                if let Some(n) = sec.outlines.get(i) {
                    outline_of.insert(id.clone(), n.clone());
                }
            }
        }
    }
    // One caption context per section: tables and figures number 1.1-1, 1.1-2 …
    let mut section_of: std::collections::HashMap<String, String> = Default::default();
    for part in &parts {
        for sec in &part.sections {
            for id in &sec.items {
                section_of.insert(id.clone(), sec.number.clone() + "|" + &sec.label);
            }
        }
    }

    // Acronyms: project registry, expansion at first occurrence, and
    // list inserted at the top of the document. A first pass "probes" the whole
    // document to learn the acronyms actually used; the second one expands.
    let acr_regs = crate::acronym::registry(p);
    let mut acr_probe = crate::acronym::Expander::new(acr_regs.clone());
    for item in &items {
        // Title then body: the document's order of appearance, so that the
        // first occurrence be the one the reader actually meets.
        acr_probe.expand(&item.title);
        acr_probe.expand(&item.body);
    }
    let acr_table = crate::acronym::markdown_table(&acr_probe.used());
    let acr_first: Option<String> = parts
        .iter()
        .flat_map(|part| part.sections.iter())
        .flat_map(|sec| sec.items.iter())
        .next()
        .cloned();

    // Expansion in document order: title first, body next, so that the
    // first occurrence be the one the reader sees first.
    let mut acr_text: std::collections::HashMap<String, (String, String)> = Default::default();
    {
        let mut exp = crate::acronym::Expander::new(acr_regs.clone());
        for part in &parts {
            for sec in &part.sections {
                for id in &sec.items {
                    if let Some(it) = p.items.get(id) {
                        let title = exp.expand(&it.title);
                        let body = exp.expand(&it.body);
                        acr_text.insert(id.clone(), (title, body));
                    }
                }
            }
        }
        // Items outside the document structure keep unexpanded text
        // rather than an empty string: content is never lost.
        for item in &items {
            acr_text
                .entry(item.id.clone())
                .or_insert_with(|| (item.title.clone(), display_body(p, &item.body)));
        }
    }

    let items_json: Vec<Value> = items
        .iter()
        .map(|item| {
            let links: Vec<Value> = item
                .links
                .iter()
                .map(|l| {
                    let target = match p.items.get(&l.to) {
                        Some(t) => document_id(&p.config.prefix(t.kind), &t.pid, &t.id, &doc_context),
                        None => l.to.clone(),
                    };
                    let (ts, tt) = match p.items.get(&l.to) {
                        Some(t) => (t.status.as_str().to_string(), t.title.clone()),
                        None => (String::new(), String::new()),
                    };
                    json!({
                        "rel": l.rel,
                        "to": l.to,
                        "to_doc": target,
                        "to_title": tt,
                        "to_status": ts,
                    })
                })
                .collect();
            let body_typst = {
                let key = section_of.get(&item.id).cloned().unwrap_or_default();
                let expanded = acr_text
                    .get(&item.id)
                    .cloned()
                    .unwrap_or_else(|| (item.title.clone(), item.body.clone()));
                let mut source = expanded.1;
                if Some(&item.id) == acr_first.as_ref() && !acr_table.is_empty() {
                    source = format!("{acr_table}\n\n{source}");
                }
                match caption_ctx.get_mut(&key) {
                    Some(caps) => md::to_typst_numbered(&source, &known, caps),
                    None => md::to_typst(&source, &known),
                }
            };
            let doc_id_of = |other: &str| -> String {
                match p.items.get(other) {
                    Some(o) => document_id(&p.config.prefix(o.kind), &o.pid, &o.id, &ctx_of(o)),
                    None => other.to_string(),
                }
            };
            let backlinks: Vec<Value> = reverse
                .get(&item.id)
                .map(|entries| {
                    entries
                        .iter()
                        .map(|(rel, from)| {
                            json!({
                                "rel": rel,
                                "from": from,
                                "from_title": p.items.get(from).map(|t| t.title.clone()).unwrap_or_default(),
                                "from_status": p.items.get(from).map(|t| t.status.as_str().to_string()).unwrap_or_default(),
                                "from_doc": doc_id_of(from),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();

            json!({
                "id": item.id,
                "kind": item.kind.as_str(),
                "kind_label": item.kind.label(),
                "title": acr_text
                    .get(&item.id)
                    .map(|(t, _)| t.clone())
                    .unwrap_or_else(|| item.title.clone()),
                "status": item.status.as_str(),
                "revision": item.revision,
                "owner": item.owner,
                "doc": item.doc,
                "section": item.section,
                "attrs": item.attrs,
                "links": links,
                "backlinks": backlinks,
                "outline": outline_of.get(&item.id).cloned().unwrap_or_default(),
                "doc_id": display_label(p, item),
                "context": item.context.clone(),
                "pid": item.pid.clone(),
                "suspect": suspects.get(&item.id).cloned().unwrap_or_default(),
                "pv": if item.kind.as_str() == "testcase" { pv_of(&item.id) } else { Vec::new() },
                "body": body_typst,
            })
        })
        .collect();

    // Latest execution verdict per test case. The traceability matrix colours
    // on it: a test whose last run failed no longer counts as coverage.
    // Keyed by label, like the columns the template looks them up with.
    let verdicts: std::collections::BTreeMap<String, String> = latest_runs
        .iter()
        .map(|(case, run)| {
            let label = p.items.get(case).map(|c| display_label(p, c));
            let verdict = run.attrs.get("verdict").cloned().unwrap_or_default();
            (label.unwrap_or_else(|| case.clone()), verdict)
        })
        .collect();

    // Procedure documents describe test cases that live in the *test* document,
    // not in themselves: a procedure is a view over the project's cases.
    let proc_doc = doc.template.contains("proc") || doc.id.contains("PROC") || doc.id == "TPR";
    let all_cases: Vec<Value> = if proc_doc {
        let mut v: Vec<Value> = p
            .items
            .values()
            .filter(|i| i.kind.as_str() == "testcase")
            .map(|i| {
                json!({
                    "id": i.id,
                    "title": i.title,
                    "status": i.status.as_str(),
                    "section": i.section,
                    "doc": i.doc,
                    "outline": "",
                    "doc_id": display_label(p, i),
                    "pid": i.pid.clone(),
                    "context": i.context.clone(),
                    "attrs": i.attrs,
                    "body": md::to_typst(&i.body, &known),
                })
            })
            .collect();
        v.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
        v
    } else {
        Vec::new()
    };

    let histogram = validate::status_histogram(p);
    let coverage = validate::coverage(p);

    // Blade: the matrix is always computed for requirement -> test case, and is
    // only rendered by the traceability template.
    let (matrix_rows, matrix_cols, relation, row_kind, col_kind) =
        match matrix::build(p, Kind::Requirement(), Kind::Testcase()) {
            Ok(m) => {
                let rows: Vec<Value> = m
                    .rows
                    .iter()
                    .map(|r| {
                        json!({
                            "id": r.id,
                            "title": r.title,
                            "status": r.status.as_str(),
                            "cells": r.cells.iter().map(|c| c.as_str()).collect::<Vec<_>>(),
                        })
                    })
                    .collect();
                let cols: Vec<Value> = m
                    .columns
                    .iter()
                    .map(|c| json!({"id": c.id, "title": c.title, "status": c.status.as_str()}))
                    .collect();
                (
                    rows,
                    cols,
                    m.relation.clone(),
                    m.from.as_str().to_string(),
                    m.to.as_str().to_string(),
                )
            }
            Err(_) => (
                Vec::new(),
                Vec::new(),
                String::new(),
                String::new(),
                String::new(),
            ),
        };

    let mut payload = json!({
        "project": {"name": p.config.project, "key": p.config.key},

        "stats": {
            "items": items.len(),
            "total_repo": p.items.len(),
            "by_status": histogram,
            "coverage": {
                "covered": coverage.covered,
                "verified": coverage.verified,
                "total": coverage.total,
                "pct": coverage.pct(),
            },
        },
        "all_cases": all_cases,
        "parts": parts,
        "unassigned": unassigned,
        "doc": {"id": doc.id, "title": doc.title, "template": doc.template, "attrs": spec.attrs},
        "sections": parts.iter().flat_map(|part| part.sections.iter().map(|sec| json!({
            "name": if sec.number.is_empty() { sec.label.clone() } else { format!("{} {}", sec.number, sec.label) },
            "ids": sec.items,
        }))).collect::<Vec<_>>(),
        "items": items_json,
        "matrix": {
            "relation": relation,
            "from_kind": row_kind,
            "to_kind": col_kind,
            "rows": matrix_rows,
            "cols": matrix_cols,
            "verdicts": verdicts,
        },
    });
    let labels: std::collections::HashMap<String, String> = p
        .items
        .iter()
        .flat_map(|(oid, it)| {
            let lbl = display_label(p, it);
            [(oid.clone(), lbl.clone()), (oid.replace('-', "_"), lbl)]
        })
        .collect();
    relabel_canonical_ids(&mut payload, &labels);
    Ok(payload)
}

/// Render one document to PDF. Returns the output path.
pub fn render_doc(p: &Project, doc_id: &str, out_dir: &Path) -> Result<PathBuf> {
    render_doc_as(p, doc_id, out_dir, false)
}

/// Render a document as an uncontrolled draft: watermarked on every page, named
/// `KEY-DOC-draft.pdf`, and stamped with the moment it was taken. This is
/// the artefact you circulate for publication review — it is explicitly *not*
/// the controlled release, and the template says so on the page itself.
pub fn render_doc_as(p: &Project, doc_id: &str, out_dir: &Path, draft: bool) -> Result<PathBuf> {
    let mut doc: DocDef = p
        .config
        .doc(doc_id)
        .with_context(|| format!("unknown document `{doc_id}`"))?
        .clone();
    // Presentation is resolved, not hard-coded: the document's own template,
    // else its document type's, else the first usable one.
    let spec_for_template = crate::docspec::DocSpec::load_or_default(&p.root, &doc);
    doc.template =
        crate::doctypes::resolve_template(&p.root, &doc.id, &doc.template, spec_for_template.attr("type"));
    let _render = RENDER_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    write_card_glue(p, &doc.id)?;

    let data = document_json(p, &doc.id)?;
    let build_dir = p.build_dir();
    fs::create_dir_all(&build_dir)?;
    let json_path = build_dir.join(format!("{}.json", doc.id));
    fs::write(&json_path, serde_json::to_string_pretty(&data)?)
        .with_context(|| format!("cannot write {}", json_path.display()))?;

    let template = p.templates_dir().join(format!("{}.typ", doc.template));
    // The document's own spec wins: config.yaml holds a bootstrap default,
    // the docspec is the document. Otherwise a document created with a
    // template would silently render with the project default instead.
    let doc_spec = crate::docspec::DocSpec::load_or_default(&p.root, &doc);
    let template = if doc_spec.template.trim().is_empty() {
        template
    } else {
        p.templates_dir()
            .join(format!("{}.typ", doc_spec.template.trim()))
    };
    if !template.is_file() {
        bail!(
            "missing template `{}` — run `tessagraph render --repair-templates` or restore it",
            template.display()
        );
    }

    fs::create_dir_all(out_dir)?;
    let suffix = if draft { "-draft" } else { "" };
    let out_pdf = out_dir.join(format!("{}-{}{}.pdf", p.config.key, doc.id, suffix));

    let mut cmd = Command::new(typst_bin());
    cmd.arg("compile")
        .arg("--root")
        .arg(&p.root)
        .arg("--input")
        .arg(format!("doc={}", doc.id));
    let doc_spec = crate::docspec::DocSpec::load_or_default(&p.root, &doc);
    push_branding(&mut cmd, &p.schema.branding);
    let all_bodies = p
        .doc_items(&doc)
        .iter()
        .map(|i| count_blocks(&i.body))
        .fold((0usize, 0usize), |a, b| (a.0 + b.0, a.1 + b.1));
    push_doc_attrs(&mut cmd, &doc_spec, &p.root, all_bodies);
    if draft {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        cmd.arg("--input").arg("draft=1");
        cmd.arg("--input")
            .arg(format!("draft_at={}", tessagraph_core_iso(secs)));
    }
    let output = cmd.arg(&template).arg(&out_pdf).output().with_context(|| {
        format!(
            "cannot run `{}` — install Typst (https://typst.app) or set TESSAGRAPH_TYPST",
            typst_bin()
        )
    })?;

    if !output.status.success() {
        bail!(
            "typst failed on {}:\n{}",
            doc.id,
            String::from_utf8_lossy(&output.stderr)
        );
    }

    Ok(out_pdf)
}

/// Quick status of the document set, used by `tessagraph render --all`.
pub fn renderable_docs(p: &Project) -> Vec<String> {
    p.config.docs.iter().map(|d| d.id.clone()).collect()
}

/// All statuses that appear in a document, for the cover page.
pub fn doc_statuses(p: &Project, doc: &DocDef) -> Vec<(Status, usize)> {
    let mut counts: Vec<(Status, usize)> = Vec::new();
    for status in Status::all() {
        let n = p.doc_items(doc).iter().filter(|i| i.status == *status).count();
        if n > 0 {
            counts.push((*status, n));
        }
    }
    counts
}

/// Render any JSON model through one Typst template. The model is written to
/// `.tessagraph/build/<data_id>.json`; the template reads it with
/// `json("/.tessagraph/build/" + sys.inputs.at("data") + ".json")`.
pub fn render_template_json(
    p: &Project,
    template: &str,
    data_id: &str,
    data: &Value,
    out: &Path,
) -> Result<PathBuf> {
    let tpl = p.templates_dir().join(format!("{template}.typ"));
    if !tpl.is_file() {
        bail!("missing template `{}`", tpl.display());
    }
    let _render = RENDER_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    compile_json(p, &tpl, data_id, data, out)
}

/// In a comment of the template that knows every field of the review dossier.
const DOSSIER_FORMAT: &str = "review-dossier-format: 2";

/// Print the review dossier. A project has its own copy of the template: one
/// that dates from an older version would leave out what it does not know, so
/// the built-in template takes its place, and the answer is `false`.
pub fn render_dossier(p: &Project, data: &Value, out: &Path) -> Result<bool> {
    let own = p.templates_dir().join("dossier.typ");
    let current = fs::read_to_string(&own).is_ok_and(|text| text.contains(DOSSIER_FORMAT));
    let _render = RENDER_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tpl = if current {
        own
    } else {
        fs::create_dir_all(p.build_dir())?;
        let built_in = p.build_dir().join("dossier.typ");
        fs::write(&built_in, crate::store::TPL_DOSSIER)
            .with_context(|| format!("cannot write {}", built_in.display()))?;
        built_in
    };
    compile_json(p, &tpl, "dossier", data, out)?;
    Ok(current)
}

/// Hold `RENDER_LOCK` around it: the model goes through a file.
fn compile_json(p: &Project, tpl: &Path, data_id: &str, data: &Value, out: &Path) -> Result<PathBuf> {
    let build = p.build_dir();
    fs::create_dir_all(&build)?;
    let json_path = build.join(format!("{data_id}.json"));
    fs::write(&json_path, serde_json::to_string_pretty(data)?)?;
    if let Some(dir) = out.parent() {
        if !dir.as_os_str().is_empty() {
            fs::create_dir_all(dir)?;
        }
    }
    let mut cmd = Command::new(typst_bin());
    cmd.arg("compile")
        .arg("--root")
        .arg(&p.root)
        .arg("--input")
        .arg(format!("data={data_id}"));
    push_branding(&mut cmd, &p.schema.branding);
    let output = cmd.arg(tpl).arg(out).output().with_context(|| {
        format!(
            "cannot run `{}` — install Typst or set TESSAGRAPH_TYPST",
            typst_bin()
        )
    })?;
    if !output.status.success() {
        bail!(
            "typst failed on {}:\n{}",
            tpl.display(),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(out.to_path_buf())
}

fn tessagraph_core_iso(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 {
        yoe + era * 400 + 1
    } else {
        yoe + era * 400
    };
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02} UTC",
        rem / 3600,
        (rem % 3600) / 60
    )
}

/// Branding travels as one `--input` per field: Typst's `--input` is a flat
/// string map, and a JSON blob would have to be re-parsed at layout time.
fn push_branding(cmd: &mut Command, b: &crate::schema::Branding) {
    for (key, value) in [
        ("b_header_left", &b.header_left),
        ("b_header_center", &b.header_center),
        ("b_header_right", &b.header_right),
        ("b_footer_left", &b.footer_left),
        ("b_footer_center", &b.footer_center),
        ("b_footer_right", &b.footer_right),
        ("b_paper", &b.paper),
        ("b_accent", &b.accent),
        ("b_draft_banner", &b.draft_banner),
    ] {
        cmd.arg("--input").arg(format!("{key}={value}"));
    }
}

/// Document-level attributes (code, export control, confidentiality, logo)
/// travel as flat inputs, exactly like the branding fields.
/// Count captioned tables and figures in a Markdown body, so the front matter
/// can skip a list that would be empty.
fn count_blocks(md: &str) -> (usize, usize) {
    let lines: Vec<&str> = md.lines().collect();
    let mut tables = 0usize;
    let mut figures = 0usize;
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim();
        if t.starts_with('|')
            && lines
                .get(i + 1)
                .map(|n| {
                    let s = n.trim();
                    !s.is_empty() && s.chars().all(|c| matches!(c, '|' | '-' | ':' | ' '))
                })
                .unwrap_or(false)
        {
            tables += 1;
        }
        if t.starts_with("![") && t.ends_with(')') {
            figures += 1;
        }
    }
    (tables, figures)
}

fn push_doc_attrs(
    cmd: &mut Command,
    spec: &crate::docspec::DocSpec,
    root: &std::path::Path,
    counts: (usize, usize),
) {
    let gen_stamp = {
        // Pure Rust: UTC date-time of the render (consistent with Typst's
        // datetime.today(), in UTC, already used for "Generated").
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let days = secs.div_euclid(86400);
        let rem = secs.rem_euclid(86400);
        let (hh, mm) = (rem / 3600, (rem % 3600) / 60);
        let z = days + 719468;
        let era = z.div_euclid(146097);
        let doe = z - era * 146097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = if m <= 2 { y + 1 } else { y };
        format!("{:04}-{:02}-{:02} {:02}:{:02}", y, m, d, hh, mm)
    };
    let logo = spec.attr("logo");
    let logo_ok = !logo.trim().is_empty() && root.join(logo.trim()).is_file();
    for (key, value) in [
        ("doc_code", spec.attr("doc_code")),
        ("doc_number", spec.attr("doc_number")),
        ("doc_rev", spec.attr("doc_rev")),
        ("gen_datetime", gen_stamp.as_str()),
        ("export_control", spec.attr("export_control")),
        ("confidentiality", spec.attr("confidentiality")),
        ("footer_free", spec.attr("footer_right")),
        ("logo", if logo_ok { logo.trim() } else { "" }),
        (
            "toc_depth",
            if spec.attr("toc_depth").is_empty() {
                "3"
            } else {
                spec.attr("toc_depth")
            },
        ),
        (
            "page_offset",
            if spec.attr("page_offset").is_empty() {
                "1"
            } else {
                spec.attr("page_offset")
            },
        ),
        (
            "page_total_offset",
            if spec.attr("page_total_offset").is_empty() {
                "0"
            } else {
                spec.attr("page_total_offset")
            },
        ),
        ("table_of_tables", spec.attr("table_of_tables")),
        ("table_of_figures", spec.attr("table_of_figures")),
        ("table_count", &counts.0.to_string()),
        ("figure_count", &counts.1.to_string()),
    ] {
        cmd.arg("--input").arg(format!("{key}={value}"));
    }
}

/// Branding travels as one `--input` per field: Typst's `--input` is a flat
/// string map, and a JSON blob would have to be re-parsed at layout time.
/// Document-level attributes (code, export control, confidentiality, logo)
/// travel as flat inputs, exactly like the branding fields.
/// Count captioned tables and figures in a Markdown body, so the front matter
/// can skip a list that would be empty.
/// First pass: ask Typst where each part starts (page numbers of the
/// `<tessagraph-mark>` markers) and how long the document is. The header then
/// prints `PAGE A2 / A4` from plain arithmetic — no layout-time query, so the
/// number cannot disagree with the page it is printed on.
/// Document-facing identifier: `TYPE-CONTEXT-NUMBER`, the number coming from
/// the project-global id (`PR-10000` → `REQ-AEB-10000`). Falls back to the
/// internal id when the project has not been migrated yet.
/// R-25: display template resolution — never the raw ID.
pub fn display_label(p: &Project, item: &crate::model::WorkItem) -> String {
    let tpl = std::fs::read_to_string(p.root.join(".tessagraph/display.tmpl"))
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "{kind}-{context}-{number}".to_string());
    let kind = p.config.prefix(item.kind).to_ascii_uppercase();
    let context = item.context.trim().to_ascii_uppercase();
    let number = item.id.rsplit('-').next().unwrap_or("").to_string();
    let mut out = tpl
        .replace("{kind}", &kind)
        .replace("{context}", &context)
        .replace("{number}", &number);
    // empty segment (no context): clean up doubled dashes
    while out.contains("--") {
        out = out.replace("--", "-");
    }
    out.trim_matches('-').to_string()
}

/// Body: [[id]]/@id references show the target's template (never the raw ID).
fn display_body(p: &Project, body: &str) -> String {
    let labels = p
        .items
        .iter()
        .map(|(oid, it)| (oid.clone(), display_label(p, it)))
        .collect();
    relabel_text(body, &labels)
}

/// Document identifier of an item: its own context, or the default one of the
/// document it is shown in.
pub fn item_document_id(p: &Project, item: &crate::model::WorkItem, doc_context: &str) -> String {
    let context = match item.context.trim() {
        "" => doc_context.trim(),
        own => own,
    };
    document_id(
        &p.config.prefix(item.kind),
        &item.pid,
        &item.id,
        &context.to_ascii_uppercase(),
    )
}

pub fn document_id(prefix: &str, pid: &str, id: &str, context: &str) -> String {
    let number = if pid.trim().is_empty() {
        id.rsplit('-').next().unwrap_or("").to_string()
    } else {
        crate::store::Project::pid_number(pid)
    };
    if number.is_empty() {
        return id.to_string();
    }
    let prefix = prefix.to_ascii_uppercase();
    if context.is_empty() {
        return format!("{prefix}-{number}");
    }
    format!("{prefix}-{context}-{number}")
}

/// Generate `.tessagraph/build/cards.typ`: one import per type that ships a
/// custom card, plus a dispatcher the document template calls. Rust owns the
/// mechanics (which type maps to which file); Typst owns the markup.
pub fn write_card_glue(p: &Project, doc: &str) -> Result<PathBuf> {
    let mut body = String::from(
        "// Generated by Tessagraph — do not edit. Presentation dispatch only.\n\
         // Resolved for this document: document > object type > project.\n\
         #import \"/templates/tessagraph.typ\": item-card as tessagraph-default-card\n",
    );
    let mut arms = Vec::new();
    for t in &p.schema.types {
        if let Some(r) = crate::present::resolve(p, doc, &t.id) {
            let alias = format!("card-for-{}", t.id.replace(|c: char| !c.is_alphanumeric(), "-"));
            let rel = r.path.trim_start_matches("templates/").trim_start_matches('/');
            body.push_str(&format!("#import \"/templates/{rel}\": card as {alias}\n"));
            arms.push(format!("  if it.kind == \"{}\" {{ return {alias}(it) }}\n", t.id));
        }
    }
    body.push_str("\n#let render-card(it, doc: \"\") = {\n");
    for a in arms {
        body.push_str(&a);
    }
    body.push_str("  tessagraph-default-card(it)\n}\n");

    let dir = p.build_dir();
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("cards.typ");
    std::fs::write(&path, body)?;
    Ok(path)
}

/// Card snippets every project can start from, written on demand.
pub fn default_card_snippet(kind: &str) -> String {
    const TPL: &str = r##"// Card for KIND objects. `it` carries id, doc_id, pid, outline, title,
// status, attrs, body (Typst markup) and links. Everything below runs in
// markup mode: no leading '#' needed inside the content block.
#import "/templates/tessagraph.typ": accent, ink, ink-soft, ink-faint, font-sans, font-mono, status-tag, attr-line, link-row, chip

#let card(it) = block(
  width: 100%,
  breakable: true,
  inset: (left: 9pt, right: 6pt, top: 5pt, bottom: 7pt),
  stroke: (left: 2.2pt + accent, bottom: 0.4pt + rgb("#d8dde2")),
)[
  #grid(
    columns: (1fr, auto),
    align: (left + horizon, right + horizon),
    block[
      #if it.outline != none and it.outline != "" [
        #box(inset: (x: 3.4pt, y: 1.2pt), radius: 1.2pt, fill: accent.lighten(93%),
          text(font: font-mono, size: 6.8pt, weight: "bold", fill: accent, it.outline))
        #h(5pt)
      ]
      #text(font: font-mono, size: 7.8pt, weight: "bold", fill: accent,
        if it.doc_id != none and it.doc_id != "" { it.doc_id } else { it.id })
      #if it.pid != none and it.pid != "" [ #h(5pt) #text(font: font-mono, size: 6.5pt, fill: ink-faint, it.pid) ]
    ],
    status-tag(it.status),
  )
  #v(2.6pt)
  #text(font: font-sans, size: 10.4pt, weight: "bold", fill: ink, it.title)
  #v(1.4pt)
  #attr-line(it.attrs)
  #block(above: 3pt, below: 0pt, width: 100%)[#eval(it.body, mode: "markup", scope: (chip: chip))]
  // SPIKE-27: Rationale AFTER the statement (same order as the document view),
  // in its own airy block (end of the attr-line cramming).
  #if it.at("attrs", default: (:)).at("rationale", default: "") != "" [
    #block(above: 4.5pt, below: 0pt, width: 100%)[
      #text(font: font-sans, size: 6.3pt, tracking: 0.05em, fill: ink-faint, "RATIONALE")
      #h(3pt)
      #text(font: font-sans, size: 7.4pt, fill: ink-soft, it.at("attrs", default: (:)).rationale)
    ]
  ]
  #link-row(it)
]
"##;
    TPL.replace("KIND", kind)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::default_config;
    use crate::model::WorkItem;
    use std::collections::BTreeMap;

    /// Unique temporary root: every test gets its own tree.
    fn racine(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let r = std::env::temp_dir().join(format!("tsg-render-{tag}-{nanos}"));
        std::fs::create_dir_all(&r).ok();
        r
    }

    /// In-memory project: `document_json` and its satellites only read
    /// optional files (docspec, display template), absent here.
    fn projet(root: PathBuf, items: Vec<WorkItem>) -> Project {
        let mut map = BTreeMap::new();
        for it in items {
            map.insert(it.id.clone(), it);
        }
        Project {
            root,
            config: default_config("Test", "TST"),
            schema: crate::schema::Schema::default(),
            items: map.into_iter().collect(),
        }
    }

    #[test]
    fn identifiers_are_replaced_whole_and_once() {
        let labels = [
            ("REQ-1000", "REQ-AEB-1000"),
            ("REQ-10000", "REQ-MUT-10000"),
            ("A-1", "B-1"),
            ("B-1", "C-1"),
        ]
        .into_iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
        assert_eq!(
            relabel_text("[[REQ-10000]], REQ-1000- (A-1) XREQ-1000", &labels),
            "[[REQ-MUT-10000]], REQ-AEB-1000- (B-1) XREQ-1000"
        );
        assert_eq!(
            relabel_text("See REQ-1000.A-1.", &labels),
            "See REQ-AEB-1000.B-1."
        );
        let dotted = [("SYS.REQ-0001".to_string(), "SYS.REQ-AEB-0001".to_string())]
            .into_iter()
            .collect();
        assert_eq!(
            relabel_text("See SYS.REQ-0001.", &dotted),
            "See SYS.REQ-AEB-0001."
        );
        assert_eq!(
            relabel_text("a.SYS.REQ-0001.Next...SYS.REQ-0001.SYS.REQ-0002", &dotted),
            "a.SYS.REQ-AEB-0001.Next...SYS.REQ-AEB-0001.SYS.REQ-0002"
        );
        let leader = ".".repeat(5000);
        assert_eq!(relabel_text(&leader, &dotted), leader);
        let long = format!("{}-0001", "R".repeat(123));
        let labels = [(long.clone(), "label".to_string())].into();
        assert_eq!(relabel_text(&format!("{long}.Next"), &labels), "label.Next");
    }

    #[test]
    fn a_failed_run_reaches_the_relabelled_matrix() {
        let mut tc = WorkItem::new("TC-0001", Kind::Testcase(), "t");
        tc.context = "AEB".into();
        let mut run = WorkItem::new("TR-0001", Kind::new("testrun"), "r");
        run.attrs.insert("verdict".into(), "failed".into());
        run.add_link("executes", "TC-0001");
        let req = WorkItem::new("REQ-0001", Kind::Requirement(), "r");
        let p = projet(racine("verdicts"), vec![tc, run, req]);
        let v = document_json(&p, "TRC").unwrap();
        let column = v["matrix"]["cols"][0]["id"].as_str().unwrap();
        assert_eq!(column, "TC-AEB-0001");
        assert_eq!(v["matrix"]["verdicts"][column], "failed");
    }

    #[test]
    fn bundled_typst_sits_next_to_the_installed_binary() {
        let prefix = std::env::temp_dir().join(format!("tessagraph-prefix-{}", std::process::id()));
        let exe = prefix.join("bin/tessagraph");
        assert_eq!(bundled_typst(&exe), None);
        std::fs::create_dir_all(prefix.join("lib/tessagraph")).unwrap();
        let typst = prefix.join("lib/tessagraph/typst");
        std::fs::write(&typst, "").unwrap();
        assert_eq!(bundled_typst(&exe), Some(typst.to_string_lossy().into_owned()));
        std::fs::remove_dir_all(&prefix).unwrap();
    }

    #[test]
    fn document_id_compose_prefixe_contexte_et_numero() {
        assert_eq!(document_id("req", "PR-10000", "REQ-0001", "AEB"), "REQ-AEB-10000");
        assert_eq!(document_id("req", "", "REQ-0001", ""), "REQ-0001");
        // the context is used as-is (case preserved)
        assert_eq!(document_id("req", "", "REQ-0001", "aeb"), "REQ-aeb-0001");
        // the global pid takes precedence over the internal identifier
        assert_eq!(document_id("req", "PR-7", "REQ-0001", ""), "REQ-7");
        // without a readable number, back to the raw identifier
        assert_eq!(document_id("req", "", "", ""), "");
    }

    #[test]
    fn display_label_suit_le_gabarit_et_nettoie_les_tirets() {
        let root = racine("label");
        let p = projet(root.clone(), vec![]);
        let mut it = WorkItem::new("REQ-0001", Kind::Requirement(), "x");
        it.context = "AEB".into();
        assert_eq!(display_label(&p, &it), "REQ-AEB-0001");
        // empty context: no doubled dash
        it.context = "  ".into();
        assert_eq!(display_label(&p, &it), "REQ-0001");
        // custom template from `.tessagraph/display.tmpl`
        std::fs::create_dir_all(root.join(".tessagraph")).unwrap();
        std::fs::write(
            root.join(".tessagraph").join("display.tmpl"),
            "{kind}/{context}/{number}",
        )
        .unwrap();
        it.context = "AEB".into();
        assert_eq!(display_label(&p, &it), "REQ/AEB/0001");
    }

    #[test]
    fn document_json_produit_le_modele_complet() {
        let root = racine("json");
        let mut req = WorkItem::new("REQ-0001", Kind::Requirement(), "Braking");
        req.doc = "SRS".into();
        req.status = Status::Approved;
        req.owner = "chassis".into();
        req.attrs.insert("priority".into(), "must".into());
        req.body = "The system **must** brake.".into();
        req.add_link("verified_by", "TC-0001");
        req.add_link("mystere", "GHOST-1"); // missing target: the raw id is kept
        let mut tc = WorkItem::new("TC-0001", Kind::Testcase(), "Braking test");
        tc.status = Status::Verified;
        tc.attrs.insert("method".into(), "hil".into());
        let p = projet(root, vec![req, tc]);
        let v = document_json(&p, "SRS").unwrap();
        assert_eq!(v["doc"]["id"], "SRS");
        assert_eq!(v["stats"]["items"].as_u64(), Some(1));
        let items = v["items"].as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["id"], "REQ-0001");
        assert!(items[0]["body"].as_str().unwrap().contains("must"));
        assert_eq!(items[0]["links"].as_array().unwrap().len(), 2);
        // the missing target keeps its raw identifier
        assert_eq!(items[0]["links"][1]["to_doc"], "GHOST-1");
        // requirements × tests matrix computed (the testcase exists)
        assert_eq!(v["matrix"]["rows"].as_array().unwrap().len(), 1);
        assert_eq!(v["matrix"]["cols"].as_array().unwrap().len(), 1);
        assert_eq!(v["matrix"]["relation"], "verified_by");
        // sections group the document's items
        let sections = v["sections"].as_array().unwrap();
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0]["ids"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn document_json_refuse_un_document_inconnu() {
        let root = racine("json-err");
        let p = projet(root, vec![]);
        assert!(document_json(&p, "GHOST").is_err());
    }

    #[test]
    fn doc_statuses_compte_par_etat_et_ignore_les_obsoletes() {
        let root = racine("statuses");
        let mut req = WorkItem::new("REQ-0001", Kind::Requirement(), "a");
        req.doc = "SRS".into();
        let mut req2 = WorkItem::new("REQ-0002", Kind::Requirement(), "b");
        req2.doc = "SRS".into();
        req2.status = Status::Obsolete;
        let p = projet(root, vec![req, req2]);
        let doc = p.config.doc("SRS").unwrap().clone();
        assert_eq!(doc_statuses(&p, &doc), vec![(Status::Draft, 1)]);
    }

    #[test]
    fn renderable_docs_liste_les_documents_dans_l_ordre() {
        let root = racine("renderable");
        let p = projet(root, vec![]);
        assert_eq!(
            renderable_docs(&p),
            vec![
                "SRS".to_string(),
                "STP".to_string(),
                "RMF".to_string(),
                "TRC".to_string()
            ]
        );
    }

    #[test]
    fn write_card_glue_genere_le_dispatch_des_cartes() {
        let root = racine("glue");
        let mut p = projet(root, vec![]);
        p.schema.types.push(crate::schema::ObjectType {
            id: "requirement".into(),
            label: "Requirement".into(),
            plural: String::new(),
            prefix: "REQ".into(),
            color: String::new(),
            icon: String::new(),
            attrs: Vec::new(),
            card: "cards/req.typ".into(),
        });
        let chemin = write_card_glue(&p, "SRS").unwrap();
        let texte = std::fs::read_to_string(chemin).unwrap();
        assert!(texte.contains("card-for-requirement"));
        assert!(texte.contains("#let render-card"));
        assert!(texte.contains("tessagraph-default-card"));
    }

    #[test]
    fn count_blocks_compte_tableaux_et_figures() {
        let corps = "| a | b |\n|---|---|\n| 1 | 2 |\n\ntexte\n\n![fig](img.png)\n";
        assert_eq!(count_blocks(corps), (1, 1));
        assert_eq!(count_blocks("nothing at all"), (0, 0));
    }

    #[test]
    fn relabel_remplace_les_identifiants_imbriques() {
        let mut map = std::collections::HashMap::new();
        map.insert("REQ-1".to_string(), "REQ-A-1".to_string());
        let mut v = json!({"a": ["REQ-1", 2, {"b": "voir REQ-1 et TC-9"}], "c": true});
        relabel_canonical_ids(&mut v, &map);
        assert_eq!(v["a"][0], "REQ-A-1");
        assert_eq!(v["a"][2]["b"], "voir REQ-A-1 et TC-9");
        assert_eq!(v["a"][1], 2);
        assert_eq!(v["c"], true);
    }

    #[test]
    fn default_card_snippet_mentionne_le_type() {
        assert!(default_card_snippet("hazard").contains("Card for hazard"));
    }

    #[test]
    fn horodatage_iso_formate_depuis_l_epoch() {
        assert_eq!(tessagraph_core_iso(0), "1970-01-01 00:00 UTC");
        assert_eq!(tessagraph_core_iso(86_400 + 3_600), "1970-01-02 01:00 UTC");
    }

    // -- added coverage: render errors, display templates, minutes, JSON relabel --

    #[test]
    fn render_doc_refuse_document_inconnu_puis_gabarit_absent() {
        let root = racine("render-err");
        let p = projet(root.clone(), vec![]);
        // document unknown to the configuration
        assert!(render_doc(&p, "GHOST", &root).is_err());
        // known document but no template on disk: explicit error
        let err = render_doc(&p, "SRS", &root).unwrap_err();
        assert!(err.to_string().contains("missing template"), "{err}");
        // the draft variant fails the same way (before any Typst call)
        assert!(render_doc_as(&p, "SRS", &root, true).is_err());
    }

    #[test]
    fn render_template_json_refuse_un_gabarit_absent() {
        let root = racine("tpl-json");
        let p = projet(root.clone(), vec![]);
        let err = render_template_json(
            &p,
            "inexistant",
            "data",
            &json!({"a": 1}),
            &root.join("sortie.pdf"),
        )
        .unwrap_err();
        assert!(err.to_string().contains("missing template"), "{err}");
    }

    #[test]
    fn document_json_calcule_le_pv_de_la_derniere_execution() {
        let root = racine("pv");
        let mut tc = WorkItem::new("TC-0001", Kind::Testcase(), "Braking HIL");
        tc.doc = "SRS".into();
        tc.attrs.insert(
            "steps".into(),
            "Press the pedal => measured deceleration\nWatch the indicator light".into(),
        );
        let mut run1 = WorkItem::new("TR-0001", Kind::new("testrun"), "Campagne 1");
        run1.doc = "SRS".into();
        run1.attrs.insert("executed_at".into(), "2026-01-01".into());
        run1.attrs.insert("results".into(), "1=3.2 | ok".into());
        run1.add_link("executes", "TC-0001");
        let mut run2 = WorkItem::new("TR-0002", Kind::new("testrun"), "Campagne 2");
        run2.doc = "SRS".into();
        run2.attrs.insert("executed_at".into(), "2026-02-01".into());
        run2.attrs.insert("results".into(), "1=3.1 | ok".into());
        run2.add_link("executes", "TC-0001");
        let p = projet(root, vec![tc, run1, run2]);
        let v = document_json(&p, "SRS").unwrap();
        let items = v["items"].as_array().unwrap();
        let pv = items.iter().find(|i| i["id"] == "TC-0001").unwrap()["pv"]
            .as_array()
            .unwrap();
        assert_eq!(pv.len(), 2);
        // the last run provides step 1's measure; step 2 has none
        assert_eq!(pv[0]["measured"], "3.1");
        assert_eq!(pv[0]["declared"], "OK");
        assert_eq!(pv[1]["measured"], "");
        // matrix verdicts: last `verdict` value per case (absent here)
        assert_eq!(v["matrix"]["verdicts"]["TC-0001"], "");
    }

    #[test]
    fn document_json_procedure_liste_tous_les_cas_de_test() {
        let root = racine("proc");
        let mut tc = WorkItem::new("TC-0002", Kind::Testcase(), "Second cas");
        tc.doc = "SRS".into();
        let mut tc2 = WorkItem::new("TC-0001", Kind::Testcase(), "Premier cas");
        tc2.doc = "SRS".into();
        let mut p = projet(root, vec![tc, tc2]);
        // a "procedure" document sees all the project's cases, sorted by id
        p.config.docs.push(crate::config::DocDef {
            id: "TPR".into(),
            title: "Procedures".into(),
            kinds: vec![Kind::Testcase()],
            template: "proc".into(),
        });
        let v = document_json(&p, "TPR").unwrap();
        let cases = v["all_cases"].as_array().unwrap();
        assert_eq!(cases.len(), 2);
        assert_eq!(cases[0]["id"], "TC-0001");
        assert_eq!(cases[1]["id"], "TC-0002");
    }

    #[test]
    fn document_json_relabelise_id_corps_et_sections() {
        let root = racine("relabel");
        let mut req = WorkItem::new("REQ-0001", Kind::Requirement(), "Braking");
        req.doc = "SRS".into();
        req.context = "AEB".into();
        req.body = "Voir [[REQ-0001]].".into();
        let mut tc = WorkItem::new("TC-0001", Kind::Testcase(), "Test");
        tc.doc = "SRS".into();
        req.add_link("verified_by", "TC-0001");
        let p = projet(root, vec![req, tc]);
        let v = document_json(&p, "SRS").unwrap();
        let items = v["items"].as_array().unwrap();
        // display template everywhere: doc_id, relabeled id, body, sections
        assert_eq!(items[0]["doc_id"], "REQ-AEB-0001");
        assert_eq!(items[0]["id"], "REQ-AEB-0001");
        assert!(items[0]["body"].as_str().unwrap().contains("REQ-AEB-0001"));
        assert_eq!(items[0]["links"][0]["to_doc"], "TC-0001");
        let sections = v["sections"].as_array().unwrap();
        assert_eq!(sections[0]["ids"][0], "REQ-AEB-0001");
        // backlinks: the source is relabeled too
        let tcj = items.iter().find(|i| i["id"] == "TC-0001").unwrap();
        assert_eq!(tcj["backlinks"][0]["from_doc"], "REQ-AEB-0001");
    }

    #[test]
    fn display_body_relabelise_les_references_brutes() {
        let root = racine("display-body");
        let mut req = WorkItem::new("REQ-0001", Kind::Requirement(), "Braking");
        req.context = "AEB".into();
        let mut src = WorkItem::new("REQ-0002", Kind::Requirement(), "Other");
        src.context = "MUT".into();
        src.body = "Voir [[REQ-0001]] et @REQ-0001.".into();
        // the body is captured BEFORE `src` is moved into the project
        let source = src.body.clone();
        let p = projet(root, vec![req, src]);
        let corps = display_body(&p, &source);
        assert!(corps.contains("[[REQ-AEB-0001]]"), "{corps}");
        assert!(corps.contains("@REQ-AEB-0001"), "{corps}");
    }

    #[test]
    fn write_card_glue_sans_carte_n_emet_que_le_defaut() {
        let root = racine("glue-defaut");
        let p = projet(root, vec![]);
        let chemin = write_card_glue(&p, "SRS").unwrap();
        let texte = std::fs::read_to_string(chemin).unwrap();
        assert!(texte.contains("tessagraph-default-card(it)"));
        assert!(!texte.contains("card-for-"));
    }
}
