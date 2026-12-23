//! v0.1.3 — le bundle front Vue/Vite (`web/` → `assets/web/`, orchestré par
//! `scripts/build-web.sh`) embarqué à la compilation : le serveur reste
//! autonome, aucun fichier externe à servir, aucun CDN à l'exécution
//! (prêt pour une CSP `default-src 'self'`).
use include_dir::{include_dir, Dir};

static WEB_DIST: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/assets/web");

/// Type MIME par extension — les sorties Vite sont `.html`, `.js`, `.css`,
/// `.svg`, `.png` au plus (hashées sous `assets/`).
fn mime_of(rel: &str) -> &'static str {
    if rel.ends_with(".html") {
        "text/html; charset=utf-8"
    } else if rel.ends_with(".js") || rel.ends_with(".mjs") {
        "text/javascript"
    } else if rel.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if rel.ends_with(".svg") {
        "image/svg+xml"
    } else if rel.ends_with(".png") {
        "image/png"
    } else if rel.ends_with(".json") {
        "application/json"
    } else if rel.ends_with(".woff2") {
        "font/woff2"
    } else {
        "application/octet-stream"
    }
}

/// Recherche d'un fichier du bundle par chemin relatif à `/`.
pub fn lookup(rel: &str) -> Option<(&'static [u8], &'static str)> {
    let rel = if rel.is_empty() { "index.html" } else { rel };
    let file = WEB_DIST.get_file(rel)?;
    Some((file.contents(), mime_of(rel)))
}
