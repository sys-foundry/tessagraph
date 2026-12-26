#!/usr/bin/env bash
# v0.1.3 — build 100 % reproductible du front Vue 3 + Vite + Tailwind v4
# et du binaire Rust qui l'embarque. Une seule commande, ZÉRO patch manuel :
#
#   bash scripts/build-web.sh
#
# 1. `web/` → `npm ci` + `npm run build` (vue-tsc strict + Vite) ;
#    sortie DIRECTE dans `crates/tessagraph-server/assets/web` (config Vite).
# 2. `cargo build --release` réembarque le dossier (include_dir) —
#    l'étape `wasm-bindgen` de la 0.1.2 a disparu avec le crate Dioxus.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export PATH="$HOME/.cargo/bin:$PATH"
OUT="$ROOT/crates/tessagraph-server/assets/web"

echo "==> npm ci + build Vite (web/)"
cd "$ROOT/web"
[[ -d node_modules ]] || npm ci --ignore-scripts --no-audit --no-fund
npm run build
[[ -f "$OUT/index.html" ]] || { echo "bundle manquant : $OUT/index.html" >&2; exit 1; }

echo "==> bundle front régénéré :"
find "$OUT" -type f | sed "s|$OUT/||" | sort | head -20

echo "==> cargo build --release (embarque le bundle)"
cd "$ROOT"
cargo build --release -p tessagraph-cli
echo "==> OK — front régénéré from scratch, binaire réembarqué, aucun patch manuel."
