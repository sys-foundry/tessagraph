#!/usr/bin/env bash
# Sign a file twice, with ML-DSA-87 (post-quantum) and ECDSA P-384 (classical),
# then check both signatures with the public keys of the repository.
#
#   MLDSA87_KEY=… P384_KEY=… scripts/sign-release.sh SHA512SUMS
#
# The variables hold the private keys in PEM form. Needs OpenSSL 3.5 or later.
set -euo pipefail

FILE="$1"
KEYS="$(cd "$(dirname "$0")/.." && pwd)/docs/release-keys"
: "${MLDSA87_KEY:?the ML-DSA-87 private key is missing}"
: "${P384_KEY:?the ECDSA P-384 private key is missing}"

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
(umask 077; printf '%s\n' "$MLDSA87_KEY" > "$TMP/mldsa87"; printf '%s\n' "$P384_KEY" > "$TMP/p384")

openssl pkeyutl -sign -rawin -inkey "$TMP/mldsa87" -in "$FILE" -out "$FILE.mldsa87.sig"
openssl dgst -sha384 -sign "$TMP/p384" -out "$FILE.p384.sig" "$FILE"

# A key that is not the published one stops the release here.
openssl pkeyutl -verify -rawin -pubin -inkey "$KEYS/mldsa87.pub.pem" -in "$FILE" -sigfile "$FILE.mldsa87.sig"
openssl dgst -sha384 -verify "$KEYS/p384.pub.pem" -signature "$FILE.p384.sig" "$FILE"
