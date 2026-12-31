//! The accounts file: people, invitations, sessions, API tokens and roles.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{Condvar, Mutex, MutexGuard};

use anyhow::{Context as _, Result};
use rusqlite::{params, Connection, OptionalExtension as _, TransactionBehavior};
use serde::{Deserialize, Serialize};

use crate::journal::{self, Entry, Event, Filter, Verification};
use crate::{password, secret, Identity, Refused, Role};

const SECOND: i64 = 1000;
const MINUTE: i64 = 60 * SECOND;
const HOUR: i64 = 60 * MINUTE;

/// A working day. Groups are read at sign-in, so this is also the longest time a
/// group removed at the identity provider keeps its effect in a session.
const SESSION_LIFE: i64 = 8 * HOUR;
/// How long a token keeps the rights of the groups of its owner, after the owner
/// last signed in through the identity provider: someone who left the group, or
/// the organisation, does not keep them through a script.
const TOKEN_GROUPS_LIFE: i64 = 7 * 24 * HOUR;
const INVITE_LIFE: i64 = 72 * HOUR;
/// Longest life of an API token.
const MAX_TOKEN_DAYS: u32 = 366;
/// Failures in a row before an account has to wait.
const FREE_FAILURES: u32 = 5;
const MAX_WAIT: i64 = 15 * MINUTE;
/// Password checks at the same time: they are slow on purpose, and must not
/// take every processor.
const PARALLEL_CHECKS: usize = 2;

/// Logins whose failures are remembered: strangers can invent as many as they
/// like, but each one costs them a password check.
const MAX_FAILURES: usize = 100_000;
/// Refusals that cost nothing to provoke, written in the journal each minute.
/// Without a limit, a stranger could fill the disk.
const REFUSALS_A_MINUTE: u32 = 60;

const TOKEN_PREFIX: &str = "tgp_";

const DDL: &str = "
CREATE TABLE IF NOT EXISTS users(
  id           INTEGER PRIMARY KEY AUTOINCREMENT,
  login        TEXT NOT NULL UNIQUE,
  name         TEXT NOT NULL,
  password     TEXT,
  issuer       TEXT,
  subject      TEXT,
  active       INTEGER NOT NULL DEFAULT 1,
  server_admin INTEGER NOT NULL DEFAULT 0,
  created_at   INTEGER NOT NULL,
  UNIQUE(issuer, subject)
);
CREATE TABLE IF NOT EXISTS invites(
  hash       TEXT PRIMARY KEY,
  user_id    INTEGER NOT NULL UNIQUE REFERENCES users(id),
  expires_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS sessions(
  hash       TEXT PRIMARY KEY,
  user_id    INTEGER NOT NULL REFERENCES users(id),
  groups     TEXT NOT NULL,
  expires_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS sessions_user ON sessions(user_id);
CREATE TABLE IF NOT EXISTS tokens(
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  hash       TEXT NOT NULL UNIQUE,
  user_id    INTEGER NOT NULL REFERENCES users(id),
  name       TEXT NOT NULL,
  project    TEXT NOT NULL,
  role       TEXT NOT NULL,
  expires_at INTEGER NOT NULL,
  groups     TEXT NOT NULL,
  groups_at  INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS grants(
  kind    TEXT NOT NULL,
  subject TEXT NOT NULL,
  project TEXT NOT NULL,
  role    TEXT NOT NULL,
  PRIMARY KEY(kind, subject, project)
);
CREATE INDEX IF NOT EXISTS grants_project ON grants(project);
";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct User {
    pub login: String,
    pub name: String,
    pub active: bool,
    pub server_admin: bool,
    /// Signs in through the identity provider, and has no password here.
    pub external: bool,
    /// Has not chosen a password yet.
    pub invited: bool,
}

/// Secret to hand over to a person, once: it is not stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invitation {
    pub login: String,
    pub secret: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub user: User,
    /// Value of the cookie.
    pub secret: String,
    /// Seconds before it ends.
    pub max_age: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ApiToken {
    pub id: i64,
    pub name: String,
    pub project: String,
    pub role: Role,
    pub expires_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubjectKind {
    User,
    Group,
}

impl SubjectKind {
    fn as_str(self) -> &'static str {
        match self {
            SubjectKind::User => "user",
            SubjectKind::Group => "group",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Grant {
    pub kind: SubjectKind,
    pub subject: String,
    pub project: String,
    pub role: Role,
}

#[derive(Default)]
struct Failures {
    count: u32,
    wait_until: i64,
}

pub struct Accounts {
    conn: Mutex<Connection>,
    failures: Mutex<HashMap<String, Failures>>,
    /// The current minute, and the cheap refusals written during it.
    refusals: Mutex<(i64, u32)>,
    checks: (Mutex<usize>, Condvar),
    #[cfg(test)]
    skew: std::sync::atomic::AtomicI64,
}

/// Lower case, and no character that a log or a page could misread. `@` is there
/// for the identity providers whose names look like `anna@example.org`.
fn normalized_login(login: &str) -> Result<String, Refused> {
    let login = login.trim().to_ascii_lowercase();
    let known = |c: char| c.is_ascii_alphanumeric() || ".-_@".contains(c);
    if login.is_empty()
        || login.len() > 128
        || !login.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !login.chars().all(known)
    {
        return Err(Refused(
            "a login starts with a letter or a digit, and holds letters, digits, `.`, `-`, `_` and `@`",
        ));
    }
    Ok(login)
}

fn clean_name(name: &str, login: &str) -> String {
    let name: String = name
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(128)
        .collect();
    if name.is_empty() {
        login.to_string()
    } else {
        name
    }
}

const USER_COLUMNS: &str = "u.id, u.login, u.name, u.active, u.server_admin, u.issuer IS NOT NULL, \
                            u.password IS NULL AND u.issuer IS NULL";

fn user_row(r: &rusqlite::Row) -> rusqlite::Result<(i64, User)> {
    Ok((
        r.get(0)?,
        User {
            login: r.get(1)?,
            name: r.get(2)?,
            active: r.get(3)?,
            server_admin: r.get(4)?,
            external: r.get(5)?,
            invited: r.get(6)?,
        },
    ))
}

fn user_by_login(conn: &Connection, login: &str) -> Result<Option<(i64, User)>> {
    Ok(conn
        .query_row(
            &format!("SELECT {USER_COLUMNS} FROM users u WHERE u.login = ?1"),
            [login],
            user_row,
        )
        .optional()?)
}

fn known_user(conn: &Connection, login: &str) -> Result<(i64, User)> {
    user_by_login(conn, &login.trim().to_ascii_lowercase())?.ok_or_else(|| Refused("unknown account").into())
}

fn open_session(conn: &Connection, id: i64, user: User, groups: &[String], now: i64) -> Result<Session> {
    let value = secret::random()?;
    conn.execute(
        "INSERT INTO sessions(hash, user_id, groups, expires_at) VALUES (?1, ?2, ?3, ?4)",
        params![
            secret::digest(&value),
            id,
            serde_json::to_string(groups)?,
            now.saturating_add(SESSION_LIFE)
        ],
    )?;
    Ok(Session {
        user,
        secret: value,
        max_age: SESSION_LIFE / SECOND,
    })
}

const WRONG: Refused = Refused("wrong login or password");

/// The password may have changed while the former one was being checked.
fn still_current(conn: &Connection, id: i64, checked: &str) -> Result<()> {
    let stored: Option<String> =
        conn.query_row("SELECT password FROM users WHERE id = ?1", [id], |r| r.get(0))?;
    if stored.as_deref() != Some(checked) {
        return Err(WRONG.into());
    }
    Ok(())
}

fn new_invitation(conn: &Connection, id: i64, login: &str, now: i64) -> Result<Invitation> {
    let value = secret::random()?;
    conn.execute(
        "INSERT INTO invites(hash, user_id, expires_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(user_id) DO UPDATE SET hash = excluded.hash, expires_at = excluded.expires_at",
        params![secret::digest(&value), id, now.saturating_add(INVITE_LIFE)],
    )?;
    Ok(Invitation {
        login: login.to_string(),
        secret: value,
    })
}

/// The server must keep someone who can manage it.
fn keep_an_admin(conn: &Connection) -> Result<()> {
    let left: i64 = conn.query_row(
        "SELECT COUNT(*) FROM users WHERE server_admin = 1 AND active = 1",
        [],
        |r| r.get(0),
    )?;
    if left == 0 {
        return Err(Refused("the server needs at least one active administrator").into());
    }
    Ok(())
}

impl Accounts {
    /// Open the accounts file, and create it when it does not exist.
    pub fn open(path: &Path) -> Result<Accounts> {
        create_private(path).with_context(|| format!("cannot keep {} private", path.display()))?;
        let conn = Connection::open(path).with_context(|| format!("cannot open {}", path.display()))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Accounts::with(conn).with_context(|| format!("cannot use {} as accounts file", path.display()))
    }

    pub fn open_memory() -> Result<Accounts> {
        Accounts::with(Connection::open_in_memory()?)
    }

    fn with(conn: Connection) -> Result<Accounts> {
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "trusted_schema", "OFF")?;
        conn.execute_batch(DDL)?;
        conn.execute_batch(journal::DDL)?;
        Ok(Accounts {
            conn: Mutex::new(conn),
            failures: Mutex::default(),
            refusals: Mutex::default(),
            checks: (Mutex::new(0), Condvar::new()),
            #[cfg(test)]
            skew: Default::default(),
        })
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn now(&self) -> i64 {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
        #[cfg(test)]
        let now = now + self.skew.load(std::sync::atomic::Ordering::SeqCst);
        now
    }

    /// Run a change and its trace in one transaction.
    fn change<T>(
        &self,
        by: &str,
        action: &str,
        project: &str,
        target: &str,
        work: impl FnOnce(&Connection, i64) -> Result<T>,
    ) -> Result<T> {
        let now = self.now();
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let out = work(&tx, now)?;
        let event = Event {
            actor: by,
            action,
            project,
            target,
            outcome: "ok",
        };
        journal::append_in(&tx, now, &event)?;
        tx.commit()?;
        Ok(out)
    }

    // ------------------------------------------------------------- people

    /// Create a local account. The person chooses a password with the invitation.
    pub fn add_user(&self, by: &str, login: &str, name: &str, server_admin: bool) -> Result<Invitation> {
        let login = normalized_login(login)?;
        let action = if server_admin {
            "account.create-admin"
        } else {
            "account.create"
        };
        self.change(by, action, "", &login, |tx, now| {
            if user_by_login(tx, &login)?.is_some() {
                return Err(Refused("this login is taken").into());
            }
            tx.execute(
                "INSERT INTO users(login, name, server_admin, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![login, clean_name(name, &login), server_admin, now],
            )?;
            new_invitation(tx, tx.last_insert_rowid(), &login, now)
        })
    }

    /// A new invitation: for a lost password, or when the first one expired. The
    /// current password works until the invitation is used.
    pub fn invite(&self, by: &str, login: &str) -> Result<Invitation> {
        let (_, user) = known_user(&self.conn(), login)?;
        self.change(by, "account.invite", "", &user.login, |tx, now| {
            let (id, user) = known_user(tx, login)?;
            if user.external {
                return Err(Refused("this account signs in through the identity provider").into());
            }
            new_invitation(tx, id, &user.login, now)
        })
    }

    /// Choose a password with an invitation, and sign in. It works once, and ends
    /// the sessions opened with the former password.
    pub fn accept_invitation(&self, invitation: &str, new_password: &str) -> Result<Session> {
        password::check(new_password)?;
        let gone = || Refused("this invitation is no longer valid: ask for a new one");
        let digest = secret::digest(invitation);
        let find = |conn: &Connection, now: i64| -> Result<(i64, User)> {
            conn.query_row(
                &format!(
                    "SELECT {USER_COLUMNS} FROM invites i JOIN users u ON u.id = i.user_id
                     WHERE i.hash = ?1 AND i.expires_at > ?2 AND u.active = 1"
                ),
                params![digest, now],
                user_row,
            )
            .optional()?
            .ok_or_else(|| gone().into())
        };
        // Looked up first: a stranger does not make the server hash passwords.
        let (_, user) = find(&self.conn(), self.now())?;
        let hash = self.slow(|| password::hash(new_password))?;
        let session = self.change(&user.login, "account.password", "", &user.login, |tx, now| {
            let (id, mut user) = find(tx, now)?;
            tx.execute("DELETE FROM invites WHERE user_id = ?1", [id])?;
            tx.execute("DELETE FROM sessions WHERE user_id = ?1", [id])?;
            tx.execute("UPDATE users SET password = ?2 WHERE id = ?1", params![id, hash])?;
            user.invited = false;
            open_session(tx, id, user, &[], now)
        })?;
        self.forget_failures(&session.user.login);
        Ok(session)
    }

    /// Change one's own password. Every other session of the account ends.
    pub fn change_password(&self, who: &Identity, current: &str, new_password: &str) -> Result<Session> {
        password::check(new_password)?;
        let checked = self.check_password(who.login(), current)?;
        let hash = self.slow(|| password::hash(new_password))?;
        self.change(who.login(), "account.password", "", who.login(), |tx, now| {
            let (id, user) = known_user(tx, who.login())?;
            still_current(tx, id, &checked)?;
            tx.execute("DELETE FROM sessions WHERE user_id = ?1", [id])?;
            tx.execute("UPDATE users SET password = ?2 WHERE id = ?1", params![id, hash])?;
            open_session(tx, id, user, &[], now)
        })
    }

    /// Block an account, or let it in again. Blocking ends its sessions and keeps
    /// its name in the journal: an account is never deleted, nor its login reused.
    pub fn set_active(&self, by: &str, login: &str, active: bool) -> Result<()> {
        let (_, user) = known_user(&self.conn(), login)?;
        let action = if active {
            "account.enable"
        } else {
            "account.disable"
        };
        self.change(by, action, "", &user.login, |tx, _| {
            let (id, _) = known_user(tx, login)?;
            tx.execute("UPDATE users SET active = ?2 WHERE id = ?1", params![id, active])?;
            if !active {
                for table in ["sessions", "tokens", "invites"] {
                    tx.execute(&format!("DELETE FROM {table} WHERE user_id = ?1"), [id])?;
                }
                keep_an_admin(tx)?;
            }
            Ok(())
        })
    }

    pub fn set_server_admin(&self, by: &str, login: &str, server_admin: bool) -> Result<()> {
        let (_, user) = known_user(&self.conn(), login)?;
        let action = if server_admin {
            "account.make-admin"
        } else {
            "account.remove-admin"
        };
        self.change(by, action, "", &user.login, |tx, _| {
            let (id, _) = known_user(tx, login)?;
            tx.execute(
                "UPDATE users SET server_admin = ?2 WHERE id = ?1",
                params![id, server_admin],
            )?;
            if !server_admin {
                keep_an_admin(tx)?;
            }
            Ok(())
        })
    }

    pub fn users(&self) -> Result<Vec<User>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(&format!("SELECT {USER_COLUMNS} FROM users u ORDER BY u.login"))?;
        let rows = stmt.query_map([], |r| Ok(user_row(r)?.1))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    // ------------------------------------------------------------ sign-in

    /// Sign in with a local password.
    pub fn sign_in(&self, login: &str, given: &str) -> Result<Session> {
        let login = login.trim().to_ascii_lowercase();
        let checked = self.check_password(&login, given)?;
        self.change(&login, "sign-in", "", "", |tx, now| {
            let (id, user) = known_user(tx, &login)?;
            still_current(tx, id, &checked)?;
            open_session(tx, id, user, &[], now)
        })
    }

    /// The answer is the same for an unknown login, a blocked account and a wrong
    /// password, and takes the same time. An unknown login has to wait after
    /// failures like the others. Returns the stored hash that was checked.
    fn check_password(&self, login: &str, given: &str) -> Result<String> {
        let stored: Option<String> = self
            .conn()
            .query_row(
                "SELECT password FROM users WHERE login = ?1 AND active = 1",
                [login],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        let refused = Event {
            // Not an unknown login: people type their password there by mistake.
            actor: if stored.is_some() { login } else { "?" },
            action: "sign-in",
            outcome: "refused",
            ..Default::default()
        };
        // Counted before the check: requests sent together do not each get one.
        if !self.count_attempt(login) {
            self.record_cheap_refusal(&refused)?;
            return Err(Refused("too many attempts: wait a few minutes, then try again").into());
        }
        if let Some(stored) = stored {
            if self.slow(|| password::verify(given, &stored))? {
                self.forget_failures(login);
                return Ok(stored);
            }
        } else {
            self.slow(|| password::waste(given));
        }
        self.record(&refused)?;
        Err(WRONG.into())
    }

    /// `false` when this login has to wait.
    fn count_attempt(&self, login: &str) -> bool {
        let now = self.now();
        let mut failures = self.failures.lock().unwrap_or_else(|e| e.into_inner());
        if failures.len() >= MAX_FAILURES {
            failures.retain(|_, f| f.wait_until > now);
        }
        let entry = failures.entry(secret::digest(login)).or_default();
        if entry.wait_until > now {
            return false;
        }
        entry.count = entry.count.saturating_add(1);
        if let Some(extra) = entry.count.checked_sub(FREE_FAILURES) {
            let wait = (30 * SECOND).saturating_mul(1i64 << extra.min(10));
            entry.wait_until = now.saturating_add(wait.min(MAX_WAIT));
        }
        true
    }

    fn forget_failures(&self, login: &str) {
        self.failures
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&secret::digest(login));
    }

    fn slow<T>(&self, work: impl FnOnce() -> T) -> T {
        struct Slot<'a>(&'a (Mutex<usize>, Condvar));
        impl Drop for Slot<'_> {
            fn drop(&mut self) {
                let mut busy = self.0 .0.lock().unwrap_or_else(|e| e.into_inner());
                *busy = busy.saturating_sub(1);
                self.0 .1.notify_one();
            }
        }
        let mut busy = self.checks.0.lock().unwrap_or_else(|e| e.into_inner());
        while *busy >= PARALLEL_CHECKS {
            busy = self.checks.1.wait(busy).unwrap_or_else(|e| e.into_inner());
        }
        *busy = busy.saturating_add(1);
        drop(busy);
        let _slot = Slot(&self.checks);
        work()
    }

    /// Sign in someone the identity provider vouches for. `issuer` and `subject`
    /// identify the person; the login is only a name, so it never opens an
    /// account that belongs to somebody else.
    pub fn sign_in_external(
        &self,
        issuer: &str,
        subject: &str,
        login: &str,
        name: &str,
        groups: &[String],
    ) -> Result<Session> {
        let known: Option<String> = self
            .conn()
            .query_row(
                "SELECT login FROM users WHERE issuer = ?1 AND subject = ?2",
                [issuer, subject],
                |r| r.get(0),
            )
            .optional()?;
        let login = match known {
            Some(login) => login,
            None => {
                let login = normalized_login(login)?;
                self.change(&login, "account.create", "", &login, |tx, now| {
                    if user_by_login(tx, &login)?.is_some() {
                        return Err(Refused(
                            "another account already uses your login: ask the server administrator",
                        )
                        .into());
                    }
                    tx.execute(
                        "INSERT INTO users(login, name, issuer, subject, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![login, clean_name(name, &login), issuer, subject, now],
                    )?;
                    Ok(())
                })?;
                login
            }
        };
        self.change(&login, "sign-in", "", "identity provider", |tx, now| {
            let (id, mut user) = known_user(tx, &login)?;
            if !user.active {
                return Err(Refused("this account is blocked: ask the server administrator").into());
            }
            user.name = clean_name(name, &login);
            tx.execute("UPDATE users SET name = ?2 WHERE id = ?1", params![id, user.name])?;
            // A token acts with the groups of its owner, as last seen.
            tx.execute(
                "UPDATE tokens SET groups = ?2, groups_at = ?3 WHERE user_id = ?1",
                params![id, serde_json::to_string(groups)?, now],
            )?;
            open_session(tx, id, user, groups, now)
        })
    }

    /// Who holds this session, unless it ended.
    pub fn session(&self, value: &str) -> Result<Option<Identity>> {
        let found = self
            .conn()
            .query_row(
                &format!(
                    "SELECT {USER_COLUMNS}, s.groups FROM sessions s JOIN users u ON u.id = s.user_id
                     WHERE s.hash = ?1 AND s.expires_at > ?2 AND u.active = 1"
                ),
                params![secret::digest(value), self.now()],
                |r| Ok((user_row(r)?.1, r.get::<_, String>(7)?)),
            )
            .optional()?;
        let Some((user, groups)) = found else {
            return Ok(None);
        };
        Ok(Some(Identity {
            user,
            groups: serde_json::from_str(&groups)?,
            limit: None,
        }))
    }

    pub fn sign_out(&self, who: &Identity, value: &str) -> Result<()> {
        self.change(who.login(), "sign-out", "", "", |tx, now| {
            tx.execute("DELETE FROM sessions WHERE hash = ?1", [secret::digest(value)])?;
            tx.execute("DELETE FROM sessions WHERE expires_at <= ?1", [now])?;
            tx.execute("DELETE FROM tokens WHERE expires_at <= ?1", [now])?;
            Ok(())
        })
    }

    /// End every session of someone.
    pub fn end_sessions(&self, by: &str, login: &str) -> Result<()> {
        let (id, user) = known_user(&self.conn(), login)?;
        self.change(by, "account.end-sessions", "", &user.login, |tx, _| {
            tx.execute("DELETE FROM sessions WHERE user_id = ?1", [id])?;
            Ok(())
        })
    }

    // --------------------------------------------------------- API tokens

    /// Create a token for a script. The returned text is shown once.
    pub fn create_token(
        &self,
        who: &Identity,
        name: &str,
        project: &str,
        role: Role,
        days: u32,
    ) -> Result<String> {
        let name = clean_name(name, "");
        if name.is_empty() {
            return Err(Refused("give the token a name").into());
        }
        if days == 0 || days > MAX_TOKEN_DAYS {
            return Err(Refused("a token lasts from 1 to 366 days").into());
        }
        if self.role_in(who, project)?.is_none_or(|own| own < role) {
            return Err(Refused("a token cannot do more than you in this project").into());
        }
        let value = format!("{TOKEN_PREFIX}{}", secret::random()?);
        self.change(who.login(), "token.create", project, &name, |tx, now| {
            let (id, _) = known_user(tx, who.login())?;
            let life = i64::from(days).saturating_mul(24 * HOUR);
            tx.execute(
                "INSERT INTO tokens(hash, user_id, name, project, role, expires_at, groups, groups_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    secret::digest(&value),
                    id,
                    name,
                    project,
                    role.as_str(),
                    now.saturating_add(life),
                    serde_json::to_string(&who.groups)?,
                    now
                ],
            )?;
            Ok(())
        })?;
        Ok(value)
    }

    pub fn tokens(&self, who: &Identity) -> Result<Vec<ApiToken>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT t.id, t.name, t.project, t.role, t.expires_at FROM tokens t
             JOIN users u ON u.id = t.user_id WHERE u.login = ?1 AND t.expires_at > ?2 ORDER BY t.id",
        )?;
        let rows = stmt.query_map(params![who.login(), self.now()], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, String>(3)?, r.get(4)?))
        })?;
        rows.map(|row| {
            let (id, name, project, role, expires_at) = row?;
            Ok(ApiToken {
                id,
                name,
                project,
                role: role.parse()?,
                expires_at,
            })
        })
        .collect()
    }

    pub fn revoke_token(&self, who: &Identity, id: i64) -> Result<()> {
        self.change(who.login(), "token.revoke", "", &id.to_string(), |tx, _| {
            let gone = tx.execute(
                "DELETE FROM tokens WHERE id = ?1 AND user_id = (SELECT id FROM users WHERE login = ?2)",
                params![id, who.login()],
            )?;
            if gone == 0 {
                return Err(Refused("unknown token").into());
            }
            Ok(())
        })
    }

    pub fn token(&self, value: &str) -> Result<Option<Identity>> {
        if !value.starts_with(TOKEN_PREFIX) {
            return Ok(None);
        }
        let found = self
            .conn()
            .query_row(
                &format!(
                    "SELECT {USER_COLUMNS}, t.groups, t.project, t.role, t.groups_at FROM tokens t
                     JOIN users u ON u.id = t.user_id
                     WHERE t.hash = ?1 AND t.expires_at > ?2 AND u.active = 1"
                ),
                params![secret::digest(value), self.now()],
                |r| {
                    Ok((
                        user_row(r)?.1,
                        r.get::<_, String>(7)?,
                        r.get::<_, String>(8)?,
                        r.get::<_, String>(9)?,
                        r.get::<_, i64>(10)?,
                    ))
                },
            )
            .optional()?;
        let Some((user, groups, project, role, groups_at)) = found else {
            return Ok(None);
        };
        Ok(Some(Identity {
            user,
            groups: if self.now() < groups_at.saturating_add(TOKEN_GROUPS_LIFE) {
                serde_json::from_str(&groups)?
            } else {
                Vec::new()
            },
            limit: Some((project, role.parse()?)),
        }))
    }

    // -------------------------------------------------------------- roles

    /// Give a role in a project, change it, or take it back with `None`.
    pub fn set_role(
        &self,
        by: &str,
        kind: SubjectKind,
        subject: &str,
        project: &str,
        role: Option<Role>,
    ) -> Result<()> {
        let subject = match kind {
            SubjectKind::User => known_user(&self.conn(), subject)?.1.login,
            SubjectKind::Group => subject.trim().to_string(),
        };
        if subject.is_empty() {
            return Err(Refused("name the group").into());
        }
        let target = format!(
            "{} {subject}: {}",
            kind.as_str(),
            role.map_or("none", Role::as_str)
        );
        self.change(by, "role.set", project, &target, |tx, _| {
            match role {
                Some(role) => tx.execute(
                    "INSERT INTO grants(kind, subject, project, role) VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(kind, subject, project) DO UPDATE SET role = excluded.role",
                    params![kind.as_str(), subject, project, role.as_str()],
                )?,
                None => tx.execute(
                    "DELETE FROM grants WHERE kind = ?1 AND subject = ?2 AND project = ?3",
                    params![kind.as_str(), subject, project],
                )?,
            };
            Ok(())
        })
    }

    pub fn grants(&self, project: &str) -> Result<Vec<Grant>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT kind, subject, project, role FROM grants WHERE project = ?1 ORDER BY kind DESC, subject",
        )?;
        let rows = stmt.query_map([project], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;
        rows.map(|row| {
            let (kind, subject, project, role) = row?;
            Ok(Grant {
                kind: if kind == "group" {
                    SubjectKind::Group
                } else {
                    SubjectKind::User
                },
                subject,
                project,
                role: role.parse()?,
            })
        })
        .collect()
    }

    /// Forget the roles and the tokens of a deleted project: another one may take
    /// its name.
    pub fn forget_project(&self, by: &str, project: &str) -> Result<()> {
        self.change(by, "project.delete", project, "", |tx, _| {
            tx.execute("DELETE FROM grants WHERE project = ?1", [project])?;
            tx.execute("DELETE FROM tokens WHERE project = ?1", [project])?;
            Ok(())
        })
    }

    /// The role of someone in each of their projects: the highest of their own
    /// and of their groups.
    pub fn roles(&self, who: &Identity) -> Result<BTreeMap<String, Role>> {
        let conn = self.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT project, role FROM grants WHERE kind = 'user' AND subject = ?1
             UNION ALL
             SELECT project, role FROM grants
             WHERE kind = 'group' AND subject IN (SELECT value FROM json_each(?2))",
        )?;
        let rows = stmt.query_map(params![who.login(), serde_json::to_string(&who.groups)?], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        let mut roles = BTreeMap::new();
        for row in rows {
            let (project, role) = row?;
            let role: Role = role.parse()?;
            let role = match &who.limit {
                Some((only, _)) if *only != project => continue,
                Some((_, most)) => role.min(*most),
                None => role,
            };
            let best = roles.entry(project).or_insert(role);
            *best = role.max(*best);
        }
        Ok(roles)
    }

    pub fn role_in(&self, who: &Identity, project: &str) -> Result<Option<Role>> {
        Ok(self.roles(who)?.get(project).copied())
    }

    // ------------------------------------------------------------ journal

    pub fn record(&self, event: &Event) -> Result<()> {
        let now = self.now();
        journal::append(&mut self.conn(), now, event)
    }

    /// Record a refusal that a stranger can provoke at no cost. Past the limit of
    /// the minute, it is not written.
    pub fn record_cheap_refusal(&self, event: &Event) -> Result<()> {
        let minute = self.now().div_euclid(MINUTE);
        {
            let mut refusals = self.refusals.lock().unwrap_or_else(|e| e.into_inner());
            if refusals.0 != minute {
                *refusals = (minute, 0);
            }
            if refusals.1 >= REFUSALS_A_MINUTE {
                return Ok(());
            }
            refusals.1 = refusals.1.saturating_add(1);
        }
        self.record(event)
    }

    pub fn journal(&self, filter: &Filter) -> Result<Vec<Entry>> {
        journal::read(&self.conn(), filter)
    }

    pub fn verify_journal(&self) -> Result<Verification> {
        journal::verify(&self.conn())
    }
}

/// The file holds password hashes: nobody else on the machine reads it, even
/// when it was copied or restored with other permissions. SQLite gives the side
/// files that it creates the same ones.
fn create_private(path: &Path) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    match options.open(path) {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => close_to_others(path),
        other => other.map(drop),
    }
}

#[cfg(unix)]
fn close_to_others(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    for side in ["", "-wal", "-shm"] {
        let mut file = path.as_os_str().to_owned();
        file.push(side);
        let mode = match std::fs::metadata(&file) {
            Ok(found) => found.permissions().mode(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        if mode & 0o077 != 0 {
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode & 0o700))?;
        }
    }
    Ok(())
}

#[cfg(not(unix))]
fn close_to_others(_: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
