// ANSSI 0.1.2: exception scoped to this file (historical 2021 core) —
// section numbering (letters A-Z, bounded slices); rewrite
// `.get()`/`TryFrom` in 0.2.0. The rest of the crate is under strict gate.
#![allow(
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]
//! Document structure: front matter, main body, appendices — each with its own
//! numbering rule and page prefix.
//!
//! A document in Tessagraph is not just "all items of these kinds": it has a
//! shape. Front matter carries unnumbered headings (introduction, scope),
//! the main body numbers `1 / 1.1 / 1.1.1`, and each appendix numbers
//! `A-1 / A-1.1`. Page numbering follows the same split: `FM 2 / 3`, `7 / 24`,
//! `A3 / A6`.
//!
//! The structure lives in `.tessagraph/docs/<ID>.yaml`, next to the document's
//! own attributes (export control, confidentiality, document code, logo).

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::config::DocDef;
use crate::model::WorkItem;
use crate::schema::AttrType;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Numbering {
    /// No number: front matter, cover material.
    #[default]
    None,
    /// 1, 1.1, 1.1.1
    Decimal,
    /// A-1, A-1.1 — letter comes from the part.
    Appendix,
}

impl Numbering {
    pub fn as_str(&self) -> &'static str {
        match self {
            Numbering::None => "none",
            Numbering::Decimal => "decimal",
            Numbering::Appendix => "appendix",
        }
    }
}

/// An attribute carried by the document itself (not by its items).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocAttr {
    pub id: String,
    pub label: String,
    #[serde(default = "text_type")]
    #[serde(rename = "type")]
    pub kind: AttrType,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub default: String,
    #[serde(default)]
    pub help: String,
}

fn text_type() -> AttrType {
    AttrType::Text
}

/// One heading of the document, and which items sit under it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SectionSpec {
    pub label: String,
    #[serde(default = "level_one")]
    pub level: u8,
    /// What this section captures: an exact `section` value from the items, or
    /// a prefix ending in `*`. Empty means "same as the label".
    #[serde(default, rename = "match")]
    pub match_: String,
}

fn level_one() -> u8 {
    1
}

impl SectionSpec {
    pub fn matches(&self, section: &str) -> bool {
        let want = if self.match_.is_empty() {
            &self.label
        } else {
            &self.match_
        };
        let want = want.trim().to_lowercase();
        let have = section.trim().to_lowercase();
        if want.is_empty() {
            return false;
        }
        match want.strip_suffix('*') {
            Some(prefix) => have.starts_with(prefix.trim_end()),
            None => have == want,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PartSpec {
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub numbering: Numbering,
    /// Page-number prefix: `FM` for front matter, empty for a plain number,
    /// a letter for an appendix.
    #[serde(default)]
    pub page_prefix: String,
    /// Appendix letter (A, B, …). Derived from the position when empty.
    #[serde(default)]
    pub letter: String,
    #[serde(default = "yes")]
    pub page_break: bool,
    #[serde(default)]
    pub sections: Vec<SectionSpec>,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocSpec {
    pub id: String,
    pub title: String,
    #[serde(default = "spec_template")]
    pub template: String,
    /// Heading label of each part, when a part should announce itself.
    #[serde(default)]
    pub attrs: BTreeMap<String, String>,
    #[serde(default)]
    pub attr_defs: Vec<DocAttr>,
    #[serde(default)]
    pub parts: Vec<PartSpec>,
    /// Per-document presentation overrides: object type → Typst file. The most
    /// specific level of the project → type → document hierarchy.
    #[serde(default)]
    pub cards: BTreeMap<String, String>,
    /// Document lifecycle state (`draft`, `in_review`, `approved`, `released`),
    /// governed by the project's `doc_workflow` — not by the artefact workflow.
    #[serde(default = "draft_status")]
    pub status: String,
}

fn draft_status() -> String {
    "draft".to_string()
}

fn spec_template() -> String {
    "spec".into()
}

/// A document id names a file under `docs/`: it must not lead anywhere else.
pub fn check_doc_id(id: &str) -> Result<()> {
    let leaves = id.contains(['/', '\\', '\0']) || id.contains("..") || id.starts_with('.');
    if id.trim().is_empty() || leaves {
        anyhow::bail!("invalid document id `{id}`");
    }
    Ok(())
}

/// Write one of the two models kept in `docs/<id>.yaml` (or a collection).
///
/// `Document` and `DocSpec` describe different sides of the same file: the
/// keys of the other one, and those nobody knows, are kept as they are. A file
/// that cannot be read is left alone rather than overwritten.
pub(crate) fn save_side<T: Serialize>(path: &Path, header: &str, value: &T) -> Result<()> {
    let own = serde_json::to_value(value)?;
    let mut kept: BTreeMap<String, crate::yaml::Value> = BTreeMap::new();
    if path.is_file() {
        let text =
            std::fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
        if !text.trim().is_empty() {
            kept = crate::yaml::from_str(&text)
                .with_context(|| format!("{} is not valid, fix it before saving", path.display()))?;
        }
    }
    kept.retain(|key, _| own.get(key).is_none());
    let mut text = format!("{header}{}", crate::yaml::to_string(value)?);
    if !kept.is_empty() {
        if !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&crate::yaml::to_string(&kept)?);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    crate::store::write_atomic(path, text.as_bytes())
        .with_context(|| format!("cannot write {}", path.display()))
}

/// Letter of the nth appendix, from 0: A … Z, then AA, AB…
fn appendix_letter(mut n: usize) -> String {
    let mut out = String::new();
    loop {
        out.insert(0, char::from(b'A' + (n % 26) as u8));
        n /= 26;
        if n == 0 {
            return out;
        }
        n -= 1;
    }
}

impl DocSpec {
    pub fn dir(root: &Path) -> PathBuf {
        crate::store::config_dir(root).join("docs")
    }

    pub fn path(root: &Path, id: &str) -> PathBuf {
        Self::dir(root).join(format!("{id}.yaml"))
    }

    pub fn load(root: &Path, id: &str) -> Result<Option<DocSpec>> {
        check_doc_id(id)?;
        let p = Self::path(root, id);
        if !p.is_file() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&p).with_context(|| format!("cannot read {}", p.display()))?;
        let spec: DocSpec = crate::yaml::from_str(&text)
            .with_context(|| format!("invalid document structure {}", p.display()))?;
        Ok(Some(spec))
    }

    pub fn save(&self, root: &Path) -> Result<PathBuf> {
        check_doc_id(&self.id)?;
        let p = Self::path(root, &self.id);
        let header = "# Tessagraph document structure — front matter, main body, appendices,\n\
                      # and the document's own attributes (export control, confidentiality, logo).\n\n";
        save_side(&p, header, self)?;
        Ok(p)
    }

    /// Default structure for a document that has none: one unnumbered part, so
    /// an existing project renders exactly as before.
    pub fn default_for(doc: &DocDef) -> DocSpec {
        DocSpec {
            status: "draft".to_string(),
            id: doc.id.clone(),
            title: doc.title.clone(),
            template: doc.template.clone(),
            attrs: BTreeMap::new(),
            attr_defs: default_attr_defs(),
            parts: Vec::new(),
            cards: BTreeMap::new(),
        }
    }

    pub fn load_or_default(root: &Path, doc: &DocDef) -> DocSpec {
        Self::load(root, &doc.id)
            .ok()
            .flatten()
            .unwrap_or_else(|| Self::default_for(doc))
    }

    /// Letter of each part, in order: empty outside the appendices. Every
    /// appendix counts, so one without a letter follows its position.
    fn letters(&self) -> Vec<String> {
        let mut appendices = 0usize;
        self.parts
            .iter()
            .map(|p| {
                if p.numbering != Numbering::Appendix {
                    return String::new();
                }
                let derived = appendix_letter(appendices);
                appendices += 1;
                match p.letter.trim() {
                    "" => derived,
                    declared => declared.to_string(),
                }
            })
            .collect()
    }

    /// Page-number prefix of each part, in order: `FM`, ``, `A`, … — an
    /// appendix without an explicit prefix takes its letter.
    pub fn page_prefixes(&self) -> Vec<String> {
        self.parts
            .iter()
            .zip(self.letters())
            .map(|(p, letter)| match p.page_prefix.trim() {
                "" => letter,
                declared => declared.to_string(),
            })
            .collect()
    }

    /// Number of a heading and of the objects under it.
    ///
    /// `outline_number` positions *objects* in a wider outline: prefix +
    /// heading number + rank inside that heading. The headings themselves keep
    /// their own numbering. With prefix `PREF`, the first object under heading
    /// 1 is `PREF1-1`.
    fn numbers(
        &self,
        numbering: Numbering,
        letter: &str,
        dotted: String,
        objects: usize,
    ) -> (String, Vec<String>) {
        let number = match numbering {
            _ if dotted.is_empty() => String::new(),
            Numbering::None => String::new(),
            Numbering::Decimal => dotted,
            Numbering::Appendix => format!("{letter}-{dotted}"),
        };
        let prefix = self.attr("outline_number").trim();
        let outlines = (1..=objects)
            .map(|rank| match number.as_str() {
                "" => String::new(),
                n => format!("{prefix}{n}-{rank}"),
            })
            .collect();
        (number, outlines)
    }

    /// Attribute lookup with the sensible fallback chain the templates expect.
    pub fn attr(&self, key: &str) -> &str {
        self.attrs.get(key).map(|s| s.as_str()).unwrap_or("")
    }
}

/// The attributes every document inherits, so the export furniture works
/// before anyone configures anything.
pub fn default_attr_defs() -> Vec<DocAttr> {
    let mk = |id: &str, label: &str, help: &str| DocAttr {
        id: id.into(),
        label: label.into(),
        kind: AttrType::Text,
        options: Vec::new(),
        default: String::new(),
        help: help.into(),
    };
    vec![
        mk(
            "doc_code",
            "Document code",
            "Identifier printed at the top right, e.g. ACME-SRS-001",
        ),
        mk(
            "legal_owner",
            "Legal owner",
            "Company in the title block of the diagrams, the project by default",
        ),
        mk(
            "creator",
            "Created by",
            "Who prepared the document, in the title block of the diagrams",
        ),
        mk(
            "approver",
            "Approved by",
            "Who approved the document, in the title block of the diagrams",
        ),
        mk(
            "export_control",
            "Mention export control",
            "Left footer, e.g. EU dual-use — unclassified",
        ),
        mk(
            "confidentiality",
            "Confidentiality level",
            "Pied de page centre, ex. Interne / Confidentiel",
        ),
        mk(
            "footer_right",
            "Pied de page droit",
            "Free field, e.g. contract reference",
        ),
        mk(
            "logo",
            "Logo",
            "Logo path in the repository, e.g. assets/logo.png",
        ),
        mk(
            "context",
            "Contexte / trigramme",
            "Identifier segment of this document's items, e.g. AEB → REQ-AEB-0001",
        ),
        mk(
            "outline_number",
            "Item outline prefix",
            "Numbers the items, never the titles: PREF + title 1 + rank → PREF1-1",
        ),
        mk("toc_depth", "Table of contents depth", "1 to 6 levels, e.g. 3"),
        mk(
            "page_offset",
            "Pagination offset",
            "Number shown on the first PDF page (e.g. 2 when the cover is external)",
        ),
        mk(
            "page_total_offset",
            "Total offset",
            "Added to the displayed total, e.g. 1 for an external cover page",
        ),
        mk(
            "table_of_tables",
            "Table of tables",
            "1 to include it, empty to omit it",
        ),
        mk(
            "table_of_figures",
            "Table of figures",
            "1 to include it, empty to omit it",
        ),
    ]
}

// ------------------------------------------------------------------ assembly

#[derive(Debug, Clone, Serialize)]
pub struct EmittedSection {
    pub label: String,
    pub number: String,
    pub level: u8,
    pub items: Vec<String>,
    /// Outline number of each item, parallel to `items` (Polarion-style):
    /// the section number plus the object's rank inside it.
    pub outlines: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EmittedPart {
    pub id: String,
    pub label: String,
    pub page_prefix: String,
    /// `body` (continuous numbering), `appendix` (own letter), or `none`.
    pub kind: String,
    pub page_break: bool,
    pub numbered: bool,
    pub sections: Vec<EmittedSection>,
}

fn strip_number(label: &str) -> String {
    // Drop a leading "2.1 ", "A-3 ", "IV." so auto-numbering never doubles up.
    let mut rest = label.trim();
    let mut cut = 0;
    for (i, c) in rest.char_indices() {
        let structural = c.is_ascii_digit() || c == '.' || c == '-' || c.is_ascii_uppercase();
        if structural && (c.is_ascii_digit() || c == '.' || c == '-' || (i == 0 && c.is_ascii_uppercase())) {
            cut = i + c.len_utf8();
            continue;
        }
        break;
    }
    if cut > 0 {
        let tail = &rest[cut..];
        if let Some(t) = tail.strip_prefix('.').or_else(|| tail.strip_prefix(')')) {
            rest = t.trim();
        } else if tail.starts_with(' ') {
            rest = tail.trim();
        }
    }
    if rest.is_empty() {
        label.trim().to_string()
    } else {
        rest.to_string()
    }
}

impl DocSpec {
    /// Group the document's items into parts and sections, and compute the
    /// heading numbers. Returns the parts plus the count of items that matched
    /// nothing and were parked under "Autres" in the main body.
    pub fn assemble(&self, items: &[&WorkItem]) -> (Vec<EmittedPart>, usize) {
        let sections_of = |doc: &DocSpec| -> Vec<(usize, usize)> {
            let _ = doc;
            Vec::new()
        };
        let _ = sections_of;

        // Empty structure: one unnumbered part holding every item, grouped by
        // the `section` field in repository order (legacy behaviour).
        if self.parts.is_empty() {
            let mut order: Vec<String> = Vec::new();
            let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for it in items {
                let name = if it.section.trim().is_empty() {
                    format!("{}s", it.kind.label())
                } else {
                    it.section.clone()
                };
                if !groups.contains_key(&name) {
                    order.push(name.clone());
                }
                groups.entry(name).or_default().push(it.id.clone());
            }
            let sections = order
                .into_iter()
                .map(|name| EmittedSection {
                    label: name.clone(),
                    number: String::new(),
                    level: 1,
                    items: groups.remove(&name).unwrap_or_default(),
                    outlines: Vec::new(),
                })
                .collect();
            return (
                vec![EmittedPart {
                    id: "body".into(),
                    label: String::new(),
                    page_prefix: String::new(),
                    kind: "body".into(),
                    page_break: false,
                    numbered: false,
                    sections,
                }],
                0,
            );
        }

        let mut used: std::collections::HashSet<String> = Default::default();
        let mut out: Vec<EmittedPart> = Vec::new();
        let letters = self.letters();
        let prefixes = self.page_prefixes();

        for (at, part) in self.parts.iter().enumerate() {
            let letter = &letters[at];
            let mut counters = [0u32; 6];
            let mut sections: Vec<EmittedSection> = Vec::new();
            for sec in &part.sections {
                let ids: Vec<String> = items
                    .iter()
                    .filter(|it| !used.contains(&it.id) && sec.matches(&it.section))
                    .map(|it| it.id.clone())
                    .collect();
                for id in &ids {
                    used.insert(id.clone());
                }

                // Polarion-style depth: up to six heading levels.
                let level = sec.level.clamp(1, 6);
                counters[level as usize - 1] += 1;
                for c in counters.iter_mut().skip(level as usize) {
                    *c = 0;
                }

                let dotted: Vec<String> = counters[..level as usize].iter().map(|c| c.to_string()).collect();
                let dotted = dotted.join(".");
                // Headings are numbered on their own. A heading only shows a
                // number once its top-level ancestor exists: before the first
                // level-1 heading there is no "0.1", the heading is unnumbered.
                let has_ancestor =
                    (level == 1) || (level >= 2 && counters[0] > 0 && (level == 2 || counters[1] > 0));
                let dotted = if has_ancestor { dotted } else { String::new() };
                let (number, outlines) = self.numbers(part.numbering, letter, dotted, ids.len());

                sections.push(EmittedSection {
                    label: if part.numbering == Numbering::None {
                        sec.label.clone()
                    } else {
                        strip_number(&sec.label)
                    },
                    number,
                    level,
                    items: ids,
                    outlines,
                });
            }

            let kind = match part.numbering {
                Numbering::Appendix => "appendix",
                Numbering::None => "none",
                Numbering::Decimal => "body",
            };
            out.push(EmittedPart {
                id: part.id.clone(),
                label: part.label.clone(),
                page_prefix: prefixes[at].clone(),
                kind: kind.to_string(),
                page_break: part.page_break,
                numbered: part.numbering != Numbering::None,
                sections,
            });
        }

        // Leftovers: park them in the main body rather than drop them silently.
        let leftovers: Vec<String> = items
            .iter()
            .filter(|it| !used.contains(&it.id))
            .map(|it| it.id.clone())
            .collect();
        let lost = if leftovers.is_empty() {
            0
        } else {
            let idx = out
                .iter()
                .position(|p| p.numbered)
                .or(if out.is_empty() { None } else { Some(0) });
            let target = idx.and_then(|i| Some((out.get_mut(i)?, self.parts.get(i)?, letters.get(i)?)));
            match target {
                Some((p, part, letter)) => {
                    // The next top-level heading of the part.
                    let next = p.sections.iter().filter(|s| s.level == 1).count() + 1;
                    let (number, outlines) =
                        self.numbers(part.numbering, letter, next.to_string(), leftovers.len());
                    p.sections.push(EmittedSection {
                        label: "Other items".into(),
                        number,
                        level: 1,
                        items: leftovers.clone(),
                        outlines,
                    });
                    0
                }
                None => leftovers.len(),
            }
        };
        (out, lost)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> DocSpec {
        DocSpec {
            id: "D".into(),
            title: "Doc".into(),
            template: "spec".into(),
            attrs: BTreeMap::new(),
            attr_defs: Vec::new(),
            cards: BTreeMap::new(),
            status: "draft".into(),
            parts: vec![
                PartSpec {
                    id: "fm".into(),
                    label: "Front matter".into(),
                    numbering: Numbering::None,
                    page_prefix: "FM".into(),
                    letter: String::new(),
                    page_break: false,
                    sections: vec![
                        SectionSpec {
                            label: "Introduction".into(),
                            level: 1,
                            match_: String::new(),
                        },
                        SectionSpec {
                            label: "Scope".into(),
                            level: 1,
                            match_: String::new(),
                        },
                    ],
                },
                PartSpec {
                    id: "body".into(),
                    label: "Main body".into(),
                    numbering: Numbering::Decimal,
                    page_prefix: String::new(),
                    letter: String::new(),
                    page_break: true,
                    sections: vec![
                        SectionSpec {
                            label: "1 System requirements".into(),
                            level: 1,
                            match_: "reqs".into(),
                        },
                        SectionSpec {
                            label: "Calibration".into(),
                            level: 2,
                            match_: "calib*".into(),
                        },
                        SectionSpec {
                            label: "Architecture".into(),
                            level: 1,
                            match_: "arch".into(),
                        },
                    ],
                },
                PartSpec {
                    id: "app".into(),
                    label: "Appendices".into(),
                    numbering: Numbering::Appendix,
                    page_prefix: "A".into(),
                    letter: "A".into(),
                    page_break: true,
                    sections: vec![
                        SectionSpec {
                            label: "Glossary".into(),
                            level: 1,
                            match_: "gloss*".into(),
                        },
                        SectionSpec {
                            label: "Terms".into(),
                            level: 2,
                            match_: "term*".into(),
                        },
                    ],
                },
            ],
        }
    }

    #[test]
    fn both_models_of_a_document_survive_each_other() {
        let root = std::env::temp_dir().join(format!("tsg-docspec-both-{}", std::process::id()));
        let mut s = spec();
        s.attrs.insert("doc_code".into(), "ACME-1".into());
        s.save(&root).unwrap();
        let mut d = crate::doclib::Document::load(&root, "D").unwrap();
        d.place("REQ-1", "scope", None);
        d.save(&root).unwrap();
        let mut s = DocSpec::load(&root, "D").unwrap().unwrap();
        assert_eq!(s.attr("doc_code"), "ACME-1");
        assert_eq!(s.parts.len(), spec().parts.len());
        s.title = "Renamed".into();
        s.save(&root).unwrap();
        let d = crate::doclib::Document::load(&root, "D").unwrap();
        assert_eq!((d.title.as_str(), d.revision), ("Renamed", 2));
        assert!(d.contains("REQ-1"));
        // An unreadable file is never overwritten.
        std::fs::write(DocSpec::path(&root, "D"), "{: ::").unwrap();
        assert!(s.save(&root).is_err());
        assert_eq!(
            std::fs::read_to_string(DocSpec::path(&root, "D")).unwrap(),
            "{: ::"
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn appendix_letters_follow_the_position() {
        let appendix = |letter: &str| {
            let mut p = spec().parts.remove(0);
            p.numbering = Numbering::Appendix;
            p.page_prefix = String::new();
            p.letter = letter.into();
            p.sections = vec![SectionSpec {
                label: "S".into(),
                level: 1,
                match_: format!("sec{letter}"),
            }];
            p
        };
        let mut s = spec();
        s.attrs.insert("outline_number".into(), "P".into());
        s.parts = vec![appendix("A"), appendix("")];
        assert_eq!(s.page_prefixes(), vec!["A", "B"]);
        let stray = WorkItem::new("REQ-1", crate::model::Kind::Requirement(), "x");
        let (parts, lost) = s.assemble(&[&stray]);
        assert_eq!(lost, 0);
        assert_eq!(parts[1].page_prefix, "B");
        assert_eq!(parts[1].sections[0].number, "B-1");
        let other = parts[0].sections.last().unwrap();
        assert_eq!(other.number, "A-2");
        assert_eq!(other.outlines, vec!["PA-2-1"]);
        assert_eq!(appendix_letter(25), "Z");
        assert_eq!(appendix_letter(26), "AA");
    }

    #[test]
    fn numbers_each_part_its_own_way() {
        let s = spec();
        assert_eq!(strip_number("2.1 Threat detection"), "Threat detection");
        assert_eq!(strip_number("1 System requirements"), "System requirements");
        assert_eq!(strip_number("Glossary"), "Glossary");
        let parts = &s.parts;
        assert_eq!(parts[0].numbering, Numbering::None);
        assert_eq!(parts[1].numbering, Numbering::Decimal);
        assert_eq!(parts[2].numbering, Numbering::Appendix);
    }

    #[test]
    fn section_matching() {
        let sec = SectionSpec {
            label: "Calibration".into(),
            level: 2,
            match_: "calib*".into(),
        };
        assert!(sec.matches("Calibration results"));
        assert!(!sec.matches("Architecture"));
        let exact = SectionSpec {
            label: "Scope".into(),
            level: 1,
            match_: String::new(),
        };
        assert!(exact.matches("scope"));
        assert!(!exact.matches("Scope creep"));
    }

    // -- added coverage: numbering, persistence, assembly --

    use crate::model::Kind;

    /// Unique temporary root: no test shares another's tree.
    fn racine(tag: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let r = std::env::temp_dir().join(format!("tsg-docspec-{tag}-{nanos}"));
        std::fs::create_dir_all(&r).ok();
        r
    }

    #[test]
    fn numbering_affiche_son_nom() {
        assert_eq!(Numbering::None.as_str(), "none");
        assert_eq!(Numbering::Decimal.as_str(), "decimal");
        assert_eq!(Numbering::Appendix.as_str(), "appendix");
    }

    #[test]
    fn attr_retrouve_les_attributs_du_document() {
        let mut s = spec();
        assert!(s.attr("context").is_empty());
        s.attrs.insert("context".into(), "AEB".into());
        assert_eq!(s.attr("context"), "AEB");
    }

    #[test]
    fn page_prefixes_derive_les_lettres_d_annexe() {
        let mut s = spec();
        // appendix without a declared letter: the letter comes from the position
        s.parts[2].letter = String::new();
        assert_eq!(
            s.page_prefixes(),
            vec!["FM".to_string(), String::new(), "A".to_string()]
        );
        // a second appendix takes the next letter
        s.parts.push(PartSpec {
            id: "app2".into(),
            label: "Annexe suivante".into(),
            numbering: Numbering::Appendix,
            page_prefix: String::new(),
            letter: String::new(),
            page_break: true,
            sections: Vec::new(),
        });
        assert_eq!(s.page_prefixes()[3], "B");
    }

    #[test]
    fn load_absent_renvoie_none_et_le_defaut_est_complet() {
        let root = racine("absent");
        let doc = crate::config::DocDef {
            id: "SRS".into(),
            title: "S".into(),
            kinds: Vec::new(),
            template: "spec".into(),
        };
        assert!(DocSpec::load(&root, "SRS").unwrap().is_none());
        let defaut = DocSpec::load_or_default(&root, &doc);
        assert_eq!(defaut.id, "SRS");
        assert_eq!(defaut.status, "draft");
        assert_eq!(defaut.template, "spec");
        assert!(!defaut.attr_defs.is_empty());
        assert_eq!(default_attr_defs().len(), defaut.attr_defs.len());
    }

    #[test]
    fn a_document_id_cannot_leave_the_docs_folder() {
        let root = racine("traversal");
        for id in ["../../escape", "a/b", "..", "a\\b", ".hidden", " "] {
            let mut s = spec();
            s.id = id.into();
            assert!(s.save(&root).is_err(), "{id:?} must be refused");
            assert!(DocSpec::load(&root, id).is_err(), "{id:?} must be refused");
        }
        assert!(check_doc_id("SRS-AEB_1.0").is_ok());
    }

    #[test]
    fn save_puis_load_restitue_la_structure() {
        let root = racine("roundtrip");
        let mut s = spec();
        s.attrs.insert("doc_code".into(), "TST-SRS-001".into());
        let chemin = s.save(&root).unwrap();
        assert!(chemin.is_file());
        let back = DocSpec::load(&root, "D").unwrap().unwrap();
        assert_eq!(back.id, "D");
        assert_eq!(back.attr("doc_code"), "TST-SRS-001");
        assert_eq!(back.parts.len(), s.parts.len());
    }

    #[test]
    fn assemble_sans_structure_groupe_par_section() {
        let s = DocSpec {
            id: "D".into(),
            title: "D".into(),
            template: "spec".into(),
            attrs: BTreeMap::new(),
            attr_defs: Vec::new(),
            cards: BTreeMap::new(),
            status: "draft".into(),
            parts: Vec::new(),
        };
        let it1 = WorkItem::new("REQ-1", Kind::Requirement(), "a");
        let mut it2 = WorkItem::new("REQ-2", Kind::Requirement(), "b");
        it2.section = "Braking".into();
        let items = vec![&it1, &it2];
        let (parts, perdus) = s.assemble(&items);
        assert_eq!(perdus, 0);
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].kind, "body");
        let labels: Vec<String> = parts[0].sections.iter().map(|x| x.label.clone()).collect();
        // without a `section` field, grouping comes from the kind's label
        assert_eq!(labels, vec!["Requirements".to_string(), "Braking".to_string()]);
    }

    #[test]
    fn assemble_numerote_les_parties_et_parc_les_orphelins() {
        let s = spec();
        let mut intro = WorkItem::new("REQ-1", Kind::Requirement(), "i");
        intro.section = "Introduction".into();
        let mut req = WorkItem::new("REQ-2", Kind::Requirement(), "r");
        req.section = "reqs".into();
        let mut calib = WorkItem::new("REQ-3", Kind::Requirement(), "c");
        calib.section = "calibration".into();
        let mut gloss = WorkItem::new("REQ-4", Kind::Requirement(), "g");
        gloss.section = "glossaire".into();
        let mut perdu = WorkItem::new("REQ-5", Kind::Requirement(), "p");
        perdu.section = "nulle part".into();
        let items = vec![&intro, &req, &calib, &gloss, &perdu];
        let (parts, perdus) = s.assemble(&items);
        assert_eq!(perdus, 0);
        // front matter part: never numbered
        assert_eq!(parts[0].sections[0].number, "");
        assert_eq!(parts[0].sections[0].items, vec!["REQ-1".to_string()]);
        // body: 1 then 1.1 then 2, with per-item outline
        assert_eq!(parts[1].sections[0].number, "1");
        assert_eq!(parts[1].sections[0].outlines, vec!["1-1".to_string()]);
        assert_eq!(parts[1].sections[1].number, "1.1");
        assert_eq!(parts[1].sections[2].number, "2");
        // appendix: declared letter "A", sub-section A-1.1
        assert_eq!(parts[2].sections[0].number, "A-1");
        assert_eq!(parts[2].sections[1].number, "A-1.1");
        // orphans are parked in the first numbered part
        let autres = parts[1].sections.last().unwrap();
        assert_eq!(autres.label, "Other items");
        assert_eq!(autres.number, "3");
        assert_eq!(autres.items, vec!["REQ-5".to_string()]);
        assert_eq!(autres.outlines, vec!["3-1".to_string()]);
    }

    #[test]
    fn strip_number_nettoie_les_prefixes_connus() {
        assert_eq!(strip_number("A-3 Glossaire"), "Glossaire");
        assert_eq!(strip_number("1) Header"), "Header");
        assert_eq!(strip_number("Title"), "Title");
    }

    #[test]
    fn section_spec_sans_cible_ne_matche_rien() {
        let vide = SectionSpec {
            label: String::new(),
            level: 1,
            match_: String::new(),
        };
        assert!(!vide.matches("peu importe"));
    }
}
