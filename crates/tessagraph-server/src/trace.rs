// SPIKE-53: petgraph traceability — cycles (strongly connected
// components), orphans (no incoming link) and impact analysis (upstream
// transitive closure = who depends on X, downstream = what X covers), with
// depths.
//
// The graph is a shared state (`App.trace`), built at startup and updated node
// by node afterwards. It has a node for each item, and one for each identifier
// that a link names without an item behind it: an item that appears or leaves
// changes its own node, and no other link moves.
use crate::App;
use anyhow::Result;
use petgraph::algo::kosaraju_scc;
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::EdgeRef;
use petgraph::Direction;
use std::collections::HashMap;
use std::sync::Arc;
use tessagraph_core::model::WorkItem;
use tessagraph_dto::{ImpactDto, ImpactRowDto, TraceAnalysisDto, TraceCountsDto};

struct Node {
    id: String,
    /// False for an identifier that is only named by a link.
    present: bool,
}

/// Shared traceability graph: nodes = item ids, edges
/// labelled by the relation (covers, deviates…).
#[derive(Default)]
pub struct TraceState {
    graph: DiGraph<Node, String>,
    nodes: HashMap<String, NodeIndex>,
    /// Moves with the items and their links, not with their texts.
    version: u64,
}

impl TraceState {
    /// Initial build from the project's items — once,
    /// at server startup.
    pub fn from_project(project: &tessagraph_core::store::Project) -> Self {
        let mut st = TraceState::default();
        for item in project.items.values() {
            st.refresh_item(item);
        }
        st
    }

    fn node(&mut self, id: &str) -> NodeIndex {
        if let Some(&n) = self.nodes.get(id) {
            return n;
        }
        let n = self.graph.add_node(Node {
            id: id.to_string(),
            present: false,
        });
        self.nodes.insert(id.to_string(), n);
        n
    }

    fn present(&self, n: NodeIndex) -> bool {
        self.graph.node_weight(n).is_some_and(|node| node.present)
    }

    fn set_present(&mut self, n: NodeIndex, present: bool) {
        if let Some(node) = self.graph.node_weight_mut(n) {
            node.present = present;
        }
    }

    fn id(&self, n: NodeIndex) -> String {
        self.graph
            .node_weight(n)
            .map(|node| node.id.clone())
            .unwrap_or_default()
    }

    /// The links that start from a node, sorted.
    fn links_from(&self, n: NodeIndex) -> Vec<(&str, &str)> {
        let mut links: Vec<_> = self
            .graph
            .edges(n)
            .filter_map(|e| {
                Some((
                    e.weight().as_str(),
                    self.graph.node_weight(e.target())?.id.as_str(),
                ))
            })
            .collect();
        links.sort_unstable();
        links
    }

    fn detach_links(&mut self, from: NodeIndex) {
        // Removing an edge moves the last one into its place: from the highest
        // index down, the ones still to remove never move.
        let mut existing: Vec<_> = self.graph.edges(from).map(|e| e.id()).collect();
        existing.sort_unstable_by(|a, b| b.cmp(a));
        for e in existing {
            self.graph.remove_edge(e);
        }
    }

    /// Incremental update after a write: the node is created if new,
    /// its edges re-laid from the item's current state.
    pub fn refresh_item(&mut self, item: &WorkItem) {
        let from = self.node(&item.id);
        let mut links: Vec<_> = item
            .links
            .iter()
            .map(|l| (l.rel.as_str(), l.to.as_str()))
            .collect();
        links.sort_unstable();
        if self.present(from) && self.links_from(from) == links {
            return;
        }
        self.version += 1;
        self.set_present(from, true);
        self.detach_links(from);
        for l in &item.links {
            let to = self.node(&l.to);
            self.graph.add_edge(from, to, l.rel.clone());
        }
    }

    /// The item is gone; the links that name it stay with their owners.
    pub fn remove_item(&mut self, id: &str) {
        if let Some(&n) = self.nodes.get(id) {
            self.version += 1;
            self.set_present(n, false);
            self.detach_links(n);
        }
    }

    fn analysis_dto(&self) -> TraceAnalysisDto {
        let g = &self.graph;
        let mut cycles: Vec<Vec<String>> = Vec::new();
        for comp in kosaraju_scc(g) {
            let is_loop = comp.len() > 1
                || match comp.first() {
                    Some(n) => g.edges(*n).any(|e| e.target() == *n && e.source() == *n),
                    None => false,
                };
            if is_loop {
                let mut ids: Vec<String> = comp.iter().map(|n| self.id(*n)).collect();
                ids.sort();
                cycles.push(ids);
            }
        }
        cycles.sort();
        let present = || g.node_indices().filter(|n| self.present(*n));
        let orphans: Vec<String> = present()
            .filter(|n| g.neighbors_directed(*n, Direction::Incoming).next().is_none())
            .map(|n| self.id(n))
            .collect();
        TraceAnalysisDto {
            nodes: present().count(),
            edges: g.edge_references().filter(|e| self.present(e.target())).count(),
            cycles,
            orphans,
        }
    }
}

/// Last analysis, with the version of the graph it describes.
pub type Analysis = Option<(u64, Arc<TraceAnalysisDto>)>;

/// `counts=1` asks for the number of cycles and orphans, without their list: at
/// a million items that list weighs more than ten megabytes.
pub fn analysis(app: &App, raw_query: &str) -> Result<String> {
    crate::cached_project(app)?;
    // Held while it is computed: those who ask meanwhile wait for one result.
    let mut last = app.analysis.lock().unwrap_or_else(|e| e.into_inner());
    let st = app.trace.read().unwrap_or_else(|e| e.into_inner());
    let dto = match &*last {
        Some((version, dto)) if *version == st.version => dto.clone(),
        _ => Arc::new(st.analysis_dto()),
    };
    *last = Some((st.version, dto.clone()));
    drop(st);
    drop(last);
    if crate::param(raw_query, "counts").as_deref() == Some("1") {
        return Ok(serde_json::to_string(&TraceCountsDto {
            nodes: dto.nodes,
            edges: dto.edges,
            cycles: dto.cycles.len(),
            orphans: dto.orphans.len(),
        })?);
    }
    Ok(serde_json::to_string(&*dto)?)
}

pub fn impact(app: &App, raw_query: &str) -> Result<String> {
    let id = crate::param(raw_query, "id").unwrap_or_default();
    if id.is_empty() {
        anyhow::bail!("missing `id` parameter");
    }
    crate::cached_project(app)?;
    let st = app.trace.read().unwrap_or_else(|e| e.into_inner());
    let g = &st.graph;
    let start = st
        .nodes
        .get(&id)
        .copied()
        .filter(|n| st.present(*n))
        .ok_or_else(|| anyhow::anyhow!("item `{id}` not found"))?;
    let depths = |dir: Direction| -> Vec<ImpactRowDto> {
        // Level-by-level BFS via petgraph: manual breadth-first walk.
        let mut dist: HashMap<NodeIndex, usize> = HashMap::new();
        dist.insert(start, 0);
        let mut frontier = vec![start];
        let mut level = 0;
        while !frontier.is_empty() {
            level += 1;
            let mut next = Vec::new();
            for &n in &frontier {
                for m in g.neighbors_directed(n, dir).filter(|m| st.present(*m)) {
                    if let std::collections::hash_map::Entry::Vacant(e) = dist.entry(m) {
                        e.insert(level);
                        next.push(m);
                    }
                }
            }
            frontier = next;
        }
        let mut rows: Vec<(String, usize)> = dist
            .iter()
            .filter(|(n, _)| **n != start)
            .map(|(n, d)| (st.id(*n), *d))
            .collect();
        rows.sort();
        rows.into_iter()
            .map(|(nid, d)| ImpactRowDto { id: nid, depth: d })
            .collect()
    };
    let down = depths(Direction::Outgoing); // what X covers (dependencies)
    let up = depths(Direction::Incoming); // what depends on X (impact)
    drop(st);
    let dto = ImpactDto { id, up, down };
    Ok(serde_json::to_string(&dto)?)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use tessagraph_core::model::{Kind, Link};

    fn item(id: &str, to: &[&str]) -> WorkItem {
        WorkItem {
            links: to
                .iter()
                .map(|t| Link {
                    rel: "covers".into(),
                    to: t.to_string(),
                })
                .collect(),
            ..WorkItem::new(id, Kind::requirement(), id)
        }
    }

    fn state(items: &[(&str, &[&str])]) -> TraceState {
        let mut st = TraceState::default();
        for (id, to) in items {
            st.refresh_item(&item(id, to));
        }
        st
    }

    fn targets(st: &TraceState, id: &str) -> Vec<String> {
        let links = st.links_from(st.nodes[id]);
        links.into_iter().map(|(_, to)| to.to_string()).collect()
    }

    #[test]
    fn a_removed_link_leaves_the_graph_whatever_its_edge_index() {
        let mut st = state(&[("C", &[]), ("A", &["C"]), ("B", &["A", "C"])]);
        st.refresh_item(&item("A", &[]));
        assert_eq!(targets(&st, "B"), ["A", "C"]);
        st.refresh_item(&item("B", &[]));
        assert_eq!(st.graph.edge_count(), 0);
    }

    #[test]
    fn cycles_and_orphans_are_found() {
        let a = state(&[
            ("A", &["B"]),
            ("B", &["C"]),
            ("C", &["A"]),
            ("D", &["D"]),
            ("E", &["A"]),
        ])
        .analysis_dto();
        assert_eq!(a.cycles, [vec!["A", "B", "C"], vec!["D"]]);
        assert_eq!(a.orphans, ["E"]);
        assert_eq!((a.nodes, a.edges), (5, 5));
    }

    #[test]
    fn an_item_that_leaves_and_returns_finds_its_links_again() {
        let mut st = state(&[("A", &["B"]), ("B", &["C"])]);
        // C is named by a link, and is no item.
        let a = st.analysis_dto();
        assert_eq!((a.nodes, a.edges), (2, 1));
        assert_eq!(a.orphans, ["A"]);
        st.remove_item("B");
        let a = st.analysis_dto();
        assert_eq!((a.nodes, a.edges), (1, 0));
        st.refresh_item(&item("B", &[]));
        assert_eq!(st.analysis_dto().edges, 1);
        assert_eq!(targets(&st, "A"), ["B"]);
    }

    #[test]
    fn only_items_and_links_move_the_version() {
        let mut st = state(&[("A", &["B"]), ("B", &[])]);
        let before = st.version;
        let mut same = item("A", &["B"]);
        same.title = "Another title".into();
        st.refresh_item(&same);
        assert_eq!(st.version, before);
        st.refresh_item(&item("A", &[]));
        assert_ne!(st.version, before);
    }
}
