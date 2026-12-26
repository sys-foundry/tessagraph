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
                label: "Spécification".into(),
                template: "spec".into(),
                description: "Exigences et architecture, cartes d'artefacts".into(),
            },
            DocType {
                id: "testreport".into(),
                label: "Rapport de tests".into(),
                template: "testreport".into(),
                description: "Campagnes, cas de test et résultats".into(),
            },
            DocType {
                id: "risk".into(),
                label: "Analyse de risques".into(),
                template: "risk".into(),
                description: "Dangers, risques et mesures de mitigation".into(),
            },
            DocType {
                id: "traceability".into(),
                label: "Matrice de traçabilité".into(),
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
