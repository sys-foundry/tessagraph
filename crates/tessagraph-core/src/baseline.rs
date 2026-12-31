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
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::digest::{matches, sha384};
use crate::doclib::{self, Collection, Document, Release};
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

/// What a baseline freezes of an object: written and compared through here only.
/// What the links rely on is left out: recording it for the first time must not
/// make a project drift from the baselines it already has. Accepting a change
/// raises the revision of the item, and that is seen.
fn item_text(item: &WorkItem) -> Result<String> {
    let mut item = item.clone();
    for link in &mut item.links {
        link.accepted = None;
    }
    item.to_text()
}

/// What a baseline freezes of a document. `release` is written into the file
/// after the baseline it names: it is no part of what the baseline freezes, or
/// each release would break its own proof.
fn doc_text(doc: &Document, release: Option<Release>) -> Result<String> {
    let doc = Document {
        release,
        ..doc.clone()
    };
    Ok(crate::yaml::to_string(&doc)?)
}

fn collection_text(c: &Collection, release: Option<Release>) -> Result<String> {
    let c = Collection { release, ..c.clone() };
    Ok(crate::yaml::to_string(&c)?)
}

fn hash_item(item: &WorkItem) -> Result<String> {
    Ok(sha384(&item_text(item)?))
}

fn hash_doc(doc: &Document) -> Result<String> {
    Ok(sha384(&doc_text(doc, None)?))
}

fn hash_collection(c: &Collection) -> Result<String> {
    Ok(sha384(&collection_text(c, None)?))
}

fn doc_unchanged(p: &Project, b: &Baseline, doc: &Document, entry: &Entry) -> Result<bool> {
    // As it is, too: 0.1 counted the release that the file had already.
    if matches(&doc_text(doc, None)?, &entry.hash)
        || matches(&doc_text(doc, doc.release.clone())?, &entry.hash)
    {
        return Ok(true);
    }
    let path = Document::path(&p.root, &doc.id);
    match release_then::<Document>(p, b, entry, &path) {
        Some(then) => Ok(matches(&doc_text(doc, then.release)?, &entry.hash)),
        None => Ok(false),
    }
}

fn collection_unchanged(p: &Project, b: &Baseline, c: &Collection, entry: &Entry) -> Result<bool> {
    if matches(&collection_text(c, None)?, &entry.hash)
        || matches(&collection_text(c, c.release.clone())?, &entry.hash)
    {
        return Ok(true);
    }
    let path = Collection::path(&p.root, &c.id);
    match release_then::<Collection>(p, b, entry, &path) {
        Some(then) => Ok(matches(&collection_text(c, then.release)?, &entry.hash)),
        None => Ok(false),
    }
}

/// The file as it was at the revision of the baseline, when it was already
/// released then. 0.1 counted that release in the digest, so it is needed to
/// compare again; nothing else is taken from this file.
fn release_then<T: serde::de::DeserializeOwned>(
    p: &Project,
    baseline: &Baseline,
    entry: &Entry,
    path: &Path,
) -> Option<T> {
    if !entry.status.starts_with("released:") {
        return None;
    }
    let vcs = baseline.vcs.as_ref()?;
    let path = path.strip_prefix(&p.root).ok()?.to_str()?.replace('\\', "/");
    let text = crate::vcs::Backend::detect(&p.root)?.show(&p.root, &vcs.revision, &path)?;
    crate::yaml::from_str(&text).ok()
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
                if !matches(&item_text(item)?, &entry.hash) {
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
                if !doc_unchanged(p, baseline, &doc, entry)? {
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
                if !collection_unchanged(p, baseline, &c, entry)? {
                    diff.structural.push(format!("collection {id} changed"));
                }
            }
            Err(_) => diff.structural.push(format!("collection {id} deleted")),
        }
    }
    if matches!(baseline.scope, Scope::Repo) {
        for doc in doclib::list_documents(&p.root)? {
            if !baseline.docs.contains_key(&doc.id) {
                diff.structural.push(format!("document {} added", doc.id));
            }
        }
        for c in doclib::list_collections(&p.root)? {
            if !baseline.collections.contains_key(&c.id) {
                diff.structural.push(format!("collection {} added", c.id));
            }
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
                if !matches(&item_text(item)?, &entry.hash) {
                    problems.push(format!("{id}: content differs from baseline"));
                }
            }
        }
    }
    for (id, entry) in &baseline.docs {
        match Document::load(&p.root, id) {
            Ok(doc) => {
                if !doc_unchanged(p, baseline, &doc, entry)? {
                    problems.push(format!("document {id}: structure differs"));
                }
            }
            Err(_) => problems.push(format!("document {id}: missing")),
        }
    }
    for (id, entry) in &baseline.collections {
        match Collection::load(&p.root, id) {
            Ok(c) => {
                if !collection_unchanged(p, baseline, &c, entry)? {
                    problems.push(format!("collection {id}: differs"));
                }
            }
            Err(_) => problems.push(format!("collection {id}: missing")),
        }
    }
    Ok(problems)
}

/// Files of the project a baseline can restore, in the folder `dir`.
fn is_source(dir: &str, path: &str) -> bool {
    match dir {
        crate::store::ITEMS_DIR => path.ends_with(".md"),
        "tables" => crate::tables::is_loaded(path),
        _ => path.ends_with(".yaml"),
    }
}

/// Files under `dir` in the working tree, relative to the root.
fn current_files(root: &Path, dir: &str) -> Result<Vec<String>> {
    let mut out = Vec::new();
    // A link to a folder is never followed: what it leads to is not ours to
    // remove.
    let real_dir = |path: &Path| std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir());
    // Nor a link on the way to `dir`, such as `.tessagraph` itself.
    let mut top = root.to_path_buf();
    for part in Path::new(dir) {
        top.push(part);
        if !real_dir(&top) {
            return Ok(out);
        }
    }
    let mut stack = vec![top];
    while let Some(current) = stack.pop() {
        for entry in std::fs::read_dir(&current)? {
            let path = entry?.path();
            if real_dir(&path) {
                stack.push(path);
            } else if path.is_dir() {
                continue;
            } else if let Some(rel) = path.strip_prefix(root).ok().and_then(|p| p.to_str()) {
                out.push(rel.replace('\\', "/"));
            }
        }
    }
    out.sort();
    Ok(out)
}

/// What a restore does: paths checked out from the revision, and files removed
/// because they did not exist there. A checkout does not delete those.
#[derive(Default)]
struct RestorePlan {
    checkout: Vec<String>,
    remove: BTreeSet<String>,
}

/// Whole project: every folder present at the revision, additions removed.
fn plan_project(p: &Project, frozen: &BTreeMap<String, Vec<String>>) -> Result<RestorePlan> {
    let mut plan = RestorePlan::default();
    for (dir, files) in frozen {
        if !files.is_empty() {
            plan.checkout.push(dir.clone());
        }
        plan.remove.extend(
            current_files(&p.root, dir)?
                .into_iter()
                .filter(|path| is_source(dir, path) && !files.contains(path)),
        );
    }
    Ok(plan)
}

/// One document or collection: only the files of its own artefacts.
fn plan_scope(
    p: &Project,
    baseline: &Baseline,
    frozen: &BTreeMap<String, Vec<String>>,
    show: impl Fn(&str) -> Option<String>,
) -> Result<RestorePlan> {
    let mut plan = RestorePlan::default();
    let stem = |path: &str| -> String {
        let name = path.rsplit('/').next().unwrap_or(path);
        name.rsplit_once('.').map_or(name, |(s, _)| s).to_string()
    };
    let relative = |id: &str| -> Option<String> {
        let file = p.items.get(id)?.file.as_ref()?;
        Some(file.strip_prefix(&p.root).ok()?.to_str()?.replace('\\', "/"))
    };

    let mut missing: BTreeSet<&str> = baseline.items.keys().map(String::as_str).collect();
    let mut known: BTreeSet<String> = BTreeSet::new();
    for path in frozen.get(crate::store::ITEMS_DIR).into_iter().flatten() {
        let id = stem(path);
        known.insert(id.clone());
        if !missing.remove(id.as_str()) {
            continue;
        }
        if p.items.get(&id).is_some_and(|i| i.table) {
            bail!("`{id}` now lives in tables/: remove its row there before restoring");
        }
        // The file moved since: the old place wins, the item stays unique.
        plan.remove.extend(relative(&id).filter(|now| now != path));
        plan.checkout.push(path.clone());
    }
    // Rows as they are now, by table: a checkout replaces the whole file.
    let mut rows: BTreeMap<String, Vec<WorkItem>> = BTreeMap::new();
    for path in current_files(&p.root, "tables")? {
        if crate::tables::is_loaded(&path) {
            let text = std::fs::read_to_string(p.root.join(&path))?;
            rows.insert(path.clone(), crate::tables::parse(&path, &text)?);
        }
    }
    let in_scope = |item: &WorkItem| match &baseline.scope {
        Scope::Document(id) => item.doc.eq_ignore_ascii_case(id),
        _ => false,
    };
    for path in frozen.get("tables").into_iter().flatten() {
        if !crate::tables::is_loaded(path) {
            continue;
        }
        let text = show(path).with_context(|| format!("cannot read `{path}` at the frozen revision"))?;
        let ids: Vec<String> = crate::tables::parse(path, &text)?
            .into_iter()
            .map(|i| i.id)
            .collect();
        known.extend(ids.iter().cloned());
        if !ids.iter().any(|id| missing.contains(id.as_str())) {
            continue;
        }
        let added = rows.get(path).into_iter().flatten().filter(|i| !in_scope(i));
        if let Some(other) = ids
            .iter()
            .chain(added.map(|i| &i.id))
            .find(|id| !baseline.items.contains_key(*id))
        {
            bail!(
                "`{path}` also holds `{other}`, which is outside {}: restore a baseline of the whole project instead",
                baseline.scope.label()
            );
        }
        for id in &ids {
            missing.remove(id.as_str());
            if let Some((now, _)) = rows
                .iter()
                .find(|(now, items)| *now != path && items.iter().any(|i| i.id == *id))
            {
                bail!("`{id}` now lives in `{now}`: remove its row there before restoring");
            }
            // It became a Markdown file since: the old place wins.
            if p.items.get(id).is_some_and(|i| !i.table) {
                plan.remove.extend(relative(id));
            }
        }
        plan.checkout.push(path.clone());
    }
    if let Some(id) = missing.first() {
        bail!("`{id}` is in the baseline but not in its revision: nothing was restored");
    }

    for (dir, files) in frozen {
        let wanted = match dir.as_str() {
            crate::store::ITEMS_DIR | "tables" => continue,
            doclib::COLLECTIONS_DIR => &baseline.collections,
            _ => &baseline.docs,
        };
        plan.checkout
            .extend(files.iter().filter(|f| wanted.contains_key(&stem(f))).cloned());
    }

    // Items created since for this document. Those that existed elsewhere at
    // that time belong to someone else and stay.
    if let Scope::Document(id) = &baseline.scope {
        for item in p.items.values() {
            if item.doc.eq_ignore_ascii_case(id) && !known.contains(&item.id) {
                plan.remove.extend(relative(&item.id));
            }
        }
    }
    Ok(plan)
}

/// Restore the frozen artefacts from the VCS revision recorded at capture time.
///
/// This is a checkout, not a replay: the bytes come from git/jj, which is why
/// the artefacts live there. Refuses to run on a dirty tree unless `force`.
/// Only the scope of the baseline is touched. Returns the number of files
/// removed because they were created after the baseline.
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
    let backend = crate::vcs::Backend::detect(&p.root)
        .ok_or_else(|| anyhow::anyhow!("no VCS detected in {}", p.root.display()))?;
    let current = capture_vcs(&p.root);
    if !force {
        match &current {
            Some(current) if current.dirty => bail!(
                "working tree has uncommitted changes; commit or pass --force (restore would discard them)"
            ),
            // A branch without a commit, for instance: nothing says what
            // would be lost.
            None => bail!(
                "the state of the working tree cannot be read; commit or pass --force (restore could discard changes)"
            ),
            Some(_) => {}
        }
    }
    let legacy_docs = format!("{}/docs", crate::store::LEGACY_CONFIG_DIR);
    let mut frozen: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for dir in [
        crate::store::ITEMS_DIR,
        "tables",
        doclib::DOCS_DIR,
        legacy_docs.as_str(),
        doclib::COLLECTIONS_DIR,
    ] {
        let files = backend
            .list_dir(&p.root, &vcs.revision, dir)
            .with_context(|| format!("cannot read revision `{}` with {}", vcs.revision, vcs.system))?;
        frozen.insert(dir.to_string(), files);
    }

    // Decide everything before the first write.
    let plan = match &baseline.scope {
        Scope::Repo => plan_project(p, &frozen)?,
        _ => plan_scope(p, baseline, &frozen, |path| {
            backend.show(&p.root, &vcs.revision, path)
        })?,
    };
    if plan.checkout.is_empty() {
        bail!("nothing to restore at revision `{}`", vcs.revision);
    }
    for path in &plan.checkout {
        let output = backend
            .restore(&p.root, &vcs.revision, path)
            .with_context(|| format!("cannot run {} — is it installed?", vcs.system))?;
        if !output.status.success() {
            bail!(
                "{} could not restore `{path}`, the restore is incomplete:\n{}",
                vcs.system,
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
    }

    let mut removed = 0usize;
    for path in &plan.remove {
        let path = p.root.join(path);
        // jj restores deletions on its own.
        if path.exists() {
            std::fs::remove_file(&path)
                .with_context(|| format!("cannot remove {}, created after the baseline", path.display()))?;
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

    fn git(root: &Path, args: &[&str]) {
        let out = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@local"])
            .args(args)
            .current_dir(root)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// Committed project: REQ-0001 in the SRS, TC-0001 in the STP, one table.
    /// The digest that 0.1 wrote.
    fn sha256(text: String) -> String {
        use sha2::{Digest, Sha256};
        Sha256::digest(text.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    fn committed(tag: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("tsg-restore-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let p = Project::init(&root, "Test", "TST").unwrap();
        for (id, kind, doc) in [
            ("REQ-0001", crate::model::Kind::Requirement(), "SRS"),
            ("TC-0001", crate::model::Kind::Testcase(), "STP"),
        ] {
            let mut item = WorkItem::new(id, kind, "frozen");
            item.doc = doc.into();
            p.save(&item).unwrap();
        }
        let p = Project::load(&root).unwrap();
        for doc in ["SRS", "STP"] {
            Document::from_project(&p, doc).unwrap().save(&root).unwrap();
        }
        std::fs::create_dir_all(root.join("tables")).unwrap();
        std::fs::write(
            root.join("tables/io.csv"),
            "id,kind,title\nIO-0001,signal,frozen\n",
        )
        .unwrap();
        git(&root, &["init", "-q"]);
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-qm", "one"]);
        root
    }

    /// Everything moves after the baseline: edits, additions, a new document.
    fn moved_on(root: &Path) -> Project {
        for (file, from, to) in [
            ("items/REQ-0001.md", "frozen", "edited"),
            ("items/TC-0001.md", "frozen", "edited"),
            ("tables/io.csv", "frozen", "edited"),
            (".tessagraph/docs/SRS.yaml", "title: ", "title: New "),
        ] {
            let text = std::fs::read_to_string(root.join(file)).unwrap();
            std::fs::write(root.join(file), text.replacen(from, to, 1)).unwrap();
        }
        let p = Project::load(root).unwrap();
        for (id, doc) in [("REQ-0002", "SRS"), ("REQ-0003", "OTHER")] {
            let mut item = WorkItem::new(id, crate::model::Kind::Requirement(), "added");
            item.doc = doc.into();
            p.save(&item).unwrap();
        }
        std::fs::write(root.join(".tessagraph/docs/NEW.yaml"), "id: NEW\ntitle: New\n").unwrap();
        git(root, &["add", "-A"]);
        git(root, &["commit", "-qm", "two"]);
        Project::load(root).unwrap()
    }

    /// `doc release` and `collection release` write into the files the baseline
    /// has just frozen.
    fn release_all(root: &Path, baseline: &Baseline) {
        let release = Release {
            revision: 1,
            baseline: baseline.name.clone(),
            date: baseline.created.clone(),
        };
        let mut doc = Document::load(root, "SRS").unwrap();
        doc.release = Some(release.clone());
        doc.save(root).unwrap();
        let mut c = Collection::load(root, "C1").unwrap();
        c.release = Some(release);
        c.save(root).unwrap();
    }

    fn committed_with_collection(tag: &str) -> PathBuf {
        let root = committed(tag);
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
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-qm", "collection"]);
        root
    }

    #[test]
    fn a_release_does_not_break_the_baseline_it_names() {
        let root = committed_with_collection("release");
        let p = Project::load(&root).unwrap();
        for scope in [
            Scope::Repo,
            Scope::Document("SRS".into()),
            Scope::Collection("C1".into()),
        ] {
            let b = create(&p, "b", scope).unwrap();
            release_all(&root, &b);
            assert_eq!(verify(&p, &b).unwrap(), Vec::<String>::new());
            assert!(diff(&p, &b).unwrap().is_empty());
        }

        let b = create(&p, "b", Scope::Repo).unwrap();
        let mut doc = Document::load(&root, "SRS").unwrap();
        doc.title = "Another title".into();
        doc.save(&root).unwrap();
        let mut c = Collection::load(&root, "C1").unwrap();
        c.title = "Another title".into();
        c.save(&root).unwrap();
        assert_eq!(
            verify(&p, &b).unwrap(),
            ["document SRS: structure differs", "collection C1: differs"]
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 0.1 counted the previous release in its digests.
    #[test]
    fn a_baseline_of_the_first_version_survives_the_next_release() {
        let root = committed_with_collection("release-old");
        let p = Project::load(&root).unwrap();
        release_all(&root, &create(&p, "first", Scope::Repo).unwrap());
        git(&root, &["commit", "-qam", "first release"]);

        let mut b = create(&p, "second", Scope::Repo).unwrap();
        let doc = Document::load(&root, "SRS").unwrap();
        b.docs.get_mut("SRS").unwrap().hash = sha256(doc_text(&doc, doc.release.clone()).unwrap());
        let c = Collection::load(&root, "C1").unwrap();
        b.collections.get_mut("C1").unwrap().hash = sha256(collection_text(&c, c.release.clone()).unwrap());
        // No history is needed as long as nothing has changed.
        let alone = Baseline {
            vcs: None,
            ..b.clone()
        };
        assert_eq!(verify(&p, &alone).unwrap(), Vec::<String>::new());
        release_all(&root, &b);
        git(&root, &["commit", "-qam", "second release"]);
        assert_eq!(verify(&p, &b).unwrap(), Vec::<String>::new());

        let mut doc = Document::load(&root, "SRS").unwrap();
        doc.title = "Another title".into();
        doc.save(&root).unwrap();
        assert_eq!(verify(&p, &b).unwrap(), ["document SRS: structure differs"]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_project_restore_brings_everything_back() {
        let root = committed("repo");
        let b = create(&Project::load(&root).unwrap(), "b", Scope::Repo).unwrap();
        let p = moved_on(&root);
        let d = diff(&p, &b).unwrap();
        assert!(d.structural.iter().any(|s| s == "document NEW added"), "{d:?}");
        assert_eq!(restore(&p, &b, false).unwrap(), 3);
        let p = Project::load(&root).unwrap();
        assert!(diff(&p, &b).unwrap().is_empty(), "{:?}", diff(&p, &b));
        assert!(verify(&p, &b).unwrap().is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_document_restore_leaves_the_rest_alone() {
        let root = committed("doc");
        let b = create(&Project::load(&root).unwrap(), "b", Scope::Document("SRS".into())).unwrap();
        let p = moved_on(&root);
        assert_eq!(restore(&p, &b, false).unwrap(), 1);
        let p = Project::load(&root).unwrap();
        assert_eq!(p.items["REQ-0001"].title, "frozen");
        assert_eq!(p.items["TC-0001"].title, "edited");
        assert_eq!(p.items["IO-0001"].title, "edited");
        assert!(!p.items.contains_key("REQ-0002"));
        assert!(p.items.contains_key("REQ-0003"));
        assert!(root.join(".tessagraph/docs/NEW.yaml").exists());
        assert!(verify(&p, &b).unwrap().is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The table held one SRS row at capture time.
    fn with_table_baseline(tag: &str) -> (PathBuf, Baseline) {
        let root = committed(tag);
        std::fs::write(
            root.join("tables/io.csv"),
            "id,kind,title,doc\nIO-0001,signal,frozen,SRS\n",
        )
        .unwrap();
        git(&root, &["commit", "-qam", "row"]);
        let b = create(&Project::load(&root).unwrap(), "b", Scope::Document("SRS".into())).unwrap();
        (root, b)
    }

    #[test]
    fn a_document_restore_never_takes_the_rows_of_another() {
        let (root, b) = with_table_baseline("rows");
        let table = root.join("tables/io.csv");
        let rows = "id,kind,title,doc\nIO-0001,signal,edited,SRS\nIO-0002,signal,new,SRS\n";
        let more = format!("{rows}IO-0003,signal,theirs,STP\n");
        std::fs::write(&table, &more).unwrap();
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-qm", "rows"]);
        let error = restore(&Project::load(&root).unwrap(), &b, false).unwrap_err();
        assert!(error.to_string().contains("IO-0003"), "{error:#}");
        assert_eq!(std::fs::read_to_string(&table).unwrap(), more);
        // Rows added for the same document go, like its other additions.
        std::fs::write(&table, rows).unwrap();
        git(&root, &["commit", "-qam", "own rows"]);
        restore(&Project::load(&root).unwrap(), &b, false).unwrap();
        let p = Project::load(&root).unwrap();
        assert_eq!(p.items["IO-0001"].title, "frozen");
        assert!(!p.items.contains_key("IO-0002"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_row_that_moved_since_is_not_defined_twice() {
        let (root, b) = with_table_baseline("moved-row");
        std::fs::remove_file(root.join("tables/io.csv")).unwrap();
        let text = "---\nid: IO-0001\nkind: signal\ntitle: edited\ndoc: SRS\n---\n";
        std::fs::write(root.join("items/IO-0001.md"), text).unwrap();
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-qm", "to markdown"]);
        restore(&Project::load(&root).unwrap(), &b, false).unwrap();
        assert_eq!(Project::load(&root).unwrap().items["IO-0001"].title, "frozen");
        // To another table: refused before anything is written.
        git(&root, &["checkout", "-q", "HEAD~1", "--", "."]);
        std::fs::remove_file(root.join("tables/io.csv")).unwrap();
        std::fs::write(
            root.join("tables/other.csv"),
            "id,kind,title,doc\nIO-0001,signal,x,SRS\n",
        )
        .unwrap();
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-qm", "to another table"]);
        let error = restore(&Project::load(&root).unwrap(), &b, false).unwrap_err();
        assert!(error.to_string().contains("tables/other.csv"), "{error:#}");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_restore_removes_nothing_behind_a_link() {
        let root = committed("link");
        let b = create(&Project::load(&root).unwrap(), "b", Scope::Repo).unwrap();
        let outside = root.with_extension("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("kept.yaml"), "id: X\ntitle: X\n").unwrap();
        std::fs::write(outside.join("REQ-0099.md"), "not ours").unwrap();
        for dir in ["items", ".tessagraph/docs"] {
            std::os::unix::fs::symlink(&outside, root.join(dir).join("linked")).unwrap();
        }
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-qm", "links"]);
        let p = Project::load(&root).unwrap();
        assert_eq!(p.items.len(), 3, "linked folders are not loaded");
        restore(&p, &b, false).unwrap();
        assert!(outside.join("kept.yaml").is_file());
        assert!(outside.join("REQ-0099.md").is_file());
        std::fs::remove_dir_all(&outside).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_configuration_folder_is_not_searched() {
        let root = committed("linked-config");
        let outside = root.with_extension("outside");
        std::fs::rename(root.join(".tessagraph"), &outside).unwrap();
        std::os::unix::fs::symlink(&outside, root.join(".tessagraph")).unwrap();
        assert!(root.join(doclib::DOCS_DIR).is_dir());
        assert!(current_files(&root, doclib::DOCS_DIR).unwrap().is_empty());
        assert!(!current_files(&root, "items").unwrap().is_empty());
        std::fs::remove_dir_all(&outside).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_restore_on_a_branch_without_a_commit_needs_force() {
        let root = committed("orphan");
        let p = Project::load(&root).unwrap();
        let b = create(&p, "b", Scope::Repo).unwrap();
        git(&root, &["checkout", "-q", "--orphan", "blank"]);
        let error = restore(&p, &b, false).unwrap_err().to_string();
        assert!(error.contains("cannot be read"), "{error}");
        restore(&p, &b, true).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
    }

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
        assert_eq!(hash_item(&item).unwrap().len(), 96);
    }

    /// Every entry of a baseline written by 0.1 holds a SHA-256 digest.
    #[test]
    fn a_baseline_of_the_first_version_still_verifies() {
        let root = committed("sha256");
        let p = Project::load(&root).unwrap();
        let mut b = create(&p, "old", Scope::Repo).unwrap();
        for (id, entry) in &mut b.items {
            entry.hash = sha256(p.items[id].to_text().unwrap());
        }
        for (id, entry) in &mut b.docs {
            let doc = Document::load(&root, id).unwrap();
            entry.hash = sha256(crate::yaml::to_string(&doc).unwrap());
        }
        assert!(!b.items.is_empty() && !b.docs.is_empty());
        assert_eq!(verify(&p, &b).unwrap(), Vec::<String>::new());
        assert!(diff(&p, &b).unwrap().is_empty());

        let p = moved_on(&root);
        assert!(!verify(&p, &b).unwrap().is_empty());
        assert!(!diff(&p, &b).unwrap().changed.is_empty());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The first `accepted` of a link is no drift, whichever digest is recorded.
    #[test]
    fn recording_what_a_link_relies_on_is_no_drift() {
        let root = committed("accepted");
        let mut p = Project::load(&root).unwrap();
        let mut test = p.items["TC-0001"].clone();
        test.links.push(crate::model::Link::new("verifies", "REQ-0001"));
        p.items.insert(test.id.clone(), test.clone());
        let new = create(&p, "new", Scope::Repo).unwrap();
        let mut old = new.clone();
        old.items.get_mut("TC-0001").unwrap().hash = sha256(test.to_text().unwrap());

        test.links[0].accepted = Some(crate::model::Accepted::of(&p.items["REQ-0001"]));
        p.items.insert(test.id.clone(), test.clone());
        for b in [&new, &old] {
            assert_eq!(verify(&p, b).unwrap(), Vec::<String>::new());
            assert!(diff(&p, b).unwrap().is_empty());
        }

        test.links[0].to = "IO-0001".into();
        p.items.insert(test.id.clone(), test);
        for b in [&new, &old] {
            assert_eq!(verify(&p, b).unwrap().len(), 1);
        }
        std::fs::remove_dir_all(&root).unwrap();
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
