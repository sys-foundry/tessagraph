#!/usr/bin/env bash
# Print the section of a version in CHANGELOG.md, ready for a GitHub release.
#
#   scripts/release-notes.sh <tag> <owner/repository>
#
# A release page differs from a file of the repository in two ways: each end of
# line shows, and links to other files need a full address.
set -euo pipefail
TAG="$1" REPOSITORY="$2"
cd "$(dirname "${BASH_SOURCE[0]}")/.."

awk -v head="## [${TAG#v}]" '
  function flush() { if (text != "") print text; text = "" }
  index($0, "## ") == 1 { on = (index($0, head) == 1); next }
  !on || /^\[[^]]+\]: / { next }
  /^ *```/ { flush(); code = !code; print; next }
  code { print; next }
  /^ *$/ { flush(); print ""; next }
  /^ *([-*+] |[>|#]|[0-9]+\. )/ && text !~ /^ *>/ { flush(); text = $0; next }
  { sub(/^ *(> ?)?/, text == "" ? "&" : ""); text = (text == "" ? $0 : text " " $0) }
  END { flush() }
' CHANGELOG.md |
  sed -E "s#\]\((docs/[^)]*|[A-Z]+\.md[^)]*)\)#](https://github.com/$REPOSITORY/blob/$TAG/\1)#g"
