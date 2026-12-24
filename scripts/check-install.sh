#!/usr/bin/env bash
# Runs assets/site/install.sh on a release's Linux tarball in clean
# containers, as a normal user, before the release is created (056 FR-011,
# research R9): the folder, the link, the launcher entry, `coris --version`,
# a second run, a refused channel, a tampered tarball, and nothing written
# outside the user's home. Exits non-zero naming the step that failed.
# Usage: scripts/check-install.sh <version> <dist>
# <dist> holds coris-<version>-linux-x86_64.tar.gz and SHA256SUMS.txt.
set -euo pipefail

version=${1:?version}
dist=$(cd "${2:?dist}" && pwd)
root="$(git rev-parse --show-toplevel)"
asset="coris-$version-linux-x86_64.tar.gz"

[ -f "$dist/$asset" ] || { echo "check-install: names: $dist/$asset is missing" >&2; exit 1; }
[ -f "$dist/SHA256SUMS.txt" ] || { echo "check-install: names: $dist/SHA256SUMS.txt is missing" >&2; exit 1; }

# Runs as root in the container: the libraries the binary links (README),
# a user, then the checks as that user. Expanded in the container.
# shellcheck disable=SC2016
inner='
set -eu
fail() { echo "check-install: $IMAGE: $1" >&2; exit 1; }
if command -v apt-get >/dev/null; then
  apt-get update -qq
  DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
    libxcb1 libxkbcommon0 libxkbcommon-x11-0 zlib1g >/dev/null
else
  dnf install -y -q libxcb libxkbcommon libxkbcommon-x11 zlib shadow-utils util-linux >/dev/null
fi
useradd -m tester
# The host folder may be readable by its owner only.
mkdir /dist
cp /mnt/dist/* /dist/
chmod -R a+rX /dist
touch /tmp/stamp
sleep 1
as_tester() { su tester -c "cd ~ && env $1 sh /install.sh"; }

as_tester "CORIS_BUNDLE=/dist/$ASSET" >/tmp/out 2>&1 || { cat /tmp/out >&2; fail "install: the script failed"; }
home=/home/tester
app=$home/.local/coris.app
[ "$(su tester -c "$app/bin/coris --version")" = "coris $VERSION" ] || fail "version: coris --version is not coris $VERSION"
[ "$(readlink "$home/.local/bin/coris")" = "$app/bin/coris" ] || fail "link: ~/.local/bin/coris does not point at the program"
entry=$home/.local/share/applications/dev.shoal.Coris.desktop
grep -qx "Exec=\"$app/bin/coris\" %F" "$entry" || fail "entry: Exec= is not the full path"
grep -qx "Icon=$app/share/icons/hicolor/scalable/apps/dev.shoal.Coris.svg" "$entry" || fail "entry: Icon= is not the full path"
[ -f "$app/share/icons/hicolor/scalable/apps/dev.shoal.Coris.svg" ] || fail "entry: the icon is missing"
grep -q "installed in $app" /tmp/out || fail "message: no installed line"

# As in a terminal of another Coris, whose program would answer instead.
as_tester "CORIS_EXE=/bin/true CORIS_BUNDLE=/dist/$ASSET" >/tmp/out 2>&1 || { cat /tmp/out >&2; fail "again: a second run failed"; }
leftovers=$(find "$home/.local" -maxdepth 1 \( -name ".coris-install-*" -o -name "coris.app.previous" \))
[ -z "$leftovers" ] || fail "leftovers: $leftovers"

if as_tester "CORIS_CHANNEL=nightly" >/tmp/out 2>&1; then fail "channel: nightly was accepted"; fi
grep -q "CORIS_CHANNEL=stable or CORIS_CHANNEL=preview" /tmp/out || fail "channel: the message does not name the channels"

mkdir /tmp/bad
cp "/dist/$ASSET" /dist/SHA256SUMS.txt /tmp/bad/
printf x >>"/tmp/bad/$ASSET"
chmod -R a+rX /tmp/bad
if as_tester "CORIS_BUNDLE=/tmp/bad/$ASSET" >/tmp/out 2>&1; then fail "checksum: a tampered tarball was installed"; fi
grep -q "checksum mismatch" /tmp/out || fail "checksum: no checksum message"
[ "$(su tester -c "$app/bin/coris --version")" = "coris $VERSION" ] || fail "checksum: the installed version changed"

outside=$(find /usr /etc /opt -xdev -newer /tmp/stamp 2>/dev/null | grep -v -e "^/etc/passwd" -e "^/etc/shadow" -e "^/etc/group" -e "^/etc/gshadow" -e "^/etc/subuid" -e "^/etc/subgid" -e "^/etc/ld.so.cache" || true)
[ -z "$outside" ] || fail "outside: written outside the home: $outside"
echo "check-install: $IMAGE: ok"
'

for image in ubuntu:24.04 fedora:43; do
  docker run --rm --platform linux/amd64 \
    -e IMAGE="$image" -e VERSION="$version" -e ASSET="$asset" \
    -v "$root/assets/site/install.sh:/install.sh:ro" \
    -v "$dist:/mnt/dist:ro" \
    "$image" sh -c "$inner"
done
