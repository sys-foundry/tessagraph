//! ISO 5457 / ISO 7200 folio — A3 or A4 landscape formats, binding margin
//! 20 mm on the left and 10 mm elsewhere (outer frame), zoning band of
//! 5 mm with standard grid (columns `1`–`8` at top and bottom, rows
//! `A`–`F` on left and right), 4 centring marks, and an ISO 7200
//! title block of 180 mm anchored bottom-right of the inner frame. The folio SVG
//! (produced by `tessagraph-layout`) is fitted into the usable rectangle
//! above the title block (4 mm safety margin) — no overlap.
//! The page is set explicitly (`width`/`height`, `margin: 0mm`) and
//! every element is placed in absolute millimetres from the dimensions — no
//! implicit `paper:` and no percentage relative to margins.
//! No HTTP dependency — ready for the future Dioxus server.

use anyhow::{bail, Result};
use std::path::{Path, PathBuf};
use std::str::FromStr;

/// Thickness of the zoning band (ISO 5457).
pub const BAND: f64 = 5.0;
/// ISO 5457 margins: binding on the left, 10 mm elsewhere.
pub const MARGIN_BINDING: f64 = 20.0;
pub const MARGIN_OTHER: f64 = 10.0;
/// Clearance between the diagram and what surrounds it.
const CLEARANCE: f64 = 4.0;
/// Rows of the title block: fixed, so that no field can push it into the
/// diagram. The title has two lines, the others one.
const TITLE_ROWS: [f64; 5] = [10.0, 14.0, 10.0, 10.0, 7.0];
const COLS: usize = 8;
const ROWS: usize = 6;
const LETTERS: [&str; ROWS] = ["A", "B", "C", "D", "E", "F"];
const INK: &str = "#33413c";
const FADED: &str = "#8a9a93";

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
    /// Page dimensions in millimetres (landscape).
    pub fn page_mm(self) -> (f64, f64) {
        match self {
            PaperFormat::A3 => (420.0, 297.0),
            PaperFormat::A4 => (297.0, 210.0),
        }
    }
}

/// Dimensions derived from a format: page, origin and size of the outer frame
/// (derived margins), all in absolute millimetres from the page corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dims {
    pub page_w: f64,
    pub page_h: f64,
    /// Outer frame: x = binding margin (20 mm).
    pub content_x: f64,
    /// Outer frame: y = top margin (10 mm).
    pub content_y: f64,
    /// Outer frame: width = page − binding − right margin.
    pub content_w: f64,
    /// Outer frame: height = page − 2 × top margin.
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

    /// Inner frame (usable drawing area): offset by the zoning band.
    pub fn inner_x(&self) -> f64 {
        self.content_x + BAND
    }

    pub fn inner_y(&self) -> f64 {
        self.content_y + BAND
    }

    pub fn inner_w(&self) -> f64 {
        self.content_w - 2.0 * BAND
    }

    pub fn inner_h(&self) -> f64 {
        self.content_h - 2.0 * BAND
    }
}

/// ISO 7200 title block data, common to all folios of a document.
pub struct Cartouche {
    /// Organisation / legal owner.
    pub org: String,
    pub doc_id: String,
    pub title: String,
    /// Subtitle / section of the document.
    pub subtitle: String,
    /// E.g. "Traceability diagram / Architecture".
    pub doc_type: String,
    pub revision: String,
    pub date: String,
    pub author: String,
    pub checker: String,
    pub folio_total: usize,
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

/// Trait dans la bande de zonage, position absolue depuis le coin de page.
fn tick(x: f64, y: f64, horizontal: bool) -> String {
    let end = if horizontal {
        format!("(0mm, {})", mm(BAND))
    } else {
        format!("({}, 0mm)", mm(BAND))
    };
    format!(
        "#place(top + left, dx: {}, dy: {}, line(start: (0mm, 0mm), end: {}, stroke: 0.5pt + rgb(\"{INK}\")))\n",
        mm(x),
        mm(y),
        end
    )
}

/// Label centred in a band cell (number or letter).
fn zone_label(x: f64, y: f64, w: f64, h: Option<f64>, label: &str) -> String {
    let size = match h {
        Some(hh) => format!("height: {}, ", mm(hh)),
        None => String::new(),
    };
    let align = if h.is_some() { "center + horizon" } else { "center" };
    format!(
        "#place(top + left, dx: {}, dy: {}, box(width: {}, {}align({}, text(fill: rgb(\"{FADED}\"), size: 6.5pt)[{}])))\n",
        mm(x),
        mm(y),
        mm(w),
        size,
        align,
        label
    )
}

/// Centring mark: thick line at the middle of a side, crossing the band
/// and penetrating the drawing area by the same width.
fn center_mark(d: &Dims, side: usize) -> String {
    let len = 2.0 * BAND;
    let (x, y) = match side {
        0 => (d.content_x + d.content_w / 2.0, d.content_y),
        1 => (d.content_x + d.content_w / 2.0, d.content_y + d.content_h - len),
        2 => (d.content_x, d.content_y + d.content_h / 2.0),
        _ => (d.content_x + d.content_w - len, d.content_y + d.content_h / 2.0),
    };
    let end = if side < 2 {
        format!("(0mm, {})", mm(len))
    } else {
        format!("({}, 0mm)", mm(len))
    };
    format!(
        "#place(top + left, dx: {}, dy: {}, line(start: (0mm, 0mm), end: {}, stroke: 0.7pt + rgb(\"{INK}\")))\n",
        mm(x),
        mm(y),
        end
    )
}

/// Frames, standard grid and centring marks of a folio — everything is
/// placed in absolute millimetres from the page corner.
fn frame_typ(d: &Dims) -> String {
    let mut out = String::new();
    // Outer frame (margins: binding 20 mm on the left, 10 mm elsewhere).
    out.push_str(&format!(
        "#place(top + left, dx: {}, dy: {}, rect(width: {}, height: {}, stroke: 0.9pt + rgb(\"{INK}\")))\n",
        mm(d.content_x),
        mm(d.content_y),
        mm(d.content_w),
        mm(d.content_h)
    ));
    // Inner frame: drawing area, offset by the zoning band.
    out.push_str(&format!(
        "#place(top + left, dx: {}, dy: {}, rect(width: {}, height: {}, stroke: 0.7pt + rgb(\"{INK}\")))\n",
        mm(d.inner_x()),
        mm(d.inner_y()),
        mm(d.inner_w()),
        mm(d.inner_h())
    ));
    // Column separators (vertical ticks, top and bottom) + numbers.
    let cw = d.content_w / COLS as f64;
    for i in 1..COLS {
        let x = d.content_x + cw * i as f64;
        out.push_str(&tick(x, d.content_y, true));
        out.push_str(&tick(x, d.content_y + d.content_h - BAND, true));
    }
    for n in 1..=COLS {
        let x0 = d.content_x + cw * (n - 1) as f64;
        // Digits centred horizontally AND vertically in each cell
        // of the band (cell = column width × 5 mm).
        out.push_str(&zone_label(x0, d.content_y, cw, Some(BAND), &n.to_string()));
        out.push_str(&zone_label(
            x0,
            d.content_y + d.content_h - BAND,
            cw,
            Some(BAND),
            &n.to_string(),
        ));
    }
    // Row separators (horizontal ticks, left and right) + letters.
    let rh = d.content_h / ROWS as f64;
    for j in 1..ROWS {
        let y = d.content_y + rh * j as f64;
        out.push_str(&tick(d.content_x, y, false));
        out.push_str(&tick(d.content_x + d.content_w - BAND, y, false));
    }
    for (idx, l) in LETTERS.iter().enumerate() {
        let y0 = d.content_y + rh * idx as f64;
        out.push_str(&zone_label(d.content_x, y0, BAND, Some(rh), l));
        out.push_str(&zone_label(
            d.content_x + d.content_w - BAND,
            y0,
            BAND,
            Some(rh),
            l,
        ));
    }
    // Centring marks (0.7 pt): top, bottom, left, right.
    for side in 0..4 {
        out.push_str(&center_mark(d, side));
    }
    out
}

/// ISO 7200 title block (180 mm) anchored bottom-right of the inner frame:
/// its bottom edge rests on the inner frame (above the bottom band),
/// i.e. right margin + band = 15 mm from the page edge.
fn cartouche_typ(cart: &Cartouche, folio_no: usize) -> String {
    let rows = TITLE_ROWS.map(mm).join(", ");
    format!(
        "#place(bottom + right, dx: {}, dy: {}, box(width: 180mm, table(columns: (1fr, 1fr, 1fr, 1fr), rows: ({rows}), stroke: 0.6pt + rgb(\"{INK}\"), inset: 0pt, align: left + top, table.cell(colspan: 4)[{}], table.cell(colspan: 2)[{}], table.cell(colspan: 2)[{}], table.cell(colspan: 2)[{}], table.cell(colspan: 2)[{}], [{}], [{}], [{}], [{}], table.cell(colspan: 4, align: right + horizon, inset: 5pt)[#text(size: 8pt)[Folio {}/{}]])))\n",
        mm(-(MARGIN_OTHER + BAND)),
        mm(-(MARGIN_OTHER + BAND)),
        field("ORGANISATION", &cart.org, 0, 100),
        field("DOCUMENT TITLE", &cart.title, 1, 100),
        field("SUBTITLE / SECTION", &cart.subtitle, 1, 100),
        field("IDENTIFICATION NO.", &cart.doc_id, 2, 50),
        field("DOCUMENT TYPE", &cart.doc_type, 2, 50),
        field("REVISION", &cart.revision, 3, 24),
        field("ISSUE DATE", &cart.date, 3, 24),
        field("AUTHOR", &cart.author, 3, 24),
        field("CHECKED", &cart.checker, 3, 24),
        folio_no,
        cart.folio_total
    )
}

/// Where the diagram is drawn (x, y, width, height). It is scaled to fit between
/// the frame and the title block, whose height is known: nothing it draws can
/// reach either of them.
fn drawing_box(d: &Dims) -> (f64, f64, f64, f64) {
    let title_block: f64 = TITLE_ROWS.iter().sum();
    (
        d.inner_x() + CLEARANCE,
        d.inner_y() + CLEARANCE,
        d.inner_w() - 2.0 * CLEARANCE,
        d.inner_h() - title_block - 2.0 * CLEARANCE,
    )
}

/// Cell of the printed grid (`A1` to `F8`) that holds a point of a diagram of
/// this size. The diagram keeps its proportions, centred in its box.
pub fn printed_cell(format: PaperFormat, size: (f64, f64), point: (f64, f64)) -> String {
    // The drawing itself has a whole size.
    let size = (size.0.trunc(), size.1.trunc());
    let d = Dims::new(format);
    let (x, y, w, h) = drawing_box(&d);
    let scale = (w / size.0).min(h / size.1);
    let px = x + (w - size.0 * scale) / 2.0 + point.0 * scale;
    let py = y + (h - size.1 * scale) / 2.0 + point.1 * scale;
    let at = |v: f64, from: f64, length: f64, cells: usize| {
        (((v - from) / length * cells as f64).max(0.0) as usize).min(cells - 1)
    };
    let row = at(py, d.content_y, d.content_h, ROWS);
    let col = at(px, d.content_x, d.content_w, COLS);
    format!("{}{}", LETTERS.get(row).unwrap_or(&""), col + 1)
}

/// Content of a folio: standard frame, diagram (SVG fitted above the
/// title block, 4 mm safety margin) and title block — absolute positions.
fn page_typ(svg_name: &str, cart: &Cartouche, d: &Dims, folio_no: usize) -> String {
    let mut out = String::new();
    out.push_str(&frame_typ(d));
    let (x, y, w, h) = drawing_box(d);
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
        out.push_str(&page_typ(svg_name, cart, &d, i + 1));
        out.push('\n');
    }
    out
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
    let typ_path = svg_dir.join(format!("{}-folios.typ", cart.doc_id));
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
            cart.doc_id,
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
            org: "ACME AEB Brake Controller".to_string(),
            doc_id: "SRS".to_string(),
            title: "Specification".to_string(),
            subtitle: String::new(),
            doc_type: "Traceability diagram / Architecture".to_string(),
            revision: "3".to_string(),
            date: "2026-12-15".to_string(),
            author: String::new(),
            checker: String::new(),
            folio_total: 2,
        }
    }

    #[test]
    fn names_and_long_fields_keep_the_page_valid() {
        let mut long = cart();
        long.title = "Electronic braking system ".repeat(40);
        let typ = folio_typ(&["SYS\"REQ-F01.svg".to_string()], &long, PaperFormat::A4);
        assert!(typ.contains(r#"image("SYS\"REQ-F01.svg","#), "{typ}");
        assert!(typ.contains('…') && !typ.contains(long.title.trim()));
        // 180 mm of drawing area, minus the title block and the clearances.
        assert!(typ.contains("height: 121.00mm, image("), "{typ}");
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
        assert_eq!(a3.inner_w(), 380.0);
        assert_eq!(a3.inner_h(), 267.0);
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
            "ORGANISATION",
            "DOCUMENT TITLE",
            "IDENTIFICATION NO.",
            "DOCUMENT TYPE",
            "REVISION",
            "ISSUE DATE",
            "AUTHOR",
            "CHECKED",
        ] {
            assert!(typ.contains(legend), "field {legend} missing");
        }
        assert!(typ.contains("Folio 1/2"), "pagination missing");
        assert!(typ.contains("Folio 2/2"), "folio 2 pagination missing");
        assert!(typ.contains("image(\"SRS-F01.svg\""), "SVG not embedded");
        assert!(typ.contains("ACME AEB Brake Controller"), "organisation missing");
        // Centring marks: 4 thick ticks (0.7 pt) per folio — plus the
        // inner frame, also drawn in 0.7 pt (2 per page).
        assert_eq!(typ.matches("stroke: 0.7pt").count(), 10);
        // No more raw-text line of references under the SVG.
        assert!(!typ.contains("No cross-folio references"));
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
        // The box is 372 × 208 mm at (29, 19) on A3, 249 × 121 on A4.
        let at = |f, x, y| printed_cell(f, (800.0, 576.0), (x, y));
        assert_eq!(at(PaperFormat::A3, 420.0, 518.0), "E5");
        assert_eq!(at(PaperFormat::A4, 420.0, 518.0), "D5");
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
    fn zonage_etiquettes_centrees_dans_chaque_case() {
        let typ = folio_typ(
            &["SRS-F01.svg".to_string(), "SRS-F02.svg".to_string()],
            &cart(),
            PaperFormat::A3,
        );
        // Digits 1–8: cell = column width (390/8) × 5 mm band,
        // horizontal and vertical centring (8 cells × 2 bands × 2 folios).
        assert_eq!(
            typ.matches("box(width: 48.75mm, height: 5.00mm").count(),
            32,
            "column cells mis-sized"
        );
        // Letters A–F: cell exactly the band width (5 mm) over
        // the height of a row (6 letters × 2 edges × 2 folios).
        assert_eq!(
            typ.matches("box(width: 5.00mm, height: 46.17mm").count(),
            24,
            "row cells mis-sized"
        );
        // Every label is centred on both axes.
        assert_eq!(typ.matches("align(center + horizon,").count(), 56);
        // The separators stay strictly between outer frame and
        // inner frame (first column separator: from y=10 to y=15 mm).
        assert!(typ.contains("dx: 68.75mm, dy: 10.00mm, line(start: (0mm, 0mm), end: (0mm, 5.00mm)"));
    }

    #[test]
    fn cartouche_exactement_sur_les_bords_du_cadre_interieur() {
        for f in [PaperFormat::A3, PaperFormat::A4] {
            let d = Dims::new(f);
            // The inner frame edges land exactly at margin (10 mm)
            // + band (5 mm) from the page edges.
            assert!((d.inner_x() + d.inner_w() - (d.page_w - MARGIN_OTHER - BAND)).abs() < 1e-9);
            assert!((d.inner_y() + d.inner_h() - (d.page_h - MARGIN_OTHER - BAND)).abs() < 1e-9);
            let typ = folio_typ(&["S.svg".to_string()], &cart(), f);
            // 180 mm title block anchored at the exact intersection of the
            // inner edges (dx/dy = −(10 + 5) mm from the page edges).
            assert!(
                typ.contains("dx: -15.00mm, dy: -15.00mm"),
                "title block not aligned on the inner frame"
            );
            assert!(typ.contains("box(width: 180mm"));
            // No overlap: the bottom of the SVG area stays above the
            // title block (~30 mm tall).
            let svg_bottom = d.inner_y() + 4.0 + (d.inner_h() - 40.0);
            assert!(
                svg_bottom < d.page_h - MARGIN_OTHER - BAND - 30.0,
                "SVG area too low: {svg_bottom}"
            );
        }
    }
}
