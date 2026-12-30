//! WYSIWYG Typst rendering engine — standalone, no HTTP dependency.
//!
//! Generates a document's PDF (parity with the document view: status/revision
//! pills right of the title, composed name, rationale/attributes/links,
//! header and footer, table of contents limited to sections, missing image
//! reported without blocking the export).
//!
//! MIGRATION-TESSAGRAPH: this crate isolates all Typst generation so the
//! *redline* module (jj diff) and the `elk-rs` folios can be grafted onto it.
//! It depends only on the domain (`tessagraph-core`, `tessagraph-dto`) — never on the server.

// v0.1.2 — ANSSI hardening: indexing_slicing is DENY (workspace) —
// the slices from `str::find` are either rewritten with `.get()`,
// or covered by justified localised `#[allow]`s. Silent arithmetic
// (closed-form calendar formulas) stays tolerated at crate
// level, outside the 0.1.2 scope.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]
// Tests (folio, redline) keep the right to unwrap/expect/panic —
// indexing/casts are already tolerated at crate level above.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod folio;
pub mod redline;

use anyhow::{bail, Result};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use tessagraph_dto::{DocViewDto, ItemDto};

/// Resolved page texts (branding + document attributes), already escaped
/// for Typst by the caller.
pub struct Chrome {
    pub header_left: String,
    pub header_center: String,
    pub header_right: String,
    pub footer_left: String,
    pub footer_center: String,
    pub footer_right: String,
}

/// Extended Typst escaping (brackets and tilde included — SPIKE-55).
pub fn esc_typst(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '#' | '$' | '%' | '&' | '_' | '*' | '<' | '>' | '@' | '[' | ']' | '~' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// UTC date-time of the generation (pure Rust, no chrono).
pub fn iso_stamp() -> String {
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
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100 + yoe / 1460 - yoe / 36524);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02} {hh:02}:{mm:02} UTC")
}

fn badge(txt: &str, fill: &str) -> String {
    format!(
        "#box(fill: rgb(\"{fill}\"), radius: 3pt, inset: (x: 5pt, y: 2pt))[{}]",
        esc_typst(txt)
    )
}

/// Typst body of an item — parity with the document-view card.
fn item_typ(it: &ItemDto, root: &Path) -> String {
    let mut out = String::new();
    let disp = if it.uid.is_empty() {
        it.id.as_str()
    } else {
        it.uid.as_str()
    };
    let mut pills: Vec<String> = Vec::new();
    if let Some(rev) = it.attrs.get("revision") {
        if !rev.is_empty() {
            pills.push(badge(&format!("Rev. {rev}"), "#dbe4f0"));
        }
    }
    if !it.status.is_empty() {
        let fill = match it.status.as_str() {
            "approved" => "#d9e8d5",
            "rejected" => "#f0d9d4",
            "reviewed" => "#dbe4f0",
            _ => "#e3ebe7",
        };
        pills.push(badge(&it.status.to_uppercase(), fill));
    }
    let pills_s = if pills.is_empty() {
        String::new()
    } else {
        format!("#h(1fr) {}", pills.join(" "))
    };
    out.push_str(&format!(
        "=== #text(font: \"DejaVu Sans Mono\", size: 9.5pt)[{}] {}{}\n\n",
        esc_typst(disp),
        esc_typst(&it.title),
        pills_s
    ));
    if !it.body_md.trim().is_empty() {
        out.push_str(&tessagraph_core::md::to_typst(&it.body_md, &HashSet::new()));
        out.push_str("\n\n");
    }
    let rationale = it.attrs.get("rationale").cloned().unwrap_or_default();
    if !rationale.trim().is_empty() {
        out.push_str(&format!("*Rationale:* {}\n\n", esc_typst(&rationale)));
    }
    for (k, v) in &it.attrs {
        if k == "rationale" || k == "revision" || k == "ord" || v.is_empty() {
            continue;
        }
        out.push_str(&format!("*{}:* {}\n\n", esc_typst(k), esc_typst(v)));
    }
    if !it.owner.trim().is_empty() {
        out.push_str(&format!("*Owner:* {}\n\n", esc_typst(&it.owner)));
    }
    let mut covers: Vec<String> = Vec::new();
    let mut deviates: Vec<String> = Vec::new();
    let mut others: Vec<String> = Vec::new();
    for l in &it.links {
        if l.to.is_empty() {
            continue;
        }
        match l.rel.as_str() {
            "covers" => covers.push(esc_typst(&l.to)),
            "deviates" => deviates.push(esc_typst(&l.to)),
            _ => others.push(format!("*{}:* {}", esc_typst(&l.rel), esc_typst(&l.to))),
        }
    }
    if !covers.is_empty() {
        out.push_str(&format!("*Covers:* {}\n\n", covers.join(", ")));
    }
    if !deviates.is_empty() {
        out.push_str(&format!("*Deviates from:* {}\n\n", deviates.join(", ")));
    }
    for o in others {
        out.push_str(&o);
        out.push_str("\n\n");
    }
    // An image referenced but absent from disk is replaced by a
    // visible marker — the export always succeeds.
    let needle = "image(\"";
    let marker = "\", width: 100%)";
    let typ = std::mem::take(&mut out);
    let mut fixed = String::with_capacity(typ.len());
    let mut i = 0usize;
    while let Some(rel) = typ[i..].find(needle) {
        let ppos = i + rel;
        fixed.push_str(&typ[i..ppos]);
        let after = ppos + needle.len();
        match typ[after..].find(marker) {
            Some(q) if !typ[after..after + q].contains('"') => {
                let src = typ[after..after + q].to_string();
                let fs = src.trim_start_matches('/');
                if !src.is_empty() && root.join(fs).exists() {
                    fixed.push_str(&typ[ppos..after + q + marker.len()]);
                } else {
                    fixed.push_str(&format!(
                        "text(fill: rgb(\"#b3402e\"))[⚠ missing image: {}]",
                        esc_typst(&src)
                    ));
                }
                i = after + q + marker.len();
            }
            _ => {
                fixed.push_str(&typ[ppos..ppos + needle.len()]);
                i = ppos + needle.len();
            }
        }
    }
    fixed.push_str(&typ[i..]);
    fixed
}

/// Generates the document PDF and returns the produced file path
/// (the `.typ` is left alongside for diagnosis).
pub fn export_document_pdf(
    root: &Path,
    build_dir: &Path,
    doc_id: &str,
    view: &DocViewDto,
    chrome: &Chrome,
    typst_bin: &str,
) -> Result<PathBuf> {
    let title = &view.doc.title;
    let mut typ = format!(
        r##"#let chip(id) = box(inset: (x: 2.2pt, y: 1.1pt), radius: 1.2pt, fill: rgb(232, 239, 233), stroke: 0.5pt + rgb(185, 207, 194), text(size: 8.5pt, weight: 700, fill: rgb(61, 90, 77), id))
#set page(paper: "a4", margin: (top: 2.6cm, bottom: 2.4cm, left: 2cm, right: 2cm),
  header: [#text(size: 8.5pt, fill: rgb("#8a9a93"))[#grid(columns: (1fr, auto, 1fr), align(left)[{}], align(center)[{}], align(right)[{}])] #v(0.3cm) #line(length: 100%, stroke: 0.5pt + rgb("#c9d4cf"))],
  footer: [#line(length: 100%, stroke: 0.5pt + rgb("#c9d4cf")) #text(size: 8.5pt, fill: rgb("#8a9a93"))[#grid(columns: (1fr, auto, 1fr), align(left)[{}], align(center)[{}], align(right)[{}])]]
)"##,
        chrome.header_left,
        chrome.header_center,
        chrome.header_right,
        chrome.footer_left,
        chrome.footer_center,
        chrome.footer_right,
    );
    typ.push_str("\n#set text(font: \"Carlito\", size: 10.5pt)\n#set par(justify: true)\n\n");
    typ.push_str(&format!("= {}\n\n", esc_typst(title)));
    // Table of contents limited to sections — neither the items nor their workflow state.
    typ.push_str("#outline(title: [Contents], depth: 2)\n\n");
    for sec in &view.sections {
        if !sec.name.is_empty() {
            typ.push_str(&format!("== {}\n\n", esc_typst(&sec.name)));
        }
        for it in &sec.items {
            typ.push_str(&item_typ(it, root));
        }
    }

    std::fs::create_dir_all(build_dir)?;
    let typ_path = build_dir.join(format!("{doc_id}.typ"));
    let pdf_path = build_dir.join(format!("{doc_id}.pdf"));
    std::fs::write(&typ_path, typ)?;
    let out = std::process::Command::new(typst_bin)
        .arg("compile")
        .arg("--root")
        .arg(root)
        .arg(&typ_path)
        .arg(&pdf_path)
        .output()?;
    if !out.status.success() || !pdf_path.exists() {
        // The 500 carries the Typst message (never silent).
        bail!(
            "Typst compilation impossible for `{doc_id}`: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    Ok(pdf_path)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn echappe_crochets_et_tilde() {
        assert_eq!(esc_typst("[x] ~y"), "\\[x\\] \\~y");
    }

    #[test]
    fn horodatage_format_utc() {
        let s = iso_stamp();
        let parts: Vec<&str> = s.split(' ').collect();
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[2], "UTC");
        assert_eq!(parts[0].len(), 10);
    }
}
