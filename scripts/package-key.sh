#!/usr/bin/env bash
# Imports PACKAGE_SIGNING_KEY into $GNUPGHOME and checks that it is a key of
# the committed public keyring (054 research R4). Prints its fingerprint.
# Usage: GNUPGHOME=<empty dir> scripts/package-key.sh
# PACKAGE_KEYRING overrides assets/linux/coris-archive-keyring.asc, for a
# local run with a throwaway key.
set -euo pipefail

root="$(git rev-parse --show-toplevel)"
keyring=${PACKAGE_KEYRING:-$root/assets/linux/coris-archive-keyring.asc}
: "${GNUPGHOME:?GNUPGHOME}"

fail() {
  echo "package-key: $1" >&2
  exit 1
}

[ -n "${PACKAGE_SIGNING_KEY:-}" ] || fail "PACKAGE_SIGNING_KEY is not set"
[ "$(head -n 1 "$keyring")" != "UNSET" ] || fail "$(basename "$keyring") is the placeholder"
printf '%s\n' "$PACKAGE_SIGNING_KEY" | gpg --batch --quiet --import 2>/dev/null \
  || fail "PACKAGE_SIGNING_KEY is not an OpenPGP key"
fpr=$(gpg --batch --with-colons --list-secret-keys | awk -F: '$1 == "fpr" { print $10; exit }')
[ -n "$fpr" ] || fail "PACKAGE_SIGNING_KEY holds no secret key"
known=$(gpg --batch --with-colons --show-keys "$keyring" | awk -F: '$1 == "fpr" { print $10 }')
grep -qx "$fpr" <<< "$known" || fail "the signing key is not in $(basename "$keyring")"
echo "$fpr"
