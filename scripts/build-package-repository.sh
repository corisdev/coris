#!/usr/bin/env bash
# Builds the Coris package repository site from the published GitHub
# releases (054 research R3, R5, contracts/package-repository.md): a signed
# apt repository and a signed dnf repository, each with the channels Stable
# (the 3 newest final releases) and Preview (the 3 newest releases).
# A release is used only if its .deb and .rpm match its SHA256SUMS.txt, whose
# minisign signature checks with assets/update/coris.pub, and its .rpm is
# signed with the package key; older releases are left out.
# Usage: scripts/build-package-repository.sh <out-dir>
# Needs GH_TOKEN, GH_REPO and PACKAGE_SIGNING_KEY (scripts/package-key.sh,
# which also reads PACKAGE_KEYRING), and gh, gpg, minisign, rpm, rpmkeys,
# apt-ftparchive and createrepo_c. <out-dir> must not exist; it is written
# only when everything succeeded.
set -euo pipefail

out=${1:?out dir}
root="$(git rev-parse --show-toplevel)"
keyring=${PACKAGE_KEYRING:-$root/assets/linux/coris-archive-keyring.asc}
update_key="$root/assets/update/coris.pub"
keep=3
max_bytes=$((500 * 1000 * 1000))

fail() {
  echo "build-package-repository: $1" >&2
  exit 1
}

[ ! -e "$out" ] || fail "$out already exists"
for tool in gh gpg minisign rpm rpmkeys apt-ftparchive createrepo_c; do
  command -v "$tool" >/dev/null || fail "$tool is not installed"
done

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export GNUPGHOME="$work/gnupg"
mkdir -m 700 "$GNUPGHOME"
fpr=$("$root/scripts/package-key.sh")
rpmdb="$work/rpmdb"
mkdir "$rpmdb"
rpm --dbpath "$rpmdb" --initdb
rpmkeys --dbpath "$rpmdb" --import "$keyring"

# Release versions newest first; `~` makes a pre-release sort before its
# final release, as in the packages (046 FR-004).
gh release list --exclude-drafts --limit 200 --json tagName,publishedAt \
  --jq '.[] | "\(.tagName) \(.publishedAt)"' > "$work/releases"
sed 's/^v//; s/-/~/' "$work/releases" | sort -r -V -k1,1 | sed 's/~/-/' > "$work/sorted"

# Checks one release's Linux packages and prints the folder they are in.
# Returns 1 when the release is not eligible (missing files, or an .rpm not
# signed with the key) and 2 when a check fails, which stops the build. The
# caller's `if` turns `set -e` off here, so every step checks its status.
eligible() {
  local tag=$1 version=${1#v} dir="$work/releases.d/$1"
  local deb="coris-$version-linux-x86_64.deb" rpm="coris-$version-linux-x86_64.rpm"
  local names comment
  bad() { echo "build-package-repository: $tag: $1" >&2; }
  names=$(gh release view "$tag" --json assets --jq '.assets[].name') || { bad "could not list the assets"; return 2; }
  for name in "$deb" "$rpm" SHA256SUMS.txt SHA256SUMS.txt.minisig; do
    grep -qx "$name" <<< "$names" || return 1
  done
  mkdir -p "$dir" || return 2
  gh release download "$tag" --dir "$dir" -p "$deb" -p "$rpm" \
    -p SHA256SUMS.txt -p SHA256SUMS.txt.minisig >&2 || { bad "download failed"; return 2; }
  minisign -V -q -p "$update_key" -m "$dir/SHA256SUMS.txt" -x "$dir/SHA256SUMS.txt.minisig" \
    || { bad "SHA256SUMS.txt is not signed with assets/update/coris.pub"; return 2; }
  comment=$(sed -n 's/^trusted comment: //p' "$dir/SHA256SUMS.txt.minisig")
  [ "$comment" = "coris v$version" ] || { bad "the signed comment does not name v$version"; return 2; }
  grep -E "^[0-9a-f]{64}  ($deb|$rpm)\$" "$dir/SHA256SUMS.txt" > "$dir/checked.txt"
  [ "$(wc -l < "$dir/checked.txt")" -eq 2 ] || { bad "SHA256SUMS.txt does not list both packages"; return 2; }
  (cd "$dir" && sha256sum -c --strict --quiet checked.txt) || { bad "a package does not match SHA256SUMS.txt"; return 2; }
  grep -q "signatures OK" <<< "$(rpmkeys --dbpath "$rpmdb" -K "$dir/$rpm" 2>&1)" || return 1
  echo "$dir"
}

# The selection (data-model.md "Eligible release"): tag, published time,
# folder, per channel.
: > "$work/preview"
: > "$work/stable"
while read -r version published; do
  previews=$(wc -l < "$work/preview")
  stables=$(wc -l < "$work/stable")
  [ "$previews" -lt "$keep" ] || [ "$stables" -lt "$keep" ] || break
  final=$([[ $version == *-* ]] && echo no || echo yes)
  [ "$previews" -lt "$keep" ] || [ "$final" = yes ] || continue
  if dir=$(eligible "v$version"); then
    :
  else
    [ $? -eq 1 ] || exit 1
    echo "build-package-repository: v$version is left out (no packages signed with the key)" >&2
    continue
  fi
  [ "$previews" -lt "$keep" ] && echo "$version $published $dir" >> "$work/preview"
  if [ "$final" = yes ] && [ "$stables" -lt "$keep" ]; then
    echo "$version $published $dir" >> "$work/stable"
  fi
done < "$work/sorted"

[ -s "$work/preview" ] || fail "no release is eligible"
for channel in stable preview; do
  echo "build-package-repository: $channel keeps $(cut -d' ' -f1 "$work/$channel" | tr '\n' ' ')"
done

site="$work/site"
mkdir -p "$site/apt/pool/main/c/coris" "$site/rpm"
cp "$keyring" "$site/coris-archive-keyring.asc"
cp "$root/assets/linux/index.html" "$site/"

# apt: one pool, one index per channel (research R5).
sort -u -k1,1 "$work/preview" "$work/stable" | while read -r version _ dir; do
  cp "$dir/coris-$version-linux-x86_64.deb" "$site/apt/pool/main/c/coris/"
done
(cd "$site/apt" && apt-ftparchive packages pool) > "$work/Packages.all"
for channel in stable preview; do
  [ -s "$work/$channel" ] || continue
  dists="$site/apt/dists/$channel"
  binary="$dists/main/binary-amd64"
  mkdir -p "$binary"
  files=$(cut -d' ' -f1 "$work/$channel" | sed 's|.*|pool/main/c/coris/coris-&-linux-x86_64.deb|')
  # Keep the stanzas of this channel's files.
  awk -v files="$files" '
    BEGIN { RS = ""; ORS = "\n\n"; n = split(files, f, "\n"); for (i = 1; i <= n; i++) keep["Filename: " f[i]] = 1 }
    { n = split($0, lines, "\n"); for (i = 1; i <= n; i++) if (lines[i] in keep) { print; next } }' \
    "$work/Packages.all" > "$binary/Packages"
  gzip -9nc "$binary/Packages" > "$binary/Packages.gz"
  published=$(head -n 1 "$work/$channel" | cut -d' ' -f2)
  date=$(date -u -d "$published" '+%a, %d %b %Y %H:%M:%S UTC')
  (cd "$dists" && apt-ftparchive \
    -o APT::FTPArchive::Release::Origin=Coris \
    -o APT::FTPArchive::Release::Label=Coris \
    -o APT::FTPArchive::Release::Suite="$channel" \
    -o APT::FTPArchive::Release::Codename="$channel" \
    -o APT::FTPArchive::Release::Components=main \
    -o APT::FTPArchive::Release::Architectures=amd64 \
    release .) > "$work/Release"
  sed "s/^Date: .*/Date: $date/" "$work/Release" | awk '{ print } /^Architectures:/ { print "Acquire-By-Hash: yes" }' > "$dists/Release"
  # By-hash copies, so a client never mixes a new Release with an old index
  # while the CDN catches up.
  mkdir -p "$binary/by-hash/SHA256"
  for file in Packages Packages.gz; do
    cp "$binary/$file" "$binary/by-hash/SHA256/$(sha256sum "$binary/$file" | cut -d' ' -f1)"
  done
  gpg --batch --yes --local-user "$fpr" --clearsign -o "$dists/InRelease" "$dists/Release"
  gpg --batch --yes --local-user "$fpr" --armor --detach-sign -o "$dists/Release.gpg" "$dists/Release"
done

# dnf: one folder per channel, with its signed metadata.
for channel in stable preview; do
  [ -s "$work/$channel" ] || continue
  repo="$site/rpm/$channel"
  mkdir -p "$repo"
  while read -r version _ dir; do
    cp "$dir/coris-$version-linux-x86_64.rpm" "$repo/"
  done < "$work/$channel"
  revision=$(date -u -d "$(head -n 1 "$work/$channel" | cut -d' ' -f2)" +%s)
  createrepo_c --quiet --unique-md-filenames --revision "$revision" --set-timestamp-to-revision "$repo"
  gpg --batch --yes --local-user "$fpr" --armor --detach-sign \
    -o "$repo/repodata/repomd.xml.asc" "$repo/repodata/repomd.xml"
  sed "s/@CHANNEL@/$channel/g" "$root/assets/linux/coris.repo" > "$site/rpm/coris-$channel.repo"
done

size=$(du -sb "$site" | cut -f1)
[ "$size" -le "$max_bytes" ] || fail "the site is $size bytes, over $max_bytes"

mv "$site" "$out"
echo "build-package-repository: $out ($size bytes)"
