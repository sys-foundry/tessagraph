//! Redline: semantic diff between two states of a document (baseline or
//! jj/git revision), in preparation for the Tessagraph migration.
//!
//! A baseline does not store the text (SHA-256 fingerprints only): the
//! a state's content is therefore re-read from the VCS at the captured revision
//! (`git show` / `jj file show`, read-only — never a checkout).
//! The diff itself is pure (`diff_snapshots`, no I/O): it is what the
//! unit tests cover and what the Dioxus server will reuse.

use crate::baseline;
use crate::config::Config;
use crate::doclib::Document;
use crate::model::WorkItem;
use crate::store::Project;
use crate::vcs::Backend;
use anyhow::{bail, Context, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// A frozen state of a document: its items and their section placement.
#[derive(Debug, Clone)]
pub struct Snapshot {
    pub doc_id: String,
    pub doc_title: String,
    /// Items belonging to the document, by internal identifier.
    pub items: BTreeMap<String, WorkItem>,
    /// item id -> section title (document placement).
    pub placement: BTreeMap<String, String>,
    /// Section titles, empty sections included.
    pub sections: Vec<String>,
}

/// Change of a structured field, rendered "before → after" in the PDF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldChange {
    pub field: String,
    pub label: String,
    pub from: String,
    pub to: String,
}

/// A modified item: touched fields and/or a section move.
#[derive(Debug, Clone)]
pub struct ItemRedline {
    pub id: String,
    pub kind: String,
    pub title: String,
    /// (origin section, destination section) — placement detection.
    pub moved: Option<(String, String)>,
    pub fields: Vec<FieldChange>,
}

/// Full result of a document's semantic diff between two states.
#[derive(Debug, Clone, Default)]
pub struct RedlineReport {
    pub doc_id: String,
    pub doc_title: String,
    pub from_label: String,
    pub to_label: String,
    pub added: Vec<WorkItem>,
    pub removed: Vec<WorkItem>,
    pub changed: Vec<ItemRedline>,
    pub sections_added: Vec<String>,
    pub sections_removed: Vec<String>,
    /// Body (before, after) of items whose text changed — word-level
    /// markup is produced by `tessagraph-typst` (`similar` crate).
    pub bodies: BTreeMap<String, (String, String)>,
}

impl RedlineReport {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty()
            && self.removed.is_empty()
            && self.changed.is_empty()
            && self.sections_added.is_empty()
            && self.sections_removed.is_empty()
    }

    pub fn total(&self) -> usize {
        self.added.len() + self.removed.len() + self.changed.len()
    }
}

/// Truncates a VCS revision for display (no slices: the lints
/// forbid unchecked indexing outside the legacy crates).
fn short_rev(rev: &str) -> String {
    rev.chars().take(10).collect()
}

/// Builds a snapshot from the document and loaded items. Membership follows
/// the project's own rule (`DocDef::holds`: `doc` field, else default routing
/// by kind) plus the blocks placed in the document.
fn snapshot_from_parts(doc: &Document, config: &Config, all_items: BTreeMap<String, WorkItem>) -> Snapshot {
    let mut placement: BTreeMap<String, String> = BTreeMap::new();
    for sec in &doc.sections {
        for id in &sec.items {
            placement.insert(id.clone(), sec.title.clone());
        }
    }
    let def = config.doc(&doc.id);
    let holds = |item: &WorkItem| match def {
        Some(def) => def.holds(item),
        None => item.doc.eq_ignore_ascii_case(&doc.id),
    };
    let items: BTreeMap<String, WorkItem> = all_items
        .into_iter()
        .filter(|(id, item)| holds(item) || placement.contains_key(id))
        .collect();
    Snapshot {
        doc_id: doc.id.clone(),
        doc_title: doc.title.clone(),
        items,
        placement,
        sections: doc.sections.iter().map(|s| s.title.clone()).collect(),
    }
}

/// Current state (working tree): read directly from disk.
fn snapshot_worktree(root: &Path, doc_id: &str) -> Result<Snapshot> {
    let p = Project::load(root)?;
    let doc = Document::load(root, doc_id)?;
    Ok(snapshot_from_parts(&doc, &p.config, p.items))
}

/// State at a VCS revision: read-only re-read (`git show` /
/// `jj file show`), without touching the working tree.
pub(crate) fn snapshot_from_vcs(root: &Path, doc_id: &str, revision: &str) -> Result<Snapshot> {
    let backend = Backend::detect(root).with_context(|| {
        format!(
            "no jj/git repository under {}: cannot re-read revision `{revision}`",
            root.display()
        )
    })?;
    // v0.1.9 — the document may live under `.tessagraph/docs/` (target
    // canonical) OR `.almcraft/docs/` (existing projects) at the revision
    // layout: both are tried, never both required.
    crate::docspec::check_doc_id(doc_id)?;
    let found = [crate::store::CONFIG_DIR, crate::store::LEGACY_CONFIG_DIR]
        .into_iter()
        .find_map(|dir| {
            Some((
                dir,
                backend.show(root, revision, &format!("{dir}/docs/{doc_id}.yaml"))?,
            ))
        });
    let Some((config_dir, doc_yaml)) = found else {
        bail!(
            "document `{doc_id}` missing from revision `{revision}` (paths tried: {}/docs, {}/docs)",
            crate::store::CONFIG_DIR,
            crate::store::LEGACY_CONFIG_DIR
        );
    };
    let doc: Document = crate::yaml::from_str(&doc_yaml)
        .with_context(|| format!("document `{doc_id}` invalid at revision `{revision}`"))?;
    // The routing rules in force at that revision, not today's.
    let config: Config = match backend.show(root, revision, &format!("{config_dir}/config.yaml")) {
        Some(text) => crate::yaml::from_str(&text)
            .with_context(|| format!("invalid configuration at revision `{revision}`"))?,
        None => Project::load(root)
            .map(|p| p.config)
            .unwrap_or_else(|_| crate::config::default_config("", "")),
    };

    let mut all_items: BTreeMap<String, WorkItem> = BTreeMap::new();
    for path in backend.list_dir(root, revision, "items").unwrap_or_default() {
        if !path.ends_with(".md") {
            continue;
        }
        let text = backend
            .show(root, revision, &path)
            .with_context(|| format!("unreadable item at revision `{revision}`: {path}"))?;
        let item = WorkItem::parse(&text)
            .with_context(|| format!("invalid item at revision `{revision}`: {path}"))?;
        all_items.insert(item.id.clone(), item);
    }
    for path in backend.list_dir(root, revision, "tables").unwrap_or_default() {
        if !crate::tables::is_table(&path) {
            continue;
        }
        let text = backend
            .show(root, revision, &path)
            .with_context(|| format!("unreadable table at revision `{revision}`: {path}"))?;
        for item in crate::tables::parse(&path, &text)
            .with_context(|| format!("invalid table at revision `{revision}`: {path}"))?
        {
            all_items.insert(item.id.clone(), item);
        }
    }
    Ok(snapshot_from_parts(&doc, &config, all_items))
}

/// Resolves a state reference: `worktree` (or `@`), a baseline name (re-read
/// at the captured VCS revision) or a raw VCS revision. Returns the snapshot
/// and a human-readable label for the PDF.
pub fn snapshot_for(root: &Path, p: &Project, doc_id: &str, raw_ref: &str) -> Result<(Snapshot, String)> {
    let raw = raw_ref.trim();
    if raw.eq_ignore_ascii_case("worktree") || raw == "@" {
        return Ok((snapshot_worktree(root, doc_id)?, "arbre de travail".to_string()));
    }
    if let Ok(b) = baseline::load(p, raw) {
        let Some(vcs) = b.vcs else {
            bail!("baseline `{raw}` has no captured VCS revision: its content cannot be re-read");
        };
        if vcs.dirty {
            bail!("baseline `{raw}` was captured with a dirty VCS tree: fingerprints alone cannot re-read its text — recreate the baseline on a clean tree");
        }
        let snap = snapshot_from_vcs(root, doc_id, &vcs.revision)?;
        return Ok((snap, format!("baseline {raw} ({})", short_rev(&vcs.revision))));
    }
    Ok((
        snapshot_from_vcs(root, doc_id, raw)?,
        format!("revision {}", short_rev(raw)),
    ))
}

/// Semantic diff between two states of the same document — pure, no I/O.
///
/// Fields covered via `history::deltas` (title, status, owner,
/// document, section, context, attributes, links) are completed by `revision`,
/// which history does not track; the body goes into `bodies`
/// for the word-level markup of the Typst engine.
pub fn diff_snapshots(
    from_label: &str,
    to_label: &str,
    before: &Snapshot,
    after: &Snapshot,
) -> RedlineReport {
    let mut report = RedlineReport {
        doc_id: before.doc_id.clone(),
        doc_title: before.doc_title.clone(),
        from_label: from_label.to_string(),
        to_label: to_label.to_string(),
        ..Default::default()
    };

    for (id, item) in &after.items {
        if !before.items.contains_key(id) {
            report.added.push(item.clone());
        }
    }
    for (id, item) in &before.items {
        let Some(newer) = after.items.get(id) else {
            report.removed.push(item.clone());
            continue;
        };
        let mut fields: Vec<FieldChange> = Vec::new();
        let mut body_recorded = false;
        for d in crate::history::deltas(item, newer) {
            if matches!(d, crate::history::Delta::Body { .. }) {
                report
                    .bodies
                    .insert(id.clone(), (item.body.clone(), newer.body.clone()));
                body_recorded = true;
                continue;
            }
            fields.push(FieldChange {
                field: d.field(),
                label: d.label(),
                from: d.old(),
                to: d.new(),
            });
        }
        if item.revision != newer.revision {
            fields.push(FieldChange {
                field: "revision".to_string(),
                label: "revision".to_string(),
                from: item.revision.to_string(),
                to: newer.revision.to_string(),
            });
        }
        let pa = before.placement.get(id);
        let pb = after.placement.get(id);
        let moved = if pa != pb {
            Some((pa.cloned().unwrap_or_default(), pb.cloned().unwrap_or_default()))
        } else {
            None
        };
        if !fields.is_empty() || moved.is_some() || body_recorded {
            report.changed.push(ItemRedline {
                id: id.clone(),
                kind: newer.kind.to_string(),
                title: newer.title.clone(),
                moved,
                fields,
            });
        }
    }

    let titles =
        |s: &Snapshot| -> BTreeSet<String> { s.sections.iter().filter(|t| !t.is_empty()).cloned().collect() };
    let (sa, sb) = (titles(before), titles(after));
    report.sections_added = sb.difference(&sa).cloned().collect();
    report.sections_removed = sa.difference(&sb).cloned().collect();
    report
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::model::Kind;

    fn item(id: &str, title: &str) -> WorkItem {
        let mut it = WorkItem::new(id, Kind::Requirement(), title);
        it.doc = "SRS".to_string();
        it.body = format!("Corps de {id}.");
        it
    }

    fn snap(doc_title: &str, items: Vec<WorkItem>, placement: Vec<(&str, &str)>) -> Snapshot {
        Snapshot {
            doc_id: "SRS".to_string(),
            doc_title: doc_title.to_string(),
            items: items.into_iter().map(|i| (i.id.clone(), i)).collect(),
            sections: placement.iter().map(|(_, s)| s.to_string()).collect(),
            placement: placement
                .into_iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        }
    }

    #[test]
    fn an_empty_section_is_a_change() {
        let before = snap("Spec", vec![], vec![]);
        let mut after = snap("Spec", vec![], vec![]);
        after.sections.push("4 Annex".into());
        let report = diff_snapshots("A", "B", &before, &after);
        assert_eq!(report.sections_added, vec!["4 Annex"]);
    }

    #[test]
    fn diff_detects_added_removed_moved_and_fields() {
        let mut a1 = item("REQ-0001", "Braking");
        a1.revision = 2;
        a1.context = "AEB".to_string();
        let mut b1 = item("REQ-0001", "Emergency braking");
        b1.revision = 3;
        b1.context = "AEB2".to_string();

        let before = snap(
            "Spec",
            vec![a1.clone(), item("REQ-0002", "Essuie-glace")],
            vec![("REQ-0001", "3.1 Fonctions"), ("REQ-0002", "3.2 Confort")],
        );
        let after = snap(
            "Spec",
            vec![b1, item("REQ-0003", "Avertisseur")],
            vec![("REQ-0001", "3.2 Confort"), ("REQ-0003", "3.1 Fonctions")],
        );
        let report = diff_snapshots("A", "B", &before, &after);
        assert_eq!(report.added.len(), 1);
        assert_eq!(report.added[0].id, "REQ-0003");
        assert_eq!(report.removed.len(), 1);
        assert_eq!(report.removed[0].id, "REQ-0002");
        assert_eq!(report.changed.len(), 1);
        let ch = &report.changed[0];
        assert_eq!(ch.id, "REQ-0001");
        assert_eq!(ch.moved.as_ref().map(|m| m.0.as_str()), Some("3.1 Fonctions"));
        assert_eq!(ch.moved.as_ref().map(|m| m.1.as_str()), Some("3.2 Confort"));
        let fields: Vec<&str> = ch.fields.iter().map(|f| f.field.as_str()).collect();
        assert!(fields.contains(&"title"));
        assert!(fields.contains(&"revision"));
        assert!(fields.contains(&"context"));
        assert!(report.sections_added.iter().all(|s| s != "3.1 Fonctions"));
        assert!(report.sections_removed.is_empty());
        assert!(report.bodies.is_empty());
    }

    #[test]
    fn identical_states_produce_empty_report() {
        let it = item("REQ-0001", "Braking");
        let before = snap("Spec", vec![it.clone()], vec![("REQ-0001", "3.1 Fonctions")]);
        let after = snap("Spec", vec![it], vec![("REQ-0001", "3.1 Fonctions")]);
        let report = diff_snapshots("A", "B", &before, &after);
        assert!(report.is_empty());
    }

    #[test]
    fn body_change_goes_to_word_diff_not_fields() {
        let mut a = item("REQ-0001", "Braking");
        a.body = "Old body text.".to_string();
        let mut b = item("REQ-0001", "Braking");
        b.body = "New body text.".to_string();
        let before = snap("Spec", vec![a], vec![]);
        let after = snap("Spec", vec![b], vec![]);
        let report = diff_snapshots("A", "B", &before, &after);
        assert_eq!(report.changed.len(), 1);
        assert!(report.changed[0].fields.is_empty());
        let (old, new) = report.bodies.get("REQ-0001").unwrap();
        assert_eq!(old, "Old body text.");
        assert_eq!(new, "New body text.");
    }
}
