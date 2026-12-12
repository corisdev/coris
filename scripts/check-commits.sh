#!/usr/bin/env bash
# Checks every commit in a range with .githooks/commit-msg.
# Usage: scripts/check-commits.sh <base>..<head>
set -euo pipefail

range=${1:?usage: check-commits.sh <base>..<head>}
hook="$(git rev-parse --show-toplevel)/.githooks/commit-msg"
msg=$(mktemp)
trap 'rm -f "$msg"' EXIT

status=0
for sha in $(git rev-list --no-merges "$range"); do
  git log -1 --format=%B "$sha" > "$msg"
  if ! "$hook" "$msg"; then
    echo "  in commit ${sha:0:7}" >&2
    status=1
  fi
done
exit $status
