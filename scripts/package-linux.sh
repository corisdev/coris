#!/usr/bin/env bash
# Builds the .deb and .rpm of an already built coris binary with nfpm, from
# assets/linux/nfpm.yaml (046 research R1).
# Usage: scripts/package-linux.sh <target-triple> <version> <out-dir>
# Before packaging it refuses a binary that links a library the packages do
# not declare, or that needs a newer glibc than they declare (046 R2, FR-012).
# nfpm is a pinned release checked by SHA-256.
# The packages carry the repository key and the source of their channel, and
# the .rpm is signed: PACKAGE_SIGNING_KEY must hold the key of
# assets/linux/coris-archive-keyring.asc (054 research R4, R6;
# scripts/package-key.sh, which also reads PACKAGE_KEYRING).
set -euo pipefail

target=${1:?target}
version=${2:?version}
out=${3:?out dir}
root="$(git rev-parse --show-toplevel)"
bin="$root/target/$target/release/coris"

nfpm_url="https://github.com/goreleaser/nfpm/releases/download/v2.49.2/nfpm_2.49.2_Linux_x86_64.tar.gz"
nfpm_sha256="494554fc9105c0bcea5c5e8e6cb9b4ac155ff5b22f27501c9e9e8d8803ca1c15"

# The linked libraries the packages declare (assets/linux/nfpm.yaml), and the
# glibc they ask for.
declared="libc.so.6 libm.so.6 ld-linux-x86-64.so.2 libgcc_s.so.1 libz.so.1 libxcb.so.1 libxkbcommon.so.0 libxkbcommon-x11.so.0"
glibc_max="2.39"

fail() {
  echo "package-linux: $1" >&2
  exit 1
}

[ -f "$bin" ] || fail "no binary at $bin"

for lib in $(readelf -d "$bin" | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p'); do
  case " $declared " in
    *" $lib "*) ;;
    *) fail "$lib is linked but not declared" ;;
  esac
done

needs=$(objdump -T "$bin" | grep -o 'GLIBC_[0-9][0-9.]*' | sed 's/GLIBC_//' | sort -uV | tail -n 1)
if [ "$(printf '%s\n%s\n' "$needs" "$glibc_max" | sort -V | tail -n 1)" != "$glibc_max" ]; then
  fail "needs GLIBC_$needs, packages declare $glibc_max"
fi

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

export GNUPGHOME="$work/gnupg"
mkdir -m 700 "$GNUPGHOME"
fpr=$("$root/scripts/package-key.sh")
export CORIS_SIGNING_KEY_FILE="$work/signing-key.asc"
(umask 077; gpg --batch --armor --export-secret-keys "$fpr" > "$CORIS_SIGNING_KEY_FILE")
curl -fsSL --proto '=https' -o "$work/nfpm.tar.gz" "$nfpm_url"
(
  cd "$work"
  printf '%s  nfpm.tar.gz\n' "$nfpm_sha256" | sha256sum -c -
  tar -xzf nfpm.tar.gz nfpm
)

# The files under the names assets/linux/nfpm.yaml reads.
stage="$work/stage"
mkdir "$stage"
cp "$bin" "$stage/coris"
cp "$root/assets/linux/dev.coris.Coris.desktop" "$root/assets/linux/postinst.sh" \
  "$root/assets/linux/postremove.sh" "$root/LICENSE" "$stage/"
cp "$root/assets/brand/coris-app-icon.svg" "$stage/dev.coris.Coris.svg"
cp "${PACKAGE_KEYRING:-$root/assets/linux/coris-archive-keyring.asc}" "$stage/coris-archive-keyring.asc"
# A pre-release package joins Preview, a final one Stable.
case "$version" in
  *-*) channel=preview ;;
  *) channel=stable ;;
esac
for source in coris.sources coris.repo; do
  sed "s/@CHANNEL@/$channel/g" "$root/assets/linux/$source" > "$stage/$source"
done

mkdir -p "$out"
out=$(cd "$out" && pwd)
cd "$stage"
for packager in deb rpm; do
  file="$out/coris-$version-linux-x86_64.$packager"
  CORIS_VERSION="$version" \
    "$work/nfpm" package --config "$root/assets/linux/nfpm.yaml" --packager "$packager" --target "$file" >&2
  echo "$file"
done
