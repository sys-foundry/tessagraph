#![forbid(unsafe_code)]
// v0.1.2 — ANSSI hardening: unwrap/expect/panic/indexing DENY in
// production; tests are allowed them (the casts, tolerated below at
// crate level, are not repeated here — clippy::duplicated_attributes).
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]
// Remaining accepted debt (outside the 0.1.2 scope): silent arithmetic
// and HTTP/JSON plumbing (casts bounded by construction) — localised
// exception. unwrap/expect/panic/indexing stay DENY, including here.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]
//! Local editing server.
//!
//! Two views over one dataset — the duality that makes Polarion usable:
//! * **Document view** (LiveDoc): the specification as it will print, each
//!   block editable in place;
//! * **Table view**: the same items as a parametrable grid (columns, filters,
//!   sort, inline edit, bulk actions).
//!
//! The server never holds state: it reads the index, writes back to the
//! Markdown files, and bumps the revision. The CLI sees the change immediately,
//! and `git diff` shows exactly what the UI did.

use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tiny_http::{Method, Request, Response, Server};

use tessagraph_core::model::{Kind, Link, Status, WorkItem};
use tessagraph_core::store::Project;

// SPIKE-17: timestamped instrumentation (ms since server start).
static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
fn el() -> u128 {
    START.get().map(|t| t.elapsed().as_millis()).unwrap_or(0)
}
fn load_project(app: &App) -> Result<Project> {
    let t0 = std::time::Instant::now();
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

/// v0.1.16 — read-only project cache: `Project::load` re-parses
/// the ENTIRE tree (~360 ms for 20,000 items) and was paid by
/// every request (bootstrap, doc, redline, exports…). The read
/// routes share this Arc; any write invalidates it (see
/// `invalidate_project`, called by `serve_registry` after POST/PATCH/PUT).
pub fn cached_project(app: &App) -> Result<std::sync::Arc<Project>> {
    let mut c = app.project_cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(p) = c.as_ref() {
        return Ok(p.clone());
    }
    let project = std::sync::Arc::new(load_project(app)?);
    *c = Some(project.clone());
    Ok(project)
}

/// v0.1.16 — invalidates the project cache after a disk write
/// (item created/modified, import, baseline, schema…).
pub fn invalidate_project(app: &App) {
    *app.project_cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
}
use tessagraph_index::{Index, Query};

// SPIKE-49: Tantivy full-text search (Lucene-like syntax).
pub mod search;
// SPIKE-53: petgraph traceability (cycles, orphans, impact).
pub mod trace;

// v0.1.1 — static review package model (`export_static`, CLI):
// the historical UI left `/legacy` (route removed); this template is
// no longer served by any route, it only dresses the standalone HTML exports.
const STATIC_HTML: &str = include_str!("../assets/static/index.html");

// SPIKE-14 (R-21): the pre-built front bundle, embedded at compile time.
mod ui_files;

// TESSAGRAPH step 4: the Dioxus next UI (embedded WASM bundle).
// v0.1.3 — replaced by the Vue/Vite bundle (`web_files`), wasm-bindgen
// removed from the build chain.
mod web_files;
// Proofs of the schema endpoint (`/api/doc/{id}/diagram.svg`).
#[cfg(test)]
mod diagram_tests;

// TESSAGRAPH step 6: proofs of the PDF routes (ISO schemas, redline).
#[cfg(test)]
mod pdf_routes_tests;

// TESSAGRAPH step 7: proof PATCH links → reflection in the petgraph impact.
#[cfg(test)]
mod split_link_tests;

// v1.86.0: security (traversal, Typst/Unicode, optimistic locking) and load
// testing (1,200 items, 2 s budgets per operation).
#[cfg(test)]
mod load_tests;
#[cfg(test)]
mod security_tests;
#[cfg(test)]
mod table_409_tests;

// v0.1.1 — proofs of the Excel import (`POST /api/import/xlsx`).
#[cfg(test)]
mod import_xlsx_tests;
#[cfg(test)]
mod tests_dispatch;
#[cfg(test)]
mod tests_doc_view;
#[cfg(test)]
mod tests_meta;
#[cfg(test)]
mod tests_static_routes;

// v0.1.7 — proof of the JSON redline (`GET /api/doc/{id}/redline`): coherent
// revision → worktree diff, explicit error on an invalid reference.
#[cfg(test)]
mod redline_json_tests;

/// Raised when an edit was prepared against a revision that is no longer
/// current. Two editors on one artefact: the second writer gets a 409 with the
/// live state, never a silent overwrite.
#[derive(Debug)]
pub struct Conflict {
    pub item: String,
    pub expected: u32,
    pub current: u32,
    pub current_state: Value,
}

impl std::fmt::Display for Conflict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} was modified since you opened it (your base revision {}, current {})",
            self.item, self.expected, self.current
        )
    }
}

/// v0.1.0 — locked item: coming from a CSV/TOML table (`tables/`), it has
/// no editable item file; a PATCH answers 409 with an explicit
/// message (the modification goes through the source file or a re-import).
#[derive(Debug)]
pub struct TableLocked {
    pub item: String,
}

impl std::fmt::Display for TableLocked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "item from a CSV/TOML table: edit the source file or re-import")
    }
}

impl std::error::Error for TableLocked {}

impl std::error::Error for Conflict {}

/// Fan-out for live edits (Server-Sent Events).
#[derive(Default)]
pub struct Hub {
    clients: std::sync::Mutex<Vec<(u64, String, std::sync::mpsc::Sender<String>)>>,
    next: std::sync::atomic::AtomicU64,
    seq: std::sync::atomic::AtomicU64,
    log: std::sync::Mutex<std::collections::VecDeque<(u64, String)>>,
}

/// How many events are kept for replay after a dropped connection.
const REPLAY_CAP: usize = 2_000;

impl Hub {
    /// Subscribe, replaying every event the client missed since `last`.
    pub fn subscribe_at(
        &self,
        actor: String,
        last: Option<u64>,
    ) -> (u64, std::sync::mpsc::Receiver<String>, Vec<String>) {
        let replay = last.map(|l| self.since(l)).unwrap_or_default();
        let (tx, rx) = std::sync::mpsc::channel();
        let id = self.next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.clients
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((id, actor, tx));
        (id, rx, replay)
    }

    /// Events after `seq`, plus the log tip (for the long-poll cursor).
    pub fn log_since(&self, seq: u64) -> (Vec<(u64, String)>, u64) {
        let log = self.log.lock().unwrap_or_else(|e| e.into_inner());
        let tip = log.back().map(|(s, _)| *s).unwrap_or(0);
        (
            log.iter()
                .filter(|(s, _)| *s > seq)
                .map(|(s, e)| (*s, e.clone()))
                .collect(),
            tip,
        )
    }

    /// Every framed event after `last`, oldest first.
    pub fn since(&self, last: u64) -> Vec<String> {
        let log = self.log.lock().unwrap_or_else(|e| e.into_inner());
        log.iter()
            .filter(|(seq, _)| *seq > last)
            .map(|(seq, ev)| format!("id: {seq}\ndata: {ev}\n\n"))
            .collect()
    }

    /// Record an event with a monotonic id, then fan it out.
    pub fn publish(&self, event: String) {
        let seq = self.seq.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        {
            let mut log = self.log.lock().unwrap_or_else(|e| e.into_inner());
            log.push_back((seq, event.clone()));
            while log.len() > REPLAY_CAP {
                log.pop_front();
            }
        }
        self.broadcast(format!("id: {seq}\ndata: {event}\n\n"));
    }

    pub fn unsubscribe(&self, id: u64) {
        self.clients
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|(i, _, _)| *i != id);
    }

    /// Who is connected right now (distinct actor names).
    pub fn actors(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .clients
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|(_, a, _)| a.clone())
            .collect();
        names.sort();
        names.dedup();
        names
    }

    pub fn presence_event(&self) -> String {
        json!({ "type": "presence", "actors": self.actors() }).to_string()
    }

    pub fn broadcast(&self, event: String) {
        // Callers pass either a ready-made SSE frame or a bare JSON payload.
        let frame = if event.starts_with("id:") || event.starts_with("data:") {
            event
        } else {
            format!("data: {event}\n\n")
        };
        let mut clients = self.clients.lock().unwrap_or_else(|e| e.into_inner());
        clients.retain(|(_, _, tx)| tx.send(frame.clone()).is_ok());
    }

    pub fn count(&self) -> usize {
        self.clients.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

#[cfg(test)]
mod tests_routes;
#[cfg(test)]
mod tests_tables;

#[cfg(test)]
mod multiproject_tests;

pub struct App {
    pub root: PathBuf,
    pub index: std::sync::Mutex<Index>,
    pub load_lock: std::sync::Mutex<()>,
    pub hub: Hub,
    /// Live metamodel: types, attributes, link vocabulary and export branding.
    pub schema: std::sync::Mutex<tessagraph_core::schema::Schema>,
    /// Shared traceability state (petgraph) — built at startup, updated
    /// node by node on each write (never rebuilt per request).
    pub trace: std::sync::Mutex<trace::TraceState>,
    /// Shared search state (Tantivy in RAM) — built at startup, updated
    /// on each write.
    pub search: std::sync::Mutex<search::SearchState>,
    /// v0.1.16 — read-only cache of the project (`Project::load` re-parses
    /// the whole tree: ~360 ms for 20,000 items, paid by
    /// every request before this cache). Invalidated after any write.
    pub project_cache: std::sync::Mutex<Option<std::sync::Arc<Project>>>,
}

const ACTOR_DEFAULT: &str = "you";

/// v0.1.11 — building a project's state (one instance per project).
pub fn load_app(root: PathBuf) -> Result<Arc<App>> {
    let project = Project::load(&root)?;
    let index_path = root.join(Index::DEFAULT_PATH);
    let mut index = Index::open(&index_path, &root)?;
    let stats = index.sync()?;
    println!(
        "index: {} items ({} parsed, {} unchanged, {} in {} ms)",
        index.count()?,
        stats.parsed,
        stats.unchanged,
        stats.deleted,
        stats.elapsed_ms
    );

    let trace_state = trace::TraceState::from_project(&project);
    let search_state = search::SearchState::from_project(&project)?;
    Ok(Arc::new(App {
        root: project.root.clone(),
        index: std::sync::Mutex::new(index),
        load_lock: std::sync::Mutex::new(()),
        hub: Hub::default(),
        schema: std::sync::Mutex::new(project.schema.clone()),
        trace: std::sync::Mutex::new(trace_state),
        search: std::sync::Mutex::new(search_state),
        project_cache: std::sync::Mutex::new(None),
    }))
}

/// A registry entry: the project state + its display name.
pub struct ProjectEntry {
    pub app: Arc<App>,
    pub name: String,
}

/// v0.1.11 — multi-project registry. Each `App` carries its own sqlite
/// index (`busy_timeout`), its `load_lock`, its petgraph graph and its
/// tantivy index: no data leak possible between projects.
pub struct Registry {
    pub multi: bool,
    pub dir: Option<PathBuf>,
    pub default_id: String,
    pub projects: std::sync::RwLock<std::collections::HashMap<String, ProjectEntry>>,
}

/// Project slug: `[a-z0-9][a-z0-9-]{0,63}` — rejects `..`, `/`, `%`, etc.
pub fn valid_slug(id: &str) -> bool {
    let bytes = id.as_bytes();
    if bytes.is_empty() || bytes.len() > 64 {
        return false;
    }
    let ok_char = |b: &u8| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-';
    match bytes.first().copied() {
        Some(first) if first.is_ascii_lowercase() || first.is_ascii_digit() => bytes.iter().all(ok_char),
        _ => false,
    }
}

/// A directory is a valid project if it carries a canonical config.
fn project_dir_valid(dir: &Path) -> bool {
    dir.join(".tessagraph/config.yaml").is_file() || dir.join(".almcraft/config.yaml").is_file()
}

/// Display name read from the config (`project:` line).
fn project_display_name(root: &Path) -> String {
    for cfg in [".tessagraph/config.yaml", ".almcraft/config.yaml"] {
        if let Ok(text) = std::fs::read_to_string(root.join(cfg)) {
            for line in text.lines() {
                let line = line.trim();
                if let Some(rest) = line.strip_prefix("project:") {
                    return rest.trim().trim_matches('"').trim_matches('\'').to_string();
                }
            }
        }
    }
    root.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("project")
        .to_string()
}

/// Scan a multi-project directory (subdirectories = projects).
fn scan_projects_dir(dir: &Path) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let path = e.path();
            if !path.is_dir() {
                continue;
            }
            let Some(id) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !valid_slug(id) || !project_dir_valid(&path) {
                continue;
            }
            out.push((id.to_string(), project_display_name(&path)));
        }
    }
    out.sort();
    out
}

impl Registry {
    /// Resolve a project by id — on-demand loading in multi mode.
    fn get(&self, id: &str) -> Option<Arc<App>> {
        let found = self
            .projects
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .map(|e| Arc::clone(&e.app));
        if found.is_some() || !self.multi {
            return found;
        }
        let dir = self.dir.as_ref()?;
        if !project_dir_valid(&dir.join(id)) {
            return None;
        }
        let app = load_app(dir.join(id)).ok()?;
        let name = project_display_name(&app.root);
        let mut map = self.projects.write().unwrap_or_else(|e| e.into_inner());
        let entry = map.entry(id.to_string()).or_insert_with(|| ProjectEntry {
            app: Arc::clone(&app),
            name,
        });
        Some(Arc::clone(&entry.app))
    }
}

/// Answer a JSON error (project resolution, refused creation…).
fn respond_error(request: Request, code: u16, message: &str) -> Result<()> {
    let header = tiny_http::Header::from_bytes("Content-Type", "application/json")
        .map_err(|_| anyhow::anyhow!("invalid header"))?;
    let response = Response::from_string(error_json(message))
        .with_status_code(code)
        .with_header(header);
    let _ = request.respond(response);
    Ok(())
}

// ===== v0.1.20 — generic trash (all item kinds) =====
//
// A deleted item is MOVED to `trash/<kind>/` (no loss, no
// reused identifier: restore is refused on collision).
// Covered kinds: items (.md artefacts, all kinds), documents, collections
// and tables (CSV + meta). The trash sits outside the indexed directories,
// so it is invisible to the loader, search and baselines.

/// Root of the project's trash.
fn trash_dir(app: &App) -> std::path::PathBuf {
    app.root.join("trash")
}

/// Reload the shared states (graph, search, index, schema) from
/// disk — after a file move (trash/restore).
fn refresh_app_states(app: &App) -> Result<()> {
    let project = tessagraph_core::store::Project::load(&app.root)?;
    *app.trace.lock().unwrap_or_else(|e| e.into_inner()) = crate::trace::TraceState::from_project(&project);
    *app.search.lock().unwrap_or_else(|e| e.into_inner()) =
        crate::search::SearchState::from_project(&project)?;
    *app.index.lock().unwrap_or_else(|e| e.into_inner()) = tessagraph_index::Index::open_memory(&app.root)?;
    *app.schema.lock().unwrap_or_else(|e| e.into_inner()) = project.schema.clone();
    *app.project_cache.lock().unwrap_or_else(|e| e.into_inner()) = None;
    Ok(())
}

/// Safe identifier: refuses `..`, `/`, `\`, `%` and empties (anti-traversal).
fn trash_safe_id(id: &str) -> bool {
    !id.is_empty()
        && id != "."
        && id != ".."
        && !id.contains('/')
        && !id.contains('\\')
        && !id.contains("..")
        && !id.contains('%')
        && id.len() <= 128
        && !id.starts_with('.')
}

/// Source path of an item by kind: the one the reading
/// (`Project::load`, `Document::load`, tables) actually uses.
fn trash_source_path(app: &App, kind: &str, id: &str) -> Result<std::path::PathBuf> {
    let root = &app.root;
    Ok(match kind {
        "item" => root.join("items").join(format!("{id}.md")),
        "doc" => tessagraph_core::store::config_dir(root)
            .join("docs")
            .join(format!("{id}.md")),
        "collection" => root.join("collections").join(format!("{id}.yaml")),
        "table" => root.join("tables").join(format!("{id}.csv")),
        other => anyhow::bail!("unknown item kind: {other}"),
    })
}

/// Trash an item: `trash/<kind>/…` keeps the original file
/// name; for a table, the associated `.meta.yaml` follows.
fn trash_move(app: &App, kind: &str, id: &str) -> Result<serde_json::Value> {
    if !trash_safe_id(id) {
        return Err(anyhow::anyhow!("invalid identifier: {id}"));
    }
    let src = trash_source_path(app, kind, id)?;
    if !src.exists() {
        return Err(anyhow::anyhow!("{kind} {id} not found"));
    }
    let dst_dir = trash_dir(app).join(kind);
    std::fs::create_dir_all(&dst_dir)?;
    let dst = dst_dir.join(src.file_name().unwrap_or_default());
    if dst.exists() {
        return Err(anyhow::anyhow!("trash: {kind} {id} already in it"));
    }
    std::fs::rename(&src, &dst)?;
    if kind == "table" {
        let meta = src.with_file_name(format!("{id}.meta.yaml"));
        if meta.exists() {
            let _ = std::fs::rename(&meta, dst_dir.join(meta.file_name().unwrap_or_default()));
        }
    }
    refresh_app_states(app)?;
    Ok(json!({ "kind": kind, "id": id, "trashed": true }))
}

/// List the trash, all kinds together (title/type inferred from the file).
fn trash_list(app: &App) -> Result<serde_json::Value> {
    let mut rows: Vec<serde_json::Value> = Vec::new();
    let dir = trash_dir(app);
    let Ok(kinds) = std::fs::read_dir(&dir) else {
        return Ok(json!({ "items": [] }));
    };
    for kd in kinds.flatten() {
        let Some(kind) = kd.file_name().to_str().map(str::to_string) else {
            continue;
        };
        let Ok(entries) = std::fs::read_dir(kd.path()) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            let Some(fid) = p.file_stem().and_then(|x| x.to_str()) else {
                continue;
            };
            let (title, klabel) = match kind.as_str() {
                "item" => std::fs::read_to_string(&p)
                    .ok()
                    .and_then(|t| WorkItem::parse(&t).ok())
                    .map(|i| (i.title.clone(), i.kind.as_str().to_string()))
                    .unwrap_or_default(),
                "doc" => (
                    std::fs::read_to_string(&p)
                        .ok()
                        .and_then(|t| {
                            t.lines().find_map(|l| {
                                l.trim()
                                    .strip_prefix("title:")
                                    .map(|v| v.trim().trim_matches('"').to_string())
                            })
                        })
                        .unwrap_or_default(),
                    "document".to_string(),
                ),
                "collection" => ("collection".to_string(), "collection".to_string()),
                "table" => (format!("table {fid}"), "table".to_string()),
                _ => (String::new(), String::new()),
            };
            rows.push(json!({ "kind": kind, "id": fid, "title": title, "label": klabel }));
        }
    }
    rows.sort_by(|a, b| {
        let ka = (
            a.get("kind").and_then(|v| v.as_str()).unwrap_or(""),
            a.get("id").and_then(|v| v.as_str()).unwrap_or(""),
        );
        let kb = (
            b.get("kind").and_then(|v| v.as_str()).unwrap_or(""),
            b.get("id").and_then(|v| v.as_str()).unwrap_or(""),
        );
        ka.cmp(&kb)
    });
    Ok(json!({ "items": rows }))
}

/// Restore an item from the trash — refused if the target location exists
/// already (identifiers are not reusable).
fn trash_restore(app: &App, kind: &str, id: &str) -> Result<serde_json::Value> {
    if !trash_safe_id(id) {
        return Err(anyhow::anyhow!("invalid identifier: {id}"));
    }
    let dir = trash_dir(app).join(kind);
    let file_name = if kind == "collection" {
        format!("{id}.yaml")
    } else if kind == "table" {
        format!("{id}.csv")
    } else {
        format!("{id}.md")
    };
    let src = dir.join(&file_name);
    if !src.exists() {
        return Err(anyhow::anyhow!("{kind} {id} is not in the trash"));
    }
    let dst = trash_source_path(app, kind, id)?;
    if dst.exists() {
        return Err(anyhow::anyhow!(
            "item {id} already exists — identifiers are not reusable"
        ));
    }
    std::fs::create_dir_all(dst.parent().unwrap_or(dst.as_path()))?;
    std::fs::rename(&src, &dst)?;
    if kind == "table" {
        let meta_src = dir.join(format!("{id}.meta.yaml"));
        if meta_src.exists() {
            let meta_dst = dst.with_file_name(format!("{id}.meta.yaml"));
            if !meta_dst.exists() {
                let _ = std::fs::rename(&meta_src, meta_dst);
            }
        }
    }
    refresh_app_states(app)?;
    Ok(json!({ "kind": kind, "id": id, "restored": true }))
}

/// Route `GET/POST /api/projects` (registry level, outside a project).
fn projects_route(reg: &Registry, mut request: Request) -> Result<()> {
    match request.method() {
        Method::Get => {
            let mut projects: Vec<tessagraph_dto::ProjectDto> = match &reg.dir {
                Some(dir) => scan_projects_dir(dir)
                    .into_iter()
                    .map(|(id, name)| tessagraph_dto::ProjectDto {
                        id,
                        name,
                        default: false,
                    })
                    .collect(),
                None => vec![tessagraph_dto::ProjectDto {
                    id: reg.default_id.clone(),
                    name: reg
                        .get(&reg.default_id)
                        .map(|_| String::new())
                        .unwrap_or_default(),
                    default: true,
                }],
            };
            // single-project: the name comes from the loaded app
            if !reg.multi {
                if let Some(app) = reg.get(&reg.default_id) {
                    if let Some(e) = projects.first_mut() {
                        e.name = project_display_name(&app.root);
                    }
                }
            }
            for p in projects.iter_mut() {
                if p.id == reg.default_id {
                    p.default = true;
                }
            }
            let body = serde_json::to_string(&tessagraph_dto::ProjectsDto {
                multi_project_mode: reg.multi,
                default_id: reg.default_id.clone(),
                projects,
            })?;
            let header = tiny_http::Header::from_bytes("Content-Type", "application/json")
                .map_err(|_| anyhow::anyhow!("invalid header"))?;
            let response = Response::from_string(body).with_header(header);
            let _ = request.respond(response);
            Ok(())
        }
        Method::Post => {
            if !reg.multi {
                return respond_error(
                    request,
                    409,
                    "project creation is reserved for --projects-dir mode",
                );
            }
            let dir = reg
                .dir
                .clone()
                .ok_or_else(|| anyhow::anyhow!("multi-project mode without a directory"))?;
            let body = read_body(&mut request)?;
            let parsed: Value =
                serde_json::from_str(&body).map_err(|e| anyhow::anyhow!("invalid payload: {e}"))?;
            let id = parsed
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let name = parsed
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if !valid_slug(&id) {
                return respond_error(
                    request,
                    400,
                    "invalid project id (expected: [a-z0-9][a-z0-9-]{0,63})",
                );
            }
            if name.is_empty() {
                return respond_error(request, 400, "project name is required");
            }
            let target = dir.join(&id);
            if target.exists() || reg.get(&id).is_some() {
                return respond_error(request, 409, &format!("project \"{id}\" already exists"));
            }
            // Scaffold: minimal project initialised by the engine (canonical
            // config, default docs, items/, templates/), then a git repo.
            tessagraph_core::store::Project::init(&target, &name, &id.to_uppercase())?;
            let git_ok = (|| -> bool {
                let run = |args: &[&str]| -> bool {
                    std::process::Command::new("git")
                        .current_dir(&target)
                        .args(args)
                        .output()
                        .map(|o| o.status.success())
                        .unwrap_or(false)
                };
                if !run(&["init"]) {
                    return false;
                }
                let _ = run(&["add", "-A", "-f"]);
                run(&[
                    "-c",
                    "user.email=tessagraph@local",
                    "-c",
                    "user.name=tessagraph",
                    "commit",
                    "-qm",
                    "init",
                ])
            })();
            if !git_ok {
                eprintln!("[projects] git unavailable — baselines disabled for {id}");
            }
            let app = load_app(target)?;
            {
                let mut map = reg.projects.write().unwrap_or_else(|e| e.into_inner());
                map.insert(
                    id.clone(),
                    ProjectEntry {
                        app,
                        name: name.clone(),
                    },
                );
            }
            let body = serde_json::to_string(&tessagraph_dto::ProjectDto {
                id,
                name,
                default: false,
            })?;
            let header = tiny_http::Header::from_bytes("Content-Type", "application/json")
                .map_err(|_| anyhow::anyhow!("invalid header"))?;
            let response = Response::from_string(body).with_header(header);
            let _ = request.respond(response);
            Ok(())
        }
        Method::Delete => projects_delete(reg, request),
        _ => respond_error(request, 405, "unsupported method on /api/projects"),
    }
}

/// DELETE /api/projects?id=<slug> — project trash (multi mode):
/// the directory is renamed `<id>.deleted-<nanos>` (manual recovery
/// possible), the project disappears from the registry without immediate loss.
fn projects_delete(reg: &Registry, request: Request) -> Result<()> {
    if !reg.multi {
        return respond_error(request, 409, "deletion is reserved for --projects-dir mode");
    }
    let dir = reg
        .dir
        .clone()
        .ok_or_else(|| anyhow::anyhow!("multi-project mode without a directory"))?;
    let url = request.url();
    let mut id = String::new();
    if let Some(q) = url.split('?').nth(1) {
        for pair in q.split('&') {
            let mut kv = pair.splitn(2, '=');
            if kv.next() == Some("id") {
                id = kv.next().unwrap_or("").to_string();
            }
        }
    }
    if !valid_slug(&id) {
        return respond_error(request, 400, "invalid project id");
    }
    if id == reg.default_id {
        return respond_error(request, 409, "the default project cannot be deleted");
    }
    let target = dir.join(&id);
    if !target.is_dir() {
        return respond_error(request, 404, "project not found");
    }
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let trash_name = format!("{id}.deleted-{nanos}");
    std::fs::rename(&target, dir.join(&trash_name))?;
    reg.projects
        .write()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&id);
    let body = json!({ "id": id, "deleted": true, "trash": trash_name }).to_string();
    let header = tiny_http::Header::from_bytes("Content-Type", "application/json")
        .map_err(|_| anyhow::anyhow!("invalid header"))?;
    let _ = request.respond(Response::from_string(body).with_header(header));
    Ok(())
}

/// Resolving a scoped URL `/api/p/<id>/...` → (app, rewritten URL).
/// Every existing route is automatically scoped; unscoped URLs
/// are routed to the default project (backward compatibility).
fn resolve_request(
    reg: &Registry,
    url: &str,
) -> std::result::Result<(Arc<App>, String), (u16, &'static str)> {
    let (path, q) = match url.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (url, None),
    };
    if let Some(rest) = path.strip_prefix("/api/p/") {
        let (id, tail) = match rest.split_once('/') {
            Some((i, t)) => (i, t),
            None => (rest, ""),
        };
        if !valid_slug(id) {
            return Err((400, "invalid project id"));
        }
        let Some(app) = reg.get(id) else {
            return Err((404, "unknown project"));
        };
        let qpart = q.map(|x| format!("?{x}")).unwrap_or_default();
        return Ok((app, format!("/api/{tail}{qpart}")));
    }
    let app = reg.get(&reg.default_id).ok_or((404, "no default project"))?;
    Ok((app, url.to_string()))
}

/// Welcome loop: resolves the project per request then delegates.
pub fn serve_registry(server: Server, reg: Arc<Registry>) -> Result<()> {
    let _ = START.set(std::time::Instant::now());
    for request in server.incoming_requests() {
        let reg = Arc::clone(&reg);
        let u = request.url().to_string();
        eprintln!("[acc] +{}ms spawn {}", el(), u);
        std::thread::spawn(move || {
            eprintln!("[thd] +{}ms start {}", el(), u);
            let path_only = u.split('?').next().unwrap_or("/").to_string();
            if path_only == "/api/projects" {
                if let Err(err) = projects_route(&reg, request) {
                    eprintln!("request failed: {err:#}");
                }
                return;
            }
            // v0.1.16 — any write (POST/PATCH/PUT/DELETE) invalidates the
            // project cache: the next read re-parses the tree.
            let wrote = *request.method() != Method::Get && *request.method() != Method::Head;
            match resolve_request(&reg, &u) {
                Ok((app, rewritten)) => {
                    if let Err(err) = handle(&app, request, Some(rewritten)) {
                        eprintln!("request failed: {err:#}");
                    }
                    if wrote {
                        invalidate_project(&app);
                    }
                }
                Err((code, msg)) => {
                    if let Err(err) = respond_error(request, code, msg) {
                        eprintln!("request failed: {err:#}");
                    }
                }
            }
        });
    }
    Ok(())
}

/// The API has no authentication: listening beyond the local machine is an
/// explicit choice of the operator (`--host`), and it is announced.
fn listen_addr(host: std::net::IpAddr, port: u16) -> std::net::SocketAddr {
    if !host.is_loopback() {
        eprintln!(
            "warning: listening on {host} — the API has no authentication, \
             anyone who can reach this address can read and edit the projects"
        );
    }
    std::net::SocketAddr::new(host, port)
}

/// Single-project mode (backward-compatible `--root`): one default project.
pub fn serve(root: PathBuf, host: std::net::IpAddr, port: u16) -> Result<()> {
    let id = root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("default")
        .to_string();
    let app = load_app(root.clone())?;
    let name = project_display_name(&app.root);
    let mut map = std::collections::HashMap::new();
    map.insert(id.clone(), ProjectEntry { app, name });
    let addr = listen_addr(host, port);
    let server = Server::http(addr).map_err(|e| anyhow::anyhow!("cannot bind {addr}: {e}"))?;
    println!("tessagraph ui on http://localhost:{port}  (single project: {id})");
    serve_registry(
        server,
        Arc::new(Registry {
            multi: false,
            dir: None,
            default_id: id,
            projects: std::sync::RwLock::new(map),
        }),
    )
}

/// Multi-project mode (`--projects-dir <DIR>`): every subdirectory
/// carrying a canonical config is exposed as an independent project.
pub fn serve_projects(dir: PathBuf, host: std::net::IpAddr, port: u16) -> Result<()> {
    let scanned = scan_projects_dir(&dir);
    if scanned.is_empty() {
        anyhow::bail!("no valid project in {}", dir.display());
    }
    let Some(default_id) = scanned.first().map(|(id, _)| id.clone()) else {
        anyhow::bail!("no valid project");
    };
    for (id, name) in &scanned {
        println!("project: {id} — {name}");
    }
    let addr = listen_addr(host, port);
    let server = Server::http(addr).map_err(|e| anyhow::anyhow!("cannot bind {addr}: {e}"))?;
    println!(
        "tessagraph ui on http://localhost:{port}  (multi-project: {} projects)",
        scanned.len()
    );
    serve_registry(
        server,
        Arc::new(Registry {
            multi: true,
            dir: Some(dir),
            default_id,
            projects: std::sync::RwLock::new(std::collections::HashMap::new()),
        }),
    )
}

fn handle(app: &App, request: Request, url_override: Option<String>) -> Result<()> {
    let t0 = std::time::Instant::now();
    let m = request.method().to_string();
    let u = request.url().to_string();
    let r = handle_inner(app, request, url_override);
    eprintln!(
        "[req] {} {} -> {} in {}ms",
        m,
        u,
        if r.is_ok() { "ok" } else { "err" },
        t0.elapsed().as_millis()
    );
    r
}

fn handle_inner(app: &App, mut request: Request, url_override: Option<String>) -> Result<()> {
    let url = url_override.unwrap_or_else(|| request.url().to_string());
    let path = url.split('?').next().unwrap_or("/").to_string();
    let query = url.split_once('?').map(|(_, q)| q).unwrap_or("");
    let method = request.method().clone();

    // SPIKE-20: nomenclature — the UID (type-context-number display template,
    // same number as the ID key-number) serves the UI views; computed by the
    // exact function of the rendering engine.
    if method == Method::Get && path == "/api/uidmap" {
        return uid_map(app, request);
    }

    // Binary route: the signed review dossier, compiled on demand.
    if method == Method::Get && path == "/api/review/dossier.pdf" {
        return dossier_pdf(app, request);
    }

    // SPIKE-19: AG-Grid edit grid — vendored, served statically. (The /ui block
    // only serves index.html for any non typst-wysiwyg path: impossible to get through.)
    if method == Method::Get && path == "/api/aggrid.js" {
        return aggrid_js(app, request);
    }

    // SPIKE-14 (R-15/R-21): the Word view — embedded typst-wysiwyg bundle, served statically.
    if method == Method::Get
        && (path == "/ui" || path.starts_with("/ui/") || path.starts_with("/typst-wysiwyg/"))
    {
        let rel = if path.starts_with("/typst-wysiwyg/") {
            path.trim_start_matches("/typst-wysiwyg/")
        } else {
            "index.html"
        };
        let (code, bytes, ctype) = match crate::ui_files::ui_lookup(rel) {
            Some((_, bytes, ctype)) => (200u16, bytes as &[u8], *ctype),
            None => (
                404u16,
                b"{\"error\":\"ui file not found\"}" as &[u8],
                "application/json",
            ),
        };
        let headers = vec![http_header(b"Content-Type", ctype.as_bytes())?];
        let len = bytes.len();
        return request
            .respond(tiny_http::Response::new(
                tiny_http::StatusCode(code),
                headers,
                std::io::Cursor::new(bytes),
                Some(len),
                None,
            ))
            .map_err(|e| e.into());
    }

    // v0.1.3 — the embedded Vue/Vite front bundle is served on `/` and
    // `/assets/*`, with a strict CSP: `default-src 'self'` — everything is
    // bundled locally by Vite, no external request at runtime.
    if method == Method::Get && (path == "/" || path.starts_with("/assets/")) {
        let rel = if path == "/" {
            "index.html"
        } else {
            path.trim_start_matches('/')
        };
        let (code, bytes, ctype) = match web_files::lookup(rel) {
            Some((bytes, ctype)) => (200u16, bytes, ctype),
            None => (
                404u16,
                b"{\"error\":\"web asset not found\"}" as &[u8],
                "application/json",
            ),
        };
        let mut headers = vec![http_header(b"Content-Type", ctype.as_bytes())?];
        if code == 200 && ctype.starts_with("text/html") {
            headers.push(http_header(
                b"Content-Security-Policy",
                b"default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'",
            )?);
        }
        let len = bytes.len();
        return request
            .respond(tiny_http::Response::new(
                tiny_http::StatusCode(code),
                headers,
                std::io::Cursor::new(bytes),
                Some(len),
                None,
            ))
            .map_err(|e| e.into());
    }

    let (status, body, ctype) = match (method, path.as_str()) {
        (Method::Get, "/api/bootstrap") => (200, bootstrap(app)?, "application/json"),
        (Method::Get, "/api/items") => (200, list_items(app, query)?, "application/json"),
        (Method::Get, "/api/search") => (200, search::search_all(app, query)?, "application/json"),
        (Method::Get, "/api/trace/analysis") => (200, trace::analysis(app)?, "application/json"),
        (Method::Get, "/api/trace/impact") => (200, trace::impact(app, query)?, "application/json"),
        (Method::Get, "/api/linkrels") => {
            // TESSAGRAPH step 7: the project schema's link vocabulary —
            // options of the Split View "Link A → B" picker.
            (200, linkrels_json(app)?, "application/json")
        }
        (Method::Get, p) if p.starts_with("/api/doc/") && p.ends_with("/export.xlsx") => {
            // v0.1.0 — Excel export (menu "Export ▾ → Excel (.xlsx)").
            let id = p
                .trim_start_matches("/api/doc/")
                .trim_end_matches("/export.xlsx")
                .to_string();
            return doc_export_xlsx(app, &id, request);
        }
        (Method::Post, "/api/import/xlsx") => {
            // v0.1.1 — Excel import (menu "Data ▾ → Import Excel (.xlsx)…").
            return import_xlsx_route(app, request, query);
        }
        (Method::Get, p) if p.starts_with("/api/doc/") && p.ends_with("/export.pdf") => {
            // SPIKE-55: PDF export of a document (PDF button of the bar).
            let id = p
                .trim_start_matches("/api/doc/")
                .trim_end_matches("/export.pdf")
                .to_string();
            return doc_export_pdf(app, &id, request);
        }
        (Method::Get, p) if p.starts_with("/api/doc/") && p.ends_with("/diagram.svg") => {
            // TESSAGRAPH step 4: the document schema (tessagraph-layout) —
            // consumed by the Schemas view of the Dioxus UI. `?folio=N`
            // picks the folio (1 by default).
            let id = p
                .trim_start_matches("/api/doc/")
                .trim_end_matches("/diagram.svg")
                .to_string();
            let folio_no = query
                .split('&')
                .filter_map(|pair| pair.split_once('='))
                .find(|(k, _)| *k == "folio")
                .and_then(|(_, v)| v.parse::<usize>().ok())
                .unwrap_or(1);
            match diagram_svg(app, &id, folio_no) {
                Ok(svg) => (200, svg, "image/svg+xml"),
                Err(e) => (404, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Get, p) if p.starts_with("/api/doc/") && p.ends_with("/diagram.pdf") => {
            // TESSAGRAPH step 6: PDF export of the schemas (Typst folios on
            // ISO paper) — `?format=a3|a4`, A3 landscape by default.
            let id = p
                .trim_start_matches("/api/doc/")
                .trim_end_matches("/diagram.pdf")
                .to_string();
            let paper = query
                .split('&')
                .filter_map(|pair| pair.split_once('='))
                .find(|(k, _)| *k == "format")
                .map(|(_, v)| v.to_ascii_lowercase())
                .unwrap_or_else(|| "a3".to_string());
            let format = match paper.as_str() {
                "a3" => tessagraph_typst::folio::PaperFormat::A3,
                "a4" => tessagraph_typst::folio::PaperFormat::A4,
                other => {
                    return respond_json_error(
                        request,
                        400,
                        &format!("invalid `format` parameter: `{other}` (expected: a3|a4)"),
                    );
                }
            };
            return match diagram_pdf_bytes(app, &id, format) {
                Ok(bytes) => respond_pdf(request, &bytes, &format!("{id}-schemas.pdf")),
                Err(e) => respond_json_error(request, 404, &e.to_string()),
            };
        }
        // v0.1.7: JSON redline — the same diff as the PDF, serialised for the
        // inline rendering in the Document View (Oxynote-style).
        (Method::Get, p) if p.starts_with("/api/doc/") && p.ends_with("/redline") => {
            let id = p
                .trim_start_matches("/api/doc/")
                .trim_end_matches("/redline")
                .to_string();
            let mut from = "worktree".to_string();
            let mut to = "worktree".to_string();
            for (k, v) in query.split('&').filter_map(|pair| pair.split_once('=')) {
                let v = urldecode(v);
                if k == "from" {
                    from = v.clone();
                }
                if k == "to" {
                    to = v;
                }
            }
            return match redline_json(app, &id, &from, &to) {
                Ok(body) => respond_json_ok(request, &body),
                Err(e) => respond_json_error(request, 400, &e.to_string()),
            };
        }
        (Method::Get, p) if p.starts_with("/api/doc/") && p.ends_with("/redline.pdf") => {
            // TESSAGRAPH step 6: PDF redline export between two references
            // (`worktree`, baseline name or VCS revision) — explicit JSON
            // error if a reference is invalid.
            let id = p
                .trim_start_matches("/api/doc/")
                .trim_end_matches("/redline.pdf")
                .to_string();
            let mut from = "worktree".to_string();
            let mut to = "worktree".to_string();
            for (k, v) in query.split('&').filter_map(|pair| pair.split_once('=')) {
                let v = urldecode(v);
                if k == "from" {
                    from = v.clone();
                }
                if k == "to" {
                    to = v;
                }
            }
            return match redline_pdf_bytes(app, &id, &from, &to) {
                Ok(bytes) => respond_pdf(request, &bytes, &format!("{id}-redline.pdf")),
                Err(e) => respond_json_error(request, 400, &e.to_string()),
            };
        }
        (Method::Get, p) if p.starts_with("/api/doc/") => {
            let id = p.trim_start_matches("/api/doc/");
            (
                200,
                embed_local_images(&doc_view_json(app, id)?, &app.root),
                "application/json",
            )
        }
        (Method::Get, p) if p.starts_with("/api/item/") && p.ends_with("/body.typ") => {
            // SPIKE-15 (R-15): the artefact body in Typst form for the canvas.
            let id = p.trim_start_matches("/api/item/").trim_end_matches("/body.typ");
            let v: serde_json::Value = serde_json::from_str(&item_json(app, id, true)?)?;
            let body_md = v.get("body_md").and_then(|b| b.as_str()).unwrap_or("");
            let typ = tessagraph_core::md::to_typst(body_md, &std::collections::HashSet::new());
            (200, typ, "text/plain; charset=utf-8")
        }
        (Method::Get, p) if p.starts_with("/api/item/") => {
            let id = p.trim_start_matches("/api/item/");
            // SPIKE-37: self-healing — the in-memory index can be stale (item
            // created outside the server, on-disk index fresher than startup).
            // The document view read the disk and displayed the item while
            // GET answered 404: inconsistency. We resync the index from disk ONCE
            // before admitting failure.
            match item_json(app, id, true) {
                Ok(v) => (200, v, "application/json"),
                Err(first) => {
                    let healed = (|| -> Result<String> {
                        // v0.1.9 — serialise the self-healing path: N concurrent
                        // failing requests must not launch N `Index::open` +
                        // `sync()` simultaneously on the same sqlite (storm of
                        // "database is locked" → 404, up to the ABBA deadlock
                        // sqlite lock ↔ `app.index` observed at browser boot:
                        // 2 requests left hanging forever, empty #app, zero error).
                        // SPIKE-37b (kept): release every lock BEFORE re-calling
                        // `item_json`, which re-takes `load_lock` via `load_project` and
                        // `app.index` — std Mutex is not reentrant.
                        let _heal = app.load_lock.lock().unwrap_or_else(|e| e.into_inner());
                        let project = Project::load(&app.root)?;
                        let mut idx = Index::open(&project.root.join(Index::DEFAULT_PATH), &project.root)?;
                        idx.sync()?;
                        {
                            let mut guard = app.index.lock().unwrap_or_else(|e| e.into_inner());
                            *guard = idx;
                        }
                        drop(_heal);
                        item_json(app, id, true)
                    })();
                    match healed {
                        Ok(v) => (200, v, "application/json"),
                        Err(_) => (404, error_json(&first.to_string()), "application/json"),
                    }
                }
            }
        }
        // SPIKE-35: item creation from the UI.
        (Method::Post, "/api/item") => {
            let body = read_body(&mut request)?;
            match item_create(app, &body) {
                Ok(v) => {
                    // MIGRATION-TESSAGRAPH: the shared states see the created
                    // item immediately — no client retry.
                    caches_after_create(app, &v);
                    (200, v, "application/json")
                }
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Patch, p) if p.starts_with("/api/item/") => {
            let id = p.trim_start_matches("/api/item/").to_string();
            let body = read_body(&mut request)?;
            let parsed: Result<Value> = serde_json::from_str(&body).context("invalid patch payload");
            let outcome = parsed.and_then(|patch| patch_item(app, &id, &patch));
            match outcome {
                Ok(v) => (200, v, "application/json"),
                Err(e) => match e.downcast_ref::<Conflict>() {
                    Some(c) => (
                        409,
                        json!({
                            "error": "conflict",
                            "message": c.to_string(),
                            "expected_revision": c.expected,
                            "current_revision": c.current,
                            "current": c.current_state,
                        })
                        .to_string(),
                        "application/json",
                    ),
                    None => match e.downcast_ref::<TableLocked>() {
                        Some(t) => (
                            409,
                            json!({
                                "error": "locked-table",
                                "message": t.to_string(),
                            })
                            .to_string(),
                            "application/json",
                        ),
                        None => (400, error_json(&e.to_string()), "application/json"),
                    },
                },
            }
        }
        (Method::Post, "/api/trash") => {
            let body = read_body(&mut request)?;
            let parsed: Value =
                serde_json::from_str(&body).map_err(|e| anyhow::anyhow!("invalid payload: {e}"))?;
            let kind = parsed
                .get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let id = parsed
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            match trash_move(app, &kind, &id) {
                Ok(v) => (200, v.to_string(), "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Get, "/api/trash") => match trash_list(app) {
            Ok(v) => (200, v.to_string(), "application/json"),
            Err(e) => (400, error_json(&e.to_string()), "application/json"),
        },
        (Method::Post, "/api/trash/restore") => {
            let body = read_body(&mut request)?;
            let parsed: Value =
                serde_json::from_str(&body).map_err(|e| anyhow::anyhow!("invalid payload: {e}"))?;
            let kind = parsed
                .get("kind")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let id = parsed
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            match trash_restore(app, &kind, &id) {
                Ok(v) => (200, v.to_string(), "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Get, "/api/workflow") => (200, workflow_json(app)?, "application/json"),
        (Method::Put, "/api/workflow") => {
            let body = read_body(&mut request)?;
            match save_workflow(app, &body) {
                Ok(v) => (200, v, "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Get, "/api/suspects") => (200, suspects_json(app)?, "application/json"),
        // SPIKE-46: document tree (workspaces) — persisted in
        // .tessagraph/doctree.json; named folders (needs, requirements,
        // design…), documents filed inside.
        // v0.1.8 — nested workspaces: recursive tree persisted in
        // .tessagraph/doctree.json; backward-compatible read (the old
        // one-level `folders` format is returned normalised as `nodes`).
        (Method::Get, "/api/doctree") => {
            let p = tessagraph_core::store::config_dir(&app.root).join("doctree.json");
            let raw = std::fs::read_to_string(&p).unwrap_or_else(|_| r#"{"nodes":[]}"#.to_string());
            let parsed: Value = serde_json::from_str(&raw).unwrap_or_else(|_| json!({ "nodes": [] }));
            (200, doctree_normalize(&parsed)?.to_string(), "application/json")
        }
        (Method::Put, "/api/doctree") => {
            let body = read_body(&mut request)?;
            let parsed: Value = serde_json::from_str(&body).context("invalid tree payload")?;
            // Recursive validation WITHOUT truncation: every node must carry
            // a `name`, `docs`/`children` stay arrays, ids
            // are unique (missing ones are generated server-side).
            let normalized = doctree_normalize(&parsed)?;
            let dir = tessagraph_core::store::config_dir(&app.root);
            std::fs::create_dir_all(&dir)?;
            std::fs::write(
                dir.join("doctree.json"),
                serde_json::to_string_pretty(&normalized)?,
            )?;
            (200, json!({"ok": true}).to_string(), "application/json")
        }
        (Method::Get, "/api/baselines") => (200, baselines_json(app)?, "application/json"),
        (Method::Post, "/api/baselines") => {
            let body = read_body(&mut request)?;
            match create_baseline(app, &body) {
                Ok(v) => (200, v, "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Post, p) if p.starts_with("/api/baselines/") && p.ends_with("/verify") => {
            let name = p
                .trim_start_matches("/api/baselines/")
                .trim_end_matches("/verify");
            match verify_baseline(app, name) {
                Ok(v) => (200, v, "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Get, "/api/collections") => (200, collections_json(app)?, "application/json"),
        (Method::Post, "/api/collections") => {
            let body = read_body(&mut request)?;
            match create_collection(app, &body) {
                Ok(v) => (200, v, "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Get, "/api/events") => {
            let actor = param(query, "actor").unwrap_or_else(|| ACTOR_DEFAULT.to_string());
            return stream_events(app, request, actor, query);
        }
        (Method::Get, "/api/history") => {
            let id = param(query, "id").unwrap_or_default();
            match history_json(app, &id) {
                Ok(v) => (200, v, "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Get, "/api/history/diff") => {
            let id = param(query, "id").unwrap_or_default();
            let from = param(query, "from").and_then(|v| v.parse().ok()).unwrap_or(1);
            let to = param(query, "to").and_then(|v| v.parse().ok()).unwrap_or(1);
            match history_diff_json(app, &id, from, to) {
                Ok(v) => (200, v, "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Get, "/api/review") => match review_json(app) {
            Ok(v) => (200, v, "application/json"),
            Err(e) => (400, error_json(&e.to_string()), "application/json"),
        },
        (Method::Get, "/api/comments") => {
            let id = param(query, "id").unwrap_or_default();
            match comments_json(app, &id) {
                Ok(v) => (200, v, "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Post, "/api/comments") => {
            let body = read_body(&mut request)?;
            let payload: Value = serde_json::from_str(&body).context("invalid comment")?;
            match add_comment(app, &payload) {
                Ok(v) => (200, v, "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Post, "/api/comments/resolve") => {
            let body = read_body(&mut request)?;
            let payload: Value = serde_json::from_str(&body).context("invalid payload")?;
            let uid = payload
                .get("uid")
                .and_then(|v| v.as_i64())
                .context("missing uid")?;
            let resolved = payload.get("resolved").and_then(|v| v.as_bool()).unwrap_or(true);
            let index = app.index.lock().unwrap_or_else(|e| e.into_inner());
            index.resolve_comment(uid, resolved)?;
            (200, json!({"ok": true}).to_string(), "application/json")
        }
        (Method::Post, "/api/approvals") => {
            let body = read_body(&mut request)?;
            let payload: Value = serde_json::from_str(&body).context("invalid approval")?;
            match add_approval(app, &payload) {
                Ok(v) => (200, v, "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Post, "/api/bulk") => {
            let body = read_body(&mut request)?;
            let payload: Value = serde_json::from_str(&body).context("invalid bulk payload")?;
            match bulk_status(app, &payload) {
                Ok(v) => (200, v, "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Get, p) if p.starts_with("/api/docspec/") => {
            let id = p.trim_start_matches("/api/docspec/").to_string();
            match doc_spec_json(app, &id) {
                Ok(v) => (200, v, "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Put, p) if p.starts_with("/api/docspec/") => {
            let id = p.trim_start_matches("/api/docspec/").to_string();
            let body = read_body(&mut request)?;
            match save_doc_spec(app, &id, &body) {
                Ok(v) => (200, v, "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Get, "/api/template") => match read_template(app, query) {
            Ok(v) => (200, v, "application/json"),
            Err(e) => (400, error_json(&e.to_string()), "application/json"),
        },
        (Method::Put, "/api/template") => {
            let body = read_body(&mut request)?;
            match write_template(app, query, &body) {
                Ok(v) => (200, v, "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Get, "/api/presentation") => (200, presentation_json(app)?, "application/json"),
        (Method::Put, "/api/presentation") => {
            let body = read_body(&mut request)?;
            match save_presentation(app, &body) {
                Ok(v) => (200, v, "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Get, "/api/doctypes") => (200, doctypes_json(app), "application/json"),
        (Method::Put, p) if p.starts_with("/api/doctypes/") => {
            let id = p.trim_start_matches("/api/doctypes/").to_string();
            let body = read_body(&mut request)?;
            match save_doctype(app, &id, &body) {
                Ok(v) => (200, v, "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Get, "/api/schema") => (200, schema_json(app), "application/json"),
        (Method::Put, "/api/schema") => {
            let body = read_body(&mut request)?;
            match save_schema(app, &body) {
                Ok(v) => (200, v, "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Get, "/api/export/preview") => return export_preview(app, request, query),
        (Method::Get, "/api/changes") => match changes_json(app, query) {
            Ok(v) => (200, v, "application/json"),
            Err(e) => (400, error_json(&e.to_string()), "application/json"),
        },
        (Method::Get, "/api/review/dossier") => match dossier_json(app) {
            Ok(v) => (200, v, "application/json"),
            Err(e) => (400, error_json(&e.to_string()), "application/json"),
        },
        _ => (404, error_json("not found"), "application/json"),
    };

    let header = http_header(b"Content-Type", ctype.as_bytes())?;
    let response = Response::from_string(body)
        .with_status_code(status)
        .with_header(header);
    let _ = request.respond(response);
    Ok(())
}

fn read_body(request: &mut Request) -> Result<String> {
    let mut buf = String::new();
    request.as_reader().read_to_string(&mut buf)?;
    if buf.is_empty() {
        bail!("empty request body");
    }
    Ok(buf)
}

fn error_json(msg: &str) -> String {
    json!({ "error": msg }).to_string()
}

fn bootstrap(app: &App) -> Result<String> {
    let project = cached_project(app)?;
    let index = app.index.lock().unwrap_or_else(|e| e.into_inner());
    let cfg = &project.config;
    let kinds: Vec<tessagraph_dto::BootstrapKindDto> = Kind::all()
        .iter()
        .map(|k| tessagraph_dto::BootstrapKindDto {
            kind: k.as_str().to_string(),
            label: k.label().to_string(),
            prefix: cfg.prefix(*k).to_string(),
            count: index
                .query(&Query {
                    kind: Some(k.as_str().into()),
                    limit: 1,
                    ..Default::default()
                })
                .map(|_| 0)
                .unwrap_or(0),
        })
        .collect();
    let counts: Value = index
        .status_histogram()?
        .into_iter()
        .map(|(k, v)| (k, json!(v)))
        .collect::<serde_json::Map<_, _>>()
        .into();

    // MIGRATION-TESSAGRAPH: typed response — the index aggregates (attr_keys,
    // total, kind_counts, by_status) stay opaque JSON values, their
    // shapes belong to the index.
    Ok(serde_json::to_string(&tessagraph_dto::BootstrapDto {
        project: tessagraph_dto::ProjectInfoDto {
            name: cfg.project.clone(),
            key: cfg.key.clone(),
        },
        kinds,
        statuses: Status::all()
            .iter()
            .map(|s| s.as_str().to_string())
            .collect::<Vec<_>>(),
        workflow: cfg
            .workflow
            .iter()
            .map(|(k, v)| {
                (
                    k.to_string(),
                    v.iter().map(|s| s.as_str().to_string()).collect::<Vec<_>>(),
                )
            })
            .collect(),
        docs: cfg
            .docs
            .iter()
            .map(|d| tessagraph_dto::DocInfoDto {
                id: d.id.clone(),
                title: if d.title.trim().is_empty() {
                    d.id.clone()
                } else {
                    d.title.clone()
                },
                kinds: d.kinds.iter().map(|k| k.as_str().to_string()).collect(),
                template: d.template.clone(),
                synthetic: d.template == "traceability",
            })
            .collect(),
        attr_keys: serde_json::to_value(index.attr_keys()?)?,
        total: serde_json::to_value(index.count()?)?,
        kind_counts: serde_json::to_value(index.kind_counts()?)?,
        by_status: counts,
    })?)
}

/// Schema of a document as SVG (`GET /api/doc/{id}/diagram.svg`) —
/// typed graph (`tessagraph-layout`), partitioned into folios, matched
/// connectors. `?folio=N` picks the folio (1 by default); the root's
/// `data-folios` attribute carries the total count (navigation
/// client-side).
fn diagram_svg(app: &App, doc: &str, folio_no: usize) -> Result<String> {
    let project = cached_project(app)?;
    let g = tessagraph_layout::trace_graph(&project, doc)?;
    let mut folios = tessagraph_layout::partition(&g, 6)?;
    if folios.is_empty() {
        bail!("document `{doc}` has no items");
    }
    let folio_no = folio_no.clamp(1, folios.len());
    let mut layouts = Vec::new();
    for f in folios.iter_mut() {
        layouts.push(tessagraph_layout::layout_folio(f)?);
    }
    tessagraph_layout::match_connectors(&mut folios);
    // Unique directory per call: a plain PID shares it across all the
    // tests of the same process, and the final `remove_dir_all` of a concurrent
    // render deletes another's SVG (io NotFound). An atomic counter isolates
    // each render.
    static DIAG_SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "tessagraph-diagram-{}-{}",
        std::process::id(),
        DIAG_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir)?;
    let idx = folio_no - 1;
    let path = dir.join(format!("{doc}-F{folio_no:02}.svg"));
    let layout = layouts.get(idx).context("folio missing (layouts)")?;
    let folio = folios.get(idx).context("folio missing (folios)")?;
    tessagraph_layout::render_svg(layout, folio, &path)?;
    let svg = std::fs::read_to_string(&path)?;
    let total = folios.len();
    let _ = std::fs::remove_dir_all(&dir);
    Ok(svg.replacen("<svg ", &format!("<svg data-folios=\"{total}\" "), 1))
}

fn list_items(app: &App, raw_query: &str) -> Result<String> {
    let mut q = Query::default();
    let mut total_filters = Query::default();
    for pair in raw_query.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let v = urldecode(v);
        match k {
            "kind" if !v.is_empty() => q.kind = Some(v.clone()),
            "status" if !v.is_empty() => q.status = Some(v.clone()),
            "q" if !v.is_empty() => q.text = Some(v.clone()),
            "doc" if !v.is_empty() => q.doc = Some(v.clone()),
            "sort" => q.sort = v,
            "desc" => q.desc = v == "1",
            "limit" => q.limit = v.parse().unwrap_or(200).min(2000),
            "offset" => q.offset = v.parse().unwrap_or(0),
            _ => {}
        }
    }
    // Filter-only query to know how many rows match, not just this page.
    total_filters.kind = q.kind.clone();
    total_filters.status = q.status.clone();
    total_filters.text = q.text.clone();
    total_filters.doc = q.doc.clone();
    total_filters.doc_kinds = q.doc_kinds.clone();
    total_filters.limit = 1;
    total_filters.offset = 0;

    // v0.1.8 — grid membership = document membership: explicit `doc`
    // OR (empty doc AND kind routed by default to the document) — same rule
    // as `Project::doc_items`. The doctree ranking is organisational:
    // it can no longer make an item "disappear" from the grid.
    if let Some(doc_id) = q.doc.clone() {
        let project = cached_project(app)?;
        if let Some(def) = project.config.doc(&doc_id) {
            q.doc_kinds = def.kinds.iter().map(|k| k.as_str().to_string()).collect();
        }
    }
    let index = app.index.lock().unwrap_or_else(|e| e.into_inner());
    let rows = index.query(&q)?;
    let total = index
        .query(&Query {
            limit: 1_000_000,
            ..total_filters.clone()
        })?
        .len();

    // MIGRATION-TESSAGRAPH: typed response by the shared contract — same
    // fields as the historical JSON (mirror of the index row).
    // v0.1.0 — tabular provenance: the index does not carry the flag, the
    // loaded project (in memory) knows whether the item comes from `tables/`.
    let project = cached_project(app)?;
    let items: Vec<tessagraph_dto::GridItemDto> = rows
        .iter()
        .map(|r| tessagraph_dto::GridItemDto {
            id: r.id.clone(),
            kind: r.kind.clone(),
            title: r.title.clone(),
            status: r.status.clone(),
            revision: r.revision,
            owner: r.owner.clone(),
            doc: r.doc.clone(),
            section: r.section.clone(),
            attrs: r.attrs.clone(),
            links: r
                .links
                .iter()
                .map(|(rel, dst)| tessagraph_dto::LinkDto {
                    rel: rel.clone(),
                    to: dst.clone(),
                })
                .collect(),
            // v0.1.0 — tabular provenance exposed to clients (CSV badge).
            readonly: project.items.get(&r.id).map(|i| i.table).unwrap_or(false),
        })
        .collect();
    Ok(serde_json::to_string(&tessagraph_dto::GridItemsDto {
        total,
        items,
    })?)
}

// SPIKE-43: project images — replace src="/rel" with a data: URI
// (the server does not serve static files yet; an image inserted
// from the bar becomes immediately visible in the document view).
// v0.1.2 (ANSSI): proven bounds — `chunks(3)` never produces an
// empty chunk and the `& 63` mask addresses a 64-entry table; exception
// localised to this function.
#[allow(clippy::indexing_slicing)]
fn b64e(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for ch in data.chunks(3) {
        let b = [ch[0], *ch.get(1).unwrap_or(&0), *ch.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if ch.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if ch.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}
fn embed_local_images(html: &str, root: &std::path::Path) -> String {
    // SPIKE-43b: the /api/doc JSON escapes quotes — also look for
    // the src=\"/ form and restore it escaped.
    let raw = "src=\"/";
    let esc = "src=\\\"/";
    if !html.contains(raw) && !html.contains(esc) {
        return html.to_string();
    }
    let mut out = String::with_capacity(html.len() + 4096);
    let mut rest = html;
    loop {
        let pr = rest.find(raw);
        let pe = rest.find(esc);
        let p = match (pr, pe) {
            (Some(a), Some(b)) => Some(if a <= b { (a, false) } else { (b, true) }),
            (Some(a), None) => Some((a, false)),
            (None, Some(b)) => Some((b, true)),
            (None, None) => None,
        };
        let Some((p, escaped)) = p else {
            break;
        };
        out.push_str(&rest[..p]);
        rest = &rest[p..];
        let off = if escaped { 7 } else { 5 }; // skip src=" (7 bytes with the backslash) or src=" (5)
        let q = "\""; // the closing quote — same byte in both forms
        let Some(e) = rest[off..].find(q).map(|i| i + off) else {
            out.push_str(rest);
            break;
        };
        let mut path = rest[off..e].to_string();
        if escaped {
            path = path.trim_end_matches('\\').to_string();
        }
        let path = path.as_str();
        let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        let ext_ok = ["png", "jpg", "jpeg", "gif", "svg", "webp"]
            .iter()
            .any(|v| *v == ext);
        let abs = root.join(path.trim_start_matches('/'));
        if ext_ok && !path.contains("..") && abs.is_file() {
            if let Ok(data) = std::fs::read(&abs) {
                let mime = match ext.as_str() {
                    "jpg" => "jpeg",
                    "svg" => "svg+xml",
                    x => x,
                };
                if escaped {
                    out.push_str(&format!("src=\\\"data:image/{};base64,{}\\\"", mime, b64e(&data)));
                } else {
                    out.push_str(&format!("src=\"data:image/{};base64,{}\"", mime, b64e(&data)));
                }
                rest = &rest[e + 1..];
                continue;
            }
        }
        out.push_str(&rest[..e + 1]);
        rest = &rest[e + 1..];
    }
    out.push_str(rest);
    out
}

fn item_json(app: &App, id: &str, with_body: bool) -> Result<String> {
    let index = app.index.lock().unwrap_or_else(|e| e.into_inner());
    // v0.1.16 — lookup by identifier (SQL index, O(log n)): the old
    // linear scan capped at 5,000 rows (only DDs in id order) returned
    // 404 for every NED/REQ/TC and cost O(n) per GET.
    let row = index
        .query(&Query {
            id: Some(id.to_string()),
            limit: 1,
            ..Default::default()
        })?
        .into_iter()
        .next()
        .with_context(|| format!("no item `{id}` in the index — run `tessagraph index sync`"))?;
    // Release the index lock before `item_path`, which takes it again:
    // std::sync::Mutex is not reentrant, so nesting it deadlocks the request.
    drop(index);
    // v0.1.0 — tabular provenance: the index does not carry the flag, the
    // loaded project (in memory) knows whether the item comes from `tables/`.
    let readonly = cached_project(app)?
        .items
        .get(id)
        .map(|i| i.table)
        .unwrap_or(false);
    let path = item_path(app, id)?;
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let body_html = if with_body {
        embed_local_images(&tessagraph_core::md::to_html(&extract_body(&text)), &app.root)
    } else {
        String::new()
    };
    // MIGRATION-TESSAGRAPH: typed response by the shared contract.
    Ok(serde_json::to_string(&tessagraph_dto::ItemFullDto {
        id: row.id.clone(),
        kind: row.kind.clone(),
        title: row.title.clone(),
        status: row.status.clone(),
        revision: row.revision,
        owner: row.owner.clone(),
        doc: row.doc.clone(),
        section: row.section.clone(),
        attrs: row.attrs.clone(),
        links: row
            .links
            .iter()
            .map(|(rel, dst)| tessagraph_dto::LinkDto {
                rel: rel.clone(),
                to: dst.clone(),
            })
            .collect(),
        readonly,
        body_md: extract_body(&text),
        body_html,
    })?)
}

/// Strongly typed document view (DTO contract shared with the clients).
/// MIGRATION-TESSAGRAPH: no more ad hoc `json!` on the main route.
fn doc_view(app: &App, doc_id: &str) -> Result<tessagraph_dto::DocViewDto> {
    let project = cached_project(app)?;
    let doc = project
        .config
        .doc(doc_id)
        .with_context(|| format!("unknown document `{doc_id}`"))?
        .clone();
    // SPIKE-43: the custom title (written by PUT /api/docspec) wins over
    // the config.yaml one — otherwise the document header kept showing
    // the old title after a successful rename.
    let mut doc = doc;
    if tessagraph_core::docspec::DocSpec::path(&project.root, &doc.id).is_file() {
        let spec = tessagraph_core::docspec::DocSpec::load_or_default(&project.root, &doc);
        if !spec.title.trim().is_empty() {
            doc.title = spec.title;
        }
    }
    let items = project.doc_items(&doc);

    // SPIKE-55: merge by name (not only consecutive runs) — otherwise
    // items of the same non-adjacent section rendered the title twice.
    let mut sections: Vec<(String, Vec<tessagraph_dto::ItemDto>)> = Vec::new();
    for item in &items {
        let name = if item.section.trim().is_empty() {
            format!("{}s", item.kind.label())
        } else {
            item.section.trim().to_string() // SPIKE-55: normalised name
        };
        let links: Vec<tessagraph_dto::LinkDto> = item
            .links
            .iter()
            .map(|l| tessagraph_dto::LinkDto {
                rel: l.rel.clone(),
                to: l.to.clone(),
            })
            .collect();
        let value = tessagraph_dto::ItemDto {
            id: item.id.clone(),
            kind: item.kind.as_str().to_string(),
            kind_label: item.kind.label().to_string(),
            title: item.title.clone(),
            status: item.status.as_str().to_string(),
            revision: item.revision,
            // SPIKE-78: composed name (type-context-number template)
            uid: tessagraph_core::render::document_id(
                &project.config.prefix(item.kind),
                &item.pid,
                &item.id,
                &item.context,
            ),
            // SPIKE-66: the context is exposed at item level
            context: item.context.clone(),
            // v0.1.0 — tabular provenance exposed to clients (CSV badge).
            readonly: item.table,
            owner: item.owner.clone(),
            attrs: item.attrs.clone(),
            links,
            body_html: tessagraph_core::md::to_html(&item.body),
            body_md: item.body.clone(),
        };
        match sections.iter_mut().find(|(n, _)| *n == name) {
            Some((_, list)) => list.push(value),
            None => sections.push((name, vec![value])),
        }
    }

    Ok(tessagraph_dto::DocViewDto {
        doc: tessagraph_dto::DocRefDto {
            id: doc.id.clone(),
            title: if doc.title.trim().is_empty() {
                doc.id.clone()
            } else {
                doc.title.clone()
            },
            synthetic: doc.template == "traceability",
        },
        count: items.len(),
        sections: sections
            .into_iter()
            .map(|(name, items)| tessagraph_dto::SectionDto { name, items })
            .collect(),
    })
}

/// JSON variant of `doc_view` for the HTTP route (the frozen frontend reads this
/// JSON field by field — identical names guaranteed by the DTOs).
fn doc_view_json(app: &App, doc_id: &str) -> Result<String> {
    Ok(serde_json::to_string(&doc_view(app, doc_id)?)?)
}

fn item_path(app: &App, id: &str) -> Result<PathBuf> {
    let mut index = app.index.lock().unwrap_or_else(|e| e.into_inner());
    let lookup = |idx: &Index| {
        idx.connection()
            .query_row("SELECT path FROM items WHERE id = ?1", [id], |r| {
                r.get::<_, String>(0)
            })
            .ok()
    };
    // SPIKE-76: the index is only synchronous at startup — an item created
    // after the server launched never figured in it, and every PATCH on
    // it failed ("no item in the index"). Resync ONCE at the first
    // failure, then query again.
    if lookup(&index).is_none() {
        let _ = index.sync();
    }
    lookup(&index)
        .map(PathBuf::from)
        .with_context(|| format!("no item `{id}` in the index — run `tessagraph index sync`"))
}

/// MIGRATION-TESSAGRAPH: after a creation (the CLI `new` subcommand has
/// written the tree), the shared traceability and search states must see
/// the item immediately. The `item_create` response carries the identifier;
/// failing that, the states are rebuilt (rare path).
fn caches_after_create(app: &App, response_json: &str) {
    let parsed: Value = serde_json::from_str(response_json).unwrap_or(Value::Null);
    let id = parsed
        .get("id")
        .or_else(|| parsed.get("item").and_then(|i| i.get("id")))
        .and_then(|i| i.as_str())
        .unwrap_or("")
        .to_string();
    let item = if id.is_empty() {
        None
    } else {
        item_path(app, &id).ok().and_then(|p| {
            std::fs::read_to_string(&p)
                .ok()
                .and_then(|t| WorkItem::parse(&t).ok())
        })
    };
    match item {
        Some(item) => {
            {
                let mut t = app.trace.lock().unwrap_or_else(|e| e.into_inner());
                t.refresh_item(&item);
            }
            let mut s = app.search.lock().unwrap_or_else(|e| e.into_inner());
            let _ = s.reindex_item(&item);
        }
        None => {
            if let Ok(project) = load_project(app) {
                let mut t = app.trace.lock().unwrap_or_else(|e| e.into_inner());
                *t = trace::TraceState::from_project(&project);
                if let Ok(s) = search::SearchState::from_project(&project) {
                    let mut guard = app.search.lock().unwrap_or_else(|e| e.into_inner());
                    *guard = s;
                }
            }
        }
    }
}

fn extract_body(text: &str) -> String {
    let mut parts = text.splitn(3, "---");
    let _ = parts.next();
    let _ = parts.next();
    parts
        .next()
        .unwrap_or("")
        .trim_start_matches('\n')
        .trim_end()
        .to_string()
}

/// Field-level merge.
///
/// The client states the revision it based its edit on. Instead of rejecting the
/// whole patch when the artefact moved, each field is checked against the
/// revision at which *that field* last changed: unaffected fields apply, and
/// only the genuinely contested ones come back as conflicts.
// SPIKE-35: item creation from the UI — the server re-invokes itself
// (current_exe) as the `new` subcommand: number allocation, file
// format and index update stay those of the proven CLI path.
fn item_create(app: &App, payload: &str) -> Result<String> {
    let parsed: Value = serde_json::from_str(payload).map_err(|e| anyhow::anyhow!("invalid payload: {e}"))?;
    let kind = parsed
        .get("kind")
        .and_then(|v| v.as_str())
        .unwrap_or("requirement")
        .to_string();
    let title = parsed
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    if title.is_empty() {
        return Err(anyhow::anyhow!("title is required"));
    }
    // v0.1.7 — explicit target document: without it, the item was created without
    // `doc` (the CLI then attaches it by default) and did not appear in
    // the document selected in the UI.
    let doc = parsed
        .get("doc")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let project = load_project(app)?;
    let root = project.root.to_string_lossy().to_string();
    let mut cmd = std::process::Command::new(std::env::current_exe()?);
    cmd.args(["--root", &root, "new", &kind, &title]);
    if !doc.is_empty() {
        cmd.args(["--doc", &doc]);
    }
    if let Some(attrs) = parsed.get("attrs").and_then(|v| v.as_object()) {
        for (k, v) in attrs {
            if let Some(val) = v.as_str() {
                if !val.trim().is_empty() {
                    cmd.args(["-a", &format!("{k}={}", val.trim())]);
                }
            }
        }
    }
    let out = cmd.output()?;
    if !out.status.success() {
        return Err(anyhow::anyhow!(String::from_utf8_lossy(&out.stderr)
            .trim()
            .to_string()));
    }
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let id = stdout
        .split_whitespace()
        .map(|t| t.trim_matches(|c: char| !(c.is_ascii_alphanumeric() || c == '-')))
        .rfind(|t| {
            matches!(t.split_once('-'), Some((_, n)) if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        })
        .unwrap_or("")
        .to_string();
    // SPIKE-35b: the subcommand wrote the tree — refresh the server's
    // index (same construction as at boot) without restarting.
    let index_path = project.root.join(Index::DEFAULT_PATH);
    let fresh = Index::open(&index_path, &project.root)?;
    {
        let mut guard = app.index.lock().unwrap_or_else(|e| e.into_inner());
        *guard = fresh;
    }
    // MIGRATION-TESSAGRAPH: typed response by the shared contract.
    Ok(serde_json::to_string(&tessagraph_dto::NewItemIdDto { id })?)
}

fn patch_item(app: &App, id: &str, patch: &Value) -> Result<String> {
    // v0.1.0 — tabular debt closed: an item from `tables/*.csv|*.toml`
    // has no dedicated item file; its edition goes through the source
    // file (or a re-import), never through an item PATCH.
    let project = load_project(app)?;
    if project.items.get(id).map(|i| i.table).unwrap_or(false) {
        return Err(TableLocked { item: id.to_string() }.into());
    }
    let path = item_path(app, id)?;
    let text = std::fs::read_to_string(&path)?;
    let before = WorkItem::parse(&text)?;
    let actor = patch
        .get("actor")
        .and_then(|v| v.as_str())
        .unwrap_or(ACTOR_DEFAULT)
        .to_string();

    let base = patch
        .get("base_revision")
        .and_then(|v| v.as_u64())
        .map(|v| v as u32)
        .or_else(|| {
            patch
                .get("expected_revision")
                .and_then(|v| v.as_u64())
                .map(|v| v as u32)
        });

    let field_revs = {
        let index = app.index.lock().unwrap_or_else(|e| e.into_inner());
        index.field_revisions(id).unwrap_or_default()
    };

    // Fields the patch wants to touch, with their candidate values.
    let mut candidates: Vec<(String, Value)> = Vec::new();
    for key in ["title", "owner", "section", "status", "context"] {
        if let Some(v) = patch.get(key) {
            candidates.push((key.to_string(), v.clone()));
        }
    }
    if let Some(attrs) = patch.get("attrs").and_then(|v| v.as_object()) {
        for (k, v) in attrs {
            candidates.push((format!("attr:{}", k), v.clone()));
        }
    }
    if let Some(body) = patch.get("body_md") {
        candidates.push(("body".to_string(), body.clone()));
    }
    // TESSAGRAPH step 7: traceability links (Split View "Link A → B").
    if let Some(links) = patch.get("links") {
        candidates.push(("links".to_string(), links.clone()));
    }

    // Split into applicable and conflicting.
    let mut conflicts: Vec<Value> = Vec::new();
    let mut applied: Vec<String> = Vec::new();
    let mut item = before.clone();

    let moved_since = |field: &str| -> Option<u32> {
        match base {
            Some(b) => field_revs.get(field).copied().filter(|r| *r > b),
            None => None,
        }
    };

    for (field, value) in &candidates {
        if let Some(since) = moved_since(field) {
            let current = match field.as_str() {
                "title" => json!(before.title),
                "owner" => json!(before.owner),
                "section" => json!(before.section),
                "context" => json!(before.context),
                "status" => json!(before.status.as_str()),
                "body" => json!(before.body),
                "links" => json!(before
                    .links
                    .iter()
                    .map(|l| json!({"rel": l.rel, "to": l.to}))
                    .collect::<Vec<_>>()),
                other => {
                    let key = other.trim_start_matches("attr:");
                    json!(before.attrs.get(key).cloned().unwrap_or_default())
                }
            };
            conflicts.push(json!({
                "field": field,
                "changed_at_revision": since,
                "current": current,
                "attempted": value,
            }));
            continue;
        }

        match field.as_str() {
            "title" => {
                let v = value.as_str().unwrap_or("").trim();
                if v.is_empty() {
                    conflicts.push(json!({"field": "title", "reason": "title cannot be empty"}));
                    continue;
                }
                if v != item.title {
                    item.title = v.to_string();
                    applied.push(field.clone());
                }
            }
            "owner" => {
                let v = value.as_str().unwrap_or("").trim().to_string();
                if v != item.owner {
                    item.owner = v;
                    applied.push(field.clone());
                }
            }
            "context" => {
                // SPIKE-47: track the modification in `applied` — otherwise
                // the "nothing to change" response short-circuited the file
                // write and the context was never persisted.
                let v = value.as_str().unwrap_or("").trim().to_ascii_uppercase();
                if v != item.context {
                    item.context = v;
                    applied.push(field.clone());
                }
            }
            "section" => {
                let v = value.as_str().unwrap_or("").trim().to_string();
                if v != item.section {
                    item.section = v;
                    applied.push(field.clone());
                }
            }
            "status" => {
                let v = value.as_str().unwrap_or("");
                let target = Status::from_str_checked(v)?;
                if target != item.status {
                    if !project.config.can_transition_kind(item.kind, item.status, target) {
                        let allowed: Vec<String> = project
                            .config
                            .allowed_next_kind(item.kind, item.status)
                            .iter()
                            .map(|s| s.to_string())
                            .collect();
                        conflicts.push(json!({
                            "field": "status",
                            "reason": format!("transition `{}` -> `{}` refused (allowed: {})",
                                item.status, target,
                                if allowed.is_empty() { "none".to_string() } else { allowed.join(", ") })
                        }));
                        continue;
                    }
                    item.status = target;
                    applied.push(field.clone());
                }
            }
            "body" => {
                let v = value.as_str().unwrap_or("").trim().to_string();
                if v != item.body {
                    item.body = v;
                    applied.push(field.clone());
                }
            }
            "links" => {
                // TESSAGRAPH step 7: typed replacement of the links
                // (deduplicated) — the post-write refresh_item re-lays the
                // petgraph edges, the impact reflects the link immediately.
                let mut next: Vec<Link> = Vec::new();
                if let Some(list) = value.as_array() {
                    for l in list {
                        let rel = l
                            .get("rel")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        let to = l
                            .get("to")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .trim()
                            .to_string();
                        if rel.is_empty() || to.is_empty() {
                            continue;
                        }
                        if !next.iter().any(|x| x.rel == rel && x.to == to) {
                            next.push(Link { rel, to });
                        }
                    }
                }
                if next != item.links {
                    item.links = next;
                    applied.push(field.clone());
                }
            }
            other => {
                let key = other.trim_start_matches("attr:").to_string();
                let v = value.as_str().unwrap_or("").trim().to_string();
                let current = item.attrs.get(&key).cloned().unwrap_or_default();
                if v != current {
                    if v.is_empty() {
                        item.attrs.remove(&key);
                    } else {
                        item.attrs.insert(key, v);
                    }
                    applied.push(other.to_string());
                }
            }
        }
    }

    let all_conflicted = applied.is_empty() && !conflicts.is_empty();
    if applied.is_empty() && conflicts.is_empty() {
        // MIGRATION-TESSAGRAPH: typed response — without `status` (parity with
        // the "nothing to change" branch of the historical JSON).
        let outcome = tessagraph_dto::PatchOutcomeDto {
            ok: true,
            id: id.to_string(),
            revision: before.revision,
            status: String::new(),
            applied: vec![],
            conflicts: vec![],
            note: Some("nothing to change".into()),
        };
        return Ok(serde_json::to_string(&outcome)?);
    }
    if all_conflicted {
        return Err(anyhow::Error::new(Conflict {
            item: id.to_string(),
            expected: base.unwrap_or(before.revision),
            current: before.revision,
            current_state: json!({ "conflicts": conflicts }),
        }));
    }

    item.revision += 1;
    let rendered = tessagraph_core::text::patch_preserving(&text, &item).unwrap_or(item.to_text()?);
    std::fs::write(&path, rendered)?;

    {
        let mut index = app.index.lock().unwrap_or_else(|e| e.into_inner());
        index.reindex_path(&path)?;
        index.record_change(&before, &item, &actor)?;
    }

    // MIGRATION-TESSAGRAPH: shared states updated on write — a
    // modified item is immediately visible in traceability and
    // search, without rebuild or client retry.
    {
        let mut t = app.trace.lock().unwrap_or_else(|e| e.into_inner());
        t.refresh_item(&item);
    }
    {
        let mut s = app.search.lock().unwrap_or_else(|e| e.into_inner());
        let _ = s.reindex_item(&item);
    }

    app.hub.publish(
        json!({
            "type": "edit",
            "id": item.id,
            "actor": actor,
            "revision": item.revision,
            "fields": applied.clone(),
        })
        .to_string(),
    );

    // MIGRATION-TESSAGRAPH: typed response — same fields as the historical
    // JSON (`status` included; `note` absent when something was
    // applied).
    let outcome = tessagraph_dto::PatchOutcomeDto {
        ok: true,
        id: item.id.clone(),
        revision: item.revision,
        status: item.status.as_str().to_string(),
        applied,
        conflicts,
        note: None,
    };
    Ok(serde_json::to_string(&outcome)?)
}

// ---------------------------------------------------------------- history

fn history_json(app: &App, id: &str) -> Result<String> {
    let index = app.index.lock().unwrap_or_else(|e| e.into_inner());
    let revisions = index.revisions(id)?;
    let field_revs = index.field_revisions(id)?;
    Ok(json!({
        "id": id,
        "revisions": revisions.iter().map(|(rev, at, actor, n)| json!({
            "revision": rev, "at": at, "actor": actor, "changes": n
        })).collect::<Vec<_>>(),
        "fields": field_revs,
    })
    .to_string())
}

fn history_diff_json(app: &App, id: &str, from: u32, to: u32) -> Result<String> {
    let index = app.index.lock().unwrap_or_else(|e| e.into_inner());
    let fields = index.diff_fields(id, from, to)?;
    let lines = index.diff_body(id, from, to)?;
    Ok(json!({
        "id": id, "from": from, "to": to,
        "fields": fields.iter().map(|(field, label, old, new)| json!({
            "field": field, "label": label, "old": old, "new": new
        })).collect::<Vec<_>>(),
        "body": lines.iter().map(|l| match l {
            tessagraph_core::history::DiffLine::Same(t) => json!({"op": "same", "text": t}),
            tessagraph_core::history::DiffLine::Added(t) => json!({"op": "add", "text": t}),
            tessagraph_core::history::DiffLine::Removed(t) => json!({"op": "del", "text": t}),
        }).collect::<Vec<_>>(),
    })
    .to_string())
}

// ---------------------------------------------------------------- review

fn review_json(app: &App) -> Result<String> {
    let index = app.index.lock().unwrap_or_else(|e| e.into_inner());
    let rows = index.review_queue(200)?;
    Ok(json!({
        "rows": rows,
        "audit": index.audit_trail(30)?,
        "live": app.hub.count(),
        "actors": app.hub.actors(),
    })
    .to_string())
}

fn comments_json(app: &App, id: &str) -> Result<String> {
    let index = app.index.lock().unwrap_or_else(|e| e.into_inner());
    let threads = index.threads(id)?;
    let approvals = index.approvals_for(id)?;
    let rev = index
        .connection()
        .query_row("SELECT revision FROM items WHERE id = ?1", [id], |r| {
            r.get::<_, i64>(0)
        })
        .unwrap_or(0);
    // MIGRATION-TESSAGRAPH: verified conversion to the shared contract —
    // any shape divergence is an explicit error, never a lost field.
    let threads_dto: Vec<tessagraph_dto::CommentDto> =
        serde_json::from_value(serde_json::to_value(&threads).context("threads -> JSON")?)
            .context("Comment shape diverging from the DTO contract")?;
    let approvals_dto: Vec<tessagraph_dto::ApprovalDto> =
        serde_json::from_value(serde_json::to_value(&approvals).context("approvals -> JSON")?)
            .context("Approval shape diverging from the DTO contract")?;
    Ok(serde_json::to_string(&tessagraph_dto::CommentsDto {
        id: id.to_string(),
        revision: rev,
        threads: threads_dto,
        approvals: approvals_dto,
    })?)
}

fn add_comment(app: &App, payload: &Value) -> Result<String> {
    let item = payload
        .get("item")
        .and_then(|v| v.as_str())
        .context("missing item")?;
    let body = payload
        .get("body")
        .and_then(|v| v.as_str())
        .context("missing body")?;
    let author = payload
        .get("actor")
        .and_then(|v| v.as_str())
        .unwrap_or(ACTOR_DEFAULT);
    let parent = payload.get("parent").and_then(|v| v.as_i64());
    let uid = {
        let index = app.index.lock().unwrap_or_else(|e| e.into_inner());
        index.add_comment(item, author, body, parent)?
    };
    app.hub
        .publish(json!({"type": "comment", "id": item, "uid": uid, "actor": author}).to_string());
    // MIGRATION-TESSAGRAPH: typed response by the shared contract.
    Ok(serde_json::to_string(&tessagraph_dto::AddCommentDto {
        ok: true,
        uid,
    })?)
}

fn add_approval(app: &App, payload: &Value) -> Result<String> {
    // MIGRATION-TESSAGRAPH: typed input by the shared contract — item and
    // meaning required, actor/revision defaulted; historical behaviour
    // preserved (empty actor -> ACTOR_DEFAULT, missing revision -> 0).
    let req: tessagraph_dto::ApprovalRequestDto =
        serde_json::from_value(payload.clone()).context("invalid approval")?;
    let item = req.item;
    let meaning = req.meaning;
    let actor = if req.actor.is_empty() {
        ACTOR_DEFAULT.to_string()
    } else {
        req.actor
    };
    let revision = req.revision;
    {
        let index = app.index.lock().unwrap_or_else(|e| e.into_inner());
        index.approve(&item, &actor, &meaning, revision)?;
    }
    app.hub
        .publish(json!({"type": "approval", "id": item, "meaning": meaning, "actor": actor}).to_string());
    Ok(json!({"ok": true}).to_string())
}

// ---------------------------------------------------------------- live edits

struct SseStream {
    rx: std::sync::mpsc::Receiver<String>,
    buf: Vec<u8>,
    pos: usize,
    primed: bool,
}

impl std::io::Read for SseStream {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if !self.primed {
            self.primed = true;
            self.buf = b": connected\n\n".to_vec();
            self.pos = 0;
        }
        if self.pos >= self.buf.len() {
            match self.rx.recv_timeout(std::time::Duration::from_secs(15)) {
                Ok(event) => {
                    self.buf = format!("data: {event}\n\n").into_bytes();
                    self.pos = 0;
                }
                Err(_) => {
                    self.buf = b": ping\n\n".to_vec();
                    self.pos = 0;
                }
            }
        }
        let n = std::cmp::min(out.len(), self.buf.len() - self.pos);
        // v0.1.2 (ANSSI): proven bounds — n = min(len(out), len(buf)-pos).
        #[allow(clippy::indexing_slicing)]
        {
            out[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
        }
        self.pos += n;
        Ok(n)
    }
}

fn stream_events(app: &App, request: Request, actor: String, query: &str) -> Result<()> {
    let last = param(query, "last")
        .and_then(|v| v.parse::<u64>().ok())
        .or_else(|| {
            request
                .headers()
                .iter()
                .find(|h| h.field.equiv("Last-Event-ID"))
                .and_then(|h| h.value.as_str().trim().parse::<u64>().ok())
        });
    let (id, rx, replay) = app.hub.subscribe_at(actor, last);
    app.hub.broadcast(app.hub.presence_event());
    let headers = vec![
        http_header(b"Content-Type", b"text/event-stream")?,
        http_header(b"Cache-Control", b"no-cache")?,
        http_header(b"Connection", b"keep-alive")?,
    ];
    // Replay buffer first (retry hint included), then live events.
    let mut head = String::from("retry: 2000\n");
    for frame in &replay {
        head.push_str(frame);
    }
    let stream = SseStream {
        rx,
        buf: head.into_bytes(),
        pos: 0,
        primed: true,
    };
    let response = Response::new(tiny_http::StatusCode(200), headers, stream, None, None);
    let result = request.respond(response);
    app.hub.unsubscribe(id);
    app.hub.broadcast(app.hub.presence_event());
    result.map_err(|e| anyhow::anyhow!("sse failed: {e}"))
}

fn param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=')?;
        if k == key {
            return Some(urldecode(v));
        }
    }
    None
}

fn bulk_status(app: &App, payload: &Value) -> Result<String> {
    let ids: Vec<String> = payload
        .get("ids")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let target = payload
        .get("status")
        .and_then(|v| v.as_str())
        .context("missing `status`")?
        .to_string();
    if ids.is_empty() {
        bail!("no ids selected");
    }
    let mut applied = 0;
    let mut skipped: Vec<String> = Vec::new();
    for id in &ids {
        let patch = json!({ "status": target });
        match patch_item(app, id, &patch) {
            Ok(_) => applied += 1,
            Err(e) => skipped.push(format!("{id}: {e}")),
        }
    }
    // MIGRATION-TESSAGRAPH: typed response by the shared contract.
    Ok(serde_json::to_string(&tessagraph_dto::BulkStatusDto {
        ok: true,
        applied,
        skipped,
    })?)
}

// v0.1.2 (ANSSI): indices bounded by construction — loop `i < len` and
// guard `i + 2 < len` before the hex slice; localised exception, bound
// proven.
#[allow(clippy::indexing_slicing)]
fn urldecode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                out.push(u8::from_str_radix(hex, 16).unwrap_or(b'?'));
                i += 3;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Self-contained export for review: the same app, with the data inlined.
pub fn export_static(root: &Path, doc: Option<&str>, out: &Path) -> Result<PathBuf> {
    let project = Project::load(root)?;
    let index_path = root.join(Index::DEFAULT_PATH);
    let mut index = Index::open(&index_path, root)?;
    index.sync()?;

    let rows = index.query(&Query {
        limit: 2000,
        ..Default::default()
    })?;
    let items: Vec<Value> = rows
        .iter()
        .map(|r| {
            let path = root.join("items");
            let _ = path;
            let body_html = String::new();
            json!({
                "id": r.id, "kind": r.kind, "title": r.title, "status": r.status,
                "revision": r.revision, "owner": r.owner, "doc": r.doc, "section": r.section,
                "attrs": r.attrs, "links": r.links.iter().map(|(rel, dst)| json!({"rel": rel, "to": dst})).collect::<Vec<_>>(),
                "body_html": body_html,
            })
        })
        .collect();

    let doc_id = match doc {
        Some(id) => id.to_string(),
        None => project
            .config
            .docs
            .first()
            .map(|d| d.id.clone())
            .unwrap_or_else(|| "SRS".into()),
    };
    let doc_json: Value = serde_json::from_str(&doc_view_direct(&project, &doc_id)?)?;

    // Review dossier: queue, threads and approvals, so the export is a
    // complete, self-contained review package (read-only).
    let rows = index.review_queue(200)?;
    let mut threads = serde_json::Map::new();
    for row in &rows {
        let t = index.threads(&row.id)?;
        let a = index.approvals_for(&row.id)?;
        threads.insert(
            row.id.clone(),
            json!({ "id": row.id, "revision": row.revision, "threads": t, "approvals": a }),
        );
    }
    let review = json!({ "rows": rows, "audit": index.audit_trail(30)?, "live": 0, "actors": [] });

    let mut history = serde_json::Map::new();
    for row in &rows {
        let revs = index.revisions(&row.id).unwrap_or_default();
        if revs.len() < 2 {
            continue;
        }
        history.insert(
            row.id.clone(),
            json!({
                "id": row.id,
                "revisions": revs.iter().map(|(r, at, a, n)| json!({"revision": r, "at": at, "actor": a, "changes": n})).collect::<Vec<_>>(),
                "fields": index.field_revisions(&row.id).unwrap_or_default(),
            }),
        );
    }

    let payload = json!({
        "mode": "static",
        "bootstrap": serde_json::from_str::<Value>(&bootstrap_from(&project, &index)?)?,
        "items": items,
        "doc": doc_json,
        "review": review,
        "threads": threads,
        "history": history,
    });

    let html = STATIC_HTML.replace(
        "<!--TESSAGRAPH_DATA-->",
        &format!(
            "<script>window.__ALM_DATA__ = {};</script>",
            script_json(&payload)
        ),
    );
    std::fs::write(out, html)?;
    Ok(out.to_path_buf())
}

/// JSON embedded in a `<script>` element: `<` only occurs inside JSON strings,
/// where its escaped form is equivalent. A body containing `</script>` can no
/// longer close the element.
fn script_json(value: &Value) -> String {
    value.to_string().replace('<', "\\u003c")
}

fn bootstrap_from(project: &Project, index: &Index) -> Result<String> {
    let cfg = &project.config;
    Ok(json!({
        "project": { "name": cfg.project, "key": cfg.key },
        "kinds": Kind::all().iter().map(|k| json!({"kind": k.as_str(), "label": k.label(), "prefix": cfg.prefix(*k)})).collect::<Vec<_>>(),
        "statuses": Status::all().iter().map(|s| s.as_str()).collect::<Vec<_>>(),
        "workflow": cfg.workflow.iter().map(|(k, v)| (k.to_string(), json!(v.iter().map(|s| s.as_str()).collect::<Vec<_>>()))).collect::<serde_json::Map<_, _>>(),
        "docs": cfg
            .docs
            .iter()
            .map(|d| json!({"id": d.id, "title": d.title, "kinds": d.kinds.iter().map(|k| k.as_str()).collect::<Vec<_>>(), "template": d.template, "synthetic": d.template == "traceability"}))
            .collect::<Vec<_>>(),
        "attr_keys": index.attr_keys()?,
        "total": index.count()?,
        "kind_counts": index.kind_counts()?,
        "by_status": index.status_histogram()?,
    }).to_string())
}

fn doc_view_direct(project: &Project, doc_id: &str) -> Result<String> {
    let doc = project
        .config
        .doc(doc_id)
        .with_context(|| format!("unknown document `{doc_id}`"))?
        .clone();
    let items = project.doc_items(&doc);
    let mut sections: Vec<(String, Vec<Value>)> = Vec::new();
    for item in &items {
        let name = if item.section.trim().is_empty() {
            format!("{}s", item.kind.label())
        } else {
            item.section.clone()
        };
        let value = json!({
            "id": item.id, "kind": item.kind.as_str(), "kind_label": item.kind.label(),
            "title": item.title, "status": item.status.as_str(), "revision": item.revision,
            "owner": item.owner, "attrs": item.attrs,
            "links": item.links.iter().map(|l| json!({"rel": l.rel, "to": l.to})).collect::<Vec<_>>(),
            "body_html": tessagraph_core::md::to_html(&item.body),
            "body_md": item.body,
        });
        match sections.last_mut() {
            Some((last, list)) if *last == name => list.push(value),
            _ => sections.push((name, vec![value])),
        }
    }
    Ok(json!({
        "doc": { "id": doc.id, "title": doc.title },
        "sections": sections.into_iter().map(|(name, items)| json!({"name": name, "items": items})).collect::<Vec<_>>(),
        "count": items.len(),
    })
    .to_string())
}

trait StatusFromStr {
    fn from_str_checked(s: &str) -> Result<Status>;
}

impl StatusFromStr for Status {
    fn from_str_checked(s: &str) -> Result<Status> {
        use std::str::FromStr;
        Status::from_str(s)
    }
}

// ---------------------------------------------------------------- dossier
fn dossier_json(app: &App) -> Result<String> {
    let project = cached_project(app)?;
    let index = app.index.lock().unwrap_or_else(|e| e.into_inner());
    let key = tessagraph_core::seal::load_or_create_key(&project.root).ok();
    let d = tessagraph_index::dossier::build(
        &index,
        &project.config.project,
        &project.config.key,
        "Review dossier",
        "",
        "",
        key.as_deref(),
    )?;
    let field = |k: &str| d.get(k).cloned().unwrap_or(serde_json::Value::Null);
    Ok(json!({
        "digest": field("digest"),
        "seal": field("seal"),
        "key_fingerprint": field("key_fingerprint"),
        "counts": field("counts"),
        "generated_at": field("generated_at"),
    })
    .to_string())
}

fn dossier_pdf(app: &App, request: Request) -> Result<()> {
    let project = cached_project(app)?;
    let data = {
        let index = app.index.lock().unwrap_or_else(|e| e.into_inner());
        let key = tessagraph_core::seal::load_or_create_key(&project.root).ok();
        tessagraph_index::dossier::build(
            &index,
            &project.config.project,
            &project.config.key,
            "Review dossier",
            "",
            "",
            key.as_deref(),
        )?
    };
    let out = project.build_dir().join("review-dossier.pdf");
    tessagraph_core::render::render_template_json(&project, "dossier", "dossier", &data, &out)?;
    let len = std::fs::metadata(&out)?.len() as usize;
    let file = std::fs::File::open(&out)?;
    let headers = vec![
        http_header(b"Content-Type", b"application/pdf")?,
        http_header(b"Content-Disposition", b"inline; filename=\"review-dossier.pdf\"")?,
    ];
    request.respond(Response::new(
        tiny_http::StatusCode(200),
        headers,
        file,
        Some(len),
        None,
    ))?;
    Ok(())
}

// ---------------------------------------------------------------- change feed
/// Long poll: block until something happened after `since` (max `wait` ms).
fn changes_json(app: &App, query: &str) -> Result<String> {
    let since: u64 = param(query, "since").and_then(|v| v.parse().ok()).unwrap_or(0);
    let wait = param(query, "wait")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(15_000)
        .min(30_000);
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(wait);
    eprintln!("[lp] +{}ms enter wait={}", el(), wait);
    loop {
        let (events, tip) = app.hub.log_since(since);
        if !events.is_empty() || std::time::Instant::now() >= deadline {
            let payload: Vec<Value> = events
                .iter()
                .filter_map(|(_, e)| serde_json::from_str(e).ok())
                .collect();
            eprintln!("[lp] +{}ms exit events={}", el(), events.len());
            return Ok(json!({
                "cursor": tip.max(since),
                "events": payload,
                "actors": app.hub.actors(),
                "live": app.hub.count(),
            })
            .to_string());
        }
        std::thread::sleep(std::time::Duration::from_millis(70));
    }
}

// ---------------------------------------------------------------- metamodel
fn schema_json(app: &App) -> String {
    let schema = app.schema.lock().unwrap_or_else(|e| e.into_inner()).clone();
    // Reference pickers need the candidate instances, capped so a million-item
    // repository cannot blow up this payload.
    let mut values = serde_json::Map::new();
    let ref_targets: Vec<String> = schema
        .types
        .iter()
        .flat_map(|t| {
            t.attrs
                .iter()
                .filter(|a| a.kind == tessagraph_core::schema::AttrType::Ref)
                .map(|a| a.target.clone())
        })
        .collect();
    if let Ok(rows) = app.index.lock().unwrap_or_else(|e| e.into_inner()).query(&Query {
        limit: 5000,
        ..Default::default()
    }) {
        for target in ref_targets {
            let list: Vec<Value> = rows
                .iter()
                .filter(|r| r.kind == target)
                .take(500)
                .map(|r| json!({"id": r.id, "title": r.title}))
                .collect();
            values.insert(target, json!(list));
        }
    }
    let counts = app
        .index
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .query(&Query {
            limit: 5000,
            ..Default::default()
        })
        .ok()
        .map(|rows| {
            let mut m = serde_json::Map::new();
            for t in &schema.types {
                m.insert(
                    t.id.clone(),
                    json!(rows.iter().filter(|r| r.kind == t.id).count()),
                );
            }
            Value::Object(m)
        })
        .unwrap_or(json!({}));
    json!({
        "types": schema.types,
        "links": schema.links,
        "branding": schema.branding,
        "values": values,
        "counts": counts,
        "file": tessagraph_core::schema::Schema::path(&app.root).display().to_string(),
        "customised": tessagraph_core::schema::Schema::path(&app.root).is_file(),
    })
    .to_string()
}

fn save_schema(app: &App, body: &str) -> Result<String> {
    let schema: tessagraph_core::schema::Schema =
        serde_json::from_str(body).context("invalid metamodel payload")?;
    schema.verify().map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut warnings: Vec<String> = Vec::new();
    for t in &schema.types {
        tessagraph_core::present::check_card_path(&app.root, &t.card)
            .map_err(|e| anyhow::anyhow!("type `{}`: {e}", t.id))?;
        if let Some(w) = tessagraph_core::present::compile_warning(&app.root, &t.card) {
            warnings.push(format!("type `{}`: {w}", t.id));
        }
    }
    let path = schema.save(&app.root)?;
    *app.schema.lock().unwrap_or_else(|e| e.into_inner()) = schema.clone();
    app.hub
        .publish(json!({"type": "schema", "path": path.display().to_string()}).to_string());
    Ok(json!({
        "ok": true,
        "file": path.display().to_string(),
        "types": schema.types.len(),
        "links": schema.links.len(),
        "warnings": warnings,
    })
    .to_string())
}

/// Draft PDF rendered with the *current* branding, for the export editor's
/// live preview. Uses the first document unless one is named.
fn export_preview(app: &App, request: Request, query: &str) -> Result<()> {
    let project = cached_project(app)?;
    let doc = param(query, "doc")
        .or_else(|| project.config.docs.first().map(|d| d.id.clone()))
        .context("no document to preview")?;
    let out_dir = project.build_dir().join("preview");
    let path = tessagraph_core::render::render_doc_as(&project, &doc, &out_dir, true)?;
    let len = std::fs::metadata(&path)?.len() as usize;
    let file = std::fs::File::open(&path)?;
    let headers = vec![
        http_header(b"Content-Type", b"application/pdf")?,
        http_header(b"Cache-Control", b"no-store")?,
    ];
    request.respond(Response::new(
        tiny_http::StatusCode(200),
        headers,
        file,
        Some(len),
        None,
    ))?;
    Ok(())
}

/// v0.1.0 — Excel export of a document (`GET /api/doc/{id}/export.xlsx`):
/// single-sheet workbook, frozen header, full columns — bytes generated
/// by `tessagraph_core::xlsx` (calamine/rust_xlsxwriter), with no
/// temporary file on disk.
fn doc_export_xlsx(app: &App, id: &str, request: Request) -> Result<()> {
    let project = cached_project(app)?;
    let doc = project
        .config
        .doc(id)
        .with_context(|| format!("unknown document `{id}`"))?
        .clone();
    let mut items = project.doc_items(&doc);
    items.sort_by(|a, b| a.id.cmp(&b.id));
    let rows = items
        .iter()
        .map(|item| tessagraph_core::xlsx::XlsxRow {
            id: item.id.clone(),
            uid: tessagraph_core::render::document_id(
                &project.config.prefix(item.kind),
                &item.pid,
                &item.id,
                &item.context,
            ),
            kind: item.kind.as_str().to_string(),
            title: item.title.clone(),
            status: item.status.as_str().to_string(),
            revision: item.revision,
            owner: item.owner.clone(),
            section: item.section.clone(),
            context: item.context.clone(),
            body: item.body.clone(),
            links: item.links.iter().map(|l| (l.rel.clone(), l.to.clone())).collect(),
            attrs: item.attrs.clone(),
        })
        .collect::<Vec<_>>();
    let bytes = tessagraph_core::xlsx::export_rows(&rows, &doc.title)?;
    let len = bytes.len();
    let headers = vec![
        http_header(
            b"Content-Type",
            b"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        )?,
        http_header(
            b"Content-Disposition",
            format!("attachment; filename=\"{id}.xlsx\"").as_bytes(),
        )?,
    ];
    request.respond(Response::new(
        tiny_http::StatusCode(200),
        headers,
        std::io::Cursor::new(bytes),
        Some(len),
        None,
    ))?;
    Ok(())
}

// ---------------------------------------------------------------- document structure
fn doc_spec_json(app: &App, id: &str) -> Result<String> {
    let project = cached_project(app)?;
    let doc = project
        .config
        .doc(id)
        .with_context(|| format!("unknown document `{id}`"))?;
    let spec = tessagraph_core::docspec::DocSpec::load_or_default(&project.root, doc);
    let mut sections: Vec<String> = project
        .items
        .values()
        .filter(|i| i.doc.is_empty() || i.doc.eq_ignore_ascii_case(id))
        .map(|i| i.section.clone())
        .filter(|s| !s.trim().is_empty())
        .collect();
    sections.sort();
    sections.dedup();
    // MIGRATION-TESSAGRAPH: verified conversion to the shared contract —
    // any shape divergence is an explicit error, never a lost field.
    let spec_dto: tessagraph_dto::DocSpecDto =
        serde_json::from_value(serde_json::to_value(&spec).context("spec -> JSON")?)
            .context("DocSpec shape diverging from the DTO contract")?;
    let defaults: Vec<tessagraph_dto::DocAttrDto> = serde_json::from_value(
        serde_json::to_value(tessagraph_core::docspec::default_attr_defs()).context("defaults -> JSON")?,
    )
    .context("DocAttr shape diverging from the DTO contract")?;
    Ok(serde_json::to_string(&tessagraph_dto::DocSpecViewDto {
        spec: spec_dto,
        doc: tessagraph_dto::DocInfoDto {
            id: doc.id.clone(),
            title: doc.title.clone(),
            kinds: doc.kinds.iter().map(|k| k.as_str().to_string()).collect(),
            template: doc.template.clone(),
            synthetic: doc.template == "traceability",
        },
        available_sections: sections,
        customised: tessagraph_core::docspec::DocSpec::path(&project.root, &doc.id).is_file(),
        defaults,
    })?)
}

fn save_doc_spec(app: &App, id: &str, body: &str) -> Result<String> {
    let raw: Value = serde_json::from_str(body).context("invalid document structure payload")?;
    let inner = raw.get("spec").cloned().unwrap_or(raw);
    let mut spec: tessagraph_core::docspec::DocSpec =
        serde_json::from_value(inner).context("invalid document structure payload")?;
    if !spec.id.eq_ignore_ascii_case(id) {
        spec.id = id.to_string();
    }
    let mut warnings: Vec<String> = Vec::new();
    for (kind, card) in &spec.cards {
        tessagraph_core::present::check_card_path(&app.root, card)
            .map_err(|e| anyhow::anyhow!("override `{kind}`: {e}"))?;
        if let Some(w) = tessagraph_core::present::compile_warning(&app.root, card) {
            warnings.push(format!("override `{kind}`: {w}"));
        }
    }
    let path = spec.save(&app.root)?;
    app.hub.publish(json!({"type": "docspec", "id": id}).to_string());
    // MIGRATION-TESSAGRAPH: typed response by the shared contract.
    Ok(serde_json::to_string(&tessagraph_dto::SaveDocSpecDto {
        ok: true,
        file: path.display().to_string(),
        parts: spec.parts.len(),
        warnings,
    })?)
}

// ---------------------------------------------------------------- presentation files
/// Read a presentation file, addressed relative to `templates/`.
fn read_template(app: &App, query: &str) -> Result<String> {
    let rel = param(query, "path").context("missing path")?;
    if rel.trim_start().starts_with('/') || rel.contains("..") {
        bail!("path must stay inside templates/");
    }
    let path = safe_template_path(app, &rel)?;
    let content = std::fs::read_to_string(&path).unwrap_or_default();
    let exists = path.is_file();
    if !exists {
        let kind = std::path::Path::new(&rel)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("object");
        return Ok(json!({
            "path": rel,
            "exists": false,
            "content": tessagraph_core::render::default_card_snippet(kind),
            "generated": true,
        })
        .to_string());
    }
    Ok(json!({"path": rel, "exists": true, "content": content, "generated": false}).to_string())
}

fn write_template(app: &App, query: &str, body: &str) -> Result<String> {
    let rel = param(query, "path").context("missing path")?;
    let path = safe_template_path(app, &rel)?;
    let payload: Value = serde_json::from_str(body)?;
    let content = payload
        .get("content")
        .and_then(|v| v.as_str())
        .context("missing content")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&path, content)?;
    app.hub
        .publish(json!({"type": "template", "path": rel}).to_string());
    Ok(json!({"ok": true, "path": rel, "bytes": content.len()}).to_string())
}

/// Presentation files live under `templates/` and nowhere else: no traversal,
/// no absolute paths, no `.typ` written outside the design area.
fn safe_template_path(app: &App, rel: &str) -> Result<std::path::PathBuf> {
    let clean = rel.trim().trim_start_matches('/').replace('\\', "/");
    if clean.contains("..") || clean.starts_with('/') {
        anyhow::bail!("path must stay inside templates/");
    }
    let path = app.root.join("templates").join(&clean);
    let root = app
        .root
        .join("templates")
        .canonicalize()
        .unwrap_or_else(|_| app.root.join("templates"));
    let parent = path
        .parent()
        .map(|d| d.to_path_buf())
        .unwrap_or_else(|| app.root.clone());
    std::fs::create_dir_all(&parent).ok();
    let canon_parent = parent.canonicalize().unwrap_or(parent.clone());
    if !canon_parent.starts_with(&root) {
        anyhow::bail!("path must stay inside templates/");
    }
    // The file itself may be a link leading outside (dangling ones included).
    if path.symlink_metadata().is_ok() {
        let inside = path.canonicalize().is_ok_and(|target| target.starts_with(&root));
        if !inside {
            anyhow::bail!("path must stay inside templates/");
        }
    }
    Ok(path)
}

fn doctypes_json(app: &App) -> String {
    let project = Project::load(&app.root).ok();
    let templates: Vec<String> = project
        .as_ref()
        .map(|p| {
            let mut v: Vec<String> = std::fs::read_dir(p.templates_dir())
                .map(|it| {
                    it.flatten()
                        .filter_map(|e| {
                            let path = e.path();
                            (path.extension().and_then(|x| x.to_str()) == Some("typ")).then(|| {
                                path.file_stem()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("")
                                    .to_string()
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            v.sort();
            v
        })
        .unwrap_or_default();
    let mut types = tessagraph_core::doctypes::DocType::list(&app.root);
    if types.is_empty() {
        types = tessagraph_core::doctypes::DocType::defaults();
    }
    json!({"types": types, "templates": templates}).to_string()
}

fn save_doctype(app: &App, id: &str, body: &str) -> Result<String> {
    let mut t: tessagraph_core::doctypes::DocType =
        serde_json::from_str(body).context("invalid document type")?;
    t.id = id.to_string();
    if t.label.trim().is_empty() {
        t.label = id.to_string();
    }
    let path = t.save(&app.root)?;
    Ok(json!({"ok": true, "file": path.display().to_string()}).to_string())
}

// ---------------------------------------------------------------- presentation
fn presentation_json(app: &App) -> Result<String> {
    let project = cached_project(app)?;
    let pres = tessagraph_core::present::Presentation::load(&project.root);
    let docs: Vec<String> = project.config.docs.iter().map(|d| d.id.clone()).collect();
    // The resolved matrix: one row per (document, type) so the UI can say which
    // level decided, without duplicating the resolution rules in JavaScript.
    let mut matrix = Vec::new();
    for doc in &docs {
        for t in &project.schema.types {
            let r = tessagraph_core::present::resolve(&project, doc, &t.id);
            matrix.push(json!({
                "doc": doc,
                "kind": t.id,
                "path": r.as_ref().map(|x| x.path.clone()).unwrap_or_default(),
                "level": r.map(|x| x.level.as_str().to_string()).unwrap_or_else(|| "built-in".into()),
            }));
        }
    }
    Ok(json!({
        "default_card": pres.default_card,
        "cards": pres.cards,
        "documents": docs,
        "matrix": matrix,
        "file": tessagraph_core::present::Presentation::path(&project.root).display().to_string(),
    })
    .to_string())
}

fn save_presentation(app: &App, body: &str) -> Result<String> {
    let pres: tessagraph_core::present::Presentation =
        serde_json::from_str(body).context("invalid presentation payload")?;
    let mut warnings: Vec<String> = Vec::new();
    for (kind, card) in &pres.cards {
        tessagraph_core::present::check_card_path(&app.root, card)
            .map_err(|e| anyhow::anyhow!("type `{kind}`: {e}"))?;
        if let Some(w) = tessagraph_core::present::compile_warning(&app.root, card) {
            warnings.push(format!("type `{kind}`: {w}"));
        }
    }
    tessagraph_core::present::check_card_path(&app.root, &pres.default_card)?;
    if let Some(w) = tessagraph_core::present::compile_warning(&app.root, &pres.default_card) {
        warnings.push(w);
    }
    let path = pres.save(&app.root)?;
    app.hub.publish(json!({"type": "presentation"}).to_string());
    Ok(json!({"ok": true, "file": path.display().to_string()}).to_string())
}

// ------------------------------------------------------------------- suspects
fn suspects_json(app: &App) -> Result<String> {
    let project = cached_project(app)?;
    let rows = tessagraph_core::suspect::suspects(&project);
    Ok(json!({
        "total": rows.len(),
        "rows": rows.iter().map(|s| json!({
            "id": s.id, "kind": s.kind, "title": s.title, "reasons": s.reasons,
        })).collect::<Vec<_>>(),
    })
    .to_string())
}

// ------------------------------------------------------------------ workflows
fn workflow_json(app: &App) -> Result<String> {
    let cfg = Project::load(&app.root)?.config.clone();
    let fmt = |wf: &std::collections::BTreeMap<Status, Vec<Status>>| {
        wf.iter()
            .map(|(k, v)| {
                (
                    k.to_string(),
                    json!(v.iter().map(|s| s.as_str()).collect::<Vec<_>>()),
                )
            })
            .collect::<serde_json::Map<_, _>>()
    };
    let mut per_kind = serde_json::Map::new();
    for t in &cfg_types(&app.root)? {
        let kind = Kind::new(t);
        per_kind.insert(
            t.clone(),
            json!({
                "own": cfg.has_own_workflow(kind),
                "map": fmt(cfg.workflow_for(kind)),
            }),
        );
    }
    Ok(json!({
        "default": fmt(&cfg.workflow),
        "types": per_kind,
        "document": cfg.doc_workflow.iter().map(|(k, v)| (k.as_str().to_string(), json!(v.iter().map(|s| s.as_str()).collect::<Vec<_>>()))).collect::<serde_json::Map<_, _>>(),
        "file": Project::config_path(&app.root).display().to_string(),
    })
    .to_string())
}

fn cfg_types(root: &std::path::Path) -> Result<Vec<String>> {
    let project = Project::load(root)?;
    Ok(project.schema.types.iter().map(|t| t.id.clone()).collect())
}

/// Body: `{"default": {from: [to]}, "types": {kind: {from: [to]} | null},
/// "document": {from: [to]}}`. A `null` type removes its override and makes it
/// inherit the project default again.
fn save_workflow(app: &App, body: &str) -> Result<String> {
    let payload: Value = serde_json::from_str(body).context("invalid workflow payload")?;
    let mut cfg = Project::load(&app.root)?.config.clone();
    let parse = |v: &Value| -> Result<std::collections::BTreeMap<Status, Vec<Status>>> {
        let mut out = std::collections::BTreeMap::new();
        if let Some(obj) = v.as_object() {
            for (from, to) in obj {
                let f = Status::from_str_checked(from)?;
                let list: Vec<Status> = to
                    .as_array()
                    .map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>())
                    .unwrap_or_default()
                    .into_iter()
                    .map(Status::from_str_checked)
                    .collect::<Result<Vec<_>>>()?;
                out.insert(f, list);
            }
        }
        Ok(out)
    };
    if let Some(v) = payload.get("default") {
        cfg.workflow = parse(v)?;
    }
    if let Some(types) = payload.get("types").and_then(|t| t.as_object()) {
        for (kind, v) in types {
            if v.is_null() {
                cfg.workflows.remove(kind);
            } else {
                cfg.workflows.insert(kind.clone(), parse(v)?);
            }
        }
    }
    if let Some(v) = payload.get("document") {
        let mut out = std::collections::BTreeMap::new();
        if let Some(obj) = v.as_object() {
            for (from, to) in obj {
                let f = tessagraph_core::config::DocState::parse(from)?;
                let list: Vec<tessagraph_core::config::DocState> = to
                    .as_array()
                    .map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>())
                    .unwrap_or_default()
                    .into_iter()
                    .map(tessagraph_core::config::DocState::parse)
                    .collect::<Result<Vec<_>>>()?;
                out.insert(f, list);
            }
        }
        cfg.doc_workflow = out;
    }
    cfg.verify()?;
    let text = tessagraph_core::config::dump_yaml(&cfg)?;
    std::fs::write(Project::config_path(&app.root), text)?;
    app.hub.publish(json!({"type": "workflow"}).to_string());
    Ok(json!({"ok": true, "persisted": Project::config_path(&app.root).display().to_string()}).to_string())
}

// ------------------------------------------------------------------ baselines
/// Link vocabulary of the project schema (`GET /api/linkrels`) — the
/// `links:` list of `config.yaml` (rel → from/to rule), served typed.
fn linkrels_json(app: &App) -> Result<String> {
    let project = cached_project(app)?;
    let rows: Vec<tessagraph_dto::LinkRelDto> = project
        .config
        .links
        .iter()
        .map(|(rel, rule)| tessagraph_dto::LinkRelDto {
            rel: rel.clone(),
            from: rule.from.to_string(),
            to: rule.to.to_string(),
        })
        .collect();
    let total = rows.len();
    Ok(serde_json::to_string(&tessagraph_dto::LinkRelsDto {
        rows,
        total,
    })?)
}

fn baselines_json(app: &App) -> Result<String> {
    let t0 = std::time::Instant::now();
    let project = cached_project(app)?;
    eprintln!("[diag] baselines: Project::load={}ms", t0.elapsed().as_millis());
    // MIGRATION-TESSAGRAPH: typed response by the shared contract — same
    // fields as the historical JSON (parity proven by the crate's tests).
    let rows: Vec<tessagraph_dto::BaselineDto> = tessagraph_core::baseline::list(&project)?
        .iter()
        .map(|b| tessagraph_dto::BaselineDto {
            name: b.name.clone(),
            created: b.created.clone(),
            scope: b.scope.label(),
            items: b.items.len(),
            docs: b.docs.len(),
            collections: b.collections.len(),
            vcs: b.vcs.as_ref().map(|v| v.revision.clone()).unwrap_or_default(),
        })
        .collect();
    let total = rows.len();
    Ok(serde_json::to_string(&tessagraph_dto::BaselinesDto {
        rows,
        total,
    })?)
}

fn create_baseline(app: &App, body: &str) -> Result<String> {
    let payload: Value = serde_json::from_str(body).context("invalid baseline payload")?;
    let name = payload.get("name").and_then(|v| v.as_str()).unwrap_or("").trim();
    if name.is_empty() {
        bail!("baseline name is required");
    }
    // Refuse a name that would be rewritten into something else: a silent
    // rename ("../../evil" -> "evil") hides a mistake the caller should see.
    if tessagraph_core::baseline::safe_name(name) != name {
        bail!("baseline name `{name}` contains characters not allowed in a file name");
    }
    let project = load_project(app)?;
    let scope = match payload.get("doc").and_then(|v| v.as_str()) {
        Some(doc) if !doc.trim().is_empty() => {
            tessagraph_core::baseline::Scope::Document(doc.trim().to_string())
        }
        _ => match payload.get("collection").and_then(|v| v.as_str()) {
            Some(c) if !c.trim().is_empty() => {
                tessagraph_core::baseline::Scope::Collection(c.trim().to_string())
            }
            _ => tessagraph_core::baseline::Scope::Repo,
        },
    };
    let b = tessagraph_core::baseline::create(&project, name, scope)?;
    // `create` only builds the snapshot; persisting it is the caller's job.
    tessagraph_core::baseline::save(&project, &b)?;
    app.hub
        .publish(json!({"type": "baseline", "name": b.name}).to_string());
    // MIGRATION-TESSAGRAPH: typed response by the shared contract.
    Ok(serde_json::to_string(&tessagraph_dto::CreateBaselineDto {
        ok: true,
        name: b.name,
        created: b.created,
        scope: b.scope.label(),
        items: b.items.len(),
    })?)
}

fn verify_baseline(app: &App, name: &str) -> Result<String> {
    let project = cached_project(app)?;
    // Names are normalised by `path_for`; look the baseline up through the list
    // so a UI click and a CLI `--name` resolve to the same record.
    let b = match tessagraph_core::baseline::load(&project, name) {
        Ok(b) => b,
        Err(_) => tessagraph_core::baseline::list(&project)?
            .into_iter()
            .find(|b| b.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| anyhow::anyhow!("baseline `{name}` not found"))?,
    };
    let drift = tessagraph_core::baseline::verify(&project, &b)?;
    // MIGRATION-TESSAGRAPH: typed response by the shared contract.
    Ok(serde_json::to_string(&tessagraph_dto::VerifyBaselineDto {
        name: name.to_string(),
        intact: drift.is_empty(),
        drift,
        checked: b.items.len(),
    })?)
}

// ---------------------------------------------------------------- collections
fn collections_json(app: &App) -> Result<String> {
    let t0 = std::time::Instant::now();
    let project = cached_project(app)?;
    eprintln!("[diag] collections: Project::load={}ms", t0.elapsed().as_millis());
    // MIGRATION-TESSAGRAPH: typed response by the shared contract.
    let rows: Vec<tessagraph_dto::CollectionDto> = tessagraph_core::doclib::list_collections(&project.root)?
        .iter()
        .map(|c| tessagraph_dto::CollectionDto {
            id: c.id.clone(),
            title: c.title.clone(),
            description: c.description.clone(),
            members: c.members(&project).map(|m| m.len()).unwrap_or(0),
            released: c.release.is_some(),
        })
        .collect();
    let total = rows.len();
    Ok(serde_json::to_string(&tessagraph_dto::CollectionsDto {
        rows,
        total,
    })?)
}

fn create_collection(app: &App, body: &str) -> Result<String> {
    let payload: Value = serde_json::from_str(body).context("invalid collection payload")?;
    let id = payload
        .get("id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    if id.is_empty() {
        bail!("collection id is required");
    }
    tessagraph_core::doclib::validate_id(&id)?;
    let project = load_project(app)?;
    let title = payload
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or(&id)
        .to_string();
    let selection = if let Some(ids) = payload.get("ids").and_then(|v| v.as_array()) {
        tessagraph_core::doclib::Selection::Explicit {
            ids: ids
                .iter()
                .filter_map(|v| v.as_str().map(|s| s.to_string()))
                .collect(),
            locked: false,
        }
    } else {
        tessagraph_core::doclib::Selection::Query {
            kind: payload
                .get("kind")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            status: payload
                .get("status")
                .and_then(|v| v.as_str())
                .map(|s| s.to_string()),
            doc: payload.get("doc").and_then(|v| v.as_str()).map(|s| s.to_string()),
            attr: None,
            value: None,
        }
    };
    let c = tessagraph_core::doclib::Collection {
        id: id.clone(),
        title,
        description: payload
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        selection,
        release: None,
    };
    c.save(&project.root)?;
    let members = c.members(&project).map(|m| m.len()).unwrap_or(0);
    app.hub
        .publish(json!({"type": "collection", "id": id}).to_string());
    Ok(json!({"ok": true, "id": c.id, "members": members}).to_string())
}

fn aggrid_js(_app: &App, request: Request) -> Result<()> {
    let bytes: &'static [u8] = include_bytes!("../assets/aggrid/ag-grid-community.min.js");
    let headers = vec![http_header(b"Content-Type", b"text/javascript")?];
    let len = bytes.len();
    request
        .respond(tiny_http::Response::new(
            tiny_http::StatusCode(200),
            headers,
            std::io::Cursor::new(bytes),
            Some(len),
            None,
        ))
        .map_err(|e| e.into())
}

fn uid_map(app: &App, request: Request) -> Result<()> {
    let project = cached_project(app)?;
    let mut m = serde_json::Map::new();
    for it in project.items.values() {
        let uid = tessagraph_core::render::document_id(
            &project.config.prefix(it.kind),
            &it.pid,
            &it.id,
            &it.context,
        );
        m.insert(it.id.clone(), serde_json::Value::String(uid));
    }
    let body = serde_json::Value::Object(m).to_string();
    let len = body.len();
    let headers = vec![http_header(b"Content-Type", b"application/json")?];
    request
        .respond(tiny_http::Response::new(
            tiny_http::StatusCode(200),
            headers,
            std::io::Cursor::new(body.into_bytes()),
            Some(len),
            None,
        ))
        .map_err(|e| e.into())
}

// MIGRATION-TESSAGRAPH: the PDF export now lives in the
// `tessagraph-typst` crate (standalone engine, zero HTTP). The server resolves the chrome
// (schema branding + docspec attributes, SPIKE-81) and returns the
// compiled file.
// TESSAGRAPH step 6: binary responses of the PDF exports — a `Cursor` of
// bytes, `Content-Type: application/pdf`, same contract as `doc_export_pdf`.
fn respond_pdf(request: Request, bytes: &[u8], filename: &str) -> Result<()> {
    let len = bytes.len();
    let headers = vec![
        http_header(b"Content-Type", b"application/pdf")?,
        http_header(
            b"Content-Disposition",
            format!("inline; filename=\"{filename}\"").as_bytes(),
        )?,
    ];
    request.respond(Response::new(
        tiny_http::StatusCode(200),
        headers,
        std::io::Cursor::new(bytes.to_vec()),
        Some(len),
        None,
    ))?;
    Ok(())
}

/// Explicit JSON error (invalid reference, unknown format…) — never an
/// empty body nor a silent internal error.
/// Table name accepted by the Excel import — strictly anti-traversal:
/// `[A-Za-z0-9_-]+` (a `../evil`, a path, an empty → refusal).
fn validate_table_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// Testable core of the Excel import (v0.1.1): converts the `.xlsx` bytes
/// into `tables/<name>.csv` (first sheet) then re-ingests — same
/// construction as at boot for the tantivy index, the petgraph traceability and
/// search, never a lock held across a callback.
fn import_xlsx_core(app: &App, name: &str, body: &[u8]) -> Result<usize> {
    if !validate_table_name(name) {
        anyhow::bail!("invalid table name (allowed characters: A-Z a-z 0-9 _ -)");
    }
    if !body.starts_with(b"PK") {
        anyhow::bail!("unrecognized file: a .xlsx workbook is expected");
    }
    // v0.1.12 — a project without a `tables/` directory (fresh corpus) stays
    // importable: the directory is created before the CSV write (the import
    // answered 400 "CSV write impossible" on a blank project).
    let tables_dir = app.root.join("tables");
    std::fs::create_dir_all(&tables_dir)
        .map_err(|e| anyhow::anyhow!("cannot create {}: {e}", tables_dir.display()))?;
    let out_csv = tables_dir.join(format!("{name}.csv"));
    let imported = tessagraph_core::xlsx::import_bytes_to_csv(body, &out_csv).inspect_err(|_| {
        let _ = std::fs::remove_file(&out_csv); // no partial CSV left on disk
    })?;
    // Full re-ingestion from disk — the CSV was just written.
    // Project::load FIRST: if the CSV makes the project unreadable (e.g.
    // an id duplicate with the existing Markdown items), it is
    // REMOVED from disk — a refused import leaves nothing behind and
    // the shared states stay those of the previous ingestion.
    let reload = (|| -> Result<()> {
        let project = Project::load(&app.root)?;
        let mut idx = Index::open(&project.root.join(Index::DEFAULT_PATH), &project.root)?;
        idx.sync()?;
        {
            let mut guard = app.index.lock().unwrap_or_else(|e| e.into_inner());
            *guard = idx;
        }
        {
            let mut guard = app.trace.lock().unwrap_or_else(|e| e.into_inner());
            *guard = trace::TraceState::from_project(&project);
        }
        {
            let mut guard = app.search.lock().unwrap_or_else(|e| e.into_inner());
            *guard = search::SearchState::from_project(&project)?;
        }
        Ok(())
    })();
    if let Err(e) = reload {
        let _ = std::fs::remove_file(&out_csv);
        return Err(e);
    }
    Ok(imported)
}

/// Route `POST /api/import/xlsx?name=<name>` — body = raw `.xlsx`
/// bytes (10 MiB max). Answers 200 `{"imported": N, "table": …}` or a clean
/// 400 JSON; the response only leaves after the full re-ingestion.
fn import_xlsx_route(app: &App, mut request: Request, query: &str) -> Result<()> {
    const MAX_XLSX: u64 = 10 * 1024 * 1024;
    let name = query
        .split('&')
        .find_map(|kv| kv.strip_prefix("name="))
        .unwrap_or("");
    let mut body = Vec::new();
    {
        use std::io::Read as _;
        let mut reader = request.as_reader().take(MAX_XLSX + 1);
        reader.read_to_end(&mut body)?;
    }
    let imported = match import_xlsx_core(app, name, &body) {
        Ok(n) if body.len() as u64 <= MAX_XLSX => n,
        Ok(_) => {
            let _ = std::fs::remove_file(app.root.join("tables").join(format!("{name}.csv")));
            return respond_json_error(request, 400, "file too large (max 10 MiB)");
        }
        Err(e) => return respond_json_error(request, 400, &e.to_string()),
    };
    let payload = serde_json::json!({
        "imported": imported,
        "table": format!("{name}.csv"),
    })
    .to_string();
    let len = payload.len();
    request.respond(Response::new(
        tiny_http::StatusCode(200),
        vec![http_header(b"Content-Type", b"application/json")?],
        std::io::Cursor::new(payload.into_bytes()),
        Some(len),
        None,
    ))?;
    Ok(())
}

/// HTTP header built from program-known name/value —
/// v0.1.2 (ANSSI): the build error (impossible in practice for
/// our literals) becomes an application error propagated by `?`, never
/// a panic (`unwrap_used`/`panic` = deny).
fn http_header(name: &[u8], value: &[u8]) -> anyhow::Result<tiny_http::Header> {
    tiny_http::Header::from_bytes(name, value).map_err(|_| anyhow::anyhow!("invalid HTTP header"))
}

fn respond_json_error(request: Request, status: u16, message: &str) -> Result<()> {
    let body = error_json(message);
    let len = body.len();
    request.respond(Response::new(
        tiny_http::StatusCode(status),
        vec![http_header(b"Content-Type", b"application/json")?],
        std::io::Cursor::new(body.into_bytes()),
        Some(len),
        None,
    ))?;
    Ok(())
}

fn respond_json_ok(request: Request, body: &str) -> Result<()> {
    let body = body.to_string();
    let len = body.len();
    request.respond(Response::new(
        tiny_http::StatusCode(200),
        vec![http_header(b"Content-Type", b"application/json")?],
        std::io::Cursor::new(body.into_bytes()),
        Some(len),
        None,
    ))?;
    Ok(())
}

/// Document chrome (header/footer) — schema branding + docspec
/// attributes (SPIKE-81), for the redline export (same construction as the
/// inline chrome of `doc_export_pdf`).
fn export_chrome(project: &Project, doc: &str, title: &str) -> Result<tessagraph_typst::Chrome> {
    let d = project
        .config
        .doc(doc)
        .with_context(|| format!("unknown document `{doc}`"))?
        .clone();
    let spec = tessagraph_core::docspec::DocSpec::load_or_default(&project.root, &d);
    let ec = spec
        .attrs
        .get("export_control")
        .map(|v| v.trim().to_string())
        .unwrap_or_default();
    let cf = spec
        .attrs
        .get("confidentiality")
        .map(|v| v.trim().to_string())
        .unwrap_or_default();
    // SPIKE-64: header/footer from the schema branding; the document
    // fields win over the default branding.
    let subst = |s: &str| {
        s.replace("{key}", doc)
            .replace("{doc}", title)
            .replace("{title}", title)
    };
    let branding = &project.schema.branding;
    let mut fleft = tessagraph_typst::esc_typst(&subst(&branding.footer_left));
    let mut fcenter = tessagraph_typst::esc_typst(&subst(&branding.footer_center));
    if !ec.is_empty() {
        fleft = tessagraph_typst::esc_typst(&ec);
    }
    if !cf.is_empty() {
        fcenter = tessagraph_typst::esc_typst(&cf);
    }
    Ok(tessagraph_typst::Chrome {
        header_left: tessagraph_typst::esc_typst(&subst(&branding.header_left)),
        header_center: tessagraph_typst::esc_typst(&subst(&branding.header_center)),
        header_right: tessagraph_typst::esc_typst(&subst(&branding.header_right)),
        footer_left: fleft,
        footer_center: fcenter,
        footer_right: tessagraph_typst::esc_typst(&tessagraph_typst::iso_stamp()),
    })
}

// Sequence of the temporary schema compilation directories — two
// concurrent calls (parallel tests, simultaneous requests) share the
// same PID: without a sequence, one race's `remove_dir_all` destroys the
// other's directory before the PDF write (Typst's "No such file or
// directory").
static DIAG_PDF_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// PDF of a document's schemas (`GET /api/doc/{id}/diagram.pdf`) — all
/// the folios of the typed graph (`tessagraph-layout`) compiled by Typst on
/// ISO paper (`?format=a3|a4`, A3 landscape by default). TESSAGRAPH step 6.
fn diagram_pdf_bytes(app: &App, doc: &str, format: tessagraph_typst::folio::PaperFormat) -> Result<Vec<u8>> {
    let project = cached_project(app)?;
    let g = tessagraph_layout::trace_graph(&project, doc)?;
    let mut folios = tessagraph_layout::partition(&g, 6)?;
    if folios.is_empty() {
        bail!("document `{doc}` has no items");
    }
    let mut layouts = Vec::new();
    for f in folios.iter_mut() {
        layouts.push(tessagraph_layout::layout_folio(f)?);
    }
    tessagraph_layout::match_connectors(&mut folios);
    let seq = DIAG_PDF_SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("tessagraph-diagrampdf-{}-{seq}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let mut svg_paths = Vec::new();
    for (folio, laid) in folios.iter().zip(layouts.iter()) {
        let path = dir.join(format!("{}-F{:02}.svg", doc, folio.index));
        tessagraph_layout::render_svg(laid, folio, &path)?;
        svg_paths.push(path);
    }
    // Cartouche layout: the branding fields are Typst template
    // extracts ({key}/{doc} placeholders), not usable raw —
    // we use the project name (same choice as the CLI).
    let cartouche = tessagraph_typst::folio::Cartouche {
        org: project.config.project.clone(),
        doc_id: doc.to_string(),
        title: g.title.clone(),
        subtitle: String::new(),
        doc_type: "Traceability / Architecture diagram".to_string(),
        revision: g.revision.to_string(),
        date: tessagraph_core::baseline::today_iso(),
        author: String::new(),
        checker: String::new(),
        folio_total: folios.len(),
    };
    let out = dir.join(format!("{doc}-schemas.pdf"));
    let pdf = tessagraph_typst::folio::export_folios_pdf(
        &out,
        &svg_paths,
        &cartouche,
        format,
        &tessagraph_core::render::typst_bin(),
    )?;
    let bytes = std::fs::read(&pdf)?;
    let _ = std::fs::remove_dir_all(&dir);
    Ok(bytes)
}

/// Redline PDF of a document (`GET /api/doc/{id}/redline.pdf?from=&to=`) —
/// semantic diff (`tessagraph_core::redline`) compiled by Typst. An
/// invalid reference (`worktree`, baseline name or VCS revision)
/// produces an explicit error. TESSAGRAPH step 6.
fn redline_pdf_bytes(app: &App, doc: &str, from: &str, to: &str) -> Result<Vec<u8>> {
    let project = cached_project(app)?;
    // v0.1.6 — the real cause (document missing from the revision, modified VCS
    // tree…) is propagated in the 400 message, no more masked error.
    let (before, from_label) = tessagraph_core::redline::snapshot_for(&project.root, &project, doc, from)
        .map_err(|e| anyhow::anyhow!("invalid `from` reference: `{from}` — {e:#}"))?;
    let (after, to_label) = tessagraph_core::redline::snapshot_for(&project.root, &project, doc, to)
        .map_err(|e| anyhow::anyhow!("invalid `to` reference: `{to}` — {e:#}"))?;
    let report = tessagraph_core::redline::diff_snapshots(&from_label, &to_label, &before, &after);
    let view = doc_view(app, doc)?;
    let title = view.doc.title.clone();
    let chrome = export_chrome(&project, doc, &title)?;
    let out = project.build_dir().join(format!("redline-{doc}.pdf"));
    let pdf = tessagraph_typst::redline::export_redline_pdf(
        &out,
        &report,
        &chrome,
        &tessagraph_core::render::typst_bin(),
    )?;
    Ok(std::fs::read(&pdf)?)
}

/// v0.1.7 — JSON redline (`GET /api/doc/{id}/redline?from=&to=`): the same
/// semantic diff as the PDF (`snapshot_for` + `diff_snapshots`), completed
/// with word-level segments (`similar`) for the Oxynote-style inline rendering —
/// counters, added/removed items, field deltas and body split
/// into `Equal | Insert | Delete`.
/// v0.1.8 — nested workspaces: normalises the `{"nodes":[…]}` tree by
/// validating recursively (non-empty `name`, `docs`/`children` arrays, unique
/// ids — missing ids are generated `ws-N`). Full backward
/// compatibility: the old one-level `{"folders":[…]}` format is converted.
fn doctree_normalize(v: &Value) -> Result<Value> {
    let arr = v
        .get("nodes")
        .or_else(|| v.get("folders"))
        .and_then(|x| x.as_array())
        .ok_or_else(|| anyhow::anyhow!("missing `nodes` array"))?;
    let mut ids = std::collections::HashSet::new();
    let mut counter = 0usize;
    let nodes = arr
        .iter()
        .map(|n| doctree_normalize_node(n, &mut ids, &mut counter))
        .collect::<Result<Vec<Value>>>()?;
    Ok(json!({ "nodes": nodes }))
}

fn doctree_normalize_node(
    v: &Value,
    ids: &mut std::collections::HashSet<String>,
    counter: &mut usize,
) -> Result<Value> {
    let obj = v
        .as_object()
        .ok_or_else(|| anyhow::anyhow!("workspace node expected (object)"))?;
    let name = obj
        .get("name")
        .and_then(|n| n.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow::anyhow!("workspace node without `name`"))?
        .to_string();
    let docs: Vec<String> = obj
        .get("docs")
        .and_then(|d| d.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    let id = match obj.get("id").and_then(|i| i.as_str()).map(str::trim) {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => loop {
            *counter += 1;
            let candidate = format!("ws-{counter}");
            if !ids.contains(&candidate) {
                break candidate;
            }
        },
    };
    if !ids.insert(id.clone()) {
        bail!("duplicate workspace id: `{id}`");
    }
    let children = match obj.get("children").and_then(|c| c.as_array()) {
        Some(a) => a
            .iter()
            .map(|c| doctree_normalize_node(c, ids, counter))
            .collect::<Result<Vec<Value>>>()?,
        None => Vec::new(),
    };
    Ok(json!({ "id": id, "name": name, "docs": docs, "children": children }))
}

#[cfg(test)]
mod doctree_tests;

fn redline_json(app: &App, doc: &str, from: &str, to: &str) -> Result<String> {
    use similar::{ChangeTag, TextDiff};
    let project = cached_project(app)?;
    let (before, from_label) = tessagraph_core::redline::snapshot_for(&project.root, &project, doc, from)
        .map_err(|e| anyhow::anyhow!("invalid `from` reference: `{from}` — {e:#}"))?;
    let (after, to_label) = tessagraph_core::redline::snapshot_for(&project.root, &project, doc, to)
        .map_err(|e| anyhow::anyhow!("invalid `to` reference: `{to}` — {e:#}"))?;
    let report = tessagraph_core::redline::diff_snapshots(&from_label, &to_label, &before, &after);

    let word_segments = |pair: &(String, String)| -> Vec<serde_json::Value> {
        TextDiff::from_words(&pair.0, &pair.1)
            .iter_all_changes()
            .map(|c| {
                let op = match c.tag() {
                    ChangeTag::Equal => "equal",
                    ChangeTag::Insert => "insert",
                    ChangeTag::Delete => "delete",
                };
                json!({ "op": op, "text": c.value() })
            })
            .collect()
    };
    let summary = |i: &tessagraph_core::model::WorkItem| {
        json!({
            "id": i.id, "kind": i.kind.to_string(),
            "title": i.title, "section": i.section,
        })
    };
    let changed: Vec<serde_json::Value> = report
        .changed
        .iter()
        .map(|c| {
            let fields: Vec<serde_json::Value> = c
                .fields
                .iter()
                .map(|f| json!({ "field": f.field, "label": f.label, "from": f.from, "to": f.to }))
                .collect();
            let segments = report.bodies.get(&c.id).map(word_segments).unwrap_or_default();
            json!({
                "id": c.id, "kind": c.kind.to_string(), "title": c.title,
                "moved": c.moved.as_ref().map(|(a, b)| json!({ "from": a, "to": b })),
                "fields": fields, "segments": segments,
            })
        })
        .collect();
    Ok(json!({
        "doc_id": report.doc_id, "doc_title": report.doc_title,
        "from": from_label, "to": to_label,
        "counts": {
            "added": report.added.len(), "removed": report.removed.len(), "changed": report.changed.len(),
        },
        "added": report.added.iter().map(summary).collect::<Vec<_>>(),
        "removed": report.removed.iter().map(summary).collect::<Vec<_>>(),
        "changed": changed,
    })
    .to_string())
}

fn doc_export_pdf(app: &App, id: &str, request: Request) -> Result<()> {
    let project = cached_project(app)?;
    let view = doc_view(app, id)?;
    let title = &view.doc.title;
    // SPIKE-81: footer from the document's attributes (docspec) —
    // export control on the left, confidentiality in the centre, datetime on the right.
    let d = project
        .config
        .doc(id)
        .with_context(|| format!("unknown document `{id}`"))?
        .clone();
    let spec = tessagraph_core::docspec::DocSpec::load_or_default(&project.root, &d);
    let ec = spec
        .attrs
        .get("export_control")
        .map(|v| v.trim().to_string())
        .unwrap_or_default();
    let cf = spec
        .attrs
        .get("confidentiality")
        .map(|v| v.trim().to_string())
        .unwrap_or_default();
    // SPIKE-64: header/footer from the schema branding; the document
    // fields win over the default branding.
    let subst = |s: &str| {
        s.replace("{key}", id)
            .replace("{doc}", title)
            .replace("{title}", title)
    };
    let branding = &project.schema.branding;
    let mut fleft = tessagraph_typst::esc_typst(&subst(&branding.footer_left));
    let mut fcenter = tessagraph_typst::esc_typst(&subst(&branding.footer_center));
    if !ec.is_empty() {
        fleft = tessagraph_typst::esc_typst(&ec);
    }
    if !cf.is_empty() {
        fcenter = tessagraph_typst::esc_typst(&cf);
    }
    let chrome = tessagraph_typst::Chrome {
        header_left: tessagraph_typst::esc_typst(&subst(&branding.header_left)),
        header_center: tessagraph_typst::esc_typst(&subst(&branding.header_center)),
        header_right: tessagraph_typst::esc_typst(&subst(&branding.header_right)),
        footer_left: fleft,
        footer_center: fcenter,
        footer_right: tessagraph_typst::esc_typst(&tessagraph_typst::iso_stamp()),
    };
    let build_dir = project.build_dir();
    let pdf_path = tessagraph_typst::export_document_pdf(
        &project.root,
        &build_dir,
        id,
        &view,
        &chrome,
        &tessagraph_core::render::typst_bin(),
    )?;
    let len = std::fs::metadata(&pdf_path)?.len() as usize;
    let file = std::fs::File::open(&pdf_path)?;
    let headers = vec![
        http_header(b"Content-Type", b"application/pdf")?,
        http_header(
            b"Content-Disposition",
            format!("attachment; filename=\"{id}.pdf\"").as_bytes(),
        )?,
    ];
    request.respond(Response::new(
        tiny_http::StatusCode(200),
        headers,
        file,
        Some(len),
        None,
    ))?;
    Ok(())
}
