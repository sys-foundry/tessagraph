// ANSSI 0.1.2: exception scoped to this file (governance — slices/
// casts bounded by construction); TryFrom/.get() rewrite in 0.2.0.
// The rest of the crate is under gate.
#![allow(
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]
//! Governance: review threads and approvals.
//!
//! This is the data a repository cannot hold: who said what, when, and who
//! signed which revision. It lives in the database (SQLite locally, PostgreSQL
//! for a team) and never in the artefact files.

use anyhow::Result;
use rusqlite::{params, OptionalExtension as _};
use serde::Serialize;
use tessagraph_core::model::Accepted;

use crate::Index;

/// What `Index::record_writer` knows the last writer of.
#[derive(Debug, Clone)]
pub enum Written {
    Document(String),
    Row(String),
}

impl Written {
    fn key(&self) -> String {
        match self {
            Written::Document(id) => format!("document:{}", id.to_ascii_uppercase()),
            Written::Row(id) => format!("row:{id}"),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Comment {
    pub uid: i64,
    pub item: String,
    pub parent: Option<i64>,
    pub author: String,
    pub body: String,
    pub at: String,
    pub resolved: bool,
    pub replies: Vec<Comment>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Approval {
    pub actor: String,
    pub meaning: String,
    pub revision: u32,
    pub at: String,
    /// Content the decision is about. Absent before 0.2.0.
    pub content: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReviewRow {
    pub id: String,
    pub kind: String,
    pub owner: String,
    pub title: String,
    pub status: String,
    pub revision: u32,
    pub open_threads: usize,
    pub last_activity: Option<String>,
    pub approvals: usize,
}

/// Order of the decisions, the last one first. Somebody who comes back to an
/// earlier decision takes it again, under a new number. Dates are not enough:
/// two decisions can share one, and a clock can be set back.
pub(crate) const NEWEST_DECISION: &str = "uid DESC";

impl Index {
    pub fn add_comment(&self, item: &str, author: &str, body: &str, parent: Option<i64>) -> Result<i64> {
        if body.trim().is_empty() {
            anyhow::bail!("a comment cannot be empty");
        }
        // A reply to a comment that is missing, or that belongs to another item,
        // would be stored and never shown.
        if let Some(parent) = parent {
            let known: bool = self.conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM comments WHERE uid = ?1 AND item_id = ?2)",
                params![parent, item],
                |r| r.get(0),
            )?;
            if !known {
                anyhow::bail!("no comment {parent} on `{item}` to reply to");
            }
        }
        self.conn.execute(
            "INSERT INTO comments(item_id, author, body, parent_uid, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![item, author, body.trim(), parent, now_ms()],
        )?;
        let uid = self.conn.last_insert_rowid();
        self.conn.execute(
            "INSERT INTO audit(at, actor, action, item_id, detail) VALUES (?1, ?2, 'comment', ?3, ?4)",
            params![now_ms(), author, item, format!("thread {uid}")],
        )?;
        Ok(uid)
    }

    /// Threaded comments for one artefact: roots with their replies nested.
    pub fn threads(&self, item: &str) -> Result<Vec<Comment>> {
        let mut stmt = self.conn.prepare(
            "SELECT uid, item_id, parent_uid, author, body, created_at, resolved
             FROM comments WHERE item_id = ?1 ORDER BY uid",
        )?;
        let rows = stmt.query_map(params![item], |r| {
            Ok(Comment {
                uid: r.get(0)?,
                item: r.get(1)?,
                parent: r.get(2)?,
                author: r.get(3)?,
                body: r.get(4)?,
                at: r.get(5)?,
                resolved: r.get::<_, i64>(6)? != 0,
                replies: Vec::new(),
            })
        })?;
        let flat: Vec<Comment> = rows.collect::<rusqlite::Result<_>>()?;

        let mut roots: Vec<Comment> = Vec::new();
        for c in flat.iter().filter(|c| c.parent.is_none()) {
            roots.push(c.clone());
        }
        for root in roots.iter_mut() {
            attach(root, &flat);
        }
        Ok(roots)
    }

    pub fn resolve_comment(&self, uid: i64, resolved: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE comments SET resolved = ?2 WHERE uid = ?1",
            params![uid, if resolved { 1 } else { 0 }],
        )?;
        Ok(())
    }

    pub fn approvals_for(&self, item: &str) -> Result<Vec<Approval>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT actor, meaning, revision, at, content FROM approvals WHERE item_id = ?1 ORDER BY {NEWEST_DECISION}",
        ))?;
        let rows = stmt.query_map(params![item], |r| {
            Ok(Approval {
                actor: r.get(0)?,
                meaning: r.get(1)?,
                revision: r.get::<_, i64>(2)? as u32,
                at: r.get(3)?,
                content: r.get(4)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Record a decision on what `seen` describes. The revision also moves when a
    /// link does; the digest says whether the text is still the one decided on.
    pub fn approve(&self, item: &str, actor: &str, meaning: &str, seen: &Accepted) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO approvals(item_id, actor, meaning, revision, at, content)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![item, actor, meaning, seen.revision, now_ms(), seen.to_string()],
        )?;
        self.conn.execute(
            "INSERT INTO audit(at, actor, action, item_id, detail) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                now_ms(),
                actor,
                meaning,
                item,
                format!("revision {}", seen.revision)
            ],
        )?;
        Ok(())
    }

    /// Remember who last wrote these documents or rows of tables, which have no
    /// revision that says it.
    pub fn record_writer(&mut self, targets: &[Written], actor: &str) -> Result<()> {
        let tx = self.conn.transaction()?;
        for target in targets {
            tx.execute(
                "INSERT INTO writers(target, actor) VALUES (?1, ?2)
                 ON CONFLICT(target) DO UPDATE SET actor = excluded.actor",
                params![target.key(), actor],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn writer(&self, target: &Written) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT actor FROM writers WHERE target = ?1",
                params![target.key()],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// The approval center: artefacts with open discussions or recent decisions.
    pub fn review_queue(&self, limit: usize) -> Result<Vec<ReviewRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT i.id, i.title, i.status, i.revision,
                    (SELECT COUNT(*) FROM comments c WHERE c.item_id = i.id AND c.resolved = 0 AND c.parent_uid IS NULL),
                    (SELECT MAX(c.created_at) FROM comments c WHERE c.item_id = i.id),
                    (SELECT COUNT(*) FROM approvals a WHERE a.item_id = i.id), i.kind, i.owner
             FROM items i
             WHERE EXISTS (SELECT 1 FROM comments c WHERE c.item_id = i.id)
                OR EXISTS (SELECT 1 FROM approvals a WHERE a.item_id = i.id)
             ORDER BY (SELECT MAX(c.created_at) FROM comments c WHERE c.item_id = i.id) DESC, i.id
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |r| {
            Ok(ReviewRow {
                id: r.get(0)?,
                title: r.get(1)?,
                status: r.get(2)?,
                revision: r.get::<_, i64>(3)? as u32,
                open_threads: r.get::<_, i64>(4)? as usize,
                last_activity: r.get(5)?,
                approvals: r.get::<_, i64>(6)? as usize,
                kind: r.get(7)?,
                owner: r.get(8)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    #[allow(clippy::type_complexity)] // flat tuple consumed as-is by the CLI
    pub fn audit_trail(&self, limit: usize) -> Result<Vec<(String, String, String, String, String)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT at, actor, action, item_id, detail FROM audit ORDER BY uid DESC LIMIT ?1")?;
        let rows = stmt.query_map(params![limit as i64], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }
}

fn attach(root: &mut Comment, flat: &[Comment]) {
    for child in flat.iter().filter(|c| c.parent == Some(root.uid)) {
        let mut c = child.clone();
        attach(&mut c, flat);
        root.replies.push(c);
    }
}

fn now_ms() -> String {
    let d = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("{d}")
}

/// Some content at `revision`, for the tests.
#[cfg(test)]
pub(crate) fn seen(revision: u32) -> Accepted {
    Accepted {
        revision,
        digest: [revision as u8; 48],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Unique temporary root per test: the `Index`'s `root` is
    /// used only by `sync`, a dummy path is enough for governance.
    fn racine_unique(nom: &str) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static COMPTEUR: AtomicUsize = AtomicUsize::new(0);
        let n = COMPTEUR.fetch_add(1, Ordering::SeqCst);
        let racine =
            std::env::temp_dir().join(format!("tessagraph-gov-{}-{}-{}", std::process::id(), n, nom));
        let _ = std::fs::remove_dir_all(&racine);
        std::fs::create_dir_all(&racine).unwrap();
        racine
    }

    fn index_vide(nom: &str) -> Index {
        let racine = racine_unique(nom);
        Index::open_memory(&racine).unwrap()
    }

    /// Inserts a minimal `items` row: the review queue joins `comments`
    /// and `approvals` to `items`, which must therefore exist on the SQL side.
    fn item_factice(idx: &Index, id: &str, titre: &str) {
        idx.conn
            .execute(
                "INSERT INTO items(id, kind, title, status, revision, owner, doc, section, path, size, mtime, hash, body)
                 VALUES (?1, 'requirement', ?2, 'draft', 1, '', '', '', ?3, 0, 0, '', '')",
                params![id, titre, format!("items/{id}.md")],
            )
            .unwrap();
    }

    #[test]
    fn commentaire_nominal_est_trimme_et_relu() {
        let idx = index_vide("nominal");
        let uid = idx
            .add_comment("REQ-0001", "alice", "  excessive speed  ", None)
            .unwrap();
        let fils = idx.threads("REQ-0001").unwrap();
        assert_eq!(fils.len(), 1);
        let c = &fils[0];
        assert_eq!(c.uid, uid);
        assert_eq!(c.item, "REQ-0001");
        assert_eq!(c.author, "alice");
        assert_eq!(c.body, "excessive speed"); // body trimmed on write
        assert!(c.parent.is_none());
        assert!(!c.resolved);
        assert!(c.replies.is_empty());
    }

    #[test]
    fn commentaire_vide_est_refuse() {
        let idx = index_vide("vide");
        assert!(idx.add_comment("REQ-0001", "alice", "", None).is_err());
        assert!(idx.add_comment("REQ-0001", "alice", "   \n\t", None).is_err());
        // nothing was written
        assert!(idx.threads("REQ-0001").unwrap().is_empty());
    }

    #[test]
    fn fil_imbrique_racines_et_reponses() {
        let idx = index_vide("imbrication");
        let r1 = idx.add_comment("REQ-0001", "alice", "root 1", None).unwrap();
        let r2 = idx.add_comment("REQ-0001", "alice", "root 2", None).unwrap();
        let c1 = idx.add_comment("REQ-0001", "bob", "reply", Some(r1)).unwrap();
        let c2 = idx
            .add_comment("REQ-0001", "carol", "sub-reply", Some(c1))
            .unwrap();

        let fils = idx.threads("REQ-0001").unwrap();
        // only roots come back, replies are nested inside
        assert_eq!(fils.len(), 2);
        assert_eq!(fils[0].uid, r1);
        assert_eq!(fils[0].parent, None);
        assert_eq!(fils[0].replies.len(), 1);
        assert_eq!(fils[0].replies[0].uid, c1);
        assert_eq!(fils[0].replies[0].parent, Some(r1));
        assert_eq!(fils[0].replies[0].replies.len(), 1);
        assert_eq!(fils[0].replies[0].replies[0].uid, c2);
        assert_eq!(fils[1].uid, r2);
        assert!(fils[1].replies.is_empty());
    }

    #[test]
    fn resolution_commentaire_bascule_dans_les_deux_sens() {
        let idx = index_vide("resolution");
        let uid = idx.add_comment("REQ-0001", "alice", "question", None).unwrap();

        idx.resolve_comment(uid, true).unwrap();
        assert!(idx.threads("REQ-0001").unwrap()[0].resolved);

        idx.resolve_comment(uid, false).unwrap();
        assert!(!idx.threads("REQ-0001").unwrap()[0].resolved);

        // unknown id: no error, plain SQL no-op
        assert!(idx.resolve_comment(999_999, true).is_ok());
    }

    #[test]
    fn approbation_unique_par_item_acteur_revision_sens() {
        let idx = index_vide("unicite");
        idx.approve("REQ-0001", "alice", "approved", &seen(3)).unwrap();
        // The same decision again takes the place of the first: one row.
        idx.approve("REQ-0001", "alice", "approved", &seen(3)).unwrap();
        let app = idx.approvals_for("REQ-0001").unwrap();
        assert_eq!(app.len(), 1);
        assert_eq!(app[0].actor, "alice");
        assert_eq!(app[0].meaning, "approved");
        assert_eq!(app[0].revision, 3);
        assert_eq!(app[0].content, Some(seen(3).to_string()));

        // another meaning and another actor yield distinct rows
        idx.approve("REQ-0001", "alice", "reviewed", &seen(3)).unwrap();
        idx.approve("REQ-0001", "bob", "approved", &seen(3)).unwrap();
        assert_eq!(idx.approvals_for("REQ-0001").unwrap().len(), 3);

        // order is uid DESC: last decision first
        let app = idx.approvals_for("REQ-0001").unwrap();
        assert_eq!(app[0].actor, "bob");

        // Taken again within the same millisecond, or after the clock was set
        // back, a decision is still the last one.
        idx.conn
            .execute("UPDATE approvals SET at = '99999999999999'", [])
            .unwrap();
        idx.approve("REQ-0001", "alice", "approved", &seen(3)).unwrap();
        let app = idx.approvals_for("REQ-0001").unwrap();
        assert_eq!(
            (app.len(), app[0].actor.as_str(), app[0].meaning.as_str()),
            (3, "alice", "approved")
        );

        // another requirement is not polluted
        idx.approve("REQ-0002", "alice", "approved", &seen(1)).unwrap();
        assert_eq!(idx.approvals_for("REQ-0001").unwrap().len(), 3);
        assert_eq!(idx.approvals_for("REQ-0002").unwrap().len(), 1);
    }

    /// The decisions of 0.1.0 are kept, without a digest they never had.
    #[test]
    fn an_index_of_the_first_version_gets_the_content_column() {
        let root = racine_unique("old-approvals");
        let path = root.join("index.sqlite");
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch(
                "CREATE TABLE approvals(
                   uid INTEGER PRIMARY KEY AUTOINCREMENT, item_id TEXT NOT NULL, actor TEXT NOT NULL,
                   meaning TEXT NOT NULL, revision INTEGER NOT NULL, at TEXT NOT NULL,
                   UNIQUE(item_id, actor, revision, meaning));
                 INSERT INTO approvals(item_id, actor, meaning, revision, at)
                   VALUES ('REQ-0001', 'alice', 'approved', 1, '1');",
            )
            .unwrap();
        for _ in 0..2 {
            let idx = Index::open(&path, &root).unwrap();
            assert_eq!(idx.approvals_for("REQ-0001").unwrap()[0].content, None);
        }
        let idx = Index::open(&path, &root).unwrap();
        idx.approve("REQ-0001", "alice", "approved", &seen(1)).unwrap();
        let app = idx.approvals_for("REQ-0001").unwrap();
        assert_eq!(app.len(), 1);
        assert_eq!(app[0].content, Some(seen(1).to_string()));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn file_de_revue_triee_par_activite_avec_limite() {
        let idx = index_vide("file-revue");
        item_factice(&idx, "REQ-0001", "Braking");
        item_factice(&idx, "REQ-0002", "Direction");
        item_factice(&idx, "REQ-0003", "Suspension");

        // REQ-0001: two roots, one resolved → a single open thread
        let u1 = idx.add_comment("REQ-0001", "alice", "first pass", None).unwrap();
        idx.add_comment("REQ-0001", "alice", "second pass", None).unwrap();
        idx.resolve_comment(u1, true).unwrap();

        // separates timestamps (milliseconds) for deterministic sorting
        std::thread::sleep(std::time::Duration::from_millis(5));
        let parent = idx.add_comment("REQ-0002", "bob", "parent", None).unwrap();
        idx.add_comment("REQ-0002", "bob", "enfant", Some(parent))
            .unwrap();

        // REQ-0003: decision without comment → in the queue, without activity
        idx.approve("REQ-0003", "carol", "approved", &seen(1)).unwrap();

        let file = idx.review_queue(10).unwrap();
        assert_eq!(file.len(), 3);
        // sort: activity descending, REQ-0003 (NULL) last
        assert_eq!(file[0].id, "REQ-0002");
        assert_eq!(file[1].id, "REQ-0001");
        assert_eq!(file[2].id, "REQ-0003");
        // open threads: unresolved roots only (replies don't count)
        assert_eq!(file[0].open_threads, 1);
        assert_eq!(file[1].open_threads, 1);
        assert_eq!(file[2].open_threads, 0);
        assert_eq!(file[0].approvals, 0);
        assert_eq!(file[2].approvals, 1);
        assert!(file[2].last_activity.is_none());

        // the limit truncates at the top of the sort
        let tronquee = idx.review_queue(2).unwrap();
        assert_eq!(tronquee.len(), 2);
        assert_eq!(tronquee[0].id, "REQ-0002");
        assert_eq!(tronquee[1].id, "REQ-0001");
    }

    #[test]
    fn piste_audit_ordre_desc_et_limite() {
        let idx = index_vide("audit");
        idx.add_comment("REQ-0001", "alice", "premier", None).unwrap();
        idx.approve("REQ-0001", "bob", "approved", &seen(1)).unwrap();
        idx.add_comment("REQ-0001", "carol", "latest", None).unwrap();

        let piste = idx.audit_trail(10).unwrap();
        assert_eq!(piste.len(), 3);
        // tuple (at, actor, action, item_id, detail), newest first
        assert_eq!(piste[0].1, "carol");
        assert_eq!(piste[0].2, "comment");
        assert_eq!(piste[0].3, "REQ-0001");
        assert_eq!(piste[1].1, "bob");
        assert_eq!(piste[1].2, "approved");
        assert_eq!(piste[2].1, "alice");
        assert_eq!(piste[2].2, "comment");

        let tronquee = idx.audit_trail(1).unwrap();
        assert_eq!(tronquee.len(), 1);
        assert_eq!(tronquee[0].1, "carol");
    }
}
