//! Shared state of one project: the loaded project, the index, the graph and
//! the search, kept in step with the files.
//!
//! Readers take the current `View` and keep it: they never wait for a writer,
//! nor for a look at the files. A new view replaces it once every shared state
//! has followed.
//!
//! Work grows with what changed, not with the project. The server follows its
//! own writes file by file (`settle`). Files changed from outside (command
//! line, editor, git) are found by a look at the whole tree (`look`). On a small
//! project a look takes milliseconds, so a request does it itself; on a large
//! one it takes seconds, so a thread does it in the background.
//!
//! Lock order: `write_lock`, then `looking`, then `files`, then one of the others
//! at a time.

use anyhow::{Context, Result};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex, OnceLock, RwLock, Weak};
use std::time::{Duration, Instant};

use tessagraph_core::config::DocDef;
use tessagraph_core::model::WorkItem;
use tessagraph_core::schema::Schema;
use tessagraph_core::store::{Lock, Project};
use tessagraph_index::Index;

use crate::{search, trace, Hub};

/// How long a view is served before the files are looked at again.
const RECHECK: Duration = Duration::from_secs(1);
/// A look that takes longer goes to the background.
const QUICK: Duration = Duration::from_millis(50);
/// Rest between two looks, in times of their own length: a look at a large
/// project never takes more than a twentieth of one processor.
const REST: u32 = 20;

pub struct App {
    pub root: PathBuf,
    pub index: Mutex<Index>,
    /// Held by every request that writes, from its first read to its last
    /// write: two edits of one item can never start from the same state.
    pub write_lock: Mutex<()>,
    pub hub: Hub,
    /// Live metamodel: types, attributes, link vocabulary and export branding.
    pub schema: Mutex<Schema>,
    /// Shared traceability state (petgraph).
    pub trace: RwLock<trace::TraceState>,
    pub analysis: Mutex<trace::Analysis>,
    pub linked: Mutex<trace::LinkedTables>,
    /// Shared search state (Tantivy in RAM).
    pub search: RwLock<Arc<search::SearchState>>,
    view: RwLock<Arc<View>>,
    files: Mutex<Files>,
    pace: Mutex<Pace>,
    /// One look at a time.
    looking: Mutex<()>,
    /// Wakes the thread that looks at the files; absent, requests do it.
    lookout: OnceLock<SyncSender<()>>,
    /// Turn of `Project::lock` whose items are all in the view.
    turn: AtomicU64,
}

/// One version of the project, with what is counted and sorted from it.
#[derive(Clone)]
pub struct View {
    pub project: Arc<Project>,
    pub counts: Counts,
    members: Members,
    /// The search index, as it was with this version.
    pub searcher: tantivy::Searcher,
    /// Version of the graph that describes this one.
    pub graph: u64,
}

/// Number of items by kind, by status, and by attribute of a kind.
#[derive(Clone, Default)]
pub struct Counts {
    pub kinds: BTreeMap<String, usize>,
    pub statuses: BTreeMap<String, usize>,
    pub attrs: BTreeMap<(String, String), usize>,
}

/// Items of each document, so that opening one does not read the others. An item
/// without a document belongs to those that hold its kind.
#[derive(Clone, Default)]
struct Members {
    docs: imbl::OrdMap<String, imbl::OrdSet<String>>,
}

/// What is known of the files the view was read from.
#[derive(Default)]
pub struct Files {
    /// Stamp of each item file, by the hash of its path.
    seen: HashMap<u64, u64>,
    /// Stamp of the configuration, the metamodel and the tables.
    settings: u64,
    /// True when an update of the shared states stopped half-way: they match no
    /// version of the project, and the next one builds them all again.
    torn: bool,
    /// How long it took to look at them.
    took: Duration,
    /// Turn of `Project::lock` before they were read.
    turn: u64,
}

struct Pace {
    last: Instant,
    took: Duration,
    /// Look at the next occasion, whatever the time.
    now: bool,
    /// The last look found files that cannot be read.
    broken: bool,
}

impl View {
    fn new(project: Project, searcher: tantivy::Searcher, graph: u64) -> View {
        let mut view = View {
            project: Arc::new(project),
            counts: Counts::default(),
            members: Members::default(),
            searcher,
            graph,
        };
        let project = view.project.clone();
        for item in project.items.values() {
            view.count(item, true);
        }
        view
    }

    fn count(&mut self, item: &WorkItem, comes: bool) {
        fn step<K: Ord>(map: &mut BTreeMap<K, usize>, key: K, comes: bool) {
            let n = map.get(&key).copied().unwrap_or_default();
            match if comes { n + 1 } else { n.saturating_sub(1) } {
                0 => map.remove(&key),
                n => map.insert(key, n),
            };
        }
        let kind = item.kind.as_str();
        step(&mut self.counts.kinds, kind.to_string(), comes);
        step(&mut self.counts.statuses, item.status.to_string(), comes);
        for key in item.attrs.keys() {
            step(&mut self.counts.attrs, (kind.to_string(), key.clone()), comes);
        }
        let ids = self
            .members
            .docs
            .entry(item.doc.to_ascii_lowercase())
            .or_default();
        if comes {
            ids.insert(item.id.clone());
        } else {
            ids.remove(&item.id);
        }
    }

    /// The items a document may hold: its own, and those of no document.
    pub fn candidates<'a>(&'a self, doc_id: &str) -> impl Iterator<Item = &'a WorkItem> {
        let own = self.members.docs.get(&doc_id.to_ascii_lowercase());
        let free = self.members.docs.get("");
        own.into_iter()
            .chain(free)
            .flatten()
            .filter_map(|id| self.project.items.get(id))
    }

    /// `Project::doc_items`, without reading the other documents.
    pub fn doc_items(&self, doc: &DocDef) -> Vec<&WorkItem> {
        self.project.doc_items_among(doc, self.candidates(&doc.id))
    }
}

impl App {
    /// State of a loaded project. The caller synchronises the index, and took
    /// the stamps of the files before it read them: a change made since then
    /// is seen by the next look. Without stamps, the next look reads every file.
    pub(crate) fn new(index: Index, project: Project, files: Files) -> Result<App> {
        let search = search::SearchState::from_project(&project)?;
        let graph = trace::TraceState::from_project(&project);
        let view = View::new(project, search.searcher(), graph.version());
        Ok(App {
            root: view.project.root.clone(),
            index: Mutex::new(index),
            write_lock: Mutex::new(()),
            hub: Hub::default(),
            schema: Mutex::new(view.project.schema.clone()),
            trace: RwLock::new(graph),
            analysis: Mutex::new(None),
            linked: Mutex::default(),
            search: RwLock::new(Arc::new(search)),
            view: RwLock::new(Arc::new(view)),
            turn: AtomicU64::new(files.turn),
            pace: Mutex::new(Pace {
                last: Instant::now(),
                took: files.took,
                now: false,
                broken: false,
            }),
            files: Mutex::new(files),
            looking: Mutex::new(()),
            lookout: OnceLock::new(),
        })
    }

    /// Give the looks at a large project a thread of their own. It ends with the
    /// application.
    pub(crate) fn watch(self: &Arc<App>) {
        let (wake, woken) = std::sync::mpsc::sync_channel(1);
        if self.lookout.set(wake).is_err() {
            return;
        }
        let app: Weak<App> = Arc::downgrade(self);
        std::thread::spawn(move || {
            while woken.recv().is_ok() {
                let Some(app) = app.upgrade() else { return };
                if let Err(e) = look(&app) {
                    eprintln!(
                        "the project files changed and cannot be read, serving the last valid state: {e:#}"
                    );
                }
            }
        });
    }

    fn pace(&self) -> std::sync::MutexGuard<'_, Pace> {
        self.pace.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn due(&self) -> bool {
        let pace = self.pace();
        pace.now || pace.last.elapsed() > RECHECK.max(pace.took * REST)
    }

    /// Whether a request can look at the files itself.
    fn quick(&self) -> bool {
        self.lookout.get().is_none() || self.pace().took < QUICK
    }

    /// As if a look had taken a minute, just now, with the next one due or not.
    #[cfg(test)]
    pub(crate) fn pretend_large(&self, due: bool) {
        let mut pace = self.pace();
        (pace.last, pace.took, pace.now) = (Instant::now(), Duration::from_secs(60), due);
    }

    /// The view that is served, whatever its age.
    pub(crate) fn view(&self) -> Arc<View> {
        self.view.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Keeps the shared states of one version, until it is dropped.
    pub(crate) fn still(&self) -> impl Drop + '_ {
        self.files.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn torn(&self) -> bool {
        self.files.lock().unwrap_or_else(|e| e.into_inner()).torn
    }
}

/// The current version of the project.
///
/// A tree broken from outside, such as a file being written, does not take the
/// server down: the last valid state is served until the next look. Writes
/// report the error.
pub fn current(app: &App) -> Result<Arc<View>> {
    match app.lookout.get().filter(|_| !app.quick()) {
        // Refused when a look is already asked for.
        Some(lookout) if app.due() => drop(lookout.try_send(())),
        Some(_) => {}
        None => {
            let one = app
                .due()
                .then(|| app.looking.lock().unwrap_or_else(|e| e.into_inner()));
            // Another request may have looked while this one waited.
            if let Err(e) = if one.is_some() && app.due() {
                look_alone(app)
            } else {
                Ok(())
            } {
                if app.torn() {
                    return Err(e);
                }
                eprintln!(
                    "the project files changed and cannot be read, serving the last valid state: {e:#}"
                );
            }
        }
    }
    Ok(app.view())
}

/// The current project: see `current`.
pub fn cached_project(app: &App) -> Result<Arc<Project>> {
    Ok(current(app)?.project.clone())
}

/// The project, for a request that writes. It refuses to start from files that
/// cannot be read. The rules (configuration, metamodel) are those of now, even
/// when the item files are looked at in the background.
pub(crate) fn project_to_write(app: &App) -> Result<Arc<Project>> {
    let broken = app.pace().broken;
    if broken || app.quick() {
        look(app)?;
    } else {
        settle(app, &[])?;
    }
    cached_project(app)
}

/// The project, for the holder of `Project::lock`: it knows the items that the
/// other holders created, whose identifiers are taken.
pub(crate) fn project_to_extend(app: &App, lock: &Lock) -> Result<Arc<Project>> {
    let project = project_to_write(app)?;
    let mine = app.turn.load(Ordering::Relaxed);
    if app.quick() || lock.turn == mine + 1 {
        app.turn.store(lock.turn, Ordering::Relaxed);
        return Ok(project);
    }
    look(app)?;
    app.turn.store(lock.turn, Ordering::Relaxed);
    cached_project(app)
}

/// Look at the files at the next request.
pub fn invalidate_project(app: &App) {
    app.pace().now = true;
}

/// Look at every file now, and bring the shared states to what they hold.
pub(crate) fn look(app: &App) -> Result<()> {
    let _one = app.looking.lock().unwrap_or_else(|e| e.into_inner());
    look_alone(app)
}

/// `look`, for a caller that holds `looking`.
fn look_alone(app: &App) -> Result<()> {
    let started = Instant::now();
    app.pace().now = false;
    let moved = moved(app);
    let took = started.elapsed();
    let outcome = moved.and_then(|moved| settle(app, &moved));
    let mut pace = app.pace();
    (pace.last, pace.took) = (Instant::now(), took);
    pace.broken = outcome.is_err();
    outcome
}

/// The item files that differ from those the view was read from.
fn moved(app: &App) -> Result<Vec<PathBuf>> {
    let seen = app.files.lock().unwrap_or_else(|e| e.into_inner()).seen.clone();
    let mut moved = Vec::new();
    let mut there = HashSet::with_capacity(seen.len());
    walk_items(&app.root, &mut |path, stamp| {
        let key = hash(&path);
        if seen.get(&key) != Some(&stamp) {
            moved.push(path);
        }
        there.insert(key);
    })?;
    if seen.keys().any(|key| !there.contains(key)) {
        let view = app.view();
        let files = view.project.items.values().filter_map(|i| i.file.clone());
        moved.extend(files.filter(|path| !there.contains(&hash(path))));
    }
    Ok(moved)
}

/// Bring the shared states to what these item files hold now, and to the
/// settings. The other files are not looked at. Nothing changes if one of them
/// cannot be read.
pub(crate) fn settle(app: &App, paths: &[PathBuf]) -> Result<()> {
    let mut files = app.files.lock().unwrap_or_else(|e| e.into_inner());
    // Stamped before they are read: a later change is seen by the next look.
    let settings = settings_stamp(&app.root);
    let (mut written, mut gone, mut stamps) = (Vec::new(), Vec::new(), Vec::new());
    for path in paths {
        let (key, stamp) = (hash(path), stamp(path)?);
        stamps.push((key, stamp));
        match stamp {
            // Followed already, by the request that wrote it.
            Some(stamp) if files.seen.get(&key) == Some(&stamp) => {}
            Some(_) => written.push(path.clone()),
            None => gone.push(path.clone()),
        }
    }
    let new_settings = settings != files.settings;
    if written.is_empty() && gone.is_empty() && !new_settings && !files.torn {
        return Ok(());
    }
    let old = app.view();
    let step = old.project.step(&written, &gone, new_settings)?;
    let view = follow(app, &old, step, &written, files.torn);
    files.torn = view.is_err();
    if files.torn {
        app.pace().now = true;
    }
    let view = view?;
    *app.view.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(view);
    files.settings = settings;
    for (key, stamp) in stamps {
        match stamp {
            Some(stamp) => files.seen.insert(key, stamp),
            None => files.seen.remove(&key),
        };
    }
    Ok(())
}

/// Bring the derived states from one version of the project to the next, or
/// build them all from it when they match no known version.
fn follow(
    app: &App,
    old: &View,
    step: tessagraph_core::store::Step,
    written: &[PathBuf],
    torn: bool,
) -> Result<View> {
    let project = step.project;
    {
        // The rows of a table have no file of their own to name.
        let row = |project: &Project, id: &String| project.items.get(id).is_some_and(|i| i.table);
        let mut moved = step.changed.iter().chain(&step.removed);
        let tables = moved.any(|id| row(&project, id) || row(&old.project, id));
        let mut index = app.index.lock().unwrap_or_else(|e| e.into_inner());
        if tables || torn {
            index.sync()?;
        } else {
            index.follow(written, &step.removed)?;
        }
    }
    *app.schema.lock().unwrap_or_else(|e| e.into_inner()) = project.schema.clone();
    if torn {
        let search = search::SearchState::from_project(&project)?;
        let searcher = search.searcher();
        *app.search.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(search);
        let graph = trace::TraceState::from_project(&project);
        let version = graph.version();
        *app.trace.write().unwrap_or_else(|e| e.into_inner()) = graph;
        *app.analysis.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *app.linked.lock().unwrap_or_else(|e| e.into_inner()) = Default::default();
        return Ok(View::new(project, searcher, version));
    }
    let changed: Vec<&WorkItem> = step
        .changed
        .iter()
        .filter_map(|id| project.items.get(id))
        .collect();
    let mut view = old.clone();
    if !changed.is_empty() || !step.removed.is_empty() {
        let search = app.search.read().unwrap_or_else(|e| e.into_inner()).clone();
        search.update(&changed, &step.removed)?;
        let mut graph = app.trace.write().unwrap_or_else(|e| e.into_inner());
        for id in &step.removed {
            graph.remove_item(id);
        }
        for item in &changed {
            graph.refresh_item(item);
        }
        (view.searcher, view.graph) = (search.searcher(), graph.version());
    }
    for id in step.changed.iter().chain(&step.removed) {
        if let Some(item) = old.project.items.get(id) {
            view.count(item, false);
        }
        if let Some(item) = project.items.get(id) {
            view.count(item, true);
        }
    }
    view.project = Arc::new(project);
    Ok(view)
}

/// Read the files again now, and refresh every shared state.
pub(crate) fn refresh_app_states(app: &App) -> Result<()> {
    look(app)
}

fn hash(value: impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    value.hash(&mut h);
    h.finish()
}

/// Size and time of a file, or `None` when there is none. Through a link: that
/// is the file the project reads. A file that cannot be reached is not one that
/// is gone: this is an error.
fn stamp(path: &Path) -> Result<Option<u64>> {
    match std::fs::metadata(path) {
        Ok(meta) => Ok(meta.is_file().then(|| hash((meta.len(), meta.modified().ok())))),
        Err(e) if absent(&e) => Ok(None),
        // As `Project::load`, which leaves out a link that leads nowhere.
        Err(_) if std::fs::symlink_metadata(path).is_ok_and(|m| m.is_symlink()) => Ok(None),
        Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
    }
}

fn absent(e: &std::io::Error) -> bool {
    use std::io::ErrorKind::{NotADirectory, NotFound};
    matches!(e.kind(), NotFound | NotADirectory)
}

/// Every item file, with its stamp.
fn walk_items(root: &Path, each: &mut dyn FnMut(PathBuf, u64)) -> Result<()> {
    for entry in walkdir::WalkDir::new(root.join("items")) {
        let entry = match entry {
            Ok(entry) => entry,
            // Removed since its folder was listed.
            Err(e) if e.io_error().is_some_and(absent) => continue,
            Err(e) => return Err(e.into()),
        };
        if entry.path().extension().is_some_and(|x| x == "md") {
            if let Some(stamp) = stamp(entry.path())? {
                each(entry.into_path(), stamp);
            }
        }
    }
    Ok(())
}

/// Stamp of what a project is read from, apart from its item files.
fn settings_stamp(root: &Path) -> u64 {
    let mut files: Vec<PathBuf> = walkdir::WalkDir::new(root.join("tables"))
        .into_iter()
        .filter_map(|e| e.ok())
        .map(|e| e.into_path())
        .collect();
    files.push(Project::config_path(root));
    files.push(Schema::path(root));
    files.sort();
    // Unlike an item file, one that cannot be reached is read, which gives the error.
    let stamps = files.iter().map(|path| (path, stamp(path).ok().flatten()));
    hash(stamps.collect::<Vec<_>>())
}

impl Files {
    /// To call before the project is read.
    pub(crate) fn of(root: &Path) -> Result<Files> {
        let started = Instant::now();
        let turn = Project::lock_turn(root);
        let mut seen = HashMap::new();
        walk_items(root, &mut |path, stamp| {
            seen.insert(hash(&path), stamp);
        })?;
        Ok(Files {
            seen,
            settings: settings_stamp(root),
            torn: false,
            took: started.elapsed(),
            turn,
        })
    }
}
