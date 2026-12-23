// ANSSI 0.1.2 : les tests des DTOs gardent le droit à unwrap/expect
// (crate sous gate stricte en production).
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
//! Contrats d'échange (DTO) partagés entre le serveur et les clients —
//! sérialisation identique des deux côtés (futur client WASM/Dioxus de
//! Tessagraph). Aucune dépendance hors `serde` : compilable en WASM.
//!
//! Parité : les noms de champs reprennent EXACTEMENT le JSON historique du
//! serveur (le frontend vanilla est gelé et lit ces champs) — vérifié par
//! les tests de parité de ce crate.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Lien de couverture : `rel` (covers, deviates, …) vers l'objet `to`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkDto {
    pub rel: String,
    pub to: String,
}

/// Un objet (exigence, cas de test…) tel qu'affiché dans une vue document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemDto {
    pub id: String,
    pub kind: String,
    pub kind_label: String,
    pub title: String,
    pub status: String,
    pub revision: u32,
    /// Nom composé (gabarit type-contexte-numéro) — identique à l'affichage UI.
    pub uid: String,
    pub context: String,
    pub owner: String,
    pub attrs: BTreeMap<String, String>,
    pub links: Vec<LinkDto>,
    /// v0.1.0 — objet issu d'une table CSV/TOML (`tables/`) : lecture seule.
    #[serde(default)]
    pub readonly: bool,
    pub body_html: String,
    pub body_md: String,
}

/// Groupe d'objets sous un même titre de section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SectionDto {
    pub name: String,
    pub items: Vec<ItemDto>,
}

/// Cartouche du document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocRefDto {
    pub id: String,
    pub title: String,
    /// v0.1.11 — document synthétisé (lecture seule côté UI).
    #[serde(default)]
    pub synthetic: bool,
}

/// Vue document complète (`GET /api/doc/{id}`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocViewDto {
    pub doc: DocRefDto,
    pub sections: Vec<SectionDto>,
    pub count: usize,
}

/// Analyse de traçabilité (`GET /api/trace/analysis`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraceAnalysisDto {
    pub nodes: usize,
    pub edges: usize,
    /// Composantes fortement connexes bouclées (cycles).
    pub cycles: Vec<Vec<String>>,
    /// Objets sans lien entrant.
    pub orphans: Vec<String>,
}

/// Une ligne d'impact : objet touché et sa profondeur depuis la source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImpactRowDto {
    pub id: String,
    pub depth: usize,
}

/// Analyse d'impact (`GET /api/trace/impact`) : amont (qui dépend de X) et
/// aval (ce que X couvre).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImpactDto {
    pub id: String,
    pub up: Vec<ImpactRowDto>,
    pub down: Vec<ImpactRowDto>,
}

/// Un résultat de recherche (`GET /api/search`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchHitDto {
    pub id: String,
    pub title: String,
    pub snippet: String,
    pub score: f32,
}

/// Réponse de recherche : liste de résultats.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchResultsDto {
    pub rows: Vec<SearchHitDto>,
}

/// Réponse d'un PATCH d'objet (`PATCH /api/item/{id}`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PatchOutcomeDto {
    pub ok: bool,
    pub id: String,
    pub revision: u32,
    pub applied: Vec<String>,
    pub conflicts: Vec<serde_json::Value>,
    /// Statut de l'objet après application — absent quand rien n'a changé
    /// (parité avec la branche « rien à changer » du JSON historique).
    /// `skip_serializing_if` sans `#[serde(default)]` casse l'aller-retour :
    /// le client ne pouvait pas désérialiser une réponse sans `status`
    /// (« missing field `status` ») et voyait échouer une sauvegarde réussie.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub status: String,
    /// Présent uniquement quand il n'y avait rien à changer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Demande d'approbation (`POST /api/approvals`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApprovalRequestDto {
    pub item: String,
    pub meaning: String,
    #[serde(default)]
    pub actor: String,
    #[serde(default)]
    pub revision: u32,
}

/// Ligne de la liste des bases de référence (`GET /api/baselines`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BaselineDto {
    pub name: String,
    pub created: String,
    /// Portée affichée (libellé de l'énumération du domaine).
    pub scope: String,
    pub items: usize,
    pub docs: usize,
    pub collections: usize,
    /// Révision VCS au moment de la baseline (vide si absente).
    pub vcs: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BaselinesDto {
    pub rows: Vec<BaselineDto>,
    pub total: usize,
}

/// Définition d'un attribut de document (docspec).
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

/// Une section émise par une partie du document (filtre de rangement).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SectionSpecDto {
    #[serde(default = "default_level")]
    pub level: u8,
    #[serde(default)]
    pub label: String,
    /// Texte exact ou préfixe finissant par `*`.
    #[serde(rename = "match")]
    pub matcher: String,
}

fn default_level() -> u8 {
    1
}

/// Une partie du document : front matter, corps numéroté, annexes.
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

/// Spécification d'un document (`GET/PUT /api/docspec/{id}`) — attributs
/// fortement typés (`attrs` reste une carte clé→valeur par nature, dont les
/// clés `export_control`/`confidentiality` alimentent le pied de page PDF).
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
    /// Surcharges de rendu par type d'objet.
    #[serde(default)]
    pub cards: BTreeMap<String, String>,
    /// État de cycle de vie du document (draft, in_review, approved, released).
    #[serde(default)]
    pub status: String,
}

/// Réponse de `POST /api/item` (création d'objet).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewItemIdDto {
    pub id: String,
}

/// Réponse de `PUT /api/docspec/{id}` (sauvegarde de la structure).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaveDocSpecDto {
    pub ok: bool,
    pub file: String,
    pub parts: usize,
    pub warnings: Vec<String>,
}

/// Réponse de `POST /api/baselines` (création d'une base de référence).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateBaselineDto {
    pub ok: bool,
    pub name: String,
    pub created: String,
    pub scope: String,
    pub items: usize,
}

/// Réponse de `POST /api/bulk-status` (application en masse).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BulkStatusDto {
    pub ok: bool,
    pub applied: usize,
    pub skipped: Vec<String>,
}

/// Une ligne de la grille (`GET /api/items`) — miroir de la ligne d'index.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GridItemDto {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub status: String,
    pub revision: u32,
    pub owner: String,
    pub doc: String,
    pub section: String,
    pub attrs: BTreeMap<String, String>,
    pub links: Vec<LinkDto>,
    /// v0.1.0 — objet issu d'une table CSV/TOML (`tables/`) : lecture seule.
    #[serde(default)]
    pub readonly: bool,
}

/// Réponse de la grille : lignes de la page + total tous filtres confondus.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GridItemsDto {
    pub total: usize,
    pub items: Vec<GridItemDto>,
}

/// Un objet complet (`GET /api/item/{id}`) : la ligne d'index avec son corps
/// markdown et son rendu HTML (vide quand la vue ne le demande pas).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemFullDto {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub status: String,
    pub revision: u32,
    pub owner: String,
    pub doc: String,
    pub section: String,
    pub attrs: BTreeMap<String, String>,
    pub links: Vec<LinkDto>,
    /// v0.1.0 — objet issu d'une table CSV/TOML (`tables/`) : lecture seule.
    #[serde(default)]
    pub readonly: bool,
    pub body_md: String,
    pub body_html: String,
}

/// Réponse de `POST /api/comments` (ajout d'un commentaire).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AddCommentDto {
    pub ok: bool,
    pub uid: i64,
}

/// Réponse de `POST /api/baselines/{name}/verify` (dérive détectée).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VerifyBaselineDto {
    pub name: String,
    pub intact: bool,
    pub drift: Vec<String>,
    pub checked: usize,
}

/// Une collection d'objets (`GET /api/collections`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CollectionDto {
    pub id: String,
    pub title: String,
    pub description: String,
    pub members: usize,
    pub released: bool,
}

/// Réponse de la liste des collections.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CollectionsDto {
    pub rows: Vec<CollectionDto>,
    pub total: usize,
}

/// Cartouche document renvoyé par docspec et le bootstrap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocInfoDto {
    pub id: String,
    pub title: String,
    pub kinds: Vec<String>,
    pub template: String,
    /// v0.1.11 — document synthétisé par le serveur (ex. matrice de
    /// traçabilité) : l'UI le traite en lecture seule.
    #[serde(default)]
    pub synthetic: bool,
}

/// Vue docspec complète (`GET /api/docspec/{id}`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DocSpecViewDto {
    pub spec: DocSpecDto,
    pub doc: DocInfoDto,
    pub available_sections: Vec<String>,
    pub customised: bool,
    pub defaults: Vec<DocAttrDto>,
}

/// Un fil de commentaires (`GET /api/comments`), récursif sur `replies`.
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

/// Une approbation enregistrée.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApprovalDto {
    pub actor: String,
    pub meaning: String,
    pub revision: u32,
    pub at: String,
}

/// Vue commentaires/approbations d'un objet (`GET /api/comments/{id}`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommentsDto {
    pub id: String,
    pub revision: i64,
    pub threads: Vec<CommentDto>,
    pub approvals: Vec<ApprovalDto>,
}

/// Une relation de traçabilité du schéma projet (section `links:` du
/// `config.yaml`) — vocabulaire typé pour le contrôle « Lier A → B ».
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkRelDto {
    pub rel: String,
    pub from: String,
    pub to: String,
}

/// Vocabulaire de liens du projet (`GET /api/linkrels`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkRelsDto {
    pub rows: Vec<LinkRelDto>,
    pub total: usize,
}

/// Une entrée de la liste `kinds` du bootstrap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BootstrapKindDto {
    pub kind: String,
    pub label: String,
    pub prefix: String,
    pub count: i64,
}

/// Identification du projet dans le bootstrap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectInfoDto {
    pub name: String,
    pub key: String,
}

/// Bootstrap (`GET /api/bootstrap`). Les agrégats de l'index (`attr_keys`,
/// `total`, `kind_counts`, `by_status`) restent des valeurs JSON opaques :
/// leurs formes appartiennent à l'index, pas au contrat.
/// v0.1.11 — liste des projets (mode multi-projets).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectDto {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub default: bool,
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
    // Les tests vérifient la parité JSON champ à champ via l'indexation
    // `v["attrs"][…]` — clés garanties par la construction ci-dessus.
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;

    #[test]
    fn item_dto_reprend_les_champs_du_json_historique() {
        let item = ItemDto {
            id: "REQ-0001".into(),
            kind: "requirement".into(),
            kind_label: "Requirement".into(),
            title: "Titre".into(),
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
        // Parité : le statut figure dans la réponse d'application effective…
        assert!(v.as_object().unwrap().contains_key("status"));
        // …mais disparaît quand rien n'a changé (JSON historique : le
        // handler pose alors note = Some et aucun statut).
        let out = PatchOutcomeDto {
            status: String::new(),
            note: Some("rien à changer".into()),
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
