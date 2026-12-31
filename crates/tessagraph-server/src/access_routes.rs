//! `/api/auth/*`: signing in and out, one's own password and tokens.
//! `/api/admin/*`: accounts, roles and journal, for the administration pages.

use anyhow::{Context as _, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use tessagraph_auth::journal::{self, Filter};
use tessagraph_auth::{Identity, Invitation, Refused, Role, Session, SubjectKind, User};
use tiny_http::{Method, Request, Response};

use crate::access::{cookie, Access};
use crate::{http_header, param, read_bytes, respond_error, urldecode};

/// These requests are a few words long.
const MAX_BODY: u64 = 16 * 1024;
/// Keeps the start of a sign-in through the provider. It has no `__Host-` prefix,
/// because it is limited to a path.
const FLOW_COOKIE: &str = "tg_oidc";
const FLOW_PATH: &str = "/api/auth/oidc";
const MAX_JOURNAL: usize = 1000;

/// An answer, with the cookies it sets.
struct Answer {
    status: u16,
    body: String,
    ctype: &'static str,
    headers: Vec<(&'static str, String)>,
}

impl Answer {
    fn json(body: Value) -> Answer {
        Answer {
            status: 200,
            body: body.to_string(),
            ctype: "application/json",
            headers: Vec::new(),
        }
    }

    fn error(status: u16, message: &str) -> Answer {
        Answer {
            status,
            ..Answer::json(json!({ "error": message }))
        }
    }

    fn redirect(to: &str) -> Answer {
        let mut answer = Answer::json(Value::Null);
        answer.status = 302;
        answer.with("Location", to.to_string())
    }

    fn with(mut self, name: &'static str, value: String) -> Answer {
        self.headers.push((name, value));
        self
    }
}

fn send(request: Request, answer: Answer) -> Result<()> {
    let mut response = Response::from_string(answer.body)
        .with_status_code(answer.status)
        .with_header(http_header(b"Content-Type", answer.ctype.as_bytes())?)
        .with_header(http_header(b"Cache-Control", b"no-store")?);
    for (name, value) in &answer.headers {
        response = response.with_header(http_header(name.as_bytes(), value.as_bytes())?);
    }
    let _ = request.respond(response);
    Ok(())
}

/// A refusal is explained; a fault is logged, and its details stay here.
fn settle(outcome: Result<Answer>) -> Answer {
    outcome.unwrap_or_else(|e| match e.downcast_ref::<Refused>() {
        Some(refused) => Answer::error(400, refused.0),
        None => {
            eprintln!("request failed: {e:#}");
            Answer::error(500, "the server met an error: see its log")
        }
    })
}

fn body<T: for<'de> Deserialize<'de>>(request: &mut Request) -> Result<T> {
    let bytes = read_bytes(request, MAX_BODY)?.ok_or(Refused("request body too large"))?;
    serde_json::from_slice(&bytes).map_err(|_| Refused("invalid request").into())
}

fn user_json(user: &User) -> Value {
    json!({ "login": user.login, "name": user.name, "server_admin": user.server_admin, "external": user.external })
}

/// The answer is the same everywhere: the page asks first whether it must show a
/// sign-in form.
pub(crate) fn without_accounts(request: Request, path: &str) -> Result<()> {
    if path == "/api/auth/me" {
        return send(request, Answer::json(json!({ "accounts": false })));
    }
    respond_error(request, 404, "this server has no accounts")
}

impl Access {
    fn session_cookie(&self, value: &str, max_age: i64) -> String {
        // `Lax`: the browser sends it when it comes back from the provider, but
        // never with a change asked by another site.
        format!(
            "{}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{}",
            self.cookie_name(),
            self.secure_flag()
        )
    }

    fn flow_cookie(&self, value: &str, max_age: i64) -> String {
        format!(
            "{FLOW_COOKIE}={value}; Path={FLOW_PATH}; HttpOnly; SameSite=Lax; Max-Age={max_age}{}",
            self.secure_flag()
        )
    }

    fn secure_flag(&self) -> &'static str {
        if self.secure {
            "; Secure"
        } else {
            ""
        }
    }

    fn signed_in(&self, session: &Session) -> Answer {
        Answer::json(json!({ "user": user_json(&session.user) })).with(
            "Set-Cookie",
            self.session_cookie(&session.secret, session.max_age),
        )
    }
}

pub(crate) fn auth(access: &Access, mut request: Request, url: &str) -> Result<()> {
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let method = request.method().clone();
    let answer = match (&method, path) {
        (Method::Get, "/api/auth/oidc/start") => oidc_start(access),
        (Method::Get, "/api/auth/oidc/callback") => oidc_callback(access, &request, query),
        _ => auth_json(access, &mut request, &method, path),
    };
    send(request, settle(answer))
}

#[derive(Deserialize)]
struct SignIn {
    login: String,
    password: String,
}

#[derive(Deserialize)]
struct Accept {
    invitation: String,
    password: String,
}

#[derive(Deserialize)]
struct NewPassword {
    current: String,
    password: String,
}

#[derive(Deserialize)]
struct NewToken {
    name: String,
    project: String,
    role: Role,
    days: u32,
}

fn auth_json(access: &Access, request: &mut Request, method: &Method, path: &str) -> Result<Answer> {
    let accounts = &access.accounts;
    match (method, path) {
        (Method::Get, "/api/auth/me") => {
            let who = access.identify(request)?;
            return Ok(Answer::json(json!({
                "accounts": true,
                "provider": access.provider.is_some(),
                "user": who.map(|w| user_json(&w.user)),
            })));
        }
        (Method::Post, "/api/auth/login") => {
            let given: SignIn = body(request)?;
            return match accounts.sign_in(&given.login, &given.password) {
                Ok(session) => Ok(access.signed_in(&session)),
                Err(e) => match e.downcast_ref::<Refused>() {
                    Some(refused) => Ok(Answer::error(401, refused.0)),
                    None => Err(e),
                },
            };
        }
        (Method::Post, "/api/auth/invitation") => {
            let given: Accept = body(request)?;
            let session = accounts.accept_invitation(&given.invitation, &given.password)?;
            return Ok(access.signed_in(&session));
        }
        _ => {}
    }
    // The rest is about the person who signed in, and a script is not a person.
    let Some(who) = access.identify(request)?.filter(|w| w.limit.is_none()) else {
        return Ok(Answer::error(401, "sign in first"));
    };
    match (method, path) {
        (Method::Post, "/api/auth/logout") => {
            if let Some(value) = cookie(request, access.cookie_name()) {
                accounts.sign_out(&who, &value)?;
            }
            Ok(Answer::json(json!({ "ok": true })).with("Set-Cookie", access.session_cookie("", 0)))
        }
        (Method::Post, "/api/auth/password") => {
            let given: NewPassword = body(request)?;
            let session = accounts.change_password(&who, &given.current, &given.password)?;
            Ok(access.signed_in(&session))
        }
        (Method::Get, "/api/auth/tokens") => Ok(Answer::json(json!({ "rows": accounts.tokens(&who)? }))),
        (Method::Post, "/api/auth/tokens") => {
            let given: NewToken = body(request)?;
            let token = accounts.create_token(&who, &given.name, &given.project, given.role, given.days)?;
            Ok(Answer::json(json!({ "token": token })))
        }
        (Method::Delete, _) => {
            let id = path
                .strip_prefix("/api/auth/tokens/")
                .and_then(|id| id.parse().ok())
                .ok_or(Refused("unknown token"))?;
            accounts.revoke_token(&who, id)?;
            Ok(Answer::json(json!({ "ok": true })))
        }
        _ => Ok(Answer::error(404, "not found")),
    }
}

fn oidc_start(access: &Access) -> Result<Answer> {
    let Some(provider) = &access.provider else {
        return Ok(Answer::error(404, "this server has no identity provider"));
    };
    match provider.start() {
        Ok(start) => {
            Ok(Answer::redirect(&start.url).with("Set-Cookie", access.flow_cookie(&start.keep, 600)))
        }
        Err(e) => Ok(back_with(access, &e)),
    }
}

fn oidc_callback(access: &Access, request: &Request, query: &str) -> Result<Answer> {
    let Some(provider) = &access.provider else {
        return Ok(Answer::error(404, "this server has no identity provider"));
    };
    let kept = cookie(request, FLOW_COOKIE).unwrap_or_default();
    let state = param(query, "state").unwrap_or_default();
    let signed = match param(query, "code") {
        Some(code) => provider.finish(&kept, &state, &code).and_then(|p| {
            access
                .accounts
                .sign_in_external(&p.issuer, &p.subject, &p.login, &p.name, &p.groups)
        }),
        None => Err(Refused("the identity provider did not let you in").into()),
    };
    match signed {
        Ok(session) => Ok(Answer::redirect("/")
            .with("Set-Cookie", access.flow_cookie("", 0))
            .with(
                "Set-Cookie",
                access.session_cookie(&session.secret, session.max_age),
            )),
        Err(e) => {
            access.accounts.record_cheap_refusal(&journal::Event {
                actor: "?",
                action: "sign-in",
                target: "identity provider",
                outcome: "refused",
                ..Default::default()
            })?;
            Ok(back_with(access, &e))
        }
    }
}

/// The browser shows this answer itself, so an error goes back to the sign-in
/// page. The message is after `#`: it never reaches a server or its logs.
fn back_with(access: &Access, error: &anyhow::Error) -> Answer {
    let message = match error.downcast_ref::<Refused>() {
        Some(refused) => refused.0,
        None => {
            eprintln!("sign-in through the identity provider failed: {error:#}");
            "the sign-in through the identity provider failed: the server log says why"
        }
    };
    let encoded: String = message
        .bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => char::from(b).to_string(),
            other => format!("%{other:02X}"),
        })
        .collect();
    Answer::redirect(&format!("/#sign-in-error={encoded}")).with("Set-Cookie", access.flow_cookie("", 0))
}

// ------------------------------------------------------------ administration

#[derive(Deserialize)]
struct NewUser {
    login: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    server_admin: bool,
}

#[derive(Deserialize)]
struct UserChange {
    active: Option<bool>,
    server_admin: Option<bool>,
}

#[derive(Deserialize)]
struct RoleChange {
    project: String,
    kind: SubjectKind,
    subject: String,
    /// `null` takes the role back.
    role: Option<Role>,
}

fn invitation_json(invitation: &Invitation) -> Value {
    json!({ "login": invitation.login, "invitation": invitation.secret })
}

pub(crate) fn admin(access: &Access, who: &Identity, mut request: Request, url: &str) -> Result<()> {
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let method = request.method().clone();
    let answer = admin_answer(access, who, &mut request, &method, path, query);
    send(request, settle(answer))
}

fn admin_answer(
    access: &Access,
    who: &Identity,
    request: &mut Request,
    method: &Method,
    path: &str,
    query: &str,
) -> Result<Answer> {
    let accounts = &access.accounts;
    let refuse = |project: &str| -> Result<Answer> {
        access.refused(who, project, method, path)?;
        Ok(Answer::error(403, "only an administrator may do this"))
    };
    // The roles of a project are the business of its administrators too.
    if path == "/api/admin/roles" {
        let manages = |project: &str| -> Result<bool> {
            Ok(who.is_server_admin()
                || (who.limit.is_none() && accounts.role_in(who, project)? == Some(Role::Admin)))
        };
        return match method {
            Method::Get => {
                let project = param(query, "project").unwrap_or_default();
                if !manages(&project)? {
                    return refuse(&project);
                }
                Ok(Answer::json(json!({ "rows": accounts.grants(&project)? })))
            }
            Method::Put => {
                let change: RoleChange = body(request)?;
                if !manages(&change.project)? {
                    return refuse(&change.project);
                }
                if change.project.is_empty() || change.project.contains(char::is_control) {
                    return Err(Refused("invalid project id").into());
                }
                accounts.set_role(
                    who.login(),
                    change.kind,
                    &change.subject,
                    &change.project,
                    change.role,
                )?;
                Ok(Answer::json(json!({ "ok": true })))
            }
            _ => Ok(Answer::error(405, "unsupported method")),
        };
    }
    if !who.is_server_admin() {
        return refuse("");
    }
    let rest = path.strip_prefix("/api/admin/").unwrap_or("");
    let parts: Vec<&str> = rest.split('/').collect();
    match (method, parts.as_slice()) {
        (Method::Get, ["users"]) => Ok(Answer::json(json!({ "rows": accounts.users()? }))),
        (Method::Post, ["users"]) => {
            let new: NewUser = body(request)?;
            let invitation = accounts.add_user(who.login(), &new.login, &new.name, new.server_admin)?;
            Ok(Answer::json(invitation_json(&invitation)))
        }
        (Method::Patch, ["users", login]) => {
            let change: UserChange = body(request)?;
            let login = urldecode(login);
            if let Some(active) = change.active {
                accounts.set_active(who.login(), &login, active)?;
            }
            if let Some(server_admin) = change.server_admin {
                accounts.set_server_admin(who.login(), &login, server_admin)?;
            }
            Ok(Answer::json(json!({ "ok": true })))
        }
        (Method::Post, ["users", login, "invitation"]) => {
            let invitation = accounts.invite(who.login(), &urldecode(login))?;
            Ok(Answer::json(invitation_json(&invitation)))
        }
        (Method::Delete, ["users", login, "sessions"]) => {
            accounts.end_sessions(who.login(), &urldecode(login))?;
            Ok(Answer::json(json!({ "ok": true })))
        }
        (Method::Get, ["journal"]) => Ok(Answer::json(json!({ "rows": accounts.journal(&filter(query))? }))),
        (Method::Get, ["journal.csv"]) => {
            let mut all = filter(query);
            all.limit = usize::MAX;
            let mut answer = Answer::json(Value::Null);
            answer.body = journal::to_csv(&accounts.journal(&all)?);
            answer.ctype = "text/csv; charset=utf-8";
            Ok(answer.with(
                "Content-Disposition",
                "attachment; filename=\"tessagraph-journal.csv\"".into(),
            ))
        }
        (Method::Get, ["journal", "verification"]) => {
            let result = accounts.verify_journal()?;
            Ok(Answer::json(serde_json::to_value(result).context("journal")?))
        }
        _ => Ok(Answer::error(404, "not found")),
    }
}

fn filter(query: &str) -> Filter {
    let text = |key: &str| param(query, key).filter(|v| !v.is_empty());
    Filter {
        actor: text("actor"),
        project: text("project"),
        before: text("before").and_then(|v| v.parse().ok()),
        limit: text("limit")
            .and_then(|v| v.parse().ok())
            .unwrap_or(100)
            .min(MAX_JOURNAL),
    }
}
