//! Redline module — revision PDF comparing two states of a document.
//!
//! The semantic diff (items, fields, moves) is computed on the domain side
//! (`tessagraph-core::redline`); this module adds the presentation layer: the
//! word-by-word markup of the Markdown body (`similar` crate) and Typst
//! compilation. No HTTP dependency — the pure `redline_typ` function is ready
//! for the future Dioxus server.
//!
//! Styles: addition in green underlined, deletion in red struck through, and a
//! coloured revision bar left of every touched paragraph (left border of
//! the block — more readable than a real margin bar, which would require a
//! position measurement impossible in static Typst).

use super::{esc_typst, iso_stamp, Chrome};
use anyhow::{bail, Result};
use similar::{ChangeTag, TextDiff};
use std::path::{Path, PathBuf};
use tessagraph_core::model::WorkItem;
use tessagraph_core::redline::{FieldChange, RedlineReport};

const ADD: &str = "#2e7d32";
const DEL: &str = "#b3402e";
const ADD_BG: &str = "#f1f8f1";
const DEL_BG: &str = "#fdf2ef";

/// Nature of a word-by-word diff range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordKind {
    Same,
    Add,
    Del,
}

/// A contiguous range of the same nature in the body diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WordSpan {
    pub kind: WordKind,
    pub text: String,
}

/// Word-by-word diff (`similar` crate) merged into contiguous ranges.
pub fn word_spans(old: &str, new: &str) -> Vec<WordSpan> {
    let diff = TextDiff::from_words(old, new);
    let mut out: Vec<WordSpan> = Vec::new();
    for change in diff.iter_all_changes() {
        let (kind, text) = match change.tag() {
            ChangeTag::Equal => (WordKind::Same, change.value()),
            ChangeTag::Insert => (WordKind::Add, change.value()),
            ChangeTag::Delete => (WordKind::Del, change.value()),
        };
        match out.last_mut() {
            Some(last) if last.kind == kind => last.text.push_str(text),
            _ => out.push(WordSpan {
                kind,
                text: text.to_string(),
            }),
        }
    }
    out
}

fn span_typ(s: &WordSpan) -> String {
    match s.kind {
        WordKind::Same => esc_typst(&s.text),
        WordKind::Add => format!(
            "#underline(stroke: 0.6pt + rgb(\"{ADD}\"))[#text(fill: rgb(\"{ADD}\"))[{}]]",
            esc_typst(&s.text)
        ),
        WordKind::Del => format!(
            "#strike(stroke: 0.6pt + rgb(\"{DEL}\"))[#text(fill: rgb(\"{DEL}\"))[{}]]",
            esc_typst(&s.text)
        ),
    }
}

/// "before → after" line of a structured field.
fn field_line(f: &FieldChange) -> String {
    let from = if f.from.is_empty() {
        "(empty)".to_string()
    } else {
        format!(
            "#strike(stroke: 0.6pt + rgb(\"{DEL}\"))[#text(fill: rgb(\"{DEL}\"))[{}]]",
            esc_typst(&f.from)
        )
    };
    let to = if f.to.is_empty() {
        "(empty)".to_string()
    } else {
        format!("#text(fill: rgb(\"{ADD}\"))[{}]", esc_typst(&f.to))
    };
    format!("*{}:* {} → {}\n\n", esc_typst(&f.label), from, to)
}

/// Body paragraph with word-by-word markup and revision bar.
fn body_diff_typ(old: &str, new: &str) -> String {
    let spans = word_spans(old, new);
    let has_del = spans.iter().any(|s| s.kind == WordKind::Del);
    let color = if has_del { DEL } else { ADD };
    let bg = if has_del { DEL_BG } else { ADD_BG };
    let content: String = spans.iter().map(span_typ).collect::<Vec<_>>().join("");
    format!(
        "#block(width: 100%, radius: (right: 3pt), inset: (left: 10pt, rest: 5pt, top: 4pt, bottom: 4pt), stroke: (left: 2.5pt + rgb(\"{color}\")), fill: rgb(\"{bg}\"))[{content}]\n\n"
    )
}

fn label_section(s: &str) -> String {
    if s.trim().is_empty() {
        "(unplaced)".to_string()
    } else {
        esc_typst(s)
    }
}

fn added_removed_line(it: &WorkItem, removed: bool) -> String {
    let title = if removed {
        format!(
            "#strike(stroke: 0.6pt + rgb(\"{DEL}\"))[{}]",
            esc_typst(&it.title)
        )
    } else {
        esc_typst(&it.title)
    };
    format!(
        "#text(font: \"DejaVu Sans Mono\", size: 9.5pt)[{}] {} — {} ({}, state {})\n\n",
        esc_typst(&it.id),
        title,
        esc_typst(&it.kind.label()),
        esc_typst(&it.owner),
        esc_typst(it.status.as_str())
    )
}

/// Typst body of the redline document — pure, testable without compilation.
pub fn redline_typ(report: &RedlineReport, chrome: &Chrome) -> String {
    let mut typ = format!(
        r##"#set page(paper: "a4", margin: (top: 2.6cm, bottom: 2.4cm, left: 2cm, right: 2cm),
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
    typ.push_str(&format!("= Redline — {}\n\n", esc_typst(&report.doc_title)));
    typ.push_str(&format!(
        "#text(fill: rgb(\"#8a9a93\"), size: 9pt)[{} → {} · {}]\n\n",
        esc_typst(&report.from_label),
        esc_typst(&report.to_label),
        iso_stamp()
    ));

    if report.is_empty() {
        typ.push_str("No difference detected: both states are identical.\n");
        return typ;
    }

    typ.push_str(&format!(
        "#table(columns: (1fr, auto), stroke: 0.5pt + rgb(\"#c9d4cf\"), inset: 6pt, [*Items*], [*Count*], [Added], [{}], [Removed], [{}], [Changed], [{}])\n\n",
        report.added.len(),
        report.removed.len(),
        report.changed.len()
    ));

    if !report.sections_added.is_empty() || !report.sections_removed.is_empty() {
        typ.push_str("*Document structure:* ");
        if !report.sections_added.is_empty() {
            typ.push_str(&format!(
                "sections added ({}), ",
                esc_typst(&report.sections_added.join(", "))
            ));
        }
        if !report.sections_removed.is_empty() {
            typ.push_str(&format!(
                "sections removed ({})",
                esc_typst(&report.sections_removed.join(", "))
            ));
        }
        typ.push_str("\n\n");
    }

    typ.push_str(&format!("== Items added ({})\n\n", report.added.len()));
    for it in &report.added {
        typ.push_str(&added_removed_line(it, false));
    }
    typ.push_str(&format!("== Items removed ({})\n\n", report.removed.len()));
    for it in &report.removed {
        typ.push_str(&added_removed_line(it, true));
    }

    typ.push_str(&format!("== Items changed ({})\n\n", report.changed.len()));
    for ch in &report.changed {
        typ.push_str(&format!(
            "=== #text(font: \"DejaVu Sans Mono\", size: 9.5pt)[{}] {}\n\n",
            esc_typst(&ch.id),
            esc_typst(&ch.title)
        ));
        if let Some((from, to)) = &ch.moved {
            typ.push_str(&format!(
                "*Move:* {} → {}\n\n",
                label_section(from),
                label_section(to)
            ));
        }
        for f in &ch.fields {
            typ.push_str(&field_line(f));
        }
        if let Some((old, new)) = report.bodies.get(&ch.id) {
            typ.push_str(&body_diff_typ(old, new));
        }
    }
    typ
}

/// Safe identifier for a file name (the `.typ` stays next to the PDF).
fn safe_stem(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Generates the redline PDF and returns the produced file path (the `.typ`
/// is left alongside for diagnosis). The Typst root is the output
/// directory: the redline embeds no repository resource (images, etc.).
pub fn export_redline_pdf(
    out_pdf: &Path,
    report: &RedlineReport,
    chrome: &Chrome,
    typst_bin: &str,
) -> Result<PathBuf> {
    let typ = redline_typ(report, chrome);
    let build_dir = out_pdf.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(build_dir)?;
    let typ_path = build_dir.join(format!("redline-{}.typ", safe_stem(&report.doc_id)));
    std::fs::write(&typ_path, typ)?;
    let out = std::process::Command::new(typst_bin)
        .arg("compile")
        .arg("--root")
        .arg(build_dir)
        .arg(&typ_path)
        .arg(out_pdf)
        .output()?;
    if !out.status.success() || !out_pdf.exists() {
        bail!(
            "Typst compilation impossible (redline `{}`): {}",
            report.doc_id,
            String::from_utf8_lossy(&out.stderr)
        );
    }
    Ok(out_pdf.to_path_buf())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use tessagraph_core::model::Kind;
    use tessagraph_core::redline::ItemRedline;

    fn test_report() -> RedlineReport {
        let mut report = RedlineReport {
            doc_id: "SRS".to_string(),
            doc_title: "Specification".to_string(),
            from_label: "baseline V1 (abc123def0)".to_string(),
            to_label: "working tree".to_string(),
            ..Default::default()
        };
        report
            .added
            .push(WorkItem::new("REQ-0003", Kind::Requirement(), "New requirement"));
        report.changed.push(ItemRedline {
            id: "REQ-0002".to_string(),
            kind: "requirement".to_string(),
            title: "Changed title".to_string(),
            moved: Some(("3.1 Functions".to_string(), "3.2 Comfort".to_string())),
            fields: vec![FieldChange {
                field: "title".to_string(),
                label: "title".to_string(),
                from: "Old title".to_string(),
                to: "Changed title".to_string(),
            }],
        });
        report.bodies.insert(
            "REQ-0002".to_string(),
            ("old body text".to_string(), "new body text".to_string()),
        );
        report
    }

    fn test_chrome() -> Chrome {
        Chrome {
            header_left: "Test".to_string(),
            header_center: "Redline".to_string(),
            header_right: String::new(),
            footer_left: String::new(),
            footer_center: String::new(),
            footer_right: String::new(),
        }
    }

    #[test]
    fn word_spans_fusionne_les_plages() {
        let spans = word_spans("The speed is limited to 42.", "The speed is capped at 60.");
        let kinds: Vec<WordKind> = spans.iter().map(|s| s.kind).collect();
        assert!(kinds.contains(&WordKind::Add));
        assert!(kinds.contains(&WordKind::Del));
        for w in spans.windows(2) {
            assert_ne!(w[0].kind, w[1].kind, "ranges of the same nature not merged");
        }
    }

    #[test]
    fn identique_produit_un_marqueur_vide() {
        let report = RedlineReport {
            doc_title: "Spec".to_string(),
            ..Default::default()
        };
        let typ = redline_typ(&report, &test_chrome());
        assert!(typ.contains("No difference detected"));
    }

    #[test]
    fn le_marqueur_contient_les_deux_styles() {
        let typ = redline_typ(&test_report(), &test_chrome());
        assert!(typ.contains("#underline"), "additions not underlined");
        assert!(typ.contains("#strike"), "deletions not struck");
        assert!(typ.contains("Items added"));
        assert!(typ.contains("Items changed"));
        assert!(typ.contains("Move"));
    }

    #[test]
    fn compile_un_pdf_redline_reel() {
        if std::process::Command::new("typst")
            .arg("--version")
            .output()
            .is_err()
        {
            eprintln!("typst missing: test skipped");
            return;
        }
        let root = std::env::temp_dir().join(format!("tessagraph-redline-pdf-{}", std::process::id()));
        let build = root.join("build");
        std::fs::create_dir_all(&build).unwrap();
        let path = export_redline_pdf(
            &build.join("redline-SRS.pdf"),
            &test_report(),
            &test_chrome(),
            "typst",
        )
        .unwrap();
        assert!(path.exists(), "PDF not produced: {}", path.display());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
