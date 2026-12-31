#!/usr/bin/env bash
# Use a Tessagraph container image the way docs/docker.md says.
#
#   scripts/test-image.sh <image> <version>
#
# Needs docker, git and curl. Works in a temporary folder.
set -euo pipefail
[[ $# -eq 2 ]] || { echo "usage: $0 <image> <version>" >&2; exit 2; }
IMAGE="$1" VERSION="$2"

fail() { echo "$1" >&2; exit 1; }

WORK="$(mktemp -d)"
SERVER=
trap '[[ -z "$SERVER" ]] || docker rm -f "$SERVER" > /dev/null 2>&1 || true; rm -rf "$WORK"' EXIT
# As root (some machines), files still go to an ordinary user.
OWNER="$(id -u):$(id -g)"
[[ "$(id -u)" -ne 0 ]] || OWNER=1234:1234
mkdir "$WORK/demo"
chown "$OWNER" "$WORK/demo"
chmod 755 "$WORK"

# No network, no privilege, nothing writable but the project and /tmp.
LOCKED=(--rm --network none --read-only --tmpfs /tmp --cap-drop ALL --security-opt no-new-privileges)
tg() { docker run "${LOCKED[@]}" --user "$OWNER" -v "$WORK/demo:/project" "$IMAGE" "$@"; }

[[ "$(docker run "${LOCKED[@]}" "$IMAGE" --version)" == "tessagraph $VERSION" ]] || fail "the image does not hold version $VERSION"
[[ "$(docker run "${LOCKED[@]}" --entrypoint id "$IMAGE" -u)" == 1000 ]] || fail "the image does not run as its own user"
[[ "$(docker image inspect --format '{{json .Config.ExposedPorts}}' "$IMAGE")" == null ]] || fail "the image publishes a port with docker run -P"
docker run "${LOCKED[@]}" --entrypoint cat "$IMAGE" /usr/share/doc/tessagraph/LICENSE-APACHE \
  /usr/share/doc/tessagraph/typst/LICENSE /usr/share/doc/tessagraph/typst/NOTICE > /dev/null

tg init "Image test" --key IMG
tg new requirement "The image renders documents" --doc SRS -a priority=must -a verification=test
tg check --strict
tg doc import SRS
tg render SRS --draft
PDF="$(find "$WORK/demo/out" -name '*.pdf' | head -1)"
[[ "$(head -c 5 "$PDF")" == "%PDF-" ]] || fail "no PDF"
[[ -z "$(find "$WORK/demo" ! -user "${OWNER%:*}")" ]] || fail "some files do not belong to the user"

# History of a repository that belongs to somebody else than the container user.
hgit() { git -c safe.directory='*' -c user.name=test -c user.email=test@localhost -C "$WORK/demo" "$@"; }
hgit init -q
hgit add -A
hgit commit -qm test
SUBJECT="$(docker run "${LOCKED[@]}" --user 4321:4321 -v "$WORK/demo:/project:ro" --entrypoint git "$IMAGE" log --format=%s || true)"
[[ "$SUBJECT" == test ]] ||
  fail "git refuses a repository of another user"
tg render-redline SRS --from HEAD --to worktree -o out/redline.pdf

serve() { # <docker options> -- <arguments>
  local options=()
  while [[ "$1" != -- ]]; do options+=("$1"); shift; done
  shift
  SERVER="$(docker run -d --user "$OWNER" -p 127.0.0.1::7801 "${options[@]}" "$IMAGE" "$@")"
  ADDRESS="$(docker port "$SERVER" 7801/tcp)"
  PORT="${ADDRESS##*:}"
  curl -fsS --retry 20 --retry-delay 1 --retry-all-errors -o "$WORK/page.html" "http://127.0.0.1:$PORT/" 2> /dev/null ||
    { docker logs "$SERVER" >&2; fail "the server does not answer"; }
  grep -qi '<script' "$WORK/page.html" || fail "no web interface"
  [[ "$(curl -fsS "http://127.0.0.1:$PORT/api/bootstrap")" == *'Image test'* ]] || fail "the project is not served"
}
stop() {
  local start=$SECONDS
  docker stop --timeout 30 "$SERVER" > /dev/null
  ((SECONDS - start < 10)) || fail "the server ignores the stop signal"
  docker rm "$SERVER" > /dev/null
  SERVER=
}
serve -v "$WORK/demo:/project" --
stop
serve -v "$WORK:/projects" -- serve --host 0.0.0.0 --projects-dir /projects
stop
echo "OK: rendered a PDF, read the history, served one and several projects, stopped on request"
