// ANSSI 0.1.2 : exception localisée à ce fichier (noyau historique 2021) —
// tranches/casts bornés par construction du rendu ; réécriture `.get()`/
// `TryFrom` en 0.2.0. Le reste du crate est sous gate stricte.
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

pub fn typst_bin() -> String {
    std::env::var("TESSAGRAPH_TYPST").unwrap_or_else(|_| "typst".to_string())
}

/// Build the JSON document model consumed by the Typst templates.
/// R-25 : relabel systématique — tout identifiant canonique du JSON de document
/// est remplacé par sa forme composée (gabarit d'affichage), de façon cohérente
/// (items, sections, matrice, liens) : le gabarit n'imprime plus jamais l'ID brut.
fn relabel_canonical_ids(v: &mut serde_json::Value, map: &std::collections::HashMap<String, String>) {
    match v {
        serde_json::Value::String(s) => {
            if let Some(lbl) = map.get(s.as_str()) {
                *s = lbl.clone();
            } else {
                for (k, lbl) in map {
                    if s.contains(k.as_str()) {
                        *s = s.replace(k.as_str(), lbl);
                    }
                }
            }
        }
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

pub fn document_json(p: &Project, doc_id: &str) -> Result<Value> {
    let doc = p
        .config
        .doc(doc_id)
        .with_context(|| format!("unknown document `{doc_id}`"))?
        .clone();

    // Process-verbal: for every test case, join the declared steps of the
    // procedure with the measured values of the latest run, and let the engine
    // judge each step when the expected result carries a measurable bound.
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
        let latest = p
            .items
            .values()
            .filter(|i| i.kind.as_str() == "testrun")
            .filter(|r| r.links.iter().any(|l| l.rel == "executes" && l.to == case_id))
            .max_by(|a, b| a.attrs.get("executed_at").cmp(&b.attrs.get("executed_at")));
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

    // Acronymes : registre du projet, développement à la première occurrence, et
    // liste insérée en tête du document. Une première passe « sonde » le document
    // entier pour connaître les sigles réellement employés ; la seconde développe.
    let acr_regs = crate::acronym::registry(p);
    let mut acr_probe = crate::acronym::Expander::new(acr_regs.clone());
    for item in &items {
        // Titre puis corps : l'ordre d'apparition du document, pour que la
        // première occurrence soit celle que le lecteur rencontre vraiment.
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

    // Expansion en ordre de document : titre d'abord, corps ensuite, pour que la
    // première occurrence soit celle que le lecteur voit en premier.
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
        // Les objets hors structure documentaire gardent un texte non développé
        // plutôt qu'un vide : on ne perd jamais le contenu.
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
    let verdicts: std::collections::BTreeMap<String, String> = {
        let mut latest: std::collections::BTreeMap<String, (String, String)> =
            std::collections::BTreeMap::new();
        for it in p.items.values().filter(|i| i.kind.as_str() == "testrun") {
            let date = it.attrs.get("executed_at").cloned().unwrap_or_default();
            let verdict = it.attrs.get("verdict").cloned().unwrap_or_default();
            for l in &it.links {
                if l.rel != "executes" {
                    continue;
                }
                let e = latest
                    .entry(l.to.clone())
                    .or_insert_with(|| (String::new(), String::new()));
                if date >= e.0 {
                    *e = (date.clone(), verdict.clone());
                }
            }
        }
        latest.into_iter().map(|(k, (_, v))| (k, v)).collect()
    };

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
/// `KEY-DOC-brouillon.pdf`, and stamped with the moment it was taken. This is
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
    let suffix = if draft { "-brouillon" } else { "" };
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
    let build = p.build_dir();
    fs::create_dir_all(&build)?;
    let json_path = build.join(format!("{data_id}.json"));
    fs::write(&json_path, serde_json::to_string_pretty(data)?)?;

    let tpl = p.templates_dir().join(format!("{template}.typ"));
    if !tpl.is_file() {
        bail!("missing template `{}`", tpl.display());
    }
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
    let output = cmd.arg(&tpl).arg(out).output().with_context(|| {
        format!(
            "cannot run `{}` — install Typst or set TESSAGRAPH_TYPST",
            typst_bin()
        )
    })?;
    if !output.status.success() {
        bail!(
            "typst failed on {}:\n{}",
            template,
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
        // Rust pur : date-heure UTC du rendu (cohérent avec datetime.today()
        // de Typst, en UTC, déjà utilisé pour "Generated").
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
// Conservé pour la migration Typst (folios par partie — MIGRATION_TESSAGRAPH.md).
#[allow(dead_code)]
fn push_part_pages(
    cmd: &mut Command,
    p: &Project,
    spec: &crate::docspec::DocSpec,
    doc: &crate::config::DocDef,
) {
    if spec.parts.is_empty() {
        return;
    }
    let template = format!("templates/{}.typ", doc.template);
    let starts = probe_pages(
        p,
        &template,
        &doc.id,
        "query(<tessagraph-mark>).map(it => it.location().page())",
    );
    let ends = probe_pages(
        p,
        &template,
        &doc.id,
        "query(<tessagraph-end>).map(it => it.location().page())",
    );
    if starts.len() != spec.parts.len() {
        return;
    }
    let total = ends.last().copied().unwrap_or(*starts.last().unwrap_or(&1));
    let list = starts.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(",");
    let prefixes = spec.page_prefixes().join("|");
    cmd.arg("--input").arg(format!("part_starts={list}"));
    cmd.arg("--input").arg(format!("part_prefixes={prefixes}"));
    cmd.arg("--input").arg(format!("doc_pages={total}"));
}

// Sonde les pages d'ancres typst (repères <tessagraph-mark>/<tessagraph-end>).
#[allow(dead_code)]
fn probe_pages(p: &Project, template: &str, doc: &str, expr: &str) -> Vec<u32> {
    let out = Command::new(typst_bin())
        .arg("eval")
        .arg(expr)
        .arg("--in")
        .arg(template)
        .arg("--root")
        .arg(&p.root)
        .arg("--input")
        .arg(format!("doc={doc}"))
        .current_dir(&p.root)
        .output();
    let out = match out {
        Ok(o) if o.status.success() => o,
        _ => return Vec::new(),
    };
    let text = String::from_utf8_lossy(&out.stdout);
    let start = match text.find('[') {
        Some(i) => i,
        None => return Vec::new(),
    };
    let end = match text.rfind(']') {
        Some(i) => i,
        None => return Vec::new(),
    };
    text[start + 1..end]
        .split(',')
        .filter_map(|t| t.trim().parse::<u32>().ok())
        .collect()
}

/// Document-facing identifier: `TYPE-CONTEXT-NUMBER`, the number coming from
/// the project-global id (`PR-10000` → `REQ-AEB-10000`). Falls back to the
/// internal id when the project has not been migrated yet.
/// R-25 : résolution du gabarit d'affichage — jamais l'ID brut.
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
    // segment vide (contexte absent) : nettoyer les tirets doublons
    while out.contains("--") {
        out = out.replace("--", "-");
    }
    out.trim_matches('-').to_string()
}

/// Corps : les références [[id]]/@id affichent le gabarit de la cible (jamais l'ID brut).
fn display_body(p: &Project, body: &str) -> String {
    let mut out = body.to_string();
    let pairs: Vec<(String, String)> = p
        .items
        .iter()
        .map(|(oid, it)| (oid.clone(), display_label(p, it)))
        .collect();
    for (oid, lbl) in &pairs {
        if oid == lbl {
            continue;
        }
        out = out.replace(&format!("[[{oid}]]"), &format!("[[{lbl}]]"));
        out = out.replace(&format!("@{oid}"), &format!("@{lbl}"));
        out = out.replace(oid, lbl);
    }
    out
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
#import "/templates/tessagraph.typ": accent, ink, ink-faint, font-sans, font-mono, status-tag, attr-line, link-row, chip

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
  // SPIKE-27 : Rationale APRES le statement (ordre identique a la vue document),
  // dans son bloc a interlignage propre (fin du tassement de attr-line).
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
