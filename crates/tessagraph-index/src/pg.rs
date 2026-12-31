// ANSSI 0.1.2: exception scoped to this file (PostgreSQL legacy
// plumbing — bounded identifier casts, slices indexed by keys);
// TryFrom/.get() rewrite in 0.2.0. The rest of the crate is under gate.
#![allow(
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]
//! PostgreSQL backend — the standard store for team deployments.
//!
//! Why PostgreSQL and not SQLite, and why it does **not** replace git/jj:
//! see `docs/adr-005-storage.md`. In short, the two stores hold *disjoint data
//! classes*, so there is no dual-write:
//!
//! * artefacts (requirements, tests, documents, collections) → text files in
//!   git/jj. The database only holds a **derived index** of them, rebuildable;
//! * governance (accounts, roles, comments, approvals, audit trail) → this
//!   database, and nowhere else. It is not derivable from the repository.
//!
//! This module implements the derived index on PostgreSQL plus the governance
//! tables, with the same query surface as the SQLite index.

use anyhow::{Context, Result};
use openssl::ssl::{SslConnector, SslConnectorBuilder, SslMethod, SslVerifyMode, SslVersion};
use postgres::config::SslMode;
use postgres::tls::{MakeTlsConnect, TlsConnect};
use postgres::{Client, Config, NoTls, Socket};
use std::collections::BTreeMap;

use tessagraph_core::digest::sha384;
use tessagraph_core::model::{Kind, Status, WorkItem};
use tessagraph_core::store::Project;
use tessagraph_core::validate::Coverage;

use crate::{Query, Row, SyncStats};

const DDL: &str = r#"
CREATE TABLE IF NOT EXISTS items(
  uid       BIGSERIAL PRIMARY KEY,
  id        TEXT NOT NULL UNIQUE,
  kind      TEXT NOT NULL,
  title     TEXT NOT NULL,
  status    TEXT NOT NULL,
  revision  INTEGER NOT NULL,
  owner     TEXT NOT NULL DEFAULT '',
  doc       TEXT NOT NULL DEFAULT '',
  section   TEXT NOT NULL DEFAULT '',
  body      TEXT NOT NULL DEFAULT '',
  path      TEXT NOT NULL,
  size      BIGINT NOT NULL,
  mtime     BIGINT NOT NULL,
  hash      TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS items_kind_status ON items(kind, status);
CREATE INDEX IF NOT EXISTS items_kind_id ON items(kind, id);
CREATE INDEX IF NOT EXISTS items_doc ON items(doc);
CREATE INDEX IF NOT EXISTS items_search ON items USING gin (to_tsvector('simple', title || ' ' || body));

CREATE TABLE IF NOT EXISTS attrs(
  uid   BIGINT NOT NULL REFERENCES items(uid) ON DELETE CASCADE,
  key   TEXT NOT NULL,
  value TEXT NOT NULL,
  PRIMARY KEY (uid, key)
);
CREATE INDEX IF NOT EXISTS attrs_kv ON attrs(key, value);

CREATE TABLE IF NOT EXISTS links(
  uid BIGINT NOT NULL REFERENCES items(uid) ON DELETE CASCADE,
  rel TEXT NOT NULL,
  dst TEXT NOT NULL,
  PRIMARY KEY (uid, rel, dst)
);
CREATE INDEX IF NOT EXISTS links_dst ON links(dst);

-- ---------------------------------------------------------------- governance
-- Data that cannot be derived from the repository.
CREATE TABLE IF NOT EXISTS accounts(
  login      TEXT PRIMARY KEY,
  name       TEXT NOT NULL,
  role       TEXT NOT NULL DEFAULT 'author',   -- reader | author | reviewer | admin
  active     BOOLEAN NOT NULL DEFAULT TRUE
);

CREATE TABLE IF NOT EXISTS comments(
  uid        BIGSERIAL PRIMARY KEY,
  item_id    TEXT NOT NULL,
  author     TEXT NOT NULL,
  body       TEXT NOT NULL,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  resolved   BOOLEAN NOT NULL DEFAULT FALSE
);
CREATE INDEX IF NOT EXISTS comments_item ON comments(item_id);

CREATE TABLE IF NOT EXISTS approvals(
  uid        BIGSERIAL PRIMARY KEY,
  item_id    TEXT NOT NULL,
  actor      TEXT NOT NULL,
  meaning    TEXT NOT NULL,                    -- reviewed | approved | rejected
  revision   INTEGER NOT NULL,
  baseline   TEXT,
  created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
  UNIQUE (item_id, actor, revision, meaning)
);

-- Append-only: a trigger refuses UPDATE and DELETE.
CREATE TABLE IF NOT EXISTS audit(
  uid        BIGSERIAL PRIMARY KEY,
  at         TIMESTAMPTZ NOT NULL DEFAULT now(),
  actor      TEXT NOT NULL,
  action     TEXT NOT NULL,
  item_id    TEXT,
  detail     TEXT NOT NULL DEFAULT ''
);
CREATE OR REPLACE FUNCTION audit_immutable() RETURNS trigger AS $$
BEGIN
  RAISE EXCEPTION 'audit trail is append-only';
END $$ LANGUAGE plpgsql;
DROP TRIGGER IF EXISTS audit_no_update ON audit;
CREATE TRIGGER audit_no_update BEFORE UPDATE OR DELETE ON audit
  FOR EACH ROW EXECUTE FUNCTION audit_immutable();
"#;

/// Opens a PostgreSQL **encrypted** connection as soon as the config allows.
///
/// Policy, aligned with libpq semantics:
/// - `sslmode=disable` → plaintext, with an explicit warning (local workstation);
/// - anything else (default included) → TLS is required, never negotiated down
///   to plaintext, and the server certificate is authenticated (equivalent to
///   `verify-full`);
/// - `TESSAGRAPH_PG_VERIFY=0` → encryption without server authentication, with
///   an explicit warning (self-signed test server).
fn open(url: &str) -> Result<Client> {
    let verify = std::env::var("TESSAGRAPH_PG_VERIFY")
        .map(|v| v != "0")
        .unwrap_or(true);
    // The URL may carry a password: it never appears in the error.
    let mut cfg: Config = url.parse().context("invalid PostgreSQL URL")?;

    match cfg.get_ssl_mode() {
        SslMode::Disable => {
            eprintln!(
                "warning: PostgreSQL connection is NOT encrypted (sslmode=disable); \
                 use it on a local socket only"
            );
            open_with(cfg, NoTls)
        }
        _ => {
            // `prefer` would silently fall back to plaintext.
            cfg.ssl_mode(SslMode::Require);
            let mut builder = tls_builder()?;
            if !verify {
                // Explicit opt-out: encryption without server authentication.
                builder.set_verify(SslVerifyMode::NONE);
                eprintln!(
                    "warning: the PostgreSQL server certificate is not authenticated \
                     (TESSAGRAPH_PG_VERIFY=0); use it on a test server only"
                );
            }
            open_with(cfg, postgres_openssl::MakeTlsConnector::new(builder.build()))
        }
    }
}

/// Key exchanges offered to the server, best first: the hybrid of ML-KEM-1024
/// (CNSA 2.0) and P-384, then the other hybrid in use, then the classical ones,
/// without which a server with default settings could not be reached.
const GROUPS: &str = "SecP384r1MLKEM1024:X25519MLKEM768:P-384:P-521:X25519:P-256";
/// The same for OpenSSL before 3.5, which has no ML-KEM and refuses its names.
const CLASSICAL_GROUPS: &str = "P-384:P-521:X25519:P-256";

/// The defaults of OpenSSL (certificate and host name verified), TLS 1.2 or
/// later, with our order for the key exchange.
fn tls_builder() -> Result<SslConnectorBuilder> {
    let mut builder = SslConnector::builder(SslMethod::tls_client()).context("cannot prepare TLS")?;
    builder
        .set_min_proto_version(Some(SslVersion::TLS1_2))
        .context("cannot require TLS 1.2")?;
    builder
        .set_groups_list(GROUPS)
        .or_else(|_| builder.set_groups_list(CLASSICAL_GROUPS))
        .context("cannot choose the TLS key exchange")?;
    Ok(builder)
}

/// The `Client` type is the same regardless of the connector: this generic avoids
/// duplicating the body of `open` for the TLS and plaintext branches.
fn open_with<T>(cfg: Config, tls: T) -> Result<Client>
where
    T: MakeTlsConnect<Socket> + Send + 'static,
    T::TlsConnect: Send,
    T::Stream: Send,
    <T::TlsConnect as TlsConnect<Socket>>::Stream: Send,
    <<T as MakeTlsConnect<Socket>>::TlsConnect as TlsConnect<Socket>>::Future: Send,
{
    cfg.connect(tls).context("cannot connect to PostgreSQL")
}

pub struct PgStore {
    client: std::cell::RefCell<Client>,
}

impl PgStore {
    pub fn connect(url: &str) -> Result<PgStore> {
        let mut client = open(url)?;
        client.batch_execute(DDL)?;
        Ok(PgStore {
            client: std::cell::RefCell::new(client),
        })
    }

    pub fn count(&self) -> Result<usize> {
        let row = self
            .client
            .borrow_mut()
            .query_one("SELECT COUNT(*) FROM items", &[])?;
        let n: i64 = row.get(0);
        Ok(n as usize)
    }

    /// Incremental synchronisation: parse only the files whose size or mtime
    /// moved, exactly like the SQLite path.
    pub fn sync(&mut self, root: &std::path::Path) -> Result<SyncStats> {
        let started = std::time::Instant::now();
        let mut stats = SyncStats::default();

        // An invalid table stops the sync before the index changes.
        let table_items = tessagraph_core::tables::load_items(root)?;

        // One transaction: an interrupted sync leaves the index as it was, never
        // an item stamped as up to date without its attributes or links.
        let mut tx = self.client.get_mut().transaction()?;
        let mut known: BTreeMap<String, (i64, i64, String)> = BTreeMap::new();
        for row in tx.query("SELECT path, size, mtime, hash FROM items", &[])? {
            known.insert(row.get(0), (row.get(1), row.get(2), row.get(3)));
        }

        let mut seen: Vec<String> = Vec::new();
        let items_dir = root.join("items");
        for entry in walkdir::WalkDir::new(&items_dir)
            .follow_links(false)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if !entry.file_type().is_file() {
                continue;
            }
            if entry.path().extension().and_then(|e| e.to_str()) != Some("md") {
                continue;
            }
            stats.scanned += 1;
            let path = entry.path().to_string_lossy().to_string();
            let meta = entry.metadata()?;
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_nanos() as i64 / 1000)
                .unwrap_or(0);
            if let Some((size, known_mtime, _)) = known.get(&path) {
                if *size == meta.len() as i64 && *known_mtime == mtime {
                    seen.push(path);
                    stats.unchanged += 1;
                    continue;
                }
            }

            // An unreadable or malformed file leaves the index: its former
            // content must not pass for the current one.
            let Some((text, item)) = std::fs::read_to_string(&path)
                .ok()
                .and_then(|text| WorkItem::parse(&text).ok().map(|item| (text, item)))
            else {
                continue;
            };
            upsert(&mut tx, &item, &path, meta.len() as i64, mtime, &sha384(&text))?;
            seen.push(path);
            stats.parsed += 1;
        }

        for item in &table_items {
            stats.scanned += 1;
            let path = crate::table_path(&item.id);
            let hash = sha384(&item.to_text()?);
            if known.get(&path).is_some_and(|(_, _, h)| *h == hash) {
                stats.unchanged += 1;
            } else {
                upsert(&mut tx, item, &path, 0, 0, &hash)?;
                stats.parsed += 1;
            }
            seen.push(path);
        }

        let seen_set: std::collections::HashSet<&String> = seen.iter().collect();
        let stale: Vec<String> = known.keys().filter(|p| !seen_set.contains(*p)).cloned().collect();
        for path in stale {
            stats.deleted += tx.execute("DELETE FROM items WHERE path = $1", &[&path])? as usize;
        }
        tx.commit()?;

        stats.elapsed_ms = started.elapsed().as_millis();
        Ok(stats)
    }

    pub fn query(&self, q: &Query) -> Result<Vec<Row>> {
        let mut where_parts: Vec<String> = Vec::new();
        let mut params: Vec<String> = Vec::new();

        if let Some(id) = &q.id {
            params.push(id.clone());
            where_parts.push(format!("id = ${}", params.len()));
        }
        if let Some(doc) = &q.doc {
            // Same routing as the SQLite index and `DocDef::holds`.
            params.push(doc.clone());
            let mut rule = format!("lower(doc) = lower(${})", params.len());
            if !q.doc_kinds.is_empty() {
                let mut kinds = Vec::new();
                for kind in &q.doc_kinds {
                    params.push(kind.clone());
                    kinds.push(format!("${}", params.len()));
                }
                rule = format!("({rule} OR (doc = '' AND kind IN ({})))", kinds.join(", "));
            }
            where_parts.push(rule);
        }
        if let Some(kind) = &q.kind {
            params.push(kind.clone());
            where_parts.push(format!("kind = ${}", params.len()));
        }
        if let Some(status) = &q.status {
            params.push(status.clone());
            where_parts.push(format!("status = ${}", params.len()));
        }
        if let Some(text) = &q.text {
            params.push(format!("%{}%", text));
            where_parts.push(format!(
                "(title ILIKE ${0} OR body ILIKE ${0} OR id ILIKE ${0})",
                params.len()
            ));
        }

        let sort = match q.sort.as_str() {
            "title" => "title",
            "status" => "status",
            "owner" => "owner",
            "kind" => "kind",
            "revision" => "revision",
            _ => "id",
        };
        let dir = if q.desc { "DESC" } else { "ASC" };
        let where_sql = if where_parts.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", where_parts.join(" AND "))
        };
        let sql = format!(
            "SELECT uid, id, kind, title, status, revision, owner, doc, section
             FROM items {where_sql} ORDER BY {sort} {dir} LIMIT {} OFFSET {}",
            q.limit, q.offset
        );

        let refs: Vec<&(dyn postgres::types::ToSql + Sync)> = params
            .iter()
            .map(|s| s as &(dyn postgres::types::ToSql + Sync))
            .collect();
        let rows = self.client.borrow_mut().query(&sql, &refs)?;

        let mut out = Vec::new();
        for row in rows {
            let uid: i64 = row.get(0);
            let mut attrs = BTreeMap::new();
            for a in self.client.borrow_mut().query(
                "SELECT key, value FROM attrs WHERE uid = $1 ORDER BY key",
                &[&uid],
            )? {
                attrs.insert(a.get::<_, String>(0), a.get::<_, String>(1));
            }
            let mut links = Vec::new();
            for l in self.client.borrow_mut().query(
                "SELECT rel, dst FROM links WHERE uid = $1 ORDER BY rel, dst",
                &[&uid],
            )? {
                links.push((l.get::<_, String>(0), l.get::<_, String>(1)));
            }
            out.push(Row {
                id: row.get(1),
                kind: row.get(2),
                title: row.get(3),
                status: row.get(4),
                revision: row.get::<_, i32>(5) as u32,
                owner: row.get(6),
                doc: row.get(7),
                section: row.get(8),
                attrs,
                links,
            });
        }
        Ok(out)
    }

    pub fn kind_counts(&self) -> Result<BTreeMap<String, usize>> {
        let mut map = BTreeMap::new();
        for row in self
            .client
            .borrow_mut()
            .query("SELECT kind, COUNT(*) FROM items GROUP BY kind", &[])?
        {
            map.insert(row.get::<_, String>(0), row.get::<_, i64>(1) as usize);
        }
        Ok(map)
    }

    pub fn status_histogram(&self) -> Result<BTreeMap<String, usize>> {
        let mut map: BTreeMap<String, usize> = BTreeMap::new();
        for s in Status::all() {
            map.insert(s.to_string(), 0);
        }
        for row in self
            .client
            .borrow_mut()
            .query("SELECT status, COUNT(*) FROM items GROUP BY status", &[])?
        {
            map.insert(row.get::<_, String>(0), row.get::<_, i64>(1) as usize);
        }
        Ok(map)
    }

    pub fn coverage(&self, cfg: &tessagraph_core::Config) -> Result<Coverage> {
        let fwd = cfg.rels_between(Kind::Requirement(), Kind::Testcase());
        let bwd = cfg.rels_between(Kind::Testcase(), Kind::Requirement());
        let row = self.client.borrow_mut().query_one(
            "WITH reqs AS (
               SELECT i.uid FROM items i
               JOIN attrs a ON a.uid = i.uid AND a.key = 'priority' AND a.value = 'must'
               WHERE i.kind = 'requirement' AND i.status <> 'obsolete'
             ),
             pairs AS (
               SELECT r.uid,
                 (SELECT COUNT(*) FROM links l JOIN items t ON t.id = l.dst
                   WHERE l.uid = r.uid AND t.kind = 'testcase' AND l.rel = ANY($1)) AS fwd_tests,
                 (SELECT COUNT(*) FROM links l JOIN items t ON t.id = l.dst
                   WHERE l.uid = r.uid AND t.kind = 'testcase' AND l.rel = ANY($1) AND t.status = 'verified') AS fwd_ok,
                 (SELECT COUNT(*) FROM items t JOIN links l ON l.uid = t.uid
                   WHERE t.kind = 'testcase' AND l.rel = ANY($2) AND l.dst = (SELECT id FROM items WHERE uid = r.uid)) AS bwd_tests,
                 (SELECT COUNT(*) FROM items t JOIN links l ON l.uid = t.uid
                   WHERE t.kind = 'testcase' AND l.rel = ANY($2) AND l.dst = (SELECT id FROM items WHERE uid = r.uid) AND t.status = 'verified') AS bwd_ok
               FROM reqs r
             )
             SELECT COUNT(*) AS total,
                    COUNT(*) FILTER (WHERE fwd_tests + bwd_tests > 0) AS covered,
                    COUNT(*) FILTER (WHERE fwd_ok + bwd_ok > 0) AS verified
             FROM pairs",
            &[&fwd.iter().map(|s| s.to_string()).collect::<Vec<_>>(), &bwd.iter().map(|s| s.to_string()).collect::<Vec<_>>()],
        )?;
        Ok(Coverage {
            total: row.get::<_, i64>(0) as usize,
            covered: row.get::<_, i64>(1) as usize,
            verified: row.get::<_, i64>(2) as usize,
        })
    }

    /// Refresh a single file after an in-place edit (editor path).
    pub fn reindex_path(&mut self, path: &std::path::Path) -> Result<()> {
        let text = std::fs::read_to_string(path)?;
        let item = WorkItem::parse(&text)?;
        let meta = std::fs::metadata(path)?;
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_nanos() as i64 / 1000)
            .unwrap_or(0);
        let hash = sha384(&text);
        let mut tx = self.client.get_mut().transaction()?;
        upsert(
            &mut tx,
            &item,
            &path.to_string_lossy(),
            meta.len() as i64,
            mtime,
            &hash,
        )?;
        tx.commit()?;
        Ok(())
    }

    // ------------------------------------------------------------ governance

    pub fn ensure_account(&self, login: &str, name: &str, role: &str) -> Result<()> {
        self.client.borrow_mut().execute(
            "INSERT INTO accounts(login, name, role) VALUES ($1,$2,$3)
             ON CONFLICT (login) DO UPDATE SET name = EXCLUDED.name, role = EXCLUDED.role",
            &[&login, &name, &role],
        )?;
        Ok(())
    }

    pub fn add_comment(&self, item: &str, author: &str, body: &str) -> Result<i64> {
        let row = self.client.borrow_mut().query_one(
            "INSERT INTO comments(item_id, author, body) VALUES ($1,$2,$3) RETURNING uid",
            &[&item, &author, &body],
        )?;
        self.audit(author, "comment", item, "")?;
        Ok(row.get(0))
    }

    pub fn comments(&self, item: &str) -> Result<Vec<(String, String, String, bool)>> {
        let rows = self.client.borrow_mut().query(
            "SELECT author, body, created_at::text, resolved FROM comments WHERE item_id = $1 ORDER BY uid",
            &[&item],
        )?;
        Ok(rows
            .into_iter()
            .map(|r| (r.get(0), r.get(1), r.get(2), r.get(3)))
            .collect())
    }

    pub fn approve(
        &self,
        item: &str,
        actor: &str,
        meaning: &str,
        revision: u32,
        baseline: Option<&str>,
    ) -> Result<()> {
        self.client.borrow_mut().execute(
            "INSERT INTO approvals(item_id, actor, meaning, revision, baseline) VALUES ($1,$2,$3,$4,$5)
             ON CONFLICT (item_id, actor, revision, meaning) DO NOTHING",
            &[&item, &actor, &meaning, &(revision as i32), &baseline],
        )?;
        self.audit(actor, meaning, item, &format!("revision {revision}"))?;
        Ok(())
    }

    #[allow(clippy::type_complexity)] // flat tuple consumed as-is by the CLI
    pub fn approvals(&self, item: &str) -> Result<Vec<(String, String, i32, Option<String>)>> {
        let rows = self.client.borrow_mut().query(
            "SELECT actor, meaning, revision, baseline FROM approvals WHERE item_id = $1 ORDER BY uid",
            &[&item],
        )?;
        Ok(rows
            .into_iter()
            .map(|r| (r.get(0), r.get(1), r.get(2), r.get(3)))
            .collect())
    }

    pub fn audit(&self, actor: &str, action: &str, item: &str, detail: &str) -> Result<()> {
        self.client.borrow_mut().execute(
            "INSERT INTO audit(actor, action, item_id, detail) VALUES ($1,$2,$3,$4)",
            &[&actor, &action, &item, &detail],
        )?;
        Ok(())
    }

    #[allow(clippy::type_complexity)] // flat tuple consumed as-is by the CLI
    pub fn audit_trail(&self, limit: i64) -> Result<Vec<(String, String, String, String, String)>> {
        let rows = self.client.borrow_mut().query(
            "SELECT at::text, actor, action, COALESCE(item_id,''), detail FROM audit ORDER BY uid DESC LIMIT $1",
            &[&limit],
        )?;
        Ok(rows
            .into_iter()
            .map(|r| (r.get(0), r.get(1), r.get(2), r.get(3), r.get(4)))
            .collect())
    }

    pub fn client(&self) -> std::cell::RefMut<'_, Client> {
        self.client.borrow_mut()
    }
}

/// Write one item with its attributes and links. The caller owns the
/// transaction: the stamp must never be committed without the rest.
fn upsert(
    tx: &mut postgres::Transaction<'_>,
    item: &WorkItem,
    path: &str,
    size: i64,
    mtime: i64,
    hash: &str,
) -> Result<()> {
    let row = tx.query_opt(
        "INSERT INTO items(id, kind, title, status, revision, owner, doc, section, body, path, size, mtime, hash)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)
         ON CONFLICT (id) DO UPDATE SET
           kind=EXCLUDED.kind, title=EXCLUDED.title, status=EXCLUDED.status,
           revision=EXCLUDED.revision, owner=EXCLUDED.owner, doc=EXCLUDED.doc,
           section=EXCLUDED.section, body=EXCLUDED.body, path=EXCLUDED.path,
           size=EXCLUDED.size, mtime=EXCLUDED.mtime, hash=EXCLUDED.hash
         RETURNING uid",
        &[
            &item.id,
            &item.kind.as_str(),
            &item.title,
            &item.status.as_str(),
            &(item.revision as i32),
            &item.owner,
            &item.doc,
            &item.section,
            &item.body,
            &path,
            &size,
            &mtime,
            &hash,
        ],
    )?;
    let uid: i64 = row.context("upsert returned no row")?.get(0);

    tx.execute("DELETE FROM attrs WHERE uid = $1", &[&uid])?;
    for (k, v) in &item.attrs {
        tx.execute(
            "INSERT INTO attrs(uid, key, value) VALUES ($1,$2,$3)",
            &[&uid, k, v],
        )?;
    }
    tx.execute("DELETE FROM links WHERE uid = $1", &[&uid])?;
    for l in &item.links {
        tx.execute(
            "INSERT INTO links(uid, rel, dst) VALUES ($1,$2,$3) ON CONFLICT DO NOTHING",
            &[&uid, &l.rel, &l.to],
        )?;
    }
    Ok(())
}

/// Load the project config without loading the whole tree (10^6 safe).
pub fn config_only(root: &std::path::Path) -> Result<tessagraph_core::Config> {
    let text = std::fs::read_to_string(Project::config_path(root))?;
    Ok(tessagraph_core::yaml::from_str(&text)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use openssl::asn1::Asn1Time;
    use openssl::ec::{EcGroup, EcKey};
    use openssl::hash::MessageDigest;
    use openssl::nid::Nid;
    use openssl::pkey::PKey;
    use openssl::ssl::SslAcceptor;
    use openssl::x509::X509;

    /// One handshake with a server that accepts the key exchanges `groups` only.
    /// `None` when the OpenSSL of this machine does not know them.
    fn handshake(groups: &str) -> Option<bool> {
        let curve = EcGroup::from_curve_name(Nid::SECP384R1).unwrap();
        let key = PKey::from_ec_key(EcKey::generate(&curve).unwrap()).unwrap();
        let mut cert = X509::builder().unwrap();
        cert.set_pubkey(&key).unwrap();
        cert.set_not_before(&Asn1Time::days_from_now(0).unwrap()).unwrap();
        cert.set_not_after(&Asn1Time::days_from_now(1).unwrap()).unwrap();
        cert.sign(&key, MessageDigest::sha384()).unwrap();

        let mut server = SslAcceptor::mozilla_intermediate_v5(SslMethod::tls_server()).unwrap();
        server.set_private_key(&key).unwrap();
        server.set_certificate(&cert.build()).unwrap();
        server.set_min_proto_version(Some(SslVersion::TLS1_3)).unwrap();
        server.set_groups_list(groups).ok()?;
        let server = server.build();

        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let accepted = std::thread::spawn(move || server.accept(listener.accept().unwrap().0).is_ok());
        let mut client = tls_builder().unwrap();
        client.set_verify(SslVerifyMode::NONE);
        let stream = std::net::TcpStream::connect(address).unwrap();
        let connected = client.build().connect("localhost", stream).is_ok();
        Some(accepted.join().unwrap() && connected)
    }

    #[test]
    fn versions_before_tls_1_2_are_refused() {
        assert_eq!(
            tls_builder().unwrap().min_proto_version(),
            Some(SslVersion::TLS1_2)
        );
    }

    #[test]
    fn classical_servers_are_still_reached() {
        // The second one is the default setting of PostgreSQL 18.
        for groups in ["P-384", "X25519:P-256", "P-521"] {
            assert_eq!(handshake(groups), Some(true), "{groups}");
        }
    }

    /// Needs OpenSSL 3.5, as in Debian 13; nothing to check before.
    #[test]
    fn a_server_that_wants_a_hybrid_exchange_gets_it() {
        for groups in ["SecP384r1MLKEM1024", "X25519MLKEM768"] {
            assert_ne!(handshake(groups), Some(false), "{groups}");
        }
    }
}
