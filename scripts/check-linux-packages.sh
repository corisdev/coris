#!/usr/bin/env bash
# Installs, runs and removes the .deb and .rpm in clean containers of the
# oldest supported releases (046 research R5, contracts/linux-packages.md).
# Usage: scripts/check-linux-packages.sh <version> <dir>
# <dir> holds coris-<version>-linux-x86_64.deb and .rpm. Needs Docker. Exits
# non-zero naming the image and the step that failed.
# The image steps are single-quoted on purpose: they expand in the container.
# shellcheck disable=SC2016
set -euo pipefail

version=${1:?version}
dir=$(cd "${2:?dir}" && pwd)
# A pre-release must sort before its release (FR-004).
release=${version%%-*}

# Each format defines pkg_install, pkg_order and pkg_remove; the container
# gets image, version and release from the environment. Recommended packages
# are left out, so the check proves the required ones are enough.
deb='
export DEBIAN_FRONTEND=noninteractive
pkg_install() {
  apt-get update -qq
  apt-get install -y -qq --no-install-recommends "/pkg/coris-$version-linux-x86_64.deb" >/dev/null
}
pkg_order() {
  built=$(dpkg-query -W -f="\${Version}" coris)
  [ "$version" = "$release" ] || dpkg --compare-versions "$built" lt "$release"
}
pkg_remove() { apt-get remove -y -qq coris >/dev/null; }
'

rpm='
pkg_install() {
  dnf install -y -q --setopt=install_weak_deps=False "/pkg/coris-$version-linux-x86_64.rpm" >/dev/null
}
pkg_order() {
  built=$(rpm -q --qf "%{VERSION}" coris)
  [ "$version" = "$release" ] || case "$built" in *~*) ;; *) false ;; esac
}
pkg_remove() { dnf remove -y -q coris >/dev/null; }
'

steps='
files="/usr/bin/coris /usr/share/applications/dev.coris.Coris.desktop /usr/share/icons/hicolor/scalable/apps/dev.coris.Coris.svg"
step() { echo "[$image] $1"; current=$1; }
trap "[ \$? -eq 0 ] || echo \"check-linux-packages: \$image: \$current failed\" >&2" EXIT
step install; pkg_install
step version; [ "$(coris --version)" = "coris $version" ]
step files; for f in $files; do [ -f "$f" ]; done
step order; pkg_order
step remove; pkg_remove
step removed; for f in $files; do [ ! -e "$f" ]; done
echo "[$image] OK"
'

run() {
  docker run --rm --platform linux/amd64 -v "$dir:/pkg:ro" \
    -e image="$1" -e version="$version" -e release="$release" \
    "$1" sh -euc "$2$steps"
}

run ubuntu:24.04 "$deb"
run debian:trixie "$deb"
run fedora:43 "$rpm"
echo "check-linux-packages: every package installs, runs and removes cleanly"
