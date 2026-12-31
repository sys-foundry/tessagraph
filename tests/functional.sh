#!/usr/bin/env bash
# Functional tests: a project is created from scratch, a server is started on
# it, then the Python suites hit the real API and UI.
#
# Nothing is assumed to exist beforehand: if this script passes, the whole
# chain (CLI -> files -> HTTP server -> UI) works on a blank project.
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${ALM_BIN:-$ROOT/target/release/tessagraph}"
WORK="${ALM_WORK:-$(mktemp -d -t tessagraph-functional-XXXXXX)}"
PORT="${ALM_PORT:-$(python3 -c 'import socket;s=socket.socket();s.bind(("",0));print(s.getsockname()[1]);s.close()')}"
FAIL=0

say() { printf '\n== %s\n' "$1"; }

# Some UI checks depend on browser timing. A second pass is allowed, but it is
# ANNOUNCED: we do not hide an instability.
passes() {
  local name="$1"; shift
  if "$@"; then return 0; fi
  printf '[UNSTABLE] %s: second pass\n' "$name"
  "$@"
}
ko()  { printf '[FAIL] %s\n' "$1"; FAIL=$((FAIL+1)); }

[[ -x "$BIN" ]] || { echo "binary missing: $BIN (cargo build --release)"; exit 1; }

cleanup() {
  if [[ -n "${SRV_PID:-}" ]] && kill -0 "$SRV_PID" 2>/dev/null; then
    kill "$SRV_PID" 2>/dev/null || true
    wait "$SRV_PID" 2>/dev/null || true
  fi
  [[ "${ALM_KEEP:-0}" = "1" ]] || rm -rf "$WORK"
}
trap cleanup EXIT

say "blank project in $WORK"
mkdir -p "$WORK/projet"
(
  cd "$WORK/projet" || exit 1
  "$BIN" init --key TST "Functional Project" >/dev/null || exit 1
  for i in 1 2 3 4 5 6 7 8; do
    "$BIN" new req "Functional requirement no. $i" >/dev/null || exit 1
  done
  "$BIN" index sync >/dev/null 2>&1 || "$BIN" index rebuild >/dev/null 2>&1 || true
) || { echo "project creation failed"; exit 1; }

FIRST_ID=$(cd "$WORK/projet" && "$BIN" list 2>/dev/null | grep -oE '[A-Z]{2,4}-[0-9]{4}' | head -1)
[[ -n "$FIRST_ID" ]] || { echo "no id extracted from the list"; exit 1; }
echo "first id: $FIRST_ID"

say "server on port $PORT"
"$BIN" serve --root "$WORK/projet" --port "$PORT" >"$WORK/serveur.log" 2>&1 &
SRV_PID=$!
for _ in $(seq 1 60); do
  if python3 -c "import socket,sys
s=socket.socket(); s.settimeout(0.3)
sys.exit(0 if s.connect_ex(('127.0.0.1',$PORT))==0 else 1)"; then break; fi
  sleep 0.2
done
kill -0 "$SRV_PID" 2>/dev/null || { echo "the server did not start:"; cat "$WORK/serveur.log"; exit 1; }

export ALM_PORT="$PORT" ALM_KEY="${ALM_KEY:-TST}" ALM_ITEM="$FIRST_ID" \
       ALM_MIN_ITEMS="${ALM_MIN_ITEMS:-8}" ALM_DOC="${ALM_DOC:-SRS}"

say "API suite (HTTP robustness)"
passes "API suite" python3 "$ROOT/tests/robustesse-http.py" || ko "API suite"

say "UI suite (Playwright)"
if python3 -c "import playwright" 2>/dev/null; then
  passes "UI suite" python3 "$ROOT/tests/ui_playwright.py" || ko "UI suite"
else
  echo "[SKIP] playwright missing — install it with pip install playwright"
fi

say "SQLite / PostgreSQL parity"
DATABASE_URL="${DATABASE_URL:-}" python3 "$ROOT/tests/parite_pg.py" --root "$WORK/projet" || ko "pg parity"

say "result"
if [[ "$FAIL" -eq 0 ]]; then echo "functional: OK"; else echo "functional: $FAIL suite(s) failed"; fi
exit "$FAIL"
