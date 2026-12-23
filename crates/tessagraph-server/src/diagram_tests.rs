//! Preuves de l'endpoint `GET /api/doc/{id}/diagram.svg` (TESSAGRAPH étape 4,
//! vue Schémas de l'interface Dioxus) : graphe typé via `tessagraph-layout`,
//! un SVG par folio, attribut `data-folios`, identifiant distant sur les
//! renvois.
#![allow(clippy::unwrap_used)]

use crate::{search::SearchState, trace::TraceState, App};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tessagraph_core::store::Project;
use tessagraph_index::Index;

fn corpus() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let root = std::env::temp_dir().join(format!("tessagraph-diagram-{nanos}"));
    std::fs::create_dir_all(root.join("items")).unwrap();
    std::fs::create_dir_all(root.join(".tessagraph/docs")).unwrap();
    Project::init(&root, "Test", "TST").unwrap();
    for i in 1..=7 {
        // La chaîne TST-0003 → TST-0007 traverse la frontière de folios
        // (6 objets par folio) : un couple de renvois appariés.
        let links = if i == 3 {
            "\nlinks:\n  - rel: covers\n    to: TST-0007"
        } else {
            ""
        };
        std::fs::write(
            root.join("items").join(format!("TST-000{i}.md")),
            format!(
                "---\nid: TST-000{i}\nkind: requirement\ntitle: Objet {i}\nstatus: draft\ndoc: SRS{links}\n---\n\nCorps de l'objet {i}.\n"
            ),
        )
        .unwrap();
    }
    std::fs::write(
        root.join(".tessagraph/docs/SRS.yaml"),
        "id: SRS\ntitle: Exigences\n",
    )
    .unwrap();
    root
}

fn app_for(root: &Path) -> App {
    let project = Project::load(root).unwrap();
    App {
        root: project.root.clone(),
        index: Mutex::new(Index::open_memory(&project.root).unwrap()),
        load_lock: Mutex::new(()),
        hub: Default::default(),
        schema: Mutex::new(project.schema.clone()),
        trace: Mutex::new(TraceState::from_project(&project)),
        search: Mutex::new(SearchState::from_project(&project).unwrap()),
        project_cache: std::sync::Mutex::new(None),
    }
}

#[test]
fn diagram_svg_sert_le_graphe_avec_id_distant() {
    let root = corpus();
    let app = app_for(&root);
    // Folio 1 : blocs TST-0001..0006, le renvoi sortant affiche l'objet
    // distant TST-0007 et la relation abrégée (cov).
    let svg = crate::diagram_svg(&app, "SRS", 1).unwrap();
    assert!(svg.starts_with("<svg"), "en-tête SVG absent");
    assert!(
        svg.contains("data-folios=\"2\""),
        "nombre de folios absent du SVG"
    );
    for i in 1..=6 {
        assert!(svg.contains(&format!("TST-000{i}")), "bloc TST-000{i} absent");
    }
    assert!(
        svg.contains("TST-0007 (cov)"),
        "identifiant distant absent du renvoi"
    );
    // Folio 2 : le bloc TST-0007.
    let svg2 = crate::diagram_svg(&app, "SRS", 2).unwrap();
    assert!(svg2.contains("TST-0007"), "bloc du folio 2 absent");
    assert!(svg2.contains("data-folios=\"2\""));
    // Folio hors bornes : borné au dernier.
    let svg3 = crate::diagram_svg(&app, "SRS", 9).unwrap();
    assert!(svg3.contains("TST-0007"));
    std::fs::remove_dir_all(&root).unwrap();
}
