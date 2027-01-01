//! Who may do what, asked over HTTP to a server with accounts.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use serde_json::{json, Value};
use tessagraph_auth::{Accounts, Role, SubjectKind};
use tiny_http::{Method, Server};

use crate::access::needed_role;
use crate::{serve_registry, Access, Registry};

const PASSWORD: &str = "correct horse battery";

pub(crate) struct Site {
    port: u16,
    dir: PathBuf,
    reg: Arc<Registry>,
}

impl Drop for Site {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub(crate) struct Reply {
    pub status: u16,
    pub head: String,
    pub body: String,
}

impl Reply {
    pub fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|_| panic!("not JSON: {}", self.body))
    }

    /// `name=value` of the session cookie.
    pub fn cookie(&self) -> String {
        let line = self
            .head
            .lines()
            .find(|l| l.contains("tg_session="))
            .expect("a cookie");
        line.split_once(": ")
            .and_then(|(_, v)| v.split(';').next())
            .unwrap()
            .to_string()
    }
}

/// Two projects, `open` and `closed`, and nobody in the accounts.
fn site() -> Site {
    site_with(None)
}

pub(crate) fn site_with(provider: Option<tessagraph_auth::oidc::Provider>) -> Site {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "tg-access-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    for id in ["closed", "open"] {
        let root = dir.join(id);
        std::fs::create_dir_all(root.join("items")).unwrap();
        tessagraph_core::store::Project::init(&root, id, &id.to_uppercase()).unwrap();
        for (n, status) in [(1, "draft"), (2, "in_review"), (3, "in_review")] {
            std::fs::write(
                root.join(format!("items/REQ-{n}.md")),
                format!("---\nid: REQ-{n}\ntitle: \"Probe {id}\"\nkind: requirement\nstatus: {status}\nrevision: 1\n---\n\nBody.\n"),
            )
            .unwrap();
        }
    }
    let server = Server::http("127.0.0.1:0").unwrap();
    let port = server.server_addr().to_ip().unwrap().port();
    let reg = Arc::new(Registry {
        multi: true,
        dir: Some(dir.clone()),
        default_id: "closed".into(),
        projects: Default::default(),
        allowed_hosts: Vec::new(),
        access: Some(Access {
            accounts: Accounts::open_memory().unwrap(),
            provider,
            secure: false,
        }),
    });
    let served = Arc::clone(&reg);
    std::thread::spawn(move || serve_registry(server, served));
    Site { port, dir, reg }
}

impl Site {
    pub fn accounts(&self) -> &Accounts {
        &self.reg.access.as_ref().unwrap().accounts
    }

    pub fn journal(&self) -> Vec<tessagraph_auth::journal::Entry> {
        let all = tessagraph_auth::journal::Filter {
            limit: 100,
            ..Default::default()
        };
        self.accounts().journal(&all).unwrap()
    }

    /// Create someone, with a role in `open`, and give their session cookie.
    fn person(&self, login: &str, role: Option<Role>) -> String {
        self.person_as(login, role, false)
    }

    fn person_as(&self, login: &str, role: Option<Role>, admin: bool) -> String {
        let a = self.accounts();
        let invitation = a.add_user("test", login, "", admin).unwrap();
        let session = a.accept_invitation(&invitation.secret, PASSWORD).unwrap();
        a.set_role("test", SubjectKind::User, login, "open", role)
            .unwrap();
        format!("Cookie: tg_session={}", session.secret)
    }

    fn call(&self, who: &str, method: &str, path: &str, body: &[u8]) -> Reply {
        let mut s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        let who = if who.is_empty() {
            String::new()
        } else {
            format!("{who}\r\n")
        };
        let head = format!(
            "{method} {path} HTTP/1.1\r\nHost: localhost\r\n{who}Content-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        s.write_all(head.as_bytes()).unwrap();
        s.write_all(body).unwrap();
        let mut raw = Vec::new();
        s.read_to_end(&mut raw).unwrap();
        let text = String::from_utf8_lossy(&raw);
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        Reply {
            status: head.split(' ').nth(1).unwrap().parse().unwrap(),
            head: head.to_string(),
            body: body.to_string(),
        }
    }

    fn send(&self, who: &str, method: &str, path: &str, body: Value) -> Reply {
        self.call(who, method, path, body.to_string().as_bytes())
    }

    pub fn get(&self, who: &str, path: &str) -> Reply {
        self.call(who, "GET", path, b"")
    }

    fn status_of(&self, who: &str, id: &str) -> String {
        let item = self.get(who, &format!("/api/p/open/item/{id}")).json();
        item["status"]
            .as_str()
            .unwrap_or_else(|| panic!("{item}"))
            .to_string()
    }
}

/// Every route that changes something, and the lowest role that may use it.
const ROUTES: &[(&str, &str, Role)] = &[
    ("POST", "baselines/none/verify", Role::Reader),
    ("POST", "comments", Role::Author),
    ("POST", "comments/resolve", Role::Author),
    ("PATCH", "item/NONE", Role::Author),
    ("POST", "item", Role::Author),
    ("POST", "bulk", Role::Author),
    ("POST", "trash", Role::Author),
    ("POST", "trash/restore", Role::Author),
    ("POST", "import/xlsx", Role::Author),
    ("POST", "collections", Role::Author),
    ("PUT", "doctree", Role::Author),
    ("PUT", "docspec/NONE", Role::Author),
    ("POST", "links/accept", Role::Author),
    ("POST", "approvals", Role::Reviewer),
    ("POST", "baselines", Role::Reviewer),
    ("PUT", "workflow", Role::Admin),
    ("PUT", "template", Role::Admin),
    ("PUT", "presentation", Role::Admin),
    ("PUT", "doctypes/NONE", Role::Admin),
    ("PUT", "schema", Role::Admin),
    ("PUT", "settings", Role::Admin),
    ("POST", "something-new", Role::Admin),
];

#[test]
fn each_route_needs_its_role() {
    let site = site();
    let people = [Role::Reader, Role::Author, Role::Reviewer, Role::Admin]
        .map(|role| (role, site.person(role.as_str(), Some(role))));
    for (method, path, needed) in ROUTES {
        for (role, who) in &people {
            // An invalid body: allowed or not, nothing changes.
            let reply = site.call(who, method, &format!("/api/p/open/{path}"), b"!");
            assert_eq!(
                reply.status == 403,
                role < needed,
                "{role} {method} {path}: {} {}",
                reply.status,
                reply.body
            );
        }
    }
}

/// A route added to the server without a decision about its role is caught here.
#[test]
fn no_route_is_forgotten() {
    let source = include_str!("lib.rs");
    let mut seen = 0;
    for line in source.lines() {
        let Some(rest) = line.trim().strip_prefix("(Method::") else {
            continue;
        };
        let (method, rest) = rest.split_once(',').unwrap();
        let method = method.to_uppercase();
        if method == "GET" {
            continue;
        }
        let path = rest.split('"').nth(1).unwrap().trim_start_matches("/api/");
        seen += 1;
        assert!(
            ROUTES
                .iter()
                .any(|(m, p, _)| *m == method && (*p == path || (path.ends_with('/') && p.starts_with(path)))),
            "{method} {path} is not in ROUTES"
        );
    }
    assert!(seen > 15, "the routes are no longer found: {seen}");
    assert_eq!(needed_role(&Method::Delete, "/api/item/REQ-1"), Role::Admin);
    assert_eq!(needed_role(&Method::Patch, "/api/item/"), Role::Admin);
}

#[test]
fn nothing_is_read_without_signing_in() {
    let site = site();
    for path in [
        "/api/projects",
        "/api/p/open/items",
        "/api/p/none/items",
        "/api/items",
        "/api/bootstrap",
        "/api/events",
        "/api/review/dossier.pdf",
        "/api/admin/users",
        "/healthz",
    ] {
        assert_eq!(site.get("", path).status, 401, "{path}");
        assert_eq!(site.get("Cookie: tg_session=forged", path).status, 401, "{path}");
        assert_eq!(
            site.get("Authorization: Bearer tgp_forged", path).status,
            401,
            "{path}"
        );
    }
    let page = site.get("", "/");
    assert!(page.status == 200 || page.status == 503, "{}", page.status);
    let me = site.get("", "/api/auth/me").json();
    assert_eq!(me, json!({ "accounts": true, "provider": false, "user": null }));
}

#[test]
fn a_closed_project_looks_like_no_project() {
    let site = site();
    // Managing the server gives no access to what the projects hold.
    let root = site.person_as("root", None, true);
    let anna = site.person("anna", Some(Role::Admin));
    for who in [&root, &anna] {
        let closed = site.get(who, "/api/p/closed/items");
        let none = site.get(who, "/api/p/none/items");
        assert_eq!((closed.status, &closed.body), (404, &none.body));
        assert_eq!(site.get(who, "/api/items").status, 404, "the default project");
    }
    let list = site.get(&anna, "/api/projects").json();
    assert_eq!(list["default_id"], "open");
    assert_eq!(list["projects"].as_array().unwrap().len(), 1);
    assert_eq!(list["projects"][0]["role"], "admin");
    assert_eq!(site.get(&root, "/api/projects").json()["projects"], json!([]));
    let refused = site.journal();
    assert!(
        refused
            .iter()
            .any(|e| (e.actor.as_str(), e.project.as_str(), e.outcome.as_str())
                == ("anna", "closed", "refused"))
    );
}

#[test]
fn signing_in_and_out() {
    let site = site();
    site.person("anna", Some(Role::Reader));
    let bad = site.send(
        "",
        "POST",
        "/api/auth/login",
        json!({ "login": "anna", "password": "no" }),
    );
    let unknown = site.send(
        "",
        "POST",
        "/api/auth/login",
        json!({ "login": "zoe", "password": "no" }),
    );
    assert_eq!((bad.status, &bad.body), (401, &unknown.body));

    let good = site.send(
        "",
        "POST",
        "/api/auth/login",
        json!({ "login": "Anna", "password": PASSWORD }),
    );
    assert_eq!(good.status, 200, "{}", good.body);
    for part in ["HttpOnly", "SameSite=Lax", "Path=/;", "Max-Age=", "no-store"] {
        assert!(good.head.contains(part), "{part}: {}", good.head);
    }
    let who = format!("Cookie: other=1; {}", good.cookie());
    assert_eq!(site.get(&who, "/api/auth/me").json()["user"]["login"], "anna");
    assert_eq!(site.get(&who, "/api/p/open/items").status, 200);
    assert_eq!(site.send(&who, "POST", "/api/auth/logout", json!({})).status, 200);
    assert_eq!(site.get(&who, "/api/p/open/items").status, 401);

    // Another site cannot act with the session of the browser.
    let who = site.person("bob", Some(Role::Author));
    let foreign = format!("{who}\r\nOrigin: https://evil.example");
    let patch = json!({ "title": "stolen" });
    assert_eq!(
        site.send(&foreign, "PATCH", "/api/p/open/item/REQ-1", patch)
            .status,
        403
    );
}

#[test]
fn an_invitation_opens_a_session() {
    let site = site();
    let root = site.person_as("root", None, true);
    let made = site.send(&root, "POST", "/api/admin/users", json!({ "login": "bob" }));
    assert_eq!(made.status, 200, "{}", made.body);
    let invitation = made.json()["invitation"].clone();
    let short = json!({ "invitation": invitation, "password": "short" });
    assert_eq!(site.send("", "POST", "/api/auth/invitation", short).status, 400);
    let accept = json!({ "invitation": invitation, "password": PASSWORD });
    let reply = site.send("", "POST", "/api/auth/invitation", accept.clone());
    let who = format!("Cookie: {}", reply.cookie());
    assert_eq!(site.get(&who, "/api/auth/me").json()["user"]["login"], "bob");
    assert_eq!(site.send("", "POST", "/api/auth/invitation", accept).status, 400);

    let change = json!({ "current": PASSWORD, "password": "a second long password" });
    let changed = site.send(&who, "POST", "/api/auth/password", change);
    assert_eq!(changed.status, 200, "{}", changed.body);
    assert_eq!(
        site.get(&who, "/api/projects").status,
        401,
        "the former session ended"
    );
}

#[test]
fn the_author_is_the_person_who_signed_in() {
    let site = site();
    let anna = site.person("anna", Some(Role::Reviewer));
    let patch = json!({ "title": "Changed", "actor": "somebody else" });
    let reply = site.send(&anna, "PATCH", "/api/p/open/item/REQ-1", patch);
    assert_eq!(reply.status, 200, "{}", reply.body);
    let bulk = json!({ "ids": ["REQ-2"], "status": "draft", "actor": "somebody else" });
    let reply = site.send(&anna, "POST", "/api/p/open/bulk", bulk);
    assert_eq!(reply.json()["applied"], 1, "{}", reply.body);
    let seen = site.get(&anna, "/api/p/open/item/REQ-3").json()["content"].clone();
    let approval = json!({ "item": "REQ-3", "meaning": "approved", "seen": seen, "actor": "somebody else" });
    let reply = site.send(&anna, "POST", "/api/p/open/approvals", approval);
    assert_eq!(reply.status, 200, "{}", reply.body);
    for path in ["history?id=REQ-1", "history?id=REQ-2", "review"] {
        let trace = site.get(&anna, &format!("/api/p/open/{path}"));
        assert!(trace.body.contains("anna"), "{path}: {}", trace.body);
        assert!(!trace.body.contains("somebody else"), "{path}: {}", trace.body);
    }
    let journal = site.journal();
    assert!(journal
        .iter()
        .any(|e| (e.actor.as_str(), e.target.as_str(), e.outcome.as_str())
            == ("anna", "/api/item/REQ-1", "200")));
}

#[test]
fn an_author_cannot_approve_by_another_way() {
    let site = site();
    let anna = site.person("anna", Some(Role::Author));
    let rita = site.person("rita", Some(Role::Reviewer));
    let approve = json!({ "status": "approved" });
    let one = "/api/p/open/item/REQ-2";
    assert_eq!(site.send(&anna, "PATCH", one, approve.clone()).status, 403);
    let shouted = json!({ "status": " APPROVED " });
    assert_ne!(site.send(&anna, "PATCH", one, shouted).status, 200);
    let bulk = json!({ "ids": ["REQ-2", "REQ-3"], "status": "approved" });
    assert_eq!(
        site.send(&anna, "POST", "/api/p/open/bulk", bulk.clone()).status,
        403
    );
    for spec in [
        json!({ "status": "released" }),
        json!({ "spec": { "status": "approved" } }),
    ] {
        let reply = site.send(&anna, "PUT", "/api/p/open/docspec/SRS", spec);
        assert_eq!(reply.status, 403, "{}", reply.body);
    }
    assert_eq!(site.status_of(&anna, "REQ-2"), "in_review");

    assert_eq!(site.send(&rita, "PATCH", one, approve).status, 200);
    assert_eq!(site.status_of(&rita, "REQ-2"), "approved");
}

#[test]
fn a_project_may_refuse_own_approvals() {
    let site = site();
    let config = site.dir.join("open/.tessagraph/config.yaml");
    let text = std::fs::read_to_string(&config).unwrap();
    std::fs::write(&config, format!("{text}\nforbid_own_approval: true\n")).unwrap();
    let rita = site.person("rita", Some(Role::Reviewer));
    let rob = site.person("rob", Some(Role::Reviewer));
    let path = "/api/p/open/item/REQ-2";
    let change = json!({ "title": "Mine" });
    assert_eq!(site.send(&rita, "PATCH", path, change).status, 200);
    let approve = json!({ "status": "approved" });
    let own = site.send(&rita, "PATCH", path, approve.clone());
    assert_eq!(own.status, 403);
    assert!(own.body.contains("your own change"), "{}", own.body);
    let bulk = json!({ "ids": ["REQ-2"], "status": "approved" });
    assert_eq!(site.send(&rita, "POST", "/api/p/open/bulk", bulk).status, 403);
    let sign = json!({ "item": "REQ-2", "meaning": "approved" });
    assert_eq!(
        site.send(&rita, "POST", "/api/p/open/approvals", sign).status,
        403
    );
    assert_eq!(site.send(&rob, "PATCH", path, approve).status, 200);
}

/// `forbid_own_approval` in the project `open`, with two reviewers.
fn four_eyes() -> (Site, String, String) {
    let site = site();
    let config = site.dir.join("open/.tessagraph/config.yaml");
    let text = std::fs::read_to_string(&config).unwrap();
    std::fs::write(&config, format!("{text}\nforbid_own_approval: true\n")).unwrap();
    let rita = site.person("rita", Some(Role::Reviewer));
    let rob = site.person("rob", Some(Role::Reviewer));
    (site, rita, rob)
}

#[test]
fn an_accepted_link_is_signed_and_is_no_change_of_the_text() {
    let (site, rita, rob) = four_eyes();
    let source = "/api/p/open/item/REQ-2";
    let links = json!({ "links": [{ "rel": "derived_from", "to": "REQ-1" }] });
    assert_eq!(site.send(&rob, "PATCH", source, links).status, 200);
    let target = json!({ "title": "Another title" });
    let reply = site.send(&rob, "PATCH", "/api/p/open/item/REQ-1", target);
    assert_eq!(reply.status, 200);

    let state = || site.get(&rita, "/api/p/open/links/state?id=REQ-2").json()["rows"][0].clone();
    assert_eq!(state()["state"], "changed");
    let accept = json!({ "item": "REQ-2", "rel": "derived_from", "to": "REQ-1",
        "seen": state()["current"], "actor": "someone else" });
    let reply = site.send(&rita, "POST", "/api/p/open/links/accept", accept);
    assert_eq!(reply.status, 200, "{}", reply.body);
    assert_eq!(state()["state"], "accepted");
    let revision = reply.json()["revision"].clone();
    let history = site.get(&rita, "/api/p/open/history?id=REQ-2").json();
    assert_eq!(history["revisions"][0]["revision"], revision);
    assert_eq!(history["revisions"][0]["actor"], "rita");

    // Rob wrote the object last: Rita may approve it, and Rob may not.
    let seen = site.get(&rita, "/api/p/open/item/REQ-2").json()["content"].clone();
    let sign = json!({ "item": "REQ-2", "meaning": "approved", "seen": seen });
    let approvals = "/api/p/open/approvals";
    assert_eq!(site.send(&rob, "POST", approvals, sign.clone()).status, 403);
    let reply = site.send(&rita, "POST", approvals, sign);
    assert_eq!(reply.status, 200, "{}", reply.body);
}

#[test]
fn an_own_change_stays_so_by_every_way() {
    let (site, rita, rob) = four_eyes();
    let path = "/api/p/open/item/REQ-2";
    // Written and approved at once.
    let both = json!({ "title": "Mine", "status": "approved" });
    assert_eq!(site.send(&rita, "PATCH", path, both).status, 403);
    // A status set by someone else does not make the text theirs.
    let one = "/api/p/open/item/REQ-1";
    assert_eq!(
        site.send(&rita, "PATCH", one, json!({ "title": "Mine" })).status,
        200
    );
    let ready = json!({ "status": "in_review" });
    assert_eq!(site.send(&rob, "PATCH", one, ready).status, 200);
    let approve = json!({ "status": "approved" });
    assert_eq!(site.send(&rita, "PATCH", one, approve.clone()).status, 403);
    assert_eq!(site.send(&rob, "PATCH", one, approve).status, 200);
}

#[test]
fn an_approval_is_read_in_one_way_only() {
    let (site, rita, _) = four_eyes();
    let approvals = "/api/p/open/approvals";
    let list = json!(["REQ-2", "approved", "someone else", 1]);
    assert_eq!(site.send(&rita, "POST", approvals, list).status, 400);
    let odd = br#"{"item":"REQ-2","meaning":"approved","actor":"someone else","seen":"r1","x":1e999}"#;
    assert_eq!(site.call(&rita, "POST", approvals, odd).status, 400);
    assert!(!site
        .get(&rita, "/api/p/open/review")
        .body
        .contains("someone else"));
}

#[test]
fn an_own_document_is_approved_by_someone_else() {
    let (site, rita, rob) = four_eyes();
    let path = "/api/p/open/docspec/SRS";
    let put = |who: &str, spec: Value| site.send(who, "PUT", path, json!({ "spec": spec })).status;
    assert_eq!(put(&rita, json!({ "title": "Mine", "status": "approved" })), 403);
    assert_eq!(put(&rita, json!({ "title": "Mine" })), 200);
    assert_eq!(put(&rita, json!({ "status": "approved" })), 403);
    // Approving is not writing: Rob may also release it.
    assert_eq!(put(&rob, json!({ "title": "Mine", "status": "approved" })), 200);
    assert_eq!(put(&rob, json!({ "status": "released" })), 200);
}

#[test]
fn an_import_approves_nothing_of_its_sender() {
    let (site, rita, rob) = four_eyes();
    let book = |status: &str| {
        let text =
            format!("---\nid: ROW-1\ntitle: \"Row\"\nkind: requirement\nstatus: {status}\nrevision: 1\n---\n\nBody.\n");
        let item = tessagraph_core::model::WorkItem::parse(&text).unwrap();
        let row = tessagraph_core::xlsx::XlsxRow::of(&item, String::new());
        tessagraph_core::xlsx::export_rows(&[row], "Rows").unwrap()
    };
    let import = |who: &str, status: &str| {
        let path = "/api/p/open/import/xlsx?name=rows";
        site.call(who, "POST", path, &book(status))
    };
    let first = import(&rita, "in_review");
    assert_eq!(first.status, 200, "{}", first.body);
    assert_eq!(import(&rita, "approved").status, 403);
    let seen = site.get(&rita, "/api/p/open/item/ROW-1").json()["content"].clone();
    let sign = json!({ "item": "ROW-1", "meaning": "approved", "seen": seen });
    let approvals = "/api/p/open/approvals";
    assert_eq!(site.send(&rita, "POST", approvals, sign.clone()).status, 403);
    assert_eq!(site.send(&rob, "POST", approvals, sign).status, 200);
}

#[test]
fn a_page_of_someone_else_saves_nothing() {
    let site = site();
    let bob = site.person("bob", Some(Role::Author));
    let path = "/api/p/open/item/REQ-1";
    let change = json!({ "title": "Of Anna" });
    let stale = format!("{bob}\r\nX-Tessagraph-User: anna");
    assert_eq!(site.send(&stale, "PATCH", path, change.clone()).status, 401);
    let own = format!("{bob}\r\nX-Tessagraph-User: bob");
    assert_eq!(site.send(&own, "PATCH", path, change).status, 200);
}

#[test]
fn a_large_project_is_judged_on_its_files() {
    let site = site();
    let anna = site.person("anna", Some(Role::Author));
    let item = site.dir.join("open/items/REQ-1.md");
    let text = std::fs::read_to_string(&item).unwrap();
    std::fs::write(&item, text.replace("status: draft", "status: approved")).unwrap();
    assert_eq!(site.get(&anna, "/api/p/open/items").status, 200);
    let projects = site.reg.projects.read().unwrap();
    // From here on, nobody looks at the files before a minute.
    projects["open"].app.pretend_large(false);
    // Taken back outside the server, which has not seen it.
    std::fs::write(&item, text).unwrap();
    let approve = json!({ "status": "approved" });
    let reply = site.send(&anna, "PATCH", "/api/p/open/item/REQ-1", approve);
    assert_eq!(reply.status, 403, "{}", reply.body);
}

#[test]
fn a_token_opens_one_project_only() {
    let site = site();
    let anna = site.person("anna", Some(Role::Reviewer));
    site.accounts()
        .set_role("test", SubjectKind::User, "anna", "closed", Some(Role::Admin))
        .unwrap();
    let ask = json!({ "name": "ci", "project": "open", "role": "reader", "days": 30 });
    let made = site.send(&anna, "POST", "/api/auth/tokens", ask).json();
    let bearer = format!("Authorization: Bearer {}", made["token"].as_str().unwrap());
    assert_eq!(site.get(&bearer, "/api/p/open/items").status, 200);
    assert_eq!(site.get(&bearer, "/api/p/closed/items").status, 404);
    let patch = json!({ "title": "x" });
    assert_eq!(
        site.send(&bearer, "PATCH", "/api/p/open/item/REQ-1", patch)
            .status,
        403
    );
    assert_eq!(site.get(&bearer, "/api/auth/tokens").status, 401, "no new token");

    let rows = site.get(&anna, "/api/auth/tokens").json();
    assert!(!rows.to_string().contains("tgp_"), "{rows}");
    let id = rows["rows"][0]["id"].as_i64().unwrap();
    let gone = site.call(&anna, "DELETE", &format!("/api/auth/tokens/{id}"), b"");
    assert_eq!(gone.status, 200);
    assert_eq!(site.get(&bearer, "/api/p/open/items").status, 401);
}

#[test]
fn administration_is_for_administrators() {
    let site = site();
    let root = site.person_as("root", None, true);
    let lead = site.person("lead", Some(Role::Admin));
    let anna = site.person("anna", Some(Role::Reviewer));
    for path in ["users", "journal", "journal.csv", "journal/verification"] {
        let path = format!("/api/admin/{path}");
        assert_eq!(site.get(&root, &path).status, 200, "{path}");
        assert_eq!(site.get(&lead, &path).status, 403, "{path}");
    }
    // The administrator of a project gives the roles of that project only.
    let give =
        |project: &str| json!({ "project": project, "kind": "user", "subject": "anna", "role": "admin" });
    let put = |who: &str, project: &str| site.send(who, "PUT", "/api/admin/roles", give(project)).status;
    assert_eq!(put(&anna, "open"), 403);
    assert_eq!(put(&lead, "closed"), 403);
    assert_eq!(put(&lead, "open"), 200);
    assert_ne!(site.call(&anna, "PUT", "/api/p/open/workflow", b"!").status, 403);
    let rows = site.get(&anna, "/api/admin/roles?project=open").json();
    assert_eq!(rows["rows"].as_array().unwrap().len(), 2, "{rows}");

    // A blocked account is out at once.
    let block = json!({ "active": false });
    assert_eq!(
        site.send(&root, "PATCH", "/api/admin/users/anna", block).status,
        200
    );
    assert_eq!(site.get(&anna, "/api/p/open/items").status, 401);
    let verdict = site.get(&root, "/api/admin/journal/verification").json();
    assert_eq!(verdict["broken_at"], Value::Null, "{verdict}");
}

#[test]
fn a_deleted_project_leaves_no_role_behind() {
    let site = site();
    let root = site.person_as("root", None, true);
    let anna = site.person("anna", Some(Role::Admin));
    let new = json!({ "id": "fresh", "name": "Fresh" });
    assert_eq!(site.send(&anna, "POST", "/api/projects", new.clone()).status, 403);
    let made = site.send(&root, "POST", "/api/projects", new);
    assert!(made.status < 300, "{} {}", made.status, made.body);
    assert_eq!(
        site.get(&root, "/api/p/fresh/items").status,
        200,
        "its creator opens it"
    );
    assert_eq!(
        site.call(&anna, "DELETE", "/api/projects?id=open", b"").status,
        403
    );
    let gone = site.call(&root, "DELETE", "/api/projects?id=open", b"");
    assert_eq!(gone.status, 200, "{}", gone.body);
    assert_eq!(site.accounts().grants("open").unwrap().len(), 0);
}

/// An event stream lasts for hours: it must end with the right to read it.
#[test]
fn an_event_stream_ends_with_the_role() {
    let (tx, rx) = std::sync::mpsc::channel();
    let mut stream = crate::SseStream {
        still_open: Some(Box::new(|| false)),
        checked: std::time::Instant::now() - crate::STREAM_CHECK,
        rx,
        buf: Vec::new(),
        pos: 0,
        primed: true,
    };
    tx.send("data: secret\n\n".to_string()).unwrap();
    assert_eq!(stream.read(&mut [0; 64]).unwrap(), 0);
}

#[test]
fn a_shared_server_needs_accounts_or_a_clear_choice() {
    let listen = |host: &str, open| crate::Listen {
        host: host.parse().unwrap(),
        port: 0,
        allowed_hosts: Vec::new(),
        access: None,
        open,
    };
    assert!(crate::listen_addr(&listen("127.0.0.1", false)).is_ok());
    let refused = crate::listen_addr(&listen("0.0.0.0", false)).unwrap_err();
    assert!(refused.to_string().contains("--accounts"), "{refused}");
    assert!(crate::listen_addr(&listen("0.0.0.0", true)).is_ok());
}

#[test]
fn the_accounts_file_stays_out_of_the_projects() {
    let site = site();
    assert!(crate::open_accounts(&site.dir.join("open/items/accounts.sqlite")).is_err());
    assert!(crate::open_accounts(&site.dir.join("accounts.sqlite")).is_ok());
    #[cfg(unix)]
    {
        let inside = site.dir.join("open/items/real.sqlite");
        std::fs::write(&inside, b"").unwrap();
        let link = site.dir.join("link.sqlite");
        std::os::unix::fs::symlink(&inside, &link).unwrap();
        assert!(crate::open_accounts(&link).is_err());
        std::fs::remove_file(&inside).unwrap();
        assert!(crate::open_accounts(&link).is_err());
    }
}

/// The check of the rights reads the project: the format comes before it.
#[test]
fn a_decision_on_a_newer_format_says_to_update() {
    let (site, rita, _) = four_eyes();
    let seen = site.get(&rita, "/api/p/open/item/REQ-2").json()["content"].clone();
    let config = tessagraph_core::store::Project::config_path(&site.dir.join("open"));
    let text = std::fs::read_to_string(&config).unwrap();
    std::fs::write(&config, format!("format: 99\n{text}")).unwrap();
    let sign = json!({ "item": "REQ-2", "meaning": "approved", "seen": seen });
    let reply = site.send(&rita, "POST", "/api/p/open/approvals", sign);
    assert_eq!(reply.status, 409, "{}", reply.body);
    assert!(reply.body.contains("format"), "{}", reply.body);
}
