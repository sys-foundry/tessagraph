#!/usr/bin/env bash
# CI locale — **définition unique** du pipeline, utilisée ici et par GitHub Actions.
#
#   scripts/ci.sh                 tous les étages
#   scripts/ci.sh unit integration  seulement ceux-là
#   scripts/ci.sh --list          liste les étages
#
# Pourquoi un script et pas seulement un YAML : un pipeline qui n'existe que dans
# le fournisseur ne peut pas être testé avant le push. Ici le YAML appelle ce
# script, donc les deux ne peuvent pas diverger.
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT" || exit 1
export PATH="$HOME/.cargo/bin:$PATH"

STAGES_ALL=(web fmt clippy unit integration fonctionnel securite fuzz paquet)
NAMES=()
RESULTS=()
FAILED=0
START=$(date +%s)

if [[ "${1:-}" = "--list" ]]; then printf '%s\n' "${STAGES_ALL[@]}"; exit 0; fi
if [[ $# -gt 0 ]]; then STAGES=("$@"); else STAGES=("${STAGES_ALL[@]}"); fi

step() {
  local name="$1"; shift
  local t0=$(date +%s)
  printf '\n\033[1m==> %s\033[0m\n' "$name"
  if "$@"; then
    RESULTS+=("OK   $name ($(( $(date +%s) - t0 ))s)")
    printf '\033[32m[OK]\033[0m %s\n' "$name"
  else
    RESULTS+=("ECHEC $name ($(( $(date +%s) - t0 ))s)")
    printf '\033[31m[ECHEC]\033[0m %s\n' "$name"
    FAILED=$((FAILED+1))
  fi
  NAMES+=("$name")
}

stage_web() {
  bash scripts/build-web.sh || return 1
  (cd web && npm test) || return 1
}
stage_fmt()       { cargo fmt --check; }
stage_clippy()    { cargo clippy --all-targets -- -D warnings; }
stage_unit()      { cargo test --release --workspace --lib --bins; }
stage_integration() { cargo test --release --workspace --test '*'; }
stage_fonctionnel() { ALM_BIN="$ROOT/target/release/tessagraph" bash tests/fonctionnel.sh; }
stage_securite() {
  local rc=0
  cargo audit || rc=1
  cargo deny check || rc=1
  if grep -rn "unsafe" crates/ --include=*.rs | grep -v "forbid(unsafe_code)" | grep -q .; then
    echo "du code unsafe a été trouvé"; rc=1
  else
    echo "aucun unsafe dans crates/"
  fi
  return $rc
}
stage_fuzz()    { cargo test --release -p tessagraph-core --test fuzz_md; }
stage_paquet()  {
  local v; v=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
  rm -f "../tessagraph-$v.zip"
  zip -qr "../tessagraph-$v.zip" . -x "target/*" -x "out/*" -x "*/.tessagraph/build/*" \
      -x ".git/*" -x "fuzz/target/*" -x "fuzz/Cargo.lock" || return 1
  ls -lh "../tessagraph-$v.zip"
}

for s in "${STAGES[@]}"; do
  case "$s" in
    web|fmt|clippy|unit|integration|fonctionnel|securite|fuzz|paquet) step "$s" "stage_$s" ;;
    *) echo "étage inconnu : $s (voir --list)"; exit 2 ;;
  esac
done

printf '\n\033[1m===== récapitulatif (%ss) =====\033[0m\n' "$(( $(date +%s) - START ))"
for r in "${RESULTS[@]}"; do printf '  %s\n' "$r"; done
if [[ "$FAILED" -eq 0 ]]; then
  printf '\033[32mCI verte\033[0m\n'; exit 0
else
  printf '\033[31mCI rouge : %d étage(s) en échec\033[0m\n' "$FAILED"; exit 1
fi
