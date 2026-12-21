#!/usr/bin/env bash
# Installs, runs and removes the .deb and .rpm in clean containers of the
# oldest supported releases (046 research R5, contracts/linux-packages.md),
# and checks the repository source each package adds once (054 research R6,
# R7). Once the source is added it points at the live site, so later steps
# use dpkg and rpm directly and never read the repositories.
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
# The channel the package's source names (054 R6).
case "$version" in
  *-*) channel=preview ;;
  *) channel=stable ;;
esac

# Each format defines pkg_install, pkg_order, pkg_signed, pkg_reinstall,
# pkg_remove and pkg_purge, and its own files and source; the container gets
# image, version, release and channel from the environment. Recommended packages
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
pkg_signed() { :; }
pkg_reinstall() { dpkg -i "/pkg/coris-$version-linux-x86_64.deb" >/dev/null; }
# apt remove keeps the source, as it keeps configuration files; purge deletes it.
pkg_remove() {
  apt-get remove -y -qq coris >/dev/null
  [ -f "$source" ]
}
pkg_purge() { apt-get purge -y -qq coris >/dev/null; }
source=/etc/apt/sources.list.d/coris.sources
own="/usr/share/coris/coris.sources /usr/share/keyrings/coris-archive-keyring.asc"
'

rpm='
pkg_install() {
  dnf install -y -q --setopt=install_weak_deps=False "/pkg/coris-$version-linux-x86_64.rpm" >/dev/null
}
pkg_order() {
  built=$(rpm -q --qf "%{VERSION}" coris)
  [ "$version" = "$release" ] || case "$built" in *~*) ;; *) false ;; esac
}
pkg_signed() {
  rpm --import /etc/pki/rpm-gpg/RPM-GPG-KEY-coris
  rpm -K "/pkg/coris-$version-linux-x86_64.rpm" | grep -q "signatures OK"
}
pkg_reinstall() { rpm -U --replacepkgs --quiet "/pkg/coris-$version-linux-x86_64.rpm"; }
pkg_remove() { :; }
pkg_purge() { rpm -e coris; }
source=/etc/yum.repos.d/coris.repo
own="/usr/share/coris/coris.repo /etc/pki/rpm-gpg/RPM-GPG-KEY-coris"
'

steps='
marker=/var/lib/coris/repository-added
files="/usr/bin/coris /usr/share/applications/dev.coris.Coris.desktop /usr/share/icons/hicolor/scalable/apps/dev.coris.Coris.svg $own"
step() { echo "[$image] $1"; current=$1; }
trap "[ \$? -eq 0 ] || echo \"check-linux-packages: \$image: \$current failed\" >&2" EXIT
step install; pkg_install
step version; [ "$(coris --version)" = "coris $version" ]
step files; for f in $files; do [ -f "$f" ]; done
step source; [ -f "$source" ] && [ -f "$marker" ] && grep -q "$channel" "$source"
step order; pkg_order
step signature; pkg_signed
step "source removed by the user stays removed"; rm "$source"; pkg_reinstall; [ ! -e "$source" ]
step remove; cp "${own%% *}" "$source"; pkg_remove
step purge; pkg_purge
step removed; for f in $files $source $marker; do [ ! -e "$f" ]; done
echo "[$image] OK"
'

run() {
  docker run --rm --platform linux/amd64 -v "$dir:/pkg:ro" \
    -e image="$1" -e version="$version" -e release="$release" -e channel="$channel" \
    "$1" sh -euc "$2$steps"
}

run ubuntu:24.04 "$deb"
run debian:trixie "$deb"
run fedora:43 "$rpm"
echo "check-linux-packages: every package installs, runs and removes cleanly"
