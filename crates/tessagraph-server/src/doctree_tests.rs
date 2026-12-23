//! v0.1.8 — tests du doctree récursif (workspaces imbriqués) : conversion
//! rétrocompatible de l'ancien format `folders`, préservation INTÉGRALE de
//! l'arbre (aucune troncature des enfants), rejet des payloads invalides.

use serde_json::json;

#[test]
fn ancien_format_folders_converti_en_nodes() {
    let legacy = json!({
        "folders": [
            { "name": "design", "docs": ["SRS"] },
            { "name": "tests", "docs": [] }
        ]
    });
    let out = super::doctree_normalize(&legacy).unwrap();
    let nodes = out["nodes"].as_array().unwrap();
    assert_eq!(nodes.len(), 2);
    assert_eq!(nodes[0]["name"], json!("design"));
    assert_eq!(nodes[0]["docs"], json!(["SRS"]));
    assert_eq!(nodes[1]["docs"], json!([]));
    // ids générés, uniques, non vides ; aucun enfant inventé.
    let id0 = nodes[0]["id"].as_str().unwrap().to_string();
    let id1 = nodes[1]["id"].as_str().unwrap().to_string();
    assert!(!id0.is_empty() && !id1.is_empty() && id0 != id1);
    assert_eq!(nodes[0]["children"], json!([]));
}

#[test]
fn arbre_recursif_preserve_integralement() {
    let tree = json!({
        "nodes": [
            { "id": "ws-1", "name": "Système", "docs": ["SRS"], "children": [
                { "id": "ws-2", "name": "Tests", "docs": ["STP"], "children": [
                    { "id": "ws-3", "name": "HIL", "docs": [], "children": [] }
                ]}
            ]}
        ]
    });
    let out = super::doctree_normalize(&tree).unwrap();
    let n1 = &out["nodes"][0];
    assert_eq!(n1["name"], json!("Système"));
    assert_eq!(n1["docs"], json!(["SRS"]));
    let n2 = &n1["children"][0];
    assert_eq!(n2["id"], json!("ws-2"));
    assert_eq!(n2["name"], json!("Tests"));
    assert_eq!(n2["docs"], json!(["STP"]));
    let n3 = &n2["children"][0];
    assert_eq!(n3["name"], json!("HIL"));
    assert_eq!(n3["children"], json!([]));
}

#[test]
fn ids_manquants_generes_et_doublons_refuses() {
    // Nœuds sans id : ids générés uniques dans l'ordre (ws-1, ws-2, …).
    let tree = json!({ "nodes": [
        { "name": "A", "docs": [], "children": [] },
        { "name": "B", "docs": [], "children": [] }
    ]});
    let out = super::doctree_normalize(&tree).unwrap();
    let nodes = out["nodes"].as_array().unwrap();
    assert_eq!(nodes[0]["id"], json!("ws-1"));
    assert_eq!(nodes[1]["id"], json!("ws-2"));
    // Deux nœuds portant le même id explicite : refus (jamais de fusion
    // silencieuse qui tronquerait l'arbre).
    let dup = json!({ "nodes": [
        { "id": "x", "name": "A", "docs": [], "children": [] },
        { "id": "x", "name": "B", "docs": [], "children": [] }
    ]});
    assert!(super::doctree_normalize(&dup).is_err());
}

#[test]
fn noeud_sans_nom_ou_malforme_rejete() {
    assert!(super::doctree_normalize(&json!({ "nodes": [ { "docs": [] } ] })).is_err());
    assert!(super::doctree_normalize(&json!({ "nodes": [ "pas-un-objet" ] })).is_err());
    assert!(super::doctree_normalize(&json!({ "autre": [] })).is_err());
    // Payloads valides de référence.
    assert!(super::doctree_normalize(&json!({ "nodes": [] })).is_ok());
    assert!(super::doctree_normalize(&json!({ "folders": [] })).is_ok());
}
