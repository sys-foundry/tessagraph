//! Layout by ELK, through `elk-layout`: the folio is described as JSON, and the
//! same document comes back with coordinates.
//!
//! Blocks, off-page references and groups are nodes. Each link has a port of its
//! own on both blocks, so that two links never share an arrowhead. References
//! stand in the first and last layers, away from the blocks.

use crate::{
    connector_column_width, wrap_text, ConnBox, ConnDir, DiagramEdge, Flow, Folio, Layout, LayoutEngine,
    PlacedBlock, PlacedGroup, PortSide, Rect, Route, BLOCK_H, BLOCK_W, CONN_GAP, CONN_H, GAP_X, GAP_Y,
    MARGIN,
};
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// Room for the label of a group, above its blocks.
const GROUP_HEAD: f64 = 34.0;
const GROUP_PAD: f64 = 16.0;
/// Below this, a change of direction is a rounding of the engine, not a turn.
const STEP: f64 = 2.0;
/// Height of the name of a flow, and width of one of its characters.
const FLOW_H: f64 = 14.0;
const FLOW_CHAR: f64 = 6.0;

pub struct ElkEngine;

impl LayoutEngine for ElkEngine {
    fn layout(&self, folio: &mut Folio) -> Result<Layout> {
        if folio.blocks.is_empty() {
            bail!("folio {} without blocks", folio.index);
        }
        let links = links_of(folio);
        let laid = elk_layout::layout_value(describe(folio, &links), "{}")
            .map_err(|e| anyhow::anyhow!("folio {} cannot be laid out: {e:?}", folio.index))?;
        read(folio, &links, &laid)
    }
}

/// Names of the nodes: numbered, because an object id could hold anything.
fn block_node(k: usize) -> String {
    format!("b{k}")
}
fn connector_node(k: usize) -> String {
    format!("c{k}")
}

/// A line to draw: between two blocks, or between a block and a reference.
struct Line {
    from: (String, PortSide),
    to: (String, PortSide),
    rel: String,
    flow: String,
}

fn links_of(folio: &Folio) -> Vec<Line> {
    let nodes: HashMap<&str, String> = folio
        .blocks
        .iter()
        .enumerate()
        .map(|(k, b)| (b.id.as_str(), block_node(k)))
        .collect();
    let between = |e: &DiagramEdge| {
        let (from, to) = (nodes.get(e.from.as_str())?, nodes.get(e.to.as_str())?);
        (from != to).then(|| Line {
            from: (from.clone(), e.from_side.unwrap_or(PortSide::East)),
            to: (to.clone(), e.to_side.unwrap_or(PortSide::West)),
            rel: e.rel.clone(),
            flow: e.flow.clone(),
        })
    };
    let references = folio.connectors.iter().enumerate().filter_map(|(k, c)| {
        let block = (nodes.get(c.block_id.as_str())?.clone(), c.dir.side());
        let reference = (connector_node(k), c.dir.side().opposite());
        let (from, to) = match c.dir {
            ConnDir::Out => (block, reference),
            ConnDir::In => (reference, block),
        };
        Some(Line {
            from,
            to,
            rel: c.rel.clone(),
            flow: String::new(),
        })
    });
    folio.edges.iter().filter_map(between).chain(references).collect()
}

/// Groups of the folio, in the order of their first block.
fn group_names(folio: &Folio) -> Vec<&str> {
    let mut names: Vec<&str> = Vec::new();
    for group in folio.blocks.iter().filter_map(|b| b.group.as_deref()) {
        if !names.contains(&group) {
            names.push(group);
        }
    }
    names
}

fn title_lines(label: &str) -> Vec<String> {
    wrap_text(label, 26, 3)
}

fn describe(folio: &Folio, links: &[Line]) -> Value {
    // One port for each end of each link, on the side it leaves or reaches.
    let mut ports: HashMap<&str, Vec<Value>> = HashMap::new();
    let mut edges = Vec::new();
    for (k, link) in links.iter().enumerate() {
        for (end, (node, side)) in [("s", &link.from), ("t", &link.to)] {
            ports.entry(node).or_default().push(json!({
                "id": format!("{end}{k}"), "width": 0, "height": 0,
                "layoutOptions": { "elk.port.side": side.elk() },
            }));
        }
        let labels = match link.flow.trim() {
            "" => json!([]),
            flow => json!([{
                "text": flow,
                "width": flow.chars().count() as f64 * FLOW_CHAR + 6.0,
                "height": FLOW_H,
            }]),
        };
        edges.push(json!({
            "id": format!("e{k}"), "sources": [format!("s{k}")], "targets": [format!("t{k}")],
            "labels": labels,
        }));
    }
    let mut node = |id: String, w: f64, h: f64, layer: &str| {
        json!({
            "ports": ports.remove(id.as_str()).unwrap_or_default(),
            "id": id, "width": w, "height": h,
            "layoutOptions": {
                "elk.portConstraints": "FIXED_SIDE",
                "elk.layered.layering.layerConstraint": layer,
            },
        })
    };

    // A group stands where its first block is in the folio.
    let names = group_names(folio);
    let mut children: Vec<Value> = Vec::new();
    let mut groups: Vec<Vec<Value>> = vec![Vec::new(); names.len()];
    let mut places = Vec::new();
    for (k, b) in folio.blocks.iter().enumerate() {
        // The height is fitted to the text first: no title leaves its block.
        let height = BLOCK_H.max(40.0 + title_lines(&b.label).len() as f64 * 13.0);
        let block = node(block_node(k), BLOCK_W, height, "NONE");
        let group = b
            .group
            .as_deref()
            .and_then(|g| names.iter().position(|n| *n == g));
        match group {
            Some(g) => {
                if groups[g].is_empty() {
                    places.push((children.len(), g));
                    children.push(Value::Null);
                }
                groups[g].push(block);
            }
            None => children.push(block),
        }
    }
    for (place, g) in places {
        children[place] = json!({
            "id": format!("g{g}"), "children": std::mem::take(&mut groups[g]),
            "layoutOptions": {
                "elk.padding": format!(
                    "[top={GROUP_HEAD},left={GROUP_PAD},bottom={GROUP_PAD},right={GROUP_PAD}]"
                ),
            },
        });
    }
    for (k, c) in folio.connectors.iter().enumerate() {
        // All the references of a side have the same width: one straight column.
        let width = connector_column_width(folio, c.dir);
        let layer = match c.dir {
            ConnDir::In => "FIRST_SEPARATE",
            ConnDir::Out => "LAST_SEPARATE",
        };
        children.push(node(connector_node(k), width, CONN_H, layer));
    }
    json!({
        "id": "root", "children": children, "edges": edges,
        "layoutOptions": {
            "elk.algorithm": "layered",
            "elk.direction": "RIGHT",
            "elk.edgeRouting": "ORTHOGONAL",
            "elk.hierarchyHandling": "INCLUDE_CHILDREN",
            "elk.json.shapeCoords": "ROOT",
            "elk.json.edgeCoords": "ROOT",
            "elk.padding": format!("[top={MARGIN},left={MARGIN},bottom={MARGIN},right={MARGIN}]"),
            // One picture, even when some blocks have no link.
            "elk.separateConnectedComponents": "false",
            "elk.spacing.nodeNode": GAP_Y.to_string(),
            "elk.spacing.edgeNode": CONN_GAP.to_string(),
            "elk.layered.spacing.nodeNodeBetweenLayers": GAP_X.to_string(),
            // The order of the folio decides, so that a new block does not
            // shuffle the others.
            "elk.layered.considerModelOrder.strategy": "NODES_AND_EDGES",
            "elk.layered.crossingMinimization.forceNodeModelOrder": "true",
            "elk.layered.nodePlacement.strategy": "NETWORK_SIMPLEX",
            "elk.layered.nodePlacement.favorStraightEdges": "true",
        },
    })
}

fn number(value: &Value, key: &str) -> Result<f64> {
    value[key]
        .as_f64()
        .with_context(|| format!("`{key}` missing from the layout"))
}

fn rect(value: &Value) -> Result<Rect> {
    Ok(Rect {
        x: number(value, "x")?,
        y: number(value, "y")?,
        w: number(value, "width")?,
        h: number(value, "height")?,
    })
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn read(folio: &mut Folio, links: &[Line], laid: &Value) -> Result<Layout> {
    let mut nodes: HashMap<&str, Rect> = HashMap::new();
    let names = group_names(folio);
    let mut groups = Vec::new();
    for child in list(&laid["children"]) {
        let id = child["id"].as_str().unwrap_or_default();
        let group = id.strip_prefix('g').and_then(|g| g.parse::<usize>().ok());
        if let Some(label) = group.and_then(|g| names.get(g)) {
            groups.push(PlacedGroup {
                label: (*label).to_string(),
                rect: rect(child)?,
            });
        }
        for node in std::iter::once(child).chain(list(&child["children"])) {
            nodes.insert(node["id"].as_str().unwrap_or_default(), rect(node)?);
        }
    }
    let place = |id: String| {
        nodes
            .get(id.as_str())
            .copied()
            .context("a block is missing from the layout")
    };
    let rects = folio
        .blocks
        .iter()
        .enumerate()
        .map(|(k, b)| {
            Ok(PlacedBlock {
                id: b.id.clone(),
                lines: title_lines(&b.label),
                rect: place(block_node(k))?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let conn_boxes = (0..folio.connectors.len())
        .map(|k| {
            Ok(ConnBox {
                rect: place(connector_node(k))?,
            })
        })
        .collect::<Result<Vec<_>>>()?;

    let mut routes = Vec::new();
    let mut seen = HashSet::new();
    for edge in all_edges(laid) {
        let id = edge["id"].as_str().unwrap_or_default();
        let Some(k) = id.strip_prefix('e').and_then(|k| k.parse::<usize>().ok()) else {
            continue;
        };
        let Some(link) = links.get(k).filter(|_| seen.insert(k)) else {
            continue;
        };
        let mut points = Vec::new();
        for section in list(&edge["sections"]) {
            let ends = [&section["startPoint"], &section["endPoint"]];
            let [start, end] = ends;
            for p in std::iter::once(start)
                .chain(list(&section["bendPoints"]))
                .chain(std::iter::once(end))
            {
                points.push((number(p, "x")?, number(p, "y")?));
            }
        }
        let points = straighten(points);
        let flow = match list(&edge["labels"]).first() {
            Some(label) => Some(Flow {
                name: link.flow.trim().to_string(),
                rect: rect(label)?,
            }),
            None => None,
        };
        routes.push((
            k,
            Route {
                points,
                label: link.rel.clone(),
                flow,
            },
        ));
    }
    ensure!(
        routes.len() == links.len(),
        "{} links drawn out of {}",
        routes.len(),
        links.len()
    );
    routes.sort_by_key(|(k, _)| *k);

    let (width, height) = (number(laid, "width")?, number(laid, "height")?);
    for (c, placed) in folio.connectors.iter_mut().zip(&conn_boxes) {
        let r = placed.rect;
        c.cell = crate::cell_at(r.x, r.y, r.w, r.h, width, height);
    }
    Ok(Layout {
        width,
        height,
        rects,
        groups,
        routes: routes.into_iter().map(|(_, route)| route).collect(),
        conn_boxes,
    })
}

/// Removes the slants and tiny steps left by rounding where a link crosses the
/// frame of a group, then the points that no longer turn.
fn straighten(points: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    let mut xs: Vec<f64> = points.iter().map(|p| p.0).collect();
    let mut ys: Vec<f64> = points.iter().map(|p| p.1).collect();
    level(&mut xs);
    level(&mut ys);
    let mut kept: Vec<(f64, f64)> = Vec::with_capacity(points.len());
    for p in xs.into_iter().zip(ys) {
        if kept.last() == Some(&p) {
            continue;
        }
        if let [.., a, b] = kept[..] {
            if (a.0 == b.0 && b.0 == p.0) || (a.1 == b.1 && b.1 == p.1) {
                kept.pop();
            }
        }
        kept.push(p);
    }
    kept
}

/// Gives one value to neighbours that differ by less than a step. The value of
/// an end wins: a link must still touch its block.
fn level(values: &mut [f64]) {
    let mut start = 0;
    while start < values.len() {
        let first = values[start];
        let run = values[start..]
            .iter()
            .take_while(|v| (**v - first).abs() <= STEP)
            .count();
        let end = start + run;
        let value = if end == values.len() {
            values[end - 1]
        } else {
            first
        };
        values[start..end].fill(value);
        start = end;
    }
}

/// The engine may hand an edge back inside the group that holds it.
fn all_edges(laid: &Value) -> impl Iterator<Item = &Value> {
    list(&laid["edges"])
        .iter()
        .chain(list(&laid["children"]).iter().flat_map(|c| list(&c["edges"])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{layout_folio, Block, Connector};

    fn block(k: usize) -> Block {
        Block {
            id: format!("B{k:04}"),
            label: format!("Block {k}"),
            kind: "system".to_string(),
            unit: "1".to_string(),
            group: None,
        }
    }

    fn link(from: usize, to: usize) -> DiagramEdge {
        DiagramEdge {
            from: format!("B{from:04}"),
            to: format!("B{to:04}"),
            rel: "supplies".to_string(),
            flow: String::new(),
            from_side: None,
            to_side: None,
        }
    }

    /// Each block is linked to one or two earlier ones.
    fn folio(n: usize) -> Folio {
        let mut edges: Vec<DiagramEdge> = (1..n).map(|k| link((k - 1) / 3, k)).collect();
        edges.extend((7..n).step_by(4).map(|k| link(k - 6, k)));
        Folio {
            index: 1,
            blocks: (0..n).map(block).collect(),
            edges,
            connectors: Vec::new(),
        }
    }

    fn reference(dir: ConnDir, k: usize) -> Connector {
        Connector {
            dir,
            peer_folio: 2,
            cell: String::new(),
            peer_cell: None,
            block_id: format!("B{k:04}"),
            remote_id: "B0099".to_string(),
            rel: "supplies".to_string(),
        }
    }

    fn overlap(a: &Rect, b: &Rect) -> bool {
        a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
    }

    /// Pairs of blocks of one column that swapped places between two drawings.
    fn inversions(before: &Layout, after: &Layout) -> usize {
        let now: HashMap<&str, Rect> = after.rects.iter().map(|b| (b.id.as_str(), b.rect)).collect();
        let mut count = 0;
        for (k, a) in before.rects.iter().enumerate() {
            for b in &before.rects[k + 1..] {
                let (Some(na), Some(nb)) = (now.get(a.id.as_str()), now.get(b.id.as_str())) else {
                    continue;
                };
                let same_column = (a.rect.x - b.rect.x).abs() < 1.0 && (na.x - nb.x).abs() < 1.0;
                if same_column && (a.rect.y < b.rect.y) != (na.y < nb.y) {
                    count += 1;
                }
            }
        }
        count
    }

    #[test]
    fn blocks_never_overlap() {
        for n in [12, 30, 200] {
            let laid = layout_folio(&mut folio(n)).unwrap();
            assert_eq!(laid.rects.len(), n);
            for (k, a) in laid.rects.iter().enumerate() {
                for b in &laid.rects[k + 1..] {
                    assert!(!overlap(&a.rect, &b.rect), "{} covers {}", a.id, b.id);
                }
            }
        }
    }

    #[test]
    fn links_avoid_the_blocks_and_turn_at_right_angles() {
        let laid = layout_folio(&mut folio(30)).unwrap();
        for route in &laid.routes {
            for w in route.points.windows(2) {
                let ((x0, y0), (x1, y1)) = (w[0], w[1]);
                assert!((x0 - x1).abs() < 0.01 || (y0 - y1).abs() < 0.01, "slanted link");
                for b in &laid.rects {
                    let r = b.rect;
                    let crosses = x0.min(x1) < r.x + r.w - 0.5
                        && x0.max(x1) > r.x + 0.5
                        && y0.min(y1) < r.y + r.h - 0.5
                        && y0.max(y1) > r.y + 0.5;
                    assert!(!crosses, "a link runs behind {}", b.id);
                }
            }
        }
    }

    #[test]
    fn same_folio_gives_same_layout() {
        let drawing = |_| format!("{:?}", layout_folio(&mut folio(30)).unwrap());
        assert_eq!(drawing(0), drawing(1));
    }

    #[test]
    fn a_loop_of_links_is_drawn() {
        let mut f = folio(3);
        f.edges = vec![link(0, 1), link(1, 2), link(2, 0), link(0, 1)];
        assert_eq!(layout_folio(&mut f).unwrap().routes.len(), 4);
    }

    #[test]
    fn a_link_to_itself_or_to_a_missing_block_is_left_out() {
        let mut f = folio(3);
        f.edges = vec![link(0, 1), link(1, 1), link(1, 99)];
        assert_eq!(layout_folio(&mut f).unwrap().routes.len(), 1);
    }

    #[test]
    fn a_long_title_stays_in_its_block() {
        let mut f = folio(3);
        f.blocks[1].label = "Emergency shutdown of the high pressure feed water pump of unit two".to_string();
        let laid = layout_folio(&mut f).unwrap();
        let b = &laid.rects[1];
        assert_eq!(b.lines.len(), 3);
        assert!(b.rect.h >= 40.0 + 3.0 * 13.0);
    }

    #[test]
    fn a_group_surrounds_its_blocks_and_only_them() {
        let mut f = folio(12);
        for k in [1, 4, 5] {
            f.blocks[k].group = Some("Station B".to_string());
        }
        for k in [2, 7] {
            f.blocks[k].group = Some("Station A".to_string());
        }
        let laid = layout_folio(&mut f).unwrap();
        assert_eq!(laid.groups.len(), 2);
        for g in &laid.groups {
            for (b, placed) in f.blocks.iter().zip(&laid.rects) {
                let r = placed.rect;
                if b.group.as_deref() == Some(g.label.as_str()) {
                    let inside = r.x >= g.rect.x
                        && r.y >= g.rect.y + GROUP_HEAD - 0.01
                        && r.x + r.w <= g.rect.x + g.rect.w
                        && r.y + r.h <= g.rect.y + g.rect.h;
                    assert!(inside, "{} leaves {}", b.id, g.label);
                } else {
                    assert!(!overlap(&r, &g.rect), "{} stands in {}", b.id, g.label);
                }
            }
        }
        for route in &laid.routes {
            for w in route.points.windows(2) {
                let (dx, dy) = ((w[0].0 - w[1].0).abs(), (w[0].1 - w[1].1).abs());
                let straight = (dx == 0.0 && dy > STEP) || (dy == 0.0 && dx > STEP);
                assert!(straight, "slanted link or tiny step: {:?}", route.points);
            }
        }
        // Links that cross a frame still start and end on their blocks.
        for (e, route) in f.edges.iter().zip(&laid.routes) {
            let at = |id: &str| laid.rects.iter().find(|b| b.id == id).unwrap().rect;
            let (from, to) = (at(&e.from), at(&e.to));
            let (start, end) = (route.points[0], route.points[route.points.len() - 1]);
            assert!((start.0 - from.x - from.w).abs() < 0.01, "{} → {}", e.from, e.to);
            assert!(start.1 >= from.y && start.1 <= from.y + from.h);
            assert!((end.0 - to.x).abs() < 0.01, "{} → {}", e.from, e.to);
            assert!(end.1 >= to.y && end.1 <= to.y + to.h);
        }
    }

    #[test]
    fn the_name_of_a_flow_is_beside_the_blocks() {
        let mut f = folio(6);
        f.edges[2].flow = "Start order".to_string();
        let laid = layout_folio(&mut f).unwrap();
        let flows: Vec<&Flow> = laid.routes.iter().filter_map(|r| r.flow.as_ref()).collect();
        assert_eq!(flows.len(), 1);
        assert_eq!(flows[0].name, "Start order");
        assert!(laid.rects.iter().all(|b| !overlap(&b.rect, &flows[0].rect)));
    }

    #[test]
    fn connectors_stay_in_the_side_columns() {
        let mut f = folio(12);
        for (dir, k) in [
            (ConnDir::In, 0),
            (ConnDir::In, 9),
            (ConnDir::Out, 0),
            (ConnDir::Out, 11),
            (ConnDir::Out, 11),
        ] {
            f.connectors.push(reference(dir, k));
        }
        let laid = layout_folio(&mut f).unwrap();
        let left = laid.rects.iter().map(|b| b.rect.x).fold(f64::MAX, f64::min);
        let right = laid.rects.iter().map(|b| b.rect.x + b.rect.w).fold(0.0, f64::max);
        for (c, placed) in f.connectors.iter().zip(&laid.conn_boxes) {
            match c.dir {
                ConnDir::In => assert!(placed.rect.x + placed.rect.w < left),
                ConnDir::Out => assert!(placed.rect.x > right),
            }
        }
    }

    #[test]
    fn adding_a_block_keeps_the_others_in_order() {
        let before = layout_folio(&mut folio(12)).unwrap();
        for parent in 0..12 {
            let mut f = folio(12);
            f.blocks.push(block(12));
            f.edges.push(link(parent, 12));
            let after = layout_folio(&mut f).unwrap();
            assert_eq!(inversions(&before, &after), 0, "new block under {parent}");
        }
    }

    /// Any graph is drawn: no input makes the engine stop the program.
    #[test]
    fn unusual_folios_are_drawn() {
        // A simple generator, always the same: no dependency, no surprise.
        let mut seed = 7_u32;
        let mut pick = |n: usize| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 16) as usize % n
        };
        let sides = [
            None,
            Some(PortSide::West),
            Some(PortSide::East),
            Some(PortSide::North),
            Some(PortSide::South),
        ];
        for round in 0..150 {
            let n = 1 + pick(20);
            let mut f = folio(n);
            for _ in 0..pick(25) {
                let mut e = link(pick(n), pick(n));
                e.from_side = sides[pick(5)];
                e.to_side = sides[pick(5)];
                e.flow = ["", "Flow", "A rather long name for a flow"][pick(3)].to_string();
                f.edges.push(e);
            }
            for b in &mut f.blocks {
                b.group = [None, None, Some("A"), Some("B")][pick(4)].map(str::to_string);
            }
            for _ in 0..pick(6) {
                f.connectors
                    .push(reference([ConnDir::In, ConnDir::Out][pick(2)], pick(n)));
            }
            let laid = layout_folio(&mut f).unwrap_or_else(|e| panic!("round {round}: {e:#}"));
            for (k, a) in laid.rects.iter().enumerate() {
                for b in &laid.rects[k + 1..] {
                    assert!(
                        !overlap(&a.rect, &b.rect),
                        "round {round}: {} covers {}",
                        a.id,
                        b.id
                    );
                }
            }
        }
    }

    #[test]
    fn a_long_chain_is_drawn() {
        let mut f = folio(1000);
        f.edges = (1..1000).map(|k| link(k - 1, k)).collect();
        assert_eq!(layout_folio(&mut f).unwrap().routes.len(), 999);
    }

    /// `cargo test --release -p tessagraph-layout -- --ignored --nocapture`
    #[test]
    #[ignore = "measure, meaningful in release only"]
    fn time_for_a_thousand_blocks() {
        for n in [12, 30, 200, 1000] {
            let start = std::time::Instant::now();
            layout_folio(&mut folio(n)).unwrap();
            println!("{n} blocks: {:?}", start.elapsed());
        }
    }
}
