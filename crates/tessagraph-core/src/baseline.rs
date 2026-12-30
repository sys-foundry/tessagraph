// ANSSI 0.1.2: exception scoped to this file (historical 2021 core) —
// single slice/cast bounded by construction; `.get()`/`TryFrom` rewrite
// en 0.2.0. The rest of the crate is under strict gate.
#![allow(
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]
//! Baselines: a frozen, scoped, verifiable snapshot of the repository.
//!
//! A Polarion baseline freezes a set of artefacts (a project, a document, or a
//! collection) so that it can be compared, reviewed and restored later.
//!
//! Tessagraph freezes three things at once:
//! * a **content hash** per artefact (proof that nothing moved);
//! * the **VCS revision** of the tree (the actual storage of the frozen bytes);
//! * the **structure** of the documents and collections included in the scope.
//!
//! The VCS revision is what makes `restore` exact and cheap: restoring a
//! baseline is a checkout, not a replay of a revision log. This is the concrete
//! reason the artefacts stay in git/jj instead of moving into the database.

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::process::Command;

use crate::doclib::{self, Collection, Document};
use crate::model::WorkItem;
use crate::store::Project;

/// What a baseline covers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Every artefact, document and collection in the project.
    Repo,
    /// One document and the artefacts it contains.
    Document(String),
    /// One collection and its members.
    Collection(String),
}

impl Scope {
    pub fn label(&self) -> String {
        match self {
            Scope::Repo => "project".to_string(),
            Scope::Document(id) => format!("document {id}"),
            Scope::Collection(id) => format!("collection {id}"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VcsRef {
    /// `git` or `jj`
    pub system: String,
    pub revision: String,
    /// True when the working tree had uncommitted changes at capture time: the
    /// hashes are then the only proof of content, the revision is not enough.
    pub dirty: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub revision: u32,
    pub status: String,
    pub hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Baseline {
    pub name: String,
    pub created: String,
    pub project: String,
    #[serde(default = "repo_scope")]
    pub scope: Scope,
    #[serde(default)]
    pub vcs: Option<VcsRef>,
    pub items: BTreeMap<String, Entry>,
    #[serde(default)]
    pub docs: BTreeMap<String, Entry>,
    #[serde(default)]
    pub collections: BTreeMap<String, Entry>,
}

fn repo_scope() -> Scope {
    Scope::Repo
}

#[derive(Debug, Clone, Default)]
pub struct Diff {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub changed: Vec<(String, String)>,
    pub structural: Vec<String>,
}

impl Diff {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty()
            && self.removed.is_empty()
            && self.changed.is_empty()
            && self.structural.is_empty()
    }

    pub fn total(&self) -> usize {
        self.added.len() + self.removed.len() + self.changed.len() + self.structural.len()
    }
}

fn hash_text(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    hasher.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn hash_item(item: &WorkItem) -> Result<String> {
    Ok(hash_text(&item.to_text()?))
}

fn hash_doc(doc: &Document) -> Result<String> {
    Ok(hash_text(&crate::yaml::to_string(doc)?))
}

fn hash_collection(c: &Collection) -> Result<String> {
    Ok(hash_text(&crate::yaml::to_string(c)?))
}

pub fn create(p: &Project, name: &str, scope: Scope) -> Result<Baseline> {
    if name.trim().is_empty() {
        bail!("baseline name cannot be empty");
    }

    let mut items: BTreeMap<String, Entry> = BTreeMap::new();
    let mut docs: BTreeMap<String, Entry> = BTreeMap::new();
    let mut collections: BTreeMap<String, Entry> = BTreeMap::new();

    let item_ids: Vec<String> = match &scope {
        Scope::Repo => p.items.keys().cloned().collect(),
        Scope::Document(id) => {
            let doc = Document::load(&p.root, id)?;
            let mut ids = doc.block_ids();
            ids.extend(doc.unplaced(p));
            ids
        }
        Scope::Collection(id) => Collection::load(&p.root, id)?.members(p)?,
    };

    for id in item_ids {
        if let Some(item) = p.items.get(&id) {
            items.insert(
                id,
                Entry {
                    revision: item.revision,
                    status: item.status.to_string(),
                    hash: hash_item(item)?,
                },
            );
        }
    }

    match &scope {
        Scope::Repo => {
            for doc in doclib::list_documents(&p.root)? {
                docs.insert(
                    doc.id.clone(),
                    Entry {
                        revision: doc.revision,
                        status: release_state(&doc),
                        hash: hash_doc(&doc)?,
                    },
                );
            }
            for c in doclib::list_collections(&p.root)? {
                collections.insert(
                    c.id.clone(),
                    Entry {
                        revision: 1,
                        status: release_state_c(&c),
                        hash: hash_collection(&c)?,
                    },
                );
            }
        }
        Scope::Document(id) => {
            let doc = Document::load(&p.root, id)?;
            docs.insert(
                doc.id.clone(),
                Entry {
                    revision: doc.revision,
                    status: release_state(&doc),
                    hash: hash_doc(&doc)?,
                },
            );
        }
        Scope::Collection(id) => {
            let c = Collection::load(&p.root, id)?;
            collections.insert(
                c.id.clone(),
                Entry {
                    revision: 1,
                    status: release_state_c(&c),
                    hash: hash_collection(&c)?,
                },
            );
            // A collection baseline also freezes the documents its members live in.
            let mut seen = BTreeSet::new();
            for member in c.members(p)? {
                if let Some(item) = p.items.get(&member) {
                    if !item.doc.is_empty() && seen.insert(item.doc.clone()) {
                        if let Ok(doc) = Document::load(&p.root, &item.doc) {
                            docs.insert(
                                doc.id.clone(),
                                Entry {
                                    revision: doc.revision,
                                    status: release_state(&doc),
                                    hash: hash_doc(&doc)?,
                                },
                            );
                        }
                    }
                }
            }
        }
    }

    Ok(Baseline {
        name: name.to_string(),
        created: today_iso(),
        project: format!("{} ({})", p.config.project, p.config.key),
        scope,
        vcs: capture_vcs(&p.root),
        items,
        docs,
        collections,
    })
}

fn release_state(doc: &Document) -> String {
    match &doc.release {
        Some(r) => format!("released:{}", r.baseline),
        None => "working".to_string(),
    }
}

fn release_state_c(c: &Collection) -> String {
    match &c.release {
        Some(r) => format!("released:{}", r.baseline),
        None => "working".to_string(),
    }
}

pub fn path_for(p: &Project, name: &str) -> PathBuf {
    p.baselines_dir().join(format!("{}.json", safe_name(name)))
}

/// A baseline name becomes a file name, so it must not be able to walk out of
/// `baselines/` or collide with an unrelated file.
pub fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "-_. ".contains(c) {
                c
            } else {
                '-'
            }
        })
        .collect();
    let cleaned = cleaned.replace("..", ".").trim_matches('.').trim().to_string();
    if cleaned.is_empty() {
        "baseline".to_string()
    } else {
        cleaned
    }
}

pub fn save(p: &Project, baseline: &Baseline) -> Result<PathBuf> {
    std::fs::create_dir_all(p.baselines_dir())?;
    let path = path_for(p, &baseline.name);
    let text = serde_json::to_string_pretty(baseline)?;
    std::fs::write(&path, format!("{text}\n"))?;
    Ok(path)
}

pub fn load(p: &Project, name: &str) -> Result<Baseline> {
    let path = path_for(p, name);
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("no baseline `{name}` ({} does not exist)", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("invalid baseline {}", path.display()))
}

pub fn list(p: &Project) -> Result<Vec<Baseline>> {
    let mut out = Vec::new();
    let dir = p.baselines_dir();
    if dir.is_dir() {
        for entry in std::fs::read_dir(dir)? {
            let path = entry?.path();
            if path.extension().and_then(|e| e.to_str()) == Some("json") {
                if let Ok(text) = std::fs::read_to_string(&path) {
                    if let Ok(b) = serde_json::from_str::<Baseline>(&text) {
                        out.push(b);
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| a.created.cmp(&b.created));
    Ok(out)
}

/// Content drift since the baseline (ignores VCS state).
pub fn diff(p: &Project, baseline: &Baseline) -> Result<Diff> {
    let mut diff = Diff::default();

    for (id, entry) in &baseline.items {
        match p.items.get(id) {
            None => diff.removed.push(id.clone()),
            Some(item) => {
                let hash = hash_item(item)?;
                if hash != entry.hash {
                    let reason = if item.revision != entry.revision {
                        format!("rev {} -> {}", entry.revision, item.revision)
                    } else {
                        format!("content changed at rev {}", item.revision)
                    };
                    diff.changed.push((id.clone(), reason));
                }
            }
        }
    }
    if matches!(baseline.scope, Scope::Repo) {
        for id in p.items.keys() {
            if !baseline.items.contains_key(id) {
                diff.added.push(id.clone());
            }
        }
    } else {
        // Inside a scope, an artefact that entered the document since the
        // baseline is an addition too.
        let in_scope: BTreeSet<String> = match &baseline.scope {
            Scope::Document(id) => {
                let doc = Document::load(&p.root, id)?;
                let mut ids: BTreeSet<String> = doc.block_ids().into_iter().collect();
                ids.extend(doc.unplaced(p));
                ids
            }
            Scope::Collection(id) => Collection::load(&p.root, id)?.members(p)?.into_iter().collect(),
            Scope::Repo => BTreeSet::new(),
        };
        for id in in_scope {
            if !baseline.items.contains_key(&id) {
                diff.added.push(id);
            }
        }
    }

    for (id, entry) in &baseline.docs {
        match Document::load(&p.root, id) {
            Ok(doc) => {
                if hash_doc(&doc)? != entry.hash {
                    diff.structural.push(format!(
                        "document {id} changed (rev {} -> {})",
                        entry.revision, doc.revision
                    ));
                }
            }
            Err(_) => diff.structural.push(format!("document {id} deleted")),
        }
    }
    for (id, entry) in &baseline.collections {
        match Collection::load(&p.root, id) {
            Ok(c) => {
                if hash_collection(&c)? != entry.hash {
                    diff.structural.push(format!("collection {id} changed"));
                }
            }
            Err(_) => diff.structural.push(format!("collection {id} deleted")),
        }
    }

    diff.added.sort();
    Ok(diff)
}

/// Verification: does the tree still match the baseline byte for byte?
pub fn verify(p: &Project, baseline: &Baseline) -> Result<Vec<String>> {
    let mut problems = Vec::new();
    for (id, entry) in &baseline.items {
        match p.items.get(id) {
            None => problems.push(format!("{id}: missing")),
            Some(item) => {
                let hash = hash_item(item)?;
                if hash != entry.hash {
                    problems.push(format!("{id}: content differs from baseline"));
                }
            }
        }
    }
    for (id, entry) in &baseline.docs {
        match Document::load(&p.root, id) {
            Ok(doc) => {
                if hash_doc(&doc)? != entry.hash {
                    problems.push(format!("document {id}: structure differs"));
                }
            }
            Err(_) => problems.push(format!("document {id}: missing")),
        }
    }
    for (id, entry) in &baseline.collections {
        match Collection::load(&p.root, id) {
            Ok(c) => {
                if hash_collection(&c)? != entry.hash {
                    problems.push(format!("collection {id}: differs"));
                }
            }
            Err(_) => problems.push(format!("collection {id}: missing")),
        }
    }
    Ok(problems)
}

/// Restore the frozen artefacts from the VCS revision recorded at capture time.
///
/// This is a checkout, not a replay: the bytes come from git/jj, which is why
/// the artefacts live there. Refuses to run on a dirty tree unless `force`.
pub fn restore(p: &Project, baseline: &Baseline, force: bool) -> Result<usize> {
    let Some(vcs) = &baseline.vcs else {
        bail!(
            "baseline `{}` has no VCS reference (created outside a git/jj repository) — only `verify` and `diff` are possible",
            baseline.name
        );
    };
    if vcs.dirty && !force {
        bail!("baseline `{}` was captured with uncommitted changes; pass --force to restore its revision anyway", baseline.name);
    }
    let current = capture_vcs(&p.root);
    if let Some(current) = &current {
        if current.dirty && !force {
            bail!(
                "working tree has uncommitted changes; commit or pass --force (restore would discard them)"
            );
        }
    }

    let paths = ["items", "docs", "collections"];
    let mut restored_any = false;
    let mut last_error = String::new();
    let backend = crate::vcs::Backend::detect(&p.root)
        .ok_or_else(|| anyhow::anyhow!("no VCS detected in {}", p.root.display()))?;
    for path in paths {
        let output = backend
            .restore(&p.root, &vcs.revision, path)
            .with_context(|| format!("cannot run {} — is it installed?", vcs.system))?;

        if output.status.success() {
            restored_any = true;
        } else {
            last_error = String::from_utf8_lossy(&output.stderr).to_string();
        }
    }
    if !restored_any {
        bail!("{} restore failed:\n{}", vcs.system, last_error.trim());
    }

    // Remove artefacts created after the baseline: a checkout does not delete
    // files that did not exist at that revision.
    let mut removed = 0usize;
    for path in p.all_paths()? {
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
        if stem.is_empty() {
            continue;
        }
        if !baseline.items.contains_key(stem) {
            std::fs::remove_file(&path).ok();
            removed += 1;
        }
    }
    Ok(removed)
}

/// Detect the VCS and capture the current revision.
pub fn capture_vcs(root: &std::path::Path) -> Option<VcsRef> {
    let backend = crate::vcs::Backend::detect(root)?;
    let (revision, dirty) = backend.capture(root)?;
    Some(VcsRef {
        system: backend.as_str().to_string(),
        revision,
        dirty,
    })
}

// Kept for the Tessagraph migration (VCS re-read of baselines).
#[allow(dead_code)]
fn run(root: &std::path::Path, program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program)
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// Civile date from the UNIX epoch (Howard Hinnant's algorithm), so the core
/// stays dependency-free while still stamping baselines with a real date.
pub fn today_iso() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_date_looks_like_a_date() {
        let today = today_iso();
        assert_eq!(today.len(), 10);
        assert_eq!(today.chars().nth(4), Some('-'));
    }

    #[test]
    fn hashes_are_stable() {
        let item = WorkItem::new("REQ-1", crate::model::Kind::Requirement(), "T");
        assert_eq!(hash_item(&item).unwrap(), hash_item(&item).unwrap());
        assert_eq!(hash_item(&item).unwrap().len(), 64);
    }

    #[test]
    fn scope_roundtrips() {
        for scope in [
            Scope::Repo,
            Scope::Document("SRS".into()),
            Scope::Collection("review-1".into()),
        ] {
            let json = serde_json::to_string(&scope).unwrap();
            let back: Scope = serde_json::from_str(&json).unwrap();
            assert_eq!(scope, back);
        }
    }

    // -- ajout couverture : create/scope, diff, verify, persistence, safe_name --

    use crate::doclib::{Collection, Document, Release, Section, Selection};
    use crate::model::{Kind, WorkItem};

    /// Project initialized outside VCS: `capture_vcs` finds nothing, `restore`
    /// stays out of scope (proven by tests/baseline_doclib.rs).
    fn projet(tag: &str) -> (std::path::PathBuf, Project) {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!("tsg-baseline-{tag}-{nanos}"));
        let _p = Project::init(&root, "Test", "TST").unwrap();
        let contenu = "---\nid: REQ-0001\nkind: requirement\ntitle: Braking\nstatus: draft\nrevision: 1\n---\n\nThe system must brake.\n";
        std::fs::write(root.join("items").join("REQ-0001.md"), contenu).unwrap();
        let p = Project::load(&root).unwrap();
        (root, p)
    }

    fn doc_exemple(id: &str) -> Document {
        Document {
            id: id.into(),
            title: "Spec".into(),
            template: "spec".into(),
            description: String::new(),
            sections: vec![Section::new("a", "A")],
            release: None,
            revision: 1,
        }
    }

    #[test]
    fn create_refuse_un_nom_vide() {
        let (_, p) = projet("nom");
        assert!(create(&p, "", Scope::Repo).is_err());
        assert!(create(&p, "   ", Scope::Repo).is_err());
    }

    #[test]
    fn create_refuse_un_scope_sur_un_objet_absent() {
        let (_, p) = projet("scope-absent");
        assert!(create(&p, "B1", Scope::Document("GHOST".into())).is_err());
        assert!(create(&p, "B1", Scope::Collection("GHOST".into())).is_err());
    }

    #[test]
    fn create_gele_le_depot_avec_docs_et_collections() {
        let (root, p) = projet("repo");
        doc_exemple("SRS").save(&root).unwrap();
        Collection {
            id: "C1".into(),
            title: "Review".into(),
            description: String::new(),
            selection: Selection::Explicit {
                ids: vec!["REQ-0001".into()],
                locked: false,
            },
            release: None,
        }
        .save(&root)
        .unwrap();
        let b = create(&p, "B1", Scope::Repo).unwrap();
        assert!(b.items.contains_key("REQ-0001"));
        assert!(b.docs.contains_key("SRS"));
        assert!(b.collections.contains_key("C1"));
        assert!(b.vcs.is_none(), "outside VCS, no reference is captured");
        assert_eq!(b.project, "Test (TST)");
        assert_eq!(b.created, today_iso());
        // immediate consistency: nothing moved
        assert!(verify(&p, &b).unwrap().is_empty());
        assert!(diff(&p, &b).unwrap().is_empty());
    }

    #[test]
    fn diff_et_verify_detectent_les_drifts() {
        let (root, p) = projet("drift");
        let b = create(&p, "B1", Scope::Repo).unwrap();
        // item deleted since the baseline
        std::fs::remove_file(root.join("items").join("REQ-0001.md")).unwrap();
        let p2 = Project::load(&root).unwrap();
        let d = diff(&p2, &b).unwrap();
        assert!(d.removed.contains(&"REQ-0001".to_string()));
        assert!(verify(&p2, &b)
            .unwrap()
            .iter()
            .any(|s| s.contains("REQ-0001: missing")));
        // ghost structural references: document and collection deleted
        let mut b2 = b.clone();
        b2.docs.insert(
            "GHOST".into(),
            Entry {
                revision: 1,
                status: "working".into(),
                hash: "x".into(),
            },
        );
        b2.collections.insert(
            "GHOST-C".into(),
            Entry {
                revision: 1,
                status: "working".into(),
                hash: "x".into(),
            },
        );
        let d2 = diff(&p2, &b2).unwrap();
        assert!(d2.structural.iter().any(|s| s.contains("document GHOST deleted")));
        assert!(d2
            .structural
            .iter()
            .any(|s| s.contains("collection GHOST-C deleted")));
        assert!(verify(&p2, &b2)
            .unwrap()
            .iter()
            .any(|s| s.contains("document GHOST: missing")));
    }

    #[test]
    fn diff_en_scope_document_signale_les_ajouts() {
        let (root, p) = projet("scope-doc");
        doc_exemple("SRS").save(&root).unwrap();
        // REQ-0001 is not routed to SRS: the document baseline is empty
        let b = create(&p, "B1", Scope::Document("SRS".into())).unwrap();
        // an item then enters the document
        let mut req2 = WorkItem::new("REQ-0002", Kind::Requirement(), "deux");
        req2.doc = "SRS".into();
        std::fs::write(root.join("items").join("REQ-0002.md"), req2.to_text().unwrap()).unwrap();
        let p2 = Project::load(&root).unwrap();
        let d = diff(&p2, &b).unwrap();
        assert!(d.added.contains(&"REQ-0002".to_string()));
        assert_eq!(d.total(), 1);
    }

    #[test]
    fn save_load_list_fait_le_tour() {
        let (_, p) = projet("persist");
        let b = create(&p, "B1", Scope::Repo).unwrap();
        let chemin = save(&p, &b).unwrap();
        assert!(chemin.is_file());
        assert_eq!(path_for(&p, "B1"), chemin);
        let back = load(&p, "B1").unwrap();
        assert_eq!(back.name, "B1");
        assert_eq!(list(&p).unwrap().len(), 1);
        assert!(load(&p, "GHOST").is_err());
        // invalid JSON is ignored by `list`
        std::fs::create_dir_all(p.baselines_dir()).unwrap();
        std::fs::write(p.baselines_dir().join("cassee.json"), "{oops").unwrap();
        assert_eq!(list(&p).unwrap().len(), 1);
    }

    #[test]
    fn path_for_assainit_le_nom() {
        let (_, p) = projet("pathfor");
        let chemin = path_for(&p, "../../etc/passwd");
        assert!(chemin.starts_with(p.baselines_dir()));
        assert!(!chemin.to_string_lossy().contains(".."));
    }

    #[test]
    fn safe_name_assainit_les_noms_hostiles() {
        assert_eq!(safe_name("a..b"), "a.b");
        assert_eq!(safe_name("   "), "baseline");
        assert_eq!(safe_name(".."), "baseline");
        assert_eq!(safe_name("V 1.2_final"), "V 1.2_final");
        // non-ASCII alphanumeric characters → dash, then trimming
        assert_eq!(safe_name(" cafø "), "caf-");
    }

    #[test]
    fn les_libelles_de_scope_sont_lisibles() {
        assert_eq!(Scope::Repo.label(), "project");
        assert_eq!(Scope::Document("SRS".into()).label(), "document SRS");
        assert_eq!(Scope::Collection("C1".into()).label(), "collection C1");
        let d = Diff::default();
        assert!(d.is_empty());
        assert_eq!(d.total(), 0);
    }

    #[test]
    fn le_statut_de_release_est_derive_du_document() {
        // document without a release → "working"; with a release → "released:<baseline>"
        let (root, p) = projet("release");
        doc_exemple("SRS").save(&root).unwrap();
        let b = create(&p, "B1", Scope::Repo).unwrap();
        assert_eq!(b.docs.get("SRS").unwrap().status, "working");
        let mut libere = doc_exemple("SRS");
        libere.release = Some(Release {
            revision: 1,
            baseline: "B0".into(),
            date: "2026-01-01".into(),
        });
        libere.save(&root).unwrap();
        let b2 = create(&p, "B2", Scope::Repo).unwrap();
        assert_eq!(b2.docs.get("SRS").unwrap().status, "released:B0");
    }

    // -- ajout couverture : scope collection, refus de restore hors VCS, causes de drift --

    #[test]
    fn create_en_scope_collection_gele_les_docs_des_membres() {
        let (root, _p) = projet("coll");
        doc_exemple("SRS").save(&root).unwrap();
        // REQ-0001 lives in SRS
        let mut req = WorkItem::new("REQ-0001", Kind::Requirement(), "Braking");
        req.doc = "SRS".into();
        std::fs::write(root.join("items").join("REQ-0001.md"), req.to_text().unwrap()).unwrap();
        let p2 = Project::load(&root).unwrap();
        Collection {
            id: "C1".into(),
            title: "Review".into(),
            description: String::new(),
            selection: Selection::Explicit {
                ids: vec!["REQ-0001".into()],
                locked: false,
            },
            release: None,
        }
        .save(&root)
        .unwrap();
        let b = create(&p2, "B1", Scope::Collection("C1".into())).unwrap();
        assert!(b.collections.contains_key("C1"));
        assert!(b.docs.contains_key("SRS"), "member documents are frozen");
        assert!(b.items.contains_key("REQ-0001"));
        assert!(b.vcs.is_none());
    }

    #[test]
    fn restore_est_hors_de_jeu_sans_reference_vcs() {
        let (_, p) = projet("restore-novcs");
        // baseline created outside VCS: no reference, restore impossible
        let b = create(&p, "B1", Scope::Repo).unwrap();
        let err = restore(&p, &b, false).unwrap_err();
        assert!(err.to_string().contains("no VCS reference"), "{err}");
        // reference fabricated with a dirty tree, without --force: refusal
        let mut b2 = b.clone();
        b2.vcs = Some(VcsRef {
            system: "git".into(),
            revision: "abcdef".into(),
            dirty: true,
        });
        let err2 = restore(&p, &b2, false).unwrap_err();
        assert!(err2.to_string().contains("--force"), "{err2}");
        // with --force: no VCS detected in the tree → explicit error
        let err3 = restore(&p, &b2, true).unwrap_err();
        assert!(err3.to_string().contains("no VCS detected"), "{err3}");
    }

    #[test]
    fn diff_explique_la_cause_du_changement_d_un_objet() {
        let (root, p) = projet("cause");
        let b = create(&p, "B1", Scope::Repo).unwrap();
        // content changed without bumping the revision
        let contenu =
            "---\nid: REQ-0001\nkind: requirement\ntitle: Reinforced braking\nstatus: draft\nrevision: 1\n---\n\nThe system must brake harder.\n";
        std::fs::write(root.join("items").join("REQ-0001.md"), contenu).unwrap();
        let p2 = Project::load(&root).unwrap();
        let d = diff(&p2, &b).unwrap();
        let cause = d.changed.iter().find(|(id, _)| id == "REQ-0001").unwrap();
        assert!(cause.1.contains("content changed at rev 1"), "{}", cause.1);
        // revision bumped: the cause becomes a revision jump
        std::fs::write(
            root.join("items").join("REQ-0001.md"),
            contenu.replace("revision: 1", "revision: 2"),
        )
        .unwrap();
        let p3 = Project::load(&root).unwrap();
        let d2 = diff(&p3, &b).unwrap();
        let cause2 = d2.changed.iter().find(|(id, _)| id == "REQ-0001").unwrap();
        assert!(cause2.1.contains("rev 1 -> 2"), "{}", cause2.1);
    }

    #[test]
    fn verify_signale_les_structures_modifiees() {
        let (root, p) = projet("verify-struct");
        doc_exemple("SRS").save(&root).unwrap();
        Collection {
            id: "C1".into(),
            title: "Review".into(),
            description: String::new(),
            selection: Selection::Explicit {
                ids: vec!["REQ-0001".into()],
                locked: false,
            },
            release: None,
        }
        .save(&root)
        .unwrap();
        let b = create(&p, "B1", Scope::Repo).unwrap();
        // the document changes title → different structure
        let mut doc = Document::load(&root, "SRS").unwrap();
        doc.title = "Specification V2".into();
        doc.save(&root).unwrap();
        let p2 = Project::load(&root).unwrap();
        assert!(verify(&p2, &b)
            .unwrap()
            .iter()
            .any(|s| s.contains("document SRS: structure differs")));
        // the collection changes too
        let mut c = Collection::load(&root, "C1").unwrap();
        c.title = "Expanded review".into();
        c.save(&root).unwrap();
        let p3 = Project::load(&root).unwrap();
        assert!(verify(&p3, &b)
            .unwrap()
            .iter()
            .any(|s| s.contains("collection C1: differs")));
        let d = diff(&p3, &b).unwrap();
        assert!(d.structural.iter().any(|s| s.contains("collection C1 changed")));
    }

    #[test]
    fn diff_en_scope_collection_signale_les_nouveaux_membres() {
        let (root, p) = projet("scope-coll");
        Collection {
            id: "C1".into(),
            title: "Review".into(),
            description: String::new(),
            selection: Selection::Explicit {
                ids: vec!["REQ-0001".into()],
                locked: false,
            },
            release: None,
        }
        .save(&root)
        .unwrap();
        let b = create(&p, "B1", Scope::Collection("C1".into())).unwrap();
        // an item lands on disk and enters the selection; the baseline,
        // itself does not move: it is an addition
        let req2 = WorkItem::new("REQ-0002", Kind::Requirement(), "deux");
        std::fs::write(root.join("items").join("REQ-0002.md"), req2.to_text().unwrap()).unwrap();
        let mut c = Collection::load(&root, "C1").unwrap();
        c.selection = Selection::Explicit {
            ids: vec!["REQ-0001".into(), "REQ-0002".into()],
            locked: false,
        };
        c.save(&root).unwrap();
        let p2 = Project::load(&root).unwrap();
        let d = diff(&p2, &b).unwrap();
        assert!(d.added.contains(&"REQ-0002".to_string()));
    }
}
