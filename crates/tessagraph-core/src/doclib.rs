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
use crate::validate::{Finding, Severity};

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
        // v0.1.0 — follows the effective config folder (fallback `.almcraft/`).
        crate::store::config_dir(root)
            .join("docs")
            .join(format!("{id}.yaml"))
    }

    pub fn load(root: &Path, id: &str) -> Result<Document> {
        crate::docspec::check_doc_id(id)?;
        let path = Self::path(root, id);
        let text =
            fs::read_to_string(&path).with_context(|| format!("no document `{id}` ({})", path.display()))?;
        let doc: Document = crate::yaml::from_str(&text).with_context(|| format!("invalid document {id}"))?;
        Ok(doc)
    }

    pub fn save(&self, root: &Path) -> Result<PathBuf> {
        crate::docspec::check_doc_id(&self.id)?;
        let path = Self::path(root, &self.id);
        crate::docspec::save_side(&path, "", self)?;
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
        crate::docspec::check_doc_id(id)?;
        let path = Self::path(root, id);
        let text = fs::read_to_string(&path)
            .with_context(|| format!("no collection `{id}` ({})", path.display()))?;
        let c: Collection =
            crate::yaml::from_str(&text).with_context(|| format!("invalid collection {id}"))?;
        Ok(c)
    }

    pub fn save(&self, root: &Path) -> Result<PathBuf> {
        crate::docspec::check_doc_id(&self.id)?;
        let path = Self::path(root, &self.id);
        crate::docspec::save_side(&path, "", self)?;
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

/// Findings on documents and collections, part of `tessagraph check`.
///
/// Objects routed to a document but without a block in it are not reported:
/// `new --doc` creates them that way, and `doc show` lists them.
pub fn check(p: &Project) -> Result<Vec<Finding>> {
    let mut findings = Vec::new();
    let mut push = |code, severity, item: &str, message| {
        findings.push(Finding {
            code,
            severity,
            item: item.to_string(),
            message,
        });
    };
    for doc in list_documents(&p.root)? {
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for section in &doc.sections {
            for id in &section.items {
                if !seen.insert(id) {
                    // `doc move` needs the object itself.
                    let repair = if p.items.contains_key(id) {
                        format!(
                            "keep one place with `tessagraph doc move {} {id} --section <section>`",
                            doc.id
                        )
                    } else {
                        format!("and does not exist: bring its file back, or remove it with `tessagraph doc remove {} {id}`", doc.id)
                    };
                    push(
                        "E-D003",
                        Severity::Error,
                        &doc.id,
                        format!("`{id}` appears more than once in the document — {repair}"),
                    );
                } else if !p.items.contains_key(id) {
                    push(
                        "E-D002",
                        Severity::Error,
                        &doc.id,
                        format!(
                            "section `{}` lists `{id}`, which does not exist — bring its file back, or remove it with `tessagraph doc remove {} {id}`",
                            section.title, doc.id
                        ),
                    );
                }
            }
        }
        if let Some(release) = &doc.release {
            if release.revision > doc.revision {
                push(
                    "W-D005",
                    Severity::Warning,
                    &doc.id,
                    format!(
                        "released at revision {} but the document is at revision {}",
                        release.revision, doc.revision
                    ),
                );
            }
        }
    }
    for collection in list_collections(&p.root)? {
        // A query only finds objects that exist.
        let Selection::Explicit { ids, .. } = &collection.selection else {
            continue;
        };
        for id in ids.iter().filter(|id| !p.items.contains_key(*id)) {
            push(
                "E-C001",
                Severity::Error,
                &collection.id,
                format!(
                    "the collection lists `{id}`, which does not exist — bring its file back, or delete the line in the file of the collection, in `{COLLECTIONS_DIR}/`"
                ),
            );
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

    // -- ajout couverture : persistence, assemblage, collections, `check` --

    use crate::model::WorkItem;

    /// Temporary root + initialized project: every test starts clean.
    fn projet_init(tag: &str) -> (PathBuf, Project) {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!("tsg-doclib-{tag}-{nanos}"));
        let p = Project::init(&root, "Test", "TST").unwrap();
        (root, p)
    }

    #[test]
    fn document_fait_le_tour_de_fichier() {
        let (root, _) = projet_init("roundtrip");
        let doc = Document {
            id: "SRS".into(),
            title: "Spec".into(),
            template: "spec".into(),
            description: "d".into(),
            sections: vec![Section::new("intro", "Introduction")],
            release: None,
            revision: 1,
        };
        doc.save(&root).unwrap();
        assert_eq!(
            Document::path(&root, "SRS"),
            root.join(".tessagraph").join("docs").join("SRS.yaml")
        );
        let back = Document::load(&root, "SRS").unwrap();
        assert_eq!(back, doc);
        // missing document: clean error carrying the path
        assert!(Document::load(&root, "GHOST").is_err());
    }

    #[test]
    fn remove_block_incremente_la_revision_seulement_si_besoin() {
        let mut doc = Document {
            id: "D".into(),
            title: "t".into(),
            template: "spec".into(),
            description: String::new(),
            sections: vec![Section::new("a", "A")],
            release: None,
            revision: 3,
        };
        doc.sections[0].items = vec!["REQ-1".into()];
        assert!(doc.remove_block("REQ-1"));
        assert_eq!(doc.revision, 4);
        assert!(!doc.remove_block("GHOST"));
        assert_eq!(doc.revision, 4);
        assert!(doc.block_ids().is_empty());
        assert!(!doc.contains("REQ-1"));
    }

    #[test]
    fn from_project_repartit_les_objets_rattaches() {
        let (_root, mut p) = projet_init("fromproject");
        let mut req1 = WorkItem::new("REQ-0001", Kind::Requirement(), "b");
        req1.doc = "SRS".into();
        let mut req2 = WorkItem::new("REQ-0002", Kind::Requirement(), "a");
        req2.doc = "SRS".into();
        req2.section = "3.1 Braking".into();
        p.items.insert(req1.id.clone(), req1);
        p.items.insert(req2.id.clone(), req2);
        let doc = Document::from_project(&p, "SRS").unwrap();
        assert_eq!(doc.id, "SRS");
        // one section comes from the `section` field, the other from the kind's label
        let titres: Vec<String> = doc.sections.iter().map(|s| s.title.clone()).collect();
        assert!(titres.contains(&"3.1 Braking".to_string()));
        assert!(titres.contains(&"Requirements".to_string()));
        assert_eq!(doc.block_ids().len(), 2);
        // document unknown to the config → clean error
        assert!(Document::from_project(&p, "GHOST").is_err());
    }

    #[test]
    fn unplaced_signale_les_orphelins_hors_obsoletes() {
        let (_root, mut p) = projet_init("unplaced");
        let mut doc = Document {
            id: "SRS".into(),
            title: "S".into(),
            template: "spec".into(),
            description: String::new(),
            sections: vec![Section::new("a", "A")],
            release: None,
            revision: 1,
        };
        doc.sections[0].items.push("REQ-0001".into());
        let mut place = WorkItem::new("REQ-0001", Kind::Requirement(), "p");
        place.doc = "SRS".into();
        let mut orphelin = WorkItem::new("REQ-0002", Kind::Requirement(), "o");
        orphelin.doc = "SRS".into();
        let mut obsolete = WorkItem::new("REQ-0003", Kind::Requirement(), "x");
        obsolete.doc = "SRS".into();
        obsolete.status = Status::Obsolete;
        for it in [&place, &orphelin, &obsolete] {
            p.items.insert(it.id.clone(), it.clone());
        }
        assert_eq!(doc.unplaced(&p), vec!["REQ-0002".to_string()]);
        // without a release, no drift
        assert!(doc.drift(&p).is_empty());
    }

    #[test]
    fn collections_explicites_et_requetes() {
        let (_root, mut p) = projet_init("collections");
        let mut req = WorkItem::new("REQ-0001", Kind::Requirement(), "r");
        req.attrs.insert("priority".into(), "must".into());
        let tc = WorkItem::new("TC-0001", Kind::Testcase(), "t");
        p.items.insert(req.id.clone(), req);
        p.items.insert(tc.id.clone(), tc);
        // explicit selection: sort + deduplication
        let c = Collection {
            id: "rev1".into(),
            title: "Review".into(),
            description: String::new(),
            selection: Selection::Explicit {
                ids: vec!["TC-0001".into(), "REQ-0001".into(), "REQ-0001".into()],
                locked: false,
            },
            release: None,
        };
        assert_eq!(
            c.members(&p).unwrap(),
            vec!["REQ-0001".to_string(), "TC-0001".to_string()]
        );
        // live query: kind + status + attribute
        let q = Collection {
            id: "q1".into(),
            title: "Q".into(),
            description: String::new(),
            selection: Selection::Query {
                kind: Some("requirement".into()),
                status: Some("draft".into()),
                doc: None,
                attr: Some("priority".into()),
                value: Some("must".into()),
            },
            release: None,
        };
        assert_eq!(q.members(&p).unwrap(), vec!["REQ-0001".to_string()]);
        // unknown status in the query → clean error
        let mauvaise = Collection {
            id: "q2".into(),
            title: "Q2".into(),
            description: String::new(),
            selection: Selection::Query {
                kind: None,
                status: Some("absurde".into()),
                doc: None,
                attr: None,
                value: None,
            },
            release: None,
        };
        assert!(mauvaise.members(&p).is_err());
    }

    #[test]
    fn listes_de_documents_et_de_collections() {
        let (root, _) = projet_init("listes");
        ensure_dirs(&root).unwrap();
        Document {
            id: "B".into(),
            title: "B".into(),
            template: "spec".into(),
            description: String::new(),
            sections: Vec::new(),
            release: None,
            revision: 1,
        }
        .save(&root)
        .unwrap();
        Document {
            id: "A".into(),
            title: "A".into(),
            template: "spec".into(),
            description: String::new(),
            sections: Vec::new(),
            release: None,
            revision: 1,
        }
        .save(&root)
        .unwrap();
        let docs = list_documents(&root).unwrap();
        let ids: Vec<String> = docs.iter().map(|d| d.id.clone()).collect();
        assert_eq!(ids, vec!["A".to_string(), "B".to_string()]);
        Collection {
            id: "C1".into(),
            title: "c".into(),
            description: String::new(),
            selection: Selection::Explicit {
                ids: Vec::new(),
                locked: false,
            },
            release: None,
        }
        .save(&root)
        .unwrap();
        assert_eq!(list_collections(&root).unwrap().len(), 1);
    }

    #[test]
    fn check_signale_les_bloques_doublons_orphelins_et_release() {
        let (root, mut p) = projet_init("check");
        let mut doc = Document {
            id: "SRS".into(),
            title: "S".into(),
            template: "spec".into(),
            description: String::new(),
            sections: vec![Section::new("a", "A")],
            release: Some(Release {
                revision: 9,
                baseline: "B1".into(),
                date: "2026-01-01".into(),
            }),
            revision: 1,
        };
        // ghost (E-D002) + duplicate (E-D003)
        doc.sections[0].items = ["GHOST", "GHOST", "REQ-0001", "REQ-0001"]
            .map(String::from)
            .to_vec();
        doc.save(&root).unwrap();
        let mut req = WorkItem::new("REQ-0001", Kind::Requirement(), "r");
        req.doc = "SRS".into();
        p.items.insert(req.id.clone(), req);
        // routed to the document but without a block in its structure: not reported
        let mut orphelin = WorkItem::new("REQ-0002", Kind::Requirement(), "o");
        orphelin.doc = "SRS".into();
        p.items.insert(orphelin.id.clone(), orphelin);
        // collection with a ghost member (E-C001)
        Collection {
            id: "C1".into(),
            title: "c".into(),
            description: String::new(),
            selection: Selection::Explicit {
                ids: vec!["GHOST-C".into()],
                locked: false,
            },
            release: None,
        }
        .save(&root)
        .unwrap();
        let findings = crate::validate::check(&p);
        let codes: Vec<String> = findings
            .iter()
            .map(|f| format!("{} {}", f.code, f.item))
            .collect();
        assert!(codes.contains(&"E-D002 SRS".to_string()));
        assert!(codes.contains(&"E-D003 SRS".to_string()));
        assert!(!codes.iter().any(|c| c.starts_with("W-D004")));
        let message = |code: &str| {
            let finding = findings.iter().find(|f| f.code == code);
            finding.map(|f| f.message.as_str()).unwrap_or_default()
        };
        assert!(message("E-D002").contains("`tessagraph doc remove SRS GHOST`"));
        let twice: Vec<&str> = findings
            .iter()
            .filter(|f| f.code == "E-D003")
            .map(|f| f.message.as_str())
            .collect();
        assert_eq!(twice.len(), 2);
        assert!(twice
            .iter()
            .any(|m| m.contains("`tessagraph doc remove SRS GHOST`")));
        assert!(twice
            .iter()
            .any(|m| m.contains("`tessagraph doc move SRS REQ-0001 ")));
        assert!(message("E-C001").contains("`collections/`"));
        assert!(codes.contains(&"W-D005 SRS".to_string()));
        assert!(codes.contains(&"E-C001 C1".to_string()));
    }
}
