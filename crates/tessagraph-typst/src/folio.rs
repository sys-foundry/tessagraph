//! Folio ISO 5457 / ISO 7200 — formats A3 ou A4 paysage, marge de reliure
//! 20 mm à gauche et 10 mm ailleurs (cadre extérieur), bande de zonage de
//! 5 mm avec quadrillage normé (colonnes `1`–`8` en haut et en bas, lignes
//! `A`–`F` à gauche et à droite), 4 repères de centrage, et cartouche ISO
//! 7200 de 180 mm ancré en bas à droite du cadre intérieur. Le SVG du folio
//! (produit par `tessagraph-layout`) est contraint dans le rectangle utile
//! au-dessus du cartouche (marge de sécurité 4 mm) — aucun chevauchement.
//! La page est réglée explicitement (`width`/`height`, `margin: 0mm`) et
//! chaque élément est placé en millimètres absolus depuis les cotes — pas
//! de `paper:` implicite ni de pourcentage relatif aux marges.
//! Aucune dépendance HTTP — prêt pour le futur serveur Dioxus.

use anyhow::{bail, Result};
use std::path::{Path, PathBuf};
use std::str::FromStr;

/// Épaisseur de la bande de zonage (ISO 5457).
pub const BAND: f64 = 5.0;
/// Marges ISO 5457 : reliure à gauche, 10 mm ailleurs.
pub const MARGIN_BINDING: f64 = 20.0;
pub const MARGIN_OTHER: f64 = 10.0;
const COLS: usize = 8;
const ROWS: usize = 6;
const LETTERS: [&str; ROWS] = ["A", "B", "C", "D", "E", "F"];
const INK: &str = "#33413c";
const FADED: &str = "#8a9a93";

/// Format de papier ISO (paysage).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaperFormat {
    /// A3 paysage (420 × 297 mm) — défaut.
    #[default]
    A3,
    /// A4 paysage (297 × 210 mm).
    A4,
}

impl FromStr for PaperFormat {
    type Err = anyhow::Error;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "a3" => Ok(PaperFormat::A3),
            "a4" => Ok(PaperFormat::A4),
            other => bail!("format `{other}` inconnu (attendu : a3|a4)"),
        }
    }
}

impl PaperFormat {
    /// Dimensions de la page en millimètres (paysage).
    pub fn page_mm(self) -> (f64, f64) {
        match self {
            PaperFormat::A3 => (420.0, 297.0),
            PaperFormat::A4 => (297.0, 210.0),
        }
    }
}

/// Cotes dérivées d'un format : page, origine et taille du cadre extérieur
/// (marges déduites), tout en millimètres absolus depuis le coin de page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dims {
    pub page_w: f64,
    pub page_h: f64,
    /// Cadre extérieur : x = marge de reliure (20 mm).
    pub content_x: f64,
    /// Cadre extérieur : y = marge haute (10 mm).
    pub content_y: f64,
    /// Cadre extérieur : largeur = page − reliure − marge droite.
    pub content_w: f64,
    /// Cadre extérieur : hauteur = page − 2 × marge haute.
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

    /// Cadre intérieur (zone de dessin utile) : décalé de la bande de zonage.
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

/// Données du cartouche ISO 7200, communes à tous les folios d'un document.
pub struct Cartouche {
    /// Organisation / propriétaire légal.
    pub org: String,
    pub doc_id: String,
    pub title: String,
    /// Sous-titre / section du document.
    pub subtitle: String,
    /// Ex. « Schéma de traçabilité / Architecture ».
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

/// Champ de cartouche : légende petite en capitales + valeur (ou « — »).
fn field(label: &str, value: &str) -> String {
    let v = if value.trim().is_empty() {
        "—".to_string()
    } else {
        format!("#text(size: 9pt)[{}]", super::esc_typst(value))
    };
    format!("#text(size: 6pt, fill: rgb(\"{FADED}\"))[{}] \\ {}", label, v)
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

/// Étiquette centrée dans une case de la bande (numéro ou lettre).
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

/// Repère de centrage : trait épais au milieu d'un côté, traversant la bande
/// et pénétrant de la même largeur dans la zone de dessin.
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

/// Cadres, quadrillage normé et repères de centrage d'un folio — tout est
/// placé en millimètres absolus depuis le coin de page.
fn frame_typ(d: &Dims) -> String {
    let mut out = String::new();
    // Cadre extérieur (marges : reliure 20 mm à gauche, 10 mm ailleurs).
    out.push_str(&format!(
        "#place(top + left, dx: {}, dy: {}, rect(width: {}, height: {}, stroke: 0.9pt + rgb(\"{INK}\")))\n",
        mm(d.content_x),
        mm(d.content_y),
        mm(d.content_w),
        mm(d.content_h)
    ));
    // Cadre intérieur : zone de dessin, décalée de la bande de zonage.
    out.push_str(&format!(
        "#place(top + left, dx: {}, dy: {}, rect(width: {}, height: {}, stroke: 0.7pt + rgb(\"{INK}\")))\n",
        mm(d.inner_x()),
        mm(d.inner_y()),
        mm(d.inner_w()),
        mm(d.inner_h())
    ));
    // Séparateurs de colonnes (traits verticaux, haut et bas) + numéros.
    let cw = d.content_w / COLS as f64;
    for i in 1..COLS {
        let x = d.content_x + cw * i as f64;
        out.push_str(&tick(x, d.content_y, true));
        out.push_str(&tick(x, d.content_y + d.content_h - BAND, true));
    }
    for n in 1..=COLS {
        let x0 = d.content_x + cw * (n - 1) as f64;
        // Chiffres centrés horizontalement ET verticalement dans chaque case
        // de la bande (case = largeur de colonne × 5 mm).
        out.push_str(&zone_label(x0, d.content_y, cw, Some(BAND), &n.to_string()));
        out.push_str(&zone_label(
            x0,
            d.content_y + d.content_h - BAND,
            cw,
            Some(BAND),
            &n.to_string(),
        ));
    }
    // Séparateurs de lignes (traits horizontaux, gauche et droite) + lettres.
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
    // Repères de centrage (0.7 pt) : haut, bas, gauche, droite.
    for side in 0..4 {
        out.push_str(&center_mark(d, side));
    }
    out
}

/// Cartouche ISO 7200 (180 mm) ancré en bas à droite du cadre intérieur :
/// son bord bas repose sur le cadre intérieur (au-dessus de la bande basse),
/// soit marge droite + bande = 15 mm du bord de page.
fn cartouche_typ(cart: &Cartouche, folio_no: usize) -> String {
    let f = |label: &str, value: &str| field(label, value);
    format!(
        "#place(bottom + right, dx: {}, dy: {}, box(width: 180mm, table(columns: (1fr, 1fr, 1fr, 1fr), stroke: 0.6pt + rgb(\"{INK}\"), inset: 5pt, align: left + horizon, table.cell(colspan: 4)[{}], table.cell(colspan: 2)[{}], table.cell(colspan: 2)[{}], table.cell(colspan: 2)[{}], table.cell(colspan: 2)[{}], [{}], [{}], [{}], [{}], table.cell(colspan: 4, align: right + horizon)[#text(size: 8pt)[Folio {}/{}]])))\n",
        mm(-(MARGIN_OTHER + BAND)),
        mm(-(MARGIN_OTHER + BAND)),
        f("ORGANISATION", &cart.org),
        f("TITRE DU DOCUMENT", &cart.title),
        f("SOUS-TITRE / SECTION", &cart.subtitle),
        f("N° D'IDENTIFICATION", &cart.doc_id),
        f("TYPE DE DOCUMENT", &cart.doc_type),
        f("RÉVISION", &cart.revision),
        f("DATE D'ÉDITION", &cart.date),
        f("AUTEUR", &cart.author),
        f("VÉRIF.", &cart.checker),
        folio_no,
        cart.folio_total
    )
}

/// Contenu d'un folio : cadre normé, schéma (SVG contraint au-dessus du
/// cartouche, marge de sécurité 4 mm) et cartouche — positions absolues.
fn page_typ(svg_name: &str, cart: &Cartouche, d: &Dims, folio_no: usize) -> String {
    let mut out = String::new();
    out.push_str(&frame_typ(d));
    // Zone SVG : cadre utile (largeur − 8 mm) limité en hauteur à la zone
    // intérieure moins le cartouche (~30 mm) et la sécurité de 4 mm ;
    // `fit: "contain"` garantit qu'aucun bloc ne touche cadre ni cartouche.
    out.push_str(&format!(
        "#place(top + left, dx: {}, dy: {}, box(width: {}, height: {}, image(\"{}\", width: 100%, height: 100%, fit: \"contain\")))\n",
        mm(d.inner_x() + 4.0),
        mm(d.inner_y() + 4.0),
        mm(d.inner_w() - 8.0),
        mm(d.inner_h() - 40.0),
        super::esc_typst(svg_name)
    ));
    out.push_str(&cartouche_typ(cart, folio_no));
    out
}

/// Corps Typst complet (un folio par page). Pure — testée sans compilation.
pub fn folio_typ(svg_names: &[String], cart: &Cartouche, format: PaperFormat) -> String {
    let d = Dims::new(format);
    let mut out = String::new();
    // Page réglée explicitement en millimètres (marges 0 : tous les éléments
    // sont placés en absolu depuis les cotes ISO). Les réglages de page ne
    // sont émis qu'une fois (un `set page` au milieu ouvre une page).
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

/// Compile les folios en un PDF unique (un SVG par page). Le `.typ` est
/// écrit à côté des SVG (racine de compilation = dossier des SVG, car les
/// images y sont référencées relativement).
pub fn export_folios_pdf(
    out_pdf: &Path,
    svg_paths: &[PathBuf],
    cart: &Cartouche,
    format: PaperFormat,
    typst_bin: &str,
) -> Result<PathBuf> {
    if svg_paths.is_empty() {
        bail!("aucun folio à compiler (graphe vide ?)");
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
            "compilation Typst impossible (folios `{}`) : {}",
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
            title: "Spécification".to_string(),
            subtitle: String::new(),
            doc_type: "Schéma de traçabilité / Architecture".to_string(),
            revision: "3".to_string(),
            date: "2026-12-15".to_string(),
            author: String::new(),
            checker: String::new(),
            folio_total: 2,
        }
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
        assert!(a3.contains("width: 420.00mm"), "largeur A3 explicite absente");
        assert!(a3.contains("height: 297.00mm"), "hauteur A3 explicite absente");
        assert!(a3.contains("margin: 0mm"));
        assert!(!a3.contains("paper:"), "réglage `paper:` implicite résiduel");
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
        // Quadrillage normé : colonnes 1–8, lignes A–F.
        for n in 1..=8 {
            assert!(typ.contains(&format!("[{n}]")), "colonne {n} absente");
        }
        for l in ["A", "B", "C", "D", "E", "F"] {
            assert!(typ.contains(&format!("[{l}]")), "ligne {l} absente");
        }
        // Cartouche ISO 7200 : légendes, valeur, identification, pagination.
        for legende in [
            "ORGANISATION",
            "TITRE DU DOCUMENT",
            "N° D'IDENTIFICATION",
            "TYPE DE DOCUMENT",
            "RÉVISION",
            "DATE D'ÉDITION",
            "AUTEUR",
            "VÉRIF.",
        ] {
            assert!(typ.contains(legende), "champ {legende} absent");
        }
        assert!(typ.contains("Folio 1/2"), "pagination absente");
        assert!(typ.contains("Folio 2/2"), "pagination du folio 2 absente");
        assert!(typ.contains("image(\"SRS-F01.svg\""), "SVG non intégré");
        assert!(typ.contains("ACME AEB Brake Controller"), "organisation absente");
        // Repères de centrage : 4 traits épais (0.7 pt) par folio — plus le
        // cadre intérieur, dessiné aussi en 0.7 pt (2 par page).
        assert_eq!(typ.matches("stroke: 0.7pt").count(), 10);
        // Plus de ligne de texte brut des renvois sous le SVG.
        assert!(!typ.contains("Aucun renvoi inter-folios"));
        assert_eq!(typ.matches("#pagebreak()").count(), 1);
    }

    #[test]
    fn aucune_parenthese_parasite_dans_le_typ_genere() {
        let typ = folio_typ(&["SRS-F01.svg".to_string()], &cart(), PaperFormat::A3);
        for (n, line) in typ.lines().enumerate() {
            assert_eq!(
                line.matches('(').count(),
                line.matches(')').count(),
                "parenthèses déséquilibrées ligne {} : {line}",
                n + 1
            );
            assert_ne!(line.trim(), ")", "`)` isolé ligne {}", n + 1);
        }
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
            eprintln!("typst absent : test ignoré");
            return;
        }
        let dir = std::env::temp_dir().join(format!("tessagraph-folio-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Un SVG minimal et valide, comme en produirait tessagraph-layout.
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
        assert!(pdf.exists(), "PDF folios non produit");
        let meta = std::fs::metadata(&pdf).unwrap();
        assert!(meta.len() > 0, "PDF folios vide");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn zonage_etiquettes_centrees_dans_chaque_case() {
        let typ = folio_typ(
            &["SRS-F01.svg".to_string(), "SRS-F02.svg".to_string()],
            &cart(),
            PaperFormat::A3,
        );
        // Chiffres 1–8 : case = largeur de colonne (390/8) × 5 mm de bande,
        // centrage horizontal et vertical (8 cases × 2 bandes × 2 folios).
        assert_eq!(
            typ.matches("box(width: 48.75mm, height: 5.00mm").count(),
            32,
            "cases de colonnes mal dimensionnées"
        );
        // Lettres A–F : case exactement de la largeur de la bande (5 mm) sur
        // la hauteur d'une ligne (6 lettres × 2 bords × 2 folios).
        assert_eq!(
            typ.matches("box(width: 5.00mm, height: 46.17mm").count(),
            24,
            "cases de lignes mal dimensionnées"
        );
        // Chaque étiquette est centrée dans les deux axes.
        assert_eq!(typ.matches("align(center + horizon,").count(), 56);
        // Les séparateurs restent strictement entre cadre extérieur et cadre
        // intérieur (premier séparateur de colonne : de y=10 à y=15 mm).
        assert!(typ.contains("dx: 68.75mm, dy: 10.00mm, line(start: (0mm, 0mm), end: (0mm, 5.00mm)"));
    }

    #[test]
    fn cartouche_exactement_sur_les_bords_du_cadre_interieur() {
        for f in [PaperFormat::A3, PaperFormat::A4] {
            let d = Dims::new(f);
            // Les bords du cadre intérieur tombent exactement à marge (10 mm)
            // + bande (5 mm) des bords de page.
            assert!((d.inner_x() + d.inner_w() - (d.page_w - MARGIN_OTHER - BAND)).abs() < 1e-9);
            assert!((d.inner_y() + d.inner_h() - (d.page_h - MARGIN_OTHER - BAND)).abs() < 1e-9);
            let typ = folio_typ(&["S.svg".to_string()], &cart(), f);
            // Cartouche 180 mm ancré à l'intersection exacte des bords
            // intérieurs (dx/dy = −(10 + 5) mm depuis les bords de page).
            assert!(
                typ.contains("dx: -15.00mm, dy: -15.00mm"),
                "cartouche non calé sur le cadre intérieur"
            );
            assert!(typ.contains("box(width: 180mm"));
            // Aucun chevauchement : le bas de la zone SVG reste au-dessus du
            // cartouche (~30 mm de haut).
            let svg_bottom = d.inner_y() + 4.0 + (d.inner_h() - 40.0);
            assert!(
                svg_bottom < d.page_h - MARGIN_OTHER - BAND - 30.0,
                "zone SVG trop basse : {svg_bottom}"
            );
        }
    }
}
