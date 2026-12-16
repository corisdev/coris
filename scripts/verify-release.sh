#!/usr/bin/env bash
# Checks a release's assets as the app will (045 contracts/release-assets.md):
# every expected name is there, SHA256SUMS.txt is signed with the key in
# assets/update/coris.pub, the signed comment names this version, and every
# file matches its line. Exits non-zero naming the step that failed.
# Usage: scripts/verify-release.sh <tag> [<dir>]
# Without <dir> the tag's assets are downloaded with `gh release download`
# (a draft too) into a temporary folder.
set -euo pipefail

tag=${1:?tag}
version=${tag#v}
root="$(git rev-parse --show-toplevel)"
key="$root/assets/update/coris.pub"

fail() {
  echo "verify-release: $1" >&2
  exit 1
}

if [ -n "${2:-}" ]; then
  dir=$2
else
  dir=$(mktemp -d)
  trap 'rm -rf "$dir"' EXIT
  gh release download "$tag" --dir "$dir" || fail "download: could not fetch the assets of $tag"
fi
cd "$dir"

[ "$(cat "$key")" != "UNSET" ] || fail "key: assets/update/coris.pub is the placeholder"

# The files the app installs from, and the signed list.
for name in \
  "coris-$version-macos-aarch64.zip" \
  "coris-$version-macos-x86_64.zip" \
  "coris-$version-linux-x86_64.AppImage" \
  "coris-$version-linux-x86_64.tar.gz" \
  "coris-$version-linux-x86_64.deb" \
  "coris-$version-linux-x86_64.rpm" \
  SHA256SUMS.txt \
  SHA256SUMS.txt.minisig; do
  [ -f "$name" ] || fail "names: $name is missing"
done

minisign -V -q -p "$key" -m SHA256SUMS.txt -x SHA256SUMS.txt.minisig \
  || fail "signature: SHA256SUMS.txt is not signed with assets/update/coris.pub"

comment=$(sed -n 's/^trusted comment: //p' SHA256SUMS.txt.minisig)
[ "$comment" = "coris v$version" ] \
  || fail "comment: the signed comment is '$comment', not 'coris v$version'"

for name in "coris-$version-macos-aarch64.zip" "coris-$version-macos-x86_64.zip" \
  "coris-$version-linux-x86_64.AppImage" "coris-$version-linux-x86_64.deb" \
  "coris-$version-linux-x86_64.rpm"; do
  grep -q "^[0-9a-f]\{64\}  $name\$" SHA256SUMS.txt || fail "list: SHA256SUMS.txt has no line for $name"
done

if command -v sha256sum >/dev/null; then
  sha256sum -c --strict SHA256SUMS.txt || fail "hash: a file does not match SHA256SUMS.txt"
else
  shasum -a 256 -c SHA256SUMS.txt || fail "hash: a file does not match SHA256SUMS.txt"
fi

echo "verify-release: $tag is signed and every file matches"
