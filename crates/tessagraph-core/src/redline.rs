//! Redline : diff sémantique entre deux états d'un document (baseline ou
//! révision jj/git), en préparation de la migration Tessagraph.
//!
//! Une baseline ne stocke pas le texte (empreintes SHA-256 seulement) : le
//! contenu d'un état se relit donc dans le VCS à la révision capturée
//! (`git show` / `jj file show`, en lecture seule — jamais de checkout).
//! Le diff lui-même est pur (`diff_snapshots`, sans I/O) : c'est lui qui est
//! couvert par les tests unitaires et que réutilisera le serveur Dioxus.

use crate::baseline;
use crate::doclib::Document;
use crate::model::WorkItem;
use crate::store::Project;
use crate::vcs::Backend;
use anyhow::{bail, Context, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Un état figé d'un document : ses objets et leur placement en sections.
#[derive(Debug, Clone)]
pub struct Snapshot {
    pub doc_id: String,
    pub doc_title: String,
    /// Objets appartenant au document, par identifiant interne.
    pub items: BTreeMap<String, WorkItem>,
    /// id d'objet -> titre de section (placement du document).
    pub placement: BTreeMap<String, String>,
}

/// Changement d'un champ structuré, rendu « avant → après » dans le PDF.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldChange {
    pub field: String,
    pub label: String,
    pub from: String,
    pub to: String,
}

/// Un objet modifié : champs touchés et/ou déplacé de section.
#[derive(Debug, Clone)]
pub struct ItemRedline {
    pub id: String,
    pub kind: String,
    pub title: String,
    /// (section d'origine, section de destination) — détection de placement.
    pub moved: Option<(String, String)>,
    pub fields: Vec<FieldChange>,
}

/// Résultat complet du diff sémantique d'un document entre deux états.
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
    /// Corps (avant, après) des objets dont le texte a changé — le balisage
    /// mot-à-mot est produit par `tessagraph-typst` (crate `similar`).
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

/// Tronque une révision VCS pour l'affichage (pas de tranches : les lints
/// interdisent l'indexation non vérifiée hors des crates legacy).
fn short_rev(rev: &str) -> String {
    rev.chars().take(10).collect()
}

/// Construit un snapshot à partir du document et des objets chargés, en
/// appliquant la règle d'appartenance du document (champ `doc` ou bloc placé).
fn snapshot_from_parts(doc: &Document, all_items: BTreeMap<String, WorkItem>) -> Snapshot {
    let mut placement: BTreeMap<String, String> = BTreeMap::new();
    for sec in &doc.sections {
        for id in &sec.items {
            placement.insert(id.clone(), sec.title.clone());
        }
    }
    let items: BTreeMap<String, WorkItem> = all_items
        .into_iter()
        .filter(|(id, item)| item.doc.eq_ignore_ascii_case(&doc.id) || placement.contains_key(id))
        .collect();
    Snapshot {
        doc_id: doc.id.clone(),
        doc_title: doc.title.clone(),
        items,
        placement,
    }
}

/// État courant (arbre de travail) : lecture directe du disque.
fn snapshot_worktree(root: &Path, doc_id: &str) -> Result<Snapshot> {
    let p = Project::load(root)?;
    let doc = Document::load(root, doc_id)?;
    Ok(snapshot_from_parts(&doc, p.items))
}

/// État à une révision VCS : relecture en lecture seule (`git show` /
/// `jj file show`), sans toucher l'arbre de travail.
pub(crate) fn snapshot_from_vcs(root: &Path, doc_id: &str, revision: &str) -> Result<Snapshot> {
    let backend = Backend::detect(root).with_context(|| {
        format!(
            "aucun dépôt jj/git sous {} : impossible de relire la révision `{revision}`",
            root.display()
        )
    })?;
    // v0.1.9 — le document peut vivre sous `.tessagraph/docs/` (layout
    // canonique) OU `.almcraft/docs/` (projets existants) dans la révision
    // cible : on tente les deux, sans jamais exiger les deux.
    let mut tried: Vec<String> = Vec::new();
    let mut doc_yaml: Option<String> = None;
    for dir in [crate::doclib::DOCS_DIR, ".almcraft/docs"] {
        let path = format!("{dir}/{doc_id}.yaml");
        match backend.show(root, revision, &path) {
            Some(text) => {
                doc_yaml = Some(text);
                break;
            }
            None => tried.push(path),
        }
    }
    let doc_yaml = doc_yaml.ok_or_else(|| {
        anyhow::anyhow!(
            "document `{doc_id}` absent de la révision `{revision}` (chemins tentés : {})",
            tried.join(", ")
        )
    })?;
    let doc: Document = crate::yaml::from_str(&doc_yaml)
        .with_context(|| format!("document `{doc_id}` invalide à la révision `{revision}`"))?;

    let mut all_items: BTreeMap<String, WorkItem> = BTreeMap::new();
    for path in backend.list_dir(root, revision, "items").unwrap_or_default() {
        if !path.ends_with(".md") {
            continue;
        }
        let text = backend
            .show(root, revision, &path)
            .with_context(|| format!("objet illisible à la révision `{revision}` : {path}"))?;
        let item = WorkItem::parse(&text)
            .with_context(|| format!("objet invalide à la révision `{revision}` : {path}"))?;
        all_items.insert(item.id.clone(), item);
    }
    Ok(snapshot_from_parts(&doc, all_items))
}

/// Résout une référence d'état : `worktree` (ou `@`), nom de baseline (relue à
/// la révision VCS capturée) ou révision VCS brute. Renvoie le snapshot et une
/// étiquette lisible pour le PDF.
pub fn snapshot_for(root: &Path, p: &Project, doc_id: &str, raw_ref: &str) -> Result<(Snapshot, String)> {
    let raw = raw_ref.trim();
    if raw.eq_ignore_ascii_case("worktree") || raw == "@" {
        return Ok((snapshot_worktree(root, doc_id)?, "arbre de travail".to_string()));
    }
    if let Ok(b) = baseline::load(p, raw) {
        let Some(vcs) = b.vcs else {
            bail!("la baseline `{raw}` n'a pas de révision VCS capturée : impossible d'en relire le contenu");
        };
        if vcs.dirty {
            bail!("la baseline `{raw}` a été capturée avec un arbre VCS modifié : les empreintes seules ne permettent pas d'en relire le texte — recrée la baseline sur un arbre propre");
        }
        let snap = snapshot_from_vcs(root, doc_id, &vcs.revision)?;
        return Ok((snap, format!("baseline {raw} ({})", short_rev(&vcs.revision))));
    }
    Ok((
        snapshot_from_vcs(root, doc_id, raw)?,
        format!("révision {}", short_rev(raw)),
    ))
}

/// Diff sémantique entre deux états d'un même document — pure, sans I/O.
///
/// Les champs couverts via `history::deltas` (titre, état, responsable,
/// document, section, attributs, liens) sont complétés par `revision` et
/// `context`, que l'historique ne trace pas ; le corps part dans `bodies`
/// pour le balisage mot-à-mot du moteur Typst.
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
                label: "révision".to_string(),
                from: item.revision.to_string(),
                to: newer.revision.to_string(),
            });
        }
        if item.context != newer.context {
            fields.push(FieldChange {
                field: "context".to_string(),
                label: "contexte".to_string(),
                from: item.context.clone(),
                to: newer.context.clone(),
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

    let sa: BTreeSet<String> = before
        .placement
        .values()
        .filter(|s| !s.is_empty())
        .cloned()
        .collect();
    let sb: BTreeSet<String> = after
        .placement
        .values()
        .filter(|s| !s.is_empty())
        .cloned()
        .collect();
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
            placement: placement
                .into_iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        }
    }

    #[test]
    fn diff_detects_added_removed_moved_and_fields() {
        let mut a1 = item("REQ-0001", "Freinage");
        a1.revision = 2;
        a1.context = "AEB".to_string();
        let mut b1 = item("REQ-0001", "Freinage d'urgence");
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
        let it = item("REQ-0001", "Freinage");
        let before = snap("Spec", vec![it.clone()], vec![("REQ-0001", "3.1 Fonctions")]);
        let after = snap("Spec", vec![it], vec![("REQ-0001", "3.1 Fonctions")]);
        let report = diff_snapshots("A", "B", &before, &after);
        assert!(report.is_empty());
    }

    #[test]
    fn body_change_goes_to_word_diff_not_fields() {
        let mut a = item("REQ-0001", "Freinage");
        a.body = "Ancien texte du corps.".to_string();
        let mut b = item("REQ-0001", "Freinage");
        b.body = "Nouveau texte du corps.".to_string();
        let before = snap("Spec", vec![a], vec![]);
        let after = snap("Spec", vec![b], vec![]);
        let report = diff_snapshots("A", "B", &before, &after);
        assert_eq!(report.changed.len(), 1);
        assert!(report.changed[0].fields.is_empty());
        let (old, new) = report.bodies.get("REQ-0001").unwrap();
        assert_eq!(old, "Ancien texte du corps.");
        assert_eq!(new, "Nouveau texte du corps.");
    }
}
