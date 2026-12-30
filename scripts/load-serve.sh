#!/usr/bin/env bash
# v0.1.14 — sert le corpus de charge 20k (mono-projet). Usage : load-serve.sh [port]
set -euo pipefail
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="$REPO_ROOT/target/release/tessagraph"
CORPUS="$REPO_ROOT/corpora/load-20k"
if [[ ! -f "$CORPUS/.tessagraph/config.yaml" ]]; then
  echo "[load-serve] corpus absent - regeneration..." >&2
  python3 "$REPO_ROOT/scripts/gen-load-corpus.py" >&2
fi
exec "$BIN" serve --root "$CORPUS" --port "${1:-8150}"
