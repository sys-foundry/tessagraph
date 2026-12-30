//! Excel import / export (`.xlsx`) — standalone module, zero HTTP coupling.
//!
//! Export: a one-sheet "items" workbook, frozen header, columns
//! `id, uid, pid, kind, title, status, revision, owner, doc, section, context,
//! statement, rationale, links`, then one `attr.<key>` per attribute — fed by
//! flat rows
//! (`XlsxRow`) that the server or the CLI build from the project.
//!
//! Import: read the FIRST sheet (calamine), minimal validation
//! of `id` + `title` columns, writing a `tables/` CSV immediately
//! ingestible by `Project::load` (petgraph, tantivy) — the reserved columns
//! of the loader (`tables.rs`) + `attr.<key>` columns + one
//! RELATION column per vocabulary (targets separated by `;`).

use crate::config::DocDef;
use crate::model::WorkItem;
use crate::store::Project;
use anyhow::{bail, Context, Result};
use calamine::{open_workbook, open_workbook_from_rs, Reader, Xlsx};
use rust_xlsxwriter::Workbook;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// An exportable row — flat copy of an item with its composed
/// composed (`uid`) already computed (depends on the project, not the xlsx format).
#[derive(Debug, Clone)]
pub struct XlsxRow {
    pub id: String,
    pub uid: String,
    /// Project-global identifier; `uid` is only its display form.
    pub pid: String,
    pub kind: String,
    pub title: String,
    pub status: String,
    pub revision: u32,
    pub owner: String,
    /// Explicit document assignment.
    pub doc: String,
    pub section: String,
    pub context: String,
    pub body: String,
    /// (relation, target) — same shape as `WorkItem::links`.
    pub links: Vec<(String, String)>,
    pub attrs: BTreeMap<String, String>,
}

impl XlsxRow {
    /// Row of an item; `uid` is its composed identifier.
    pub fn of(item: &WorkItem, uid: String) -> XlsxRow {
        XlsxRow {
            id: item.id.clone(),
            uid,
            pid: item.pid.clone(),
            kind: item.kind.to_string(),
            title: item.title.clone(),
            status: item.status.as_str().to_string(),
            revision: item.revision,
            owner: item.owner.clone(),
            doc: item.doc.clone(),
            section: item.section.clone(),
            context: item.context.clone(),
            body: item.body.clone(),
            links: item.links.iter().map(|l| (l.rel.clone(), l.to.clone())).collect(),
            attrs: item.attrs.clone(),
        }
    }
}

/// Workbook of one document: its items, sorted by id.
pub fn export_doc(project: &Project, doc: &DocDef) -> Result<Vec<u8>> {
    let mut items = project.doc_items(doc);
    items.sort_by(|a, b| a.id.cmp(&b.id));
    let context = project.doc_context(&doc.id);
    let rows: Vec<XlsxRow> = items
        .into_iter()
        .map(|item| XlsxRow::of(item, crate::render::item_document_id(project, item, &context)))
        .collect();
    export_rows(&rows, &doc.title)
}

/// Fixed export columns (workbook order).
const HEADERS: [&str; 14] = [
    "id",
    "uid",
    "pid",
    "kind",
    "title",
    "status",
    "revision",
    "owner",
    "doc",
    "section",
    "context",
    "statement",
    "rationale",
    "links",
];

/// Splits a body into (statement, rationale) — same convention as the
/// Grid view: `Rationale:` marker at line start.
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

/// Exports the rows into a `.xlsx` workbook ("items" sheet, frozen
/// header) — bytes in memory, the caller chooses the fate (HTTP, file).
pub fn export_rows(rows: &[XlsxRow], doc_title: &str) -> Result<Vec<u8>> {
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    ws.set_name("items").context("xlsx sheet name")?;
    // Frozen header: the first row stays visible while scrolling.
    ws.set_freeze_panes(1, 0).context("freeze the xlsx header")?;
    // One column per attribute: a value may hold any character, so packing
    // several of them in one cell could not be read back.
    let keys: BTreeSet<&String> = rows.iter().flat_map(|r| r.attrs.keys()).collect();
    let headers = HEADERS
        .iter()
        .map(|h| h.to_string())
        .chain(keys.iter().map(|k| format!("attr.{k}")));
    for (col, h) in headers.enumerate() {
        let col16 = u16::try_from(col).context("xlsx column out of range (u16)")?;
        ws.write(0, col16, h).context("writing the xlsx header")?;
    }
    for (i, r) in rows.iter().enumerate() {
        let row = u32::try_from(i + 1).context("xlsx row out of range (u32)")?;
        let (stmt, rat) = split_statement(&r.body);
        let links = r
            .links
            .iter()
            .map(|(rel, to)| format!("{rel}:{to}"))
            .collect::<Vec<_>>()
            .join(";");
        let cells = [
            r.id.clone(),
            r.uid.clone(),
            r.pid.clone(),
            r.kind.clone(),
            r.title.clone(),
            r.status.clone(),
            r.revision.to_string(),
            r.owner.clone(),
            r.doc.clone(),
            r.section.clone(),
            r.context.clone(),
            stmt,
            rat,
            links,
        ];
        let attrs = keys.iter().map(|k| r.attrs.get(*k).cloned().unwrap_or_default());
        for (col, v) in cells.into_iter().chain(attrs).enumerate() {
            let col16 = u16::try_from(col).context("xlsx column out of range (u16)")?;
            ws.write(row, col16, v)
                .with_context(|| format!("writing row {} (col {})", i + 2, col))?;
        }
    }
    let _ = doc_title; // the title lives in the file name (caller's choice)
    wb.save_to_buffer().context("xlsx serialization")
}

/// Converts an `.xlsx` workbook into a `tables/` CSV: reads the FIRST sheet,
/// validates the minimal columns (`id`, `title`) and writes a CSV that
/// `Project::load` ingests as-is. Returns the number of items written.
pub fn import_to_csv(xlsx_path: &Path, out_csv: &Path) -> Result<usize> {
    let wb = open_workbook(xlsx_path)
        .with_context(|| format!("cannot read the xlsx file: {}", xlsx_path.display()))?;
    import_workbook(wb, out_csv)
}

/// Bytes variant (v0.1.1, UI import) — same logic on a workbook received
/// in memory (body of `POST /api/import/xlsx`), without a temp file.
pub fn import_bytes_to_csv(data: &[u8], out_csv: &Path) -> Result<usize> {
    let wb: Xlsx<std::io::Cursor<&[u8]>> = open_workbook_from_rs(std::io::Cursor::new(data))
        .map_err(anyhow::Error::msg)
        .with_context(|| "lecture xlsx impossible")?;
    import_workbook(wb, out_csv)
}

/// Import a workbook into a table of a project, or leave the project as it was:
/// the former table comes back when `read`, which loads the project again,
/// fails with the new one (an id that exists elsewhere, for instance).
pub fn import_into_project(out_csv: &Path, data: &[u8], read: impl FnOnce() -> Result<()>) -> Result<usize> {
    if let Some(dir) = out_csv.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    }
    let former = match std::fs::read(out_csv) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", out_csv.display())),
    };
    let imported = import_bytes_to_csv(data, out_csv)?;
    if let Err(e) = read() {
        match former {
            Some(bytes) => crate::store::write_atomic(out_csv, &bytes)?,
            None => std::fs::remove_file(out_csv)?,
        }
        return Err(e.context("import refused, nothing was changed"));
    }
    Ok(imported)
}

/// Common body — reads the workbook's FIRST sheet and writes the CSV.
fn import_workbook<R: std::io::Read + std::io::Seek>(mut wb: Xlsx<R>, out_csv: &Path) -> Result<usize> {
    let sheet = wb
        .sheet_names()
        .first()
        .cloned()
        .context("workbook without a sheet")?;
    let range = wb
        .worksheet_range(&sheet)
        .with_context(|| format!("sheet `{sheet}` unreadable"))?;
    let mut data = range.rows();
    // Fixed columns are read whatever their case; attribute and relation names
    // keep theirs.
    let names: Vec<String> = data
        .next()
        .context("empty sheet: no header row")?
        .iter()
        .map(|c| c.to_string().trim().to_string())
        .collect();
    let headers: Vec<String> = names.iter().map(|h| h.to_ascii_lowercase()).collect();
    let col_of = |name: &str| headers.iter().position(|h| h == name);
    let id_col = col_of("id").context("required column `id` is missing")?;
    let title_col = col_of("title").context("required column `title` is missing")?;

    // Dynamic columns discovered in the sheet: `attr.<key>` and
    // relation columns (any header neither reserved nor special).
    const SPECIAL: &[&str] = &["uid", "statement", "rationale", "links", "attrs"];
    let mut attr_cols: BTreeMap<usize, String> = BTreeMap::new();
    let mut rel_cols: BTreeMap<usize, String> = BTreeMap::new();
    for (i, (h, name)) in headers.iter().zip(&names).enumerate() {
        if i == id_col || i == title_col || h.is_empty() {
            continue;
        }
        if h.starts_with("attr.") {
            let key = name.split_once('.').map_or("", |(_, key)| key.trim());
            attr_cols.insert(i, key.to_string());
        } else if !RESERVED.contains(&h.as_str()) && !SPECIAL.contains(&h.as_str()) {
            rel_cols.insert(i, name.clone());
        }
    }

    // A CSV row = reserved fields + accumulated attrs + accumulated relations.
    let mut records: Vec<BTreeMap<String, String>> = Vec::new();
    for (n, row) in data.enumerate() {
        let cell = |i: usize| row.get(i).map(|c| c.to_string()).unwrap_or_default();
        let id = cell(id_col).trim().to_string();
        let title = cell(title_col).trim().to_string();
        // A row left empty is skipped; anything else is data that must not be
        // lost without a word.
        if row.iter().all(|c| c.to_string().trim().is_empty()) {
            continue;
        }
        if id.is_empty() || title.is_empty() {
            bail!("line {}: `id` and `title` are required", n + 2);
        }
        let mut rec: BTreeMap<String, String> = BTreeMap::new();
        for name in [
            "pid", "kind", "status", "revision", "owner", "doc", "section", "context",
        ] {
            if let Some(i) = col_of(name) {
                let v = cell(i).trim().to_string();
                if !v.is_empty() {
                    rec.insert(name.to_string(), v);
                }
            }
        }
        rec.insert("id".to_string(), id);
        rec.insert("title".to_string(), title);
        // Body: statement+rationale recombination when present, else `body`.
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
        // Consolidated `attrs` column (k=v;k=v) → attr.<key>.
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
        // Consolidated `links` column (rel:target;rel:target) → relation columns.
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

    // Output columns: reserved first, then sorted attrs/relations.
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

    let mut wtr = csv::Writer::from_writer(Vec::new());
    wtr.write_record(&out_headers)?;
    for rec in &records {
        wtr.write_record(
            out_headers
                .iter()
                .map(|h| rec.get(h).map(String::as_str).unwrap_or_default()),
        )?;
    }
    let bytes = wtr.into_inner().map_err(|e| anyhow::anyhow!("{e}"))?;
    let text = String::from_utf8(bytes).context("the generated CSV is not UTF-8")?;

    // The project loader reads the result before anything is written: a wrong
    // sheet must not replace a good table nor make the project unloadable.
    let source = out_csv.display().to_string();
    let mut ids = BTreeSet::new();
    for item in crate::tables::parse(&source, &text).context("the sheet does not make a valid table")? {
        if !ids.insert(item.id.clone()) {
            bail!("`{}` appears twice in the sheet", item.id);
        }
    }
    crate::store::write_atomic(out_csv, text.as_bytes())
        .with_context(|| format!("cannot write CSV: {}", out_csv.display()))?;
    Ok(records.len())
}

/// Loader reserved columns (`tables.rs`) — copy for the import (the
/// canonical list lives in `tables::RESERVED`, not public).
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
                pid: String::new(),
                kind: "requirement".into(),
                title: "Braking Unicode ΩØø".into(),
                status: Status::Draft.as_str().to_string(),
                revision: 3,
                owner: "qa".into(),
                doc: String::new(),
                section: "1. Scope".into(),
                context: "AEB".into(),
                body: "The AEB must brake.\n\nRationale: safety.".into(),
                links: vec![("verified_by".to_string(), "TC-0001".to_string())],
                attrs,
            },
            XlsxRow {
                id: "IO-0001".into(),
                uid: "IO-0001".into(),
                pid: String::new(),
                kind: "signal".into(),
                title: "Signal E/S 1".into(),
                status: Status::Draft.as_str().to_string(),
                revision: 1,
                owner: String::new(),
                doc: String::new(),
                section: String::new(),
                context: String::new(),
                body: String::new(),
                links: vec![("output".to_string(), "IO-0002".to_string())],
                attrs: BTreeMap::new(),
            },
        ]
    }

    #[test]
    fn a_round_trip_keeps_every_field() {
        let mut item = WorkItem::new("REQ-0001", crate::model::Kind::Requirement(), "T");
        item.pid = "PR-0042".into();
        item.doc = "STP".into();
        item.attrs.insert("notes".into(), "alpha;beta=1".into());
        item.attrs.insert("doorsId".into(), "X:1".into());
        item.add_link("verified_by", "TC-0001");
        let bytes = export_rows(&[XlsxRow::of(&item, "REQ-0042".into())], "D").unwrap();
        let out = std::env::temp_dir().join(format!("tsg-xlsx-round-{}.csv", std::process::id()));
        import_bytes_to_csv(&bytes, &out).unwrap();
        let text = std::fs::read_to_string(&out).unwrap();
        let mut back = crate::tables::parse("t.csv", &text).unwrap().remove(0);
        back.table = false;
        assert_eq!(back, item);

        // A row the loader would refuse leaves the table as it was.
        let mut bad = XlsxRow::of(&item, String::new());
        for edit in [
            |r: &mut XlsxRow| r.kind = String::new(),
            |r: &mut XlsxRow| r.status = "nonsense".into(),
        ] {
            edit(&mut bad);
            let bytes = export_rows(&[bad.clone()], "D").unwrap();
            assert!(import_bytes_to_csv(&bytes, &out).is_err());
            bad = XlsxRow::of(&item, String::new());
        }
        let twice = [
            XlsxRow::of(&item, String::new()),
            XlsxRow::of(&item, String::new()),
        ];
        assert!(import_bytes_to_csv(&export_rows(&twice, "D").unwrap(), &out).is_err());
        assert_eq!(std::fs::read_to_string(&out).unwrap(), text);
        std::fs::remove_file(&out).unwrap();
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
        assert_eq!(n, 2, "two items imported");
        let csv_text = std::fs::read_to_string(&out)?;
        assert!(csv_text.contains("Braking Unicode ΩØø"), "csv: {csv_text}");
        assert!(csv_text.contains("Rationale: safety."), "csv: {csv_text}");
        assert!(csv_text.contains("verified_by"), "colonne relation attendue");
        assert!(csv_text.contains("attr.priority"), "colonne attr attendue");

        // The CSV is immediately ingestible: Project::load sees the items.
        let root = dir.join("proj");
        crate::store::Project::init(&root, "Test", "TST")?;
        std::fs::create_dir_all(root.join("tables"))?;
        std::fs::copy(&out, root.join("tables").join("io.csv"))?;
        let project = crate::store::Project::load(&root)?;
        assert_eq!(project.items.len(), 2, "full ingestion");
        let it = project
            .items
            .get("REQ-0001")
            .context("REQ-0001 must be ingested")?;
        assert_eq!(it.title, "Braking Unicode ΩØø");
        assert!(it.body.contains("Rationale: safety."), "body: {}", it.body);
        assert!(
            it.links
                .iter()
                .any(|l| l.rel == "verified_by" && l.to == "TC-0001"),
            "relation restored"
        );
        assert_eq!(it.attrs.get("priority").map(String::as_str), Some("must"));
        Ok(())
    }

    // -- ajout couverture : split_statement, imports partiels, colonnes dynamiques, octets --

    fn dossier(tag: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let d = std::env::temp_dir().join(format!("tsg-xlsx2-{tag}-{}", nanos + std::process::id() as u128));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Writes an arbitrary workbook: rows of strings, first = headers.
    fn ecrire_classeur(chemin: &Path, feuille: &str, lignes: &[Vec<&str>]) {
        let mut wb = Workbook::new();
        let ws = wb.add_worksheet();
        ws.set_name(feuille).unwrap();
        for (i, ligne) in lignes.iter().enumerate() {
            for (c, v) in ligne.iter().enumerate() {
                ws.write(u32::try_from(i).unwrap(), u16::try_from(c).unwrap(), *v)
                    .unwrap();
            }
        }
        wb.save(chemin).unwrap();
    }

    #[test]
    fn split_statement_reconnait_trois_formes() {
        assert_eq!(
            split_statement("The system brakes.\n\nRationale: safety."),
            ("The system brakes.".to_string(), "safety.".to_string())
        );
        assert_eq!(
            split_statement("Rationale: alone at the start"),
            (String::new(), "alone at the start".to_string())
        );
        assert_eq!(
            split_statement("  corps brut  "),
            ("corps brut".to_string(), String::new())
        );
    }

    #[test]
    fn import_refuse_la_feuille_sans_colonne_id() {
        let dir = dossier("no-id");
        let xlsx = dir.join("no-id.xlsx");
        ecrire_classeur(&xlsx, "items", &[vec!["title"], vec!["x"]]);
        assert!(import_to_csv(&xlsx, &dir.join("out.csv")).is_err());
    }

    #[test]
    fn import_saute_les_lignes_vides_et_refuse_les_partielles() {
        let dir = dossier("partielles");
        let xlsx = dir.join("partiel.xlsx");
        ecrire_classeur(
            &xlsx,
            "items",
            &[
                vec!["id", "title"],
                vec!["", ""],         // empty: silently ignored
                vec!["REQ-0001", ""], // id without title: rejected
            ],
        );
        let err = import_to_csv(&xlsx, &dir.join("out.csv")).unwrap_err();
        assert!(err.to_string().contains("`id` and `title`"), "{err}");
        // Neither one nor the other, but a statement: it would be lost.
        ecrire_classeur(
            &xlsx,
            "items",
            &[vec!["id", "title", "statement"], vec!["", "", "Shall brake."]],
        );
        let err = import_to_csv(&xlsx, &dir.join("out.csv")).unwrap_err();
        assert!(err.to_string().contains("line 2"), "{err}");
    }

    #[test]
    fn import_extrait_statement_rationale_attrs_links_et_pid() {
        let dir = dossier("colonnes");
        let xlsx = dir.join("complet.xlsx");
        ecrire_classeur(
            &xlsx,
            "items",
            &[
                vec![
                    "id",
                    "title",
                    "kind",
                    "statement",
                    "rationale",
                    "attrs",
                    "links",
                    "pid",
                    "attr.critical",
                ],
                vec![
                    "REQ-0001",
                    "Braking",
                    "requirement",
                    "The system brakes.",
                    "safety",
                    "priority=must;asil=B",
                    "verified_by:TC-0001;verified_by:TC-0002",
                    "PR-42",
                    "high",
                ],
            ],
        );
        let out = dir.join("out.csv");
        let n = import_to_csv(&xlsx, &out).unwrap();
        assert_eq!(n, 1);
        let csv = std::fs::read_to_string(&out).unwrap();
        assert!(csv.contains("pid"), "pid column kept: {csv}");
        assert!(csv.contains("PR-42"), "{csv}");
        assert!(csv.contains("Rationale: safety"), "recombined body: {csv}");
        assert!(csv.contains("attr.priority"), "{csv}");
        assert!(csv.contains("attr.critical"), "discovered attr.* column: {csv}");
        assert!(csv.contains("must"), "{csv}");
        assert!(
            csv.contains("verified_by"),
            "relation rebuilt from `links`: {csv}"
        );
        assert!(csv.contains("TC-0002"), "{csv}");
    }

    #[test]
    fn import_bytes_lit_un_classeur_en_memoire() {
        let rows = vec![XlsxRow {
            id: "REQ-0001".into(),
            uid: String::new(),
            pid: String::new(),
            kind: "requirement".into(),
            title: "Braking".into(),
            status: "draft".into(),
            revision: 1,
            owner: String::new(),
            doc: String::new(),
            section: String::new(),
            context: String::new(),
            body: "corps".into(),
            links: Vec::new(),
            attrs: BTreeMap::new(),
        }];
        let bytes = export_rows(&rows, "Title").unwrap();
        let dir = dossier("octets");
        let out = dir.join("out.csv");
        let n = import_bytes_to_csv(&bytes, &out).unwrap();
        assert_eq!(n, 1);
        assert!(std::fs::read_to_string(&out).unwrap().contains("Braking"));
    }
}
