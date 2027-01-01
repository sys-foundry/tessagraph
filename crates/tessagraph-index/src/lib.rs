#![forbid(unsafe_code)]
// v0.1.2 — durcissement ANSSI : unwrap/expect/panic DENY en production ;
// indexing/casts are tolerated below for this file (SQLite plumbing)
// — do not repeat them here (clippy::duplicated_attributes is blocking).
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
// Accepted remaining debt (outside the 0.1.2 scope): silent arithmetic
// and SQLite identifier plumbing (u64/u32 casts bounded by construction,
// slices indexed by primary keys) — TryFrom/.get() rewrite in
// 0.2.0, exception scoped TO THIS FILE.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]
//! SQLite index over an Tessagraph item tree.
//!
//! Why this crate exists: at 10^6 artefacts you cannot `read_dir` + parse the
//! tree on every command (seconds of syscalls, gigabytes of parsed strings).
//! The tree stays the source of truth; the index is a *derived cache* that can
//! be deleted and rebuilt at any time.
//!
//! Design:
//! * sync is stat-based — a file is re-parsed only when size or mtime moved;
//! * the unchanged/changed/deleted sets are computed in SQL against a TEMP
//!   table, so memory stays flat at 10^6 rows (no 10^6-entry HashMap);
//! * validation is expressed as SQL, so `check` is O(index) not O(files);
//! * the index is never authoritative: `tessagraph check` (tree) and
//!   `tessagraph check --fast` (index) must return the same findings, and a test
//!   enforces that parity.

use anyhow::{Context, Result};

pub mod gov;
pub mod hist;
pub mod pg;
use rusqlite::{params, Connection, OptionalExtension};

/// SQLite connection hardening (ANSSI / SQLite "defensive mode").
///
/// The index holds derived data, but it reads user-provided files:
/// files: a booby-trapped schema (`CREATE VIEW` calling an internal function)
/// must not be able to run. `trusted_schema=OFF` neutralizes functions
/// declared in the schema; `cell_size_check` rejects corrupted cells
/// instead of propagating an invalid pointer.
fn harden(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "PRAGMA trusted_schema = OFF; PRAGMA foreign_keys = ON; PRAGMA cell_size_check = ON;",
    )?;
    Ok(())
}
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use tessagraph_core::config::Config;
use tessagraph_core::digest::sha384;
use tessagraph_core::model::{Kind, Status, WorkItem};
use tessagraph_core::validate::{Coverage, Finding, Severity};

pub struct Index {
    pub(crate) conn: Connection,
    root: PathBuf,
}

#[derive(Debug, Default)]
pub struct SyncStats {
    pub scanned: usize,
    pub parsed: usize,
    pub unchanged: usize,
    pub deleted: usize,
    pub elapsed_ms: u128,
}

#[derive(Debug, Clone)]
pub struct Query {
    /// v0.1.16 — direct access by identifier (SQL equality, O(log n)).
    pub id: Option<String>,

    pub kind: Option<String>,
    pub status: Option<String>,
    pub text: Option<String>,
    /// Restrict to the artefacts published in one document.
    pub doc: Option<String>,
    /// v0.1.8 — kinds routed by default to this document (same rule as
    /// (`Project::doc_items`): an item with an empty `doc` whose kind is
    /// listed stays visible in the "Current document" grid.
    pub doc_kinds: Vec<String>,
    pub sort: String,
    pub desc: bool,
    pub limit: usize,
    pub offset: usize,
}

impl Default for Query {
    fn default() -> Self {
        Self {
            id: None,
            kind: None,
            status: None,
            text: None,
            doc: None,
            doc_kinds: Vec::new(),
            sort: "id".into(),
            desc: false,
            limit: 200,
            offset: 0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Row {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub status: String,
    pub revision: u32,
    pub owner: String,
    pub doc: String,
    pub section: String,
    pub attrs: BTreeMap<String, String>,
    pub links: Vec<(String, String)>,
}

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS items(
  uid      INTEGER PRIMARY KEY,
  id       TEXT NOT NULL UNIQUE,
  kind     TEXT NOT NULL,
  title    TEXT NOT NULL,
  status   TEXT NOT NULL,
  revision INTEGER NOT NULL,
  owner    TEXT NOT NULL DEFAULT '',
  doc      TEXT NOT NULL DEFAULT '',
  section  TEXT NOT NULL DEFAULT '',
  path     TEXT NOT NULL UNIQUE,
  size     INTEGER NOT NULL,
  mtime    INTEGER NOT NULL,
  hash     TEXT NOT NULL,
  body     TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS items_kind   ON items(kind, status);
-- A page of a kind or of a status comes sorted, without reading the others.
CREATE INDEX IF NOT EXISTS items_kind_id   ON items(kind, id);
CREATE INDEX IF NOT EXISTS items_status_id ON items(status, id);
CREATE INDEX IF NOT EXISTS items_doc_nocase ON items(doc COLLATE NOCASE);
-- One uid per identifier, for ever: the history refers to it, so it survives
-- the item and never goes to another one.
CREATE TABLE IF NOT EXISTS item_ids(uid INTEGER PRIMARY KEY AUTOINCREMENT, id TEXT NOT NULL UNIQUE);
CREATE TABLE IF NOT EXISTS attrs(uid INTEGER NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL, PRIMARY KEY(uid, key)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS attrs_kv ON attrs(key, value);
CREATE TABLE IF NOT EXISTS links(uid INTEGER NOT NULL, rel TEXT NOT NULL, dst TEXT NOT NULL, PRIMARY KEY(uid, rel, dst)) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS links_dst ON links(dst);
CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);

CREATE TABLE IF NOT EXISTS revisions(
  uid INTEGER NOT NULL, revision INTEGER NOT NULL, at TEXT NOT NULL,
  actor TEXT NOT NULL, body TEXT NOT NULL, hash TEXT NOT NULL,
  PRIMARY KEY(uid, revision)
);
CREATE TABLE IF NOT EXISTS fieldhist(
  uid INTEGER NOT NULL, revision INTEGER NOT NULL, at TEXT NOT NULL,
  actor TEXT NOT NULL, field TEXT NOT NULL, old TEXT NOT NULL, new TEXT NOT NULL,
  label TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS fieldhist_uid ON fieldhist(uid, revision);

CREATE TABLE IF NOT EXISTS docrev(
  doc_id TEXT NOT NULL, revision INTEGER NOT NULL, at TEXT NOT NULL,
  actor TEXT NOT NULL, yaml TEXT NOT NULL, hash TEXT NOT NULL,
  PRIMARY KEY(doc_id, revision)
);
CREATE TABLE IF NOT EXISTS colrev(
  uid INTEGER PRIMARY KEY AUTOINCREMENT, col_id TEXT NOT NULL, at TEXT NOT NULL,
  actor TEXT NOT NULL, yaml TEXT NOT NULL, hash TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS comments(
  uid INTEGER PRIMARY KEY AUTOINCREMENT, item_id TEXT NOT NULL,
  parent_uid INTEGER, author TEXT NOT NULL, body TEXT NOT NULL,
  created_at TEXT NOT NULL, resolved INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS comments_item ON comments(item_id);

CREATE TABLE IF NOT EXISTS approvals(
  uid INTEGER PRIMARY KEY AUTOINCREMENT, item_id TEXT NOT NULL, actor TEXT NOT NULL,
  meaning TEXT NOT NULL, revision INTEGER NOT NULL, at TEXT NOT NULL,
  -- Content the decision is about, `r4@sha384-…`. NULL before 0.2.0.
  content TEXT,
  UNIQUE(item_id, actor, revision, meaning)
);

CREATE TABLE IF NOT EXISTS audit(
  uid INTEGER PRIMARY KEY AUTOINCREMENT, at TEXT NOT NULL DEFAULT '', actor TEXT NOT NULL,
  action TEXT NOT NULL, item_id TEXT NOT NULL DEFAULT '', detail TEXT NOT NULL DEFAULT ''
);

CREATE TABLE IF NOT EXISTS writers(
  target TEXT PRIMARY KEY, actor TEXT NOT NULL
) WITHOUT ROWID;
"#;

/// Column that the decisions of version 0.1.0 do not have.
fn add_approval_content(conn: &Connection) -> Result<()> {
    let there = || conn.prepare("SELECT content FROM approvals LIMIT 0").is_ok();
    if there() {
        return Ok(());
    }
    match conn.execute_batch("ALTER TABLE approvals ADD COLUMN content TEXT") {
        // Another program opened the same index at the same time.
        Err(_) if there() => Ok(()),
        other => Ok(other?),
    }
}

impl Index {
    pub fn open(path: &Path, root: &Path) -> Result<Index> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path).with_context(|| format!("cannot open index {}", path.display()))?;
        Index::tune(&conn)?;
        Ok(Index {
            conn,
            root: root.to_path_buf(),
        })
    }

    pub fn open_memory(root: &Path) -> Result<Index> {
        let conn = Connection::open_in_memory()?;
        Index::tune(&conn)?;
        Ok(Index {
            conn,
            root: root.to_path_buf(),
        })
    }

    fn tune(conn: &Connection) -> Result<()> {
        conn.execute_batch(
            "PRAGMA busy_timeout = 5000;
             PRAGMA synchronous = NORMAL;
             PRAGMA temp_store = MEMORY;
             PRAGMA cache_size = -64000;
             PRAGMA mmap_size = 268435456;",
        )?;
        harden(conn)?;
        conn.execute_batch(SCHEMA)?;
        add_approval_content(conn)?;
        // Index written before `item_ids` existed: keep its uids, and reserve
        // those that only the history still knows.
        conn.execute_batch(
            "INSERT INTO item_ids(uid, id)
               SELECT uid, id FROM items WHERE NOT EXISTS (SELECT 1 FROM item_ids);
             INSERT OR IGNORE INTO item_ids(uid, id)
               SELECT DISTINCT uid, '#' || uid FROM revisions
               WHERE uid NOT IN (SELECT uid FROM item_ids);",
        )?;
        Ok(())
    }

    pub const DEFAULT_PATH: &'static str = ".tessagraph/index.sqlite";

    /// Parse every source file again. Comments, approvals, the audit trail and
    /// the revision history live in the same database and exist nowhere else:
    /// they are kept, along with the item uids they refer to.
    pub fn rebuild(&mut self) -> Result<SyncStats> {
        self.conn.execute_batch(
            "UPDATE items SET size = -1, mtime = -1;
             DELETE FROM meta WHERE key = 'tables';",
        )?;
        self.sync()
    }

    /// Incremental synchronisation. Stat every file, parse only what moved.
    pub fn sync(&mut self) -> Result<SyncStats> {
        let started = Instant::now();
        let mut stats = SyncStats::default();
        let items_dir = self.root.join("items");

        // Tabular items (`tables/*.csv|toml`) are the same citizens as the `.md`
        // files. Their tables are parsed again only when one of them moved. An
        // invalid table stops the sync before the index changes: its rows must
        // not disappear in silence.
        let stamp = tables_stamp(&self.root);
        let known: Option<String> = self
            .conn
            .query_row("SELECT value FROM meta WHERE key = 'tables'", [], |r| r.get(0))
            .optional()?;
        let table_items = if known.as_deref() == Some(stamp.as_str()) {
            None
        } else {
            Some(tessagraph_core::tables::load_items(&self.root)?)
        };

        let tx = self.conn.transaction()?;
        tx.execute_batch("CREATE TEMP TABLE IF NOT EXISTS cur(path TEXT PRIMARY KEY, size INTEGER, mtime INTEGER) WITHOUT ROWID; DELETE FROM cur;")?;

        // Pass 1: stat the tree (cheap syscalls, no parsing).
        {
            let mut ins = tx.prepare("INSERT OR REPLACE INTO cur(path, size, mtime) VALUES (?1, ?2, ?3)")?;
            for entry in walkdir::WalkDir::new(&items_dir)
                .follow_links(false)
                .into_iter()
                .filter_map(|e| e.ok())
            {
                if !entry.file_type().is_file() {
                    continue;
                }
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("md") {
                    continue;
                }
                let meta = match entry.metadata() {
                    Ok(m) => m,
                    Err(_) => continue,
                };
                let mtime = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos() as i64 / 1000)
                    .unwrap_or(0);
                ins.execute(params![path.to_string_lossy(), meta.len() as i64, mtime])?;
                stats.scanned += 1;
            }
        }
        // Tabular rows are announced under a path of their own (`tables#<id>`).
        stats.scanned += match &table_items {
            Some(items) => {
                let mut ins = tx.prepare("INSERT OR REPLACE INTO cur(path, size, mtime) VALUES (?1, 0, 0)")?;
                for it in items {
                    ins.execute(params![table_path(&it.id)])?;
                }
                items.len()
            }
            None => tx.execute(
                "INSERT INTO cur(path, size, mtime) SELECT path, size, mtime FROM items WHERE path LIKE 'tables#%'",
                [],
            )?,
        };

        // Pass 2: what actually changed.
        let mut changed: Vec<(String, i64, i64)> = Vec::new();
        {
            let mut stmt = tx.prepare(
                "SELECT cur.path, cur.size, cur.mtime FROM cur
                 LEFT JOIN items ON items.path = cur.path
                 WHERE cur.path NOT LIKE 'tables#%'
                   AND (items.uid IS NULL OR items.size <> cur.size OR items.mtime <> cur.mtime)",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
            })?;
            for row in rows {
                changed.push(row?);
            }
        }
        for (path, size, mtime) in changed {
            // A file that cannot be read or parsed must not break the index, nor
            // leave its former content in it: the item leaves the index, and the
            // tree check reports the file.
            let Some((text, item)) = std::fs::read_to_string(&path)
                .ok()
                .and_then(|text| WorkItem::parse(&text).ok().map(|item| (text, item)))
            else {
                tx.execute("DELETE FROM cur WHERE path = ?1", params![path])?;
                continue;
            };
            upsert(&tx, &item, &path, size, mtime, &sha384(&text))?;
            stats.parsed += 1;
        }

        // Rows of the tables that moved: only those whose content differs are
        // written again.
        for it in table_items.iter().flatten() {
            let path = table_path(&it.id);
            let hash = sha384(&it.to_text()?);
            let same: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM items WHERE path = ?1 AND hash = ?2 AND size = 0)",
                params![path, hash],
                |r| r.get(0),
            )?;
            if !same {
                upsert(&tx, it, &path, 0, 0, &hash)?;
                stats.parsed += 1;
            }
        }
        stats.unchanged = stats.scanned.saturating_sub(stats.parsed);

        // Pass 3: files that disappeared.
        stats.deleted = tx.execute("DELETE FROM items WHERE path NOT IN (SELECT path FROM cur)", [])?;
        if stats.deleted > 0 {
            tx.execute_batch(
                "DELETE FROM attrs WHERE uid NOT IN (SELECT uid FROM items);
                 DELETE FROM links WHERE uid NOT IN (SELECT uid FROM items);",
            )?;
        }

        tx.execute(
            "INSERT INTO meta(key, value) VALUES('synced_at', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![tessagraph_core::baseline::today_iso()],
        )?;
        tx.execute(
            "INSERT INTO meta(key, value) VALUES('tables', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![stamp],
        )?;
        tx.commit()?;

        stats.elapsed_ms = started.elapsed().as_millis();
        Ok(stats)
    }

    pub fn count(&self) -> Result<usize> {
        let n: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM items", [], |r| r.get(0))?;
        Ok(n as usize)
    }

    pub fn query(&self, q: &Query) -> Result<Vec<Row>> {
        let sort = match q.sort.as_str() {
            "title" => "i.title",
            "status" => "i.status",
            "owner" => "i.owner",
            "kind" => "i.kind",
            "revision" => "i.revision",
            // A document is a small part of the project: its rows are found first,
            // then sorted. Walking through every id in order would read them all.
            _ if q.doc.is_some() => "+i.id",
            _ => "i.id",
        };
        let dir = if q.desc { "DESC" } else { "ASC" };
        let mut sql = String::from(
            "SELECT i.uid, i.id, i.kind, i.title, i.status, i.revision, i.owner, i.doc, i.section
             FROM items i",
        );
        sql.push_str(&filters(q));
        sql.push_str(&format!(
            " ORDER BY {sort} {dir} LIMIT {} OFFSET {}",
            q.limit, q.offset
        ));

        let mut stmt = self.conn.prepare(&sql)?;
        let mut rows = Vec::new();
        let iter = stmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                Row {
                    id: r.get(1)?,
                    kind: r.get(2)?,
                    title: r.get(3)?,
                    status: r.get(4)?,
                    revision: r.get::<_, i64>(5)? as u32,
                    owner: r.get(6)?,
                    doc: r.get(7)?,
                    section: r.get(8)?,
                    attrs: BTreeMap::new(),
                    links: Vec::new(),
                },
            ))
        })?;
        for row in iter {
            rows.push(row?);
        }

        // Attributes and links for the page only (bounded by limit).
        let mut attrs_stmt = self
            .conn
            .prepare("SELECT key, value FROM attrs WHERE uid = ?1 ORDER BY key")?;
        let mut links_stmt = self
            .conn
            .prepare("SELECT rel, dst FROM links WHERE uid = ?1 ORDER BY rel, dst")?;
        for (uid_ref, row) in rows.iter_mut() {
            let uid = *uid_ref;
            let pairs = attrs_stmt.query_map(params![uid], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            for pair in pairs {
                let (k, v) = pair?;
                row.attrs.insert(k, v);
            }
            let ls = links_stmt.query_map(params![uid], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            for l in ls {
                row.links.push(l?);
            }
        }
        Ok(rows.into_iter().map(|(_, r)| r).collect())
    }

    /// How many items match the filters of a query, whatever its page.
    pub fn total(&self, q: &Query) -> Result<usize> {
        let sql = format!("SELECT COUNT(*) FROM items i{}", filters(q));
        let n: i64 = self.conn.query_row(&sql, [], |r| r.get(0))?;
        Ok(n as usize)
    }

    /// Attribute/value pairs grouped for the table view's dynamic columns.
    pub fn attr_keys(&self) -> Result<Vec<(String, String, usize)>> {
        let mut stmt = self.conn.prepare(
            "SELECT i.kind, a.key, COUNT(*) FROM attrs a JOIN items i ON i.uid = a.uid
             GROUP BY i.kind, a.key ORDER BY i.kind, a.key",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)? as usize,
            ))
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    /// The bulk rules expressed in SQL, for corpora too large to load: links,
    /// required attributes, owners and verification, with the vocabulary of
    /// `config.links`. `tessagraph_core::validate` stays the reference: it also
    /// applies the project's metamodel.
    pub fn check(&self, cfg: &Config) -> Result<Vec<Finding>> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute_batch(
            "CREATE TEMP TABLE IF NOT EXISTS rels(rel TEXT PRIMARY KEY, from_kind TEXT, to_kind TEXT);
             DELETE FROM rels;
             CREATE TEMP TABLE IF NOT EXISTS req(kind TEXT, key TEXT);
             DELETE FROM req;",
        )?;
        {
            let mut ins = tx.prepare("INSERT OR REPLACE INTO rels VALUES (?1, ?2, ?3)")?;
            for (rel, rule) in &cfg.links {
                ins.execute(params![rel, rule.from.as_str(), rule.to.as_str()])?;
            }
            let mut ins = tx.prepare("INSERT INTO req VALUES (?1, ?2)")?;
            for (kind, keys) in &cfg.required_attrs {
                for key in keys {
                    ins.execute(params![kind, key])?;
                }
            }
        }

        let mut findings: Vec<Finding> = Vec::new();
        let mut push = |code: &'static str, sev: Severity, item: &str, msg: String| {
            findings.push(Finding {
                code,
                severity: sev,
                item: item.to_string(),
                message: msg,
            })
        };

        // E-L001 unknown relation
        {
            let mut stmt = tx.prepare(
                "SELECT i.id, l.rel FROM links l JOIN items i ON i.uid = l.uid
                 LEFT JOIN rels r ON r.rel = l.rel WHERE r.rel IS NULL",
            )?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for row in rows {
                let (id, rel) = row?;
                push(
                    "E-L001",
                    Severity::Error,
                    &id,
                    format!("unknown relation `{rel}` (not declared in config.links)"),
                );
            }
        }
        // E-L002 wrong source kind
        {
            let mut stmt = tx.prepare(
                "SELECT i.id, l.rel, r.from_kind FROM links l JOIN items i ON i.uid = l.uid
                 JOIN rels r ON r.rel = l.rel WHERE i.kind <> r.from_kind",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?;
            for row in rows {
                let (id, rel, from) = row?;
                push(
                    "E-L002",
                    Severity::Error,
                    &id,
                    format!("relation `{rel}` starts from a {from} but this item is a different kind"),
                );
            }
        }
        // E-L003 dangling
        {
            let mut stmt = tx.prepare(
                "SELECT i.id, l.rel, l.dst FROM links l JOIN items i ON i.uid = l.uid
                 LEFT JOIN items t ON t.id = l.dst WHERE t.uid IS NULL",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })?;
            for row in rows {
                let (id, rel, dst) = row?;
                push(
                    "E-L003",
                    Severity::Error,
                    &id,
                    format!("dangling link `{rel}` -> `{dst}` (target does not exist)"),
                );
            }
        }
        // E-L004 target kind mismatch
        {
            let mut stmt = tx.prepare(
                "SELECT i.id, l.rel, l.dst, r.to_kind, t.kind FROM links l
                 JOIN items i ON i.uid = l.uid JOIN rels r ON r.rel = l.rel
                 JOIN items t ON t.id = l.dst WHERE t.kind <> r.to_kind",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })?;
            for row in rows {
                let (id, rel, dst, expected, actual) = row?;
                push(
                    "E-L004",
                    Severity::Error,
                    &id,
                    format!("`{rel}` -> `{dst}` expects a {expected} but the target is a {actual}"),
                );
            }
        }
        // E-L005 active -> obsolete
        {
            let mut stmt = tx.prepare(
                "SELECT i.id, l.dst FROM links l JOIN items i ON i.uid = l.uid
                 JOIN items t ON t.id = l.dst
                 WHERE t.status = 'obsolete' AND i.status <> 'obsolete'",
            )?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for row in rows {
                let (id, dst) = row?;
                push(
                    "E-L005",
                    Severity::Error,
                    &id,
                    format!("active item references obsolete `{dst}` — re-trace or drop the link"),
                );
            }
        }
        // E-A001 required attribute missing
        {
            let mut stmt = tx.prepare(
                "SELECT DISTINCT i.id, q.key FROM items i JOIN req q ON q.kind = i.kind
                 WHERE NOT EXISTS (SELECT 1 FROM attrs a WHERE a.uid = i.uid AND a.key = q.key AND TRIM(a.value) <> '')",
            )?;
            let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
            for row in rows {
                let (id, key) = row?;
                push(
                    "E-A001",
                    Severity::Error,
                    &id,
                    format!("missing required attribute `{key}`"),
                );
            }
        }
        // W-O001 frozen without owner
        {
            let mut stmt = tx.prepare(
                "SELECT id FROM items WHERE TRIM(owner) = '' AND status IN ('approved','implemented','verified')",
            )?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            for row in rows {
                let id = row?;
                push(
                    "W-O001",
                    Severity::Warning,
                    &id,
                    "frozen item has no owner".to_string(),
                );
            }
        }
        // E-R001 / W-R002 — must requirements and their verification
        {
            let sql = format!(
                "SELECT i.id, {} AS n_tests, {} AS n_verified
                 FROM items i
                 WHERE i.kind = 'requirement' AND i.status IN ('approved','implemented','verified')
                   AND EXISTS (SELECT 1 FROM attrs a WHERE a.uid = i.uid AND a.key = 'priority' AND a.value = 'must')",
                count_tests(cfg, ""),
                count_tests(cfg, "AND t.status = 'verified'"),
            );
            let mut stmt = tx.prepare(&sql)?;
            let rows = stmt.query_map([], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))
            })?;
            for row in rows {
                let (id, tests, verified) = row?;
                if tests == 0 {
                    push(
                        "E-R001",
                        Severity::Error,
                        &id,
                        "`must` requirement has no test case tracing to it".to_string(),
                    );
                } else if verified == 0 {
                    push(
                        "W-R002",
                        Severity::Warning,
                        &id,
                        "`must` requirement covered but not yet verified".to_string(),
                    );
                }
            }
        }
        tx.rollback()?;

        findings.sort_by(|a, b| {
            (a.severity == Severity::Warning)
                .cmp(&(b.severity == Severity::Warning))
                .then(a.item.cmp(&b.item))
                .then(a.code.cmp(b.code))
        });
        Ok(findings)
    }

    pub fn coverage(&self, cfg: &Config) -> Result<Coverage> {
        let sql = format!(
            "SELECT COUNT(*),
               SUM(CASE WHEN n_tests > 0 THEN 1 ELSE 0 END),
               SUM(CASE WHEN n_verified > 0 THEN 1 ELSE 0 END)
             FROM (
               SELECT i.uid, {} AS n_tests, {} AS n_verified
               FROM items i
               WHERE i.kind='requirement' AND i.status <> 'obsolete'
                 AND EXISTS (SELECT 1 FROM attrs a WHERE a.uid=i.uid AND a.key='priority' AND a.value='must')
             )",
            count_tests(cfg, ""),
            count_tests(cfg, "AND t.status = 'verified'"),
        );
        let (total, covered, verified): (i64, i64, i64) = self.conn.query_row(&sql, [], |r| {
            Ok((
                r.get(0)?,
                r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                r.get::<_, Option<i64>>(2)?.unwrap_or(0),
            ))
        })?;
        Ok(Coverage {
            total: total as usize,
            covered: covered as usize,
            verified: verified as usize,
        })
    }

    pub fn kind_counts(&self) -> Result<BTreeMap<String, usize>> {
        let mut stmt = self
            .conn
            .prepare("SELECT kind, COUNT(*) FROM items GROUP BY kind")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        let mut map = BTreeMap::new();
        for row in rows {
            let (k, n) = row?;
            map.insert(k, n as usize);
        }
        Ok(map)
    }

    pub fn status_histogram(&self) -> Result<BTreeMap<String, usize>> {
        let mut map: BTreeMap<String, usize> = BTreeMap::new();
        for s in Status::all() {
            map.insert(s.to_string(), 0);
        }
        let mut stmt = self
            .conn
            .prepare("SELECT status, COUNT(*) FROM items GROUP BY status")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        for row in rows {
            let (status, n) = row?;
            map.insert(status, n as usize);
        }
        Ok(map)
    }

    /// Refresh one item after an in-place edit (pointer for the server).
    pub fn reindex_path(&mut self, path: &Path) -> Result<()> {
        self.follow(&[path.to_path_buf()], &[])
    }

    /// Bring the index up to date when the files that moved are known: those
    /// that were written, and the items that are gone. `sync` finds them by
    /// itself, but it looks at every file. Nothing changes if one of them
    /// cannot be read.
    pub fn follow(&mut self, written: &[PathBuf], removed: &[String]) -> Result<()> {
        let tx = self.conn.transaction()?;
        for id in removed {
            tx.execute(
                "DELETE FROM attrs WHERE uid = (SELECT uid FROM items WHERE id = ?1)",
                params![id],
            )?;
            tx.execute(
                "DELETE FROM links WHERE uid = (SELECT uid FROM items WHERE id = ?1)",
                params![id],
            )?;
            tx.execute("DELETE FROM items WHERE id = ?1", params![id])?;
        }
        for path in written {
            let meta = std::fs::metadata(path)?;
            let text = std::fs::read_to_string(path)?;
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos() as i64 / 1000)
                .unwrap_or(0);
            upsert(
                &tx,
                &WorkItem::parse(&text)?,
                &path.to_string_lossy(),
                meta.len() as i64,
                mtime,
                &sha384(&text),
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Read-only SQL escape hatch for analysts (`tessagraph query --sql`).
    pub fn raw(&self, sql: &str) -> Result<(Vec<String>, Vec<Vec<String>>)> {
        let mut stmt = self.conn.prepare(sql)?;
        if !stmt.readonly() {
            anyhow::bail!("only read-only SQL is accepted");
        }
        let cols: Vec<String> = stmt.column_names().map(|s| s.to_string()).collect();
        let mut rows = stmt.query([])?;
        let mut out = Vec::new();
        while let Some(row) = rows.next()? {
            let mut line = Vec::with_capacity(cols.len());
            for i in 0..cols.len() {
                let v: rusqlite::types::Value = row.get(i)?;
                line.push(match v {
                    rusqlite::types::Value::Null => "—".to_string(),
                    rusqlite::types::Value::Integer(n) => n.to_string(),
                    rusqlite::types::Value::Real(f) => f.to_string(),
                    rusqlite::types::Value::Text(t) => t,
                    rusqlite::types::Value::Blob(_) => "<blob>".to_string(),
                });
            }
            out.push(line);
        }
        Ok((cols, out))
    }

    pub fn connection(&self) -> &Connection {
        &self.conn
    }
}

fn upsert(
    tx: &rusqlite::Transaction<'_>,
    item: &WorkItem,
    path: &str,
    size: i64,
    mtime: i64,
    hash: &str,
) -> Result<()> {
    // An id can move between files (shard change), so resolve by id first.
    let existing: Option<i64> = tx
        .query_row("SELECT uid FROM items WHERE id = ?1", params![item.id], |r| {
            r.get(0)
        })
        .ok();

    let uid = match existing {
        Some(uid) => {
            tx.execute(
                "UPDATE items SET kind=?2, title=?3, status=?4, revision=?5, owner=?6, doc=?7,
                    section=?8, path=?9, size=?10, mtime=?11, hash=?12, body=?13 WHERE uid=?1",
                params![
                    uid,
                    item.kind.as_str(),
                    item.title,
                    item.status.as_str(),
                    item.revision as i64,
                    item.owner,
                    item.doc,
                    item.section,
                    path,
                    size,
                    mtime,
                    hash,
                    item.body
                ],
            )?;
            uid
        }
        None => {
            tx.execute("INSERT OR IGNORE INTO item_ids(id) VALUES (?1)", params![item.id])?;
            let uid: i64 = tx.query_row("SELECT uid FROM item_ids WHERE id = ?1", params![item.id], |r| {
                r.get(0)
            })?;
            tx.execute(
                "INSERT INTO items(uid, id, kind, title, status, revision, owner, doc, section, path, size, mtime, hash, body)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
                params![
                    uid,
                    item.id,
                    item.kind.as_str(),
                    item.title,
                    item.status.as_str(),
                    item.revision as i64,
                    item.owner,
                    item.doc,
                    item.section,
                    path,
                    size,
                    mtime,
                    hash,
                    item.body
                ],
            )?;
            uid
        }
    };

    tx.execute("DELETE FROM attrs WHERE uid = ?1", params![uid])?;
    {
        let mut ins = tx.prepare("INSERT OR REPLACE INTO attrs(uid, key, value) VALUES (?1, ?2, ?3)")?;
        for (k, v) in &item.attrs {
            ins.execute(params![uid, k, v])?;
        }
    }
    tx.execute("DELETE FROM links WHERE uid = ?1", params![uid])?;
    {
        let mut ins = tx.prepare("INSERT OR IGNORE INTO links(uid, rel, dst) VALUES (?1, ?2, ?3)")?;
        for l in &item.links {
            ins.execute(params![uid, l.rel, l.to])?;
        }
    }
    Ok(())
}

/// `WHERE` clause of a query, empty without a filter.
fn filters(q: &Query) -> String {
    let mut where_parts: Vec<String> = Vec::new();
    if let Some(id) = &q.id {
        where_parts.push(format!("i.id = '{}'", esc(id)));
    }
    if let Some(kind) = &q.kind {
        where_parts.push(format!("i.kind = '{}'", esc(kind)));
    }
    if let Some(status) = &q.status {
        where_parts.push(format!("i.status = '{}'", esc(status)));
    }
    if let Some(doc) = &q.doc {
        // v0.1.8 — appartenance grille = appartenance document :
        // explicit `doc` OR (empty doc AND kind routed by default to the
        // document) — an item can no longer be visible in the Document
        // view and miss the grid (or the reverse).
        if q.doc_kinds.is_empty() {
            where_parts.push(format!("i.doc = '{}' COLLATE NOCASE", esc(doc)));
        } else {
            let kinds = q
                .doc_kinds
                .iter()
                .map(|k| format!("'{}'", esc(k)))
                .collect::<Vec<_>>()
                .join(", ");
            // Written so that `items_doc_nocase` finds the rows: SQLite reads the
            // whole table for an `OR` of the two cases.
            let doc = esc(doc);
            where_parts.push(format!("i.doc COLLATE NOCASE IN ('{doc}', '')"));
            where_parts.push(format!("(i.doc = '{doc}' COLLATE NOCASE OR i.kind IN ({kinds}))"));
        }
    }
    if let Some(text) = &q.text {
        // LIKE keeps the semantics obvious; the index still avoids parsing
        // 10^6 files, which is where the cost really is.
        let needle = esc(&format!("%{}%", text));
        where_parts.push(format!(
            "(i.title LIKE '{needle}' OR i.body LIKE '{needle}' OR i.id LIKE '{needle}')"
        ));
    }
    if where_parts.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", where_parts.join(" AND "))
    }
}

/// Path under which a tabular row is indexed: it has no file of its own.
pub(crate) fn table_path(id: &str) -> String {
    format!("tables#{id}")
}

/// Fingerprint of the files of `tables/`: name, size and modification time.
fn tables_stamp(root: &Path) -> String {
    let mut seen: Vec<String> = walkdir::WalkDir::new(root.join("tables"))
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            // Through a link: the loader reads what it leads to.
            let meta = std::fs::metadata(e.path()).ok().filter(|m| m.is_file())?;
            let age = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
            Some(format!(
                "{}|{}|{}",
                e.path().display(),
                meta.len(),
                age.as_nanos()
            ))
        })
        .collect();
    seen.sort();
    sha384(&seen.join("\n"))
}

fn esc(s: &str) -> String {
    s.replace('\'', "''")
}

/// SQL that counts the tests linked to the requirement `i`, in both directions.
///
/// CROSS JOIN keeps this order in SQLite: from the links to the test, not through
/// every test of the project for each requirement.
fn count_tests(cfg: &Config, condition: &str) -> String {
    let fwd = sql_list(&cfg.rels_between(Kind::Requirement(), Kind::Testcase()));
    let bwd = sql_list(&cfg.rels_between(Kind::Testcase(), Kind::Requirement()));
    format!(
        "((SELECT COUNT(*) FROM links l CROSS JOIN items t ON t.id = l.dst
            WHERE l.uid = i.uid AND t.kind = 'testcase' AND l.rel IN ({fwd}) {condition}) +
          (SELECT COUNT(*) FROM links l CROSS JOIN items t ON t.uid = l.uid
            WHERE l.dst = i.id AND t.kind = 'testcase' AND l.rel IN ({bwd}) {condition}))"
    )
}

fn sql_list(items: &[&str]) -> String {
    if items.is_empty() {
        return "''".to_string();
    }
    items
        .iter()
        .map(|s| format!("'{}'", s.replace('\'', "''")))
        .collect::<Vec<_>>()
        .join(",")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tessagraph_core::config::default_config;

    fn temp_project(items: &[(&str, &str)]) -> (PathBuf, Config) {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!(
            "tessagraph-idx-{}-{}-{}",
            std::process::id(),
            n,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.subsec_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join(".tessagraph")).unwrap();
        std::fs::create_dir_all(root.join("items")).unwrap();
        let cfg = default_config("T", "TST");
        std::fs::write(
            root.join(".tessagraph/config.yaml"),
            tessagraph_core::yaml::to_string(&cfg).unwrap(),
        )
        .unwrap();
        for (id, text) in items {
            let mut f = std::fs::File::create(root.join("items").join(format!("{id}.md"))).unwrap();
            f.write_all(text.as_bytes()).unwrap();
        }
        (root, cfg)
    }

    fn md(id: &str, kind: &str, extra: &str) -> String {
        format!("---\nid: {id}\nkind: {kind}\ntitle: T {id}\n{extra}---\n\nBody of {id}\n")
    }

    fn ids(idx: &Index, q: &Query) -> Vec<String> {
        idx.query(q).unwrap().into_iter().map(|r| r.id).collect()
    }

    #[test]
    fn tables_are_indexed_once_and_an_invalid_one_changes_nothing() {
        let (root, _cfg) = temp_project(&[]);
        std::fs::remove_dir_all(root.join("items")).unwrap();
        std::fs::create_dir_all(root.join("tables")).unwrap();
        let csv = root.join("tables/reqs.csv");
        std::fs::write(
            &csv,
            "id,kind,title\nREQ-0001,requirement,A\nREQ-0002,requirement,B\n",
        )
        .unwrap();
        let mut idx = Index::open_memory(&root).unwrap();
        assert_eq!(idx.sync().unwrap().parsed, 2);
        let warm = idx.sync().unwrap();
        assert_eq!((warm.parsed, warm.unchanged, warm.deleted), (0, 2, 0));

        // Only the row that changed is written again.
        std::fs::write(
            &csv,
            "id,kind,title\nREQ-0001,requirement,A\nREQ-0002,requirement,Bis\n",
        )
        .unwrap();
        assert_eq!(idx.sync().unwrap().parsed, 1);
        assert_eq!(idx.rebuild().unwrap().parsed, 2);

        // Behind a link, the file that changes is the one it leads to.
        #[cfg(unix)]
        {
            let source = root.join("source.csv");
            let link = root.join("tables/linked.csv");
            std::fs::write(&source, "id,kind,title\nREQ-0003,requirement,C\n").unwrap();
            std::os::unix::fs::symlink(&source, &link).unwrap();
            assert_eq!(idx.sync().unwrap().parsed, 1);
            std::fs::write(&source, "id,kind,title\nREQ-0003,requirement,Changed\n").unwrap();
            assert_eq!(idx.sync().unwrap().parsed, 1);
            std::fs::remove_file(&link).unwrap();
            idx.sync().unwrap();
        }

        // An invalid table is an error, and the rows stay.
        std::fs::write(root.join("tables/bad.csv"), "id,kind,title\n,requirement,no id\n").unwrap();
        assert!(idx.sync().is_err());
        assert_eq!(idx.count().unwrap(), 2);

        // The last table goes away: so do its rows.
        std::fs::remove_dir_all(root.join("tables")).unwrap();
        assert_eq!(idx.sync().unwrap().deleted, 2);
        assert_eq!(idx.count().unwrap(), 0);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_file_that_became_invalid_leaves_the_index_with_its_history_kept() {
        let text = md("REQ-0001", "requirement", "");
        let (root, _cfg) = temp_project(&[("REQ-0001", &text)]);
        let file = root.join("items/REQ-0001.md");
        let mut idx = Index::open_memory(&root).unwrap();
        idx.sync().unwrap();
        let before = WorkItem::parse(&text).unwrap();
        let mut after = before.clone();
        after.revision = 2;
        after.body = "New body".into();
        idx.record_change(&before, &after, "ana").unwrap();
        assert_eq!(
            idx.body_at("REQ-0001", 1).unwrap().as_deref(),
            Some(before.body.as_str()),
            "the text replaced by the first change is kept"
        );

        std::fs::write(&file, "no front matter").unwrap();
        idx.sync().unwrap();
        assert_eq!(idx.count().unwrap(), 0);

        // Another item never inherits that history; the item finds it again.
        let other = root.join("items/REQ-0002.md");
        std::fs::write(&other, md("REQ-0002", "requirement", "")).unwrap();
        idx.sync().unwrap();
        assert!(idx.revisions("REQ-0002").unwrap().is_empty());
        std::fs::write(&file, &text).unwrap();
        idx.sync().unwrap();
        assert_eq!(idx.revisions("REQ-0001").unwrap().len(), 2);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn document_ids_match_whatever_their_case() {
        let a = md("REQ-0001", "requirement", "doc: srs\n");
        let (root, _cfg) = temp_project(&[("REQ-0001", &a)]);
        let mut idx = Index::open_memory(&root).unwrap();
        idx.sync().unwrap();
        for doc_kinds in [vec![], vec!["testcase".to_string()]] {
            let q = Query {
                doc: Some("SRS".into()),
                doc_kinds,
                ..Default::default()
            };
            assert_eq!(ids(&idx, &q), ["REQ-0001"]);
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn only_test_cases_cover_and_only_frozen_requirements_must_be_covered() {
        let must = "owner: x\nattrs:\n  priority: must\n";
        let link = "links:\n  - rel: verified_by\n    to: ARC-0001\n";
        let draft = md("REQ-0001", "requirement", &format!("status: draft\n{must}"));
        let frozen = md(
            "REQ-0002",
            "requirement",
            &format!("status: approved\n{must}{link}"),
        );
        let arc = md("ARC-0001", "architecture", "status: verified\nowner: x\n");
        let (root, cfg) = temp_project(&[("REQ-0001", &draft), ("REQ-0002", &frozen), ("ARC-0001", &arc)]);
        let mut idx = Index::open_memory(&root).unwrap();
        idx.sync().unwrap();
        let cov = idx.coverage(&cfg).unwrap();
        assert_eq!((cov.total, cov.covered, cov.verified), (2, 0, 0));
        let uncovered: Vec<String> = idx
            .check(&cfg)
            .unwrap()
            .into_iter()
            .filter(|f| f.code == "E-R001")
            .map(|f| f.item)
            .collect();
        assert_eq!(uncovered, ["REQ-0002"]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_reply_needs_its_parent_on_the_same_item() {
        let (root, _cfg) = temp_project(&[]);
        let idx = Index::open_memory(&root).unwrap();
        let uid = idx.add_comment("REQ-0001", "ana", "question", None).unwrap();
        assert!(idx.add_comment("REQ-0002", "ben", "reply", Some(uid)).is_err());
        assert!(idx
            .add_comment("REQ-0001", "ben", "reply", Some(uid + 9))
            .is_err());
        idx.add_comment("REQ-0001", "ben", "reply", Some(uid)).unwrap();
        assert_eq!(idx.threads("REQ-0001").unwrap()[0].replies.len(), 1);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn rebuild_keeps_the_governance_records() {
        let text = "---\nid: REQ-0001\nkind: requirement\ntitle: A\nstatus: draft\n---\n\nBody\n";
        let (root, _cfg) = temp_project(&[("REQ-0001", text)]);
        let mut idx = Index::open_memory(&root).unwrap();
        idx.sync().unwrap();
        idx.add_comment("REQ-0001", "ana", "check the unit", None)
            .unwrap();
        idx.approve("REQ-0001", "ben", "reviewed", &gov::seen(1)).unwrap();
        let audit = idx.audit_trail(100).unwrap().len();
        assert!(audit > 0);

        let stats = idx.rebuild().unwrap();
        assert_eq!(stats.parsed, 1, "every file is parsed again");
        assert_eq!(idx.threads("REQ-0001").unwrap().len(), 1);
        assert_eq!(idx.approvals_for("REQ-0001").unwrap().len(), 1);
        assert!(idx.audit_trail(100).unwrap().len() >= audit);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// With an index on the kind, SQLite can prefer to read all the tests for each
    /// requirement: on 100,000 objects, the coverage took 6 s instead of 0.03 s.
    #[test]
    fn the_tests_of_a_requirement_are_found_through_its_links() {
        let (root, cfg) = temp_project(&[]);
        let idx = Index::open_memory(&root).unwrap();
        for condition in ["", "AND t.status = 'verified'"] {
            let sql = format!(
                "EXPLAIN QUERY PLAN SELECT {} FROM items i",
                count_tests(&cfg, condition)
            );
            let mut stmt = idx.conn.prepare(&sql).unwrap();
            let plan: Vec<String> = stmt
                .query_map([], |r| r.get(3))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            let tables: Vec<&str> = plan
                .iter()
                .filter_map(|step| step.strip_prefix("SEARCH "))
                .filter_map(|step| step.split(' ').next())
                .collect();
            assert_eq!(tables, ["l", "t", "l", "t"], "{plan:#?}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn sync_then_check_matches_tree_check() {
        let req = "---\nid: REQ-0001\nkind: requirement\ntitle: A\nowner: x\nstatus: approved\nattrs:\n  priority: must\n  verification: test\nlinks:\n  - rel: verified_by\n    to: TC-0001\n---\n\nBody\n";
        let tc = "---\nid: TC-0001\nkind: testcase\ntitle: T\nstatus: verified\nowner: y\nattrs:\n  method: hil\n---\n\nBody\n";
        let (root, cfg) = temp_project(&[("REQ-0001", req), ("TC-0001", tc)]);
        let mut idx = Index::open_memory(&root).unwrap();
        let stats = idx.sync().unwrap();
        assert_eq!(stats.parsed, 2);
        assert_eq!(idx.count().unwrap(), 2);

        // warm sync parses nothing
        let stats2 = idx.sync().unwrap();
        assert_eq!(stats2.parsed, 0);
        assert_eq!(stats2.unchanged, 2);

        let from_index = idx.check(&cfg).unwrap();
        let from_tree =
            tessagraph_core::validate::check(&tessagraph_core::store::Project::load(&root).unwrap());
        assert_eq!(from_index.len(), from_tree.len());
        let cov = idx.coverage(&cfg).unwrap();
        assert_eq!(cov.total, 1);
        assert_eq!(cov.verified, 1);
    }

    #[test]
    fn detects_deletion() {
        let req = "---\nid: REQ-0001\nkind: requirement\ntitle: A\n---\n\nB\n";
        let (root, _cfg) = temp_project(&[("REQ-0001", req)]);
        let mut idx = Index::open_memory(&root).unwrap();
        idx.sync().unwrap();
        std::fs::remove_file(root.join("items/REQ-0001.md")).unwrap();
        let stats = idx.sync().unwrap();
        assert_eq!(stats.deleted, 1);
        assert_eq!(idx.count().unwrap(), 0);
    }

    #[test]
    fn full_text_search_finds_body() {
        let req = "---\nid: REQ-0001\nkind: requirement\ntitle: Braking\nowner: x\n---\n\nThe controller shall distribute brake force.\n";
        let (root, _cfg) = temp_project(&[("REQ-0001", req)]);
        let mut idx = Index::open_memory(&root).unwrap();
        idx.sync().unwrap();
        let q = Query {
            text: Some("distribute".into()),
            ..Default::default()
        };
        assert_eq!(idx.query(&q).unwrap().len(), 1);
        let q2 = Query {
            text: Some("banana".into()),
            ..Default::default()
        };
        assert!(idx.query(&q2).unwrap().is_empty());
    }

    /// v0.1.8 — the `doc` filter also sees items without an explicit `doc`
    /// whose kind is routed by default to the document (same rule as
    /// (`Project::doc_items`), and TC (another kind, empty doc) stays excluded.
    #[test]
    fn doc_filter_falls_back_to_kind_membership() {
        let req = "---\nid: REQ-0001\nkind: requirement\ntitle: A\nstatus: draft\n---\n\nB\n";
        let req2 = "---\nid: REQ-0002\nkind: requirement\ntitle: C\nstatus: draft\ndoc: SRS\n---\n\nB\n";
        let tc = "---\nid: TC-0001\nkind: testcase\ntitle: T\nstatus: draft\n---\n\nB\n";
        let (root, _cfg) = temp_project(&[("REQ-0001", req), ("REQ-0002", req2), ("TC-0001", tc)]);
        let mut idx = Index::open_memory(&root).unwrap();
        idx.sync().unwrap();
        let q = Query {
            doc: Some("SRS".into()),
            doc_kinds: vec!["requirement".into()],
            ..Default::default()
        };
        let ids: Vec<String> = idx.query(&q).unwrap().into_iter().map(|r| r.id).collect();
        assert!(
            ids.contains(&"REQ-0001".to_string()),
            "fallback kind attendu : {ids:?}"
        );
        assert!(ids.contains(&"REQ-0002".to_string()));
        assert!(!ids.contains(&"TC-0001".to_string()));
        // Without doc_kinds: historical behavior (explicit doc only).
        let q2 = Query {
            doc: Some("SRS".into()),
            ..Default::default()
        };
        let ids2: Vec<String> = idx.query(&q2).unwrap().into_iter().map(|r| r.id).collect();
        assert_eq!(ids2, vec!["REQ-0002".to_string()]);
    }

    /// `Query` filters: kind, status, sort, pagination and direct access by
    /// identifier; plus the aggregated counters (kinds, statuses).
    #[test]
    fn query_filtres_tri_pagination_et_id() {
        let req1 = "---\nid: REQ-0001\nkind: requirement\ntitle: Alpha\nstatus: draft\n---\n\nB\n";
        let req2 = "---\nid: REQ-0002\nkind: requirement\ntitle: Beta\nstatus: approved\n---\n\nB\n";
        let tc = "---\nid: TC-0001\nkind: testcase\ntitle: Gamma\nstatus: draft\n---\n\nB\n";
        let (root, _cfg) = temp_project(&[("REQ-0001", req1), ("REQ-0002", req2), ("TC-0001", tc)]);
        let mut idx = Index::open_memory(&root).unwrap();
        idx.sync().unwrap();

        // filtre kind seul
        let q = Query {
            kind: Some("requirement".into()),
            ..Default::default()
        };
        assert_eq!(idx.query(&q).unwrap().len(), 2);
        // combined kind + status filter
        let q = Query {
            kind: Some("requirement".into()),
            status: Some("approved".into()),
            ..Default::default()
        };
        let rows = idx.query(&q).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "REQ-0002");
        // sort by title descending
        let q = Query {
            sort: "title".into(),
            desc: true,
            ..Default::default()
        };
        let titres: Vec<String> = idx.query(&q).unwrap().into_iter().map(|r| r.title).collect();
        assert_eq!(titres, vec!["Gamma", "Beta", "Alpha"]);
        // pagination LIMIT/OFFSET on the id sort (REQ-0001, REQ-0002, TC-0001)
        let q = Query {
            limit: 2,
            offset: 2,
            ..Default::default()
        };
        let ids: Vec<String> = idx.query(&q).unwrap().into_iter().map(|r| r.id).collect();
        assert_eq!(ids, vec!["TC-0001"]);
        // direct access by identifier: present then absent
        let q = Query {
            id: Some("REQ-0001".into()),
            ..Default::default()
        };
        assert_eq!(idx.query(&q).unwrap().len(), 1);
        let q = Query {
            id: Some("NOPE".into()),
            ..Default::default()
        };
        assert!(idx.query(&q).unwrap().is_empty());

        // aggregated counters
        let kc = idx.kind_counts().unwrap();
        assert_eq!(kc.get("requirement"), Some(&2));
        assert_eq!(kc.get("testcase"), Some(&1));
        let sh = idx.status_histogram().unwrap();
        assert_eq!(sh.get("draft"), Some(&2));
        assert_eq!(sh.get("approved"), Some(&1));
    }

    /// The query also brings the page's attributes and links (dynamic
    /// dynamic grid columns).
    #[test]
    fn query_renvoie_attrs_et_liens() {
        let req = "---\nid: REQ-0001\nkind: requirement\ntitle: A\nstatus: draft\nattrs:\n  priority: must\nlinks:\n  - rel: verified_by\n    to: TC-0001\n---\n\nB\n";
        let (root, _cfg) = temp_project(&[("REQ-0001", req)]);
        let mut idx = Index::open_memory(&root).unwrap();
        idx.sync().unwrap();

        let rows = idx.query(&Query::default()).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].attrs.get("priority").map(String::as_str), Some("must"));
        assert_eq!(
            rows[0].links,
            vec![("verified_by".to_string(), "TC-0001".to_string())]
        );
        assert_eq!(rows[0].revision, 1);

        // grouped attribute keys for the dynamic columns
        let cles = idx.attr_keys().unwrap();
        assert_eq!(cles, vec![("requirement".to_string(), "priority".to_string(), 1)]);
    }

    /// Incremental sync: first pass parses everything, second only revisits
    /// the modified file (size/mtime), third sees the
    /// suppression.
    #[test]
    fn sync_incrementale_parsed_unchanged_deleted() {
        let req1 = "---\nid: REQ-0001\nkind: requirement\ntitle: A\n---\n\nB\n";
        let req2 = "---\nid: REQ-0002\nkind: requirement\ntitle: C\n---\n\nB\n";
        let (root, _cfg) = temp_project(&[("REQ-0001", req1), ("REQ-0002", req2)]);
        let mut idx = Index::open_memory(&root).unwrap();

        let s1 = idx.sync().unwrap();
        assert_eq!(s1.parsed, 2);
        assert_eq!(s1.unchanged, 0);
        assert_eq!(s1.deleted, 0);

        // single-file change (content of a different size)
        std::fs::write(
            root.join("items/REQ-0001.md"),
            "---\nid: REQ-0001\nkind: requirement\ntitle: A changed\n---\n\nBody longer than the original.\n",
        )
        .unwrap();
        let s2 = idx.sync().unwrap();
        assert_eq!(s2.parsed, 1);
        assert_eq!(s2.unchanged, 1);
        assert_eq!(s2.deleted, 0);
        assert_eq!(idx.count().unwrap(), 2);
        let rows = idx
            .query(&Query {
                id: Some("REQ-0001".into()),
                ..Default::default()
            })
            .unwrap();
        assert_eq!(rows[0].title, "A changed");

        // removal of the second file
        std::fs::remove_file(root.join("items/REQ-0002.md")).unwrap();
        let s3 = idx.sync().unwrap();
        assert_eq!(s3.deleted, 1);
        assert_eq!(idx.count().unwrap(), 1);
    }
}

pub mod dossier;
