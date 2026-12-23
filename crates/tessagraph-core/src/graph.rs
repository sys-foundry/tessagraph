//! Traceability graph helpers: reverse links and cycle detection.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::store::Project;

/// target id -> [(relation, source id)]
pub fn reverse_index(p: &Project) -> BTreeMap<String, Vec<(String, String)>> {
    let mut index: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for item in p.items.values() {
        for link in &item.links {
            index
                .entry(link.to.clone())
                .or_default()
                .push((link.rel.clone(), item.id.clone()));
        }
    }
    for entries in index.values_mut() {
        entries.sort();
        entries.dedup();
    }
    index
}

/// Simple depth-first cycle search over the edges of the given relations.
pub fn cycles(p: &Project, rels: &[&str]) -> Vec<Vec<String>> {
    let mut adjacency: HashMap<&str, Vec<&str>> = HashMap::new();
    for item in p.items.values() {
        let out: Vec<&str> = item
            .links
            .iter()
            .filter(|l| rels.contains(&l.rel.as_str()))
            .map(|l| l.to.as_str())
            .filter(|target| p.items.contains_key(*target))
            .collect();
        adjacency.insert(item.id.as_str(), out);
    }

    let mut state: HashMap<&str, u8> = HashMap::new(); // 0 unvisited, 1 in stack, 2 done
    let mut stack: Vec<&str> = Vec::new();
    let mut found: Vec<Vec<String>> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    fn walk<'a>(
        node: &'a str,
        adjacency: &HashMap<&'a str, Vec<&'a str>>,
        state: &mut HashMap<&'a str, u8>,
        stack: &mut Vec<&'a str>,
        found: &mut Vec<Vec<String>>,
        seen: &mut HashSet<String>,
    ) {
        state.insert(node, 1);
        stack.push(node);
        if let Some(nexts) = adjacency.get(node) {
            for next in nexts.clone() {
                match state.get(next).copied().unwrap_or(0) {
                    0 => walk(next, adjacency, state, stack, found, seen),
                    1 => {
                        if let Some(pos) = stack.iter().position(|n| *n == next) {
                            // v0.1.2 (ANSSI) : `split_at` au lieu d'une
                            // tranche — `pos` provient de `position`, donc
                            // toujours dans les bornes.
                            let (_, tail) = stack.split_at(pos);
                            let cycle: Vec<String> = tail
                                .iter()
                                .map(|s| s.to_string())
                                .chain(std::iter::once(next.to_string()))
                                .collect();
                            let mut key = cycle.clone();
                            key.sort();
                            if seen.insert(key.join(",")) {
                                found.push(cycle);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        stack.pop();
        state.insert(node, 2);
    }

    let nodes: Vec<&str> = adjacency.keys().copied().collect();
    for node in nodes {
        if state.get(node).copied().unwrap_or(0) == 0 {
            walk(node, &adjacency, &mut state, &mut stack, &mut found, &mut seen);
        }
    }
    found
}
