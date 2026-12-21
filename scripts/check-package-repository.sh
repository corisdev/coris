#!/usr/bin/env bash
# Installs Coris from a built repository site in clean containers, with
# signature checks on, for every channel the site has (054 research R7,
# FR-005): apt on the oldest supported Ubuntu and Debian, dnf on Fedora. The
# site is mounted read-only and named by a file: source with the same key
# settings as the package's own source.
# Usage: scripts/check-package-repository.sh <site-dir>
# Needs Docker. Exits non-zero naming the image, the channel and the step.
# The image steps are single-quoted on purpose: they expand in the container.
# shellcheck disable=SC2016
set -euo pipefail

site=$(cd "${1:?site dir}" && pwd)

fail() {
  echo "check-package-repository: $1" >&2
  exit 1
}

# The newest version among release file names, a pre-release before its
# final release.
newest() {
  sed -n 's/.*coris-\(.*\)-linux-x86_64\.\(deb\|rpm\)$/\1/p' | sed 's/-/~/' | sort -V | tail -n 1 | sed 's/~/-/'
}

apt='
export DEBIAN_FRONTEND=noninteractive
step key; cp /site/coris-archive-keyring.asc /usr/share/keyrings/coris-archive-keyring.asc
step source; printf "Types: deb\nURIs: file:/site/apt\nSuites: %s\nComponents: main\nArchitectures: amd64\nSigned-By: /usr/share/keyrings/coris-archive-keyring.asc\n" "$channel" \
  > /etc/apt/sources.list.d/coris.sources
step update; apt-get update -qq
step install; apt-get install -y -qq --no-install-recommends coris >/dev/null
'

dnf='
step key; cp /site/coris-archive-keyring.asc /etc/pki/rpm-gpg/RPM-GPG-KEY-coris
step source; printf "[coris]\nname=Coris\nbaseurl=file:///site/rpm/%s\nenabled=1\ngpgcheck=1\nrepo_gpgcheck=1\ngpgkey=file:///etc/pki/rpm-gpg/RPM-GPG-KEY-coris\n" "$channel" \
  > /etc/yum.repos.d/coris.repo
step install; dnf install -y -q --setopt=install_weak_deps=False coris >/dev/null
'

head='
step() { echo "[$image $channel] $1"; current=$1; }
trap "[ \$? -eq 0 ] || echo \"check-package-repository: \$image \$channel: \$current failed\" >&2" EXIT
'

tail='
step version; [ "$(coris --version)" = "coris $expected" ]
echo "[$image $channel] OK"
'

run() {
  docker run --rm --platform linux/amd64 -v "$site:/site:ro" \
    -e image="$1" -e channel="$2" -e expected="$3" \
    "$1" sh -euc "$head$4$tail"
}

checked=0
for dists in "$site"/apt/dists/*/; do
  [ -d "$dists" ] || continue
  channel=$(basename "$dists")
  expected=$(grep '^Filename: ' "$dists/main/binary-amd64/Packages" | newest)
  [ -n "$expected" ] || fail "apt $channel lists no package"
  run ubuntu:24.04 "$channel" "$expected" "$apt"
  run debian:trixie "$channel" "$expected" "$apt"
  checked=$((checked + 1))
done
for repo in "$site"/rpm/*/; do
  [ -d "$repo" ] || continue
  channel=$(basename "$repo")
  expected=$(find "$repo" -maxdepth 1 -name '*.rpm' | newest)
  [ -n "$expected" ] || fail "rpm $channel holds no package"
  run fedora:43 "$channel" "$expected" "$dnf"
  checked=$((checked + 1))
done
[ "$checked" -gt 0 ] || fail "the site has no channel"
echo "check-package-repository: every channel installs with signature checks on"
