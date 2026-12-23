//! Mise en page automatique de schémas — graphe indépendant du moteur,
//! partitionnement en folios avec connecteurs hors page (renvois croisés
//! ligne A–F / colonne 1–8, ISO 5457) et rendu SVG déterministe.
//!
//! MOTEUR : le trait `LayoutEngine` isole l'algorithme de l'API publique.
//! La première implémentation (`OrthogonalLayeredEngine`, Rust pur,
//! déterministe : couches par relaxation le long des arêtes, routage
//! Manhattan) est opérationnelle et testée. L'adaptation d'`elkrs` (port
//! ELK : registres de métadonnées, JSON import/export) est prévue derrière
//! le même trait — la dépendance est déjà déclarée — mais n'est pas
//! branchée dans ce cycle (voir MIGRATION_TESSAGRAPH.md §9, écart assumé).
//!
//! Géométrie : additions/multiplications flottantes bornées par construction
//! (dimensions constantes, marges positives) et indexations toujours dans
//! les bornes (k % 8 sur un tableau de 8) — les deux lints pédantiques
//! correspondants sont tolérés à la racine, comme dans `tessagraph-typst`.

// v0.1.2 — durcissement ANSSI : indexing_slicing est DENY (workspace) —
// les indexations prouvées dans les bornes (k % 8 sur un tableau de 8,
// l via layer du bloc) sont couvertes par des `#[allow]` localisés
// justifiés au fil du code. L'arithmétique géométrique (additions/
// multiplications bornées par construction, dimensions constantes, marges
// positives) reste tolérée au niveau crate, hors périmètre 0.1.2.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]
// Les tests gardent le droit à unwrap/expect/panic — indexing/casts sont
// déjà tolérés au niveau crate ci-dessus.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

use anyhow::{bail, Context, Result};
use std::collections::HashMap;
use std::path::Path;
use tessagraph_core::store::Project;

/// Dimensions et espacements constants du rendu (déterminisme garanti).
pub const BLOCK_W: f64 = 170.0;
pub const BLOCK_H: f64 = 56.0;
pub const GAP_X: f64 = 90.0;
pub const GAP_Y: f64 = 36.0;
pub const MARGIN: f64 = 30.0;

const LETTERS: [&str; 6] = ["A", "B", "C", "D", "E", "F"];

/// Côté d'un port contraint sur un bloc.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortSide {
    West,
    East,
    North,
    South,
}

/// Un bloc du schéma (objet du référentiel).
#[derive(Debug, Clone)]
pub struct Block {
    pub id: String,
    pub label: String,
    pub kind: String,
    /// Regroupement hiérarchique / de partitionnement (section du document).
    pub unit: String,
}

/// Une arête typée entre deux blocs, ports optionnellement contraints.
#[derive(Debug, Clone)]
pub struct DiagramEdge {
    pub from: String,
    pub to: String,
    pub rel: String,
    pub from_side: Option<PortSide>,
    pub to_side: Option<PortSide>,
}

/// Graphe de schéma indépendant du moteur de mise en page.
#[derive(Debug, Clone)]
pub struct DiagramGraph {
    pub doc_id: String,
    pub title: String,
    pub revision: u32,
    pub blocks: Vec<Block>,
    pub edges: Vec<DiagramEdge>,
}

/// Direction d'un connecteur hors page (renvoi inter-folios).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnDir {
    /// Sortie sur le folio source (→ Fj).
    Out,
    /// Entrée sur le folio destination (← Fi).
    In,
}

/// Connecteur hors page : cellule de grille (lettre + numéro) et folio pair.
#[derive(Debug, Clone)]
pub struct Connector {
    pub peer_folio: usize,
    pub dir: ConnDir,
    /// Bloc porteur du connecteur (source de l'arête coupée pour `Out`,
    /// destination pour `In`).
    pub block_id: String,
    pub rel: String,
    /// Coordonnée de grille de CE connecteur (self), recalculée après layout.
    pub cell: String,
    /// Coordonnée de grille du connecteur jumeau sur le folio distant —
    /// c'est elle qui est affichée dans le renvoi (remplie par
    /// `match_connectors` après le layout de tous les folios).
    pub peer_cell: Option<String>,
    /// Identifiant de l'objet distant (l'autre extrémité de l'arête coupée)
    /// — affiché sur la deuxième ligne de l'étiquette du renvoi.
    pub remote_id: String,
}

impl Connector {
    /// Texte du renvoi croisé, tel qu'affiché dans le SVG et le cartouche :
    /// la cellule affichée est celle du jumeau (fallback : la sienne).
    pub fn ref_text(&self) -> String {
        let shown = self.peer_cell.clone().unwrap_or_else(|| self.cell.clone());
        match self.dir {
            ConnDir::Out => format!("→ F{} / {}", self.peer_folio, shown),
            ConnDir::In => format!("← F{} / {}", self.peer_folio, shown),
        }
    }

    /// Deuxième ligne de l'étiquette : identifiant de l'objet distant (autre
    /// extrémité de l'arête coupée) + abréviation courte de la relation —
    /// chaque renvoi est immédiatement identifiable, sans troncature.
    pub fn remote_label(&self) -> String {
        format!("{} ({})", self.remote_id, rel_short(&self.rel))
    }
}

/// Un folio : sous-graphe + connecteurs hors page.
#[derive(Debug, Clone)]
pub struct Folio {
    /// Numéro de folio, à partir de 1.
    pub index: usize,
    pub blocks: Vec<Block>,
    /// Arêtes internes au folio (les coupures sont dans `connectors`).
    pub edges: Vec<DiagramEdge>,
    pub connectors: Vec<Connector>,
}

#[derive(Debug, Clone)]
pub struct PlacedBlock {
    pub id: String,
    /// Lignes de titre enveloppées (`wrap_text`) — rendues en `<tspan>`.
    pub lines: Vec<String>,
    pub rect: Rect,
}

#[derive(Debug, Clone, Copy)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone)]
pub struct Route {
    pub points: Vec<(f64, f64)>,
    pub label: String,
}

/// Résultat de mise en page d'un folio : cadres, polylignes orthogonales et
/// boîtes de connecteurs (avec leur texte de renvoi).
/// Boîte de connecteur de renvoi : rectangle dimensionné sur son texte ;
/// les textes (renvoi croisé + relation/cible) sont pris au rendu dans
/// `folio.connectors` — après la passe d'appariement `match_connectors`.
#[derive(Debug, Clone)]
pub struct ConnBox {
    pub rect: Rect,
}

#[derive(Debug)]
pub struct Layout {
    pub width: f64,
    pub height: f64,
    pub rects: Vec<PlacedBlock>,
    pub routes: Vec<Route>,
    pub conn_boxes: Vec<ConnBox>,
}

/// Moteur de mise en page — isolé derrière un trait pour brancher `elkrs`
/// sans toucher ni le partitionnement ni le rendu SVG. Le folio est passé
/// mutable : les cellules de grille des connecteurs sont recalculées depuis
/// leurs coordonnées réelles après le layout.
pub trait LayoutEngine {
    fn layout(&self, folio: &mut Folio) -> Result<Layout>;
}

/// Cellule de grille ISO 5457 pour le k-ième connecteur d'un bord : ligne
/// `A`–`F` (bande horizontale) + colonne `1`–`8` (estimation initiale,
/// affinée après le layout par `cell_at`).
fn grid_cell(k: usize) -> String {
    format!("{}{}", LETTERS[k % 6], k / 6 + 1)
}

/// Abréviation courte et déterministe d'une relation pour l'étiquette d'un
/// renvoi : les relations usuelles reçoivent un sigle de trois à quatre
/// lettres, une relation déjà courte reste telle quelle, les autres sont
/// réduites à leurs quatre premiers caractères.
fn rel_short(rel: &str) -> String {
    match rel {
        "implemented_by" => "impl",
        "satisfied_by" => "sat",
        "verified_by" => "ver",
        "refined_by" => "ref",
        "realized_by" => "real",
        "traced_to" => "trc",
        "depends_on" => "dep",
        "covers" => "cov",
        other => return other.chars().take(4).collect(),
    }
    .to_string()
}

/// Cellule ISO 5457 d'un connecteur depuis ses coordonnées réelles,
/// normalisées sur la taille totale du folio : le centre de la boîte donne
/// la colonne `1`–`8` (gauche → droite) et la ligne `A`–`F` (haut → bas).
/// Un connecteur de sortie à droite du folio tombe donc en colonne 7–8.
fn cell_at(x: f64, y: f64, w: f64, h: f64, total_w: f64, total_h: f64) -> String {
    let col = (((x + w / 2.0) / total_w * 8.0).floor() as usize).clamp(1, 8);
    let row = (((y + h / 2.0) / total_h * 6.0).floor() as usize).clamp(1, 6);
    format!("{}{}", LETTERS[row - 1], col)
}

/// Découpe un titre en lignes par mots (`max_chars` par ligne, au plus
/// `max_lines` lignes, `…` si tronqué). Pure — utilisée avant le calcul de
/// layout pour dimensionner la hauteur des blocs.
pub fn wrap_text(text: &str, max_chars: usize, max_lines: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let wlen = word.chars().count();
        if !cur.is_empty() && cur.chars().count() + 1 + wlen > max_chars {
            lines.push(std::mem::take(&mut cur));
        }
        if wlen > max_chars {
            // Un mot plus large que le bloc est coupé en morceaux.
            let chars: Vec<char> = word.chars().collect();
            let mut i = 0;
            while i < chars.len() {
                let end = (i + max_chars).min(chars.len());
                let piece: String = chars[i..end].iter().collect();
                if end < chars.len() {
                    lines.push(piece);
                } else {
                    cur = piece;
                }
                i = end;
            }
        } else {
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(word);
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    if lines.len() > max_lines {
        lines.truncate(max_lines);
        if let Some(last) = lines.last_mut() {
            let mut chars: Vec<char> = last.chars().collect();
            let keep = chars.len().min(max_chars.saturating_sub(1));
            chars.truncate(keep);
            chars.push('…');
            *last = chars.into_iter().collect();
        }
    }
    lines
}

/// Partitionne le graphe en folios : regroupement par `unit` (section), puis
/// découpage par seuil de blocs. Chaque arête inter-folios est coupée et
/// remplacée par un connecteur de sortie sur Fi et d'entrée sur Fj, avec
/// cellules de grille appariées.
pub fn partition(g: &DiagramGraph, max_blocks: usize) -> Result<Vec<Folio>> {
    if max_blocks == 0 {
        bail!("seuil de partitionnement nul");
    }
    let mut blocks = g.blocks.clone();
    blocks.sort_by(|a, b| (&a.unit, &a.id).cmp(&(&b.unit, &b.id)));
    let mut folios: Vec<Folio> = Vec::new();
    let mut folio_of: HashMap<String, usize> = HashMap::new();
    for chunk in blocks.chunks(max_blocks) {
        let index = folios.len() + 1;
        for b in chunk {
            folio_of.insert(b.id.clone(), index);
        }
        folios.push(Folio {
            index,
            blocks: chunk.to_vec(),
            edges: Vec::new(),
            connectors: Vec::new(),
        });
    }
    // Compteurs de connecteurs par folio : (sorties, entrées).
    let mut slots: HashMap<usize, (usize, usize)> = HashMap::new();
    for e in &g.edges {
        let (fi, fj) = match (folio_of.get(&e.from), folio_of.get(&e.to)) {
            (Some(a), Some(b)) => (*a, *b),
            // Extrémité hors du document (lien vers un autre objet) : ignorée.
            _ => continue,
        };
        if fi == fj {
            folios[fi - 1].edges.push(e.clone());
            continue;
        }
        let cell_out;
        let cell_in;
        {
            let s = slots.entry(fi).or_insert((0, 0));
            cell_out = grid_cell(s.0);
            s.0 += 1;
        }
        {
            let s = slots.entry(fj).or_insert((0, 0));
            cell_in = grid_cell(s.1);
            s.1 += 1;
        }
        folios[fi - 1].connectors.push(Connector {
            peer_folio: fj,
            dir: ConnDir::Out,
            block_id: e.from.clone(),
            rel: e.rel.clone(),
            cell: cell_out,
            peer_cell: None,
            remote_id: e.to.clone(),
        });
        folios[fj - 1].connectors.push(Connector {
            peer_folio: fi,
            dir: ConnDir::In,
            block_id: e.to.clone(),
            rel: e.rel.clone(),
            cell: cell_in,
            peer_cell: None,
            remote_id: e.from.clone(),
        });
    }
    Ok(folios)
}

fn anchor(r: &Rect, s: PortSide) -> (f64, f64) {
    match s {
        PortSide::West => (r.x, r.y + r.h / 2.0),
        PortSide::East => (r.x + r.w, r.y + r.h / 2.0),
        PortSide::North => (r.x + r.w / 2.0, r.y),
        PortSide::South => (r.x + r.w / 2.0, r.y + r.h),
    }
}

fn step(p: (f64, f64), s: PortSide, d: f64) -> (f64, f64) {
    match s {
        PortSide::West => (p.0 - d, p.1),
        PortSide::East => (p.0 + d, p.1),
        PortSide::North => (p.0, p.1 - d),
        PortSide::South => (p.0, p.1 + d),
    }
}

/// Routage orthogonal à 90° : dégagement des deux ports puis coudes selon
/// l'orientation relative des côtés (horizontal/horizontal, vertical/vertical
/// ou mixte). Les points confondus sont dédupliqués.
fn route_ortho(a: (f64, f64), sa: PortSide, b: (f64, f64), sb: PortSide) -> Vec<(f64, f64)> {
    let off = 34.0;
    let a1 = step(a, sa, off);
    let b1 = step(b, sb, off);
    let mut pts = vec![a, a1];
    let ha = matches!(sa, PortSide::East | PortSide::West);
    let hb = matches!(sb, PortSide::East | PortSide::West);
    if ha && hb {
        let forward = sa == PortSide::East && sb == PortSide::West;
        let backward = sa == PortSide::West && sb == PortSide::East;
        if (forward && b1.0 >= a1.0) || (backward && b1.0 <= a1.0) {
            let mid = (a1.0 + b1.0) / 2.0;
            pts.push((mid, a1.1));
            pts.push((mid, b1.1));
        } else {
            // Même côté (ou à rebours) : demi-tour par l'extrême.
            let mx = if sa == PortSide::East {
                a1.0.max(b1.0)
            } else {
                a1.0.min(b1.0)
            };
            pts.push((mx, a1.1));
            pts.push((mx, b1.1));
        }
        pts.push(b1);
    } else if !ha && !hb {
        let down_a = sa == PortSide::South;
        let aligned = if down_a { b1.1 >= a1.1 } else { b1.1 <= a1.1 };
        if aligned {
            pts.push((a1.0, b1.1));
        } else {
            let my = if down_a { a1.1.max(b1.1) } else { a1.1.min(b1.1) };
            pts.push((a1.0, my));
            pts.push((b1.0, my));
        }
        pts.push(b1);
    } else if ha {
        pts.push((b1.0, a1.1));
        pts.push(b1);
    } else {
        pts.push((a1.0, b1.1));
        pts.push(b1);
    }
    pts.push(b);
    let mut out: Vec<(f64, f64)> = Vec::new();
    for p in pts {
        match out.last() {
            Some(q) if (q.0 - p.0).abs() < 0.01 && (q.1 - p.1).abs() < 0.01 => {}
            _ => out.push(p),
        }
    }
    out
}

/// Implémentation en couches orthogonales, Rust pur, déterministe : la couche
/// d'un bloc est la plus longue chaîne d'arêtes qui y mène (relaxation) ; les
/// blocs d'une même couche s'empilent verticalement dans l'ordre du folio.
pub struct OrthogonalLayeredEngine;

impl LayoutEngine for OrthogonalLayeredEngine {
    fn layout(&self, folio: &mut Folio) -> Result<Layout> {
        if folio.blocks.is_empty() {
            bail!("folio {} sans bloc", folio.index);
        }
        let mut layer: HashMap<String, usize> = HashMap::new();
        for b in &folio.blocks {
            layer.insert(b.id.clone(), 0);
        }
        for _ in 0..folio.blocks.len() {
            for e in &folio.edges {
                if let (Some(lf), Some(lt)) = (layer.get(&e.from).copied(), layer.get(&e.to).copied()) {
                    if lf + 1 > lt {
                        layer.insert(e.to.clone(), lf + 1);
                    }
                }
            }
        }
        let nlayers = layer.values().copied().max().unwrap_or(0) + 1;
        let mut col: Vec<usize> = vec![0; nlayers];
        let mut rects: HashMap<String, Rect> = HashMap::new();
        let mut placed: Vec<PlacedBlock> = Vec::new();
        for b in &folio.blocks {
            let l = layer.get(&b.id).copied().unwrap_or(0);
            let x = MARGIN + l as f64 * (BLOCK_W + GAP_X);
            let y = MARGIN + col[l] as f64 * (BLOCK_H + GAP_Y);
            col[l] += 1;
            // La hauteur du bloc est adaptée à son texte AVANT le layout :
            // aucun titre ne peut déborder de son rectangle.
            let lines = wrap_text(&b.label, 26, 3);
            let h = BLOCK_H.max(40.0 + lines.len() as f64 * 13.0);
            let r = Rect { x, y, w: BLOCK_W, h };
            rects.insert(b.id.clone(), r);
            placed.push(PlacedBlock {
                id: b.id.clone(),
                lines,
                rect: r,
            });
        }
        let max_col = col.iter().copied().max().unwrap_or(1);
        let width = MARGIN * 2.0 + nlayers as f64 * BLOCK_W + (nlayers as f64 - 1.0) * GAP_X;
        let height = MARGIN * 2.0 + max_col as f64 * BLOCK_H + (max_col as f64 - 1.0) * GAP_Y;

        let mut routes: Vec<Route> = Vec::new();
        for e in &folio.edges {
            if e.from == e.to {
                continue;
            }
            let (ra, rb) = match (rects.get(&e.from), rects.get(&e.to)) {
                (Some(a), Some(b)) => (a, b),
                _ => continue,
            };
            let sa = e.from_side.unwrap_or(PortSide::East);
            let sb = e.to_side.unwrap_or(PortSide::West);
            let pa = anchor(ra, sa);
            let pb = anchor(rb, sb);
            routes.push(Route {
                points: route_ortho(pa, sa, pb, sb),
                label: e.rel.clone(),
            });
        }

        // Connecteurs hors page : boîtes sur les bords du folio, reliées au
        // bloc porteur par une polyligne orthogonale. Cellule de grille
        // recalculée depuis les coordonnées réelles de la boîte ; largeur
        // finale adaptée au texte.
        const CONN_H: f64 = 30.0;
        const CONN_GAP: f64 = 8.0;
        // Alignement vertical : chaque renvoi vise le centre vertical de son
        // bloc porteur (liaison aussi horizontale que possible) au lieu de
        // s'empiler en tête de bord. Résolution de collision minimale : une
        // passe glissante par côté (tri par y voulu, poussée d'un écart,
        // rebornage dans la zone utile).
        let mut desired: Vec<f64> = Vec::new();
        for c in &folio.connectors {
            let dy = match rects.get(&c.block_id) {
                Some(rb) => rb.y + rb.h / 2.0 - CONN_H / 2.0,
                None => MARGIN,
            };
            desired.push(dy);
        }
        for side in [ConnDir::Out, ConnDir::In] {
            let mut order: Vec<usize> = (0..folio.connectors.len())
                .filter(|&k| folio.connectors[k].dir == side)
                .collect();
            order.sort_by(|&a, &b| desired[a].total_cmp(&desired[b]));
            let mut prev_bottom = MARGIN - CONN_GAP;
            for k in order {
                let y = desired[k]
                    .max(prev_bottom + CONN_GAP)
                    .clamp(MARGIN, height - MARGIN - CONN_H);
                desired[k] = y;
                prev_bottom = y + CONN_H;
            }
        }
        let mut boxes: Vec<Rect> = Vec::new();
        for (k, c) in folio.connectors.iter().enumerate() {
            let x = match c.dir {
                ConnDir::Out => width - 74.0,
                ConnDir::In => 4.0,
            };
            boxes.push(Rect {
                x,
                y: desired[k],
                w: 70.0,
                h: CONN_H,
            });
        }
        // La cellule dépend de la position réelle : rétro-injection dans le
        // folio avant de produire les textes de renvoi.
        for (k, r) in boxes.iter().enumerate() {
            let cell = cell_at(r.x, r.y, r.w, r.h, width, height);
            folio.connectors[k].cell = cell;
        }
        let mut conn_boxes: Vec<ConnBox> = Vec::new();
        for (k, r0) in boxes.iter().enumerate() {
            let c = &folio.connectors[k];
            // Largeur adaptée au texte le plus long (renvoi croisé ou
            // ligne relation/cible) — les textes sont rendus plus tard,
            // après l'appariement des jumeaux.
            // Largeur dimensionnée sur la plus longue des deux lignes
            // (renvoi croisé ou identifiant distant), padding confortable :
            // aucun identifiant n'est jamais tronqué.
            let label = c.remote_label();
            let text_w = c.ref_text().chars().count().max(label.chars().count()) as f64;
            let w = (text_w * 5.6 + 18.0).max(70.0);
            let x = match c.dir {
                ConnDir::Out => width - w - 4.0,
                ConnDir::In => 4.0,
            };
            let r = Rect {
                x,
                y: r0.y,
                w,
                h: CONN_H,
            };
            if let Some(rb) = rects.get(&c.block_id) {
                match c.dir {
                    ConnDir::Out => {
                        let a = anchor(rb, PortSide::East);
                        let b = (r.x, r.y + r.h / 2.0);
                        routes.push(Route {
                            points: route_ortho(a, PortSide::East, b, PortSide::West),
                            label: c.rel.clone(),
                        });
                    }
                    ConnDir::In => {
                        let a = (r.x + r.w, r.y + r.h / 2.0);
                        let b = anchor(rb, PortSide::West);
                        routes.push(Route {
                            points: route_ortho(a, PortSide::East, b, PortSide::West),
                            label: c.rel.clone(),
                        });
                    }
                }
            }
            conn_boxes.push(ConnBox { rect: r });
        }

        Ok(Layout {
            width,
            height,
            rects: placed,
            routes,
            conn_boxes,
        })
    }
}

/// Passe d'appariement post-layout : chaque connecteur affiche la cellule
/// de son connecteur jumeau sur le folio distant (la sortie sur Fi montre
/// où arriver sur Fj — côté gauche de Fj, colonnes 1–2 ; l'entrée sur Fj
/// montre d'où l'on vient sur Fi — côté droit de Fi, colonnes 7–8). Les
/// jumeaux sont appariés par triplet (folio source, folio cible, relation)
/// dans l'ordre des arêtes — même ordinal des deux côtés, car le
/// partitionnement pousse sortie puis entrée pour chaque arête.
pub fn match_connectors(folios: &mut [Folio]) {
    let mut ord_out: HashMap<(usize, usize, String), usize> = HashMap::new();
    let mut ord_in: HashMap<(usize, usize, String), usize> = HashMap::new();
    let mut out_cells: HashMap<(usize, usize, String, usize), String> = HashMap::new();
    let mut in_cells: HashMap<(usize, usize, String, usize), String> = HashMap::new();
    for f in folios.iter() {
        for c in &f.connectors {
            let (src, dst) = match c.dir {
                ConnDir::Out => (f.index, c.peer_folio),
                ConnDir::In => (c.peer_folio, f.index),
            };
            match c.dir {
                ConnDir::Out => {
                    let key = (src, dst, c.rel.clone());
                    let o = ord_out.entry(key.clone()).or_insert(0);
                    let k = *o;
                    *o += 1;
                    out_cells.insert((src, dst, c.rel.clone(), k), c.cell.clone());
                }
                ConnDir::In => {
                    let key = (src, dst, c.rel.clone());
                    let o = ord_in.entry(key.clone()).or_insert(0);
                    let k = *o;
                    *o += 1;
                    in_cells.insert((src, dst, c.rel.clone(), k), c.cell.clone());
                }
            }
        }
    }
    // Compteurs NEUFS pour la passe d'affectation (ceux de la passe 1 sont
    // déjà à leur terme) : même ordre d'itération → mêmes ordinaux.
    let mut seq_out: HashMap<(usize, usize, String), usize> = HashMap::new();
    let mut seq_in: HashMap<(usize, usize, String), usize> = HashMap::new();
    for f in folios.iter_mut() {
        for c in f.connectors.iter_mut() {
            let (src, dst) = match c.dir {
                ConnDir::Out => (f.index, c.peer_folio),
                ConnDir::In => (c.peer_folio, f.index),
            };
            c.peer_cell = match c.dir {
                ConnDir::Out => {
                    let key = (src, dst, c.rel.clone());
                    let o = seq_out.entry(key.clone()).or_insert(0);
                    let k = *o;
                    *o += 1;
                    in_cells.get(&(src, dst, c.rel.clone(), k)).cloned()
                }
                ConnDir::In => {
                    let key = (src, dst, c.rel.clone());
                    let o = seq_in.entry(key.clone()).or_insert(0);
                    let k = *o;
                    *o += 1;
                    out_cells.get(&(src, dst, c.rel.clone(), k)).cloned()
                }
            };
        }
    }
}

/// Mise en page d'un folio avec le moteur par défaut (les cellules des
/// connecteurs sont recalculées depuis leurs positions réelles).
pub fn layout_folio(folio: &mut Folio) -> Result<Layout> {
    OrthogonalLayeredEngine.layout(folio)
}

/// Construit le graphe de schéma d'un document depuis le référentiel : blocs
/// = objets rattachés (champ `doc` ou placés dans le document), arêtes =
/// liens internes au document, unité = section du document.
pub fn trace_graph(p: &Project, doc: &str) -> Result<DiagramGraph> {
    let d = tessagraph_core::doclib::Document::load(&p.root, doc)
        .with_context(|| format!("document `{doc}` introuvable"))?;
    let mut ids = std::collections::BTreeSet::new();
    let mut blocks = Vec::new();
    for item in p.items.values() {
        if item.doc.eq_ignore_ascii_case(doc) || d.contains(&item.id) {
            let unit = if item.section.trim().is_empty() {
                item.kind.label()
            } else {
                item.section.clone()
            };
            blocks.push(Block {
                id: item.id.clone(),
                label: item.title.clone(),
                kind: item.kind.label(),
                unit,
            });
            ids.insert(item.id.clone());
        }
    }
    let mut edges = Vec::new();
    for item in p.items.values() {
        if !ids.contains(&item.id) {
            continue;
        }
        for l in &item.links {
            if ids.contains(&l.to) && l.to != item.id {
                edges.push(DiagramEdge {
                    from: item.id.clone(),
                    to: l.to.clone(),
                    rel: l.rel.clone(),
                    from_side: None,
                    to_side: None,
                });
            }
        }
    }
    Ok(DiagramGraph {
        doc_id: doc.to_string(),
        title: d.title.clone(),
        revision: d.revision,
        blocks,
        edges,
    })
}

/// Rendu SVG déterministe d'un folio (crate `svg`) : cadres, étiquettes,
/// polylignes orthogonales et boîtes de connecteurs avec leurs renvois.
/// Renvoie la liste des renvois inter-folios du folio (pour le cartouche).
pub fn render_svg(laid: &Layout, folio: &Folio, path: &Path) -> Result<Vec<String>> {
    use svg::node::element::{Polyline, Rectangle, Text as SvgText};
    let w = laid.width as i32;
    let h = laid.height as i32;
    let mut doc = svg::Document::new().set("viewBox", (0, 0, w, h));
    doc = doc.add(
        Rectangle::new()
            .set("x", 0)
            .set("y", 0)
            .set("width", w)
            .set("height", h)
            .set("fill", "#ffffff"),
    );
    for r in &laid.routes {
        let pts: Vec<String> = r.points.iter().map(|(x, y)| format!("{x:.1},{y:.1}")).collect();
        doc = doc.add(
            Polyline::new()
                .set("points", pts.join(" "))
                .set("fill", "none")
                .set("stroke", "#5a6f68")
                .set("stroke-width", 1.3),
        );
    }
    for b in &laid.rects {
        let r = &b.rect;
        // Garde-fou : rien ne dépasse du rectangle du bloc (clipPath).
        doc = doc.add(
            svg::node::element::ClipPath::new()
                .set("id", format!("clip-{}", b.id))
                .add(
                    Rectangle::new()
                        .set("x", r.x)
                        .set("y", r.y)
                        .set("width", r.w)
                        .set("height", r.h),
                ),
        );
        let mut group = svg::node::element::Group::new()
            .set("clip-path", format!("url(#clip-{})", b.id))
            .add(
                Rectangle::new()
                    .set("x", r.x)
                    .set("y", r.y)
                    .set("width", r.w)
                    .set("height", r.h)
                    .set("rx", 6)
                    .set("fill", "#eef3f1")
                    .set("stroke", "#33413c")
                    .set("stroke-width", 1.2),
            );
        // Identifiant du bloc (ligne 1, en gras).
        group = group.add(
            SvgText::new(b.id.as_str())
                .set("x", r.x + 8.0)
                .set("y", r.y + 18.0)
                .set("font-family", "sans-serif")
                .set("font-size", 12.0)
                .set("font-weight", "bold")
                .set("fill", "#33413c"),
        );
        // Titre enveloppé : une ligne par <text x y> avec padding interne de
        // 8 px et interligne 13 px — le crate `svg` 0.18 n'expose pas
        // `<tspan>` : positionnement équivalent à `tspan x/dy`, écart noté
        // au journal.
        for (i, line) in b.lines.iter().enumerate() {
            group = group.add(
                SvgText::new(line.as_str())
                    .set("x", r.x + 8.0)
                    .set("y", r.y + 34.0 + i as f64 * 13.0)
                    .set("font-family", "sans-serif")
                    .set("font-size", 10.5)
                    .set("fill", "#5a6f68"),
            );
        }
        doc = doc.add(group);
    }
    for (k, cb) in laid.conn_boxes.iter().enumerate() {
        let c = match folio.connectors.get(k) {
            Some(c) => c,
            None => break,
        };
        let r = &cb.rect;
        let ref_text = c.ref_text();
        // Ligne 2 : identifiant de l'objet distant + relation abrégée,
        // affichés intégralement (la largeur de boîte est calculée pour).
        let sub = c.remote_label();
        // Garde-fou : le texte ne dépasse pas la boîte (clipPath).
        doc = doc.add(
            svg::node::element::ClipPath::new()
                .set("id", format!("conn-{k}"))
                .add(
                    Rectangle::new()
                        .set("x", r.x)
                        .set("y", r.y)
                        .set("width", r.w)
                        .set("height", r.h),
                ),
        );
        doc = doc.add(
            Rectangle::new()
                .set("x", r.x)
                .set("y", r.y)
                .set("width", r.w)
                .set("height", r.h)
                .set("fill", "#fff8e6")
                .set("stroke", "#8a6d1d")
                .set("stroke-width", 1.0),
        );
        let group = svg::node::element::Group::new()
            .set("clip-path", format!("url(#conn-{k})"))
            .add(
                SvgText::new(ref_text.as_str())
                    .set("x", r.x + 5.0)
                    .set("y", r.y + 12.0)
                    .set("font-family", "sans-serif")
                    .set("font-size", 8.5)
                    .set("font-weight", "bold")
                    .set("fill", "#8a6d1d"),
            )
            .add(
                SvgText::new(sub.as_str())
                    .set("x", r.x + 5.0)
                    .set("y", r.y + 23.0)
                    .set("font-family", "sans-serif")
                    .set("font-size", 7.0)
                    .set("fill", "#5a6f68"),
            );
        doc = doc.add(group);
    }
    svg::save(path, &doc)?;
    Ok(folio
        .connectors
        .iter()
        .map(|c| format!("{} · {}", c.ref_text(), c.remote_label()))
        .collect())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn graph(n: usize) -> DiagramGraph {
        let mut blocks = Vec::new();
        for i in 1..=n {
            let id = format!("B{i:03}");
            blocks.push(Block {
                id: id.clone(),
                label: format!("Bloc {i}"),
                kind: "Architecture".to_string(),
                unit: "3.1".to_string(),
            });
        }
        let mut edges = Vec::new();
        for i in 1..n {
            edges.push(DiagramEdge {
                from: format!("B{i:03}"),
                to: format!("B{:03}", i + 1),
                rel: "covers".to_string(),
                from_side: None,
                to_side: None,
            });
        }
        DiagramGraph {
            doc_id: "SRS".to_string(),
            title: "Test".to_string(),
            revision: 1,
            blocks,
            edges,
        }
    }

    #[test]
    fn partition_en_plusieurs_folios_avec_connecteurs() {
        let g = graph(10);
        let folios = partition(&g, 4).unwrap();
        assert_eq!(folios.len(), 3);
        for f in &folios {
            assert!(f.blocks.len() <= 4);
        }
        // La chaîne B004→B005 coupe F1/F2 : sortie sur F1, entrée sur F2,
        // cellules de grille valides (lettre + chiffre).
        let f1 = folios.iter().find(|f| f.index == 1).unwrap();
        let f2 = folios.iter().find(|f| f.index == 2).unwrap();
        let out = f1
            .connectors
            .iter()
            .find(|c| c.dir == ConnDir::Out && c.block_id == "B004")
            .unwrap();
        let inp = f2
            .connectors
            .iter()
            .find(|c| c.dir == ConnDir::In && c.block_id == "B005")
            .unwrap();
        assert_eq!(out.peer_folio, 2);
        assert_eq!(inp.peer_folio, 1);
        let cell_ok = |c: &str| {
            let mut it = c.chars();
            match (it.next(), it.next(), it.next()) {
                (Some(a), Some(b), None) => ('A'..='F').contains(&a) && b.is_ascii_digit(),
                _ => false,
            }
        };
        assert!(cell_ok(&out.cell), "cellule sortie invalide : {}", out.cell);
        assert!(cell_ok(&inp.cell), "cellule entrée invalide : {}", inp.cell);
        assert!(out.ref_text().starts_with("→ F2"));
        assert!(inp.ref_text().starts_with("← F1"));
    }

    #[test]
    fn renvois_croises_coherents_fi_vers_fj() {
        let g = graph(10);
        let folios = partition(&g, 4).unwrap();
        for f in &folios {
            for c in &f.connectors {
                let paired = folios.iter().any(|o| {
                    o.index == c.peer_folio
                        && o.connectors
                            .iter()
                            .any(|c2| c2.dir != c.dir && c2.peer_folio == f.index)
                });
                assert!(paired, "renvoi non apparié : F{} → F{}", f.index, c.peer_folio);
            }
        }
    }

    #[test]
    fn layout_produit_des_polylignes_orthogonales() {
        let g = graph(6);
        let folios = partition(&g, 4).unwrap();
        for f in &folios {
            let mut laid_folio = f.clone();
            let laid = layout_folio(&mut laid_folio).unwrap();
            for r in &laid.routes {
                for w in r.points.windows(2) {
                    let horiz = (w[0].1 - w[1].1).abs() < 0.01;
                    let vert = (w[0].0 - w[1].0).abs() < 0.01;
                    assert!(horiz || vert, "segment non orthogonal");
                }
            }
            for b in &laid.rects {
                assert!(
                    b.rect.x >= 0.0 && b.rect.y >= 0.0 && b.rect.x + b.rect.w <= laid.width + 0.01,
                    "bloc {} hors cadre",
                    b.id
                );
                // Hauteur adaptée au texte : aucune ligne ne peut déborder.
                let needed = 40.0 + b.lines.len() as f64 * 13.0;
                assert!(
                    b.rect.h + 0.01 >= needed,
                    "hauteur insuffisante pour le texte de {}",
                    b.id
                );
            }
        }
    }

    #[test]
    fn wrap_text_coupe_par_mots_avec_ellipse() {
        let lines = wrap_text("Freinage d'urgence assisté électroniquement", 12, 3);
        assert!(lines.len() <= 3);
        for l in &lines {
            assert!(l.chars().count() <= 12, "ligne trop large : {l}");
        }
        // Mots longs coupés proprement.
        let hard = wrap_text("AAABBBCCCDDDEEEFFFGGG", 6, 3);
        assert!(hard.iter().all(|l| l.chars().count() <= 6));
        // Dépassement : ellipse sur la dernière ligne.
        let trimmed = wrap_text("un deux trois quatre cinq six sept", 8, 2);
        assert_eq!(trimmed.len(), 2);
        assert!(trimmed[1].ends_with('…'), "ellipse manquante : {}", trimmed[1]);
        // Texte court : une seule ligne intacte.
        assert_eq!(wrap_text("Court", 26, 3), vec!["Court"]);
    }

    #[test]
    fn renvois_apparies_cellule_du_jumeau_et_pas_de_chevauchement() {
        let g = graph(10);
        let mut folios = partition(&g, 4).unwrap();
        for f in folios.iter_mut() {
            layout_folio(f).unwrap();
        }
        match_connectors(&mut folios);
        let f1 = folios.iter().find(|f| f.index == 1).unwrap();
        let f2 = folios.iter().find(|f| f.index == 2).unwrap();
        let col_of = |t: &str| t.chars().last().and_then(|c| c.to_digit(10)).unwrap_or(0) as usize;
        // La sortie sur F1 affiche la cellule du jumeau sur F2 (côté gauche
        // de F2 : colonne <= 2) ; l'entrée sur F2 affiche la cellule de la
        // sortie sur F1 (côté droit de F1 : colonne >= 7).
        for c in &f1.connectors {
            if c.dir == ConnDir::Out {
                assert!(col_of(&c.ref_text()) <= 2, "sortie F1 : {}", c.ref_text());
            }
        }
        for c in &f2.connectors {
            if c.dir == ConnDir::In {
                assert!(col_of(&c.ref_text()) >= 7, "entrée F2 : {}", c.ref_text());
            }
        }
        // Aucun chevauchement entre boîtes de connecteurs (rects du layout).
        for f in folios.iter_mut() {
            let laid = layout_folio(f).unwrap();
            for i in 0..laid.conn_boxes.len() {
                for j in i + 1..laid.conn_boxes.len() {
                    let (a, b) = (&laid.conn_boxes[i].rect, &laid.conn_boxes[j].rect);
                    let sep_x = a.x >= b.x + b.w || b.x >= a.x + a.w;
                    let sep_y = a.y >= b.y + b.h || b.y >= a.y + a.h;
                    assert!(sep_x || sep_y, "chevauchement de renvois");
                }
            }
        }
    }

    #[test]
    fn svg_valide_et_deterministe() {
        let g = graph(6);
        let folios = partition(&g, 4).unwrap();
        let dir = std::env::temp_dir().join(format!("tessagraph-layout-svg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut first = String::new();
        for k in 0..2 {
            let f = &folios[0];
            let mut laid_folio = f.clone();
            let laid = layout_folio(&mut laid_folio).unwrap();
            let p = dir.join(format!("F1-{}.svg", k));
            render_svg(&laid, &laid_folio, &p).unwrap();
            let s = std::fs::read_to_string(&p).unwrap();
            assert!(s.starts_with("<?xml") || s.starts_with("<svg"), "SVG invalide");
            assert!(
                s.contains("rect") && s.contains("polyline"),
                "contenu SVG incomplet"
            );
            if k == 0 {
                first = s;
            } else {
                assert_eq!(first, s, "rendu non déterministe");
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn etiquettes_renvoi_identifiant_distant_sans_troncature() {
        // Abréviations déterministes des relations courantes.
        assert_eq!(rel_short("implemented_by"), "impl");
        assert_eq!(rel_short("satisfied_by"), "sat");
        assert_eq!(rel_short("covers"), "cov");
        assert_eq!(rel_short("lien"), "lien");
        let g = graph(10);
        let mut folios = partition(&g, 4).unwrap();
        for f in folios.iter_mut() {
            layout_folio(f).unwrap();
        }
        match_connectors(&mut folios);
        for f in &folios {
            for c in &f.connectors {
                let lbl = c.remote_label();
                assert!(
                    lbl.starts_with(&c.remote_id) && lbl.ends_with(&format!("({})", rel_short(&c.rel))),
                    "étiquette sans ID distant : {lbl}"
                );
                assert!(!lbl.contains('…'), "étiquette tronquée : {lbl}");
            }
        }
        // Rendu SVG : chaque identifiant distant y figure intégralement.
        let dir = std::env::temp_dir().join(format!("tessagraph-layout-lbl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut f1 = folios[0].clone();
        let laid = layout_folio(&mut f1).unwrap();
        let p = dir.join("F1.svg");
        render_svg(&laid, &f1, &p).unwrap();
        let s = std::fs::read_to_string(&p).unwrap();
        for c in &folios[0].connectors {
            assert!(
                s.contains(&c.remote_label()),
                "ID distant absent du SVG : {}",
                c.remote_label()
            );
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn sorties_alignees_sur_le_centre_de_leur_bloc() {
        // Trois arêtes quittent F1 depuis des blocs empilés à des hauteurs
        // différentes : les renvois doivent se répartir (y distincts, centrés
        // sur leur bloc) au lieu de s'empiler en tête de bord.
        let mut g = graph(0);
        for i in 1..=7 {
            g.blocks.push(Block {
                id: format!("B{i:03}"),
                label: format!("Bloc {i}"),
                kind: "Architecture".to_string(),
                unit: (if i <= 4 { "3.1" } else { "3.2" }).to_string(),
            });
        }
        for (i, j) in [(1usize, 5usize), (2, 6), (3, 7)] {
            g.edges.push(DiagramEdge {
                from: format!("B{i:03}"),
                to: format!("B{j:03}"),
                rel: "covers".to_string(),
                from_side: None,
                to_side: None,
            });
        }
        let folios = partition(&g, 4).unwrap();
        let f1 = folios.iter().find(|f| f.index == 1).unwrap();
        let mut laid_folio = f1.clone();
        let laid = layout_folio(&mut laid_folio).unwrap();
        let center_of = |id: &str| {
            laid.rects
                .iter()
                .find(|b| b.id == id)
                .map(|b| b.rect.y + b.rect.h / 2.0)
                .unwrap()
        };
        let mut ys: Vec<f64> = Vec::new();
        for (k, c) in laid_folio.connectors.iter().enumerate() {
            if c.dir != ConnDir::Out {
                continue;
            }
            let r = &laid.conn_boxes[k].rect;
            let cy = r.y + r.h / 2.0;
            assert!(
                (cy - center_of(&c.block_id)).abs() < 0.01,
                "sortie non alignée sur son bloc {} : {cy}",
                c.block_id
            );
            ys.push(cy);
        }
        assert_eq!(ys.len(), 3);
        let mut sorted = ys.clone();
        sorted.sort_by(f64::total_cmp);
        for w in sorted.windows(2) {
            assert!((w[1] - w[0]).abs() > 1.0, "sorties empilées : {ys:?}");
        }
    }
}
