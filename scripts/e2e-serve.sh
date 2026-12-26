#!/usr/bin/env bash
# v0.1.11 — lance le serveur Tessagraph en MODE MULTI-PROJETS : répertoire
# temporaire contenant deux projets indépendants (acme-aeb copié + plant-ic
# initialisé par le moteur). Usage : e2e-serve.sh [port] (foreground, exec).
set -euo pipefail

PORT="${1:-8140}"
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="$REPO_ROOT/target/release/tessagraph"
CORPUS="$REPO_ROOT/examples/acme-aeb"

if [[ ! -x "$BIN" ]]; then
  echo "[e2e-serve] binaire absent — build release…" >&2
  (cd "$REPO_ROOT" && cargo build --release --bin tessagraph)
fi

PD="$(mktemp -d /tmp/tg-mp-XXXXXX)"

# Projet 1 : corpus d'exemple (layout canonique .tessagraph/, git propre).
cp -r "$CORPUS/." "$PD/acme-aeb/"
find "$PD" -name "*.sqlite*" -delete
rm -f "$PD/acme-aeb/.tessagraph/doctree.json"
git -C "$PD/acme-aeb" add -A -f
git -C "$PD/acme-aeb" -c user.email=e2e@local -c user.name=e2e commit -qm "e2e corpus" || true

# Projet 2 : initialisé par le moteur (config canonique, docs par défaut).
"$BIN" --root "$PD/plant-ic" init "Plant IC" >/dev/null
git -C "$PD/plant-ic" init -q 2>/dev/null || true
git -C "$PD/plant-ic" add -A -f
git -C "$PD/plant-ic" -c user.email=e2e@local -c user.name=e2e commit -qm "init" || true

echo "[e2e-serve] multi-projets : $PD — port : $PORT" >&2
exec "$BIN" serve --projects-dir "$PD" --port "$PORT"
