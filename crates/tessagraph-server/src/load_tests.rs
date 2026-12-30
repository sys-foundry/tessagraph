//! Load test (v1.86.0): synthetic I&C corpus of 1,200
//! items in a `tempdir` (200 `.md` + a `tables/io.csv` of 1,000 I/O signals
//! linked together), displayed and bounded measurements (2 s per operation) for
//! `Project::load`, petgraph analysis/impact, tantivy search and
//! `tessagraph-layout` rendering (multi-folio partitioning + `render_svg`).
#![allow(clippy::unwrap_used)]

use crate::{search, trace};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tessagraph_core::store::Project;
use tessagraph_index::Index;

/// Name of the document carrying the 1,200 items (`.md` + tables).
const DOC: &str = "SRS";
/// Budgets (seconds) — beyond that, the operation is a bottleneck to fix.
const BUDGET_S: u64 = 2;

fn corpus_1200() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let root = std::env::temp_dir().join(format!("tessagraph-load-{nanos}"));
    std::fs::create_dir_all(root.join("items")).unwrap();
    std::fs::create_dir_all(root.join(".tessagraph/docs")).unwrap();
    std::fs::create_dir_all(root.join(".tessagraph/build")).unwrap();
    std::fs::create_dir_all(root.join("tables")).unwrap();
    Project::init(&root, "Load", "TST").unwrap();
    // 200 chained .md items (derived_from) — connected graph.
    for i in 1..=200 {
        let prev = if i > 1 {
            format!("\nlinks:\n  - rel: derived_from\n    to: TST-{:04}", i - 1)
        } else {
            String::new()
        };
        std::fs::write(
            root.join("items").join(format!("TST-{i:04}.md")),
            format!(
                "---\nid: TST-{i:04}\nkind: requirement\ntitle: Sensor requirement {i}\nstatus: draft\ndoc: {DOC}{prev}\n---\n\nItem {i} must meet the specification.\n"
            ),
        )
        .unwrap();
    }
    // 1,000 tabular I/O signals, each linked (relation columns
    // `input;output`) to its predecessor and to a requirement — ~2,000 edges.
    let mut csv = String::from("id,kind,title,status,doc,input,output\n");
    for i in 1..=1000 {
        let input = format!("TST-{:04}", (i % 200) + 1);
        let output = format!("IO-{:04}", (i % 1000) + 1);
        csv.push_str(&format!(
            "IO-{i:04},signal,I/O signal {i},draft,{DOC},{input},{output}\n"
        ));
    }
    std::fs::write(root.join("tables").join("io.csv"), csv).unwrap();
    std::fs::write(
        root.join(".tessagraph/docs").join(format!("{DOC}.yaml")),
        format!("id: {DOC}\ntitle: Requirements\n"),
    )
    .unwrap();
    root
}

fn app_for(root: &Path) -> crate::App {
    let project = Project::load(root).unwrap();
    crate::App {
        root: project.root.clone(),
        index: Mutex::new(Index::open_memory(&project.root).unwrap()),
        load_lock: Mutex::new(()),
        hub: Default::default(),
        schema: Mutex::new(project.schema.clone()),
        trace: Mutex::new(trace::TraceState::from_project(&project)),
        search: Mutex::new(search::SearchState::from_project(&project).unwrap()),
        project_cache: std::sync::Mutex::new(None),
    }
}

fn check(label: &str, d: std::time::Duration) {
    println!("LOAD TEST {label}: {:.1} ms", d.as_secs_f64() * 1000.0);
    assert!(
        d < std::time::Duration::from_secs(BUDGET_S),
        "{label} took {:.1} ms (> {BUDGET_S} s) — bottleneck to fix",
        d.as_secs_f64() * 1000.0
    );
}

#[test]
fn charge_1200_objets_sous_deux_secondes_par_operation() {
    let root = corpus_1200();
    let n_items = std::fs::read_dir(root.join("items")).unwrap().count();
    assert_eq!(n_items, 200, "incomplete .md corpus");

    // Project::load (200 .md + 1,000 CSV rows + schemas).
    let t = std::time::Instant::now();
    let project = Project::load(&root).unwrap();
    check("Project::load", t.elapsed());

    // Full petgraph analysis.
    let app = app_for(&root);
    let t = std::time::Instant::now();
    let ana = trace::analysis(&app).unwrap();
    check("GET /api/trace/analysis", t.elapsed());
    assert!(!ana.is_empty(), "empty analysis");

    // petgraph impact of an item (upstream + downstream).
    let t = std::time::Instant::now();
    let imp = trace::impact(&app, "id=TST-0100").unwrap();
    check("GET /api/trace/impact", t.elapsed());
    assert!(
        imp.contains("TST-0099") || imp.contains("TST-0101"),
        "chain missing from impact"
    );

    // Tantivy search — the raw query carries the `q=` prefix (same
    // format as the `GET /api/search?q=…` route).
    let t = std::time::Instant::now();
    let res = search::search_all(&app, "q=sensor").unwrap();
    check("GET /api/search (tantivy)", t.elapsed());
    assert!(
        res.contains("TST-") || res.contains("IO-"),
        "items missing from results: {res:.120}"
    );

    // tessagraph-layout: typed graph + multi-folio partition + SVG render
    // of one folio (exact path of `GET /api/doc/<id>/diagram.svg?folio=1`).
    let t = std::time::Instant::now();
    let g = tessagraph_layout::trace_graph(&project, DOC).unwrap();
    let folios = tessagraph_layout::partition(&g, 6).unwrap();
    let n_folios = folios.len();
    let mut folio = folios.into_iter().next().unwrap();
    let folio_path = root.join(".tessagraph").join("build").join("folio-1.svg");
    let laid = tessagraph_layout::layout_folio(&mut folio).unwrap();
    let svgs = tessagraph_layout::render_svg(&laid, &folio, &folio_path).unwrap();
    assert!(!svgs.is_empty(), "empty SVG");
    check("tessagraph-layout (graph + partition + 1 SVG folio)", t.elapsed());
    println!("LOAD TEST folios produced: {n_folios} (1,200 items, 2,199 edges expected)");

    std::fs::remove_dir_all(&root).unwrap();
}
