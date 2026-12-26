#!/usr/bin/env bash
# Construit le paquet Debian tessagraph_<version>-1_amd64.deb depuis le
# binaire release (lancer `cargo build --release` ou build-web.sh d'abord).
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
BIN=target/release/tessagraph
[[ -x "$BIN" ]] || { echo "binaire release absent : $BIN" >&2; exit 1; }

DIR="dist/deb/tessagraph_${VERSION}-1_amd64"
mkdir -p "$DIR/DEBIAN" "$DIR/usr/bin"
cp "$BIN" "$DIR/usr/bin/tessagraph"
cat > "$DIR/DEBIAN/control" <<EOF
Package: tessagraph
Version: ${VERSION}-1
Section: utils
Priority: optional
Architecture: amd64
Maintainer: Tessagraph <tessagraph@sys-foundry.invalid>
Depends: libc6 (>= 2.31)
Description: Tessagraph — ALM local (SRS/STP/RMF) avec exports Typst
 Interface web embarquee (Vue 3, bundle local, zero requete externe),
 vues Document / Grille / Schemas, liens de tracabilite, baselines,
 redline PDF et import Excel. Serveur local : tessagraph serve --root <projet>.
EOF
dpkg-deb --root-owner-group --build "$DIR" "tessagraph_${VERSION}-1_amd64.deb"
echo "OK tessagraph_${VERSION}-1_amd64.deb"
