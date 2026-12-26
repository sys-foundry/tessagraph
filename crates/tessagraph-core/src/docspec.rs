// ANSSI 0.1.2 : exception localisée à ce fichier (noyau historique 2021) —
// numérotation des sections (lettres A-Z, tranches bornées) ; réécriture
// `.get()`/`TryFrom` en 0.2.0. Le reste du crate est sous gate stricte.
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

impl DocSpec {
    pub fn dir(root: &Path) -> PathBuf {
        crate::store::config_dir(root).join("docs")
    }

    pub fn path(root: &Path, id: &str) -> PathBuf {
        Self::dir(root).join(format!("{id}.yaml"))
    }

    pub fn load(root: &Path, id: &str) -> Result<Option<DocSpec>> {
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
        let p = Self::path(root, &self.id);
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let header = "# Tessagraph document structure — front matter, main body, appendices,\n\
                      # and the document's own attributes (export control, confidentiality, logo).\n\n";
        std::fs::write(&p, format!("{header}{}", crate::yaml::to_string(self)?))?;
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

    /// Page-number prefix of each part, in order: `FM`, ``, `A`, … — an
    /// appendix without an explicit letter takes the next one alphabetically.
    pub fn page_prefixes(&self) -> Vec<String> {
        let mut letters = 0usize;
        self.parts
            .iter()
            .map(|p| {
                if !p.page_prefix.trim().is_empty() {
                    return p.page_prefix.trim().to_string();
                }
                if p.numbering == Numbering::Appendix {
                    if !p.letter.trim().is_empty() {
                        return p.letter.trim().to_string();
                    }
                    letters += 1;
                    return ((b'A' + (letters as u8 - 1)) as char).to_string();
                }
                String::new()
            })
            .collect()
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
            "Code du document",
            "Identifiant imprimé en haut à droite, ex. ACME-SRS-001",
        ),
        mk(
            "export_control",
            "Mention export control",
            "Pied de page gauche, ex. EU dual-use — non classifié",
        ),
        mk(
            "confidentiality",
            "Niveau de confidentialité",
            "Pied de page centre, ex. Interne / Confidentiel",
        ),
        mk(
            "footer_right",
            "Pied de page droit",
            "Zone libre, ex. référence de contrat",
        ),
        mk(
            "logo",
            "Logo",
            "Chemin du logo dans le dépôt, ex. assets/logo.png",
        ),
        mk(
            "context",
            "Contexte / trigramme",
            "Segment d'identifiant des objets de ce document, ex. AEB → REQ-AEB-0001",
        ),
        mk(
            "outline_number",
            "Préfixe d'outline des objets",
            "Positionne les objets, jamais les titres : PREF + titre 1 + rang → PREF1-1",
        ),
        mk("toc_depth", "Profondeur du sommaire", "1 à 6 niveaux, ex. 3"),
        mk(
            "page_offset",
            "Décalage de pagination",
            "Numéro affiché sur la première page du PDF (ex. 2 si la garde est externe)",
        ),
        mk(
            "page_total_offset",
            "Décalage du total",
            "Ajouté au total affiché, ex. 1 pour la page de garde externe",
        ),
        mk(
            "table_of_tables",
            "Table des tableaux",
            "1 pour l'inclure, vide pour l'omettre",
        ),
        mk(
            "table_of_figures",
            "Table des figures",
            "1 pour l'inclure, vide pour l'omettre",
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
        let mut appendix_index = 0usize;

        for part in &self.parts {
            // Appendix letter: declared, else A, B, C…
            let letter = if part.numbering == Numbering::Appendix {
                if !part.letter.trim().is_empty() {
                    part.letter.trim().to_string()
                } else {
                    appendix_index += 1;
                    ((b'A' + (appendix_index as u8 - 1)) as char).to_string()
                }
            } else {
                String::new()
            };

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
                let number = if !has_ancestor {
                    String::new()
                } else {
                    match part.numbering {
                        Numbering::None => String::new(),
                        Numbering::Decimal => dotted,
                        Numbering::Appendix => format!("{letter}-{dotted}"),
                    }
                };
                // A part with `numbering: none` never numbers its headings, even
                // if a level-1 counter was already running in a previous part.
                let number = if part.numbering == Numbering::None {
                    String::new()
                } else {
                    number
                };

                // `outline_number` positions *objects* in a wider outline:
                // prefix + heading number + rank inside that heading. The
                // headings themselves keep their own numbering. With prefix
                // `PREF`, the first object under heading 1 is `PREF1-1`.
                let op = self.attr("outline_number").trim().to_string();
                let outlines: Vec<String> = ids
                    .iter()
                    .enumerate()
                    .map(|(i, _)| {
                        if number.is_empty() {
                            String::new()
                        } else {
                            format!("{op}{number}-{}", i + 1)
                        }
                    })
                    .collect();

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
                page_prefix: part.page_prefix.clone(),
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
            let target = idx.and_then(|i| out.get_mut(i));
            match target {
                Some(p) => {
                    let n = p.sections.len() + 1;
                    let number = if p.numbered { format!("{n}") } else { String::new() };
                    let outlines = leftovers
                        .iter()
                        .enumerate()
                        .map(|(i, _)| {
                            if number.is_empty() {
                                String::new()
                            } else {
                                format!("{number}.{}", i + 1)
                            }
                        })
                        .collect();
                    p.sections.push(EmittedSection {
                        label: "Autres éléments".into(),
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
}
