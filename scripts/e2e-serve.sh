#!/usr/bin/env bash
# v0.1.11 — starts the Tessagraph server in MULTI-PROJECT mode: a temporary
# directory holding two independent projects (acme-aeb copied + plant-ic
# initialized by the engine). Usage: e2e-serve.sh [port] (foreground, exec).
set -euo pipefail

PORT="${1:-8140}"
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="$REPO_ROOT/target/release/tessagraph"
CORPUS="$REPO_ROOT/examples/acme-aeb"

if [[ ! -x "$BIN" ]]; then
  echo "[e2e-serve] binary missing — release build..." >&2
  (cd "$REPO_ROOT" && cargo build --release --bin tessagraph)
fi

PD="$(mktemp -d /tmp/tg-mp-XXXXXX)"

# Project 1: example corpus (canonical .tessagraph/ layout, clean git).
cp -r "$CORPUS/." "$PD/acme-aeb/"
find "$PD" -name "*.sqlite*" -delete
rm -f "$PD/acme-aeb/.tessagraph/doctree.json"
git -C "$PD/acme-aeb" add -A -f
git -C "$PD/acme-aeb" -c user.email=e2e@local -c user.name=e2e commit -qm "e2e corpus" || true

# Project 2: initialized by the engine (canonical config, default docs).
"$BIN" --root "$PD/plant-ic" init "Plant IC" >/dev/null
git -C "$PD/plant-ic" init -q 2>/dev/null || true
git -C "$PD/plant-ic" add -A -f
git -C "$PD/plant-ic" -c user.email=e2e@local -c user.name=e2e commit -qm "init" || true

echo "[e2e-serve] multi-project: $PD — port: $PORT" >&2
exec "$BIN" serve --projects-dir "$PD" --port "$PORT"
