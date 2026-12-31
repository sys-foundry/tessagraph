//! Repository access: load, create and mutate the item tree.
//!
//! There is no database. The repository *is* the filesystem: one Markdown file
//! per item, which makes every change a reviewable diff in git or jj.

use anyhow::{bail, Context, Result};
use rayon::prelude::*;
use std::fs;
use std::path::{Path, PathBuf};

use crate::config::{default_config, Config, DocDef};
use crate::model::{Kind, Status, WorkItem};

pub const CONFIG_DIR: &str = ".tessagraph";
/// Folder of the projects created before the current name.
pub const LEGACY_CONFIG_DIR: &str = ".almcraft";

/// v0.1.0 — rebranding: the canonical project folder is `.tessagraph/`;
/// READ with automatic fallback to `.almcraft/` (existing projects and
/// examples — no forced migration). Writes (`init`) create the
/// dossier canonique.
pub fn config_dir(root: &Path) -> PathBuf {
    let modern = root.join(CONFIG_DIR);
    let legacy = root.join(LEGACY_CONFIG_DIR);
    // The canonical folder only counts when it carries a `config.yaml`;
    // otherwise legacy fallback — including when an EMPTY `.tessagraph` was
    // created by patching the index (`Index::sync` creates the default folder).
    if modern.join("config.yaml").is_file() || !legacy.is_dir() {
        modern
    } else {
        legacy
    }
}
pub const TEMPLATES_DIR: &str = "templates";
pub const ITEMS_DIR: &str = "items";
pub const BUILD_DIR: &str = ".tessagraph/build";
pub const BASELINES_DIR: &str = ".tessagraph/baselines";

/// Items per shard directory in `layout: shard` (5000 keeps git trees shallow
/// and `readdir` cheap while limiting directory count to a few hundred per kind).
pub const SHARD_SIZE: u64 = 5000;

pub const TPL_SPEC: &str = include_str!("../../../templates/spec.typ");
pub const TPL_TESTREPORT: &str = include_str!("../../../templates/testreport.typ");
pub const TPL_RISK: &str = include_str!("../../../templates/risk.typ");
pub const TPL_TRACEABILITY: &str = include_str!("../../../templates/traceability.typ");
pub const TPL_LIB: &str = include_str!("../../../templates/tessagraph.typ");
pub const TPL_DOSSIER: &str = include_str!("../../../templates/dossier.typ");

/// Items by identifier. A copy shares what it does not change, so a version of
/// a large project costs what the edit costs, not what the project weighs.
pub type Items = imbl::OrdMap<String, WorkItem>;

#[derive(Debug, Clone)]
pub struct Project {
    pub root: PathBuf,
    pub config: Config,
    pub schema: crate::schema::Schema,
    pub items: Items,
}

/// What a new item is made of; its identifiers are chosen when it is created.
#[derive(Debug, Default)]
pub struct NewItem {
    pub title: String,
    pub doc: String,
    pub section: String,
    pub owner: String,
    pub context: String,
    pub attrs: Vec<(String, String)>,
}

/// The right to create items, until it is dropped.
#[derive(Debug)]
pub struct Lock {
    _file: fs::File,
    /// One more at each holder: who finds the turn that follows its own knows
    /// that nobody created an item in between.
    pub turn: u64,
}

fn lock_path(root: &Path) -> PathBuf {
    config_dir(root).join("build").join("new-item.lock")
}

/// A project after some of its files moved, and the items that differ.
#[derive(Debug)]
pub struct Step {
    pub project: Project,
    pub changed: Vec<String>,
    pub removed: Vec<String>,
}

/// What git leaves out of a new project: what is built, and the index, which
/// also holds the comments and the approvals of this machine.
const GITIGNORE: &str = "target/\nout/\n.tessagraph/build/\n.tessagraph/index.sqlite*\n";

impl Project {
    pub fn config_path(root: &Path) -> PathBuf {
        config_dir(root).join("config.yaml")
    }

    pub fn items_dir(root: &Path) -> PathBuf {
        root.join(ITEMS_DIR)
    }

    pub fn load(root: impl AsRef<Path>) -> Result<Project> {
        let root = root
            .as_ref()
            .canonicalize()
            .unwrap_or_else(|_| root.as_ref().to_path_buf());
        let config = Self::load_config(&root)?;
        let mut items = Items::new();
        for item in read_items(&item_files(&Self::items_dir(&root), true)?)? {
            let file = item.file.clone().unwrap_or_default();
            if let Some(twice) = items.insert(item.id.clone(), item) {
                bail!(
                    "duplicate id `{}` (second definition in {})",
                    twice.id,
                    file.display()
                );
            }
        }
        insert_rows(&mut items, crate::tables::load_items(&root)?)?;

        let mut schema = crate::schema::Schema::load(&root, &config)?;
        // Always adopt: a customised metamodel must not reject attributes
        // that already exist in the repository. Adoption only ever *adds*,
        // and the editor shows what was adopted.
        schema.adopt_observed(items.values());
        Ok(Project {
            root,
            config,
            schema,
            items,
        })
    }

    /// `config.yaml` alone.
    pub fn load_config(root: &Path) -> Result<Config> {
        let path = Self::config_path(root);
        let text = fs::read_to_string(&path).with_context(|| {
            format!(
                "no Tessagraph project at {} (missing {}) — run `tessagraph init`",
                root.display(),
                path.display()
            )
        })?;
        crate::config::check_format(&text).with_context(|| format!("cannot open {}", root.display()))?;
        crate::yaml::from_str(&text).with_context(|| format!("invalid config {}", path.display()))
    }

    /// This project once the item files `written` are read again and the files
    /// `gone` are forgotten. With `settings`, the configuration, the metamodel
    /// and the tables are read again too. The other files are not looked at.
    ///
    /// What `load` would refuse is refused here as well. An attribute or a
    /// relation that no item uses any more stays in the metamodel until the
    /// settings are read again.
    pub fn step(&self, written: &[PathBuf], gone: &[PathBuf], settings: bool) -> Result<Step> {
        let mut items = self.items.clone();
        let mut touched = std::collections::BTreeSet::new();
        for path in gone {
            let id = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
            if items.get(id).is_some_and(|i| i.file.as_ref() == Some(path)) {
                items.remove(id);
                touched.insert(id.to_string());
            }
        }
        if settings {
            for row in self.items.values().filter(|i| i.table) {
                items.remove(&row.id);
                touched.insert(row.id.clone());
            }
        }
        for item in read_items(written)? {
            if items.get(&item.id).is_some_and(|i| i.file != item.file) {
                bail!("duplicate id `{}`", item.id);
            }
            touched.insert(item.id.clone());
            items.insert(item.id.clone(), item);
        }
        let (config, mut schema) = if settings {
            let rows = crate::tables::load_items(&self.root)?;
            touched.extend(rows.iter().map(|row| row.id.clone()));
            insert_rows(&mut items, rows)?;
            let config = Self::load_config(&self.root)?;
            let schema = crate::schema::Schema::load(&self.root, &config)?;
            (config, schema)
        } else {
            (self.config.clone(), self.schema.clone())
        };
        let (mut changed, mut removed) = (Vec::new(), Vec::new());
        for id in touched {
            match (self.items.get(&id), items.get(&id)) {
                (Some(_), None) => removed.push(id),
                (old, new) if old != new => changed.push(id),
                _ => {}
            }
        }
        if settings {
            schema.adopt_observed(items.values());
        } else {
            schema.adopt_observed(changed.iter().filter_map(|id| items.get(id)));
        }
        let root = self.root.clone();
        Ok(Step {
            project: Project {
                root,
                config,
                schema,
                items,
            },
            changed,
            removed,
        })
    }

    /// Give a new item its identifiers and write its file. Hold `lock` around
    /// it. The context of the item decides its identifier, that of its document
    /// is the default.
    pub fn create(&self, kind: Kind, new: NewItem) -> Result<WorkItem> {
        let own = new.context.trim().to_ascii_uppercase();
        let context = if own.is_empty() {
            self.doc_context(&new.doc).to_ascii_uppercase()
        } else {
            own.clone()
        };
        let mut item = WorkItem::new(self.next_id(kind, &context), kind, new.title);
        item.pid = self.next_pid();
        item.context = own;
        item.doc = new.doc;
        item.section = new.section;
        item.owner = new.owner;
        item.attrs = new.attrs.into_iter().collect();
        self.save_new(&item)?;
        Ok(item)
    }

    /// Create a new repository skeleton. Refuses to overwrite an existing one.
    pub fn init(root: impl AsRef<Path>, name: &str, key: &str) -> Result<Project> {
        let root = root.as_ref().to_path_buf();
        let config_path = Self::config_path(&root);
        if config_path.exists() {
            bail!("{} is already an Tessagraph project", root.display());
        }
        fs::create_dir_all(root.join(CONFIG_DIR).join("baselines"))?;
        fs::create_dir_all(Self::items_dir(&root))?;
        fs::create_dir_all(root.join(TEMPLATES_DIR))?;
        fs::create_dir_all(root.join("out"))?;

        let config = default_config(name, key);
        let yaml = crate::yaml::to_string(&config).context("cannot serialize config")?;
        let header = "# Tessagraph project configuration — versioned with the requirements.\n\
             # `prefixes`: id namespace per kind.\n\
             # `workflow`: legal state transitions.\n\
             # `links`: traceability vocabulary (source kind -> target kind).\n\
             # `required_attrs`: attributes enforced by `tessagraph check`.\n\n"
            .to_string();
        write_atomic(&config_path, format!("{header}{yaml}").as_bytes())?;

        install_templates(&root)?;

        if !root.join(".gitignore").exists() {
            write_atomic(&root.join(".gitignore"), GITIGNORE.as_bytes())?;
        }

        Project::load(&root)
    }

    /// Where an item lives: the file it was loaded from, or the place the
    /// layout gives to a new one. With `layout: shard` the tree is bucketed so a
    /// million artefacts never sit in one directory (filesystem and `ls` both
    /// degrade, and git needs the tree shape to stay shallow).
    pub fn item_path(&self, id: &str) -> PathBuf {
        if let Some(file) = self.items.get(id).and_then(|i| i.file.clone()) {
            return file;
        }
        let dir = Self::items_dir(&self.root);
        if !self.config.sharded() {
            return dir.join(format!("{id}.md"));
        }
        let prefix = id.split('-').next().unwrap_or("ITEM");
        let number: u64 = id.rsplit('-').next().and_then(|n| n.parse().ok()).unwrap_or(0);
        dir.join(prefix)
            .join(format!("{:03}", number / SHARD_SIZE))
            .join(format!("{id}.md"))
    }

    pub fn get(&self, id: &str) -> Result<&WorkItem> {
        self.items
            .get(id)
            .with_context(|| format!("no item `{id}` in this project"))
    }

    pub fn get_mut(&mut self, id: &str) -> Result<&mut WorkItem> {
        self.items
            .get_mut(id)
            .with_context(|| format!("no item `{id}` in this project"))
    }

    /// Write an item back to disk.
    ///
    /// When the file already exists, only the front-matter blocks whose value
    /// actually changed are rewritten (`text::patch_preserving`): comments,
    /// key order and foreign keys survive, and the diff stays minimal.
    ///
    /// An item declared in `tables/` is refused: writing a Markdown file would
    /// define it twice and make the project unloadable.
    pub fn save(&self, item: &WorkItem) -> Result<()> {
        self.refuse_table(&item.id, item.table)?;
        let path = self.item_path(&item.id);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let rendered = match fs::read_to_string(&path) {
            Ok(existing) => crate::text::patch_preserving(&existing, item).or_else(|_| item.to_text())?,
            Err(_) => item.to_text()?,
        };
        write_atomic(&path, rendered.as_bytes()).with_context(|| format!("cannot write item {}", item.id))
    }

    /// Write an item that does not exist yet. A file that took its place in the
    /// meantime is an error, never replaced.
    pub fn save_new(&self, item: &WorkItem) -> Result<()> {
        self.refuse_table(&item.id, item.table)?;
        let path = self.item_path(&item.id);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        publish_new(&path, item.to_text()?.as_bytes(), false, place_new)
            .with_context(|| format!("cannot create item {}", item.id))
    }

    /// Every `.md` file under `items/`, in a stable order. Recursive by
    /// default so sharded repositories load exactly like flat ones.
    pub fn all_paths(&self) -> Result<Vec<PathBuf>> {
        item_files(&Self::items_dir(&self.root), true)
    }

    fn refuse_table(&self, id: &str, table: bool) -> Result<()> {
        if table || self.items.get(id).is_some_and(|i| i.table) {
            bail!("`{id}` is declared in tables/: edit its source file there");
        }
        Ok(())
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        self.refuse_table(id, false)?;
        let path = self.item_path(id);
        if path.exists() {
            fs::remove_file(&path)?;
        }
        Ok(())
    }

    /// Next free id for a kind, e.g. `REQ-0007`. Scans the tree, so it stays
    /// correct after merges — no central counter to conflict on.
    /// Mint the next identifier for a type, optionally scoped by a context
    /// trigram taken from the owning document's attributes: `REQ-AEB-0001`.
    /// The counter is per (prefix, context) pair, so two contexts never
    /// contend for the same number.
    pub fn next_id(&self, kind: Kind, context: &str) -> String {
        let prefix = self.config.prefix(kind);
        let ctx = context.trim().to_ascii_uppercase();
        let ctx: String = ctx.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        let head = if ctx.is_empty() {
            format!("{prefix}-")
        } else {
            format!("{prefix}-{ctx}-")
        };
        let mut max = 0u32;
        let retired = self.retired();
        // The identifiers that start alike follow each other.
        let taken = self.items.range(head.clone()..).map(|(id, _)| id);
        let taken = taken.take_while(|id| id.starts_with(&head));
        for id in taken.chain(retired.iter().map(|i| &i.id)) {
            if let Some(rest) = id.strip_prefix(&head) {
                if let Ok(n) = rest.parse::<u32>() {
                    max = max.max(n);
                }
            }
        }
        if ctx.is_empty() {
            format!("{prefix}-{:04}", max + 1)
        } else {
            format!("{prefix}-{ctx}-{:04}", max + 1)
        }
    }

    /// Items kept in `trash/`. Their identifiers stay taken: a link to one of
    /// them must never lead to another item, and it can still be restored.
    fn retired(&self) -> Vec<WorkItem> {
        let trash = self.root.join("trash");
        let mut out = Vec::new();
        for path in item_files(&trash.join("item"), true).unwrap_or_default() {
            let item = fs::read_to_string(&path)
                .ok()
                .and_then(|text| WorkItem::parse(&text).ok());
            // Even unreadable, the file still holds its identifier.
            let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
            out.push(item.unwrap_or_else(|| WorkItem::new(name, Kind::Requirement(), "")));
        }
        for entry in fs::read_dir(trash.join("table")).into_iter().flatten().flatten() {
            let source = entry.path().display().to_string();
            if crate::tables::is_table(&source) {
                let rows = fs::read_to_string(entry.path())
                    .ok()
                    .and_then(|text| crate::tables::parse(&source, &text).ok());
                out.extend(rows.into_iter().flatten());
            }
        }
        out
    }

    /// Hold this while an identifier is chosen and its item written: two
    /// processes that read the same tree would choose the same one. The lock
    /// ends with the returned value.
    pub fn lock(root: &Path) -> Result<Lock> {
        use std::io::{Seek, Write};
        let path = lock_path(root);
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        // Never emptied: the file may be open in the process that holds it.
        let mut file = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(&path)
            .with_context(|| format!("cannot open {}", path.display()))?;
        match file.lock() {
            // Some network file systems have no locks. `save_new` still never
            // replaces an item, and `check` reports a `pid` given twice.
            Err(e) if e.kind() != std::io::ErrorKind::Unsupported => {
                return Err(e).with_context(|| format!("cannot lock {}", path.display()));
            }
            _ => {}
        }
        let turn = Self::lock_turn(root) + 1;
        file.rewind()?;
        write!(file, "{turn:020}").with_context(|| format!("cannot write {}", path.display()))?;
        Ok(Lock { _file: file, turn })
    }

    /// Turn of the last holder of `lock`, 0 before the first one.
    pub fn lock_turn(root: &Path) -> u64 {
        let text = fs::read_to_string(lock_path(root)).unwrap_or_default();
        text.trim().parse().unwrap_or_default()
    }

    /// Next project-global identifier: `PR-0001`, widening past the declared
    /// width instead of ever reusing or truncating a number.
    pub fn next_pid(&self) -> String {
        let prefix = self.config.id_prefix().to_string();
        let head = format!("{prefix}-");
        let mut max = 0u64;
        for item in self.items.values().chain(&self.retired()) {
            if let Some(rest) = item.pid.strip_prefix(&head) {
                if let Ok(n) = rest.parse::<u64>() {
                    max = max.max(n);
                }
            }
        }
        self.pid(max + 1)
    }

    /// The project identifier that carries a number.
    pub fn pid(&self, number: u64) -> String {
        let width = self.config.id_width.max(1);
        format!("{}-{number:0width$}", self.config.id_prefix())
    }

    /// The counter part of a project identifier (`PR-10000` → `10000`).
    pub fn pid_number(pid: &str) -> String {
        pid.rsplit('-').next().unwrap_or("").to_string()
    }

    /// Context trigram declared by a document (attribute `context`).
    pub fn doc_context(&self, doc_id: &str) -> String {
        match self.config.doc(doc_id) {
            Some(doc) => crate::docspec::DocSpec::load_or_default(&self.root, doc)
                .attr("context")
                .to_string(),
            None => String::new(),
        }
    }

    pub fn by_kind(&self, kind: Kind) -> Vec<&WorkItem> {
        self.items.values().filter(|i| i.kind == kind).collect()
    }

    pub fn by_status(&self, status: Status) -> Vec<&WorkItem> {
        self.items.values().filter(|i| i.status == status).collect()
    }

    /// Items that belong to a document: explicit `doc` field first, then kind
    /// membership as the default routing rule.
    fn ord_key(i: &WorkItem) -> (u8, u64) {
        match i.attrs.get("ord").and_then(|v| v.trim().parse::<u64>().ok()) {
            Some(v) => (0, v),
            None => (1, 0),
        }
    }

    /// Relations that trace `from` to `to`, in the vocabulary in force: the
    /// project's own `schema.yaml` when there is one, `config.yaml` otherwise.
    /// Relations merely observed in the files declare nothing and are left out.
    pub fn rels_between(&self, from: Kind, to: Kind) -> Vec<&str> {
        if !self.schema.customised {
            return self.config.rels_between(from, to);
        }
        self.schema
            .links
            .iter()
            .filter(|l| !self.schema.adopted.contains(&l.id) && l.allows(&from, &to))
            .map(|l| l.id.as_str())
            .collect()
    }

    /// Relations that prove a verification between `from` and `to`. A relation
    /// open on both ends (`relates_to`) says nothing about verification.
    pub fn proof_rels(&self, from: Kind, to: Kind) -> Vec<&str> {
        self.rels_between(from, to)
            .into_iter()
            .filter(|rel| {
                !self.schema.customised
                    || self
                        .schema
                        .link(rel)
                        .is_some_and(|l| !(l.from.is_empty() && l.to.is_empty()))
            })
            .collect()
    }

    pub fn doc_items(&self, doc: &DocDef) -> Vec<&WorkItem> {
        self.doc_items_among(doc, self.items.values())
    }

    /// `doc_items`, when the items that may belong to the document are known.
    pub fn doc_items_among<'a>(
        &self,
        doc: &DocDef,
        among: impl Iterator<Item = &'a WorkItem>,
    ) -> Vec<&'a WorkItem> {
        let mut items: Vec<&WorkItem> = among
            .filter(|i| doc.holds(i))
            .filter(|i| i.status != Status::Obsolete)
            .collect();
        // SPIKE-55: manual order — the `ord` attribute (integer) sorts before
        // the id; without `ord`, historical behavior (sort by id).
        items.sort_by(|a, b| {
            (section_key(&a.section), Self::ord_key(a), a.id.as_str()).cmp(&(
                section_key(&b.section),
                Self::ord_key(b),
                b.id.as_str(),
            ))
        });
        items
    }

    pub fn build_dir(&self) -> PathBuf {
        // v0.1.0 — follows the effective config folder (fallback `.almcraft/`
        // for existing projects: artifacts stay grouped).
        config_dir(&self.root).join("build")
    }

    pub fn baselines_dir(&self) -> PathBuf {
        config_dir(&self.root).join("baselines")
    }

    pub fn templates_dir(&self) -> PathBuf {
        self.root.join(TEMPLATES_DIR)
    }
}

/// Write the bundled Typst templates into the project. They are plain files so
/// a project can restyle its own documents without recompiling Tessagraph.
pub fn install_templates(root: &Path) -> Result<()> {
    let dir = root.join(TEMPLATES_DIR);
    fs::create_dir_all(&dir)?;
    for (name, body) in [
        ("tessagraph.typ", TPL_LIB),
        ("spec.typ", TPL_SPEC),
        ("testreport.typ", TPL_TESTREPORT),
        ("risk.typ", TPL_RISK),
        ("traceability.typ", TPL_TRACEABILITY),
        ("dossier.typ", TPL_DOSSIER),
    ] {
        write_atomic(&dir.join(name), body.as_bytes())
            .with_context(|| format!("cannot write template {name}"))?;
    }
    Ok(())
}

/// Collect item files. Depth is unbounded: `items/REQ/000/REQ-0001.md` and
/// `items/REQ-0001.md` are both valid. Links to folders are not followed: they
/// lead to another project, or to items already listed.
pub fn item_files(dir: &Path, _recursive: bool) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    if !dir.is_dir() {
        return Ok(out);
    }
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        for entry in fs::read_dir(&current)? {
            let entry = entry?;
            let path = entry.path();
            let Ok(kind) = fs::metadata(&path) else {
                continue;
            };
            if kind.is_dir() {
                if !entry.file_type()?.is_symlink() {
                    stack.push(path);
                }
            } else if path.extension().and_then(|e| e.to_str()) == Some("md") {
                out.push(path);
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Items of these files, read on every core.
fn read_items(paths: &[PathBuf]) -> Result<Vec<WorkItem>> {
    paths.par_iter().map(|path| WorkItem::from_path(path)).collect()
}

/// Tabular items (`tables/*.csv|*.toml`) are normal items, at the same rank as
/// the `.md` files (traceability, search, documents).
fn insert_rows(items: &mut Items, rows: Vec<WorkItem>) -> Result<()> {
    for row in rows {
        if let Some(twice) = items.insert(row.id.clone(), row) {
            bail!(
                "duplicate id `{}` (defined twice in tables/ or shadowing a Markdown item)",
                twice.id
            );
        }
    }
    Ok(())
}

/// Sort key for section labels like "3.10 Braking" (numeric aware).
pub fn section_key(section: &str) -> (Vec<u32>, String) {
    let mut numbers = Vec::new();
    let mut rest = section.trim();
    loop {
        let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
        if digits.is_empty() {
            break;
        }
        numbers.push(digits.parse().unwrap_or(u32::MAX));
        rest = &rest[digits.len()..];
        if let Some(after) = rest.strip_prefix('.') {
            rest = after;
        } else {
            break;
        }
    }
    (numbers, section.to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Status;

    /// Unique temporary root: every project starts clean.
    fn racine(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("tsg-store-{tag}-{nanos}"))
    }

    #[test]
    fn a_new_item_never_replaces_another() {
        let root = racine("save-new");
        let p = Project::init(&root, "Test", "TST").unwrap();
        // Two processes that chose the same identifier.
        p.save_new(&WorkItem::new("REQ-0001", Kind::Requirement(), "first"))
            .unwrap();
        assert!(p
            .save_new(&WorkItem::new("REQ-0001", Kind::Requirement(), "second"))
            .is_err());
        assert_eq!(Project::load(&root).unwrap().items["REQ-0001"].title, "first");
    }

    #[test]
    fn trashed_identifiers_stay_taken() {
        let root = racine("retired");
        let p = Project::init(&root, "Test", "TST").unwrap();
        std::fs::create_dir_all(root.join("trash/item")).unwrap();
        std::fs::create_dir_all(root.join("trash/table")).unwrap();
        let mut gone = WorkItem::new("REQ-0004", Kind::Requirement(), "x");
        gone.pid = "TST-0007".into();
        std::fs::write(root.join("trash/item/REQ-0004.md"), gone.to_text().unwrap()).unwrap();
        std::fs::write(root.join("trash/item/TC-0002.md"), "unreadable").unwrap();
        std::fs::write(
            root.join("trash/table/t.csv"),
            "id,kind,title\nREQ-0009,requirement,A\n",
        )
        .unwrap();
        assert_eq!(p.next_id(Kind::Requirement(), ""), "REQ-0010");
        assert_eq!(p.next_id(Kind::Testcase(), ""), "TC-0003");
        assert_eq!(p.next_pid(), "TST-0008");
    }

    #[test]
    fn init_cree_le_squelette_puis_refuse_le_double() {
        let root = racine("init");
        let p = Project::init(&root, "Test", "TST").unwrap();
        assert!(Project::config_path(&root).is_file());
        assert!(Project::items_dir(&root).is_dir());
        assert!(p.templates_dir().join("spec.typ").is_file());
        assert!(Project::init(&root, "Other", "A").is_err());
    }

    #[test]
    fn next_id_compte_par_prefixe_et_par_contexte() {
        let root = racine("nextid");
        let mut p = Project::init(&root, "Test", "TST").unwrap();
        assert_eq!(p.next_id(Kind::Requirement(), ""), "REQ-0001");
        p.items.insert(
            "REQ-0001".into(),
            WorkItem::new("REQ-0001", Kind::Requirement(), "x"),
        );
        assert_eq!(p.next_id(Kind::Requirement(), ""), "REQ-0002");
        assert_eq!(p.next_id(Kind::Requirement(), "aeb"), "REQ-AEB-0001");
        // the context is normalized: uppercase, only alphanumeric
        assert_eq!(p.next_id(Kind::Requirement(), " ae b! "), "REQ-AEB-0001");
    }

    #[test]
    fn next_pid_elargit_la_largeur_sans_tronquer() {
        let root = racine("pid");
        let mut p = Project::init(&root, "Test", "TST").unwrap();
        assert_eq!(p.next_pid(), "TST-0001");
        let mut req = WorkItem::new("REQ-0001", Kind::Requirement(), "x");
        req.pid = "TST-0042".into();
        p.items.insert(req.id.clone(), req);
        assert_eq!(p.next_pid(), "TST-0043");
        let mut large = WorkItem::new("REQ-0002", Kind::Requirement(), "y");
        large.pid = "TST-99999".into();
        p.items.insert(large.id.clone(), large);
        assert_eq!(p.next_pid(), "TST-100000");
        assert_eq!(Project::pid_number("TST-100000"), "100000");
    }

    #[test]
    fn save_puis_get_retrouve_l_objet() {
        let root = racine("save");
        let p = Project::init(&root, "Test", "TST").unwrap();
        let mut req = WorkItem::new("REQ-0001", Kind::Requirement(), "Braking");
        req.owner = "chassis".into();
        req.status = Status::Approved;
        p.save(&req).unwrap();
        assert_eq!(
            p.item_path("REQ-0001"),
            Project::items_dir(&p.root).join("REQ-0001.md")
        );
        let reload = Project::load(&root).unwrap();
        assert_eq!(reload.get("REQ-0001").unwrap().owner, "chassis");
        assert!(reload.get("GHOST").is_err());
        // removal, including of an identifier never written
        reload.delete("REQ-0001").unwrap();
        reload.delete("GHOST").unwrap();
        assert!(!reload.item_path("REQ-0001").exists());
    }

    #[test]
    fn load_refuse_les_identifiants_doublons() {
        let root = racine("doublon");
        Project::init(&root, "Test", "TST").unwrap();
        let contenu = "---\nid: REQ-0001\nkind: requirement\ntitle: x\n---\n";
        std::fs::write(root.join("items").join("REQ-0001.md"), contenu).unwrap();
        std::fs::create_dir_all(root.join("items").join("sous")).unwrap();
        std::fs::write(root.join("items").join("sous").join("REQ-0001.md"), contenu).unwrap();
        assert!(Project::load(&root).is_err(), "a duplicate id must be rejected");
    }

    #[test]
    fn all_paths_trouve_les_markdown_imbriques() {
        let root = racine("paths");
        Project::init(&root, "Test", "TST").unwrap();
        std::fs::write(
            root.join("items").join("REQ-0001.md"),
            "---\nid: REQ-0001\nkind: requirement\ntitle: x\n---\n",
        )
        .unwrap();
        std::fs::create_dir_all(root.join("items").join("REQ")).unwrap();
        std::fs::write(
            root.join("items").join("REQ").join("REQ-0002.md"),
            "---\nid: REQ-0002\nkind: requirement\ntitle: y\n---\n",
        )
        .unwrap();
        std::fs::write(root.join("items").join("note.txt"), "not an item").unwrap();
        let p = Project::load(&root).unwrap();
        assert_eq!(p.all_paths().unwrap().len(), 2);
        assert_eq!(p.items.len(), 2);
    }

    #[test]
    fn config_dir_retombe_sur_le_dossier_legacy() {
        let root = racine("legacy");
        std::fs::create_dir_all(root.join(".almcraft")).unwrap();
        assert_eq!(config_dir(&root), root.join(".almcraft"));
        // an empty `.tessagraph` is not enough without `config.yaml`
        std::fs::create_dir_all(root.join(".tessagraph")).unwrap();
        assert_eq!(config_dir(&root), root.join(".almcraft"));
        std::fs::write(root.join(".tessagraph").join("config.yaml"), "x").unwrap();
        assert_eq!(config_dir(&root), root.join(".tessagraph"));
    }

    #[test]
    fn item_path_suit_le_layout_shard() {
        let root = racine("shard");
        let mut p = Project::init(&root, "Test", "TST").unwrap();
        assert_eq!(
            p.item_path("REQ-0001"),
            Project::items_dir(&p.root).join("REQ-0001.md")
        );
        p.config.layout = "shard".into();
        let attendu = Project::items_dir(&p.root)
            .join("REQ")
            .join("000")
            .join("REQ-0001.md");
        assert_eq!(p.item_path("REQ-0001"), attendu);
    }

    #[test]
    fn doc_items_route_par_doc_par_type_et_ordre_manuel() {
        let root = racine("docitems");
        let mut p = Project::init(&root, "Test", "TST").unwrap();
        let mut req1 = WorkItem::new("REQ-0001", Kind::Requirement(), "b");
        req1.doc = "SRS".into();
        let mut req2 = WorkItem::new("REQ-0002", Kind::Requirement(), "a");
        req2.doc = "SRS".into();
        req2.attrs.insert("ord".into(), "1".into());
        let mut req3 = WorkItem::new("REQ-0003", Kind::Requirement(), "c");
        req3.doc = "SRS".into();
        req3.status = Status::Obsolete;
        let arc = WorkItem::new("ARC-0001", Kind::Arch(), "a");
        for it in [req1, req2, req3, arc] {
            p.items.insert(it.id.clone(), it);
        }
        let doc = p.config.doc("SRS").unwrap().clone();
        let ids: Vec<String> = p.doc_items(&doc).into_iter().map(|i| i.id.clone()).collect();
        // `ord` sorts before the id, the obsolete one is excluded, the item without `doc`
        // is routed by its kind (SRS holds requirement + arch).
        assert_eq!(
            ids,
            vec![
                "REQ-0002".to_string(),
                "ARC-0001".to_string(),
                "REQ-0001".to_string()
            ]
        );
    }

    #[test]
    fn section_key_trie_en_numerique() {
        let (a, _) = section_key("3.10 Braking");
        let (b, _) = section_key("3.2 Braking");
        assert!(a > b, "3.10 comes after 3.2 in numeric sort");
        assert!(section_key("Intro").0.is_empty());
    }

    #[test]
    fn get_mut_refuse_un_identifiant_inconnu() {
        let root = racine("getmut");
        let mut p = Project::init(&root, "Test", "TST").unwrap();
        assert!(p.get_mut("GHOST").is_err());
    }
}

/// Creates a file under a name that is free: the content is complete and on the
/// disk before `place` gives it that name, so no reader sees a part of it.
pub(crate) fn publish_new(
    path: &Path,
    bytes: &[u8],
    private: bool,
    place: impl Fn(&Path, &Path) -> std::io::Result<()>,
) -> std::io::Result<()> {
    use std::io::Write;
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let count = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let staged = path.with_file_name(format!(".{name}.{}-{nanos}-{count}.tmp", std::process::id()));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if private {
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    }
    #[cfg(not(unix))]
    let _ = private;
    let mut file = options.open(&staged)?;
    let placed = file
        .write_all(bytes)
        .and_then(|()| file.sync_all())
        .and_then(|()| place(&staged, path));
    drop(file);
    let _ = fs::remove_file(&staged);
    placed?;
    // The name must survive a power cut as well as the content.
    #[cfg(unix)]
    if let Some(dir) = path.parent() {
        fs::File::open(dir)?.sync_all()?;
    }
    Ok(())
}

/// Names a complete file, never over another one, in one step. Without hard
/// links (FAT, some network shares) it is a rename that refuses a taken name;
/// a file system with neither gives an error, and nothing is created.
pub(crate) fn place_new(staged: &Path, path: &Path) -> std::io::Result<()> {
    match fs::hard_link(staged, path) {
        Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => rename_new(staged, path),
        done => done,
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn rename_new(staged: &Path, path: &Path) -> std::io::Result<()> {
    use rustix::fs::{renameat_with, RenameFlags, CWD};
    Ok(renameat_with(CWD, staged, CWD, path, RenameFlags::NOREPLACE)?)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn rename_new(_staged: &Path, _path: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// v0.1.21 — crash-safe writes via craft-atomic: staging in the same
/// directory + rename + fsync of the file then the directory; a crash
/// never truncates an artifact (durability defect fixed).
pub fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use craft_atomic::WriteOptions;
    WriteOptions::default().atomic_write(path, bytes)
}

#[cfg(test)]
mod atomic_write_tests {
    use super::*;

    #[test]
    fn a_new_file_takes_a_free_name_with_or_without_hard_links() {
        let dir = std::env::temp_dir().join(format!("tg-new-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, place) in [
            ("a.md", place_new as fn(&Path, &Path) -> std::io::Result<()>),
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            ("b.md", rename_new),
        ] {
            let path = dir.join(name);
            publish_new(&path, b"first", false, place).unwrap();
            let again = publish_new(&path, b"second", false, place).unwrap_err();
            assert_eq!(again.kind(), std::io::ErrorKind::AlreadyExists);
            assert_eq!(std::fs::read(&path).unwrap(), b"first");
        }
        let left = std::fs::read_dir(&dir).unwrap().flatten();
        assert!(
            left.map(|e| e.file_name()).all(|n| n == "a.md" || n == "b.md"),
            "no temporary file"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn ecriture_atomique_integre_et_sans_fichier_de_staging() {
        let dir = std::env::temp_dir().join(format!("tg-atomic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("REQ-0001.md");
        write_atomic(&p, b"---\nid: REQ-0001\n---\n\nbody\n").unwrap();
        assert_eq!(
            std::fs::read_to_string(&p).unwrap(),
            "---\nid: REQ-0001\n---\n\nbody\n"
        );
        let leftovers: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".craft_tmp"))
            .collect();
        assert!(leftovers.is_empty(), "staging orphelin : {leftovers:?}");
        std::fs::remove_dir_all(&dir).ok();
    }
}
