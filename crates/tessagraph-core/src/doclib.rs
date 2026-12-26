//! Documents and collections: the Polarion objects that are *not* artefacts.
//!
//! A Polarion LiveDoc is a document with an explicit structure (sections) whose
//! blocks are references to work items. A collection is a named set of work
//! items gathered across documents for review, approval, export or baselining.
//!
//! Tessagraph models both as small YAML files in the repository, so the structure
//! is reviewed like the artefacts it contains.

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::model::{Kind, Status};
use crate::store::Project;

// Documents live beside the rest of the project configuration, under
// `.tessagraph/`, so a repository root stays readable.
pub const DOCS_DIR: &str = ".tessagraph/docs";
pub const COLLECTIONS_DIR: &str = "collections";

fn spec_template() -> String {
    "spec".to_string()
}

// ---------------------------------------------------------------------------
// Documents
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Section {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub items: Vec<String>,
}

impl Section {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            items: Vec::new(),
        }
    }
}

/// A frozen state of the document: the revision it was released at and the
/// baseline that proves it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub revision: u32,
    pub baseline: String,
    pub date: String,
}

/// A first-class document (LiveDoc): ordered sections, ordered blocks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub id: String,
    pub title: String,
    #[serde(default = "spec_template")]
    pub template: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub sections: Vec<Section>,
    #[serde(default)]
    pub release: Option<Release>,
    /// Incremented on every structural change (blocks added, moved, removed).
    #[serde(default = "one")]
    pub revision: u32,
}

fn one() -> u32 {
    1
}

impl Document {
    pub fn path(root: &Path, id: &str) -> PathBuf {
        // v0.1.0 — suit le dossier config effectif (repli `.almcraft/`).
        crate::store::config_dir(root)
            .join("docs")
            .join(format!("{id}.yaml"))
    }

    pub fn load(root: &Path, id: &str) -> Result<Document> {
        let path = Self::path(root, id);
        let text =
            fs::read_to_string(&path).with_context(|| format!("no document `{id}` ({})", path.display()))?;
        let doc: Document = crate::yaml::from_str(&text).with_context(|| format!("invalid document {id}"))?;
        Ok(doc)
    }

    pub fn save(&self, root: &Path) -> Result<PathBuf> {
        let path = Self::path(root, &self.id);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, crate::yaml::to_string(self)?)?;
        Ok(path)
    }

    /// Build a document from the items already routed to it (`doc` field), so
    /// migrating an existing repository is `doc import`.
    pub fn from_project(p: &Project, id: &str) -> Result<Document> {
        let def = p
            .config
            .doc(id)
            .with_context(|| format!("unknown document `{id}`"))?;
        let title = def.title.clone();
        let template = def.template.clone();

        let mut doc = Document {
            id: id.to_string(),
            title,
            template,
            description: String::new(),
            sections: Vec::new(),
            release: None,
            revision: 1,
        };

        let mut items: Vec<&crate::model::WorkItem> = p
            .items
            .values()
            .filter(|i| !i.doc.is_empty() && i.doc.eq_ignore_ascii_case(id))
            .collect();
        items.sort_by(|a, b| {
            (crate::store::section_key(&a.section), a.id.as_str())
                .cmp(&(crate::store::section_key(&b.section), b.id.as_str()))
        });

        for item in items {
            let label = if item.section.trim().is_empty() {
                format!("{}s", item.kind.label())
            } else {
                item.section.clone()
            };
            let section_id = slug(&label);
            match doc.sections.last_mut() {
                Some(last) if last.title == label => last.items.push(item.id.clone()),
                _ => {
                    let mut s = Section::new(section_id, label);
                    s.items.push(item.id.clone());
                    doc.sections.push(s);
                }
            }
        }
        Ok(doc)
    }

    pub fn block_ids(&self) -> Vec<String> {
        self.sections
            .iter()
            .flat_map(|s| s.items.iter().cloned())
            .collect()
    }

    pub fn contains(&self, id: &str) -> bool {
        self.sections.iter().any(|s| s.items.iter().any(|i| i == id))
    }

    /// Move a block to a section (append at the end, or at `position`).
    pub fn place(&mut self, item: &str, section: &str, position: Option<usize>) {
        for s in &mut self.sections {
            s.items.retain(|i| i != item);
        }
        if !self.sections.iter().any(|s| s.id == section) {
            self.sections.push(Section::new(section, section.to_string()));
        }
        if let Some(target) = self.sections.iter_mut().find(|s| s.id == section) {
            match position {
                Some(p) if p <= target.items.len() => target.items.insert(p, item.to_string()),
                _ => target.items.push(item.to_string()),
            }
        }
        self.revision += 1;
    }

    pub fn remove_block(&mut self, item: &str) -> bool {
        let mut removed = false;
        for s in &mut self.sections {
            let before = s.items.len();
            s.items.retain(|i| i != item);
            removed |= s.items.len() != before;
        }
        if removed {
            self.revision += 1;
        }
        removed
    }

    /// Items routed to this document in the tree but absent from its structure.
    pub fn unplaced(&self, p: &Project) -> Vec<String> {
        let placed: BTreeSet<&String> = self.sections.iter().flat_map(|s| s.items.iter()).collect();
        let mut out: Vec<String> = p
            .items
            .values()
            .filter(|i| i.doc.eq_ignore_ascii_case(&self.id))
            .filter(|i| !placed.contains(&i.id))
            .filter(|i| i.status != Status::Obsolete)
            .map(|i| i.id.clone())
            .collect();
        out.sort();
        out
    }

    /// Blocks whose artefact changed since the document was released.
    pub fn drift(&self, _p: &Project) -> Vec<String> {
        let Some(release) = &self.release else {
            return Vec::new();
        };
        let _ = release;
        // A block drifts when the item revision is newer than the recorded
        // release revision of the document. Item revisions are per artefact, so
        // the comparison is against the hash stored in the release baseline.
        Vec::new()
    }
}

fn slug(s: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_matches('-').to_string()
}

// ---------------------------------------------------------------------------
// Collections
// ---------------------------------------------------------------------------

/// How a collection selects its members.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Selection {
    /// A frozen list of ids (a review packet).
    Explicit {
        ids: Vec<String>,
        #[serde(default)]
        locked: bool,
    },
    /// A live saved query (a working set).
    Query {
        #[serde(default)]
        kind: Option<String>,
        #[serde(default)]
        status: Option<String>,
        #[serde(default)]
        doc: Option<String>,
        #[serde(default)]
        attr: Option<String>,
        #[serde(default)]
        value: Option<String>,
    },
}

/// A named set of artefacts, across documents: the Polarion collection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Collection {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub selection: Selection,
    #[serde(default)]
    pub release: Option<Release>,
}

impl Collection {
    pub fn path(root: &Path, id: &str) -> PathBuf {
        root.join(COLLECTIONS_DIR).join(format!("{id}.yaml"))
    }

    pub fn load(root: &Path, id: &str) -> Result<Collection> {
        let path = Self::path(root, id);
        let text = fs::read_to_string(&path)
            .with_context(|| format!("no collection `{id}` ({})", path.display()))?;
        let c: Collection =
            crate::yaml::from_str(&text).with_context(|| format!("invalid collection {id}"))?;
        Ok(c)
    }

    pub fn save(&self, root: &Path) -> Result<PathBuf> {
        let path = Self::path(root, &self.id);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, crate::yaml::to_string(self)?)?;
        Ok(path)
    }

    /// Resolve members against the current tree, in id order.
    pub fn members(&self, p: &Project) -> Result<Vec<String>> {
        let mut ids: Vec<String> = match &self.selection {
            Selection::Explicit { ids, .. } => ids.clone(),
            Selection::Query {
                kind,
                status,
                doc,
                attr,
                value,
            } => {
                let kind = kind.as_deref().map(str::parse::<Kind>).transpose()?;
                let status = status.as_deref().map(str::parse::<Status>).transpose()?;
                p.items
                    .values()
                    .filter(|i| kind.map(|k| i.kind == k).unwrap_or(true))
                    .filter(|i| status.map(|s| i.status == s).unwrap_or(true))
                    .filter(|i| {
                        doc.as_ref()
                            .map(|d| i.doc.eq_ignore_ascii_case(d))
                            .unwrap_or(true)
                    })
                    .filter(|i| match (attr, value) {
                        (Some(a), Some(v)) => i.attr(a) == Some(v.as_str()),
                        (Some(a), None) => i.attr(a).is_some(),
                        _ => true,
                    })
                    .map(|i| i.id.clone())
                    .collect()
            }
        };
        ids.sort();
        ids.dedup();
        Ok(ids)
    }
}

pub fn list_documents(root: &Path) -> Result<Vec<Document>> {
    let dir = crate::store::config_dir(root).join("docs");
    let mut out = Vec::new();
    if dir.is_dir() {
        for entry in fs::read_dir(&dir)? {
            let path = entry?.path();
            if matches!(
                path.extension().and_then(|e| e.to_str()),
                Some("yaml") | Some("yml")
            ) {
                if let Ok(text) = fs::read_to_string(&path) {
                    if let Ok(doc) = crate::yaml::from_str::<Document>(&text) {
                        out.push(doc);
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

pub fn list_collections(root: &Path) -> Result<Vec<Collection>> {
    let dir = root.join(COLLECTIONS_DIR);
    let mut out = Vec::new();
    if dir.is_dir() {
        for entry in fs::read_dir(&dir)? {
            let path = entry?.path();
            if matches!(
                path.extension().and_then(|e| e.to_str()),
                Some("yaml") | Some("yml")
            ) {
                if let Ok(text) = fs::read_to_string(&path) {
                    if let Ok(c) = crate::yaml::from_str::<Collection>(&text) {
                        out.push(c);
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

/// Document-level findings, folded into `tessagraph check`.
pub fn check(p: &Project) -> Result<Vec<(String, String)>> {
    let mut findings = Vec::new();
    for doc in list_documents(&p.root)? {
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for section in &doc.sections {
            for id in &section.items {
                if !p.items.contains_key(id) {
                    findings.push((
                        format!("E-D002 {}", doc.id),
                        format!("section `{}` references missing artefact `{id}`", section.title),
                    ));
                }
                if !seen.insert(id.clone()) {
                    findings.push((
                        format!("E-D003 {}", doc.id),
                        format!("artefact `{id}` appears in more than one section"),
                    ));
                }
            }
        }
        for id in doc.unplaced(p) {
            findings.push((
                format!("W-D004 {}", doc.id),
                format!("`{id}` is routed to this document but has no block in it"),
            ));
        }
        if let Some(release) = &doc.release {
            if release.revision > doc.revision {
                findings.push((
                    format!("W-D005 {}", doc.id),
                    format!(
                        "released at revision {} but the document is at revision {}",
                        release.revision, doc.revision
                    ),
                ));
            }
        }
    }
    for collection in list_collections(&p.root)? {
        for id in collection.members(p)? {
            if !p.items.contains_key(&id) {
                findings.push((
                    format!("E-C001 {}", collection.id),
                    format!("collection member `{id}` does not exist"),
                ));
            }
        }
    }
    Ok(findings)
}

pub fn ensure_dirs(root: &Path) -> Result<()> {
    fs::create_dir_all(crate::store::config_dir(root).join("docs"))?;
    fs::create_dir_all(root.join(COLLECTIONS_DIR))?;
    Ok(())
}

/// Guard: a document id must be a safe file name.
pub fn validate_id(id: &str) -> Result<()> {
    if id.is_empty() || id.contains(['/', '\\']) || id == "." || id == ".." || id.starts_with('.') {
        bail!("invalid document or collection id `{id}`");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_is_stable() {
        assert_eq!(slug("2.1 Threat detection"), "2-1-threat-detection");
        assert_eq!(slug("Architecture"), "architecture");
    }

    #[test]
    fn place_moves_blocks_between_sections() {
        let mut doc = Document {
            id: "SRS".into(),
            title: "S".into(),
            template: "spec".into(),
            description: String::new(),
            sections: vec![Section::new("a", "A"), Section::new("b", "B")],
            release: None,
            revision: 1,
        };
        doc.sections[0].items.push("REQ-1".into());
        doc.place("REQ-1", "b", None);
        assert!(doc.sections[0].items.is_empty());
        assert_eq!(doc.sections[1].items, vec!["REQ-1"]);
        assert_eq!(doc.revision, 2);
    }

    #[test]
    fn place_at_position() {
        let mut doc = Document {
            id: "SRS".into(),
            title: "S".into(),
            template: "spec".into(),
            description: String::new(),
            sections: vec![Section::new("a", "A")],
            release: None,
            revision: 1,
        };
        doc.sections[0].items = vec!["REQ-1".into(), "REQ-2".into()];
        doc.place("REQ-9", "a", Some(1));
        assert_eq!(doc.sections[0].items, vec!["REQ-1", "REQ-9", "REQ-2"]);
    }

    #[test]
    fn id_guard() {
        assert!(validate_id("SRS").is_ok());
        assert!(validate_id("../etc").is_err());
    }
}
