#!/usr/bin/env bash
# Send a tested image to a registry, for the release workflow.
#
#   scripts/publish-image.sh <local image> <repository> <version> [latest]
#
# A version already in the registry is the reference: it is never replaced.
# With `latest`, the tag of that name moves to this version.
# Prints the address and the digest of the published image.
set -euo pipefail
[[ $# -eq 3 || ($# -eq 4 && "$4" == latest) ]] ||
  { echo "usage: $0 <local image> <repository> <version> [latest]" >&2; exit 2; }
TARGET="$2:$3"

if ERROR="$(docker buildx imagetools inspect "$TARGET" 2>&1 > /dev/null)"; then
  echo "$TARGET is already published: kept" >&2
elif [[ "$ERROR" != *"$TARGET: not found"* ]]; then
  # The version may be there: sending the image could replace it.
  echo "cannot tell whether $TARGET is published: $ERROR" >&2
  exit 1
else
  docker tag "$1" "$TARGET"
  docker push "$TARGET" >&2
fi
[[ $# -eq 3 ]] || docker buildx imagetools create --prefer-index=false --tag "$2:latest" "$TARGET" >&2
echo "$TARGET@$(docker buildx imagetools inspect --format '{{.Manifest.Digest}}' "$TARGET")"
