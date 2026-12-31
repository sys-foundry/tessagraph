//! v0.1.8 — recursive doctree tests (nested workspaces): backward-compatible
//! conversion of the old `folders` format, FULL preservation of
//! the tree (no truncation of children), rejection of invalid payloads.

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
    // generated ids, unique, non-empty; no invented children.
    let id0 = nodes[0]["id"].as_str().unwrap().to_string();
    let id1 = nodes[1]["id"].as_str().unwrap().to_string();
    assert!(!id0.is_empty() && !id1.is_empty() && id0 != id1);
    assert_eq!(nodes[0]["children"], json!([]));
}

#[test]
fn arbre_recursif_preserve_integralement() {
    let tree = json!({
        "nodes": [
            { "id": "ws-1", "name": "System", "docs": ["SRS"], "children": [
                { "id": "ws-2", "name": "Tests", "docs": ["STP"], "children": [
                    { "id": "ws-3", "name": "HIL", "docs": [], "children": [] }
                ]}
            ]}
        ]
    });
    let out = super::doctree_normalize(&tree).unwrap();
    let n1 = &out["nodes"][0];
    assert_eq!(n1["name"], json!("System"));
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
    // Nodes without id: unique generated ids in order (ws-1, ws-2, …).
    let tree = json!({ "nodes": [
        { "name": "A", "docs": [], "children": [] },
        { "name": "B", "docs": [], "children": [] }
    ]});
    let out = super::doctree_normalize(&tree).unwrap();
    let nodes = out["nodes"].as_array().unwrap();
    assert_eq!(nodes[0]["id"], json!("ws-1"));
    assert_eq!(nodes[1]["id"], json!("ws-2"));
    // Two nodes with the same explicit id: refused (never a silent
    // merge that would truncate the tree).
    let dup = json!({ "nodes": [
        { "id": "x", "name": "A", "docs": [], "children": [] },
        { "id": "x", "name": "B", "docs": [], "children": [] }
    ]});
    assert!(super::doctree_normalize(&dup).is_err());
}

#[test]
fn noeud_sans_nom_ou_malforme_rejete() {
    assert!(super::doctree_normalize(&json!({ "nodes": [ { "docs": [] } ] })).is_err());
    assert!(super::doctree_normalize(&json!({ "nodes": [ "not-an-object" ] })).is_err());
    assert!(super::doctree_normalize(&json!({ "autre": [] })).is_err());
    // Valid reference payloads.
    assert!(super::doctree_normalize(&json!({ "nodes": [] })).is_ok());
    assert!(super::doctree_normalize(&json!({ "folders": [] })).is_ok());
}
