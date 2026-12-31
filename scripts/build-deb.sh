#!/usr/bin/env bash
# Build tessagraph_<version>_amd64.deb at the root of the repository.
#
# Run it on the oldest Debian release the package must support (the release
# workflow uses a Debian 13 container): cargo-deb reads the C and OpenSSL
# dependencies from the libraries of the machine that builds.
#
# Needs Rust, Node.js, cargo-deb, dpkg-dev, pkg-config and libssl-dev.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

bash scripts/build-web.sh
bash scripts/fetch-typst.sh target/deb-typst

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
DEB="tessagraph_${VERSION}_amd64.deb"
cargo deb -p tessagraph-cli --no-build --output "$DEB"
dpkg-deb --info "$DEB"
