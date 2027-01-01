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

use tessagraph_core::model::{Accepted, Kind, Link, Status, WorkItem};
use tessagraph_core::store::{write_atomic, Project};

// SPIKE-17: timestamped instrumentation (ms since server start).
static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
fn el() -> u128 {
    START.get().map(|t| t.elapsed().as_millis()).unwrap_or(0)
}
use tessagraph_index::gov::Written;
use tessagraph_index::{Index, Query};

mod access;
mod access_routes;
mod link_state;
mod origin;
mod state;
pub use access::{open_accounts, Access};
pub use origin::public_origin;
pub use state::{cached_project, invalidate_project, App};
use state::{current, project_to_extend, project_to_write, refresh_app_states, settle, Files};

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
mod consistency_tests;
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

/// Events after `last`, as frames of the stream.
fn framed_since(log: &std::collections::VecDeque<(u64, String)>, last: u64) -> Vec<String> {
    log.iter()
        .filter(|(seq, _)| *seq > last)
        .map(|(seq, ev)| format!("id: {seq}\ndata: {ev}\n\n"))
        .collect()
}

impl Hub {
    /// Subscribe, replaying every event the client missed since `last`.
    pub fn subscribe_at(
        &self,
        actor: String,
        last: Option<u64>,
    ) -> (u64, std::sync::mpsc::Receiver<String>, Vec<String>) {
        // The log stays locked until the client is registered, as `publish` does
        // until its event is sent: an event is replayed or live, never missed.
        // Everywhere, `log` is taken before `clients`.
        let log = self.log.lock().unwrap_or_else(|e| e.into_inner());
        let replay = last.map(|l| framed_since(&log, l)).unwrap_or_default();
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
        framed_since(&self.log.lock().unwrap_or_else(|e| e.into_inner()), last)
    }

    /// Record an event with a monotonic id, then fan it out.
    pub fn publish(&self, event: String) {
        let mut log = self.log.lock().unwrap_or_else(|e| e.into_inner());
        let seq = self.seq.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
        log.push_back((seq, event.clone()));
        while log.len() > REPLAY_CAP {
            log.pop_front();
        }
        // Sent under the same lock: clients receive the events in their order.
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
mod review_tests;
#[cfg(test)]
mod tests_routes;
#[cfg(test)]
mod tests_tables;

#[cfg(test)]
mod access_tests;
#[cfg(test)]
mod multiproject_tests;
#[cfg(test)]
mod oidc_tests;

const ACTOR_DEFAULT: &str = "you";

/// v0.1.11 — building a project's state (one instance per project).
pub fn load_app(root: PathBuf) -> Result<Arc<App>> {
    // The project names its files from its canonical root.
    let root = root.canonicalize().unwrap_or(root);
    let files = Files::of(&root)?;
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

    let app = Arc::new(App::new(index, project, files)?);
    app.watch();
    Ok(app)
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
    /// Public origins (`public_origin`) accepted on top of `localhost` and
    /// plain addresses.
    pub allowed_hosts: Vec<String>,
    /// Accounts and roles. `None`: whoever reaches the server does everything.
    pub access: Option<Access>,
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

/// Identifier of the only project of a server, from the name of its folder,
/// which may hold capitals, spaces or signs that an address does not accept.
fn single_project_id(root: &Path) -> String {
    let folder = root.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let mut id = String::new();
    for c in folder.chars() {
        if c.is_ascii_alphanumeric() {
            id.push(c.to_ascii_lowercase());
        } else if !id.is_empty() && !id.ends_with('-') {
            id.push('-');
        }
    }
    id.truncate(64);
    let id = id.trim_end_matches('-');
    if id.is_empty() { "default" } else { id }.to_string()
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
                    let parsed = tessagraph_core::yaml::from_str::<Value>(line).ok();
                    if let Some(name) = parsed
                        .as_ref()
                        .and_then(|v| v.get("project"))
                        .and_then(Value::as_str)
                    {
                        return name.to_string();
                    }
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
            if !project_dir_valid(&path) {
                continue;
            }
            if !valid_slug(id) {
                eprintln!("warning: project folder {id:?} ignored — rename it with a-z, 0-9 and - only");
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
        let app = load_app(dir.join(id))
            .inspect_err(|e| eprintln!("cannot open the project `{id}`: {e:#}"))
            .ok()?;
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
        // The file the item was read from, or its place in the layout.
        "item" => cached_project(app)?.item_path(id),
        "doc" => tessagraph_core::docspec::DocSpec::path(root, id),
        "collection" => root.join("collections").join(format!("{id}.yaml")),
        "table" => root.join("tables").join(format!("{id}.csv")),
        other => anyhow::bail!("unknown item kind: {other}"),
    })
}

/// Where a trashed item came from, as written beside it. Only a Markdown file
/// of `items/` is accepted.
fn trash_origin(app: &App, place: &str) -> Option<std::path::PathBuf> {
    let place = std::path::Path::new(place.trim());
    let plain = place
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)));
    let inside = place.starts_with("items") && place.extension().is_some_and(|e| e == "md");
    (plain && inside).then(|| app.root.join(place))
}

/// Extension of the file that stands for an entry of the trash.
fn trash_extension(kind: &str) -> &'static str {
    match kind {
        "item" => "md",
        "table" => "csv",
        _ => "yaml",
    }
}

fn trash_file_name(kind: &str, id: &str) -> String {
    format!("{id}.{}", trash_extension(kind))
}

/// Trash an item: `trash/<kind>/…` keeps the original file
/// name; for a table, the associated `.meta.yaml` follows.
fn trash_move(app: &App, kind: &str, id: &str) -> Result<serde_json::Value> {
    if !trash_safe_id(id) {
        return Err(anyhow::anyhow!("invalid identifier: {id}"));
    }
    project_to_write(app)?;
    if kind == "item" && cached_project(app)?.items.get(id).is_some_and(|i| i.table) {
        return Err(TableLocked { item: id.to_string() }.into());
    }
    let src = trash_source_path(app, kind, id)?;
    if !src.exists() {
        return Err(anyhow::anyhow!("{kind} {id} not found"));
    }
    let dst_dir = trash_dir(app).join(kind);
    std::fs::create_dir_all(&dst_dir)?;
    let dst = dst_dir.join(trash_file_name(kind, id));
    if dst.exists() {
        return Err(anyhow::anyhow!("trash: {kind} {id} already in it"));
    }
    // An item goes back where it was, even if the layout has changed since.
    if kind == "item" {
        let origin = src.strip_prefix(&app.root).unwrap_or(&src);
        std::fs::write(dst.with_extension("origin"), origin.to_string_lossy().as_bytes())?;
    }
    std::fs::rename(&src, &dst)?;
    if kind == "table" {
        let meta = src.with_file_name(format!("{id}.meta.yaml"));
        if meta.exists() {
            let _ = std::fs::rename(&meta, dst_dir.join(meta.file_name().unwrap_or_default()));
        }
    }
    follow_trash(app, kind, &src)?;
    Ok(json!({ "kind": kind, "id": id, "trashed": true }))
}

/// The shared states follow an entry of the trash that left its place, or came
/// back to it.
fn follow_trash(app: &App, kind: &str, place: &Path) -> Result<()> {
    if kind == "item" {
        settle(app, &[place.to_path_buf()])
    } else {
        settle(app, &[])
    }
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
            // `signals.meta.yaml` follows `signals.csv`: it is no entry of its own.
            if p.extension().and_then(|x| x.to_str()) != Some(trash_extension(&kind)) {
                continue;
            }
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
    let src = dir.join(trash_file_name(kind, id));
    if !src.exists() {
        return Err(anyhow::anyhow!("{kind} {id} is not in the trash"));
    }
    project_to_write(app)?;
    let origin = src.with_extension("origin");
    let dst = match std::fs::read_to_string(&origin) {
        Ok(place) if kind == "item" => trash_origin(app, &place)
            .with_context(|| format!("{} does not name a place in items/", origin.display()))?,
        _ => trash_source_path(app, kind, id)?,
    };
    if dst.exists() || (kind == "item" && cached_project(app)?.items.contains_key(id)) {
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
    if let Err(e) = follow_trash(app, kind, &dst) {
        // The entry clashes with the current project: back to the trash.
        std::fs::rename(&dst, &src)?;
        follow_trash(app, kind, &dst)?;
        return Err(e.context(format!("{kind} {id} cannot be restored")));
    }
    let _ = std::fs::remove_file(&origin);
    Ok(json!({ "kind": kind, "id": id, "restored": true }))
}

/// Route `GET/POST /api/projects` (registry level, outside a project).
fn projects_route(
    reg: &Registry,
    mut request: Request,
    asker: Option<(&Access, &tessagraph_auth::Identity)>,
) -> Result<()> {
    if let Some((access, who)) = asker {
        // Reading gives the projects of the person: see below.
        if !matches!(request.method(), Method::Get) && !who.is_server_admin() {
            access.refused(who, "", request.method(), "/api/projects")?;
            return respond_error(request, 403, "only a server administrator may do this");
        }
    }
    match request.method() {
        Method::Get => {
            let mut projects: Vec<tessagraph_dto::ProjectDto> = match &reg.dir {
                Some(dir) => scan_projects_dir(dir)
                    .into_iter()
                    .map(|(id, name)| tessagraph_dto::ProjectDto {
                        id,
                        name,
                        default: false,
                        role: None,
                    })
                    .collect(),
                None => vec![tessagraph_dto::ProjectDto {
                    id: reg.default_id.clone(),
                    name: reg
                        .get(&reg.default_id)
                        .map(|_| String::new())
                        .unwrap_or_default(),
                    default: true,
                    role: None,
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
            let mut default_id = reg.default_id.clone();
            if let Some((access, who)) = asker {
                let roles = access.accounts.roles(who)?;
                projects.retain_mut(|p| {
                    p.role = roles.get(&p.id).map(|r| r.to_string());
                    p.role.is_some()
                });
                if !projects.iter().any(|p| p.id == default_id) {
                    default_id = projects.first().map(|p| p.id.clone()).unwrap_or_default();
                }
            }
            let body = serde_json::to_string(&tessagraph_dto::ProjectsDto {
                multi_project_mode: reg.multi,
                default_id,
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
            // Whoever creates a project can then open it to others.
            let role = match asker {
                Some((access, who)) => {
                    let role = tessagraph_auth::Role::Admin;
                    let kind = tessagraph_auth::SubjectKind::User;
                    access
                        .accounts
                        .set_role(who.login(), kind, who.login(), &id, Some(role))?;
                    Some(role.to_string())
                }
                None => None,
            };
            let body = serde_json::to_string(&tessagraph_dto::ProjectDto {
                id,
                name,
                default: false,
                role,
            })?;
            let header = tiny_http::Header::from_bytes("Content-Type", "application/json")
                .map_err(|_| anyhow::anyhow!("invalid header"))?;
            let response = Response::from_string(body).with_header(header);
            let _ = request.respond(response);
            Ok(())
        }
        Method::Delete => projects_delete(reg, request, asker),
        _ => respond_error(request, 405, "unsupported method on /api/projects"),
    }
}

/// DELETE /api/projects?id=<slug> — project trash (multi mode):
/// the directory is renamed `<id>.deleted-<nanos>` (manual recovery
/// possible), the project disappears from the registry without immediate loss.
fn projects_delete(
    reg: &Registry,
    request: Request,
    asker: Option<(&Access, &tessagraph_auth::Identity)>,
) -> Result<()> {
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
    // Another project may take this name: it must not inherit the roles.
    if let Some((access, who)) = asker {
        access.accounts.forget_project(who.login(), &id)?;
    }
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

/// The project that a path belongs to, and the rest of the path.
fn split_scope<'a>(default_id: &'a str, path: &'a str) -> (&'a str, &'a str) {
    match path.strip_prefix("/api/p/") {
        Some(rest) => rest.split_once('/').unwrap_or((rest, "")),
        None => (default_id, path),
    }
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
    if path.starts_with("/api/p/") {
        let (id, tail) = split_scope(&reg.default_id, path);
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
        // Without the query: at sign-in it holds a code of the identity provider.
        let shown = u.split('?').next().unwrap_or("/").to_string();
        eprintln!("[acc] +{}ms spawn {}", el(), shown);
        std::thread::spawn(move || {
            eprintln!("[thd] +{}ms start {}", el(), shown);
            if let Some(reason) = origin::refusal(&request, &reg.allowed_hosts) {
                if let Err(err) = respond_error(request, 403, reason) {
                    eprintln!("request failed: {err:#}");
                }
                return;
            }
            if let Err(err) = route(&reg, request, &u) {
                eprintln!("request failed: {err:#}");
            }
        });
    }
    Ok(())
}

/// From a request to its handler: first who asks, then what they may do.
fn route(reg: &Registry, request: Request, url: &str) -> Result<()> {
    let path = url.split('?').next().unwrap_or("/");
    let Some(access) = &reg.access else {
        if path.starts_with("/api/auth/") || path.starts_with("/api/admin/") {
            return access_routes::without_accounts(request, path);
        }
        if path == "/api/projects" {
            return projects_route(reg, request, None);
        }
        return match resolve_request(reg, url) {
            Ok((app, rewritten)) => handle(&app, request, Some(rewritten), None),
            Err((code, msg)) => respond_error(request, code, msg),
        };
    };
    if path.starts_with("/api/auth/") {
        return access_routes::auth(access, request, url);
    }
    // The page itself holds no data, and it is what shows the sign-in form.
    if access::is_public(path) {
        return match resolve_request(reg, url) {
            Ok((app, rewritten)) => handle(&app, request, Some(rewritten), None),
            Err((code, msg)) => respond_error(request, code, msg),
        };
    }
    let Some(who) = access.identify(&request)? else {
        return respond_error(request, 401, "sign in first");
    };
    if !access::is_expected(&request, &who) {
        return respond_error(request, 401, "another account is signed in now");
    }
    if path.starts_with("/api/admin/") {
        return access_routes::admin(access, &who, request, url);
    }
    if path == "/api/projects" {
        return projects_route(reg, request, Some((access, &who)));
    }
    // Decided before the project is looked up: a project that someone cannot
    // read answers like one that does not exist.
    let (id, _) = split_scope(&reg.default_id, path);
    let Some(role) = access.accounts.role_in(&who, id)? else {
        access.refused(&who, id, request.method(), path)?;
        return respond_error(request, 404, "unknown project");
    };
    match resolve_request(reg, url) {
        Ok((app, rewritten)) => {
            let entry = access::Entry {
                access,
                who: &who,
                role,
                project: id,
            };
            handle(&app, request, Some(rewritten), Some(&entry))
        }
        Err((code, msg)) => respond_error(request, code, msg),
    }
}

/// Where the server listens, and the public origins (`public_origin`) it answers
/// to on top of `localhost` and plain addresses.
pub struct Listen {
    pub host: std::net::IpAddr,
    pub port: u16,
    pub allowed_hosts: Vec<String>,
    /// Accounts and roles, unless the server is for one person on one machine.
    pub access: Option<Access>,
    /// The operator accepts a shared server without accounts (`--no-auth`).
    pub open: bool,
}

/// A server that others can reach needs accounts, or an explicit `--no-auth`.
fn listen_addr(listen: &Listen) -> Result<std::net::SocketAddr> {
    let shared = !listen.host.is_loopback() || !listen.allowed_hosts.is_empty();
    if shared && listen.access.is_none() {
        if !listen.open {
            bail!(
                "this server would be open to others without any account. Add `--accounts <FILE>`, \
                 or `--no-auth` if a proxy already authenticates every user"
            );
        }
        eprintln!(
            "warning: no account is needed (--no-auth), anyone who can reach this server \
             can read and edit the projects"
        );
    }
    Ok(std::net::SocketAddr::new(listen.host, listen.port))
}

/// Single-project mode (backward-compatible `--root`): one default project.
pub fn serve(root: PathBuf, listen: Listen) -> Result<()> {
    let id = single_project_id(&root);
    let app = load_app(root.clone())?;
    let name = project_display_name(&app.root);
    let mut map = std::collections::HashMap::new();
    map.insert(id.clone(), ProjectEntry { app, name });
    let addr = listen_addr(&listen)?;
    let server = Server::http(addr).map_err(|e| anyhow::anyhow!("cannot bind {addr}: {e}"))?;
    println!(
        "tessagraph ui on http://localhost:{}  (single project: {id})",
        addr.port()
    );
    serve_registry(
        server,
        Arc::new(Registry {
            multi: false,
            dir: None,
            default_id: id,
            projects: std::sync::RwLock::new(map),
            allowed_hosts: listen.allowed_hosts,
            access: listen.access,
        }),
    )
}

/// Multi-project mode (`--projects-dir <DIR>`): every subdirectory
/// carrying a canonical config is exposed as an independent project.
pub fn serve_projects(dir: PathBuf, listen: Listen) -> Result<()> {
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
    let addr = listen_addr(&listen)?;
    let server = Server::http(addr).map_err(|e| anyhow::anyhow!("cannot bind {addr}: {e}"))?;
    println!(
        "tessagraph ui on http://localhost:{}  (multi-project: {} projects)",
        addr.port(),
        scanned.len()
    );
    serve_registry(
        server,
        Arc::new(Registry {
            multi: true,
            dir: Some(dir),
            default_id,
            projects: std::sync::RwLock::new(std::collections::HashMap::new()),
            allowed_hosts: listen.allowed_hosts,
            access: listen.access,
        }),
    )
}

fn handle(
    app: &App,
    request: Request,
    url_override: Option<String>,
    entry: Option<&access::Entry>,
) -> Result<()> {
    let t0 = std::time::Instant::now();
    let m = request.method().to_string();
    let u = request.url().split('?').next().unwrap_or("/").to_string();
    let r = handle_as(app, request, url_override, entry);
    eprintln!(
        "[req] {} {} -> {} in {}ms",
        m,
        u,
        if r.is_ok() { "ok" } else { "err" },
        t0.elapsed().as_millis()
    );
    r
}

#[cfg(test)]
fn handle_inner(app: &App, request: Request, url_override: Option<String>) -> Result<()> {
    handle_as(app, request, url_override, None)
}

fn handle_as(
    app: &App,
    mut request: Request,
    url_override: Option<String>,
    entry: Option<&access::Entry>,
) -> Result<()> {
    let url = url_override.unwrap_or_else(|| request.url().to_string());
    let path = url.split('?').next().unwrap_or("/").to_string();
    let query = url.split_once('?').map(|(_, q)| q).unwrap_or("");
    let method = request.method().clone();
    let writes = !matches!(method, Method::Get | Method::Head);
    if let Some(entry) = entry {
        if entry.role < access::needed_role(&method, &path) {
            return entry.refuse(request, &method, &path);
        }
    }
    // The body is read before the lock below: a slow client delays nobody.
    let mut bytes = if writes {
        match read_bytes(&mut request, MAX_BODY)? {
            Some(bytes) => bytes,
            None => return respond_error(request, 413, "request body too large"),
        }
    } else {
        Vec::new()
    };
    if method == Method::Post && path == "/api/baselines" {
        // A baseline holds what the files hold now. On a large project this look
        // takes seconds, so it is done while the others still write. If it
        // fails, the baseline is refused below.
        drop(refresh_app_states(app));
    }
    let writing = writes.then(|| app.write_lock.lock().unwrap_or_else(|e| e.into_inner()));
    if writes {
        // A newer version may have taken over the project since the start, for
        // instance with a `git pull`. A missing file is reported by the route.
        let config = std::fs::read_to_string(Project::config_path(&app.root)).unwrap_or_default();
        if let Err(e) = tessagraph_core::config::check_format(&config) {
            return respond_error(request, 409, &e.to_string());
        }
    }
    if let (Some(entry), true) = (entry, writes) {
        if let Some((status, reason)) = entry.inspect(app, &method, &path, &mut bytes)? {
            entry.access.refused(entry.who, entry.project, &method, &path)?;
            return respond_error(request, status, &reason);
        }
    }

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
            // Built from the sources without the front end.
            None if path == "/" => (503u16, NO_WEB_UI.as_bytes(), "text/html; charset=utf-8"),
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
                b"default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; frame-ancestors 'self'",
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

    let (status, body, ctype) = match (method.clone(), path.as_str()) {
        (Method::Get, "/api/bootstrap") => (200, bootstrap(app)?, "application/json"),
        (Method::Get, "/api/items") => (200, list_items(app, query)?, "application/json"),
        (Method::Get, "/api/search") => (200, search::search_all(app, query)?, "application/json"),
        (Method::Get, "/api/suggest") => (200, search::suggest(app, query)?, "application/json"),
        (Method::Get, "/api/trace/analysis") => (200, trace::analysis(app, query)?, "application/json"),
        (Method::Get, "/api/trace/linked") => (200, trace::linked(app, query)?, "application/json"),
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
            let before = app.view();
            match import_xlsx_route(app, query, &bytes) {
                Ok(v) => {
                    if let Some(entry) = entry {
                        entry.sign_import(app, &before.project)?;
                    }
                    (200, v, "application/json")
                }
                Err(e) => (400, error_json(&format!("{e:#}")), "application/json"),
            }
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
            match item_json(app, id, true) {
                Ok(v) => (200, v, "application/json"),
                Err(first) => {
                    // Written outside the server a moment ago: look at its place
                    // once before giving up.
                    let healed = look_for(app, id).and_then(|()| item_json(app, id, true));
                    match healed {
                        Ok(v) => (200, v, "application/json"),
                        Err(_) => (404, error_json(&first.to_string()), "application/json"),
                    }
                }
            }
        }
        // SPIKE-35: item creation from the UI.
        (Method::Post, "/api/item") => {
            let body = text_body(&bytes)?;
            match item_create(app, &body) {
                Ok(v) => {
                    if let Some(entry) = entry {
                        entry.sign_creation(app, &v);
                    }
                    (200, v, "application/json")
                }
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Patch, p) if p.starts_with("/api/item/") => {
            let id = p.trim_start_matches("/api/item/").to_string();
            let body = text_body(&bytes)?;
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
            let body = text_body(&bytes)?;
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
            let body = text_body(&bytes)?;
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
            let body = text_body(&bytes)?;
            match save_workflow(app, &body) {
                Ok(v) => (200, v, "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Get, "/api/settings") => (200, settings_json(app)?, "application/json"),
        (Method::Put, "/api/settings") => {
            let body = text_body(&bytes)?;
            match save_settings(app, &body) {
                Ok(v) => (200, v, "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Get, "/api/links/state") => {
            let id = param(query, "id").unwrap_or_default();
            match link_state::states(app, &id) {
                Ok(v) => (200, v, "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Post, "/api/links/accept") => {
            let body = text_body(&bytes)?;
            match link_state::accept(app, &body) {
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
            let body = text_body(&bytes)?;
            let parsed: Value = serde_json::from_str(&body).context("invalid tree payload")?;
            // Recursive validation WITHOUT truncation: every node must carry
            // a `name`, `docs`/`children` stay arrays, ids
            // are unique (missing ones are generated server-side).
            let normalized = doctree_normalize(&parsed)?;
            let dir = tessagraph_core::store::config_dir(&app.root);
            std::fs::create_dir_all(&dir)?;
            write_atomic(
                &dir.join("doctree.json"),
                serde_json::to_string_pretty(&normalized)?.as_bytes(),
            )?;
            (200, json!({"ok": true}).to_string(), "application/json")
        }
        (Method::Get, "/api/baselines") => (200, baselines_json(app)?, "application/json"),
        (Method::Post, "/api/baselines") => {
            let body = text_body(&bytes)?;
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
            let body = text_body(&bytes)?;
            match create_collection(app, &body) {
                Ok(v) => (200, v, "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Get, "/api/events") => {
            let actor = match entry {
                Some(entry) => entry.who.login().to_string(),
                None => param(query, "actor").unwrap_or_else(|| ACTOR_DEFAULT.to_string()),
            };
            let still_open = entry.map(|e| e.watch(&request));
            return stream_events(app, request, actor, query, still_open);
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
            let body = text_body(&bytes)?;
            let payload: Value = serde_json::from_str(&body).context("invalid comment")?;
            match add_comment(app, &payload) {
                Ok(v) => (200, v, "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Post, "/api/comments/resolve") => {
            let body = text_body(&bytes)?;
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
            let body = text_body(&bytes)?;
            let payload: Value = serde_json::from_str(&body).context("invalid approval")?;
            match add_approval(app, &payload) {
                Ok(v) => (200, v, "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Post, "/api/bulk") => {
            let body = text_body(&bytes)?;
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
            let body = text_body(&bytes)?;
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
            let body = text_body(&bytes)?;
            match write_template(app, query, &body) {
                Ok(v) => (200, v, "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Get, "/api/presentation") => (200, presentation_json(app)?, "application/json"),
        (Method::Put, "/api/presentation") => {
            let body = text_body(&bytes)?;
            match save_presentation(app, &body) {
                Ok(v) => (200, v, "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Get, "/api/doctypes") => (200, doctypes_json(app), "application/json"),
        (Method::Put, p) if p.starts_with("/api/doctypes/") => {
            let id = p.trim_start_matches("/api/doctypes/").to_string();
            let body = text_body(&bytes)?;
            match save_doctype(app, &id, &body) {
                Ok(v) => (200, v, "application/json"),
                Err(e) => (400, error_json(&e.to_string()), "application/json"),
            }
        }
        (Method::Get, "/api/schema") => (200, schema_json(app), "application/json"),
        (Method::Put, "/api/schema") => {
            let body = text_body(&bytes)?;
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

    // Before the answer leaves: whoever reads next sees what was written.
    // The routes that write item files follow them; the others may have written
    // the configuration, the metamodel or a table.
    if writes && !path.starts_with("/api/comments") && path != "/api/approvals" {
        if let Err(e) = settle(app, &[]) {
            eprintln!("the settings changed and cannot be read, serving the last valid state: {e:#}");
        }
    }
    drop(writing);
    // Before the answer too: no change is confirmed without its trace.
    if let (Some(entry), true) = (entry, writes) {
        entry.record(&method, &path, status)?;
    }
    let header = http_header(b"Content-Type", ctype.as_bytes())?;
    let response = Response::from_string(body)
        .with_status_code(status)
        .with_header(header);
    let _ = request.respond(response);
    Ok(())
}

/// Largest body accepted, whatever the route.
const MAX_BODY: u64 = 32 * 1024 * 1024;

/// Body of a request, or `None` when it is larger than `max`.
fn read_bytes(request: &mut Request, max: u64) -> Result<Option<Vec<u8>>> {
    use std::io::Read as _;
    let mut bytes = Vec::new();
    request.as_reader().take(max + 1).read_to_end(&mut bytes)?;
    Ok((bytes.len() as u64 <= max).then_some(bytes))
}

fn text_body(bytes: &[u8]) -> Result<String> {
    if bytes.is_empty() {
        bail!("empty request body");
    }
    Ok(std::str::from_utf8(bytes)
        .context("the request body is not UTF-8 text")?
        .to_string())
}

fn read_body(request: &mut Request) -> Result<String> {
    let bytes = read_bytes(request, MAX_BODY)?.context("request body too large")?;
    text_body(&bytes)
}

/// Page served on `/` when the binary was built without the web interface.
const NO_WEB_UI: &str = "<!doctype html><title>Tessagraph</title>\
    <p>This binary was built without the web interface.\
    <p>Run <code>scripts/build-web.sh</code>, then build it again. The API is available.";

fn error_json(msg: &str) -> String {
    json!({ "error": msg }).to_string()
}

fn bootstrap(app: &App) -> Result<String> {
    let view = current(app)?;
    let project = &view.project;
    let cfg = &project.config;
    // The types of the project, those it added included.
    let kinds: Vec<tessagraph_dto::BootstrapKindDto> = project
        .schema
        .types
        .iter()
        .map(|t| tessagraph_dto::BootstrapKindDto {
            kind: t.id.clone(),
            label: t.label.clone(),
            prefix: t.prefix.clone(),
            icon: t.icon.clone(),
            count: 0,
        })
        .collect();
    let counts: Value = Status::all()
        .iter()
        .map(|s| {
            let n = view.counts.statuses.get(s.as_str()).copied().unwrap_or(0);
            (s.to_string(), json!(n))
        })
        .collect::<serde_json::Map<_, _>>()
        .into();
    let attr_keys: Vec<(&str, &str, usize)> = view
        .counts
        .attrs
        .iter()
        .map(|((kind, key), n)| (kind.as_str(), key.as_str(), *n))
        .collect();

    // MIGRATION-TESSAGRAPH: typed response — the counts (attr_keys, total,
    // kind_counts, by_status) stay opaque JSON values.
    Ok(serde_json::to_string(&tessagraph_dto::BootstrapDto {
        project: tessagraph_dto::ProjectInfoDto {
            name: cfg.project.clone(),
            key: cfg.key.clone(),
            accent: accent_of(cfg),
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
        attr_keys: serde_json::to_value(attr_keys)?,
        total: serde_json::to_value(project.items.len())?,
        kind_counts: serde_json::to_value(&view.counts.kinds)?,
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
        let laid = tessagraph_layout::layout_folio(f)?;
        tessagraph_layout::locate_connectors(f, &laid, |x, y| {
            tessagraph_typst::folio::printed_cell(Default::default(), (laid.width, laid.height), (x, y))
        });
        layouts.push(laid);
    }
    tessagraph_layout::match_connectors(&mut folios);
    let dir = ScratchDir::new(&project)?;
    let idx = folio_no - 1;
    let path = dir.0.join("folio.svg");
    let layout = layouts.get(idx).context("folio missing (layouts)")?;
    let folio = folios.get(idx).context("folio missing (folios)")?;
    tessagraph_layout::render_svg(layout, folio, &path)?;
    let svg = std::fs::read_to_string(&path)?;
    let total = folios.len();
    Ok(svg.replacen("<svg ", &format!("<svg data-folios=\"{total}\" "), 1))
}

fn links_dto(item: &WorkItem) -> Vec<tessagraph_dto::LinkDto> {
    item.links
        .iter()
        .map(|l| tessagraph_dto::LinkDto {
            rel: l.rel.clone(),
            to: l.to.clone(),
        })
        .collect()
}

/// Composite identifiers (`type-context-number`) of items, each with the context
/// of its own document, read once.
struct Uids<'a> {
    project: &'a Project,
    contexts: std::collections::HashMap<&'a str, String>,
}

impl<'a> Uids<'a> {
    fn new(project: &'a Project) -> Self {
        Uids {
            project,
            contexts: Default::default(),
        }
    }

    fn of(&mut self, item: &'a WorkItem) -> String {
        let project = self.project;
        let context = self
            .contexts
            .entry(item.doc.as_str())
            .or_insert_with(|| project.doc_context(&item.doc));
        tessagraph_core::render::item_document_id(project, item, context)
    }
}

fn grid_item(item: &WorkItem, uid: String, with_body: bool) -> tessagraph_dto::GridItemDto {
    tessagraph_dto::GridItemDto {
        id: item.id.clone(),
        uid,
        kind: item.kind.as_str().to_string(),
        title: item.title.clone(),
        status: item.status.as_str().to_string(),
        revision: item.revision,
        owner: item.owner.clone(),
        doc: item.doc.clone(),
        section: item.section.clone(),
        context: item.context.clone(),
        attrs: item.attrs.clone(),
        links: links_dto(item),
        readonly: item.table,
        body_md: with_body.then(|| item.body.clone()),
    }
}

fn list_items(app: &App, raw_query: &str) -> Result<String> {
    let mut q = Query::default();
    let mut bodies = false;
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
            "bodies" => bodies = v == "1",
            _ => {}
        }
    }
    // v0.1.8 — grid membership = document membership: explicit `doc`
    // OR (empty doc AND kind routed by default to the document) — same rule
    // as `Project::doc_items`. The doctree ranking is organisational:
    // it can no longer make an item "disappear" from the grid.
    // The project first: it takes the lock of the index itself.
    let view = current(app)?;
    let project = &view.project;
    if let Some(doc_id) = q.doc.clone() {
        if let Some(def) = project.config.doc(&doc_id) {
            q.doc_kinds = def.kinds.iter().map(|k| k.as_str().to_string()).collect();
        }
    }
    let index = app.index.lock().unwrap_or_else(|e| e.into_inner());
    let rows = index.query(&q)?;
    // Counted already when nothing, or the kind alone, is asked for.
    let total = match (&q.kind, &q.status, &q.text, &q.doc) {
        (None, None, None, None) => project.items.len(),
        (Some(kind), None, None, None) => view.counts.kinds.get(kind).copied().unwrap_or(0),
        _ => index.total(&q)?,
    };
    drop(index);

    // The index chooses and sorts the rows, the project says what they hold: a
    // revision never comes with the statement of another one. A row that the
    // project does not have yet comes without a statement.
    let mut uids = Uids::new(project);
    let items: Vec<tessagraph_dto::GridItemDto> = rows
        .into_iter()
        .map(|r| match project.items.get(&r.id) {
            Some(item) => grid_item(item, uids.of(item), bodies),
            None => tessagraph_dto::GridItemDto {
                uid: r.id.clone(),
                id: r.id,
                kind: r.kind,
                title: r.title,
                status: r.status,
                revision: r.revision,
                owner: r.owner,
                doc: r.doc,
                section: r.section,
                context: String::new(),
                attrs: r.attrs,
                links: r
                    .links
                    .into_iter()
                    .map(|(rel, to)| tessagraph_dto::LinkDto { rel, to })
                    .collect(),
                readonly: false,
                body_md: None,
            },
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
    // One source for the revision and the body: the loaded project. A table
    // row has no file of its own, and the index may be one write ahead.
    let project = cached_project(app)?;
    let item = project
        .items
        .get(id)
        .with_context(|| format!("no item `{id}` in the project"))?;
    let body_html = if with_body {
        embed_local_images(&tessagraph_core::md::to_html(&item.body), &app.root)
    } else {
        String::new()
    };
    // MIGRATION-TESSAGRAPH: typed response by the shared contract.
    Ok(serde_json::to_string(&tessagraph_dto::ItemFullDto {
        id: item.id.clone(),
        uid: Uids::new(&project).of(item),
        kind: item.kind.as_str().to_string(),
        title: item.title.clone(),
        status: item.status.as_str().to_string(),
        revision: item.revision,
        owner: item.owner.clone(),
        doc: item.doc.clone(),
        section: item.section.clone(),
        context: item.context.clone(),
        attrs: item.attrs.clone(),
        links: links_dto(item),
        readonly: item.table,
        body_md: item.body.clone(),
        body_html,
        content: tessagraph_core::model::Accepted::of(item).to_string(),
    })?)
}

/// Strongly typed document view (DTO contract shared with the clients).
/// MIGRATION-TESSAGRAPH: no more ad hoc `json!` on the main route.
fn doc_view(app: &App, doc_id: &str) -> Result<tessagraph_dto::DocViewDto> {
    let view = current(app)?;
    let project = &view.project;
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
    let items = view.doc_items(&doc);
    let context = project.doc_context(&doc.id);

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
            uid: tessagraph_core::render::item_document_id(project, item, &context),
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

/// Look for an item that nobody knows, at its place in the layout. The command
/// line may have created it since the last look at the files.
fn look_for(app: &App, id: &str) -> Result<()> {
    if !trash_safe_id(id) {
        bail!("invalid identifier: {id}");
    }
    settle(app, &[cached_project(app)?.item_path(id)])
}

/// Field-level merge.
///
/// The client states the revision it based its edit on. Instead of rejecting the
/// whole patch when the artefact moved, each field is checked against the
/// revision at which *that field* last changed: unaffected fields apply, and
/// only the genuinely contested ones come back as conflicts.
fn patch_item(app: &App, id: &str, patch: &Value) -> Result<String> {
    // v0.1.0 — tabular debt closed: an item from `tables/*.csv|*.toml`
    // has no dedicated item file; its edition goes through the source
    // file (or a re-import), never through an item PATCH.
    let mut project = project_to_write(app)?;
    if !project.items.contains_key(id) {
        look_for(app, id)?;
        project = cached_project(app)?;
    }
    let known = project
        .items
        .get(id)
        .with_context(|| format!("no item `{id}` in the project"))?;
    if known.table {
        return Err(TableLocked { item: id.to_string() }.into());
    }
    let path = project.item_path(id);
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
        let base = base?;
        let last = if field == "links" {
            // The history has one key per link, `link:{rel}->{to}`, while a
            // patch replaces the whole list.
            field_revs
                .iter()
                .filter(|(key, _)| key.starts_with("link:"))
                .map(|(_, revision)| *revision)
                .max()
        } else {
            field_revs.get(field).copied()
        };
        last.filter(|revision| *revision > base)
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
            // The same value is not a disagreement: two people agree, or a
            // save whose answer was lost is sent again.
            let same = match (&current, value) {
                (Value::String(a), Value::String(b)) if field == "context" => {
                    a.trim().eq_ignore_ascii_case(b.trim())
                }
                (Value::String(a), Value::String(b)) => a.trim() == b.trim(),
                (a, b) => a == b,
            };
            if same {
                continue;
            }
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
                            // What was accepted stays with a link that stays. A
                            // new one accepts its target as it is.
                            let link = item.links.iter().find(|l| l.is(&rel, &to)).cloned();
                            next.push(link.unwrap_or_else(|| Link {
                                accepted: project.items.get(&to).map(Accepted::of),
                                rel,
                                to,
                            }));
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
    write_atomic(&path, rendered.as_bytes())?;
    // Before anyone can hear of it: every view, traceability and search follow.
    settle(app, std::slice::from_ref(&path))?;
    app.index
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .record_change(&before, &item, &actor)?;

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

/// Whether a file could not be created because its name is taken.
fn is_taken(e: &anyhow::Error) -> bool {
    e.chain()
        .filter_map(|cause| cause.downcast_ref::<std::io::Error>())
        .any(|e| e.kind() == std::io::ErrorKind::AlreadyExists)
}

/// SPIKE-35: item creation from the UI, by the function of the `new`
/// subcommand. Every shared state sees the item before the answer leaves.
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
    let attrs: Vec<(String, String)> = parsed
        .get("attrs")
        .and_then(|v| v.as_object())
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k.trim().to_string(), v.as_str()?.trim().to_string())))
        .filter(|(_, v)| !v.is_empty())
        .collect();
    let kind: Kind = kind.parse()?;
    // The command line may create items at the same time.
    let lock = Project::lock(&app.root)?;
    let mut project = project_to_extend(app, &lock)?;
    let new = || tessagraph_core::store::NewItem {
        title: title.clone(),
        doc: doc.clone(),
        attrs: attrs.clone(),
        ..Default::default()
    };
    let item = match project.create(kind, new()) {
        Ok(item) => item,
        // Its place is taken by a file that this state does not know yet.
        Err(e) if is_taken(&e) => {
            refresh_app_states(app)?;
            project = cached_project(app)?;
            project.create(kind, new())?
        }
        // The item may be written: a second try would create another one.
        Err(e) => return Err(e),
    };
    if let Err(e) = settle(app, &[project.item_path(&item.id)]) {
        // The item is written: a failure here is not one of the creation.
        eprintln!("cannot follow the creation of {}: {e:#}", item.id);
    }
    // MIGRATION-TESSAGRAPH: typed response by the shared contract.
    Ok(serde_json::to_string(&tessagraph_dto::NewItemIdDto {
        id: item.id,
    })?)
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
    // meaning required, empty actor -> ACTOR_DEFAULT.
    use tessagraph_core::model::Accepted;
    let req: tessagraph_dto::ApprovalRequestDto =
        serde_json::from_value(payload.clone()).context("invalid approval")?;
    let item = req.item;
    let meaning = req.meaning.trim().to_ascii_lowercase();
    if !["reviewed", "approved", "rejected"].contains(&meaning.as_str()) {
        bail!("unknown decision `{meaning}`: reviewed, approved or rejected");
    }
    let actor = if req.actor.is_empty() {
        ACTOR_DEFAULT.to_string()
    } else {
        req.actor
    };
    // A decision is worth something only on a content that its author has seen,
    // and an edit made outside Tessagraph does not always raise the revision.
    let seen: Accepted = req.seen.parse()?;
    if seen != Accepted::of(access::as_written(app, &[&item])?.get(&item)?) {
        bail!("`{item}` has changed since you read it: read it again before you decide");
    }
    {
        let index = app.index.lock().unwrap_or_else(|e| e.into_inner());
        index.approve(&item, &actor, &meaning, &seen)?;
    }
    app.hub
        .publish(json!({"type": "approval", "id": item, "meaning": meaning, "actor": actor}).to_string());
    Ok(json!({"ok": true}).to_string())
}

// ---------------------------------------------------------------- live edits

struct SseStream<'a> {
    /// Asked from time to time: the stream ends with the right to read it.
    still_open: Option<Box<dyn Fn() -> bool + 'a>>,
    checked: std::time::Instant,
    rx: std::sync::mpsc::Receiver<String>,
    buf: Vec<u8>,
    pos: usize,
    primed: bool,
}

/// How long an event stream may outlive a session or a role.
const STREAM_CHECK: std::time::Duration = std::time::Duration::from_secs(15);

impl std::io::Read for SseStream<'_> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if !self.primed {
            self.primed = true;
            self.buf = b": connected\n\n".to_vec();
            self.pos = 0;
        }
        if self.pos >= self.buf.len() {
            let received = self.rx.recv_timeout(STREAM_CHECK);
            if self.checked.elapsed() >= STREAM_CHECK {
                if self.still_open.as_ref().is_some_and(|open| !open()) {
                    return Ok(0);
                }
                self.checked = std::time::Instant::now();
            }
            match received {
                Ok(event) => {
                    // Already a complete frame, with its id: see `Hub::broadcast`.
                    self.buf = event.into_bytes();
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

fn stream_events(
    app: &App,
    request: Request,
    actor: String,
    query: &str,
    still_open: Option<Box<dyn Fn() -> bool + '_>>,
) -> Result<()> {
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
        still_open,
        checked: std::time::Instant::now(),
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
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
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
        let mut patch = json!({ "status": target });
        if let (Some(actor), Some(fields)) = (payload.get("actor"), patch.as_object_mut()) {
            fields.insert("actor".into(), actor.clone());
        }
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
    let key = tessagraph_core::seal::load_or_create_key(&project.root)?;
    let d = tessagraph_index::dossier::build(
        &index,
        &project.config.project,
        &project.config.key,
        "Review dossier",
        "",
        "",
        Some(&key),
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
        let key = tessagraph_core::seal::load_or_create_key(&project.root)?;
        tessagraph_index::dossier::build(
            &index,
            &project.config.project,
            &project.config.key,
            "Review dossier",
            "",
            "",
            Some(&key),
        )?
    };
    let dir = ScratchDir::new(&project)?;
    let out = dir.0.join("review-dossier.pdf");
    tessagraph_core::render::render_dossier(&project, &data, &out)?;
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
    for target in ref_targets {
        let rows = app
            .index
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .query(&Query {
                kind: Some(target.clone()),
                limit: 500,
                ..Default::default()
            })
            .unwrap_or_default();
        let list: Vec<Value> = rows
            .iter()
            .map(|r| json!({"id": r.id, "title": r.title}))
            .collect();
        values.insert(target, json!(list));
    }
    let known = current(app)
        .map(|view| view.counts.kinds.clone())
        .unwrap_or_default();
    let counts: serde_json::Map<String, Value> = schema
        .types
        .iter()
        .map(|t| (t.id.clone(), json!(known.get(&t.id).copied().unwrap_or(0))))
        .collect();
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

/// A prefix starts the name of the files of its items: it never leads elsewhere.
fn check_prefix(prefix: &str) -> Result<()> {
    let plain = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.');
    if !prefix.starts_with(char::is_alphanumeric) || !prefix.chars().all(plain) {
        anyhow::bail!("the prefix `{prefix}` can only hold letters, digits, `-`, `_` and `.`");
    }
    Ok(())
}

/// The name of an icon, never a path. An unknown one is accepted: the library of
/// another version may hold it.
fn check_icon(icon: &str) -> Result<()> {
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    if !icon.chars().all(plain) {
        anyhow::bail!("the icon `{icon}` can only hold small letters, digits and `-`");
    }
    Ok(())
}

fn save_schema(app: &App, body: &str) -> Result<String> {
    let mut schema: tessagraph_core::schema::Schema =
        serde_json::from_str(body).context("invalid metamodel payload")?;
    schema.verify().map_err(|e| anyhow::anyhow!("{e}"))?;
    let mut warnings: Vec<String> = Vec::new();
    for t in &schema.types {
        check_icon(&t.icon).with_context(|| format!("type `{}`", t.id))?;
        tessagraph_core::present::check_card_path(&app.root, &t.card)
            .map_err(|e| anyhow::anyhow!("type `{}`: {e}", t.id))?;
        if let Some(w) = tessagraph_core::present::compile_warning(&app.root, &t.card) {
            warnings.push(format!("type `{}`: {w}", t.id));
        }
    }
    // The identifiers take their prefix from the configuration: it follows the
    // types that are new or renumbered, and only those.
    let stored = project_to_write(app)?;
    // A relation only seen in the files comes back with the others. It is not
    // declared unless someone gave it a name or a rule.
    schema
        .links
        .retain(|l| !stored.schema.adopted.contains(&l.id) || stored.schema.link(&l.id) != Some(l));
    let mut cfg = Project::load_config(&app.root)?;
    let mut renamed = false;
    for t in &schema.types {
        if stored
            .schema
            .object_id(&t.id)
            .is_some_and(|was| was.prefix == t.prefix)
        {
            continue;
        }
        check_prefix(&t.prefix).with_context(|| format!("type `{}`", t.id))?;
        if cfg.prefix(t.kind()) != t.prefix {
            cfg.prefixes.insert(t.id.clone(), t.prefix.clone());
            renamed = true;
        }
    }
    if renamed {
        save_config(app, &cfg, &["prefixes"])?;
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
    let dir = ScratchDir::new(&project)?;
    let path = tessagraph_core::render::render_doc_as(&project, &doc, &dir.0, true)?;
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
    let bytes = tessagraph_core::xlsx::export_doc(&project, &doc)?;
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
    let view = current(app)?;
    let project = &view.project;
    let doc = project
        .config
        .doc(id)
        .with_context(|| format!("unknown document `{id}`"))?;
    let spec = tessagraph_core::docspec::DocSpec::load_or_default(&project.root, doc);
    let mut sections: Vec<String> = view
        .candidates(id)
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

/// Whether something else than its status changes in a document.
fn spec_changed(before: &Value, after: &Value) -> bool {
    let content = |spec: &Value| {
        let mut spec = spec.clone();
        if let Some(fields) = spec.as_object_mut() {
            fields.remove("status");
            fields.remove("id");
        }
        spec
    };
    content(before) != content(after)
}

fn save_doc_spec(app: &App, id: &str, body: &str) -> Result<String> {
    let raw: Value = serde_json::from_str(body).context("invalid document structure payload")?;
    let actor = raw
        .get("actor")
        .and_then(Value::as_str)
        .unwrap_or(ACTOR_DEFAULT)
        .to_string();
    let inner = raw.get("spec").cloned().unwrap_or(raw);
    // The title editor sends the title alone: what a request leaves out keeps
    // its stored value.
    let project = cached_project(app)?;
    let mut merged = match project.config.doc(id) {
        Some(doc) => serde_json::to_value(tessagraph_core::docspec::DocSpec::load_or_default(
            &project.root,
            doc,
        ))?,
        None => json!({}),
    };
    let before = merged.clone();
    let sent = inner.as_object().context("invalid document structure payload")?;
    if let Some(fields) = merged.as_object_mut() {
        for (key, value) in sent {
            fields.insert(key.clone(), value.clone());
        }
    }
    let mut spec: tessagraph_core::docspec::DocSpec =
        serde_json::from_value(merged).context("invalid document structure payload")?;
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
    if spec_changed(&before, &serde_json::to_value(&spec)?) {
        let mut index = app.index.lock().unwrap_or_else(|e| e.into_inner());
        index.record_writer(&[Written::Document(id.to_string())], &actor)?;
    }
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
    write_atomic(&path, content.as_bytes())?;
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
    let project = cached_project(app).ok();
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
    let unrecorded = tessagraph_core::suspect::unrecorded(&project);
    Ok(json!({
        "total": rows.len(),
        // Links that `rows` says nothing about.
        "unrecorded": { "files": unrecorded.files, "tables": unrecorded.tables },
        "rows": rows.iter().map(|s| json!({
            "id": s.id, "kind": s.kind, "title": s.title, "reasons": s.reasons,
        })).collect::<Vec<_>>(),
    })
    .to_string())
}

// ------------------------------------------------------------------- settings
/// Name of the main colour, the default one when the project chose none.
fn accent_of(cfg: &tessagraph_core::config::Config) -> String {
    if cfg.accent.is_empty() {
        tessagraph_core::config::ACCENTS[0].to_string()
    } else {
        cfg.accent.clone()
    }
}

fn settings_json(app: &App) -> Result<String> {
    let project = cached_project(app)?;
    Ok(json!({
        "name": project.config.project,
        "key": project.config.key,
        "accent": accent_of(&project.config),
        "accents": tessagraph_core::config::ACCENTS,
        "version": env!("CARGO_PKG_VERSION"),
    })
    .to_string())
}

/// Body: `{"name": "...", "accent": "..."}`, each one optional.
fn save_settings(app: &App, body: &str) -> Result<String> {
    let payload: Value = serde_json::from_str(body).context("invalid settings payload")?;
    let mut cfg = Project::load_config(&app.root)?;
    if let Some(name) = payload.get("name") {
        let name = name.as_str().unwrap_or("").trim();
        if name.is_empty() || name.chars().any(char::is_control) {
            bail!("the project needs a name, on one line");
        }
        cfg.project = name.to_string();
    }
    if let Some(accent) = payload.get("accent") {
        let accent = accent.as_str().unwrap_or("");
        if !tessagraph_core::config::ACCENTS.contains(&accent) {
            bail!("unknown colour `{accent}`");
        }
        cfg.accent = accent.to_string();
    }
    save_config(app, &cfg, &["project", "accent"])?;
    app.hub.publish(json!({"type": "settings"}).to_string());
    Ok(json!({"ok": true}).to_string())
}

/// Saves some keys of the configuration; the rest of the file does not move.
fn save_config(app: &App, cfg: &tessagraph_core::config::Config, keys: &[&str]) -> Result<PathBuf> {
    let path = Project::config_path(&app.root);
    let text = std::fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))?;
    let text = tessagraph_core::config::with_keys(&text, cfg, keys)?;
    write_atomic(&path, text.as_bytes())?;
    Ok(path)
}

// ------------------------------------------------------------------ workflows
fn workflow_json(app: &App) -> Result<String> {
    let project = cached_project(app)?;
    let cfg = &project.config;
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
    for t in &project.schema.types {
        let kind = Kind::new(&t.id);
        per_kind.insert(
            t.id.clone(),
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

/// Body: `{"default": {from: [to]}, "types": {kind: {from: [to]} | null},
/// "document": {from: [to]}}`. A `null` type removes its override and makes it
/// inherit the project default again.
fn save_workflow(app: &App, body: &str) -> Result<String> {
    let payload: Value = serde_json::from_str(body).context("invalid workflow payload")?;
    let mut cfg = Project::load_config(&app.root)?;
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
    let path = save_config(app, &cfg, &["workflow", "workflows", "doc_workflow"])?;
    app.hub.publish(json!({"type": "workflow"}).to_string());
    Ok(json!({"ok": true, "persisted": path.display().to_string()}).to_string())
}

// ------------------------------------------------------------------ baselines
/// Link vocabulary of the project (`GET /api/linkrels`): the one that the
/// checks apply, from its metamodel, or from `links:` in `config.yaml` without
/// one. A relation between several types has a row for each pair; an end open
/// to any type is empty.
fn linkrels_json(app: &App) -> Result<String> {
    let project = cached_project(app)?;
    let rows: Vec<tessagraph_dto::LinkRelDto> = project
        .schema
        .links
        .iter()
        .filter(|l| !project.schema.adopted.contains(&l.id))
        .flat_map(|l| {
            let any = [String::new()];
            let ends = |ids: &[String]| {
                if ids.is_empty() {
                    any.to_vec()
                } else {
                    ids.to_vec()
                }
            };
            let to = ends(&l.to);
            ends(&l.from).into_iter().flat_map(move |from| {
                to.clone().into_iter().map(move |to| tessagraph_dto::LinkRelDto {
                    rel: l.id.clone(),
                    label: l.label.clone(),
                    from: from.clone(),
                    to,
                })
            })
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
    let project = project_to_write(app)?;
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
    let project = project_to_write(app)?;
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
    let mut uids = Uids::new(&project);
    let mut m = serde_json::Map::new();
    for it in project.items.values() {
        m.insert(it.id.clone(), serde_json::Value::String(uids.of(it)));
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
    let out_csv = app.root.join("tables").join(format!("{name}.csv"));
    let imported = tessagraph_core::xlsx::import_into_project(&out_csv, body, || settle(app, &[]));
    if imported.is_err() {
        // The former table is back: the shared states follow it now, or at the
        // next read if this fails too. The first error is the one to report.
        let _ = settle(app, &[]);
    }
    imported
}

/// Route `POST /api/import/xlsx?name=<name>` — body = raw `.xlsx`
/// bytes (10 MiB max). Answers 200 `{"imported": N, "table": …}` or a clean
/// 400 JSON; the response only leaves after the full re-ingestion.
fn import_xlsx_route(app: &App, query: &str, body: &[u8]) -> Result<String> {
    const MAX_XLSX: usize = 10 * 1024 * 1024;
    if body.len() > MAX_XLSX {
        bail!("file too large (max 10 MiB)");
    }
    let name = param(query, "name").unwrap_or_default();
    let imported = import_xlsx_core(app, &name, body)?;
    Ok(json!({
        "imported": imported,
        "table": format!("{name}.csv"),
    })
    .to_string())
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

/// Temporary directory of one export, inside the project so that Typst can
/// read its images, removed when the export ends, whether it succeeds or
/// not. Two exports never share one.
struct ScratchDir(PathBuf);

impl ScratchDir {
    fn new(project: &Project) -> Result<Self> {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = project.build_dir().join(format!(
            "export-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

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
        let laid = tessagraph_layout::layout_folio(f)?;
        tessagraph_layout::locate_connectors(f, &laid, |x, y| {
            tessagraph_typst::folio::printed_cell(format, (laid.width, laid.height), (x, y))
        });
        layouts.push(laid);
    }
    tessagraph_layout::match_connectors(&mut folios);
    let dir = ScratchDir::new(&project)?;
    let mut svg_paths = Vec::new();
    for (folio, laid) in folios.iter().zip(layouts.iter()) {
        let path = dir.0.join(format!("F{:02}.svg", folio.index));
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
    let out = dir.0.join("diagram.pdf");
    let pdf = tessagraph_typst::folio::export_folios_pdf(
        &out,
        &svg_paths,
        &cartouche,
        format,
        &tessagraph_core::render::typst_bin(),
    )?;
    Ok(std::fs::read(&pdf)?)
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
    let dir = ScratchDir::new(&project)?;
    let out = dir.0.join("redline.pdf");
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

fn document_pdf_bytes(app: &App, id: &str) -> Result<Vec<u8>> {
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
    let dir = ScratchDir::new(&project)?;
    let pdf_path = tessagraph_typst::export_document_pdf(
        &project.root,
        &dir.0,
        id,
        &view,
        &chrome,
        &tessagraph_core::render::typst_bin(),
    )?;
    Ok(std::fs::read(&pdf_path)?)
}

fn doc_export_pdf(app: &App, id: &str, request: Request) -> Result<()> {
    let bytes = document_pdf_bytes(app, id)?;
    let len = bytes.len();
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
        std::io::Cursor::new(bytes),
        Some(len),
        None,
    ))?;
    Ok(())
}
