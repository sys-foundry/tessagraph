//! v0.1.3 — the Vue/Vite front bundle (`web/` → `assets/web/`, orchestrated by
//! `scripts/build-web.sh`) embedded at compile time: the server stays
//! self-contained, no external file to serve, no CDN at runtime
//! (ready for a `default-src 'self'` CSP).
use include_dir::{include_dir, Dir};

static WEB_DIST: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/assets/web");

/// MIME type by extension — Vite outputs are `.html`, `.js`, `.css`,
/// `.svg`, `.png` at most (hashed under `assets/`).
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

/// Look up a bundle file by path relative to `/`.
pub fn lookup(rel: &str) -> Option<(&'static [u8], &'static str)> {
    let rel = if rel.is_empty() { "index.html" } else { rel };
    let file = WEB_DIST.get_file(rel)?;
    Some((file.contents(), mime_of(rel)))
}
