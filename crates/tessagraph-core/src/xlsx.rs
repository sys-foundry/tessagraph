//! Import / export Excel (`.xlsx`) — module autonome, zéro couplage HTTP.
//!
//! Export : un classeur d'une feuille « objets », en-tête figée, colonnes
//! `id, uid, kind, title, status, revision, owner, section, context,
//! statement, rationale, links, attrs` — alimenté par des lignes plates
//! (`XlsxRow`) que le serveur ou la CLI construisent depuis le projet.
//!
//! Import : lecture de la PREMIÈRE feuille (calamine), validation minimale
//! des colonnes `id` + `title`, écriture d'un CSV `tables/` immédiatement
//! ingérable par `Project::load` (petgraph, tantivy) — colonnes réservées
//! du loader (`tables.rs`) + colonnes `attr.<clé>` + une colonne de
//! RELATION par vocabulaire (cibles séparées par `;`).

use anyhow::{bail, Context, Result};
use calamine::{open_workbook, open_workbook_from_rs, Reader, Xlsx};
use rust_xlsxwriter::Workbook;
use std::collections::BTreeMap;
use std::path::Path;

/// Une ligne exportable — copie plate d'un objet avec son identifiant
/// composé (`uid`) déjà calculé (dépend du projet, pas du format xlsx).
#[derive(Debug, Clone)]
pub struct XlsxRow {
    pub id: String,
    pub uid: String,
    pub kind: String,
    pub title: String,
    pub status: String,
    pub revision: u32,
    pub owner: String,
    pub section: String,
    pub context: String,
    pub body: String,
    /// (relation, cible) — même forme que `WorkItem::links`.
    pub links: Vec<(String, String)>,
    pub attrs: BTreeMap<String, String>,
}

/// Colonnes fixes de l'export (ordre du classeur).
const HEADERS: [&str; 13] = [
    "id",
    "uid",
    "kind",
    "title",
    "status",
    "revision",
    "owner",
    "section",
    "context",
    "statement",
    "rationale",
    "links",
    "attrs",
];

/// Sépare un corps en (statement, rationale) — même convention que la vue
/// Grille : marqueur `Rationale:` en début de ligne.
pub fn split_statement(body: &str) -> (String, String) {
    const NEEDLE: &str = "\nRationale:";
    if let Some(i) = body.find(NEEDLE) {
        (
            body[..i].trim().to_string(),
            body[i + NEEDLE.len()..].trim().to_string(),
        )
    } else if let Some(rest) = body.strip_prefix("Rationale:") {
        (String::new(), rest.trim().to_string())
    } else {
        (body.trim().to_string(), String::new())
    }
}

/// Recombine (statement, rationale) en corps markdown (import).
fn recombine(statement: &str, rationale: &str) -> String {
    if rationale.trim().is_empty() {
        statement.trim().to_string()
    } else {
        format!("{}\n\nRationale: {}", statement.trim(), rationale.trim())
    }
}

/// Exporte les lignes en un classeur `.xlsx` (feuille « objets », en-tête
/// figée) — octets en mémoire, l'appelant choisit le destin (HTTP, fichier).
pub fn export_rows(rows: &[XlsxRow], doc_title: &str) -> Result<Vec<u8>> {
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("objets").context("nom de feuille xlsx")?;
    // En-tête figée : la première ligne reste visible au défilement.
    ws.set_freeze_panes(1, 0).context("figer l'en-tête xlsx")?;
    for (col, h) in HEADERS.iter().enumerate() {
        let col16 = u16::try_from(col).context("colonne xlsx hors bornes (u16)")?;
        ws.write(0, col16, *h).context("écriture de l'en-tête xlsx")?;
    }
    for (i, r) in rows.iter().enumerate() {
        let row = u32::try_from(i + 1).context("ligne xlsx hors bornes (u32)")?;
        let (stmt, rat) = split_statement(&r.body);
        let links = r
            .links
            .iter()
            .map(|(rel, to)| format!("{rel}:{to}"))
            .collect::<Vec<_>>()
            .join(";");
        let attrs = r
            .attrs
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join(";");
        let cells: [String; 13] = [
            r.id.clone(),
            r.uid.clone(),
            r.kind.clone(),
            r.title.clone(),
            r.status.clone(),
            r.revision.to_string(),
            r.owner.clone(),
            r.section.clone(),
            r.context.clone(),
            stmt,
            rat,
            links,
            attrs,
        ];
        for (col, v) in cells.iter().enumerate() {
            let col16 = u16::try_from(col).context("colonne xlsx hors bornes (u16)")?;
            ws.write(row, col16, v)
                .with_context(|| format!("écriture de la ligne {} (col {})", i + 2, col))?;
        }
    }
    let _ = doc_title; // le titre vit dans le nom de fichier (choix de l'appelant)
    wb.save_to_buffer().context("sérialisation xlsx")
}

/// Convertit un classeur `.xlsx` en CSV `tables/` : lit la PREMIÈRE feuille,
/// valide les colonnes minimales (`id`, `title`) et écrit un CSV que
/// `Project::load` ingère tel quel. Renvoie le nombre d'objets écrits.
pub fn import_to_csv(xlsx_path: &Path, out_csv: &Path) -> Result<usize> {
    let wb = open_workbook(xlsx_path)
        .with_context(|| format!("lecture xlsx impossible : {}", xlsx_path.display()))?;
    import_workbook(wb, out_csv)
}

/// Variante octets (v0.1.1, import UI) — même logique sur un classeur reçu
/// en mémoire (corps de `POST /api/import/xlsx`), sans fichier temporaire.
pub fn import_bytes_to_csv(data: &[u8], out_csv: &Path) -> Result<usize> {
    let wb: Xlsx<std::io::Cursor<&[u8]>> = open_workbook_from_rs(std::io::Cursor::new(data))
        .map_err(anyhow::Error::msg)
        .with_context(|| "lecture xlsx impossible")?;
    import_workbook(wb, out_csv)
}

/// Corps commun — lit la PREMIÈRE feuille du classeur et écrit le CSV.
fn import_workbook<R: std::io::Read + std::io::Seek>(mut wb: Xlsx<R>, out_csv: &Path) -> Result<usize> {
    let sheet = wb
        .sheet_names()
        .first()
        .cloned()
        .context("classeur sans feuille")?;
    let range = wb
        .worksheet_range(&sheet)
        .with_context(|| format!("feuille `{sheet}` illisible"))?;
    let mut data = range.rows();
    let headers: Vec<String> = data
        .next()
        .context("feuille vide : aucune ligne d'en-tête")?
        .iter()
        .map(|c| c.to_string().trim().to_ascii_lowercase())
        .collect();
    let col_of = |name: &str| headers.iter().position(|h| h == name);
    let id_col = col_of("id").context("colonne minimale `id` manquante")?;
    let title_col = col_of("title").context("colonne minimale `title` manquante")?;

    // Colonnes dynamiques découvertes dans la feuille : `attr.<clé>` et
    // colonnes de relation (tout en-tête ni réservée ni spéciale).
    const SPECIAL: &[&str] = &["uid", "statement", "rationale", "links", "attrs"];
    let mut attr_cols: BTreeMap<usize, String> = BTreeMap::new();
    let mut rel_cols: BTreeMap<usize, String> = BTreeMap::new();
    for (i, h) in headers.iter().enumerate() {
        if i == id_col || i == title_col {
            continue;
        }
        if let Some(key) = h.strip_prefix("attr.") {
            attr_cols.insert(i, key.trim().to_string());
        } else if !RESERVED.contains(&h.as_str()) && !SPECIAL.contains(&h.as_str()) {
            rel_cols.insert(i, h.clone());
        }
    }

    // Une ligne CSV = champs réservés + attrs accumulés + relations accumulées.
    let mut records: Vec<BTreeMap<String, String>> = Vec::new();
    for (n, row) in data.enumerate() {
        let cell = |i: usize| row.get(i).map(|c| c.to_string()).unwrap_or_default();
        let id = cell(id_col).trim().to_string();
        let title = cell(title_col).trim().to_string();
        if id.is_empty() && title.is_empty() {
            continue; // ligne vide : ignorée sans bruit (comme le loader CSV)
        }
        if id.is_empty() || title.is_empty() {
            bail!("ligne {} : `id` et `title` obligatoires", n + 2);
        }
        let mut rec: BTreeMap<String, String> = BTreeMap::new();
        for name in ["kind", "status", "revision", "owner", "doc", "section", "context"] {
            if let Some(i) = col_of(name) {
                let v = cell(i).trim().to_string();
                if !v.is_empty() {
                    rec.insert(name.to_string(), v);
                }
            }
        }
        rec.insert("id".to_string(), id);
        rec.insert("title".to_string(), title);
        // Corps : recombinaison statement+rationale si présents, sinon `body`.
        let stmt_i = col_of("statement");
        let rat_i = col_of("rationale");
        if stmt_i.is_some() || rat_i.is_some() {
            let stmt = stmt_i.map(cell).unwrap_or_default();
            let rat = rat_i.map(cell).unwrap_or_default();
            rec.insert("body".to_string(), recombine(&stmt, &rat));
        } else if let Some(i) = col_of("body") {
            let v = cell(i).trim().to_string();
            if !v.is_empty() {
                rec.insert("body".to_string(), v);
            }
        }
        // Colonne `attrs` consolidée (k=v;k=v) → attr.<clé>.
        if let Some(i) = col_of("attrs") {
            for pair in cell(i).split(';') {
                if let Some((k, v)) = pair.trim().split_once('=') {
                    rec.insert(format!("attr.{}", k.trim()), v.trim().to_string());
                }
            }
        }
        for (i, key) in &attr_cols {
            let v = cell(*i).trim().to_string();
            if !v.is_empty() {
                rec.insert(format!("attr.{key}"), v);
            }
        }
        // Colonne `links` consolidée (rel:cible;rel:cible) → colonnes relation.
        if let Some(i) = col_of("links") {
            for pair in cell(i).split(';') {
                if let Some((rel, to)) = pair.trim().split_once(':') {
                    let entry = rec.entry(rel.trim().to_string()).or_default();
                    if !entry.is_empty() {
                        entry.push(';');
                    }
                    entry.push_str(to.trim());
                }
            }
        }
        for (i, rel) in &rel_cols {
            let v = cell(*i).trim().to_string();
            if !v.is_empty() {
                rec.insert(rel.clone(), v);
            }
        }
        records.push(rec);
    }

    // Colonnes de sortie : réservées d'abord, puis attrs/relation triés.
    let mut out_headers: Vec<String> = RESERVED
        .iter()
        .filter(|h| **h != "pid" || records.iter().any(|r| r.contains_key("pid")))
        .map(|h| h.to_string())
        .collect();
    let mut extra: Vec<String> = records
        .iter()
        .flat_map(|r| r.keys())
        .filter(|k| !out_headers.contains(k))
        .cloned()
        .collect();
    extra.sort();
    extra.dedup();
    out_headers.extend(extra);

    let mut wtr = csv::Writer::from_path(out_csv)
        .with_context(|| format!("écriture CSV impossible : {}", out_csv.display()))?;
    wtr.write_record(&out_headers)?;
    for rec in &records {
        wtr.write_record(
            out_headers
                .iter()
                .map(|h| rec.get(h).map(String::as_str).unwrap_or_default()),
        )?;
    }
    wtr.flush()?;
    Ok(records.len())
}

/// Colonnes réservées du loader (`tables.rs`) — copie pour l'import (la
/// liste canonique vit dans `tables::RESERVED`, non publique).
const RESERVED: &[&str] = &[
    "id", "kind", "title", "status", "revision", "owner", "doc", "section", "context", "body", "pid",
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Status;

    fn sample() -> Vec<XlsxRow> {
        let mut attrs = BTreeMap::new();
        attrs.insert("priority".to_string(), "must".to_string());
        vec![
            XlsxRow {
                id: "REQ-0001".into(),
                uid: "REQ-AEB-0001".into(),
                kind: "requirement".into(),
                title: "Freinage Unicode éàüΩ".into(),
                status: Status::Draft.as_str().to_string(),
                revision: 3,
                owner: "qa".into(),
                section: "1. Portée".into(),
                context: "AEB".into(),
                body: "L'AEB doit freiner.\n\nRationale: sécurité.".into(),
                links: vec![("verified_by".to_string(), "TC-0001".to_string())],
                attrs,
            },
            XlsxRow {
                id: "IO-0001".into(),
                uid: "IO-0001".into(),
                kind: "signal".into(),
                title: "Signal E/S 1".into(),
                status: Status::Draft.as_str().to_string(),
                revision: 1,
                owner: String::new(),
                section: String::new(),
                context: String::new(),
                body: String::new(),
                links: vec![("output".to_string(), "IO-0002".to_string())],
                attrs: BTreeMap::new(),
            },
        ]
    }

    #[test]
    fn roundtrip_export_import_et_ingestion_projet() -> Result<()> {
        let rows = sample();
        let bytes = export_rows(&rows, "Exigences")?;
        assert!(bytes.starts_with(&[0x50, 0x4B]), "magie ZIP `PK` attendue");
        let dir = std::env::temp_dir().join(format!("tessagraph-xlsx-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let xlsx = dir.join("srs.xlsx");
        std::fs::write(&xlsx, &bytes)?;
        let out = dir.join("io.csv");
        let n = import_to_csv(&xlsx, &out)?;
        assert_eq!(n, 2, "deux objets importés");
        let csv_text = std::fs::read_to_string(&out)?;
        assert!(csv_text.contains("Freinage Unicode éàüΩ"), "csv : {csv_text}");
        assert!(csv_text.contains("Rationale: sécurité."), "csv : {csv_text}");
        assert!(csv_text.contains("verified_by"), "colonne relation attendue");
        assert!(csv_text.contains("attr.priority"), "colonne attr attendue");

        // Le CSV est immédiatement ingérable : Project::load voit les objets.
        let root = dir.join("proj");
        crate::store::Project::init(&root, "Test", "TST")?;
        std::fs::create_dir_all(root.join("tables"))?;
        std::fs::copy(&out, root.join("tables").join("io.csv"))?;
        let project = crate::store::Project::load(&root)?;
        assert_eq!(project.items.len(), 2, "ingestion complète");
        let it = project
            .items
            .get("REQ-0001")
            .context("REQ-0001 doit être ingéré")?;
        assert_eq!(it.title, "Freinage Unicode éàüΩ");
        assert!(it.body.contains("Rationale: sécurité."), "corps : {}", it.body);
        assert!(
            it.links
                .iter()
                .any(|l| l.rel == "verified_by" && l.to == "TC-0001"),
            "relation restituée"
        );
        assert_eq!(it.attrs.get("priority").map(String::as_str), Some("must"));
        Ok(())
    }
}
