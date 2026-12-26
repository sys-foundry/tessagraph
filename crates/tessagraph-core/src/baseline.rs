// ANSSI 0.1.2 : exception localisée à ce fichier (noyau historique 2021) —
// tranche/cast unique borné par construction ; réécriture `.get()`/`TryFrom`
// en 0.2.0. Le reste du crate est sous gate stricte.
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

// Conservé pour la migration Tessagraph (relecture VCS des baselines).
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
}
