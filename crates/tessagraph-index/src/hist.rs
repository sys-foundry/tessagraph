// ANSSI 0.1.2 : exception localisée à ce fichier (historique révisions —
// casts d'horodatage et tranches bornés par construction) ; réécriture
// TryFrom/.get() en 0.2.0. Le reste du crate est sous gate.
#![allow(
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]
//! Revision history and field-level diffs.
//!
//! Every write records what changed, field by field, plus a body snapshot per
//! revision. That is enough to:
//! * show a per-field history in the UI;
//! * diff two arbitrary revisions (fields + body);
//! * merge concurrent edits field by field, because each field carries the
//!   revision at which it last changed.

use anyhow::Result;
use rusqlite::params;
use std::collections::BTreeMap;

use tessagraph_core::doclib::{Collection, Document};
use tessagraph_core::history::{self, Delta, DiffLine};
use tessagraph_core::model::WorkItem;

use crate::Index;

impl Index {
    /// Record a creation: every field appears once, at revision 1.
    pub fn record_create(&mut self, item: &WorkItem, actor: &str) -> Result<()> {
        let empty = WorkItem::new(&item.id, item.kind, "");
        self.record_change(&empty, item, actor)
    }

    /// Record the delta between two states. `after.revision` is the new revision.
    pub fn record_change(&mut self, before: &WorkItem, after: &WorkItem, actor: &str) -> Result<()> {
        let uid = self.uid_of(&after.id)?;
        let at = now();
        let tx = self.conn.transaction()?;

        tx.execute(
            "INSERT INTO revisions(uid, revision, at, actor, body, hash)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(uid, revision) DO UPDATE SET body = excluded.body",
            params![
                uid,
                after.revision as i64,
                at,
                actor,
                after.body,
                sha(&after.body)
            ],
        )?;

        let deltas: Vec<Delta> = if before.revision == 0 {
            // Creation: describe the initial values as additions.
            let mut out = vec![Delta::Title {
                from: String::new(),
                to: after.title.clone(),
            }];
            if !after.owner.is_empty() {
                out.push(Delta::Owner {
                    from: String::new(),
                    to: after.owner.clone(),
                });
            }
            if !after.doc.is_empty() {
                out.push(Delta::Doc {
                    from: String::new(),
                    to: after.doc.clone(),
                });
            }
            if !after.section.is_empty() {
                out.push(Delta::Section {
                    from: String::new(),
                    to: after.section.clone(),
                });
            }
            for (k, v) in &after.attrs {
                out.push(Delta::Attr {
                    key: k.clone(),
                    from: None,
                    to: Some(v.clone()),
                });
            }
            for l in &after.links {
                out.push(Delta::Link {
                    rel: l.rel.clone(),
                    to: l.to.clone(),
                    added: true,
                });
            }
            if !after.body.trim().is_empty() {
                out.push(Delta::Body {
                    added: after.body.lines().count(),
                    removed: 0,
                });
            }
            out
        } else {
            history::deltas(before, after)
        };

        for d in &deltas {
            tx.execute(
                "INSERT INTO fieldhist(uid, revision, at, actor, field, old, new, label)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    uid,
                    after.revision as i64,
                    at,
                    actor,
                    d.field(),
                    d.old(),
                    d.new(),
                    d.label()
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Last revision at which each field changed. The basis of field-level merge.
    pub fn field_revisions(&self, id: &str) -> Result<BTreeMap<String, u32>> {
        let uid = self.uid_of(id)?;
        let mut stmt = self
            .conn
            .prepare("SELECT field, MAX(revision) FROM fieldhist WHERE uid = ?1 GROUP BY field")?;
        let rows = stmt.query_map(params![uid], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u32))
        })?;
        let mut map = BTreeMap::new();
        for row in rows {
            let (f, rev) = row?;
            map.insert(f, rev);
        }
        Ok(map)
    }

    /// Revision list for the history panel: revision, date, actor, change count.
    pub fn revisions(&self, id: &str) -> Result<Vec<(u32, String, String, usize)>> {
        let uid = self.uid_of(id)?;
        let mut stmt = self.conn.prepare(
            "SELECT r.revision, r.at, r.actor,
                    (SELECT COUNT(*) FROM fieldhist f WHERE f.uid = r.uid AND f.revision = r.revision)
             FROM revisions r WHERE r.uid = ?1 ORDER BY r.revision DESC",
        )?;
        let rows = stmt.query_map(params![uid], |r| {
            Ok((
                r.get::<_, i64>(0)? as u32,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)? as usize,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Net field changes between two revisions, with their labels.
    pub fn diff_fields(&self, id: &str, from: u32, to: u32) -> Result<Vec<(String, String, String, String)>> {
        let uid = self.uid_of(id)?;
        let mut stmt = self.conn.prepare(
            "SELECT field, label, old, new FROM fieldhist
             WHERE uid = ?1 AND revision > ?2 AND revision <= ?3
             ORDER BY revision, rowid",
        )?;
        let rows = stmt.query_map(params![uid, from as i64, to as i64], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?;

        // Keep the oldest `old` and the newest `new` per field.
        let mut acc: BTreeMap<String, (String, String, String, String)> = BTreeMap::new();
        for row in rows {
            let (field, label, old, new) = row?;
            match acc.get_mut(&field) {
                Some(entry) => {
                    entry.3 = new;
                }
                None => {
                    acc.insert(field.clone(), (field, label, old, new));
                }
            }
        }
        Ok(acc.into_values().collect())
    }

    pub fn body_at(&self, id: &str, revision: u32) -> Result<Option<String>> {
        let uid = self.uid_of(id)?;
        let body: Option<String> = self
            .conn
            .query_row(
                "SELECT body FROM revisions WHERE uid = ?1 AND revision = ?2",
                params![uid, revision as i64],
                |r| r.get(0),
            )
            .ok();
        Ok(body)
    }

    /// Unified line diff of the body between two revisions.
    pub fn diff_body(&self, id: &str, from: u32, to: u32) -> Result<Vec<DiffLine>> {
        let before = self.body_at(id, from)?.unwrap_or_default();
        let after = self.body_at(id, to)?.unwrap_or_default();
        Ok(history::line_diff(&before, &after))
    }

    fn uid_of(&self, id: &str) -> Result<i64> {
        self.conn
            .query_row("SELECT uid FROM items WHERE id = ?1", params![id], |r| r.get(0))
            .map_err(|_| anyhow::anyhow!("no item `{id}` in the index"))
    }

    // ----------------------------------------------------- documents/collections

    pub fn record_doc(&mut self, doc: &Document, actor: &str) -> Result<()> {
        let at = now();
        let yaml = tessagraph_core::yaml::to_string(doc)?;
        self.conn.execute(
            "INSERT INTO docrev(doc_id, revision, at, actor, yaml, hash)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(doc_id, revision) DO UPDATE SET yaml = excluded.yaml",
            params![doc.id, doc.revision as i64, at, actor, yaml, sha(&yaml)],
        )?;
        Ok(())
    }

    pub fn record_collection(&mut self, c: &Collection, actor: &str) -> Result<()> {
        let at = now();
        let yaml = tessagraph_core::yaml::to_string(c)?;
        self.conn.execute(
            "INSERT INTO colrev(col_id, at, actor, yaml, hash)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![c.id, at, actor, yaml, sha(&yaml)],
        )?;
        Ok(())
    }

    pub fn doc_revisions(&self, doc_id: &str) -> Result<Vec<(u32, String, String)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT revision, at, actor FROM docrev WHERE doc_id = ?1 ORDER BY revision DESC")?;
        let rows = stmt.query_map(params![doc_id], |r| {
            Ok((
                r.get::<_, i64>(0)? as u32,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn doc_at(&self, doc_id: &str, rev: u32) -> Result<Option<Document>> {
        let yaml: Option<String> = self
            .conn
            .query_row(
                "SELECT yaml FROM docrev WHERE doc_id = ?1 AND revision = ?2",
                params![doc_id, rev as i64],
                |r| r.get(0),
            )
            .ok();
        match yaml {
            Some(y) => Ok(tessagraph_core::yaml::from_str(&y).ok()),
            None => Ok(None),
        }
    }

    pub fn doc_diff(&self, doc_id: &str, from: u32, to: u32) -> Result<history::StructureDelta> {
        let a = self.doc_at(doc_id, from)?;
        let b = self.doc_at(doc_id, to)?;
        match (a, b) {
            (Some(a), Some(b)) => Ok(history::document_delta(&a, &b)),
            _ => Ok(history::StructureDelta::default()),
        }
    }

    pub fn collection_snapshots(&self, col_id: &str) -> Result<Vec<(i64, String, String)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT uid, at, actor FROM colrev WHERE col_id = ?1 ORDER BY uid DESC")?;
        let rows = stmt.query_map(params![col_id], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn collection_at(&self, uid: i64) -> Result<Option<Collection>> {
        let yaml: Option<String> = self
            .conn
            .query_row("SELECT yaml FROM colrev WHERE uid = ?1", params![uid], |r| {
                r.get(0)
            })
            .ok();
        match yaml {
            Some(y) => Ok(tessagraph_core::yaml::from_str(&y).ok()),
            None => Ok(None),
        }
    }
}

fn now() -> String {
    // UNIX seconds: monotonic enough for history ordering, no dependency.
    format!(
        "{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    )
}

fn sha(text: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(text.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}
