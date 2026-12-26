#!/usr/bin/env bash
# Tests fonctionnels : un projet est créé de zéro, un serveur est démarré dessus,
# puis les suites Python attaquent l'API et l'interface réelles.
#
# Rien n'est supposé exister à l'avance : si ce script passe, la chaîne complète
# (CLI -> fichiers -> serveur HTTP -> UI) fonctionne sur un projet vierge.
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN="${ALM_BIN:-$ROOT/target/release/tessagraph}"
WORK="${ALM_WORK:-$(mktemp -d -t tessagraph-fonctionnel-XXXXXX)}"
PORT="${ALM_PORT:-$(python3 -c 'import socket;s=socket.socket();s.bind(("",0));print(s.getsockname()[1]);s.close()')}"
FAIL=0

say() { printf '\n== %s\n' "$1"; }

# Certains contrôles d'interface dépendent du timing du navigateur. Une seconde
# passe est admise, mais elle est DITE : on ne cache pas une instabilité.
passes() {
  local nom="$1"; shift
  if "$@"; then return 0; fi
  printf '[INSTABLE] %s : seconde passe\n' "$nom"
  "$@"
}
ko()  { printf '[ECHEC] %s\n' "$1"; FAIL=$((FAIL+1)); }

[[ -x "$BIN" ]] || { echo "binaire absent : $BIN (cargo build --release)"; exit 1; }

cleanup() {
  if [[ -n "${SRV_PID:-}" ]] && kill -0 "$SRV_PID" 2>/dev/null; then
    kill "$SRV_PID" 2>/dev/null || true
    wait "$SRV_PID" 2>/dev/null || true
  fi
  [[ "${ALM_KEEP:-0}" = "1" ]] || rm -rf "$WORK"
}
trap cleanup EXIT

say "projet vierge dans $WORK"
mkdir -p "$WORK/projet"
(
  cd "$WORK/projet" || exit 1
  "$BIN" init --key TST "Projet fonctionnel" >/dev/null || exit 1
  for i in 1 2 3 4 5 6 7 8; do
    "$BIN" new req "Exigence fonctionnelle numero $i" >/dev/null || exit 1
  done
  "$BIN" index sync >/dev/null 2>&1 || "$BIN" index rebuild >/dev/null 2>&1 || true
) || { echo "la création du projet a échoué"; exit 1; }

FIRST_ID=$(cd "$WORK/projet" && "$BIN" list 2>/dev/null | grep -oE '[A-Z]{2,4}-[0-9]{4}' | head -1)
[[ -n "$FIRST_ID" ]] || { echo "aucun identifiant extrait de la liste"; exit 1; }
echo "premier identifiant : $FIRST_ID"

say "serveur sur le port $PORT"
"$BIN" serve --root "$WORK/projet" --port "$PORT" >"$WORK/serveur.log" 2>&1 &
SRV_PID=$!
for _ in $(seq 1 60); do
  if python3 -c "import socket,sys
s=socket.socket(); s.settimeout(0.3)
sys.exit(0 if s.connect_ex(('127.0.0.1',$PORT))==0 else 1)"; then break; fi
  sleep 0.2
done
kill -0 "$SRV_PID" 2>/dev/null || { echo "le serveur n'a pas démarré :"; cat "$WORK/serveur.log"; exit 1; }

export ALM_PORT="$PORT" ALM_KEY="${ALM_KEY:-TST}" ALM_ITEM="$FIRST_ID" \
       ALM_MIN_ITEMS="${ALM_MIN_ITEMS:-8}" ALM_DOC="${ALM_DOC:-SRS}"

say "suite API (robustesse HTTP)"
passes "suite API" python3 "$ROOT/tests/robustesse-http.py" || ko "suite API"

say "suite interface (Playwright)"
if python3 -c "import playwright" 2>/dev/null; then
  passes "suite interface" python3 "$ROOT/tests/ui_playwright.py" || ko "suite interface"
else
  echo "[SKIP] playwright absent — installé par pip install playwright"
fi

say "parité SQLite / PostgreSQL"
DATABASE_URL="${DATABASE_URL:-}" python3 "$ROOT/tests/parite_pg.py" --root "$WORK/projet" || ko "parité pg"

say "résultat"
if [[ "$FAIL" -eq 0 ]]; then echo "fonctionnel : OK"; else echo "fonctionnel : $FAIL suite(s) en échec"; fi
exit "$FAIL"
