// ANSSI 0.1.2: exception scoped to this file (historical 2021 core) —
// field deltas computed from index pairs over zips of known lengths,
// bounded timestamp casts; `.get()`/`TryFrom` rewrite in
// 0.2.0. The rest of the crate is under strict gate.
#![allow(
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]
//! Field-level delta computation.
//!
//! Every write path (UI, CLI) compares the item *before* and *after* the change
//! and stores the resulting deltas. Everything else — history in the UI, diff
//! between two revisions, field-level merge — is derived from that one function.
//!
//! Keeping it pure (no storage, no I/O) is what makes it testable: the same
//! delta logic powers SQLite, PostgreSQL and the renderer.

use crate::doclib::{Collection, Document, Selection};
use crate::model::WorkItem;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Delta {
    Title {
        from: String,
        to: String,
    },
    Status {
        from: String,
        to: String,
    },
    Owner {
        from: String,
        to: String,
    },
    Doc {
        from: String,
        to: String,
    },
    Section {
        from: String,
        to: String,
    },
    Context {
        from: String,
        to: String,
    },
    Attr {
        key: String,
        from: Option<String>,
        to: Option<String>,
    },
    Link {
        rel: String,
        to: String,
        added: bool,
    },
    /// Somebody vouched for a link after its target changed, or the record of it
    /// was removed.
    Accepted {
        rel: String,
        to: String,
        from: Option<u32>,
        revision: Option<u32>,
    },
    Body {
        added: usize,
        removed: usize,
    },
}

impl Delta {
    /// Stable field key, used by the merge algorithm and the history table.
    pub fn field(&self) -> String {
        match self {
            Delta::Title { .. } => "title".into(),
            Delta::Status { .. } => "status".into(),
            Delta::Owner { .. } => "owner".into(),
            Delta::Doc { .. } => "doc".into(),
            Delta::Section { .. } => "section".into(),
            Delta::Context { .. } => "context".into(),
            Delta::Attr { key, .. } => format!("attr:{key}"),
            Delta::Link { rel, to, .. } => format!("link:{rel}->{to}"),
            Delta::Accepted { rel, to, .. } => format!("accepted:{rel}->{to}"),
            Delta::Body { .. } => "body".into(),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Delta::Title { .. } => "title".into(),
            Delta::Status { .. } => "status".into(),
            Delta::Owner { .. } => "responsable".into(),
            Delta::Doc { .. } => "document".into(),
            Delta::Section { .. } => "section".into(),
            Delta::Context { .. } => "contexte".into(),
            Delta::Attr { key, .. } => format!("attribut {key}"),
            Delta::Link { rel, to, added } => {
                format!("lien {rel} {} {to}", if *added { "+" } else { "−" })
            }
            Delta::Accepted {
                rel, to, revision, ..
            } => match revision {
                Some(revision) => format!("{rel} {to}: revision {revision} accepted"),
                None => format!("{rel} {to}: no longer checked"),
            },
            Delta::Body { added, removed } => format!("corps (+{added} / −{removed})"),
        }
    }

    pub fn old(&self) -> String {
        match self {
            Delta::Title { from, .. }
            | Delta::Status { from, .. }
            | Delta::Owner { from, .. }
            | Delta::Doc { from, .. }
            | Delta::Section { from, .. }
            | Delta::Context { from, .. } => from.clone(),
            Delta::Attr { from, .. } => from.clone().unwrap_or_default(),
            Delta::Link { added: false, .. } => "present".into(),
            Delta::Link { .. } => String::new(),
            Delta::Accepted { from, .. } => from.map(|r| format!("r{r}")).unwrap_or_default(),
            Delta::Body { .. } => String::new(),
        }
    }

    // History API: `new` returns the delta's target value (a string).
    #[allow(clippy::new_ret_no_self)]
    pub fn new(&self) -> String {
        match self {
            Delta::Title { to, .. }
            | Delta::Status { to, .. }
            | Delta::Owner { to, .. }
            | Delta::Doc { to, .. }
            | Delta::Section { to, .. }
            | Delta::Context { to, .. } => to.clone(),
            Delta::Attr { to, .. } => to.clone().unwrap_or_default(),
            Delta::Link { added: true, .. } => "present".into(),
            Delta::Link { .. } => String::new(),
            Delta::Accepted { revision, .. } => revision.map(|r| format!("r{r}")).unwrap_or_default(),
            Delta::Body { .. } => String::new(),
        }
    }
}

/// All differences between two states of an artefact.
pub fn deltas(before: &WorkItem, after: &WorkItem) -> Vec<Delta> {
    let mut out = Vec::new();
    if before.title != after.title {
        out.push(Delta::Title {
            from: before.title.clone(),
            to: after.title.clone(),
        });
    }
    if before.status != after.status {
        out.push(Delta::Status {
            from: before.status.to_string(),
            to: after.status.to_string(),
        });
    }
    if before.owner != after.owner {
        out.push(Delta::Owner {
            from: before.owner.clone(),
            to: after.owner.clone(),
        });
    }
    if before.doc != after.doc {
        out.push(Delta::Doc {
            from: before.doc.clone(),
            to: after.doc.clone(),
        });
    }
    if before.section != after.section {
        out.push(Delta::Section {
            from: before.section.clone(),
            to: after.section.clone(),
        });
    }
    if before.context != after.context {
        out.push(Delta::Context {
            from: before.context.clone(),
            to: after.context.clone(),
        });
    }

    let keys: std::collections::BTreeSet<&String> = before.attrs.keys().chain(after.attrs.keys()).collect();
    for key in keys {
        let from = before.attrs.get(key).cloned();
        let to = after.attrs.get(key).cloned();
        if from != to {
            out.push(Delta::Attr {
                key: key.clone(),
                from,
                to,
            });
        }
    }

    for link in &after.links {
        let Some(old) = before.links.iter().find(|l| l.is(&link.rel, &link.to)) else {
            out.push(Delta::Link {
                rel: link.rel.clone(),
                to: link.to.clone(),
                added: true,
            });
            continue;
        };
        if link.accepted != old.accepted {
            out.push(Delta::Accepted {
                rel: link.rel.clone(),
                to: link.to.clone(),
                from: old.accepted.map(|a| a.revision),
                revision: link.accepted.map(|a| a.revision),
            });
        }
    }
    for link in &before.links {
        if !after.has_link(&link.rel, &link.to) {
            out.push(Delta::Link {
                rel: link.rel.clone(),
                to: link.to.clone(),
                added: false,
            });
        }
    }

    if before.body.trim() != after.body.trim() {
        let (added, removed) = line_diff_counts(&before.body, &after.body);
        out.push(Delta::Body { added, removed });
    }

    out
}

// ---------------------------------------------------------------------------
// Line diff (LCS)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffLine {
    Same(String),
    Added(String),
    Removed(String),
}

pub fn line_diff(a: &str, b: &str) -> Vec<DiffLine> {
    let av: Vec<&str> = a.lines().collect();
    let bv: Vec<&str> = b.lines().collect();
    let n = av.len();
    let m = bv.len();

    // Guard: the DP is O(n·m). Beyond ~4M cells, fall back to a coarse diff so
    // a huge body cannot freeze the editor.
    if n.saturating_mul(m) > 4_000_000 {
        let mut out: Vec<DiffLine> = av.iter().map(|l| DiffLine::Removed(l.to_string())).collect();
        out.extend(bv.iter().map(|l| DiffLine::Added(l.to_string())));
        return out;
    }

    // dp[i][j] = LCS length of av[i..], bv[j..]
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if av[i] == bv[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }

    let mut out = Vec::with_capacity(n + m);
    let (mut i, mut j) = (0usize, 0usize);
    while i < n && j < m {
        if av[i] == bv[j] {
            out.push(DiffLine::Same(av[i].to_string()));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            out.push(DiffLine::Removed(av[i].to_string()));
            i += 1;
        } else {
            out.push(DiffLine::Added(bv[j].to_string()));
            j += 1;
        }
    }
    while i < n {
        out.push(DiffLine::Removed(av[i].to_string()));
        i += 1;
    }
    while j < m {
        out.push(DiffLine::Added(bv[j].to_string()));
        j += 1;
    }
    out
}

pub fn line_diff_counts(a: &str, b: &str) -> (usize, usize) {
    let diff = line_diff(a, b);
    let added = diff.iter().filter(|d| matches!(d, DiffLine::Added(_))).count();
    let removed = diff.iter().filter(|d| matches!(d, DiffLine::Removed(_))).count();
    (added, removed)
}

// ---------------------------------------------------------------------------
// Structure diff: documents and collections
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StructureDelta {
    pub added: Vec<(String, String)>,
    pub removed: Vec<(String, String)>,
    pub moved: Vec<(String, String, String)>,
    pub meta: Vec<(String, String)>,
}

impl StructureDelta {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.moved.is_empty() && self.meta.is_empty()
    }

    pub fn total(&self) -> usize {
        self.added.len() + self.removed.len() + self.moved.len() + self.meta.len()
    }
}

/// Section of each block, by id: two sections may share a title.
fn placement(doc: &Document) -> BTreeMap<&str, &crate::doclib::Section> {
    doc.sections
        .iter()
        .flat_map(|s| s.items.iter().map(move |i| (i.as_str(), s)))
        .collect()
}

/// Blocks whose rank changed among those `before` and `after` both hold: the
/// fewest that have to move, the longest run already in order stays put.
fn reordered(before: &[String], after: &[String]) -> Vec<String> {
    let rank: BTreeMap<&str, usize> = after.iter().enumerate().map(|(i, id)| (id.as_str(), i)).collect();
    let ranks: Vec<usize> = before
        .iter()
        .filter_map(|id| rank.get(id.as_str()).copied())
        .collect();

    // Longest increasing subsequence: `ends` holds, for each length, the entry
    // of `chain` that ends the best run; `chain` links each entry to the one
    // before it.
    let mut ends: Vec<usize> = Vec::new();
    let mut chain: Vec<(usize, Option<usize>)> = Vec::with_capacity(ranks.len());
    for r in &ranks {
        let at = ends.partition_point(|e| chain.get(*e).is_some_and(|(end, _)| end < r));
        let previous = at.checked_sub(1).and_then(|i| ends.get(i)).copied();
        chain.push((*r, previous));
        match ends.get_mut(at) {
            Some(end) => *end = chain.len() - 1,
            None => ends.push(chain.len() - 1),
        }
    }
    let mut moved: std::collections::BTreeSet<usize> = ranks.into_iter().collect();
    let mut entry = ends.last().and_then(|e| chain.get(*e));
    while let Some((r, previous)) = entry {
        moved.remove(r);
        entry = previous.and_then(|p| chain.get(p));
    }
    moved.into_iter().filter_map(|r| after.get(r).cloned()).collect()
}

pub fn document_delta(before: &Document, after: &Document) -> StructureDelta {
    let mut delta = StructureDelta::default();
    let a = placement(before);
    let b = placement(after);

    for (item, section) in &b {
        match a.get(item) {
            None => delta.added.push((item.to_string(), section.title.clone())),
            Some(old) if old.id != section.id => {
                let name = |s: &crate::doclib::Section| {
                    if old.title == section.title {
                        format!("{} [{}]", s.title, s.id)
                    } else {
                        s.title.clone()
                    }
                };
                delta.moved.push((item.to_string(), name(old), name(section)));
            }
            _ => {}
        }
    }
    for section in &after.sections {
        let Some(old) = before.sections.iter().find(|s| s.id == section.id) else {
            continue;
        };
        if old.title != section.title {
            delta
                .meta
                .push((format!("section renamed: {}", old.title), section.title.clone()));
        }
        for id in reordered(&old.items, &section.items) {
            let rank = |s: &crate::doclib::Section| {
                let at = s.items.iter().position(|i| *i == id).unwrap_or(0) + 1;
                format!("{} (position {at})", s.title)
            };
            delta.moved.push((id.clone(), rank(old), rank(section)));
        }
    }
    for (item, section) in &a {
        if !b.contains_key(item) {
            delta.removed.push((item.to_string(), section.title.clone()));
        }
    }
    for section in &before.sections {
        if !after.sections.iter().any(|s| s.id == section.id) {
            delta
                .meta
                .push((format!("section removed: {}", section.title), String::new()));
        }
    }
    for section in &after.sections {
        if !before.sections.iter().any(|s| s.id == section.id) {
            delta
                .meta
                .push((format!("section added: {}", section.title), String::new()));
        }
    }
    if before.title != after.title {
        delta
            .meta
            .push((format!("title: {}", before.title), after.title.clone()));
    }
    delta
}

pub fn collection_delta(before: &Collection, after: &Collection) -> StructureDelta {
    let mut delta = StructureDelta::default();
    let a = member_set(before);
    let b = member_set(after);
    for id in &b {
        if !a.contains(id) {
            delta.added.push((id.clone(), String::new()));
        }
    }
    for id in &a {
        if !b.contains(id) {
            delta.removed.push((id.clone(), String::new()));
        }
    }
    if before.selection != after.selection {
        delta.meta.push((
            describe_selection(&before.selection),
            describe_selection(&after.selection),
        ));
    }
    if before.title != after.title {
        delta
            .meta
            .push((format!("title: {}", before.title), after.title.clone()));
    }
    delta
}

fn member_set(c: &Collection) -> Vec<String> {
    match &c.selection {
        Selection::Explicit { ids, .. } => {
            let mut v = ids.clone();
            v.sort();
            v.dedup();
            v
        }
        Selection::Query { .. } => Vec::new(),
    }
}

fn describe_selection(s: &Selection) -> String {
    match s {
        Selection::Explicit { ids, locked } => {
            format!(
                "frozen list of {} item(s){}",
                ids.len(),
                if *locked { ", locked" } else { "" }
            )
        }
        Selection::Query {
            kind,
            status,
            doc,
            attr,
            value,
        } => format!(
            "query: type={} status={} doc={} {}={}",
            kind.clone().unwrap_or_else(|| "*".into()),
            status.clone().unwrap_or_else(|| "*".into()),
            doc.clone().unwrap_or_else(|| "*".into()),
            attr.clone().unwrap_or_else(|| "*".into()),
            value.clone().unwrap_or_else(|| "*".into())
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Kind, Status};

    #[test]
    fn the_record_of_a_link_shows_when_it_moves_or_goes() {
        let target = WorkItem::new("TC-1", crate::model::Kind::Testcase(), "t");
        let mut without = WorkItem::new("REQ-1", crate::model::Kind::Requirement(), "t");
        without.add_link("verified_by", "TC-1");
        let mut with = without.clone();
        with.link_to("verified_by", &target);
        let shown = |a: &WorkItem, b: &WorkItem| {
            let all = deltas(a, b);
            assert_eq!(all.len(), 1);
            (all[0].old(), all[0].new(), all[0].label())
        };
        let text = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
        assert_eq!(
            shown(&without, &with),
            text("", "r1", "verified_by TC-1: revision 1 accepted")
        );
        assert_eq!(
            shown(&with, &without),
            text("r1", "", "verified_by TC-1: no longer checked")
        );
        assert!(deltas(&with, &with).is_empty());
    }

    #[test]
    fn a_context_change_is_recorded() {
        let before = WorkItem::new("REQ-1", crate::model::Kind::Requirement(), "t");
        let mut after = before.clone();
        after.context = "AEB".into();
        let d = deltas(&before, &after);
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].field().as_str(), d[0].new().as_str()), ("context", "AEB"));
    }

    #[test]
    fn reordering_and_same_title_moves_are_visible() {
        let doc = |sections: &[(&str, &[&str])]| -> Document {
            let mut d: Document = crate::yaml::from_str("id: D\ntitle: D\n").unwrap();
            for (id, items) in sections {
                let mut s = crate::doclib::Section::new(*id, "Same title");
                s.items = items.iter().map(|i| i.to_string()).collect();
                d.sections.push(s);
            }
            d
        };
        let before = doc(&[("s1", &["A", "B", "C"]), ("s2", &[])]);
        let d = document_delta(&before, &doc(&[("s1", &["C", "A", "B"]), ("s2", &[])]));
        assert_eq!(d.moved.len(), 1, "{d:?}");
        assert_eq!(d.moved[0].0, "C");
        let d = document_delta(&before, &doc(&[("s1", &["A", "C"]), ("s2", &["B"])]));
        assert_eq!(d.moved.len(), 1, "{d:?}");
        assert_eq!(d.moved[0].1, "Same title [s1]");
        assert!(document_delta(&before, &before).is_empty());

        let mut renamed = before.clone();
        renamed.sections[0].title = "New title".into();
        let d = document_delta(&before, &renamed);
        assert_eq!(
            d.meta,
            [("section renamed: Same title".to_string(), "New title".to_string())]
        );
        assert_eq!(d.total(), 1);

        // A large section: one move is one move.
        let ids: Vec<String> = (0..5000).map(|i| format!("REQ-{i:05}")).collect();
        let mut turned = ids.clone();
        turned.rotate_left(1);
        assert_eq!(reordered(&ids, &turned), ["REQ-00000"]);
        assert!(reordered(&ids, &ids).is_empty());
    }

    #[test]
    fn detects_scalar_changes() {
        let before = WorkItem::new("REQ-1", Kind::Requirement(), "A");
        let mut after = before.clone();
        after.title = "B".into();
        after.status = Status::InReview;
        after.owner = "team".into();
        let d = deltas(&before, &after);
        let fields: Vec<String> = d.iter().map(|x| x.field()).collect();
        assert!(fields.contains(&"title".to_string()));
        assert!(fields.contains(&"status".to_string()));
        assert!(fields.contains(&"owner".to_string()));
        assert_eq!(
            d.iter().find(|x| x.field() == "status").unwrap().new(),
            "in_review"
        );
    }

    #[test]
    fn detects_attribute_and_link_changes() {
        let mut before = WorkItem::new("REQ-1", Kind::Requirement(), "A");
        before.attrs.insert("priority".into(), "must".into());
        let mut after = before.clone();
        after.attrs.insert("priority".into(), "should".into());
        after.add_link("verified_by", "TC-1");
        let d = deltas(&before, &after);
        assert!(d.iter().any(|x| x.field() == "attr:priority"));
        assert!(d.iter().any(|x| x.field() == "link:verified_by->TC-1"));
    }

    #[test]
    fn identical_items_produce_no_delta() {
        let item = WorkItem::new("REQ-1", Kind::Requirement(), "A");
        assert!(deltas(&item, &item).is_empty());
    }

    #[test]
    fn line_diff_marks_additions_and_removals() {
        let a = "one\ntwo\nthree";
        let b = "one\nTWO\nthree\nfour";
        let diff = line_diff(a, b);
        assert!(diff.contains(&DiffLine::Removed("two".into())));
        assert!(diff.contains(&DiffLine::Added("TWO".into())));
        assert!(diff.contains(&DiffLine::Added("four".into())));
        assert!(diff.contains(&DiffLine::Same("one".into())));
        let (added, removed) = line_diff_counts(a, b);
        assert_eq!(added, 2);
        assert_eq!(removed, 1);
    }

    #[test]
    fn document_delta_tracks_movement() {
        use crate::doclib::{Document, Section};
        let mut before = Document {
            id: "SRS".into(),
            title: "S".into(),
            template: "spec".into(),
            description: String::new(),
            sections: vec![Section::new("a", "A"), Section::new("b", "B")],
            release: None,
            revision: 1,
        };
        before.sections[0].items = vec!["REQ-1".into()];
        before.sections[1].items = vec!["REQ-2".into()];
        let mut after = before.clone();
        after.place("REQ-1", "b", None);
        let d = document_delta(&before, &after);
        assert_eq!(d.moved.len(), 1);
        assert_eq!(d.moved[0].0, "REQ-1");
    }

    // -- ajout couverture : labels, old/new, deltas structurels, garde-fou LCS --

    #[test]
    fn labels_old_et_new_des_deltas() {
        let mut before = WorkItem::new("REQ-1", Kind::Requirement(), "A");
        before.attrs.insert("p".into(), "1".into());
        before.add_link("verified_by", "TC-1");
        let mut after = before.clone();
        after.attrs.remove("p");
        after.attrs.insert("q".into(), "2".into());
        after.remove_link("verified_by", "TC-1");
        after.add_link("verified_by", "TC-2");
        after.body = "ligne\n".into();
        let d = deltas(&before, &after);
        let attr_p = d.iter().find(|x| x.field() == "attr:p").unwrap();
        assert_eq!(attr_p.old(), "1");
        assert_eq!(attr_p.new(), "");
        assert_eq!(attr_p.label(), "attribut p");
        let attr_q = d.iter().find(|x| x.field() == "attr:q").unwrap();
        assert_eq!(attr_q.old(), "");
        assert_eq!(attr_q.new(), "2");
        let lien_retire = d.iter().find(|x| x.field() == "link:verified_by->TC-1").unwrap();
        assert_eq!(lien_retire.old(), "present");
        assert_eq!(lien_retire.new(), "");
        assert!(lien_retire.label().contains('−'));
        let lien_ajoute = d.iter().find(|x| x.field() == "link:verified_by->TC-2").unwrap();
        assert_eq!(lien_ajoute.new(), "present");
        assert!(lien_ajoute.label().contains('+'));
        let corps = d.iter().find(|x| x.field() == "body").unwrap();
        assert_eq!(corps.old(), "");
        assert_eq!(corps.new(), "");
        assert!(corps.label().contains('+'));
    }

    #[test]
    fn doc_et_section_font_partie_des_deltas() {
        let before = WorkItem::new("REQ-1", Kind::Requirement(), "A");
        let mut after = before.clone();
        after.doc = "SRS".into();
        after.section = "1 Intro".into();
        let d = deltas(&before, &after);
        assert!(d.iter().any(|x| x.field() == "doc" && x.new() == "SRS"));
        assert!(d.iter().any(|x| x.field() == "section" && x.old().is_empty()));
        assert_eq!(d.iter().find(|x| x.field() == "doc").unwrap().label(), "document");
    }

    #[test]
    fn line_diff_bascule_en_brut_sur_les_gros_corps() {
        // O(n·m) guard: beyond ~4M cells, coarse diff without DP
        let a = vec!["a"; 2100].join("\n");
        let b = vec!["b"; 2100].join("\n");
        let diff = line_diff(&a, &b);
        assert_eq!(diff.len(), 4200);
        assert!(diff
            .iter()
            .all(|d| matches!(d, DiffLine::Removed(_) | DiffLine::Added(_))));
    }

    #[test]
    fn structure_delta_vide_ou_pas() {
        let d = StructureDelta::default();
        assert!(d.is_empty());
        assert_eq!(d.total(), 0);
    }

    #[test]
    fn document_delta_signale_mouvements_sections_et_titre() {
        let mut before = Document {
            id: "SRS".into(),
            title: "Spec".into(),
            template: "spec".into(),
            description: String::new(),
            sections: vec![crate::doclib::Section::new("a", "Old")],
            release: None,
            revision: 1,
        };
        before.sections[0].items = vec!["REQ-1".into()];
        let mut after = before.clone();
        after.title = "Spec V2".into();
        after.sections[0].id = "b".into(); // section renamed → removed + added
        after.sections[0].title = "New".into();
        let d = document_delta(&before, &after);
        // REQ-1 moved from "Old" to "New" → moved
        assert_eq!(d.moved.len(), 1);
        assert!(d.meta.iter().any(|(k, _)| k.contains("section removed")));
        assert!(d.meta.iter().any(|(k, _)| k.contains("section added")));
        assert!(d.meta.iter().any(|(k, v)| k.contains("title") && v == "Spec V2"));
        assert!(!d.is_empty());
        assert_eq!(d.total(), 4);
    }

    #[test]
    fn collection_delta_signale_membres_selection_et_titre() {
        let before = Collection {
            id: "C1".into(),
            title: "Review".into(),
            description: String::new(),
            selection: Selection::Explicit {
                ids: vec!["REQ-2".into(), "REQ-1".into(), "REQ-1".into()],
                locked: false,
            },
            release: None,
        };
        let mut after = before.clone();
        after.title = "Review V2".into();
        after.selection = Selection::Explicit {
            ids: vec!["REQ-1".into(), "REQ-3".into()],
            locked: true,
        };
        let d = collection_delta(&before, &after);
        assert!(d.added.iter().any(|(id, _)| id == "REQ-3"));
        assert!(d.removed.iter().any(|(id, _)| id == "REQ-2"));
        assert!(d
            .meta
            .iter()
            .any(|(k, v)| k.contains("frozen list of 3") && v.contains("locked")));
        assert!(d
            .meta
            .iter()
            .any(|(k, v)| k.contains("title") && v == "Review V2"));
        // the selection passed as a live query is described
        let mut apres_requete = before.clone();
        apres_requete.selection = Selection::Query {
            kind: Some("risk".into()),
            status: None,
            doc: None,
            attr: None,
            value: None,
        };
        let d2 = collection_delta(&before, &apres_requete);
        assert!(d2
            .meta
            .iter()
            .any(|(k, v)| k.contains("frozen list") && v.contains("query") && v.contains("type=risk")));
    }

    // -- added coverage: query descriptions, line-diff edge cases --

    #[test]
    fn une_selection_requete_est_decrite_de_bout_en_bout() {
        let avant = Collection {
            id: "C1".into(),
            title: "T".into(),
            description: String::new(),
            selection: Selection::Query {
                kind: None,
                status: None,
                doc: None,
                attr: None,
                value: None,
            },
            release: None,
        };
        let mut apres = avant.clone();
        apres.selection = Selection::Query {
            kind: Some("risk".into()),
            status: Some("draft".into()),
            doc: Some("SRS".into()),
            attr: Some("priorite".into()),
            value: Some("must".into()),
        };
        let d = collection_delta(&avant, &apres);
        // a query freezes no member: only the description changes
        assert!(d.added.is_empty() && d.removed.is_empty());
        assert_eq!(d.meta.len(), 1);
        let (k, v) = &d.meta[0];
        assert!(
            k.contains("type=*") && k.contains("status=*") && k.contains("doc=*") && k.contains("*=*"),
            "{k}"
        );
        assert!(
            v.contains("type=risk")
                && v.contains("status=draft")
                && v.contains("doc=SRS")
                && v.contains("priorite=must"),
            "{v}"
        );
        // query → query: no member added or removed, a single meta
        let mut autre = avant.clone();
        autre.selection = Selection::Query {
            kind: Some("defect".into()),
            status: None,
            doc: None,
            attr: None,
            value: None,
        };
        let d2 = collection_delta(&autre, &apres);
        assert!(d2.added.is_empty() && d2.removed.is_empty());
        assert_eq!(d2.meta.len(), 1);
        assert!(!d2.is_empty());
        assert_eq!(d2.total(), 1);
    }

    #[test]
    fn le_corps_ne_bouge_que_son_texte_change_reellement() {
        let mut before = WorkItem::new("REQ-1", Kind::Requirement(), "A");
        before.body = "ligne\n  \n".into();
        let mut after = before.clone();
        after.body = "ligne\n".into(); // blanked empty lines don't count
        assert!(deltas(&before, &after).is_empty());
    }

    #[test]
    fn l_etat_du_delta_expose_ancien_et_nouveau() {
        let before = WorkItem::new("REQ-1", Kind::Requirement(), "A");
        let mut after = before.clone();
        after.status = Status::Approved;
        let d = deltas(&before, &after);
        let s = d.iter().find(|x| x.field() == "status").unwrap();
        assert_eq!(s.old(), "draft");
        assert_eq!(s.new(), "approved");
        assert_eq!(s.label(), "status");
    }

    #[test]
    fn line_diff_traite_les_cas_limites() {
        // suppression pure
        assert_eq!(
            line_diff("a\nb", ""),
            vec![DiffLine::Removed("a".into()), DiffLine::Removed("b".into())]
        );
        // ajout pur
        assert_eq!(line_diff("", "x"), vec![DiffLine::Added("x".into())]);
        // nothing on either side
        assert!(line_diff("", "").is_empty());
        let (ajoutes, retires) = line_diff_counts("a", "a\nb");
        assert_eq!((ajoutes, retires), (1, 0));
    }
}
