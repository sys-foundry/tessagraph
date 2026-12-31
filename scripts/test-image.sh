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
COPY=
trap 'docker rm -f $SERVER $COPY > /dev/null 2>&1 || true; rm -rf "$WORK"' EXIT
# As root (some machines), files still go to an ordinary user.
OWNER="$(id -u):$(id -g)"
[[ "$(id -u)" -ne 0 ]] || OWNER=1234:1234
mkdir -p "$WORK/projects/demo" "$WORK/data"
chown -R "$OWNER" "$WORK/projects" "$WORK/data"
chmod 755 "$WORK"

# No network, no privilege, nothing writable but the project and /tmp.
LOCKED=(--rm --network none --read-only --tmpfs /tmp --cap-drop ALL --security-opt no-new-privileges)
tg() { docker run "${LOCKED[@]}" --user "$OWNER" -v "$WORK/projects/demo:/project" "$IMAGE" "$@"; }

[[ "$(docker run "${LOCKED[@]}" "$IMAGE" --version)" == "tessagraph $VERSION" ]] || fail "the image does not hold version $VERSION"
[[ "$(docker image inspect --format '{{.Config.User}}' "$IMAGE")" == 65532:65532 ]] || fail "the image does not run as its own user"
[[ "$(docker image inspect --format '{{json .Config.ExposedPorts}}' "$IMAGE")" == null ]] || fail "the image publishes a port with docker run -P"

# What the image holds: the licences, and no shell, interpreter nor package manager.
COPY="$(docker create "$IMAGE")"
docker export "$COPY" | tar -t > "$WORK/files"
for file in LICENSE-APACHE typst/LICENSE typst/NOTICE; do
  grep -qx "usr/share/doc/tessagraph/$file" "$WORK/files" || fail "$file is missing"
done
! grep -E '(^|/)bin/(sh|bash|dash|busybox|perl|python3?|apt|apt-get|dpkg|curl|wget)$' "$WORK/files" ||
  fail "these programs should not be in the image"

tg init "Image test" --key IMG
tg new requirement "The image renders documents" --doc SRS -a priority=must -a verification=test
tg check --strict
tg doc import SRS
tg render SRS --draft
PDF="$(find "$WORK/projects/demo/out" -name '*.pdf' | head -1)"
[[ "$(head -c 5 "$PDF")" == "%PDF-" ]] || fail "no PDF"
[[ -z "$(find "$WORK/projects/demo" ! -user "${OWNER%:*}")" ]] || fail "some files do not belong to the user"

# History of a repository that belongs to somebody else than the container user.
hgit() { git -c safe.directory='*' -c user.name=test -c user.email=test@localhost -C "$WORK/projects/demo" "$@"; }
hgit init -q
hgit add -A
hgit commit -qm test
SUBJECT="$(docker run "${LOCKED[@]}" --user 4321:4321 -v "$WORK/projects/demo:/project:ro" --entrypoint git "$IMAGE" log --format=%s || true)"
[[ "$SUBJECT" == test ]] ||
  fail "git refuses a repository of another user"
# The repository cannot bring its own hooks back.
hgit config core.hooksPath hooks
[[ "$(docker run "${LOCKED[@]}" --user "$OWNER" -v "$WORK/projects/demo:/project" --entrypoint git "$IMAGE" config core.hooksPath)" == /dev/null ]] ||
  fail "the hooks of the repository can run"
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
}
bootstrap() { curl -sS -w '\n%{http_code}' "http://127.0.0.1:$PORT/api/bootstrap"; }
stop() {
  local start=$SECONDS
  docker stop --timeout 30 "$SERVER" > /dev/null
  ((SECONDS - start < 10)) || fail "the server ignores the stop signal"
  docker rm "$SERVER" > /dev/null
  SERVER=
}
# Without a choice about accounts, nothing starts.
if OUTPUT="$(tg serve --host 0.0.0.0 2>&1)"; then fail "the server started without accounts"; fi
[[ "$OUTPUT" == *--no-auth* ]] || fail "unexpected refusal: $OUTPUT"

# One person, one project.
serve -v "$WORK/projects/demo:/project" -- serve --host 0.0.0.0 --no-auth
[[ "$(bootstrap)" == *'Image test'*200 ]] || fail "the project is not served"
stop

# One person, several projects.
serve -v "$WORK/projects:/projects" -- serve --host 0.0.0.0 --no-auth --projects-dir /projects
curl -fsS -o /dev/null -H 'Content-Type: application/json' -d '{"id":"second","name":"Second"}' "http://127.0.0.1:$PORT/api/projects"
stop
[[ -n "$(git -c safe.directory='*' -C "$WORK/projects/second" log --oneline)" ]] || fail "the new project has no git history"

# Accounts, on a system that cannot be written elsewhere.
ACCOUNTS=(account --accounts /data/accounts.sqlite)
docker run "${LOCKED[@]}" --user "$OWNER" -v "$WORK/data:/data" "$IMAGE" "${ACCOUNTS[@]}" add alice --admin > /dev/null
serve --read-only --tmpfs /tmp --cap-drop ALL --security-opt no-new-privileges \
  -v "$WORK/data:/data" -v "$WORK/projects:/projects" -- \
  serve --host 0.0.0.0 --projects-dir /projects --accounts /data/accounts.sqlite
[[ "$(bootstrap)" == *401 ]] || fail "the server does not ask to sign in"
docker exec "$SERVER" tessagraph "${ACCOUNTS[@]}" grant alice demo admin
[[ "$(docker exec "$SERVER" tessagraph "${ACCOUNTS[@]}" roles demo)" == *alice* ]] || fail "the role is not kept"
stop
echo "OK: rendered a PDF, read the history, served projects with and without accounts, stopped on request"
