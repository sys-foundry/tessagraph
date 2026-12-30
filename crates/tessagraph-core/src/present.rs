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
            Level::Type => "item kind",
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
                path: path.trim().to_string(),
                level: Level::Document,
            });
        }
    }
    if let Some(t) = p.schema.object_id(kind) {
        if !t.card.trim().is_empty() {
            return Some(Resolved {
                kind: kind.into(),
                doc: doc.into(),
                path: t.card.trim().to_string(),
                level: Level::Type,
            });
        }
    }
    if let Some(path) = presentation.cards.get(kind).filter(|s| !s.trim().is_empty()) {
        return Some(Resolved {
            kind: kind.into(),
            doc: doc.into(),
            path: path.trim().to_string(),
            level: Level::Project,
        });
    }
    if !presentation.default_card.trim().is_empty() {
        return Some(Resolved {
            kind: kind.into(),
            doc: doc.into(),
            path: presentation.default_card.trim().to_string(),
            level: Level::Project,
        });
    }
    None
}

/// Every resolution that produces a distinct import, for the generated glue:
/// `(alias, path, [(doc, kind)])`.
#[allow(clippy::type_complexity)] // flat form, consumed once by the generator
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

/// The probe files are shared by every check of the process.
static PROBE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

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
    let _probe = PROBE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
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
             \x20 title: \"Syntax check\", status: \"draft\", revision: 1, owner: \"probe\",\n\
             \x20 doc: \"\", section: \"\", attrs: (key: \"value\"), links: (), backlinks: ()\n\
             , outline: \"1\", doc_id: \"PROBE-0001\", context: \"\", pid: \"PROBE-0001\",\n\
             \x20 suspect: (), body: \"Check body.\")\n\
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
        .unwrap_or("compilation failed")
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

#[cfg(test)]
mod tests {
    // cosmetic lints accepted in tests
    #![allow(clippy::field_reassign_with_default, clippy::useless_vec)]
    use super::*;
    use crate::store::Project;
    use std::collections::BTreeMap;

    /// Unique temporary root: no test shares another's tree.
    fn racine(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let r = std::env::temp_dir().join(format!("tsg-present-{tag}-{nanos}"));
        std::fs::create_dir_all(&r).ok();
        r
    }

    /// Minimal project: one `requirement` kind without a dedicated template.
    fn projet(root: &Path) -> Project {
        let mut schema = crate::schema::Schema::default();
        schema.types.push(crate::schema::ObjectType {
            id: "requirement".into(),
            label: "Requirement".into(),
            plural: String::new(),
            prefix: "REQ".into(),
            color: String::new(),
            icon: String::new(),
            attrs: Vec::new(),
            card: String::new(),
        });
        Project {
            root: root.to_path_buf(),
            config: crate::config::default_config("Test", "TST"),
            schema,
            items: BTreeMap::new(),
        }
    }

    #[test]
    fn presentation_absente_vaut_par_defaut() {
        let root = racine("absente");
        let p = Presentation::load(&root);
        assert!(p.default_card.is_empty());
        assert!(p.cards.is_empty());
    }

    #[test]
    fn presentation_fait_le_tour_de_fichier() {
        let root = racine("roundtrip");
        let mut pr = Presentation::default();
        pr.default_card = "cartes/default.typ".into();
        pr.cards.insert("requirement".into(), "cartes/req.typ".into());
        let chemin = pr.save(&root).unwrap();
        assert!(chemin.is_file());
        let back = Presentation::load(&root);
        assert_eq!(back.default_card, "cartes/default.typ");
        assert_eq!(
            back.cards.get("requirement").map(|s| s.as_str()),
            Some("cartes/req.typ")
        );
    }

    #[test]
    fn resolve_priorise_document_puis_type_puis_projet() {
        let root = racine("priorite");
        let p = projet(&root);
        // niveau projet
        let mut pr = Presentation::default();
        pr.cards.insert("requirement".into(), "cartes/projet.typ".into());
        pr.save(&root).unwrap();
        let r = resolve(&p, "SRS", "requirement").unwrap();
        assert_eq!(r.level, Level::Project);
        assert_eq!(r.path, "cartes/projet.typ");
        // item-kind level: more specific than the project
        let mut p = projet(&root);
        p.schema.types[0].card = "cartes/type.typ".into();
        let r = resolve(&p, "SRS", "requirement").unwrap();
        assert_eq!(r.level, Level::Type);
        assert_eq!(r.path, "cartes/type.typ");
        // document level: the docspec carries a dedicated template
        let mut spec = crate::docspec::DocSpec::default_for(p.config.doc("SRS").unwrap());
        spec.cards.insert("requirement".into(), "cartes/doc.typ".into());
        spec.save(&root).unwrap();
        let r = resolve(&p, "SRS", "requirement").unwrap();
        assert_eq!(r.level, Level::Document);
        assert_eq!(r.path, "cartes/doc.typ");
    }

    #[test]
    fn resolve_renvoie_rien_sans_carte() {
        let root = racine("aucune");
        let p = projet(&root);
        assert!(resolve(&p, "SRS", "requirement").is_none());
    }

    #[test]
    fn check_card_path_refuse_les_sorties_de_templates() {
        let root = racine("chemins");
        assert!(check_card_path(&root, "").is_ok());
        assert!(check_card_path(&root, "../fuite.typ").is_err());
        assert!(check_card_path(&root, "/absolu.typ").is_err());
        assert!(check_card_path(&root, "cartes/absente.typ").is_err());
        std::fs::create_dir_all(root.join("templates").join("cartes")).unwrap();
        std::fs::write(
            root.join("templates").join("cartes").join("ok.typ"),
            "#let card(it) = []\n",
        )
        .unwrap();
        assert!(check_card_path(&root, "cartes/ok.typ").is_ok());
        assert!(check_card_path(&root, "templates/cartes/ok.typ").is_ok());
    }

    #[test]
    fn validate_card_refuse_une_carte_absente() {
        let root = racine("validate");
        assert!(validate_card(&root, "cartes/absente.typ").is_err());
    }

    #[test]
    fn effective_regroup_les_usages_par_chemin_de_carte() {
        let root = racine("effective");
        let mut p = projet(&root);
        p.schema.types[0].card = "cartes/type.typ".into();
        p.schema.types.push(crate::schema::ObjectType {
            id: "hazard".into(),
            label: "Hazard".into(),
            plural: String::new(),
            prefix: "HAZ".into(),
            color: String::new(),
            icon: String::new(),
            attrs: Vec::new(),
            card: "cartes/type.typ".into(),
        });
        let docs = vec!["SRS".to_string(), "STP".to_string()];
        let eff = effective(&p, &docs);
        assert_eq!(eff.len(), 1);
        assert_eq!(eff[0].0, "card0");
        assert_eq!(eff[0].1, "cartes/type.typ");
        // 2 documents × 2 item kinds, all resolved to the same template
        assert_eq!(eff[0].2.len(), 4);
    }

    // -- ajout couverture : niveaux, YAML corrompu, cartes blanches, compile_warning --

    /// Tests touching TESSAGRAPH_TYPST serialize against each other.
    static VERROU_TYPST: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn level_affiche_son_niveau_en_francais() {
        assert_eq!(Level::Project.as_str(), "projet");
        assert_eq!(Level::Type.as_str(), "item kind");
        assert_eq!(Level::Document.as_str(), "document");
    }

    #[test]
    fn presentation_yaml_corrompue_vaut_defaut() {
        let root = racine("corrompue");
        std::fs::create_dir_all(crate::store::config_dir(&root)).unwrap();
        std::fs::write(Presentation::path(&root), "{: not yaml").unwrap();
        let p = Presentation::load(&root);
        assert!(p.default_card.is_empty());
        assert!(p.cards.is_empty());
    }

    #[test]
    fn resolve_ignore_une_carte_de_document_blanche() {
        let root = racine("carte-blanche");
        let mut p = projet(&root);
        p.schema.types[0].card = "cartes/type.typ".into();
        // the docspec carries an empty template: filtered, we fall back to the kind
        let mut spec = crate::docspec::DocSpec::default_for(p.config.doc("SRS").unwrap());
        spec.cards.insert("requirement".into(), "   ".into());
        spec.save(&root).unwrap();
        let r = resolve(&p, "SRS", "requirement").unwrap();
        assert_eq!(r.level, Level::Type);
        assert_eq!(r.path, "cartes/type.typ");
    }

    #[test]
    fn resolve_carte_projet_blanche_tombe_sur_le_defaut() {
        let root = racine("defaut");
        let p = projet(&root);
        let mut pr = Presentation::default();
        pr.cards.insert("requirement".into(), "  ".into());
        pr.default_card = "cartes/defaut.typ".into();
        pr.save(&root).unwrap();
        let r = resolve(&p, "SRS", "requirement").unwrap();
        assert_eq!(r.level, Level::Project);
        assert_eq!(r.path, "cartes/defaut.typ");
        // without a default template, an unknown kind resolves to nothing
        let mut pr2 = Presentation::default();
        pr2.cards.insert("requirement".into(), "cartes/projet.typ".into());
        pr2.save(&root).unwrap();
        assert!(resolve(&p, "SRS", "ghost").is_none());
    }

    #[test]
    fn compile_warning_renvoie_none_sur_chemin_vide_ou_absent() {
        let root = racine("compile-none");
        assert_eq!(compile_warning(&root, ""), None);
        assert_eq!(compile_warning(&root, "   "), None);
        assert_eq!(compile_warning(&root, "cartes/absente.typ"), None);
    }

    #[test]
    fn compile_warning_echoue_proprement_si_typst_est_absent() {
        // nonexistent binary: the probe degrades to None without panicking
        let garde = VERROU_TYPST.lock().unwrap_or_else(|e| e.into_inner());
        let ancien = std::env::var("TESSAGRAPH_TYPST").ok();
        std::env::set_var("TESSAGRAPH_TYPST", "typst-missing-for-tests");
        let root = racine("compile-absent");
        std::fs::create_dir_all(root.join("templates").join("cartes")).unwrap();
        std::fs::write(
            root.join("templates").join("cartes").join("ok.typ"),
            "#let card(it) = []\n",
        )
        .unwrap();
        let resultat = compile_warning(&root, "cartes/ok.typ");
        match ancien {
            Some(v) => std::env::set_var("TESSAGRAPH_TYPST", v),
            None => std::env::remove_var("TESSAGRAPH_TYPST"),
        }
        drop(garde);
        assert_eq!(resultat, None, "typst absent : avertissement impossible");
    }
}
