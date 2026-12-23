// ANSSI 0.1.2 : exception localisée à ce fichier (gouvernance — tranches/
// casts bornés par construction) ; réécriture TryFrom/.get() en 0.2.0.
// Le reste du crate est sous gate.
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
use rusqlite::params;
use serde::Serialize;

use crate::Index;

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
}

#[derive(Debug, Clone, Serialize)]
pub struct ReviewRow {
    pub id: String,
    pub title: String,
    pub status: String,
    pub revision: u32,
    pub open_threads: usize,
    pub last_activity: Option<String>,
    pub approvals: usize,
}

impl Index {
    pub fn add_comment(&self, item: &str, author: &str, body: &str, parent: Option<i64>) -> Result<i64> {
        if body.trim().is_empty() {
            anyhow::bail!("a comment cannot be empty");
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
        let flat: Vec<Comment> = rows.filter_map(|r| r.ok()).collect();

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
        let mut stmt = self.conn.prepare(
            "SELECT actor, meaning, revision, at FROM approvals WHERE item_id = ?1 ORDER BY uid DESC",
        )?;
        let rows = stmt.query_map(params![item], |r| {
            Ok(Approval {
                actor: r.get(0)?,
                meaning: r.get(1)?,
                revision: r.get::<_, i64>(2)? as u32,
                at: r.get(3)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn approve(&self, item: &str, actor: &str, meaning: &str, revision: u32) -> Result<()> {
        self.conn.execute(
            "INSERT INTO approvals(item_id, actor, meaning, revision, at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(item_id, actor, revision, meaning) DO NOTHING",
            params![item, actor, meaning, revision as i64, now_ms()],
        )?;
        self.conn.execute(
            "INSERT INTO audit(at, actor, action, item_id, detail) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![now_ms(), actor, meaning, item, format!("revision {revision}")],
        )?;
        Ok(())
    }

    /// The approval center: artefacts with open discussions or recent decisions.
    pub fn review_queue(&self, limit: usize) -> Result<Vec<ReviewRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT i.id, i.title, i.status, i.revision,
                    (SELECT COUNT(*) FROM comments c WHERE c.item_id = i.id AND c.resolved = 0 AND c.parent_uid IS NULL),
                    (SELECT MAX(c.created_at) FROM comments c WHERE c.item_id = i.id),
                    (SELECT COUNT(*) FROM approvals a WHERE a.item_id = i.id)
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
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    #[allow(clippy::type_complexity)] // tuple plat consommé tel quel par le CLI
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
