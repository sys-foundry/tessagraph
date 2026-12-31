// ANSSI 0.1.2: exception scoped to this file (revision history —
// timestamp casts and slices bounded by construction); rewrite
// TryFrom/.get() in 0.2.0. The rest of the crate is under gate.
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

use tessagraph_core::digest::sha384;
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

        // The first change of an item known only from its file: keep the text it
        // replaces, or that revision could never be shown or compared again.
        if before.revision > 0 && before.revision < after.revision {
            tx.execute(
                "INSERT INTO revisions(uid, revision, at, actor, body, hash)
                 VALUES (?1, ?2, ?3, '', ?4, ?5)
                 ON CONFLICT(uid, revision) DO NOTHING",
                params![uid, before.revision as i64, at, before.body, sha384(&before.body)],
            )?;
        }

        tx.execute(
            "INSERT INTO revisions(uid, revision, at, actor, body, hash)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(uid, revision) DO UPDATE SET body = excluded.body, hash = excluded.hash",
            params![
                uid,
                after.revision as i64,
                at,
                actor,
                after.body,
                sha384(&after.body)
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
             ON CONFLICT(doc_id, revision) DO UPDATE SET yaml = excluded.yaml, hash = excluded.hash",
            params![doc.id, doc.revision as i64, at, actor, yaml, sha384(&yaml)],
        )?;
        Ok(())
    }

    pub fn record_collection(&mut self, c: &Collection, actor: &str) -> Result<()> {
        let at = now();
        let yaml = tessagraph_core::yaml::to_string(c)?;
        self.conn.execute(
            "INSERT INTO colrev(col_id, at, actor, yaml, hash)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![c.id, at, actor, yaml, sha384(&yaml)],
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

#[cfg(test)]
mod tests {
    use super::*;
    use tessagraph_core::model::{Kind, Status};

    fn racine_unique(nom: &str) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static COMPTEUR: AtomicUsize = AtomicUsize::new(0);
        let n = COMPTEUR.fetch_add(1, Ordering::SeqCst);
        let racine =
            std::env::temp_dir().join(format!("tessagraph-hist-{}-{}-{}", std::process::id(), n, nom));
        let _ = std::fs::remove_dir_all(&racine);
        std::fs::create_dir_all(&racine).unwrap();
        racine
    }

    /// History functions resolve the uid via the item id:
    /// an `items` row must exist before any recording.
    fn index_avec_item(nom: &str, id: &str) -> Index {
        let racine = racine_unique(nom);
        let idx = Index::open_memory(&racine).unwrap();
        idx.conn
            .execute(
                "INSERT INTO items(id, kind, title, status, revision, owner, doc, section, path, size, mtime, hash, body)
                 VALUES (?1, 'requirement', '', 'draft', 1, '', '', '', ?2, 0, 0, '', '')",
                params![id, format!("items/{id}.md")],
            )
            .unwrap();
        idx
    }

    fn item(id: &str, titre: &str, rev: u32) -> WorkItem {
        let mut it = WorkItem::new(id, Kind::Requirement(), titre);
        it.revision = rev;
        it
    }

    #[test]
    fn creation_enregistre_les_champs_initiaux() {
        let mut idx = index_avec_item("creation", "REQ-0001");
        let mut it = item("REQ-0001", "Braking", 1);
        it.owner = "alice".into();
        it.attrs.insert("priority".into(), "must".into());
        it.body = "ligne un\nligne deux".into();
        idx.record_create(&it, "system").unwrap();

        // revision list: one entry, 4 field changes
        // (title, owner, priority attribute, body)
        let revs = idx.revisions("REQ-0001").unwrap();
        assert_eq!(revs.len(), 1);
        assert_eq!(revs[0].0, 1);
        assert_eq!(revs[0].2, "system");
        assert_eq!(revs[0].3, 4);

        // latest change revision per field
        let fr = idx.field_revisions("REQ-0001").unwrap();
        assert_eq!(fr.get("title"), Some(&1));
        assert_eq!(fr.get("owner"), Some(&1));
        assert_eq!(fr.get("attr:priority"), Some(&1));
        assert_eq!(fr.get("status"), None); // unchanged → absent

        // body snapshot at revision 1, absent elsewhere
        assert_eq!(
            idx.body_at("REQ-0001", 1).unwrap().as_deref(),
            Some("ligne un\nligne deux")
        );
        assert!(idx.body_at("REQ-0001", 5).unwrap().is_none());
    }

    #[test]
    fn changement_enregistre_delta_par_champ_et_diff() {
        let mut idx = index_avec_item("delta", "REQ-0001");
        let avant = item("REQ-0001", "Braking", 1);
        idx.record_create(&avant, "alice").unwrap();

        let mut apres = item("REQ-0001", "Reinforced braking", 2);
        apres.status = Status::InReview;
        apres.body = "nouveau corps".into();
        idx.record_change(&avant, &apres, "bob").unwrap();

        // revisions in DESC order, #2 carries 3 changes (title, status, body)
        let revs = idx.revisions("REQ-0001").unwrap();
        assert_eq!(revs.len(), 2);
        assert_eq!(revs[0].0, 2);
        assert_eq!(revs[0].2, "bob");
        assert_eq!(revs[0].3, 3);
        assert_eq!(revs[1].0, 1);

        // clean diff between revisions 1 and 2: old/new kept per field
        let diffs = idx.diff_fields("REQ-0001", 1, 2).unwrap();
        let titre = diffs.iter().find(|d| d.0 == "title").unwrap();
        assert_eq!(titre.1, "title"); // delta label
        assert_eq!(titre.2, "Braking");
        assert_eq!(titre.3, "Reinforced braking");
        let etat = diffs.iter().find(|d| d.0 == "status").unwrap();
        assert_eq!(etat.2, "draft");
        assert_eq!(etat.3, "in_review");
        assert!(diffs.iter().any(|d| d.0 == "body"));
    }

    #[test]
    fn diff_body_unifie_les_lignes_ajoutees_et_retirees() {
        let mut idx = index_avec_item("diff-body", "REQ-0001");
        let mut v1 = item("REQ-0001", "T", 1);
        v1.body = "ligne A\nligne B".into();
        idx.record_create(&v1, "alice").unwrap();
        let mut v2 = item("REQ-0001", "T", 2);
        v2.body = "ligne A\nligne C".into();
        idx.record_change(&v1, &v2, "bob").unwrap();

        let d = idx.diff_body("REQ-0001", 1, 2).unwrap();
        assert!(
            d.iter()
                .any(|l| matches!(l, DiffLine::Added(s) if s.contains("ligne C"))),
            "ligne C attendue en ajout : {d:?}"
        );
        assert!(
            d.iter()
                .any(|l| matches!(l, DiffLine::Removed(s) if s.contains("ligne B"))),
            "ligne B attendue en retrait : {d:?}"
        );
        assert!(d
            .iter()
            .any(|l| matches!(l, DiffLine::Same(s) if s.contains("ligne A"))));
    }

    #[test]
    fn objet_inconnu_produit_une_erreur() {
        let idx = index_avec_item("inconnu", "REQ-0001");
        // uid_of fails → history reports the item's absence
        assert!(idx.revisions("NOPE").is_err());
        assert!(idx.field_revisions("NOPE").is_err());
        assert!(idx.diff_fields("NOPE", 1, 2).is_err());
        // body_at on an unknown item: clean refusal (uid_of fails)
        assert!(idx.body_at("NOPE", 1).is_err());
        // diff_body on an unknown item: clean refusal or empty diff,
        // never a panic
        if let Ok(v) = idx.diff_body("NOPE", 1, 2) {
            assert!(v.is_empty());
        }
    }

    #[test]
    fn record_doc_conserve_les_revisions_et_le_yaml() {
        let mut idx = index_avec_item("record-doc", "REQ-0001");
        let doc1 = Document {
            id: "SRS".into(),
            title: "Specification".into(),
            template: String::new(),
            description: String::new(),
            sections: Vec::new(),
            release: None,
            revision: 1,
        };
        idx.record_doc(&doc1, "alice").unwrap();
        let mut doc2 = doc1.clone();
        doc2.revision = 2;
        doc2.title = "Specification v2".into();
        idx.record_doc(&doc2, "alice").unwrap();
        // same revision re-recorded: ignored (no duplicate,
        // the original actor is kept)
        idx.record_doc(&doc2, "bob").unwrap();

        let revs = idx.doc_revisions("SRS").unwrap();
        assert_eq!(revs.len(), 2);
        assert_eq!(revs[0].0, 2); // ordre DESC
                                  // conflict ignored: the original actor is kept
        assert_eq!(revs[0].2, "alice");
        assert_eq!(revs[1].0, 1);

        let doc = idx.doc_at("SRS", 1).unwrap().unwrap();
        assert_eq!(doc.title, "Specification");
        assert!(idx.doc_at("SRS", 9).unwrap().is_none());

        // recorded again with another content: the digest follows it
        doc2.title = "Specification v2, corrected".into();
        idx.record_doc(&doc2, "alice").unwrap();
        let (yaml, hash): (String, String) = idx
            .conn
            .query_row("SELECT yaml, hash FROM docrev WHERE revision = 2", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .unwrap();
        assert!(yaml.contains("corrected"));
        assert_eq!(hash, sha384(&yaml));

        // structural diff between two revisions: must never fail
        let delta = idx.doc_diff("SRS", 1, 2).unwrap();
        let _ = delta; // content dependent on history::document_delta
    }
}
