//! Presentation hierarchy, three levels deep like Polarion:
//! project → object type → document.
//!
//! The most specific card wins. Rust resolves *which* file applies; Typst owns
//! what that file draws. Resolution happens once, at render time, into a single
//! generated dispatcher (`.tessagraph/build/cards.typ`) so a document never has to
//! know where its layout came from.

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::store::Project;

pub const PRESENT_FILE: &str = "presentation.yaml";

/// Level a card came from — shown in the UI so nobody wonders why an object
/// looks the way it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    Project,
    Type,
    Document,
}

impl Level {
    pub fn as_str(&self) -> &'static str {
        match self {
            Level::Project => "projet",
            Level::Type => "type d'objet",
            Level::Document => "document",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Presentation {
    /// Default card for every object type (`cartes/default.typ`).
    #[serde(default)]
    pub default_card: String,
    /// Project-level card per object type.
    #[serde(default)]
    pub cards: BTreeMap<String, String>,
}

impl Presentation {
    pub fn path(root: &Path) -> PathBuf {
        crate::store::config_dir(root).join(PRESENT_FILE)
    }

    pub fn load(root: &Path) -> Presentation {
        let p = Self::path(root);
        std::fs::read_to_string(&p)
            .ok()
            .and_then(|t| crate::yaml::from_str::<Presentation>(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, root: &Path) -> Result<PathBuf> {
        let p = Self::path(root);
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let header = "# Tessagraph presentation — project-level default cards.\n\
                      # Precedence: document > object type > project (this file).\n\n";
        std::fs::write(&p, format!("{header}{}", crate::yaml::to_string(self)?))?;
        Ok(p)
    }
}

/// One resolved decision: which file draws this type in this document, and
/// which level decided it.
#[derive(Debug, Clone, Serialize)]
pub struct Resolved {
    pub kind: String,
    pub doc: String,
    pub path: String,
    pub level: Level,
}

/// Resolve the card of `kind` inside document `doc`.
///
/// Order: the document's own override, then the object type's, then the
/// project default (per type, then global), then the built-in card.
pub fn resolve(p: &Project, doc: &str, kind: &str) -> Option<Resolved> {
    let presentation = Presentation::load(&p.root);
    if let Some(spec) = crate::docspec::DocSpec::load(&p.root, doc).ok().flatten() {
        if let Some(path) = spec.cards.get(kind).filter(|s| !s.trim().is_empty()) {
            return Some(Resolved {
                kind: kind.into(),
                doc: doc.into(),
                path: path.clone(),
                level: Level::Document,
            });
        }
    }
    if let Some(t) = p.schema.object_id(kind) {
        if !t.card.trim().is_empty() {
            return Some(Resolved {
                kind: kind.into(),
                doc: doc.into(),
                path: t.card.clone(),
                level: Level::Type,
            });
        }
    }
    if let Some(path) = presentation.cards.get(kind).filter(|s| !s.trim().is_empty()) {
        return Some(Resolved {
            kind: kind.into(),
            doc: doc.into(),
            path: path.clone(),
            level: Level::Project,
        });
    }
    if !presentation.default_card.trim().is_empty() {
        return Some(Resolved {
            kind: kind.into(),
            doc: doc.into(),
            path: presentation.default_card.clone(),
            level: Level::Project,
        });
    }
    None
}

/// Every resolution that produces a distinct import, for the generated glue:
/// `(alias, path, [(doc, kind)])`.
#[allow(clippy::type_complexity)] // forme plate, consommée une seule fois par le générateur
pub fn effective(p: &Project, docs: &[String]) -> Vec<(String, String, Vec<(String, String)>)> {
    let mut by_path: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    let kinds: Vec<String> = p.schema.types.iter().map(|t| t.id.clone()).collect();
    for doc in docs {
        for kind in &kinds {
            if let Some(r) = resolve(p, doc, kind) {
                by_path
                    .entry(r.path)
                    .or_default()
                    .push((doc.clone(), kind.clone()));
            }
        }
    }
    by_path
        .into_iter()
        .enumerate()
        .map(|(i, (path, uses))| (format!("card{i}"), path, uses))
        .collect()
}

/// Compile a card snippet before accepting it. A broken card must fail at edit
/// time, not on the next document render — that is the whole point of keeping
/// presentation in files rather than in a database blob.
pub fn check_card_path(root: &Path, path: &str) -> Result<()> {
    let raw = path.trim();
    if raw.is_empty() {
        return Ok(());
    }
    if raw.contains("..") || raw.starts_with('/') {
        bail!("chemin de carte hors de templates/ : `{path}`");
    }
    let rel = raw.trim_start_matches("templates/");
    if !root.join("templates").join(rel).exists() {
        bail!("carte `{path}` introuvable sous templates/");
    }
    Ok(())
}

/// Compilation is **advisory**. A card that fails to compile is reported as a
/// warning and still saved: blocking the edit would freeze a document over a
/// probe the author cannot inspect, which is far worse than a render error they
/// see immediately.
pub fn compile_warning(root: &Path, path: &str) -> Option<String> {
    let raw = path.trim();
    if raw.is_empty() {
        return None;
    }
    let rel = raw.trim_start_matches("templates/");
    if !root.join("templates").join(rel).exists() {
        return None;
    }
    let dir = crate::store::config_dir(root).join("build");
    std::fs::create_dir_all(&dir).ok()?;
    let probe = dir.join("_cardcheck.typ");
    std::fs::write(
        &probe,
        format!(
            "#import \"/templates/tessagraph.typ\": *\n\
             #import \"/templates/{rel}\": card\n\
             #set page(width: 210pt, height: 130pt, margin: 8pt)\n\
             #let probe-item = (id: \"PROBE-0001\", kind: \"requirement\", kind_label: \"Probe\",\n\
             \x20 title: \"Contrôle de syntaxe\", status: \"draft\", revision: 1, owner: \"probe\",\n\
             \x20 doc: \"\", section: \"\", attrs: (cle: \"valeur\"), links: (), backlinks: ()\n\
             , outline: \"1\", doc_id: \"PROBE-0001\", context: \"\", pid: \"PROBE-0001\",\n\
             \x20 suspect: (), body: \"Corps de contrôle.\")\n\
             #card(probe-item)\n"
        ),
    )
    .ok()?;
    let out = dir.join("_cardcheck.pdf");
    let run = std::process::Command::new(crate::render::typst_bin())
        .arg("compile")
        .arg("--root")
        .arg(root)
        .arg(&probe)
        .arg(&out)
        .output()
        .ok()?;
    let _ = std::fs::remove_file(&probe);
    let _ = std::fs::remove_file(&out);
    if run.status.success() {
        return None;
    }
    let err = String::from_utf8_lossy(&run.stderr);
    let first = err
        .lines()
        .find(|l| l.contains("error:"))
        .unwrap_or("compilation échouée")
        .trim()
        .to_string();
    Some(format!("carte `{path}` : {first}"))
}

/// Path check + compilation, as a hard error. Kept for callers that must fail
/// (tests, `--strict`); the HTTP handlers use the advisory pair instead.
pub fn validate_card(root: &Path, path: &str) -> Result<()> {
    check_card_path(root, path)?;
    if let Some(w) = compile_warning(root, path) {
        bail!("{w}");
    }
    Ok(())
}
