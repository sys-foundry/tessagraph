//! v0.1.11 — tests multi-projets : isolation stricte, sécurité des
//! identifiants, création de projet, refus mono-projet, document synthétique.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::Arc;

use tiny_http::Server;

use super::*;

static PORT: AtomicU16 = AtomicU16::new(8631);

fn alloc_port() -> u16 {
    PORT.fetch_add(1, Ordering::SeqCst)
}

/// Client HTTP brut (TcpStream) — aucune dépendance externe.
fn http(port: u16, method: &str, path: &str, body: Option<&str>) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    let body_s = body.unwrap_or("");
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body_s}",
        body_s.len()
    );
    s.write_all(req.as_bytes()).expect("write");
    let mut buf = String::new();
    s.read_to_string(&mut buf).expect("read");
    let status: u16 = buf
        .split_whitespace()
        .nth(1)
        .and_then(|x| x.parse().ok())
        .unwrap_or(0);
    let out = buf.split("\r\n\r\n").skip(1).collect::<Vec<_>>().join("\r\n\r\n");
    (status, out)
}

/// Scaffold d'un projet minimal via le moteur (config canonique + docs).
fn scaffold(base: &Path, id: &str, name: &str) -> PathBuf {
    let root = base.join(id);
    std::fs::create_dir_all(&root).expect("mkdir");
    tessagraph_core::store::Project::init(&root, name, &id.to_uppercase()).expect("init projet");
    root
}

/// Seed disque d'un objet (le POST /api/item passe par le binaire CLI :
/// indisponible depuis un test unitaire — couvert en E2E).
fn seed_item(base: &Path, proj: &str, id: &str, title: &str) {
    let dir = base.join(proj).join("items");
    std::fs::create_dir_all(&dir).expect("mkdir items");
    let md = format!(
        "---\nid: {id}\ntitle: \"{title}\"\nkind: requirement\nstatus: draft\nrevision: 1\n---\n\nCorps de sonde.\n"
    );
    std::fs::write(dir.join(format!("{id}.md")), md).expect("write item");
}

/// Serveur multi-projets de test : proj-a + proj-b (+ extra), port dédié.
fn setup_multi(extra: &[&str]) -> (u16, PathBuf) {
    let base = std::env::temp_dir().join(format!("tg-mp-{}-{}", std::process::id(), alloc_port()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("mkdir base");
    scaffold(&base, "proj-a", "Projet A");
    seed_item(&base, "proj-a", "PROJA-90001", "SONDE-ISO");
    scaffold(&base, "proj-b", "Projet B");
    for id in extra {
        scaffold(&base, id, id);
    }
    let port = alloc_port();
    let server = Server::http(format!("127.0.0.1:{port}")).expect("bind");
    let reg = Registry {
        multi: true,
        dir: Some(base.clone()),
        default_id: "proj-a".to_string(),
        projects: std::sync::RwLock::new(Default::default()),
    };
    std::thread::spawn(move || {
        let _ = serve_registry(server, Arc::new(reg));
    });
    (port, base)
}

#[test]
fn isolation_des_projets() {
    let (port, base) = setup_multi(&[]);
    // objet semé au disque dans proj-a avant boot (indexé par load_app)
    let (st, body) = http(port, "GET", "/api/p/proj-a/bootstrap", None);
    assert_eq!(st, 200, "bootstrap proj-a : {body}");
    // présent dans proj-a
    let (st_a, body_a) = http(port, "GET", "/api/p/proj-a/items", None);
    assert_eq!(st_a, 200);
    assert!(body_a.contains("SONDE-ISO"), "objet absent de proj-a");
    // ABSENT de proj-b (items, search, trace)
    let (st_b, body_b) = http(port, "GET", "/api/p/proj-b/items", None);
    assert_eq!(st_b, 200);
    assert!(!body_b.contains("SONDE-ISO"), "FUITE proj-b items : {body_b}");
    let (st_s, body_s) = http(port, "GET", "/api/p/proj-b/search?q=SONDE", None);
    assert_eq!(st_s, 200);
    assert!(!body_s.contains("SONDE-ISO"), "FUITE proj-b search");
    let (st_t, _body_t) = http(port, "GET", "/api/p/proj-b/trace/analysis", None);
    assert_eq!(st_t, 200);
    // noms de projets distincts (bootstrap)
    let (_, boot_b) = http(port, "GET", "/api/p/proj-b/bootstrap", None);
    assert!(
        boot_b.contains("Projet B") && !boot_b.contains("Projet A"),
        "bootstrap proj-b contaminé"
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn identifiants_hostiles_jamais_500() {
    let (port, base) = setup_multi(&[]);
    for path in [
        "/api/p/../bootstrap",
        "/api/p/%2e%2e/bootstrap",
        "/api/p/proj%2Fhack/bootstrap",
        "/api/p/proj/hack/bootstrap",
        "/api/p/inconnu/bootstrap",
        "/api/p/PROJ-MAJ/bootstrap",
    ] {
        let (st, _) = http(port, "GET", path, None);
        assert!(
            (st == 400 || st == 404),
            "{path} -> {st} (attendu 400/404, jamais 500)"
        );
    }
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn creation_de_projet_puis_acces_immediat() {
    let (port, base) = setup_multi(&[]);
    let (st, body) = http(
        port,
        "POST",
        "/api/projects",
        Some(r#"{"id":"proj-c","name":"Projet C"}"#),
    );
    assert_eq!(st, 200, "création projet : {body}");
    // slug invalide -> 400
    for bad in ["../x", "PROJ", "a b", "projet/sous", ".."] {
        let (st, _) = http(
            port,
            "POST",
            "/api/projects",
            Some(format!(r#"{{"id":"{bad}","name":"X"}}"#).as_str()),
        );
        assert_eq!(st, 400, "slug « {bad} » accepté");
    }
    // le nouveau projet est immédiatement accessible
    let (st_b, _) = http(port, "GET", "/api/p/proj-c/bootstrap", None);
    assert_eq!(st_b, 200, "projet créé inaccessible");
    // listing : multi mode + projets présents
    let (st_l, body_l) = http(port, "GET", "/api/projects", None);
    assert_eq!(st_l, 200);
    assert!(body_l.contains("\"multi_project_mode\":true"));
    assert!(body_l.contains("proj-c") && body_l.contains("Projet C"));
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn mono_projet_refuse_creation_et_sert_par_defaut() {
    let base = std::env::temp_dir().join(format!("tg-mono-{}-{}", std::process::id(), alloc_port()));
    let _ = std::fs::remove_dir_all(&base);
    let root = scaffold(&base, "solo", "Projet Solo");
    let app = load_app(root.clone()).expect("load_app mono");
    let port = alloc_port();
    let server = Server::http(format!("127.0.0.1:{port}")).expect("bind mono");
    let reg = Registry {
        multi: false,
        dir: None,
        default_id: "solo".to_string(),
        projects: std::sync::RwLock::new(
            [(
                "solo".to_string(),
                ProjectEntry {
                    app,
                    name: "Projet Solo".into(),
                },
            )]
            .into_iter()
            .collect(),
        ),
    };
    std::thread::spawn(move || {
        let _ = serve_registry(server, Arc::new(reg));
    });
    // routes non scopées -> projet par défaut
    let (st, _) = http(port, "GET", "/api/bootstrap", None);
    assert_eq!(st, 200, "route non scopée cassée en mono");
    // POST /api/projects -> 409
    let (st_c, _) = http(
        port,
        "POST",
        "/api/projects",
        Some(r#"{"id":"autre","name":"Autre"}"#),
    );
    assert_eq!(st_c, 409, "création acceptée en mono (attendu 409)");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn trc_marque_synthetique() {
    let (port, base) = setup_multi(&[]);
    let (_, boot) = http(port, "GET", "/api/p/proj-a/bootstrap", None);
    assert!(
        boot.contains(r#""id":"TRC""#) && boot.contains(r#""synthetic":true"#),
        "TRC non marqué synthétique : {boot}"
    );
    let (st, doc) = http(port, "GET", "/api/p/proj-a/doc/TRC", None);
    assert_eq!(st, 200);
    assert!(doc.contains(r#""synthetic":true"#), "DocView TRC sans synthetic");
    let _ = std::fs::remove_dir_all(&base);
}
