//! Ingestion tabulaire : `tables/*.csv` et `tables/*.toml`.
//!
//! Les listes massives (E/S, câbles, matrices) ne méritent pas un fichier
//! Markdown par objet : elles se déclarent dans des fichiers tabulaires qui
//! deviennent des `WorkItem` normaux au chargement du projet — traçabilité
//! (petgraph), recherche (tantivy) et documents les voient exactement comme
//! des objets `.md`. Seule différence : un objet tabulaire n'a pas de fichier
//! attitré, donc une écriture via `store::save` le matérialise en `.md`
//! (chemin de migration, pas de divergence de modèle).
//!
//! Colonnes réservées : `id`, `kind`, `title`, `status`, `revision`, `owner`,
//! `doc`, `section`, `context`, `body`, `pid`. Une colonne `attr.cle` alimente
//! l'attribut `cle` ; toute autre colonne déclare une relation (valeurs
//! séparées par `;`). En TOML : tableau `[[item]]` avec `attrs` et `links`
//! imbriqués — les en-têtes TOML sont absolus, donc `[item.attrs]` et
//! `[item.links]`.

use crate::model::{Kind, Status, WorkItem};
use anyhow::{bail, Context, Result};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::str::FromStr;

const TABLES_DIR: &str = "tables";

/// Colonnes reconnues ; toute autre colonne CSV est une relation.
const RESERVED: &[&str] = &[
    "id", "kind", "title", "status", "revision", "owner", "doc", "section", "context", "body", "pid",
];

/// Ligne brute, format-agnostic (CSV ou TOML), avant conversion en modèle.
struct RawRow {
    id: String,
    kind: String,
    title: String,
    status: String,
    revision: Option<u32>,
    owner: String,
    doc: String,
    section: String,
    context: String,
    body: String,
    pid: String,
    attrs: BTreeMap<String, String>,
    links: Vec<(String, String)>,
}

impl RawRow {
    fn empty() -> Self {
        Self {
            id: String::new(),
            kind: String::new(),
            title: String::new(),
            status: String::new(),
            revision: None,
            owner: String::new(),
            doc: String::new(),
            section: String::new(),
            context: String::new(),
            body: String::new(),
            pid: String::new(),
            attrs: BTreeMap::new(),
            links: Vec::new(),
        }
    }

    fn into_item(self, source: &str, row_no: usize) -> Result<WorkItem> {
        let ctx = || format!("{source} · ligne {row_no}");
        if self.id.trim().is_empty() {
            bail!("{} : `id` vide", ctx());
        }
        if self.title.trim().is_empty() {
            bail!("{} : `title` vide", ctx());
        }
        let kind = Kind::from_str(&self.kind).with_context(|| format!("{} : `kind` invalide", ctx()))?;
        let mut item = WorkItem::new(self.id.trim(), kind, self.title.trim());
        item.pid = self.pid.trim().to_string();
        if !self.status.trim().is_empty() {
            item.status = Status::from_str(&self.status.trim().to_ascii_lowercase())
                .with_context(|| format!("{} : `status` invalide", ctx()))?;
        }
        item.revision = self.revision.unwrap_or(1);
        item.owner = self.owner.trim().to_string();
        item.doc = self.doc.trim().to_string();
        item.section = self.section.trim().to_string();
        item.context = self.context.trim().to_string();
        item.body = self.body.trim().to_string();
        for (k, v) in self.attrs {
            item.attrs.insert(k, v);
        }
        for (rel, to) in self.links {
            item.add_link(&rel, &to);
        }
        // Même normalisation que WorkItem::parse (liens triés et dédupliqués)
        // pour que hachage et comparaisons soient stables d'une source à l'autre.
        item.normalize();
        // v0.1.0 — dette tabulaire close : la provenance suit l'objet partout
        // (DTO `readonly: true`, PATCH refusé 409, badge CSV dans l'UI).
        item.table = true;
        Ok(item)
    }
}

fn table_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    if !dir.is_dir() {
        return Ok(out);
    }
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase());
        if matches!(ext.as_deref(), Some("csv") | Some("toml")) {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

/// Charge tous les objets déclarés dans `tables/` (fichiers traités dans
/// l'ordre alphabétique pour un ordre de chargement déterministe).
pub fn load_items(root: &Path) -> Result<Vec<WorkItem>> {
    let dir = root.join(TABLES_DIR);
    let mut out = Vec::new();
    for path in table_files(&dir)? {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        let mut items = match ext.as_str() {
            "csv" => load_csv(&path)?,
            _ => load_toml(&path)?,
        };
        out.append(&mut items);
    }
    Ok(out)
}

fn load_csv(path: &Path) -> Result<Vec<WorkItem>> {
    let source = path.display().to_string();
    let mut reader =
        csv::Reader::from_path(path).with_context(|| format!("lecture CSV impossible : {source}"))?;
    let headers = reader
        .headers()
        .with_context(|| format!("en-têtes CSV illisibles : {source}"))?
        .clone();
    let mut out = Vec::new();
    for (i, record) in reader.records().enumerate() {
        let record = record.with_context(|| format!("{source} : ligne {} illisible", i + 2))?;
        let mut row = RawRow::empty();
        for (h, v) in headers.iter().zip(record.iter()) {
            let v = v.trim();
            if v.is_empty() {
                continue;
            }
            match h {
                "id" => row.id = v.to_string(),
                "kind" => row.kind = v.to_string(),
                "title" => row.title = v.to_string(),
                "status" => row.status = v.to_string(),
                "revision" => {
                    row.revision = Some(
                        v.parse::<u32>()
                            .with_context(|| format!("{source} : `revision` invalide ({v})"))?,
                    )
                }
                "owner" => row.owner = v.to_string(),
                "doc" => row.doc = v.to_string(),
                "section" => row.section = v.to_string(),
                "context" => row.context = v.to_string(),
                "body" => row.body = v.to_string(),
                "pid" => row.pid = v.to_string(),
                _ => {
                    if let Some(key) = h.strip_prefix("attr.") {
                        row.attrs.insert(key.to_string(), v.to_string());
                    } else if !RESERVED.contains(&h) {
                        for target in v.split(';') {
                            let target = target.trim();
                            if !target.is_empty() {
                                row.links.push((h.to_string(), target.to_string()));
                            }
                        }
                    }
                }
            }
        }
        // Ligne entièrement vide (hors séparateurs) : ignorée sans bruit.
        if row.id.trim().is_empty() && row.title.trim().is_empty() {
            continue;
        }
        out.push(row.into_item(&source, i + 2)?);
    }
    Ok(out)
}

#[derive(Deserialize)]
struct TomlFile {
    #[serde(default, rename = "item")]
    items: Vec<TomlRow>,
}

#[derive(Deserialize)]
struct TomlRow {
    id: String,
    kind: String,
    title: String,
    #[serde(default)]
    status: String,
    #[serde(default)]
    revision: Option<u32>,
    #[serde(default)]
    owner: String,
    #[serde(default)]
    doc: String,
    #[serde(default)]
    section: String,
    #[serde(default)]
    context: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    pid: String,
    #[serde(default)]
    attrs: BTreeMap<String, String>,
    #[serde(default)]
    links: BTreeMap<String, toml::Value>,
}

fn toml_links(links: BTreeMap<String, toml::Value>, source: &str) -> Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    for (rel, value) in links {
        match value {
            toml::Value::String(s) => out.push((rel, s)),
            toml::Value::Array(list) => {
                for v in list {
                    match v.as_str() {
                        Some(s) => out.push((rel.clone(), s.to_string())),
                        None => bail!("{source} : lien `{rel}` doit être une chaîne ou une liste de chaînes"),
                    }
                }
            }
            _ => bail!("{source} : lien `{rel}` doit être une chaîne ou une liste de chaînes"),
        }
    }
    Ok(out)
}

fn load_toml(path: &Path) -> Result<Vec<WorkItem>> {
    let source = path.display().to_string();
    let text =
        std::fs::read_to_string(path).with_context(|| format!("lecture TOML impossible : {source}"))?;
    let file: TomlFile = toml::from_str(&text).with_context(|| format!("{source} : TOML invalide"))?;
    let mut out = Vec::new();
    for (i, r) in file.items.into_iter().enumerate() {
        let mut row = RawRow::empty();
        row.id = r.id;
        row.kind = r.kind;
        row.title = r.title;
        row.status = r.status;
        row.revision = r.revision;
        row.owner = r.owner;
        row.doc = r.doc;
        row.section = r.section;
        row.context = r.context;
        row.body = r.body;
        row.pid = r.pid;
        row.attrs = r.attrs;
        row.links = toml_links(r.links, &source)?;
        // Ligne vide côté TOML n'existe pas (une table `[[item]]` a un id) ;
        // on laisse `into_item` rejeter un id manquant.
        out.push(row.into_item(&source, i + 1)?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn parses_csv_rows_into_items() {
        let dir = std::env::temp_dir().join(format!("tessagraph-tables-csv-{}", std::process::id()));
        let tables = dir.join("tables");
        std::fs::create_dir_all(&tables).unwrap();
        std::fs::write(
            tables.join("io.csv"),
            "id,kind,title,status,doc,section,attr.unit,covers\n\
             SIG-0001,signal,Vitesse roue AVG,approved,SRS,4.2 Entrees,km/h,REQ-0001;REQ-0002\n\
             SIG-0002,signal,Pression pedale,draft,SRS,4.2 Entrees,bar,REQ-0001\n",
        )
        .unwrap();
        let items = load_items(&dir).unwrap();
        assert_eq!(items.len(), 2);
        let sig = &items[0];
        assert_eq!(sig.id, "SIG-0001");
        assert_eq!(sig.kind.as_str(), "signal");
        assert_eq!(sig.status, Status::Approved);
        assert_eq!(sig.attr("unit"), Some("km/h"));
        assert_eq!(sig.targets("covers"), vec!["REQ-0001", "REQ-0002"]);
        assert_eq!(items[1].status, Status::Draft);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn parses_toml_rows_into_items() {
        let dir = std::env::temp_dir().join(format!("tessagraph-tables-toml-{}", std::process::id()));
        let tables = dir.join("tables");
        std::fs::create_dir_all(&tables).unwrap();
        std::fs::write(
            tables.join("cables.toml"),
            "[[item]]\nid = \"CBL-0001\"\nkind = \"signal\"\ntitle = \"Faisceau moteur\"\nstatus = \"draft\"\nrevision = 2\n[item.attrs]\ngauge = \"1.5 mm2\"\n[item.links]\ncovers = \"REQ-0001\"\n",
        )
        .unwrap();
        let items = load_items(&dir).unwrap();
        assert_eq!(items.len(), 1);
        let cbl = &items[0];
        assert_eq!(cbl.id, "CBL-0001");
        assert_eq!(cbl.revision, 2);
        assert_eq!(cbl.attr("gauge"), Some("1.5 mm2"));
        assert_eq!(cbl.targets("covers"), vec!["REQ-0001"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_tables_dir_is_not_an_error() {
        let dir = std::env::temp_dir().join(format!("tessagraph-tables-none-{}", std::process::id()));
        let items = load_items(&dir).unwrap();
        assert!(items.is_empty());
    }
}
