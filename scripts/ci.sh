#!/usr/bin/env bash
# Local CI — mirrors the stage order of .github/workflows/ci.yml and adds
# local-only stages. The workflow runs its steps inline; it does NOT call
# this script, so keep the two in sync by hand when a stage changes.
#
#   scripts/ci.sh                 all stages
#   scripts/ci.sh unit integration  only these
#   scripts/ci.sh --list          list the stages
#
# Why a script as well as the YAML: a pipeline that exists only inside the
# vendor cannot be tested before the push.
set -uo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT" || exit 1
export PATH="$HOME/.cargo/bin:$PATH"

STAGES_ALL=(web fmt clippy unit integration functional security fuzz package)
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
    RESULTS+=("FAIL $name ($(( $(date +%s) - t0 ))s)")
    printf '\033[31m[FAIL]\033[0m %s\n' "$name"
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
stage_functional() { ALM_BIN="$ROOT/target/release/tessagraph" bash tests/functional.sh; }
stage_security() {
  local rc=0
  cargo audit || rc=1
  cargo deny check || rc=1
  if grep -rn "unsafe" crates/ --include=*.rs | grep -v "forbid(unsafe_code)" | grep -q .; then
    echo "unsafe code found"; rc=1
  else
    echo "no unsafe in crates/"
  fi
  return $rc
}
stage_fuzz()    { cargo test --release -p tessagraph-core --test fuzz_md; }
stage_package()  {
  local v; v=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
  rm -f "../tessagraph-$v.zip"
  zip -qr "../tessagraph-$v.zip" . -x "target/*" -x "out/*" -x "*/.tessagraph/build/*" \
      -x ".git/*" -x "fuzz/target/*" -x "fuzz/Cargo.lock" || return 1
  ls -lh "../tessagraph-$v.zip"
}

for s in "${STAGES[@]}"; do
  case "$s" in
    web|fmt|clippy|unit|integration|functional|security|fuzz|package) step "$s" "stage_$s" ;;
    *) echo "unknown stage: $s (see --list)"; exit 2 ;;
  esac
done

printf '\n\033[1m===== summary (%ss) =====\033[0m\n' "$(( $(date +%s) - START ))"
for r in "${RESULTS[@]}"; do printf '  %s\n' "$r"; done
if [[ "$FAILED" -eq 0 ]]; then
  printf '\033[32mCI green\033[0m\n'; exit 0
else
  printf '\033[31mCI red: %d stage(s) failed\033[0m\n' "$FAILED"; exit 1
fi
