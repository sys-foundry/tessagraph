#!/usr/bin/env bash
# v0.1.3 — 100 % reproducible build of the Vue 3 + Vite + Tailwind v4 front
# and of the Rust binary that embeds it. A single command, ZERO manual patch:
#
#   bash scripts/build-web.sh
#
# 1. `web/` -> `npm ci` + `npm run build` (strict vue-tsc + Vite);
#    output DIRECTLY into `crates/tessagraph-server/assets/web` (Vite config).
# 2. `cargo build --release` re-embeds the folder (include_dir) —
#    the 0.1.2 `wasm-bindgen` step disappeared with the Dioxus crate.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export PATH="$HOME/.cargo/bin:$PATH"
OUT="$ROOT/crates/tessagraph-server/assets/web"

echo "==> npm ci + Vite build (web/)"
cd "$ROOT/web"
# Always from the lock file: a node_modules of another branch would be reused.
npm ci --ignore-scripts --no-audit --no-fund
npm run build
[[ -f "$OUT/index.html" ]] || { echo "missing bundle: $OUT/index.html" >&2; exit 1; }

echo "==> front bundle regenerated:"
find "$OUT" -type f | sed "s|$OUT/||" | sort | head -20

echo "==> cargo build --release (embeds the bundle)"
cd "$ROOT"
cargo build --release -p tessagraph-cli
echo "==> OK — front regenerated from scratch, binary re-embedded, no manual patch."
