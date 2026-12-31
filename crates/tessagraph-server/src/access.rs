//! Who makes a request, and what they may do.
//!
//! The rules are in two places on purpose. [`needed_role`] looks at the route
//! alone, and a route it does not know needs the highest role: a new one is
//! closed until somebody decides. [`Entry::inspect`] looks at the content, for the
//! few changes that count as an approval wherever they come from.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use serde_json::{json, Value};
use tessagraph_auth::journal::Event;
use tessagraph_auth::oidc::Provider;
use tessagraph_auth::{Accounts, Identity, Role};
use tessagraph_core::model::Status;
use tessagraph_core::store::Project;
use tiny_http::{Method, Request};

use crate::state::{project_to_write, settle};
use crate::{cached_project, respond_error, App, StatusFromStr as _};

/// Accounts of the server, and how people sign in. The server shares one of them.
pub struct Access {
    pub accounts: Accounts,
    pub provider: Option<Provider>,
    /// The public address is `https://`: the session never travels in clear.
    pub secure: bool,
}

/// Open the accounts file. A project folder is shared through git, so the file
/// is refused inside one.
pub fn open_accounts(path: &Path) -> Result<Accounts> {
    let dir = match path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    let dir = dir
        .canonicalize()
        .with_context(|| format!("no folder {}", dir.display()))?;
    if let Some(project) = dir.ancestors().find(|d| crate::project_dir_valid(d)) {
        anyhow::bail!(
            "the accounts file holds password hashes: keep it outside the project {}",
            project.display()
        );
    }
    Accounts::open(path)
}

/// The page, its scripts and its styles: no project data in them.
pub(crate) fn is_public(path: &str) -> bool {
    path == "/"
        || path == "/ui"
        || path == "/api/aggrid.js"
        || ["/assets/", "/ui/", "/typst-wysiwyg/"]
            .iter()
            .any(|p| path.starts_with(p))
}

/// The lowest role that may use a route of a project.
pub(crate) fn needed_role(method: &Method, path: &str) -> Role {
    if matches!(method, Method::Get | Method::Head) {
        return Role::Reader;
    }
    let one_of = |prefix: &str| path.strip_prefix(prefix).is_some_and(|id| !id.is_empty());
    match (method, path) {
        // A comparison that changes nothing.
        (Method::Post, p) if p.starts_with("/api/baselines/") && p.ends_with("/verify") => Role::Reader,
        (Method::Post, "/api/comments" | "/api/comments/resolve") => Role::Author,
        (Method::Post, "/api/item" | "/api/bulk" | "/api/trash" | "/api/trash/restore") => Role::Author,
        (Method::Post, "/api/import/xlsx" | "/api/collections") => Role::Author,
        (Method::Put, "/api/doctree") => Role::Author,
        (Method::Patch, _) if one_of("/api/item/") => Role::Author,
        (Method::Put, _) if one_of("/api/docspec/") => Role::Author,
        (Method::Post, "/api/approvals" | "/api/baselines") => Role::Reviewer,
        _ => Role::Admin,
    }
}

fn header<'a>(request: &'a Request, name: &'static str) -> Option<&'a str> {
    request
        .headers()
        .iter()
        .find(|h| h.field.equiv(name))
        .map(|h| h.value.as_str())
}

pub(crate) fn cookie(request: &Request, name: &str) -> Option<String> {
    header(request, "Cookie")?
        .split(';')
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.to_string())
}

/// What a request carries to prove who makes it.
enum Proof {
    Session(String),
    Token(String),
}

impl Access {
    /// `__Host-` makes the browser refuse the cookie from another host or in clear.
    pub(crate) fn cookie_name(&self) -> &'static str {
        if self.secure {
            "__Host-tg_session"
        } else {
            "tg_session"
        }
    }

    fn proof(&self, request: &Request) -> Option<Proof> {
        if let Some(value) = header(request, "Authorization") {
            // A bad token is a refusal, even when the browser also has a session.
            let token = value.strip_prefix("Bearer ").unwrap_or("").trim();
            return Some(Proof::Token(token.to_string()));
        }
        cookie(request, self.cookie_name()).map(Proof::Session)
    }

    fn check(&self, proof: &Proof) -> Result<Option<Identity>> {
        match proof {
            Proof::Session(value) => self.accounts.session(value),
            Proof::Token(value) => self.accounts.token(value),
        }
    }

    pub(crate) fn identify(&self, request: &Request) -> Result<Option<Identity>> {
        self.proof(request).map_or(Ok(None), |proof| self.check(&proof))
    }

    pub(crate) fn refused(&self, who: &Identity, project: &str, method: &Method, path: &str) -> Result<()> {
        self.accounts.record(&Event {
            actor: who.login(),
            action: method.as_str(),
            project,
            target: path,
            outcome: "refused",
        })
    }
}

/// Someone let into a project.
pub(crate) struct Entry<'a> {
    pub access: &'a Access,
    pub who: &'a Identity,
    pub role: Role,
    pub project: &'a str,
}

impl Entry<'_> {
    pub(crate) fn refuse(&self, request: Request, method: &Method, path: &str) -> Result<()> {
        self.access.refused(self.who, self.project, method, path)?;
        let needed = needed_role(method, path);
        respond_error(
            request,
            403,
            &format!(
                "this needs the role `{needed}` in this project, you have `{}`",
                self.role
            ),
        )
    }

    pub(crate) fn record(&self, method: &Method, path: &str, status: u16) -> Result<()> {
        self.access.accounts.record(&Event {
            actor: self.who.login(),
            action: method.as_str(),
            project: self.project,
            target: path,
            outcome: &status.to_string(),
        })
    }

    /// Tells whether the person may still read this project: an event stream
    /// stays open for hours, and must end with the session or the role.
    pub(crate) fn watch(&self, request: &Request) -> Box<dyn Fn() -> bool + '_> {
        let proof = self.access.proof(request);
        Box::new(move || {
            let role = proof
                .as_ref()
                .map_or(Ok(None), |proof| self.access.check(proof))
                .and_then(|who| who.map_or(Ok(None), |w| self.access.accounts.role_in(&w, self.project)));
            matches!(role, Ok(Some(_)))
        })
    }

    /// Name the author of an object that was just created: the command that
    /// creates it does not know who asked. The object exists already, so a
    /// failure is only reported.
    pub(crate) fn sign_creation(&self, app: &App, answer: &str) {
        let signed = serde_json::from_str::<tessagraph_dto::NewItemIdDto>(answer)
            .map_err(anyhow::Error::from)
            .and_then(|new| {
                let project = cached_project(app)?;
                let item = project
                    .items
                    .get(&new.id)
                    .context("the new object is not loaded")?;
                let mut index = app.index.lock().unwrap_or_else(|e| e.into_inner());
                index.record_create(item, self.who.login())
            });
        if let Err(e) = signed {
            eprintln!("cannot record the author of a creation: {e:#}");
        }
    }

    /// Look at a change before it is made. The author it names is replaced by the
    /// person who signed in. `Some` is the reason of a refusal.
    ///
    /// The caller holds the write lock: what is checked here is still true when
    /// the change is made.
    pub(crate) fn inspect(
        &self,
        app: &App,
        method: &Method,
        path: &str,
        bytes: &mut Vec<u8>,
    ) -> Result<Option<String>> {
        if path == "/api/import/xlsx" {
            return self.inspect_import(app, bytes);
        }
        // What is not a JSON object is left to the handler, which refuses it.
        let Ok(Value::Object(mut body)) = serde_json::from_slice::<Value>(bytes) else {
            return Ok(None);
        };
        body.insert("actor".into(), json!(self.who.login()));
        *bytes = serde_json::to_vec(&body)?;
        let text = |key: &str| body.get(key).and_then(Value::as_str).unwrap_or("").trim();

        let to_approve: Vec<&str> = match (method, path) {
            (Method::Post, "/api/approvals") if text("meaning").eq_ignore_ascii_case("approved") => {
                vec![text("item")]
            }
            (Method::Post, "/api/bulk") if is_approved(text("status")) => body
                .get("ids")
                .and_then(Value::as_array)
                .map(|ids| ids.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default(),
            (Method::Patch, _) if is_approved(text("status")) => {
                vec![path.trim_start_matches("/api/item/")]
            }
            (Method::Put, _) if path.starts_with("/api/docspec/") => {
                let id = path.trim_start_matches("/api/docspec/");
                let spec = body.get("spec").and_then(Value::as_object).unwrap_or(&body);
                let status = spec.get("status").and_then(Value::as_str).unwrap_or("");
                return self.inspect_document(app, id, status);
            }
            _ => return Ok(None),
        };
        let project = as_written(app, &to_approve)?;
        for id in to_approve {
            // Sent again with other fields: nothing is being approved.
            let already = path != "/api/approvals"
                && project
                    .items
                    .get(id)
                    .is_some_and(|i| i.status == Status::Approved);
            if already {
                continue;
            }
            if self.role < Role::Reviewer {
                return Ok(Some("only a reviewer may approve".into()));
            }
            if project.config.forbid_own_approval && self.wrote_last(app, id) {
                return Ok(Some(format!(
                    "`{id}`: this project does not let you approve your own change"
                )));
            }
        }
        Ok(None)
    }

    fn wrote_last(&self, app: &App, id: &str) -> bool {
        let index = app.index.lock().unwrap_or_else(|e| e.into_inner());
        index
            .revisions(id)
            .ok()
            .and_then(|all| all.into_iter().next())
            .is_some_and(|(_, _, actor, _)| actor == self.who.login())
    }

    fn inspect_document(&self, app: &App, id: &str, status: &str) -> Result<Option<String>> {
        let settled = |s: &str| {
            let s = s.trim();
            s.eq_ignore_ascii_case("approved") || s.eq_ignore_ascii_case("released")
        };
        if self.role >= Role::Reviewer || !settled(status) {
            return Ok(None);
        }
        let project = project_to_write(app)?;
        let current = project
            .config
            .doc(id)
            .map(|doc| tessagraph_core::docspec::DocSpec::load_or_default(&project.root, doc).status);
        if current.is_some_and(|c| c.trim().eq_ignore_ascii_case(status.trim())) {
            return Ok(None);
        }
        Ok(Some("only a reviewer may approve or release a document".into()))
    }

    /// A workbook can carry statuses: it must not approve what its sender cannot.
    fn inspect_import(&self, app: &App, bytes: &[u8]) -> Result<Option<String>> {
        if self.role >= Role::Reviewer {
            return Ok(None);
        }
        // A workbook that cannot be read is left to the handler, which says why.
        let Ok(items) = read_workbook(bytes) else {
            return Ok(None);
        };
        let settled = |s: Status| matches!(s, Status::Approved | Status::Implemented | Status::Verified);
        let to_approve: Vec<_> = items.iter().filter(|i| settled(i.status)).collect();
        let ids: Vec<&str> = to_approve.iter().map(|i| i.id.as_str()).collect();
        let project = as_written(app, &ids)?;
        let new = to_approve
            .iter()
            .find(|i| project.items.get(&i.id).is_none_or(|old| !settled(old.status)));
        Ok(new.map(|i| {
            format!(
                "`{}` arrives already approved: only a reviewer may import it",
                i.id
            )
        }))
    }
}

/// The project with the rules of now, and these objects as their files hold them.
/// On a large project the shared state may be a minute behind the files: a rule
/// must not be judged on that.
fn as_written(app: &App, ids: &[&str]) -> Result<Arc<Project>> {
    let project = project_to_write(app)?;
    let files: Vec<_> = ids
        .iter()
        .filter_map(|id| project.items.get(*id)?.file.clone())
        .collect();
    settle(app, &files)?;
    cached_project(app)
}

fn is_approved(status: &str) -> bool {
    Status::from_str_checked(status).is_ok_and(|s| s == Status::Approved)
}

/// The objects of a workbook, read in a folder of their own.
fn read_workbook(bytes: &[u8]) -> Result<Vec<tessagraph_core::model::WorkItem>> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    struct Folder(std::path::PathBuf);
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let dir = Folder(std::env::temp_dir().join(format!(
        "tessagraph-import-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )));
    let tables = dir.0.join("tables");
    std::fs::create_dir_all(&tables)?;
    tessagraph_core::xlsx::import_bytes_to_csv(bytes, &tables.join("import.csv"))?;
    tessagraph_core::tables::load_items(&dir.0)
}
