#!/usr/bin/env bash
# v0.1.11 — starts the Tessagraph server in MULTI-PROJECT mode: a temporary
# directory holding two independent projects (acme-aeb copied + plant-ic
# initialized by the engine). Usage: e2e-serve.sh [port] (foreground, exec).
set -euo pipefail

PORT="${1:-8140}"
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="$REPO_ROOT/target/release/tessagraph"
CORPUS="$REPO_ROOT/examples/acme-aeb"

# The binary embeds the interface and the templates: one that is older than any
# of its sources would test another version.
stale() {
  [[ ! -x "$BIN" ]] && return 0
  [[ -n "$(find "$REPO_ROOT/Cargo.toml" "$REPO_ROOT/Cargo.lock" "$REPO_ROOT/crates" "$REPO_ROOT/templates" "$REPO_ROOT/web" \
    \( -name node_modules -o -path '*/assets/web' -o -name test-results -o -name playwright-report -o -name __tests__ -o -path "$REPO_ROOT/web/e2e" \) -prune \
    -o -type f ! -name '*.config.ts' -newer "$BIN" -print -quit)" ]]
}

if stale; then
  echo "[e2e-serve] binary missing or older than its sources — web interface, then release build..." >&2
  bash "$REPO_ROOT/scripts/build-web.sh" >&2
fi

PD="$(mktemp -d /tmp/tg-mp-XXXXXX)"

# Project 1: example corpus (canonical .tessagraph/ layout, clean git).
mkdir "$PD/acme-aeb"
cp -r "$CORPUS/." "$PD/acme-aeb/"
find "$PD" -name "*.sqlite*" -delete
rm -f "$PD/acme-aeb/.tessagraph/doctree.json"
commit() {
  git -C "$1" init -q
  git -C "$1" add -A
  git -C "$1" -c user.email=e2e@local -c user.name=e2e -c commit.gpgsign=false commit -qm "$2"
}
commit "$PD/acme-aeb" "e2e corpus"

# Project 2: initialized by the engine (canonical config, default docs).
"$BIN" --root "$PD/plant-ic" init "Plant IC" >/dev/null
commit "$PD/plant-ic" "init"

echo "[e2e-serve] multi-project: $PD — port: $PORT" >&2
exec "$BIN" serve --projects-dir "$PD" --port "$PORT"
