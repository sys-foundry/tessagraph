#!/usr/bin/env bash
# Install a Tessagraph package on a clean machine and use it.
#
#   scripts/test-deb.sh tessagraph_<version>_amd64.deb
#
# Meant for a throwaway Debian 13 container, as root: it installs packages.
set -euo pipefail
[[ $# -eq 1 ]] || { echo "usage: $0 <package.deb>" >&2; exit 2; }
DEB="$(readlink -f "$1")"

if command -v typst > /dev/null; then
  echo "typst is already on PATH: the bundled one would not be tested" >&2
  exit 1
fi

export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq --no-install-recommends "$DEB" curl > /dev/null

# Without the Debian revision (`0.1.0-1`), and `~rc.1` written as in Cargo.
WANTED="$(dpkg-deb --field "$DEB" Version)"
[[ "$WANTED" != *-* ]] || WANTED="${WANTED%-*}"
INSTALLED="$(tessagraph --version | awk '{print $2}')"
[[ "${WANTED/\~/-}" == "$INSTALLED" ]] || { echo "package $WANTED holds version $INSTALLED" >&2; exit 1; }

WORK="$(mktemp -d)"
SERVER=
trap '[[ -z "$SERVER" ]] || kill "$SERVER" 2> /dev/null || true; rm -rf "$WORK"' EXIT
cd "$WORK"

tessagraph init "Package test" --key PKG
tessagraph new requirement "The package renders documents" --doc SRS -a priority=must -a verification=test
tessagraph check --strict
tessagraph render SRS --draft --out out
PDF="$(find out -name '*.pdf' | head -1)"
[[ "$(head -c 5 "$PDF")" == "%PDF-" ]]

tessagraph serve --port 8099 &
SERVER=$!
curl -fsS --retry 20 --retry-delay 1 --retry-connrefused -o page.html http://127.0.0.1:8099/
grep -qi '<script' page.html
curl -fsS http://127.0.0.1:8099/api/bootstrap | grep -q 'Package test'
echo "OK: installed, rendered a PDF and served the web interface"
