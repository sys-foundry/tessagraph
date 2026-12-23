//! Test de montée en charge (v1.86.0) : corpus I&C synthétique de 1 200
//! objets en `tempdir` (200 `.md` + `tables/io.csv` de 1 000 signaux E/S
//! liés entre eux), mesures affichées et bornées (2 s par opération) pour
//! `Project::load`, l'analyse/impact petgraph, la recherche tantivy et le
//! rendu `tessagraph-layout` (partitionnement multi-folios + `render_svg`).
#![allow(clippy::unwrap_used)]

use crate::{search, trace};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tessagraph_core::store::Project;
use tessagraph_index::Index;

/// Nom du document porteur des 1 200 objets (`.md` + tableaux).
const DOC: &str = "SRS";
/// Bornes (secondes) — au-delà, l'opération est un goulot à corriger.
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
    Project::init(&root, "Charge", "TST").unwrap();
    // 200 objets .md chaînés (derived_from) — graphe connexe.
    for i in 1..=200 {
        let prev = if i > 1 {
            format!("\nlinks:\n  - rel: derived_from\n    to: TST-{:04}", i - 1)
        } else {
            String::new()
        };
        std::fs::write(
            root.join("items").join(format!("TST-{i:04}.md")),
            format!(
                "---\nid: TST-{i:04}\nkind: requirement\ntitle: Exigence capteur {i}\nstatus: draft\ndoc: {DOC}{prev}\n---\n\nL'objet {i} doit répondre au cahier des charges.\n"
            ),
        )
        .unwrap();
    }
    // 1 000 signaux E/S tabulaires, chacun lié (colonnes relation
    // `input;output`) à son prédécesseur et à une exigence — ~2 000 arêtes.
    let mut csv = String::from("id,kind,title,status,doc,input,output\n");
    for i in 1..=1000 {
        let input = format!("TST-{:04}", (i % 200) + 1);
        let output = format!("IO-{:04}", (i % 1000) + 1);
        csv.push_str(&format!(
            "IO-{i:04},signal,Signal E/S {i},draft,{DOC},{input},{output}\n"
        ));
    }
    std::fs::write(root.join("tables").join("io.csv"), csv).unwrap();
    std::fs::write(
        root.join(".tessagraph/docs").join(format!("{DOC}.yaml")),
        format!("id: {DOC}\ntitle: Exigences\n"),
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
    println!("MONTÉE EN CHARGE {label} : {:.1} ms", d.as_secs_f64() * 1000.0);
    assert!(
        d < std::time::Duration::from_secs(BUDGET_S),
        "{label} a pris {:.1} ms (> {BUDGET_S} s) — goulot à corriger",
        d.as_secs_f64() * 1000.0
    );
}

#[test]
fn charge_1200_objets_sous_deux_secondes_par_operation() {
    let root = corpus_1200();
    let n_items = std::fs::read_dir(root.join("items")).unwrap().count();
    assert_eq!(n_items, 200, "corpus .md incomplet");

    // Project::load (200 .md + 1 000 lignes CSV + schémas).
    let t = std::time::Instant::now();
    let project = Project::load(&root).unwrap();
    check("Project::load", t.elapsed());

    // Analyse petgraph complète.
    let app = app_for(&root);
    let t = std::time::Instant::now();
    let ana = trace::analysis(&app).unwrap();
    check("GET /api/trace/analysis", t.elapsed());
    assert!(!ana.is_empty(), "analyse vide");

    // Impact petgraph d'un objet (montant + descendant).
    let t = std::time::Instant::now();
    let imp = trace::impact(&app, "id=TST-0100").unwrap();
    check("GET /api/trace/impact", t.elapsed());
    assert!(
        imp.contains("TST-0099") || imp.contains("TST-0101"),
        "chaîne absente de l'impact"
    );

    // Recherche tantivy — la requête brute porte le préfixe `q=` (même
    // format que la route `GET /api/search?q=…`).
    let t = std::time::Instant::now();
    let res = search::search_all(&app, "q=capteur").unwrap();
    check("GET /api/search (tantivy)", t.elapsed());
    assert!(
        res.contains("TST-") || res.contains("IO-"),
        "objets absents des résultats : {res:.120}"
    );

    // tessagraph-layout : graphe typé + partition multi-folios + rendu SVG
    // d'un folio (chemin exact de `GET /api/doc/<id>/diagram.svg?folio=1`).
    let t = std::time::Instant::now();
    let g = tessagraph_layout::trace_graph(&project, DOC).unwrap();
    let folios = tessagraph_layout::partition(&g, 6).unwrap();
    let n_folios = folios.len();
    let mut folio = folios.into_iter().next().unwrap();
    let folio_path = root.join(".tessagraph").join("build").join("folio-1.svg");
    let laid = tessagraph_layout::layout_folio(&mut folio).unwrap();
    let svgs = tessagraph_layout::render_svg(&laid, &folio, &folio_path).unwrap();
    assert!(!svgs.is_empty(), "SVG vide");
    check(
        "tessagraph-layout (graphe + partition + 1 folio SVG)",
        t.elapsed(),
    );
    println!("MONTÉE EN CHARGE folios produits : {n_folios} (1 200 objets, 2 199 arêtes attendues)");

    std::fs::remove_dir_all(&root).unwrap();
}
