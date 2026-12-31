#!/usr/bin/env bash
# Download the pinned Typst release and check it before unpacking.
#
#   scripts/fetch-typst.sh <directory>
#
# Leaves `typst`, `LICENSE` and `NOTICE` in <directory>. To change version,
# update both values below.
set -euo pipefail

VERSION=0.15.1
SHA512=f22d1aaa0a0160712f0bc71b2cb5f94bbf01f386ba45bb00f3c558e09ba4098da1d34b3d97866a3b2c5930663d78d5082d8377f997714c50813086dd64075736

[[ $# -eq 1 ]] || { echo "usage: $0 <directory>" >&2; exit 2; }
NAME=typst-x86_64-unknown-linux-musl
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

curl -fsSL --retry 3 --proto '=https' -o "$TMP/typst.tar.xz" \
  "https://github.com/typst/typst/releases/download/v$VERSION/$NAME.tar.xz"
echo "$SHA512  $TMP/typst.tar.xz" | sha512sum --check --strict --quiet -
tar -xJf "$TMP/typst.tar.xz" -C "$TMP"
mkdir -p "$1"
install -m 0755 "$TMP/$NAME/typst" "$1/typst"
install -m 0644 "$TMP/$NAME/LICENSE" "$TMP/$NAME/NOTICE" "$1/"
echo "typst $VERSION -> $1"
