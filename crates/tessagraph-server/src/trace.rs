// SPIKE-53: petgraph traceability — cycles (strongly connected
// components), orphans (no incoming link) and impact analysis (upstream
// transitive closure = who depends on X, downstream = what X covers), with
// depths.
//
// MIGRATION-TESSAGRAPH: the graph is now a SHARED STATE
// (`App.trace`) — built once at startup, updated node by node
// on each write (`refresh_item`); reads no longer rebuild
// anything. Never hold a lock across a recursive call: the methods
// operate on the state alone.
use crate::App;
use anyhow::Result;
use petgraph::algo::kosaraju_scc;
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::EdgeRef;
use petgraph::Direction;
use std::collections::HashMap;
use tessagraph_dto::{ImpactDto, ImpactRowDto, TraceAnalysisDto};

/// Shared traceability graph: nodes = item ids, edges
/// labelled by the relation (covers, deviates…).
pub struct TraceState {
    graph: DiGraph<String, String>,
    nodes: HashMap<String, NodeIndex>,
}

impl TraceState {
    /// Initial build from the project's items — once,
    /// at server startup.
    pub fn from_project(project: &tessagraph_core::store::Project) -> Self {
        let mut st = TraceState {
            graph: DiGraph::new(),
            nodes: HashMap::new(),
        };
        for id in project.items.keys() {
            st.nodes.insert(id.clone(), st.graph.add_node(id.clone()));
        }
        for item in project.items.values() {
            st.attach_links(item);
        }
        st
    }

    fn attach_links(&mut self, item: &tessagraph_core::model::WorkItem) {
        let Some(&from) = self.nodes.get(&item.id) else {
            return;
        };
        self.graph[from] = item.id.clone();
        // Fold away the node's existing edges then re-lay the ones from
        // the item's current state — incremental, without invalidating other
        // nodes (node ids stay stable).
        // Removing an edge moves the last one into its place: from the highest
        // index down, the ones still to remove never move.
        let mut existing: Vec<_> = self.graph.edges(from).map(|e| e.id()).collect();
        existing.sort_unstable_by(|a, b| b.cmp(a));
        for e in existing {
            self.graph.remove_edge(e);
        }
        for l in &item.links {
            if let Some(&to) = self.nodes.get(&l.to) {
                self.graph.add_edge(from, to, l.rel.clone());
            }
        }
    }

    /// Incremental update after a write: the node is created if new,
    /// its edges re-laid from the item's current state.
    pub fn refresh_item(&mut self, item: &tessagraph_core::model::WorkItem) {
        if !self.nodes.contains_key(&item.id) {
            let n = self.graph.add_node(item.id.clone());
            self.nodes.insert(item.id.clone(), n);
        }
        self.attach_links(item);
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
                let mut ids: Vec<String> = comp.iter().map(|n| g[*n].clone()).collect();
                ids.sort();
                cycles.push(ids);
            }
        }
        cycles.sort();
        let orphans: Vec<String> = g
            .node_indices()
            .filter(|n| g.neighbors_directed(*n, Direction::Incoming).count() == 0)
            .map(|n| g[n].clone())
            .collect();
        TraceAnalysisDto {
            nodes: g.node_count(),
            edges: g.edge_count(),
            cycles,
            orphans,
        }
    }
}

pub fn analysis(app: &App) -> Result<String> {
    crate::cached_project(app)?;
    let st = app.trace.lock().unwrap_or_else(|e| e.into_inner());
    Ok(serde_json::to_string(&st.analysis_dto())?)
}

pub fn impact(app: &App, raw_query: &str) -> Result<String> {
    let mut id = String::new();
    for pair in raw_query.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if k == "id" {
            id = crate::urldecode(v);
        }
    }
    if id.is_empty() {
        anyhow::bail!("missing `id` parameter");
    }
    crate::cached_project(app)?;
    let st = app.trace.lock().unwrap_or_else(|e| e.into_inner());
    let g = &st.graph;
    let start = st
        .nodes
        .get(&id)
        .copied()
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
                for m in g.neighbors_directed(n, dir) {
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
            .map(|(n, d)| (g[*n].clone(), *d))
            .collect();
        rows.sort();
        rows.into_iter()
            .map(|(nid, d)| ImpactRowDto { id: nid, depth: d })
            .collect()
    };
    let down = depths(Direction::Outgoing); // what X covers (dependencies)
    let up = depths(Direction::Incoming); // what depends on X (impact)
    let dto = ImpactDto { id, up, down };
    Ok(serde_json::to_string(&dto)?)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use tessagraph_core::model::WorkItem;

    fn graph_of(pairs: &[(&str, &str)]) -> DiGraph<String, String> {
        let mut g: DiGraph<String, String> = DiGraph::new();
        let a = g.add_node(String::from("A"));
        let b = g.add_node(String::from("B"));
        let c = g.add_node(String::from("C"));
        let d = g.add_node(String::from("D"));
        for (from, to) in pairs {
            let map = [("A", a), ("B", b), ("C", c), ("D", d)];
            let f = map.iter().find(|(k, _)| *k == *from).unwrap().1;
            let t = map.iter().find(|(k, _)| *k == *to).unwrap().1;
            g.add_edge(f, t, String::from("covers"));
        }
        g
    }

    #[test]
    fn a_removed_link_leaves_the_graph_whatever_its_edge_index() {
        let mk = |id: &str, to: &[&str]| WorkItem {
            id: id.into(),
            links: to
                .iter()
                .map(|t| tessagraph_core::model::Link {
                    rel: "covers".into(),
                    to: t.to_string(),
                })
                .collect(),
            ..WorkItem::new("base", tessagraph_core::model::Kind::requirement(), "base")
        };
        let mut st = TraceState {
            graph: DiGraph::new(),
            nodes: HashMap::new(),
        };
        for id in ["C", "A", "B"] {
            st.refresh_item(&mk(id, &[]));
        }
        st.refresh_item(&mk("A", &["C"]));
        st.refresh_item(&mk("B", &["A", "C"]));
        st.refresh_item(&mk("A", &[]));
        st.refresh_item(&mk("B", &[]));
        assert_eq!(st.graph.edge_count(), 0);
    }

    #[test]
    fn cycle_dectecte() {
        let g = graph_of(&[("A", "B"), ("B", "C"), ("C", "A")]);
        let mut cyc: Vec<Vec<String>> = Vec::new();
        for comp in kosaraju_scc(&g) {
            if comp.len() > 1 {
                let mut ids: Vec<String> = comp.iter().map(|n| g[*n].clone()).collect();
                ids.sort();
                cyc.push(ids);
            }
        }
        cyc.sort();
        let expected = vec![vec![String::from("A"), String::from("B"), String::from("C")]];
        assert_eq!(cyc, expected);
    }

    #[test]
    fn impact_amont_trouve_d() {
        let mut st = TraceState {
            graph: DiGraph::new(),
            nodes: HashMap::new(),
        };
        for id in ["A", "D"] {
            let n = st.graph.add_node(id.to_string());
            st.nodes.insert(id.to_string(), n);
        }
        let item = WorkItem {
            id: "A".into(),
            links: vec![],
            ..WorkItem::new("base", tessagraph_core::model::Kind::requirement(), "base")
        };
        st.refresh_item(&item);
        let a = st.nodes["A"];
        let mut up: Vec<String> = Vec::new();
        for n in st.graph.neighbors_directed(a, Direction::Incoming) {
            up.push(st.graph[n].clone());
        }
        // A has no links: empty — the historical test was about the
        // manual construction, kept via the D -> A edge below.
        let d_item = WorkItem {
            id: "D".into(),
            links: vec![tessagraph_core::model::Link {
                rel: "covers".into(),
                to: "A".into(),
            }],
            ..WorkItem::new("base", tessagraph_core::model::Kind::requirement(), "base")
        };
        st.refresh_item(&d_item);
        up.clear();
        for n in st.graph.neighbors_directed(a, Direction::Incoming) {
            up.push(st.graph[n].clone());
        }
        assert!(up.contains(&String::from("D")), "D must be upstream of A");
    }

    #[test]
    fn refresh_item_repose_les_aretes() {
        let mut st = TraceState {
            graph: DiGraph::new(),
            nodes: HashMap::new(),
        };
        for id in ["A", "B", "C"] {
            let n = st.graph.add_node(id.to_string());
            st.nodes.insert(id.to_string(), n);
        }
        let mk = |to: &str| WorkItem {
            id: "A".into(),
            links: vec![tessagraph_core::model::Link {
                rel: "covers".into(),
                to: to.to_string(),
            }],
            ..WorkItem::new("base", tessagraph_core::model::Kind::requirement(), "base")
        };
        st.refresh_item(&mk("B"));
        assert_eq!(st.graph.edge_count(), 1);
        // Item A no longer covers B but C: a single edge remains.
        st.refresh_item(&mk("C"));
        assert_eq!(st.graph.edge_count(), 1);
        let a = st.nodes["A"];
        let targets: Vec<String> = st
            .graph
            .neighbors_directed(a, Direction::Outgoing)
            .map(|n| st.graph[n].clone())
            .collect();
        assert_eq!(targets, vec![String::from("C")]);
    }
}
