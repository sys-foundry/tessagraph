#!/usr/bin/env bash
# Chooses what release-deb.yml packages, from the event that started it.
# Prints ref=, tag= and new= lines for $GITHUB_OUTPUT.
#
# By hand, INPUT_TAG is the tag to publish; empty, it is the version in
# Cargo.toml. A tag that does not exist yet can only be created from main, for
# the version that main carries, and with its section in CHANGELOG.md.
set -euo pipefail

fail() { echo "$1" >&2; exit 1; }

case "$GITHUB_EVENT_NAME" in
  push) TAG="$GITHUB_REF_NAME" REF="$GITHUB_REF" NEW=false ;;
  workflow_dispatch)
    VERSION="$(awk -F'"' '/^\[/ { on = ($0 == "[workspace.package]") } on && /^version *=/ { print $2; exit }' Cargo.toml)"
    [[ -n "$VERSION" ]] || fail "no version in Cargo.toml"
    TAG="${INPUT_TAG:-v$VERSION}"
    git check-ref-format "refs/tags/$TAG" || fail "not a valid tag name"
    FOUND="$(git ls-remote --tags origin "refs/tags/$TAG")"
    if [[ -n "$FOUND" ]]; then
      REF="refs/tags/$TAG" NEW=false
    else
      [[ "$GITHUB_REF" = refs/heads/main ]] || fail "a new tag is created from main only"
      [[ "$TAG" = "v$VERSION" ]] || fail "main carries the version $VERSION, not $TAG"
      awk -v head="## [$VERSION]" 'index($0, head) == 1 { found = 1 } END { exit !found }' CHANGELOG.md || fail "no section for $VERSION in CHANGELOG.md"
      REF="$GITHUB_SHA" NEW=true
    fi
    ;;
  *) TAG="" REF="$GITHUB_REF" NEW=false ;;
esac

printf 'ref=%s\ntag=%s\nnew=%s\n' "$REF" "$TAG" "$NEW"
