// ANSSI 0.1.2: DTO tests keep the right to unwrap/expect
// (crate under a strict gate in production).
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_possible_wrap
    )
)]
//! Exchange contracts (DTOs) shared between the server and the clients —
//! identical serialization on both sides (future WASM/Dioxus client of
//! Tessagraph). No dependency beyond `serde`: WASM-compilable.
//!
//! Parity: field names replicate EXACTLY the historical server JSON
//! (the vanilla frontend is frozen and reads those fields) — verified by
//! by this crate's parity tests.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Coverage link: `rel` (covers, deviates, …) toward item `to`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkDto {
    pub rel: String,
    pub to: String,
}

/// An item (requirement, test case…) as displayed in a document view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemDto {
    pub id: String,
    pub kind: String,
    pub kind_label: String,
    pub title: String,
    pub status: String,
    pub revision: u32,
    /// Composed name (kind-context-number template) — identical to the UI display.
    pub uid: String,
    pub context: String,
    pub owner: String,
    pub attrs: BTreeMap<String, String>,
    pub links: Vec<LinkDto>,
    /// v0.1.0 — item from a CSV/TOML table (`tables/`): read-only.
    #[serde(default)]
    pub readonly: bool,
    pub body_html: String,
    pub body_md: String,
}

/// Group of items under a single section title.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SectionDto {
    pub name: String,
    pub items: Vec<ItemDto>,
}

/// The document header block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocRefDto {
    pub id: String,
    pub title: String,
    /// v0.1.11 — synthesized document (read-only on the UI side).
    #[serde(default)]
    pub synthetic: bool,
}

/// Full document view (`GET /api/doc/{id}`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocViewDto {
    pub doc: DocRefDto,
    pub sections: Vec<SectionDto>,
    pub count: usize,
}

/// Traceability analysis (`GET /api/trace/analysis`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraceAnalysisDto {
    pub nodes: usize,
    pub edges: usize,
    /// Strongly connected components forming loops (cycles).
    pub cycles: Vec<Vec<String>>,
    /// Items with no inbound link.
    pub orphans: Vec<String>,
}

/// Size of the traceability analysis, without the identifiers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraceCountsDto {
    pub nodes: usize,
    pub edges: usize,
    pub cycles: usize,
    pub orphans: usize,
}

/// An item named in a traceability table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraceItemDto {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub status: String,
}

/// A row of the traceability table: an item, and those it is linked to, in
/// either direction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkedRowDto {
    #[serde(flatten)]
    pub item: TraceItemDto,
    pub linked: Vec<TraceItemDto>,
}

/// A page of the traceability table (`GET /api/trace/linked`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkedDto {
    /// Rows of all pages, for the filter that was asked.
    pub total: usize,
    /// Items without a neighbour of one of the kinds, whatever the filter.
    pub missing: usize,
    pub items: Vec<LinkedRowDto>,
}

/// An impact line: affected item and its depth from the source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImpactRowDto {
    pub id: String,
    pub depth: usize,
}

/// Impact analysis (`GET /api/trace/impact`): upstream (who depends on X) and
/// downstream (what X covers).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImpactDto {
    pub id: String,
    pub up: Vec<ImpactRowDto>,
    pub down: Vec<ImpactRowDto>,
}

/// A search result (`GET /api/search`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchHitDto {
    pub id: String,
    pub title: String,
    pub snippet: String,
    pub score: f32,
}

/// Search response: list of results.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchResultsDto {
    pub rows: Vec<SearchHitDto>,
}

/// Response to an item PATCH (`PATCH /api/item/{id}`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PatchOutcomeDto {
    pub ok: bool,
    pub id: String,
    pub revision: u32,
    pub applied: Vec<String>,
    pub conflicts: Vec<serde_json::Value>,
    /// Item status after application — absent when nothing changed
    /// (parity with the "nothing to change" branch of the historical JSON).
    /// `skip_serializing_if` without `#[serde(default)]` breaks the roundtrip:
    /// the client could not deserialize a response without `status`
    /// ("missing field `status`") and saw a successful save fail.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub status: String,
    /// Present only when there was nothing to change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Links of an item and what they are worth (`GET /api/links/state`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkStatesDto {
    pub id: String,
    pub rows: Vec<LinkStateDto>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkStateKind {
    Accepted,
    Changed,
    Unrecorded,
    Missing,
    Obsolete,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkStateDto {
    pub rel: String,
    pub to: String,
    pub state: LinkStateKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accepted_revision: Option<u32>,
    /// Revision and digest of the target now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
}

/// The target of a link was read again and the link still holds
/// (`POST /api/links/accept`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AcceptLinkDto {
    pub item: String,
    pub rel: String,
    pub to: String,
    /// `content` of the target (`ItemFullDto`), as it was read.
    pub seen: String,
    #[serde(default)]
    pub actor: String,
}

/// A decision on an item as it was read (`POST /api/approvals`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApprovalRequestDto {
    pub item: String,
    pub meaning: String,
    #[serde(default)]
    pub actor: String,
    /// `content` of the item (`ItemFullDto`), as it was read. Refused when it is
    /// not the present one.
    pub seen: String,
}

/// Baseline list row (`GET /api/baselines`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BaselineDto {
    pub name: String,
    pub created: String,
    /// Displayed scope (domain enum label).
    pub scope: String,
    pub items: usize,
    pub docs: usize,
    pub collections: usize,
    /// VCS revision at baseline time (empty if absent).
    pub vcs: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BaselinesDto {
    pub rows: Vec<BaselineDto>,
    pub total: usize,
}

/// Document attribute definition (docspec).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocAttrDto {
    pub id: String,
    pub label: String,
    /// Type d'attribut (text, …).
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub options: Vec<String>,
    #[serde(default)]
    pub default: String,
    #[serde(default)]
    pub help: String,
}

/// A section emitted by a part of the document (bucketing filter).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SectionSpecDto {
    #[serde(default = "default_level")]
    pub level: u8,
    #[serde(default)]
    pub label: String,
    /// Exact text or a prefix ending with `*`.
    #[serde(rename = "match")]
    pub matcher: String,
}

fn default_level() -> u8 {
    1
}

/// A part of the document: front matter, numbered body, appendices.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartSpecDto {
    pub id: String,
    pub label: String,
    /// `none`, `decimal` ou `appendix`.
    #[serde(default)]
    pub numbering: String,
    #[serde(default)]
    pub page_prefix: String,
    #[serde(default)]
    pub letter: String,
    #[serde(default = "default_true")]
    pub page_break: bool,
    #[serde(default)]
    pub sections: Vec<SectionSpecDto>,
}

fn default_true() -> bool {
    true
}

/// Document specification (`GET/PUT /api/docspec/{id}`) — strongly
/// typed attributes (`attrs` remains a key→value map by nature, whose
/// `export_control`/`confidentiality` keys feed the PDF footer).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocSpecDto {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub template: String,
    #[serde(default)]
    pub attrs: BTreeMap<String, String>,
    #[serde(default)]
    pub attr_defs: Vec<DocAttrDto>,
    #[serde(default)]
    pub parts: Vec<PartSpecDto>,
    /// Render overrides per item kind.
    #[serde(default)]
    pub cards: BTreeMap<String, String>,
    /// Document lifecycle state (draft, in_review, approved, released).
    #[serde(default)]
    pub status: String,
}

/// Response to `POST /api/item` (item creation).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewItemIdDto {
    pub id: String,
}

/// Response to `PUT /api/docspec/{id}` (structure save).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaveDocSpecDto {
    pub ok: bool,
    pub file: String,
    pub parts: usize,
    pub warnings: Vec<String>,
}

/// Response to `POST /api/baselines` (baseline creation).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateBaselineDto {
    pub ok: bool,
    pub name: String,
    pub created: String,
    pub scope: String,
    pub items: usize,
}

/// Response to `POST /api/bulk-status` (bulk application).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BulkStatusDto {
    pub ok: bool,
    pub applied: usize,
    pub skipped: Vec<String>,
}

/// A grid row (`GET /api/items`) — mirror of the index row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GridItemDto {
    pub id: String,
    /// Composite identifier (`type-context-number`), as in the exported PDF.
    #[serde(default)]
    pub uid: String,
    pub kind: String,
    pub title: String,
    pub status: String,
    pub revision: u32,
    pub owner: String,
    pub doc: String,
    pub section: String,
    /// Identifier context of the item (`AEB`, `MUT`…).
    #[serde(default)]
    pub context: String,
    pub attrs: BTreeMap<String, String>,
    pub links: Vec<LinkDto>,
    /// v0.1.0 — item from a CSV/TOML table (`tables/`): read-only.
    #[serde(default)]
    pub readonly: bool,
    /// Statement, only on request (`?bodies=1`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body_md: Option<String>,
}

/// Grid response: page rows + total across all filters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GridItemsDto {
    pub total: usize,
    pub items: Vec<GridItemDto>,
}

/// A full item (`GET /api/item/{id}`): the index row with its markdown
/// body and its HTML render (empty when the view does not ask for it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemFullDto {
    pub id: String,
    /// Composite identifier (`type-context-number`), as in the exported PDF.
    #[serde(default)]
    pub uid: String,
    pub kind: String,
    pub title: String,
    pub status: String,
    pub revision: u32,
    pub owner: String,
    pub doc: String,
    pub section: String,
    /// Identifier context of the item (`AEB`, `MUT`…).
    #[serde(default)]
    pub context: String,
    pub attrs: BTreeMap<String, String>,
    pub links: Vec<LinkDto>,
    /// v0.1.0 — item from a CSV/TOML table (`tables/`): read-only.
    #[serde(default)]
    pub readonly: bool,
    pub body_md: String,
    pub body_html: String,
    /// Revision and digest of this content, to send back as `seen` with a
    /// decision or the acceptance of a link.
    #[serde(default)]
    pub content: String,
}

/// Response to `POST /api/comments` (adding a comment).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AddCommentDto {
    pub ok: bool,
    pub uid: i64,
}

/// Response to `POST /api/baselines/{name}/verify` (drift detected).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerifyBaselineDto {
    pub name: String,
    pub intact: bool,
    pub drift: Vec<String>,
    pub checked: usize,
}

/// A collection of items (`GET /api/collections`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CollectionDto {
    pub id: String,
    pub title: String,
    pub description: String,
    pub members: usize,
    pub released: bool,
}

/// Collections list response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CollectionsDto {
    pub rows: Vec<CollectionDto>,
    pub total: usize,
}

/// Document header block returned by docspec and the bootstrap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocInfoDto {
    pub id: String,
    pub title: String,
    pub kinds: Vec<String>,
    pub template: String,
    /// v0.1.11 — document synthesized by the server (e.g. traceability
    /// matrix): the UI treats it as read-only.
    #[serde(default)]
    pub synthetic: bool,
}

/// Full docspec view (`GET /api/docspec/{id}`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocSpecViewDto {
    pub spec: DocSpecDto,
    pub doc: DocInfoDto,
    pub available_sections: Vec<String>,
    pub customised: bool,
    pub defaults: Vec<DocAttrDto>,
}

/// A comment thread (`GET /api/comments`), recursive over `replies`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommentDto {
    pub uid: i64,
    pub item: String,
    pub parent: Option<i64>,
    pub author: String,
    pub body: String,
    pub at: String,
    pub resolved: bool,
    pub replies: Vec<CommentDto>,
}

/// A recorded approval.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApprovalDto {
    pub actor: String,
    pub meaning: String,
    pub revision: u32,
    pub at: String,
    /// Revision and digest of the text decided on, `r4@sha384-…`.
    #[serde(default)]
    pub content: Option<String>,
}

/// Comments/approvals view of an item (`GET /api/comments/{id}`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommentsDto {
    pub id: String,
    pub revision: i64,
    pub threads: Vec<CommentDto>,
    pub approvals: Vec<ApprovalDto>,
}

/// A traceability relation of the project, from one type to another: typed vocabulary for the "Link A → B" control.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkRelDto {
    pub rel: String,
    /// Words shown.
    #[serde(default)]
    pub label: String,
    pub from: String,
    pub to: String,
}

/// Project link vocabulary (`GET /api/linkrels`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkRelsDto {
    pub rows: Vec<LinkRelDto>,
    pub total: usize,
}

/// An entry of the bootstrap's `kinds` list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BootstrapKindDto {
    pub kind: String,
    pub label: String,
    pub prefix: String,
    /// Name in the icon library; empty when none was chosen.
    pub icon: String,
    pub count: i64,
}

/// Project identification in the bootstrap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectInfoDto {
    pub name: String,
    pub key: String,
    /// Main colour of the interface, by name.
    #[serde(default)]
    pub accent: String,
}

/// Bootstrap (`GET /api/bootstrap`). The index aggregates (`attr_keys`,
/// `total`, `kind_counts`, `by_status`) stay opaque JSON values:
/// their shapes belong to the index, not the contract.
/// v0.1.11 — list of projects (multi-project mode).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectDto {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub default: bool,
    /// Role of the person who asks, when the server has accounts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectsDto {
    pub multi_project_mode: bool,
    pub default_id: String,
    pub projects: Vec<ProjectDto>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BootstrapDto {
    pub project: ProjectInfoDto,
    pub kinds: Vec<BootstrapKindDto>,
    pub statuses: Vec<String>,
    pub workflow: BTreeMap<String, Vec<String>>,
    pub docs: Vec<DocInfoDto>,
    pub attr_keys: serde_json::Value,
    pub total: serde_json::Value,
    pub kind_counts: serde_json::Value,
    pub by_status: serde_json::Value,
}

#[cfg(test)]
mod tests {
    // Tests verify JSON parity field by field via indexing
    // `v["attrs"][…]` — keys guaranteed by the construction above.
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;

    #[test]
    fn item_dto_reprend_les_champs_du_json_historique() {
        let item = ItemDto {
            id: "REQ-0001".into(),
            kind: "requirement".into(),
            kind_label: "Requirement".into(),
            title: "Title".into(),
            status: "draft".into(),
            revision: 2,
            uid: "REQ-0001".into(),
            context: "AEB".into(),
            owner: String::new(),
            attrs: BTreeMap::new(),
            links: vec![LinkDto {
                rel: "covers".into(),
                to: "ARC-0001".into(),
            }],
            readonly: false,
            body_html: "<p>x</p>".into(),
            body_md: "x".into(),
        };
        let v: serde_json::Value = serde_json::to_value(&item).unwrap();
        let mut keys: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(
            keys,
            [
                "attrs",
                "body_html",
                "body_md",
                "context",
                "id",
                "kind",
                "kind_label",
                "links",
                "owner",
                "readonly",
                "revision",
                "status",
                "title",
                "uid",
            ]
        );
    }

    #[test]
    fn patch_outcome_note_absente_quand_vide() {
        let out = PatchOutcomeDto {
            ok: true,
            id: "REQ-0001".into(),
            revision: 3,
            applied: vec!["title".into()],
            conflicts: vec![],
            status: "approved".into(),
            note: None,
        };
        let v: serde_json::Value = serde_json::to_value(&out).unwrap();
        assert!(!v.as_object().unwrap().contains_key("note"));
        // Parity: the status appears in the effective application response…
        assert!(v.as_object().unwrap().contains_key("status"));
        // …but disappears when nothing changed (historical JSON: the
        // handler then sets note = Some and no status).
        let out = PatchOutcomeDto {
            status: String::new(),
            note: Some("nothing to change".into()),
            ..out
        };
        let v: serde_json::Value = serde_json::to_value(&out).unwrap();
        assert!(!v.as_object().unwrap().contains_key("status"));
        assert!(v.as_object().unwrap().contains_key("note"));
    }

    #[test]
    fn doc_spec_attrs_attrape_export_control_et_confidentiality() {
        let mut attrs = BTreeMap::new();
        attrs.insert("export_control".to_string(), "EU dual-use".to_string());
        attrs.insert("confidentiality".to_string(), "Interne".to_string());
        let spec = DocSpecDto {
            id: "SRS".into(),
            title: "Exigences".into(),
            template: String::new(),
            attrs,
            attr_defs: vec![],
            parts: vec![PartSpecDto {
                id: "body".into(),
                label: "Corps".into(),
                numbering: "decimal".into(),
                page_prefix: String::new(),
                letter: String::new(),
                page_break: true,
                sections: vec![SectionSpecDto {
                    level: 2,
                    label: "Calibration".into(),
                    matcher: "Calib*".into(),
                }],
            }],
            cards: BTreeMap::new(),
            status: "draft".into(),
        };
        let v: serde_json::Value = serde_json::to_value(&spec).unwrap();
        assert_eq!(v["attrs"]["export_control"], "EU dual-use");
        assert_eq!(v["parts"][0]["sections"][0]["match"], "Calib*");
        assert_eq!(v["parts"][0]["page_break"], true);
    }
}
