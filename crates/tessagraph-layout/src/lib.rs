//! Automatic diagram layout — engine-independent graph, folio
//! partitioning with off-page connectors (cross references, row
//! A–F / column 1–8, ISO 5457) and deterministic SVG rendering.
//!
//! ENGINE: the `LayoutEngine` trait isolates the algorithm from the public API.
//! The first implementation (`OrthogonalLayeredEngine`, pure Rust,
//! deterministic: layers by relaxation along the edges, Manhattan
//! routing) is operational and tested. The `elkrs` adaptation (ELK port:
//! metadata registers, JSON import/export) is planned behind
//! the same trait — the dependency is already declared — but is not
//! wired in this cycle (see MIGRATION_TESSAGRAPH.md §9, accepted gap).
//!
//! Geometry: floating-point additions/multiplications bounded by construction
//! (constant dimensions, positive margins) and indexations always within
//! bounds (k % 8 on an array of 8) — the two pedantic lints
//! matching them are tolerated at the root, as in `tessagraph-typst`.

// v0.1.2 — ANSSI hardening: indexing_slicing is DENY (workspace) —
// the indexations proven within bounds (k % 8 on an array of 8,
// l via the block layer) are covered by localised `#[allow]`s
// justified along the code. Geometric arithmetic (additions/
// multiplications bounded by construction, constant dimensions, positive
// margins) stays tolerated at crate level, outside the 0.1.2 scope.
#![allow(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]
// Tests keep the right to unwrap/expect/panic — indexing/casts are
// already tolerated at crate level above.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

use anyhow::{bail, Context, Result};
use std::collections::HashMap;
use std::path::Path;
use tessagraph_core::store::Project;

/// Constant dimensions and spacings of the rendering (guaranteed determinism).
pub const BLOCK_W: f64 = 170.0;
pub const BLOCK_H: f64 = 56.0;
pub const GAP_X: f64 = 90.0;
pub const GAP_Y: f64 = 36.0;
pub const MARGIN: f64 = 30.0;

/// Connector boxes: height, gap between two of them and distance to the edge.
const CONN_H: f64 = 30.0;
const CONN_GAP: f64 = 8.0;
const CONN_EDGE: f64 = 4.0;

const LETTERS: [&str; 6] = ["A", "B", "C", "D", "E", "F"];

/// Side of a constrained port on a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortSide {
    West,
    East,
    North,
    South,
}

/// A diagram block (an item of the repository).
#[derive(Debug, Clone)]
pub struct Block {
    pub id: String,
    pub label: String,
    pub kind: String,
    /// Hierarchical / partitioning grouping (section of the document).
    pub unit: String,
}

/// A typed edge between two blocks, ports optionally constrained.
#[derive(Debug, Clone)]
pub struct DiagramEdge {
    pub from: String,
    pub to: String,
    pub rel: String,
    pub from_side: Option<PortSide>,
    pub to_side: Option<PortSide>,
}

/// Diagram graph independent of the layout engine.
#[derive(Debug, Clone)]
pub struct DiagramGraph {
    pub doc_id: String,
    pub title: String,
    pub revision: u32,
    pub blocks: Vec<Block>,
    pub edges: Vec<DiagramEdge>,
}

/// Direction of an off-page connector (cross-folio reference).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnDir {
    /// Exit on the source folio (→ Fj).
    Out,
    /// Entry on the destination folio (← Fi).
    In,
}

/// Off-page connector: grid cell (letter + number) and peer folio.
#[derive(Debug, Clone)]
pub struct Connector {
    pub peer_folio: usize,
    pub dir: ConnDir,
    /// Block carrying the connector (source of the cut edge for `Out`,
    /// destination for `In`).
    pub block_id: String,
    pub rel: String,
    /// Grid coordinate of THIS connector (self), recomputed after layout.
    pub cell: String,
    /// Grid coordinate of the twin connector on the remote folio —
    /// it is the one displayed in the reference (filled by
    /// `match_connectors` after the layout of all folios).
    pub peer_cell: Option<String>,
    /// Identifier of the remote item (the other end of the cut edge)
    /// — displayed on the second line of the reference label.
    pub remote_id: String,
}

impl Connector {
    /// Cross-reference text, as displayed in the SVG and the title block:
    /// the displayed cell is the twin's (fallback: its own).
    pub fn ref_text(&self) -> String {
        let shown = self.peer_cell.clone().unwrap_or_else(|| self.cell.clone());
        match self.dir {
            ConnDir::Out => format!("→ F{} / {}", self.peer_folio, shown),
            ConnDir::In => format!("← F{} / {}", self.peer_folio, shown),
        }
    }

    /// Second line of the label: identifier of the remote item (other
    /// end of the cut edge) + short abbreviation of the relation —
    /// every reference is immediately identifiable, without truncation.
    pub fn remote_label(&self) -> String {
        format!("{} ({})", self.remote_id, rel_short(&self.rel))
    }
}

/// Un folio : sous-graphe + connecteurs hors page.
#[derive(Debug, Clone)]
pub struct Folio {
    /// Folio number, starting at 1.
    pub index: usize,
    pub blocks: Vec<Block>,
    /// Edges internal to the folio (cuts live in `connectors`).
    pub edges: Vec<DiagramEdge>,
    pub connectors: Vec<Connector>,
}

#[derive(Debug, Clone)]
pub struct PlacedBlock {
    pub id: String,
    /// Wrapped title lines (`wrap_text`) — rendered as `<tspan>`.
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

/// Layout result of a folio: frames, orthogonal polylines and
/// connector boxes (with their reference text).
/// Reference connector box: rectangle sized on its text;
/// the texts (cross-reference + relation/target) are taken at render time from
/// `folio.connectors` — after the `match_connectors` matching pass.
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

/// Layout engine — isolated behind a trait to plug in `elkrs`
/// without touching either the partitioning or the SVG rendering. The folio is passed
/// mutable: the grid cells of the connectors are recomputed from
/// their real coordinates after the layout.
pub trait LayoutEngine {
    fn layout(&self, folio: &mut Folio) -> Result<Layout>;
}

/// ISO 5457 grid cell for the k-th connector of an edge: row
/// `A`–`F` (horizontal band) + column `1`–`8` (initial estimate,
/// refined after the layout by `cell_at`).
fn grid_cell(k: usize) -> String {
    format!("{}{}", LETTERS[k % 6], k / 6 + 1)
}

/// Short, deterministic abbreviation of a relation for the label of a
/// reference: usual relations get a three-to-four letter
/// acronym, an already-short relation stays as-is, the others are
/// reduced to their first four characters.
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

/// ISO 5457 cell of a connector from its real coordinates,
/// normalised on the total folio size: the centre of the box gives
/// the column `1`–`8` (left → right) and the row `A`–`F` (top → bottom).
/// An exit connector on the right of the folio therefore lands in column 7–8.
fn cell_at(x: f64, y: f64, w: f64, h: f64, total_w: f64, total_h: f64) -> String {
    let col = (((x + w / 2.0) / total_w * 8.0).floor() as usize + 1).clamp(1, 8);
    let row = (((y + h / 2.0) / total_h * 6.0).floor() as usize + 1).clamp(1, 6);
    format!("{}{}", LETTERS[row - 1], col)
}

/// Width of a connector box: the longest of its two lines, so that no
/// identifier is ever truncated.
fn connector_width(c: &Connector) -> f64 {
    let longest = c.ref_text().chars().count().max(c.remote_label().chars().count());
    (longest as f64 * 5.6 + 18.0).max(70.0)
}

/// Width of the widest connector of a side, 0 when it has none.
fn connector_column_width(folio: &Folio, side: ConnDir) -> f64 {
    folio
        .connectors
        .iter()
        .filter(|c| c.dir == side)
        .map(connector_width)
        .fold(0.0, f64::max)
}

/// Bottom of the connectors of a side once stacked, 0 when it has none.
fn connector_column_bottom(folio: &Folio, side: ConnDir) -> f64 {
    match folio.connectors.iter().filter(|c| c.dir == side).count() {
        0 => 0.0,
        n => MARGIN + n as f64 * (CONN_H + CONN_GAP) - CONN_GAP,
    }
}

/// Cuts a title into word lines (`max_chars` per line, at most
/// `max_lines` lines, `…` when truncated). Pure — used before the layout
/// computation to size the block heights.
pub fn wrap_text(text: &str, max_chars: usize, max_lines: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let wlen = word.chars().count();
        if !cur.is_empty() && cur.chars().count() + 1 + wlen > max_chars {
            lines.push(std::mem::take(&mut cur));
        }
        if wlen > max_chars {
            // A word wider than the block is cut into pieces.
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

/// Partitions the graph into folios: grouping by `unit` (section), then
/// cutting by a block threshold. Every cross-folio edge is cut and
/// replaced by an exit connector on Fi and an entry on Fj, with
/// paired grid cells.
pub fn partition(g: &DiagramGraph, max_blocks: usize) -> Result<Vec<Folio>> {
    if max_blocks == 0 {
        bail!("zero partitioning threshold");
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
    // Connector counters per folio: (exits, entries).
    let mut slots: HashMap<usize, (usize, usize)> = HashMap::new();
    for e in &g.edges {
        let (fi, fj) = match (folio_of.get(&e.from), folio_of.get(&e.to)) {
            (Some(a), Some(b)) => (*a, *b),
            // End outside the document (link to another item): ignored.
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

/// 90° orthogonal routing: clearance of both ports then bends according
/// to the relative orientation of the sides (horizontal/horizontal, vertical/vertical
/// or mixed). Coinciding points are deduplicated.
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
            // Same side (or backwards): U-turn via the extreme.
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

/// Orthogonal layered implementation, pure Rust, deterministic: the layer
/// of a block is the longest chain of edges leading to it (relaxation);
/// blocks of the same layer stack vertically in folio order.
pub struct OrthogonalLayeredEngine;

impl LayoutEngine for OrthogonalLayeredEngine {
    fn layout(&self, folio: &mut Folio) -> Result<Layout> {
        if folio.blocks.is_empty() {
            bail!("folio {} without blocks", folio.index);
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
        // Connector boxes stand in gutters of their own, on either side of the
        // blocks: they never cover one, and the links have room to turn.
        let in_w = connector_column_width(folio, ConnDir::In);
        let out_w = connector_column_width(folio, ConnDir::Out);
        let left = if in_w > 0.0 {
            CONN_EDGE + in_w + GAP_X
        } else {
            MARGIN
        };
        let right = if out_w > 0.0 {
            CONN_EDGE + out_w + GAP_X
        } else {
            MARGIN
        };
        let mut col: Vec<usize> = vec![0; nlayers];
        let mut rects: HashMap<String, Rect> = HashMap::new();
        let mut placed: Vec<PlacedBlock> = Vec::new();
        for b in &folio.blocks {
            let l = layer.get(&b.id).copied().unwrap_or(0);
            let x = left + l as f64 * (BLOCK_W + GAP_X);
            let y = MARGIN + col[l] as f64 * (BLOCK_H + GAP_Y);
            col[l] += 1;
            // The block height is fitted to its text BEFORE the layout:
            // no title can overflow its rectangle.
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
        let width = left + nlayers as f64 * BLOCK_W + (nlayers as f64 - 1.0) * GAP_X + right;
        // As high as the tallest column, blocks or connectors.
        let bottom = [ConnDir::In, ConnDir::Out]
            .into_iter()
            .map(|side| connector_column_bottom(folio, side))
            .chain(placed.iter().map(|b| b.rect.y + b.rect.h))
            .fold(0.0, f64::max);
        let height = bottom + MARGIN;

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

        // Off-page connectors: one box per reference in its gutter, linked to
        // the carrying block. Each box aims at the centre of its block; the
        // ones that would touch are spread out, downwards then back up, which
        // always fits because the folio is as high as the whole stack.
        let mut tops: Vec<f64> = folio
            .connectors
            .iter()
            .map(|c| match rects.get(&c.block_id) {
                Some(rb) => rb.y + rb.h / 2.0 - CONN_H / 2.0,
                None => MARGIN,
            })
            .collect();
        for side in [ConnDir::Out, ConnDir::In] {
            let mut order: Vec<usize> = (0..folio.connectors.len())
                .filter(|&k| folio.connectors[k].dir == side)
                .collect();
            order.sort_by(|&a, &b| tops[a].total_cmp(&tops[b]));
            let mut free_from = MARGIN;
            for &k in &order {
                tops[k] = tops[k].max(free_from);
                free_from = tops[k] + CONN_H + CONN_GAP;
            }
            let mut free_to = height - MARGIN;
            for &k in order.iter().rev() {
                tops[k] = tops[k].min(free_to - CONN_H);
                free_to = tops[k] - CONN_GAP;
            }
        }
        let mut conn_boxes: Vec<ConnBox> = Vec::new();
        for (c, &y) in folio.connectors.iter_mut().zip(&tops) {
            let w = connector_width(c);
            let x = match c.dir {
                ConnDir::Out => width - w - CONN_EDGE,
                ConnDir::In => CONN_EDGE,
            };
            let r = Rect { x, y, w, h: CONN_H };
            // The grid cell depends on the real position.
            c.cell = cell_at(r.x, r.y, r.w, r.h, width, height);
            if let Some(rb) = rects.get(&c.block_id) {
                let (from, to) = match c.dir {
                    ConnDir::Out => (rb, &r),
                    ConnDir::In => (&r, rb),
                };
                routes.push(Route {
                    points: route_ortho(
                        anchor(from, PortSide::East),
                        PortSide::East,
                        anchor(to, PortSide::West),
                        PortSide::West,
                    ),
                    label: c.rel.clone(),
                });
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

/// Gives each connector the grid cell where it is printed. `cell` receives the
/// centre of its box, in the coordinates of the folio: only the page knows where
/// it places the drawing in its grid. To call before `match_connectors`.
pub fn locate_connectors(folio: &mut Folio, laid: &Layout, cell: impl Fn(f64, f64) -> String) {
    for (c, placed) in folio.connectors.iter_mut().zip(&laid.conn_boxes) {
        let r = placed.rect;
        c.cell = cell(r.x + r.w / 2.0, r.y + r.h / 2.0);
    }
}

/// Post-layout matching pass: every connector displays the grid cell
/// of its twin connector on the remote folio (the exit on Fi shows
/// where to arrive on Fj — left side of Fj, columns 1–2; the entry on Fj
/// shows where one comes from on Fi — right side of Fi, columns 7–8). The
/// twins are paired by triplet (source folio, target folio, relation)
/// in edge order — same ordinal on both sides, because the
/// partitioning pushes exit then entry for each edge.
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
    // BRAND-NEW counters for the assignment pass (those of pass 1 are
    // already exhausted): same iteration order → same ordinals.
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

/// Layout of a folio with the default engine (the grid cells of the
/// connectors are recomputed from their real positions).
pub fn layout_folio(folio: &mut Folio) -> Result<Layout> {
    OrthogonalLayeredEngine.layout(folio)
}

/// Builds the diagram graph of a document from the repository: blocks
/// = routed items (`doc` field or placed in the document), edges =
/// links internal to the document, unit = section of the document.
pub fn trace_graph(p: &Project, doc: &str) -> Result<DiagramGraph> {
    let d = tessagraph_core::doclib::Document::load(&p.root, doc)
        .with_context(|| format!("document `{doc}` not found"))?;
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

/// Deterministic SVG rendering of a folio (`svg` crate): frames, labels,
/// orthogonal polylines and connector boxes with their references.
/// Returns the list of cross-folio references of the folio (for the title block).
pub fn render_svg(laid: &Layout, folio: &Folio, path: &Path) -> Result<Vec<String>> {
    use svg::node::element::{Definitions, Marker, Polyline, Rectangle, Text as SvgText};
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
    // Arrowheads: an SVG marker placed at the end of every route polyline —
    // including inter-folio jumpers, whose tip points at the connector box
    // (still readable). Defined once per folio in <defs>; deterministic
    // rendering unchanged.
    doc = doc.add(
        Definitions::new().add(
            Marker::new()
                .set("id", "arrow-h")
                .set("viewBox", (0, 0, 10, 10))
                .set("refX", 9)
                .set("refY", 5)
                .set("markerWidth", 9)
                .set("markerHeight", 9)
                .set("orient", "auto")
                .set("markerUnits", "userSpaceOnUse")
                .add(
                    svg::node::element::Path::new()
                        .set("d", "M0,0 L10,5 L0,10 z")
                        .set("fill", "#5a6f68"),
                ),
        ),
    );
    for r in &laid.routes {
        let pts: Vec<String> = r.points.iter().map(|(x, y)| format!("{x:.1},{y:.1}")).collect();
        doc = doc.add(
            Polyline::new()
                .set("points", pts.join(" "))
                .set("fill", "none")
                .set("stroke", "#5a6f68")
                .set("stroke-width", 1.3)
                .set("marker-end", "url(#arrow-h)"),
        );
    }
    for b in &laid.rects {
        let r = &b.rect;
        // Guard: nothing overflows the block rectangle (clipPath).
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
        // Block identifier (line 1, bold).
        group = group.add(
            SvgText::new(b.id.as_str())
                .set("x", r.x + 8.0)
                .set("y", r.y + 18.0)
                .set("font-family", "sans-serif")
                .set("font-size", 12.0)
                .set("font-weight", "bold")
                .set("fill", "#33413c"),
        );
        // Wrapped title: one line per <text x y> with inner padding of
        // 8 px and a 13 px line height — the `svg` crate 0.18 does not expose
        // `<tspan>`: positioning equivalent to `tspan x/dy`, gap noted
        // in the log.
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
        // Line 2: identifier of the remote item + abbreviated relation,
        // displayed in full (the box width is computed for it).
        let sub = c.remote_label();
        // Guard: the text does not overflow the box (clipPath).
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
                label: format!("Block {i}"),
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
    fn grid_cells_cover_the_whole_folio() {
        assert_eq!(cell_at(0.0, 0.0, 10.0, 10.0, 800.0, 600.0), "A1");
        assert_eq!(cell_at(715.0, 515.0, 10.0, 10.0, 800.0, 600.0), "F8");
        assert_eq!(cell_at(790.0, 590.0, 20.0, 20.0, 800.0, 600.0), "F8");
    }

    #[test]
    fn connectors_never_touch_a_block_nor_each_other() {
        // A chain cut in two, with many references on its last block.
        let mut g = graph(7);
        for i in 0..6 {
            let id = format!("C{i:03}");
            g.blocks.push(Block {
                id: id.clone(),
                label: "Electronically assisted emergency braking of the vehicle in any weather".into(),
                kind: "Architecture".into(),
                unit: "9.9".into(),
            });
            for (from, to) in [("B006", id.as_str()), (id.as_str(), "B001")] {
                g.edges.push(DiagramEdge {
                    from: from.into(),
                    to: to.into(),
                    rel: "covers".into(),
                    from_side: None,
                    to_side: None,
                });
            }
        }
        let apart =
            |a: &Rect, b: &Rect| a.x >= b.x + b.w || b.x >= a.x + a.w || a.y >= b.y + b.h || b.y >= a.y + a.h;
        for mut folio in partition(&g, 6).unwrap() {
            let laid = layout_folio(&mut folio).unwrap();
            assert_eq!(laid.conn_boxes.len(), folio.connectors.len());
            for (k, c) in laid.conn_boxes.iter().enumerate() {
                let r = &c.rect;
                assert!(r.x >= 0.0 && r.x + r.w <= laid.width, "{r:?}");
                assert!(r.y >= 0.0 && r.y + r.h <= laid.height, "{r:?}");
                assert!(laid.rects.iter().all(|b| apart(&b.rect, r)), "on a block: {r:?}");
                assert!(
                    laid.conn_boxes[k + 1..].iter().all(|o| apart(&o.rect, r)),
                    "stacked: {r:?}"
                );
            }
            assert!(laid.rects.iter().all(|b| b.rect.y + b.rect.h <= laid.height));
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
        // The B004→B005 chain cuts F1/F2: exit on F1, entry on F2,
        // valid grid cells (letter + digit).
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
        assert!(cell_ok(&out.cell), "invalid exit cell: {}", out.cell);
        assert!(cell_ok(&inp.cell), "invalid entry cell: {}", inp.cell);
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
                assert!(paired, "unpaired reference: F{} → F{}", f.index, c.peer_folio);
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
                    assert!(horiz || vert, "non-orthogonal segment");
                }
            }
            for b in &laid.rects {
                assert!(
                    b.rect.x >= 0.0 && b.rect.y >= 0.0 && b.rect.x + b.rect.w <= laid.width + 0.01,
                    "block {} out of frame",
                    b.id
                );
                // Height fitted to the text: no line can overflow.
                let needed = 40.0 + b.lines.len() as f64 * 13.0;
                assert!(
                    b.rect.h + 0.01 >= needed,
                    "insufficient height for the text of {}",
                    b.id
                );
            }
        }
    }

    #[test]
    fn wrap_text_coupe_par_mots_avec_ellipse() {
        let lines = wrap_text("Electronically assisted emergency braking", 12, 3);
        assert!(lines.len() <= 3);
        for l in &lines {
            assert!(l.chars().count() <= 12, "line too wide: {l}");
        }
        // Long words cut cleanly.
        let hard = wrap_text("AAABBBCCCDDDEEEFFFGGG", 6, 3);
        assert!(hard.iter().all(|l| l.chars().count() <= 6));
        // Overflow: ellipsis on the last line.
        let trimmed = wrap_text("un deux trois quatre cinq six sept", 8, 2);
        assert_eq!(trimmed.len(), 2);
        assert!(trimmed[1].ends_with('…'), "missing ellipsis: {}", trimmed[1]);
        // Short text: a single intact line.
        assert_eq!(wrap_text("Short", 26, 3), vec!["Short"]);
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
        // The exit on F1 displays the twin's cell on F2 (left side
        // of F2: column <= 2); the entry on F2 displays the cell of the
        // exit on F1 (right side of F1: column >= 7).
        for c in &f1.connectors {
            if c.dir == ConnDir::Out {
                assert!(col_of(&c.ref_text()) <= 2, "exit F1: {}", c.ref_text());
            }
        }
        for c in &f2.connectors {
            if c.dir == ConnDir::In {
                assert!(col_of(&c.ref_text()) >= 7, "entry F2: {}", c.ref_text());
            }
        }
        // No overlap between connector boxes (layout rects).
        for f in folios.iter_mut() {
            let laid = layout_folio(f).unwrap();
            for i in 0..laid.conn_boxes.len() {
                for j in i + 1..laid.conn_boxes.len() {
                    let (a, b) = (&laid.conn_boxes[i].rect, &laid.conn_boxes[j].rect);
                    let sep_x = a.x >= b.x + b.w || b.x >= a.x + a.w;
                    let sep_y = a.y >= b.y + b.h || b.y >= a.y + a.h;
                    assert!(sep_x || sep_y, "overlapping references");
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
            assert!(s.starts_with("<?xml") || s.starts_with("<svg"), "invalid SVG");
            assert!(
                s.contains("rect") && s.contains("polyline"),
                "incomplete SVG content"
            );
            if k == 0 {
                first = s;
            } else {
                assert_eq!(first, s, "non-deterministic rendering");
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn etiquettes_renvoi_identifiant_distant_sans_troncature() {
        // Deterministic abbreviations of the usual relations.
        assert_eq!(rel_short("implemented_by"), "impl");
        assert_eq!(rel_short("satisfied_by"), "sat");
        assert_eq!(rel_short("covers"), "cov");
        assert_eq!(rel_short("link"), "link");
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
                    "label without remote ID: {lbl}"
                );
                assert!(!lbl.contains('…'), "truncated label: {lbl}");
            }
        }
        // SVG rendering: every remote identifier appears in full.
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
                "remote ID missing from the SVG: {}",
                c.remote_label()
            );
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn sorties_alignees_sur_le_centre_de_leur_bloc() {
        // Three edges leave F1 from blocks stacked at different
        // heights: the references must spread out (distinct y, centred
        // on their block) instead of stacking at the edge head.
        let mut g = graph(0);
        for i in 1..=7 {
            g.blocks.push(Block {
                id: format!("B{i:03}"),
                label: format!("Block {i}"),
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
                "exit not aligned on its block {}: {cy}",
                c.block_id
            );
            ys.push(cy);
        }
        assert_eq!(ys.len(), 3);
        let mut sorted = ys.clone();
        sorted.sort_by(f64::total_cmp);
        for w in sorted.windows(2) {
            assert!((w[1] - w[0]).abs() > 1.0, "stacked exits: {ys:?}");
        }
    }

    #[test]
    fn arrow_on_every_route() {
        let g = graph(10);
        let mut folios = partition(&g, 4).unwrap();
        let f = &mut folios[0];
        let laid = layout_folio(f).unwrap();
        let dir = std::env::temp_dir().join(format!("tessagraph-layout-arrow-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pth = dir.join("F1.svg");
        render_svg(&laid, f, &pth).unwrap();
        let svg = std::fs::read_to_string(&pth).unwrap();
        assert!(svg.contains("<marker"), "missing marker definition");
        assert!(
            svg.contains("marker-end=\"url(#arrow-h)\""),
            "missing arrowhead on the routes"
        );
    }
}
