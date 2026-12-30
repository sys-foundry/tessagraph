//! Document types: the presentation half of a document, kept separate from its
//! content structure.
//!
//! A *type* says which Typst template renders a document (`spec`, `risk`, a
//! project's own `safety-case`…). A *document* (`SRS`, `STP`) points at a type
//! and owns its parts, attributes and ora. Splitting the two is what lets ten
//! SRS instances share one template, and one template be replaced without
//! touching a single artefact.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const DOCTYPE_DIR: &str = "doctypes";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocType {
    pub id: String,
    pub label: String,
    /// Typst template name, resolved to `templates/<name>.typ`.
    pub template: String,
    #[serde(default)]
    pub description: String,
}

impl DocType {
    pub fn dir(root: &Path) -> PathBuf {
        crate::store::config_dir(root).join(DOCTYPE_DIR)
    }

    pub fn path(root: &Path, id: &str) -> PathBuf {
        Self::dir(root).join(format!("{id}.yaml"))
    }

    pub fn list(root: &Path) -> Vec<DocType> {
        let mut out = Vec::new();
        if let Ok(entries) = std::fs::read_dir(Self::dir(root)) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|e| e.to_str()) != Some("yaml") {
                    continue;
                }
                if let Ok(text) = std::fs::read_to_string(&path) {
                    if let Ok(t) = crate::yaml::from_str::<DocType>(&text) {
                        out.push(t);
                    }
                }
            }
        }
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    pub fn load(root: &Path, id: &str) -> Result<Option<DocType>> {
        let p = Self::path(root, id);
        if !p.is_file() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&p).with_context(|| format!("cannot read {}", p.display()))?;
        Ok(Some(crate::yaml::from_str(&text)?))
    }

    pub fn save(&self, root: &Path) -> Result<PathBuf> {
        crate::docspec::check_doc_id(&self.id)?;
        let p = Self::path(root, &self.id);
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let header = "# Tessagraph document type — which Typst template renders documents of this kind.\n\n";
        std::fs::write(&p, format!("{header}{}", crate::yaml::to_string(self)?))?;
        Ok(p)
    }

    /// Types every project starts with, aligned on the bundled templates.
    pub fn defaults() -> Vec<DocType> {
        vec![
            DocType {
                id: "spec".into(),
                label: "Specification".into(),
                template: "spec".into(),
                description: "Exigences et architecture, cartes d'artefacts".into(),
            },
            DocType {
                id: "testreport".into(),
                label: "Rapport de tests".into(),
                template: "testreport".into(),
                description: "Campaigns, test cases and results".into(),
            },
            DocType {
                id: "risk".into(),
                label: "Analyse de risques".into(),
                template: "risk".into(),
                description: "Dangers, risques et mesures de mitigation".into(),
            },
            DocType {
                id: "traceability".into(),
                label: "Traceability matrix".into(),
                template: "traceability".into(),
                description: "Matrice exigences × tests, orientation paysage".into(),
            },
        ]
    }
}

/// Resolve the template of a document: its own `template:` field wins, then its
/// type's, then the first declared type, then `spec`.
pub fn resolve_template(root: &Path, doc_id: &str, doc_template: &str, doc_type: &str) -> String {
    if !doc_template.trim().is_empty() {
        return doc_template.trim().to_string();
    }
    if !doc_type.trim().is_empty() {
        if let Ok(Some(t)) = DocType::load(root, doc_type.trim()) {
            if !t.template.trim().is_empty() {
                return t.template.trim().to_string();
            }
        }
    }
    DocType::list(root)
        .into_iter()
        .find(|t| {
            Path::new(root)
                .join("templates")
                .join(format!("{}.typ", t.template))
                .is_file()
        })
        .map(|t| t.template)
        .unwrap_or_else(|| "spec".to_string())
        .replace("{doc}", doc_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Unique temporary root: no test shares another's tree.
    fn project_root(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let r = std::env::temp_dir().join(format!("tsg-doctypes-{tag}-{nanos}"));
        std::fs::create_dir_all(&r).ok();
        r
    }

    fn type_exemple(id: &str, template: &str) -> DocType {
        DocType {
            id: id.into(),
            label: id.into(),
            template: template.into(),
            description: String::new(),
        }
    }

    #[test]
    fn les_quatre_types_par_defaut_sont_la() {
        let d = DocType::defaults();
        assert_eq!(d.len(), 4);
        for attendu in ["spec", "testreport", "risk", "traceability"] {
            assert!(d.iter().any(|t| t.id == attendu));
        }
    }

    #[test]
    fn save_puis_load_fait_le_tour() {
        let root = project_root("roundtrip");
        let t = type_exemple("safety-case", "spec");
        let chemin = t.save(&root).unwrap();
        assert!(chemin.is_file());
        assert_eq!(DocType::path(&root, "safety-case"), chemin);
        let back = DocType::load(&root, "safety-case").unwrap();
        assert_eq!(back.unwrap().template, "spec");
        // identifiant inconnu : `None` propre, pas d'erreur
        assert!(DocType::load(&root, "inconnu").unwrap().is_none());
    }

    #[test]
    fn list_trie_et_ignore_le_bruit() {
        let root = project_root("list");
        type_exemple("b", "spec").save(&root).unwrap();
        type_exemple("a", "risk").save(&root).unwrap();
        let dir = DocType::dir(&root);
        std::fs::write(dir.join("note.txt"), "not yaml").unwrap();
        std::fs::write(dir.join("cassee.yaml"), "id: [").unwrap();
        let ids: Vec<String> = DocType::list(&root).into_iter().map(|t| t.id).collect();
        assert_eq!(ids, vec!["a".to_string(), "b".to_string()]);
    }

    #[test]
    fn le_template_du_document_est_restitue_tel_que() {
        let root = project_root("tpl-doc");
        // the document template wins; it is used as-is (stripped of
        // spaces), without {doc} placeholder substitution at this level
        assert_eq!(resolve_template(&root, "SRS", " spec-{doc} ", ""), "spec-{doc}");
    }

    #[test]
    fn le_type_de_document_est_consulte_ensuite() {
        let root = project_root("tpl-type");
        type_exemple("riskr", "risk").save(&root).unwrap();
        assert_eq!(resolve_template(&root, "D", "", " riskr "), "risk");
    }

    #[test]
    fn le_premier_type_avec_fichier_de_template_gagne() {
        let root = project_root("tpl-file");
        type_exemple("zz", "inexistant").save(&root).unwrap();
        type_exemple("aa", "risk").save(&root).unwrap();
        std::fs::create_dir_all(root.join("templates")).unwrap();
        std::fs::write(root.join("templates").join("risk.typ"), "x").unwrap();
        assert_eq!(resolve_template(&root, "D", "", ""), "risk");
    }

    #[test]
    fn le_repli_finit_sur_spec() {
        let root = project_root("tpl-repli");
        assert_eq!(resolve_template(&root, "D", "", ""), "spec");
        assert_eq!(resolve_template(&root, "D", "", "type-inconnu"), "spec");
    }
}
