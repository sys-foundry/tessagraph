//! Shared state of one project: the loaded project, the index, the graph and
//! the search, kept in step with the files.
//!
//! Lock order: `write_lock`, then `project_cache`, then `load_lock`, then one
//! of `index`, `trace`, `search` or `schema` at a time. `cached_project` takes
//! the last ones itself: never call it while holding one of them.

use anyhow::Result;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tessagraph_core::schema::Schema;
use tessagraph_core::store::Project;
use tessagraph_index::Index;

use crate::{el, search, trace, Hub};

/// How long a snapshot is served before the files are looked at again.
const RECHECK: Duration = Duration::from_secs(1);

pub struct App {
    pub root: PathBuf,
    pub index: Mutex<Index>,
    pub load_lock: Mutex<()>,
    /// Held by every request that writes, from its first read to its last
    /// write: two edits of one item can never start from the same state.
    pub write_lock: Mutex<()>,
    pub hub: Hub,
    /// Live metamodel: types, attributes, link vocabulary and export branding.
    pub schema: Mutex<Schema>,
    /// Shared traceability state (petgraph).
    pub trace: Mutex<trace::TraceState>,
    /// Shared search state (Tantivy in RAM).
    pub search: Mutex<search::SearchState>,
    /// The project as last read: loading it parses the whole tree (~360 ms for
    /// 20,000 items), so the read routes share it.
    pub project_cache: Mutex<Snapshot>,
}

pub struct Snapshot {
    project: Arc<Project>,
    /// Fingerprint of the files the project was read from.
    stamp: u64,
    checked: Instant,
    /// False after a write of the server: the next read loads the project again.
    fresh: bool,
    /// True when an update of the derived states stopped half-way: they match
    /// no version of the project, and the next update builds them all again.
    torn: bool,
}

impl App {
    /// State of a loaded project. The caller synchronises the index, and took
    /// the `stamp` of the files before it read them: a change made since then
    /// is seen by the next read.
    pub(crate) fn new(index: Index, project: Project, stamp: u64) -> Result<App> {
        Ok(App {
            root: project.root.clone(),
            index: Mutex::new(index),
            load_lock: Mutex::new(()),
            write_lock: Mutex::new(()),
            hub: Hub::default(),
            schema: Mutex::new(project.schema.clone()),
            trace: Mutex::new(trace::TraceState::from_project(&project)),
            search: Mutex::new(search::SearchState::from_project(&project)?),
            project_cache: Mutex::new(Snapshot {
                stamp,
                project: Arc::new(project),
                checked: Instant::now(),
                fresh: true,
                torn: false,
            }),
        })
    }
}

pub(crate) fn load_project(app: &App) -> Result<Project> {
    let t0 = Instant::now();
    let _g = app.load_lock.lock().unwrap_or_else(|e| e.into_inner());
    let t_lock = t0.elapsed().as_millis();
    let project = Project::load(&app.root)?;
    eprintln!(
        "[load] +{}ms lock_wait={}ms load={}ms",
        el(),
        t_lock,
        t0.elapsed().as_millis()
    );
    Ok(project)
}

/// The current project. Its files may change outside the server (command line,
/// editor, git): they are looked at once per second at most, and every shared
/// state follows when one of them moved.
///
/// A tree broken from outside, such as a file being written, does not take the
/// server down: the last valid state is served until the next look. Writes load
/// the project themselves, and report the error.
pub fn cached_project(app: &App) -> Result<Arc<Project>> {
    let mut cache = app.project_cache.lock().unwrap_or_else(|e| e.into_inner());
    if cache.fresh && cache.checked.elapsed() < RECHECK {
        return Ok(cache.project.clone());
    }
    let stamp = tree_stamp(&app.root);
    if cache.fresh && cache.stamp == stamp {
        cache.checked = Instant::now();
        return Ok(cache.project.clone());
    }
    let project = match load_project(app) {
        Ok(project) => Arc::new(project),
        Err(e) if cache.fresh => {
            eprintln!("the project files changed and cannot be read, serving the last valid state: {e:#}");
            cache.checked = Instant::now();
            return Ok(cache.project.clone());
        }
        Err(e) => return Err(e),
    };
    let from = (!cache.torn).then_some(&*cache.project);
    if let Err(e) = follow(app, from, &project) {
        (cache.fresh, cache.torn) = (false, true);
        return Err(e);
    }
    *cache = Snapshot {
        project: project.clone(),
        stamp,
        checked: Instant::now(),
        fresh: true,
        torn: false,
    };
    Ok(project)
}

/// Bring the derived states from one version of the project to the next, or
/// build them all from it when they match no known version.
fn follow(app: &App, old: Option<&Project>, new: &Project) -> Result<()> {
    app.index.lock().unwrap_or_else(|e| e.into_inner()).sync()?;
    *app.schema.lock().unwrap_or_else(|e| e.into_inner()) = new.schema.clone();
    let changed: Vec<_> = new
        .items
        .values()
        .filter(|item| old.and_then(|o| o.items.get(&item.id)) != Some(*item))
        .collect();
    let rebuild = old.is_none_or(|o| o.items.keys().any(|id| !new.items.contains_key(id)));
    if changed.is_empty() && !rebuild {
        return Ok(());
    }
    // A new or removed item also moves the links of the items that name it.
    let graph = trace::TraceState::from_project(new);
    *app.trace.lock().unwrap_or_else(|e| e.into_inner()) = graph;
    if rebuild || changed.len() > 100 {
        let state = search::SearchState::from_project(new)?;
        *app.search.lock().unwrap_or_else(|e| e.into_inner()) = state;
    } else {
        let mut state = app.search.lock().unwrap_or_else(|e| e.into_inner());
        for item in changed {
            state.reindex_item(item)?;
        }
    }
    Ok(())
}

/// To call after a write, before anyone can hear of it: the next read loads the
/// project again.
pub fn invalidate_project(app: &App) {
    app.project_cache.lock().unwrap_or_else(|e| e.into_inner()).fresh = false;
}

/// Read the files again now, and refresh every shared state.
pub(crate) fn refresh_app_states(app: &App) -> Result<()> {
    invalidate_project(app);
    cached_project(app).map(|_| ())
}

/// Fingerprint of the files a project is read from: name, size and time of
/// each. The order of the walk does not matter.
pub(crate) fn tree_stamp(root: &Path) -> u64 {
    let config = tessagraph_core::store::config_dir(root);
    let build = config.join("build");
    [root.join("items"), root.join("tables"), config]
        .iter()
        .flat_map(|dir| {
            walkdir::WalkDir::new(dir)
                .into_iter()
                .filter_entry(|e| e.path() != build)
                .filter_map(|e| e.ok())
        })
        .filter(|e| !e.file_name().to_string_lossy().starts_with("index.sqlite"))
        .filter_map(|e| {
            // Through a link: that is the file the project reads.
            let meta = std::fs::metadata(e.path()).ok().filter(|m| m.is_file())?;
            let mut h = std::collections::hash_map::DefaultHasher::new();
            (e.path(), meta.len(), meta.modified().ok()).hash(&mut h);
            Some(h.finish())
        })
        .fold(0, u64::wrapping_add)
}
