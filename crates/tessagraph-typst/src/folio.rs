//! Printed folio, after ISO 5457:1999 with its amendment 1:2010 (sheet, borders,
//! frame, grid, marks) and ISO 7200:2004 (title block).
//!
//! Sheets are A3 or A4 in landscape. The frame leaves a border of 20 mm on the
//! left, to file the sheet, and of 10 mm elsewhere. The grid reference band
//! stands in that border, outside the frame. The title block is 180 mm wide, in
//! the bottom right corner of the frame. ISO 5457 gives no size for the drawing
//! space of an A4 sheet in landscape: the borders of the other sizes are used.
//!
//! The folio SVG (produced by `tessagraph-layout`) is fitted above the title
//! block. The page is set explicitly (`width`/`height`, `margin: 0mm`) and every
//! element is placed in absolute millimetres from its corner.

use anyhow::{bail, Result};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use tessagraph_core::doclib::Document;
use tessagraph_core::docspec::DocSpec;
use tessagraph_core::store::Project;

/// Width of the grid reference band, outside the frame (ISO 5457, 4.2).
const BAND: f64 = 5.0;
/// Borders: filing margin on the left, 10 mm elsewhere (ISO 5457, 4.2).
const MARGIN_BINDING: f64 = 20.0;
const MARGIN_OTHER: f64 = 10.0;
/// Line widths: frame and centring marks, then grid (ISO 5457, 4.2 to 4.4).
const FRAME_LINE: f64 = 0.7;
const GRID_LINE: f64 = 0.35;
/// What the line of the frame leaves of the band, for letters and numbers.
const CLEAR_BAND: f64 = BAND - FRAME_LINE;
/// Length of a grid field, counted from the axes of the sheet (4.4).
const FIELD: f64 = 50.0;
/// How far a centring mark enters the drawing space (4.3).
const CENTRING: f64 = 10.0;
/// The two rectangles of a trimming mark (4.5).
const TRIM_LONG: f64 = 10.0;
const TRIM_SHORT: f64 = 5.0;
/// Size of the font whose capitals are 3.5 mm high (4.4): those of Carlito, the
/// font of the sheet, are 1314/2048 of its size.
const GRID_FONT: f64 = 3.5 * 2048.0 / 1314.0;
/// Clearance between the diagram and the title block, then the frame. Beside the
/// frame, the diagram stays clear of the centring marks.
const CLEARANCE: f64 = 4.0;
const SIDE_CLEARANCE: f64 = CENTRING + 2.0;
/// Rows of the title block: fixed, so that no field can push it into the
/// diagram. The title has two lines, the others one.
const TITLE_ROWS: [f64; 4] = [10.0, 14.0, 10.0, 10.0];
const TITLE_WIDTH: f64 = 180.0;
/// Rows of the grid, from the top. I and O are not used (4.4).
const LETTERS: [&str; 6] = ["A", "B", "C", "D", "E", "F"];
const FADED: &str = "#5a6f68";

/// ISO paper format (landscape).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaperFormat {
    /// A3 landscape (420 × 297 mm) — default.
    #[default]
    A3,
    /// A4 landscape (297 × 210 mm).
    A4,
}

impl FromStr for PaperFormat {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "a3" => Ok(PaperFormat::A3),
            "a4" => Ok(PaperFormat::A4),
            other => bail!("unknown format `{other}` (expected: a3|a4)"),
        }
    }
}

impl PaperFormat {
    /// Designation, printed in the border.
    fn name(self) -> &'static str {
        match self {
            PaperFormat::A3 => "A3",
            PaperFormat::A4 => "A4",
        }
    }

    /// Page dimensions in millimetres (landscape).
    pub fn page_mm(self) -> (f64, f64) {
        match self {
            PaperFormat::A3 => (420.0, 297.0),
            PaperFormat::A4 => (297.0, 210.0),
        }
    }
}

/// Dimensions derived from a format: page, origin and size of the drawing space,
/// which the frame surrounds, all in millimetres from the page corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dims {
    pub page_w: f64,
    pub page_h: f64,
    /// Drawing space: x = filing margin (20 mm).
    pub content_x: f64,
    /// Drawing space: y = top border (10 mm).
    pub content_y: f64,
    pub content_w: f64,
    pub content_h: f64,
}

impl Dims {
    pub fn new(format: PaperFormat) -> Self {
        let (page_w, page_h) = format.page_mm();
        Self {
            page_w,
            page_h,
            content_x: MARGIN_BINDING,
            content_y: MARGIN_OTHER,
            content_w: page_w - MARGIN_BINDING - MARGIN_OTHER,
            content_h: page_h - 2.0 * MARGIN_OTHER,
        }
    }

    fn right(&self) -> f64 {
        self.content_x + self.content_w
    }

    fn bottom(&self) -> f64 {
        self.content_y + self.content_h
    }

    /// Lines between the columns of the grid, from left to right.
    fn columns(&self) -> Vec<f64> {
        field_lines(self.page_w, self.content_x, self.right())
    }

    /// Lines between the rows of the grid, from top to bottom.
    fn rows(&self) -> Vec<f64> {
        field_lines(self.page_h, self.content_y, self.bottom())
    }
}

/// Lines every 50 mm on both sides of the axis of the sheet, inside the frame.
/// A line that would leave less than half a field in a corner is left out: the
/// field of that corner is longer (ISO 5457, 4.4 and table 2).
fn field_lines(page: f64, from: f64, to: f64) -> Vec<f64> {
    let axis = page / 2.0;
    let kept = (1..)
        .map(|n| f64::from(n) * FIELD)
        .take_while(|reach| axis - reach >= from.min(page - to) + FIELD / 2.0);
    let mut lines = vec![axis];
    for reach in kept {
        lines.insert(0, axis - reach);
        lines.push(axis + reach);
    }
    lines
}

/// ISO 7200 title block data, common to all folios of a document.
pub struct Cartouche {
    pub legal_owner: String,
    pub identification: String,
    pub title: String,
    pub supplementary_title: String,
    pub doc_type: String,
    pub revision: String,
    pub date: String,
    /// Who prepared the document.
    pub creator: String,
    /// Who approved it.
    pub approver: String,
    pub folio_total: usize,
}

impl Cartouche {
    /// Title block of the diagram of a document. The people, the owner and the
    /// code come from the attributes of the document. Without them, the owner is
    /// the project, the code is `KEY-DOC`, and the people stay empty.
    pub fn for_document(
        project: &Project,
        doc: &str,
        title: &str,
        revision: u32,
        folio_total: usize,
    ) -> Self {
        let spec = DocSpec::load(&project.root, doc).ok().flatten();
        let attr = |key: &str| {
            let value = spec.as_ref().map_or("", |spec| spec.attr(key));
            Some(value.trim().to_string()).filter(|value| !value.is_empty())
        };
        // The date of issue is the one of the release, when this revision is one.
        let released = Document::load(&project.root, doc)
            .ok()
            .and_then(|d| d.release)
            .filter(|release| release.revision == revision && !release.date.trim().is_empty())
            .map(|release| release.date.chars().take(10).collect());
        Self {
            legal_owner: attr("legal_owner").unwrap_or_else(|| project.config.project.clone()),
            identification: attr("doc_code").unwrap_or_else(|| format!("{}-{doc}", project.config.key)),
            title: title.to_string(),
            supplementary_title: String::new(),
            doc_type: "Architecture diagram".to_string(),
            revision: revision.to_string(),
            date: released.unwrap_or_else(tessagraph_core::baseline::today_iso),
            creator: attr("creator").unwrap_or_default(),
            approver: attr("approver").unwrap_or_default(),
            folio_total,
        }
    }

    /// Fields that ISO 7200 makes mandatory and that this title block lacks.
    pub fn missing(&self) -> Vec<&'static str> {
        [
            ("legal_owner", &self.legal_owner),
            ("title", &self.title),
            ("creator", &self.creator),
            ("approver", &self.approver),
        ]
        .into_iter()
        .filter(|(_, value)| value.trim().is_empty())
        .map(|(name, _)| name)
        .collect()
    }
}

fn mm(v: f64) -> String {
    format!("{:.2}mm", v)
}

/// Title-block field: small capitalised legend + value (or "—"), cut at
/// `max_chars` with an ellipsis and clipped to the `row` it stands in.
fn field(label: &str, value: &str, row: usize, max_chars: usize) -> String {
    let value = value.trim();
    let v = if value.is_empty() {
        "—".to_string()
    } else {
        let mut text: String = value.chars().take(max_chars).collect();
        if value.chars().count() > max_chars {
            text.pop();
            text.push('…');
        }
        format!("#text(size: 9pt)[{}]", super::esc_typst(&text))
    };
    let height = TITLE_ROWS.get(row).copied().unwrap_or(BAND);
    format!(
        "#block(width: 100%, height: {}, inset: (x: 5pt, y: 4pt), clip: true)[#set par(leading: 0.5em); #text(size: 6pt, fill: rgb(\"{FADED}\"))[{}] \\ {}]",
        mm(height),
        label,
        v
    )
}

/// Straight line from a point of the page, over `dx` and `dy` millimetres.
fn line(x: f64, y: f64, dx: f64, dy: f64, width: f64) -> String {
    format!(
        "#place(top + left, dx: {}, dy: {}, line(start: (0mm, 0mm), end: ({}, {}), stroke: {} + black))\n",
        mm(x),
        mm(y),
        mm(dx),
        mm(dy),
        mm(width)
    )
}

/// Rectangle drawn outside the given area: its line does not eat into it.
fn surround(x: f64, y: f64, w: f64, h: f64, width: f64) -> String {
    format!(
        "#place(top + left, dx: {:.3}mm, dy: {:.3}mm, rect(width: {}, height: {}, stroke: {} + black))\n",
        x - width / 2.0,
        y - width / 2.0,
        mm(w + width),
        mm(h + width),
        mm(width)
    )
}

/// Letter, number or sheet size, 3.5 mm high, centred in a field of the band.
fn zone_label(x: f64, y: f64, w: f64, h: f64, label: &str) -> String {
    format!(
        "#place(top + left, dx: {}, dy: {}, box(width: {}, height: {}, align(center + horizon, text(size: {GRID_FONT:.3}mm, top-edge: \"cap-height\", bottom-edge: \"baseline\")[{label}])))\n",
        mm(x),
        mm(y),
        mm(w),
        mm(h)
    )
}

/// Trimming marks: two overlapping rectangles in each corner of the sheet.
fn trimming_marks(d: &Dims) -> String {
    let mut out = String::new();
    for (w, h) in [(TRIM_LONG, TRIM_SHORT), (TRIM_SHORT, TRIM_LONG)] {
        for x in [0.0, d.page_w - w] {
            for y in [0.0, d.page_h - h] {
                out.push_str(&format!(
                    "#place(top + left, dx: {}, dy: {}, rect(width: {}, height: {}, fill: black))\n",
                    mm(x),
                    mm(y),
                    mm(w),
                    mm(h)
                ));
            }
        }
    }
    out
}

/// Frame, grid, centring and trimming marks of a folio.
fn frame_typ(d: &Dims, format: PaperFormat) -> String {
    let (left, top, right, bottom) = (d.content_x, d.content_y, d.right(), d.bottom());
    let mut out = trimming_marks(d);
    out.push_str(&surround(
        left - BAND,
        top - BAND,
        d.content_w + 2.0 * BAND,
        d.content_h + 2.0 * BAND,
        GRID_LINE,
    ));
    out.push_str(&surround(left, top, d.content_w, d.content_h, FRAME_LINE));

    // An A4 sheet has its grid at the top and on the right only.
    let everywhere = format == PaperFormat::A3;
    let (axis_x, axis_y) = (d.page_w / 2.0, d.page_h / 2.0);
    let columns = d.columns();
    let rows = d.rows();
    // The centring marks already draw the line of the axes.
    for &x in columns.iter().filter(|x| **x != axis_x) {
        out.push_str(&line(x, top - BAND, 0.0, BAND, GRID_LINE));
        if everywhere {
            out.push_str(&line(x, bottom, 0.0, BAND, GRID_LINE));
        }
    }
    for &y in rows.iter().filter(|y| **y != axis_y) {
        out.push_str(&line(right, y, BAND, 0.0, GRID_LINE));
        if everywhere {
            out.push_str(&line(left - BAND, y, BAND, 0.0, GRID_LINE));
        }
    }
    let edges = |lines: &[f64], from: f64, to: f64| {
        let starts = std::iter::once(from).chain(lines.iter().copied());
        let ends = lines.iter().copied().chain(std::iter::once(to));
        starts.zip(ends).collect::<Vec<_>>()
    };
    let columns = edges(&columns, left, right);
    for (n, &(from, to)) in columns.iter().enumerate() {
        let number = (n + 1).to_string();
        out.push_str(&zone_label(from, top - BAND, to - from, CLEAR_BAND, &number));
        // The size of the sheet takes the place of the last number at the bottom.
        if n + 1 == columns.len() {
            out.push_str(&zone_label(
                from,
                bottom + FRAME_LINE,
                to - from,
                CLEAR_BAND,
                format.name(),
            ));
        } else if everywhere {
            out.push_str(&zone_label(
                from,
                bottom + FRAME_LINE,
                to - from,
                CLEAR_BAND,
                &number,
            ));
        }
    }
    for (&(from, to), letter) in edges(&rows, top, bottom).iter().zip(LETTERS) {
        out.push_str(&zone_label(
            right + FRAME_LINE,
            from,
            CLEAR_BAND,
            to - from,
            letter,
        ));
        if everywhere {
            out.push_str(&zone_label(left - BAND, from, CLEAR_BAND, to - from, letter));
        }
    }

    // On an A4 sheet the title block stands on the axis: the mark stops there.
    let below = if right - TITLE_WIDTH < axis_x {
        0.0
    } else {
        CENTRING
    };
    let reach = BAND + CENTRING;
    out.push_str(&line(axis_x, top - BAND, 0.0, reach, FRAME_LINE));
    out.push_str(&line(axis_x, bottom - below, 0.0, BAND + below, FRAME_LINE));
    out.push_str(&line(left - BAND, axis_y, reach, 0.0, FRAME_LINE));
    out.push_str(&line(right - CENTRING, axis_y, reach, 0.0, FRAME_LINE));
    out
}

/// ISO 7200 title block, 180 mm wide, in the bottom right corner of the frame.
fn cartouche_typ(cart: &Cartouche, folio_no: usize) -> String {
    let rows = TITLE_ROWS.map(mm).join(", ");
    let sheet = format!("{folio_no} / {}", cart.folio_total);
    format!(
        "#place(bottom + right, dx: {}, dy: {}, box(width: {}, table(columns: (20mm, 28mm, 52mm, 52mm, 28mm), rows: ({rows}), stroke: {} + black, inset: 0pt, align: left + top, table.cell(colspan: 5)[{}], table.cell(colspan: 3)[{}], table.cell(colspan: 2)[{}], table.cell(colspan: 3)[{}], table.cell(colspan: 2)[{}], [{}], [{}], [{}], [{}], [{}])))\n",
        mm(-MARGIN_OTHER),
        mm(-MARGIN_OTHER),
        mm(TITLE_WIDTH),
        mm(GRID_LINE),
        field("LEGAL OWNER", &cart.legal_owner, 0, 100),
        field("TITLE", &cart.title, 1, 100),
        field("SUPPLEMENTARY TITLE", &cart.supplementary_title, 1, 80),
        field("IDENTIFICATION NUMBER", &cart.identification, 2, 50),
        field("DOCUMENT TYPE", &cart.doc_type, 2, 40),
        field("REVISION", &cart.revision, 3, 8),
        field("DATE OF ISSUE", &cart.date, 3, 12),
        field("CREATED BY", &cart.creator, 3, 26),
        field("APPROVED BY", &cart.approver, 3, 26),
        field("SHEET", &sheet, 3, 12),
    )
}

/// Where the diagram is drawn (x, y, width, height). It is scaled to fit between
/// the frame and the title block, whose height is known: nothing it draws can
/// reach either of them.
fn drawing_box(d: &Dims) -> (f64, f64, f64, f64) {
    let title_block: f64 = TITLE_ROWS.iter().sum();
    (
        d.content_x + SIDE_CLEARANCE,
        d.content_y + SIDE_CLEARANCE,
        d.content_w - 2.0 * SIDE_CLEARANCE,
        d.content_h - title_block - SIDE_CLEARANCE - CLEARANCE,
    )
}

/// Field of the printed grid (`A1` to `F8` on A3, to `D6` on A4) that holds a point of a diagram of
/// this size. The diagram keeps its proportions, centred in its box.
pub fn printed_cell(format: PaperFormat, size: (f64, f64), point: (f64, f64)) -> String {
    // The drawing itself has a whole size.
    let size = (size.0.trunc(), size.1.trunc());
    let d = Dims::new(format);
    let (x, y, w, h) = drawing_box(&d);
    let scale = (w / size.0).min(h / size.1);
    let px = x + (w - size.0 * scale) / 2.0 + point.0 * scale;
    let py = y + (h - size.1 * scale) / 2.0 + point.1 * scale;
    let field_of = |lines: &[f64], v: f64| lines.iter().take_while(|line| **line <= v).count();
    let row = field_of(&d.rows(), py);
    let col = field_of(&d.columns(), px);
    format!("{}{}", LETTERS.get(row).unwrap_or(&""), col + 1)
}

/// Content of a folio: frame, diagram (SVG fitted above the title block) and
/// title block.
fn page_typ(svg_name: &str, cart: &Cartouche, format: PaperFormat, folio_no: usize) -> String {
    let d = Dims::new(format);
    let mut out = frame_typ(&d, format);
    let (x, y, w, h) = drawing_box(&d);
    out.push_str(&format!(
        "#place(top + left, dx: {}, dy: {}, box(width: {}, height: {}, image({}, width: 100%, height: 100%, fit: \"contain\")))\n",
        mm(x),
        mm(y),
        mm(w),
        mm(h),
        tessagraph_core::md::typst_str(svg_name)
    ));
    out.push_str(&cartouche_typ(cart, folio_no));
    out
}

/// Complete Typst body (one folio per page). Pure — tested without compilation.
pub fn folio_typ(svg_names: &[String], cart: &Cartouche, format: PaperFormat) -> String {
    let d = Dims::new(format);
    let mut out = String::new();
    // Page set explicitly in millimetres (margins 0: every element is
    // placed absolutely from the ISO dimensions). Page settings are
    // emitted only once (a `set page` in the middle opens a page).
    out.push_str(&format!(
        "#set page(width: {}, height: {}, margin: 0mm)\n",
        mm(d.page_w),
        mm(d.page_h)
    ));
    out.push_str("#set text(font: \"Carlito\", size: 9pt)\n\n");
    for (i, svg_name) in svg_names.iter().enumerate() {
        if i > 0 {
            out.push_str("#pagebreak()\n\n");
        }
        out.push_str(&page_typ(svg_name, cart, format, i + 1));
        out.push('\n');
    }
    out
}

/// Name of the Typst source: that of the first SVG, `<document>-F01.svg`, which
/// carries the id of the document.
fn source_name(first_svg: &Path) -> String {
    let stem = first_svg.file_stem().unwrap_or_default().to_string_lossy();
    format!("{}-folios.typ", stem.strip_suffix("-F01").unwrap_or(&stem))
}

/// Compiles the folios into a single PDF (one SVG per page). The `.typ` is
/// written next to the SVGs (compilation root = the SVG directory, because
/// the images are referenced relatively there).
pub fn export_folios_pdf(
    out_pdf: &Path,
    svg_paths: &[PathBuf],
    cart: &Cartouche,
    format: PaperFormat,
    typst_bin: &str,
) -> Result<PathBuf> {
    if svg_paths.is_empty() {
        bail!("no folio to compile (empty graph?)");
    }
    let names: Vec<String> = svg_paths
        .iter()
        .map(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default()
        })
        .collect();
    let svg_dir = svg_paths[0]
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let typ = folio_typ(&names, cart, format);
    let typ_path = svg_dir.join(source_name(&svg_paths[0]));
    std::fs::write(&typ_path, typ)?;
    let out = std::process::Command::new(typst_bin)
        .arg("compile")
        .arg("--root")
        .arg(&svg_dir)
        .arg(&typ_path)
        .arg(out_pdf)
        .output()?;
    if !out.status.success() || !out_pdf.exists() {
        bail!(
            "Typst compilation impossible (folios `{}`): {}",
            cart.identification,
            String::from_utf8_lossy(&out.stderr)
        );
    }
    Ok(out_pdf.to_path_buf())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn cart() -> Cartouche {
        Cartouche {
            legal_owner: "ACME Brakes".to_string(),
            identification: "ACME-SRS".to_string(),
            title: "Specification".to_string(),
            supplementary_title: String::new(),
            doc_type: "Architecture diagram".to_string(),
            revision: "3".to_string(),
            date: "2026-12-15".to_string(),
            creator: "Camille Martin".to_string(),
            approver: String::new(),
            folio_total: 2,
        }
    }

    #[test]
    fn each_document_has_its_own_source() {
        assert_eq!(source_name(Path::new("out/SRS-F01.svg")), "SRS-folios.typ");
        assert_eq!(
            source_name(Path::new("out/SRS-F01-F01.svg")),
            "SRS-F01-folios.typ"
        );
    }

    #[test]
    fn names_and_long_fields_keep_the_page_valid() {
        let mut long = cart();
        long.title = "Electronic braking system ".repeat(40);
        let typ = folio_typ(&["SYS\"REQ-F01.svg".to_string()], &long, PaperFormat::A4);
        assert!(typ.contains(r#"image("SYS\"REQ-F01.svg","#), "{typ}");
        assert!(typ.contains('…') && !typ.contains(long.title.trim()));
        // 190 mm of drawing space, minus the title block and the clearances.
        assert!(typ.contains("height: 130.00mm, image("), "{typ}");
    }

    #[test]
    fn cotes_iso_a3_et_a4() {
        let a3 = Dims::new(PaperFormat::A3);
        assert_eq!(a3.page_w, 420.0);
        assert_eq!(a3.page_h, 297.0);
        assert_eq!(a3.content_x, 20.0);
        assert_eq!(a3.content_y, 10.0);
        assert_eq!(a3.content_w, 390.0);
        assert_eq!(a3.content_h, 277.0);
        let a4 = Dims::new(PaperFormat::A4);
        assert_eq!(a4.content_w, 267.0);
        assert_eq!(a4.content_h, 190.0);
    }

    #[test]
    fn page_reglee_explicitement_en_mm() {
        let a3 = folio_typ(&["SRS-F01.svg".to_string()], &cart(), PaperFormat::A3);
        assert!(a3.contains("width: 420.00mm"), "explicit A3 width missing");
        assert!(a3.contains("height: 297.00mm"), "explicit A3 height missing");
        assert!(a3.contains("margin: 0mm"));
        assert!(!a3.contains("paper:"), "residual implicit `paper:` setting");
        let a4 = folio_typ(&["SRS-F01.svg".to_string()], &cart(), PaperFormat::A4);
        assert!(a4.contains("width: 297.00mm"));
        assert!(a4.contains("height: 210.00mm"));
    }

    #[test]
    fn le_corps_contient_cadre_zonage_et_cartouche() {
        let typ = folio_typ(
            &["SRS-F01.svg".to_string(), "SRS-F02.svg".to_string()],
            &cart(),
            PaperFormat::A3,
        );
        // Standard grid: columns 1–8, rows A–F.
        for n in 1..=8 {
            assert!(typ.contains(&format!("[{n}]")), "column {n} missing");
        }
        for l in ["A", "B", "C", "D", "E", "F"] {
            assert!(typ.contains(&format!("[{l}]")), "row {l} missing");
        }
        // ISO 7200 title block: legends, value, identification, pagination.
        for legend in [
            "LEGAL OWNER",
            "IDENTIFICATION NUMBER",
            "DATE OF ISSUE",
            "SHEET",
            "TITLE",
            "APPROVED BY",
            "CREATED BY",
            "DOCUMENT TYPE",
        ] {
            assert!(typ.contains(&format!("[{legend}]")), "field {legend} missing");
        }
        assert!(typ.contains("[1 / 2]"), "sheet number missing");
        assert!(typ.contains("[2 / 2]"), "sheet number of folio 2 missing");
        assert!(typ.contains("image(\"SRS-F01.svg\""), "SVG not embedded");
        assert!(typ.contains("ACME Brakes"), "owner missing");
        assert_eq!(typ.matches("#pagebreak()").count(), 1);
    }

    #[test]
    fn aucune_parenthese_parasite_dans_le_typ_genere() {
        let typ = folio_typ(&["SRS-F01.svg".to_string()], &cart(), PaperFormat::A3);
        for (n, line) in typ.lines().enumerate() {
            assert_eq!(
                line.matches('(').count(),
                line.matches(')').count(),
                "unbalanced parentheses line {}: {line}",
                n + 1
            );
            assert_ne!(line.trim(), ")", "isolated `)` on line {}", n + 1);
        }
    }

    #[test]
    fn a_reference_names_the_printed_cell() {
        // The box is 366 × 217 mm at (32, 22) on A3, 243 × 130 on A4.
        let at = |f, x, y| printed_cell(f, (800.0, 576.0), (x, y));
        assert_eq!(at(PaperFormat::A3, 420.0, 518.0), "E5");
        assert_eq!(at(PaperFormat::A4, 420.0, 518.0), "C4");
        assert_eq!(at(PaperFormat::A3, 0.0, 0.0), "A2");
        // A flat diagram takes the whole width and stands in the middle.
        assert_eq!(printed_cell(PaperFormat::A3, (800.0, 100.0), (799.0, 50.0)), "C8");
        // The drawing is 914 wide: that is the size to scale.
        assert_eq!(printed_cell(PaperFormat::A3, (914.8, 698.0), (784.2, 83.0)), "A7");
    }

    #[test]
    fn le_format_est_analyse_depuis_la_cli() {
        assert_eq!("a3".parse::<PaperFormat>().unwrap(), PaperFormat::A3);
        assert_eq!("A4".parse::<PaperFormat>().unwrap(), PaperFormat::A4);
        assert!("a5".parse::<PaperFormat>().is_err());
        assert_eq!(PaperFormat::default(), PaperFormat::A3);
    }

    #[test]
    fn compile_un_pdf_de_folios_reel() {
        if std::process::Command::new("typst")
            .arg("--version")
            .output()
            .is_err()
        {
            eprintln!("typst missing: test skipped");
            return;
        }
        let dir = std::env::temp_dir().join(format!("tessagraph-folio-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // A minimal valid SVG, as tessagraph-layout would produce.
        let svg_body = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"120\" height=\"60\"><rect x=\"5\" y=\"5\" width=\"110\" height=\"50\" fill=\"#eef3f1\"/><text x=\"15\" y=\"34\">REQ-0001</text></svg>";
        std::fs::write(dir.join("SRS-F01.svg"), svg_body).unwrap();
        std::fs::write(dir.join("SRS-F02.svg"), svg_body).unwrap();
        let pdf = dir.join("SRS-folios.pdf");
        export_folios_pdf(
            &pdf,
            &[dir.join("SRS-F01.svg"), dir.join("SRS-F02.svg")],
            &cart(),
            PaperFormat::A3,
            "typst",
        )
        .unwrap();
        assert!(pdf.exists(), "folio PDF not produced");
        let meta = std::fs::metadata(&pdf).unwrap();
        assert!(meta.len() > 0, "folio PDF empty");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_grid_starts_from_the_axes_of_the_sheet() {
        // ISO 5457, table 2: 8 × 6 fields on A3, 6 × 4 on A4.
        let a3 = Dims::new(PaperFormat::A3);
        assert_eq!(a3.columns(), [60.0, 110.0, 160.0, 210.0, 260.0, 310.0, 360.0]);
        assert_eq!(a3.rows(), [48.5, 98.5, 148.5, 198.5, 248.5]);
        let a4 = Dims::new(PaperFormat::A4);
        assert_eq!(a4.columns(), [48.5, 98.5, 148.5, 198.5, 248.5]);
        assert_eq!(a4.rows(), [55.0, 105.0, 155.0]);
    }

    #[test]
    fn the_sheet_has_its_frame_marks_and_size() {
        let a3 = folio_typ(&["S.svg".to_string()], &cart(), PaperFormat::A3);
        // The drawing space is 390 × 277 mm inside a line of 0.7 mm.
        assert!(
            a3.contains("dx: 19.650mm, dy: 9.650mm, rect(width: 390.70mm, height: 277.70mm, stroke: 0.70mm")
        );
        // Centring marks: on the axes, from the band to 10 mm inside the frame.
        for mark in [
            "dx: 210.00mm, dy: 5.00mm, line(start: (0mm, 0mm), end: (0.00mm, 15.00mm), stroke: 0.70mm",
            "dx: 210.00mm, dy: 277.00mm, line(start: (0mm, 0mm), end: (0.00mm, 15.00mm), stroke: 0.70mm",
            "dx: 15.00mm, dy: 148.50mm, line(start: (0mm, 0mm), end: (15.00mm, 0.00mm), stroke: 0.70mm",
            "dx: 400.00mm, dy: 148.50mm, line(start: (0mm, 0mm), end: (15.00mm, 0.00mm), stroke: 0.70mm",
        ] {
            assert!(a3.contains(mark), "missing: {mark}");
        }
        // Trimming marks: two rectangles in each corner.
        assert_eq!(
            a3.matches("rect(width: 10.00mm, height: 5.00mm, fill: black)")
                .count(),
            4
        );
        assert_eq!(
            a3.matches("rect(width: 5.00mm, height: 10.00mm, fill: black)")
                .count(),
            4
        );
        assert_eq!(a3.matches("[A3]").count(), 1);
        assert_eq!((a3.matches("[1]").count(), a3.matches("[8]").count()), (2, 1));

        // A4: the grid is at the top and on the right, and the bottom mark does
        // not enter the title block.
        let a4 = folio_typ(&["S.svg".to_string()], &cart(), PaperFormat::A4);
        assert_eq!(a4.matches("[A4]").count(), 1);
        assert_eq!((a4.matches("[1]").count(), a4.matches("[A]").count()), (1, 1));
        assert!(a4.contains("dx: 148.50mm, dy: 200.00mm, line(start: (0mm, 0mm), end: (0.00mm, 5.00mm)"));
    }

    #[test]
    fn the_diagram_stays_clear_of_the_title_block() {
        for format in [PaperFormat::A3, PaperFormat::A4] {
            let d = Dims::new(format);
            let (_, y, _, h) = drawing_box(&d);
            let title_block: f64 = TITLE_ROWS.iter().sum();
            assert_eq!(y + h + CLEARANCE, d.bottom() - title_block);
            let typ = folio_typ(&["S.svg".to_string()], &cart(), format);
            assert!(typ.contains("#place(bottom + right, dx: -10.00mm, dy: -10.00mm, box(width: 180.00mm"));
        }
    }

    #[test]
    fn the_title_block_reads_the_attributes_of_the_document() {
        let root = std::env::temp_dir().join(format!("tessagraph-cartouche-{}", std::process::id()));
        std::fs::create_dir_all(root.join(".tessagraph/docs")).unwrap();
        std::fs::create_dir_all(root.join("items")).unwrap();
        std::fs::write(
            root.join(".tessagraph/config.yaml"),
            "project: Brakes\nkey: BRK\ndocuments:\n- id: SAD\n  title: Architecture\n",
        )
        .unwrap();
        let file = root.join(".tessagraph/docs/SAD.yaml");
        std::fs::write(&file, "id: SAD\ntitle: Architecture\n").unwrap();
        let project = Project::load(&root).unwrap();
        let plain = Cartouche::for_document(&project, "SAD", "Architecture", 4, 1);
        assert_eq!(
            (plain.legal_owner.as_str(), plain.identification.as_str()),
            ("Brakes", "BRK-SAD")
        );
        assert_eq!(plain.missing(), ["creator", "approver"]);

        std::fs::write(
            &file,
            "id: SAD\ntitle: Architecture\nrevision: 4\nattrs:\n  legal_owner: ACME\n  doc_code: ACME-SAD-001\n  creator: Camille\n  approver: Dominique\nrelease:\n  revision: 4\n  baseline: v1\n  date: 2026-11-30\n",
        )
        .unwrap();
        let full = Cartouche::for_document(&project, "SAD", "Architecture", 4, 1);
        assert_eq!(
            (full.legal_owner.as_str(), full.identification.as_str()),
            ("ACME", "ACME-SAD-001")
        );
        assert_eq!(
            (full.creator.as_str(), full.approver.as_str()),
            ("Camille", "Dominique")
        );
        assert_eq!(full.date, "2026-11-30");
        assert!(full.missing().is_empty());
        // Changed since its release: this is another issue.
        assert_ne!(
            Cartouche::for_document(&project, "SAD", "Architecture", 5, 1).date,
            "2026-11-30"
        );
        std::fs::remove_dir_all(&root).unwrap();
    }
}
