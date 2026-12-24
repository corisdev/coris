#!/bin/sh
# Installs the newest Coris release on Linux x86_64 or macOS
# (specs/056-install-script/contracts/install-script.md):
#
#   curl -fsSL https://shoaldev.github.io/coris/install.sh | sh
#
# Linux: ~/.local/coris.app, the link ~/.local/bin/coris and a launcher entry
# in ~/.local/share/applications; no root, nothing outside your home.
# macOS: /Applications/Coris.app and the link ~/.local/bin/coris.
# The download is checked against the release's SHA256SUMS.txt before
# anything changes; no shell file is edited.
#
# CORIS_CHANNEL=stable (default) or preview (pre-releases too).
# CORIS_BUNDLE=<file>: install that tarball or zip instead of downloading;
# SHA256SUMS.txt must be beside it.
set -eu

repo=shoaldev/coris

fail() {
  printf 'coris install: %s\n' "$1" >&2
  exit 1
}

channel=${CORIS_CHANNEL:-stable}
case $channel in
  stable | preview) ;;
  *) fail "unknown channel '$channel'; use CORIS_CHANNEL=stable or CORIS_CHANNEL=preview" ;;
esac

os=$(uname -s)
arch=$(uname -m)
case "$os/$arch" in
  Linux/x86_64 | Linux/amd64) platform=linux arch=x86_64 ;;
  Darwin/arm64 | Darwin/aarch64) platform=macos arch=aarch64 ;;
  Darwin/x86_64)
    platform=macos
    # A shell under Rosetta on Apple silicon still gets the native app.
    if [ "$(sysctl -n hw.optional.arm64 2>/dev/null || true)" = 1 ]; then arch=aarch64; fi
    ;;
  *) fail "unsupported system $os/$arch; Coris runs on Linux x86_64 and macOS" ;;
esac

asset_name() {
  if [ "$platform" = linux ]; then
    echo "coris-$1-linux-x86_64.tar.gz"
  else
    echo "coris-$1-macos-$arch.zip"
  fi
}

link=$HOME/.local/bin/coris
if [ -e "$link" ] && [ ! -L "$link" ]; then
  fail "$link exists and is not a link; move it away and run again"
fi
if [ "$platform" = linux ]; then
  # The launcher entry and sed below take the path as it is.
  nl='
'
  case $HOME in
    *'"'* | *\\* | *'|'* | *'&'* | *"$nl"*)
      fail "your home folder path ($HOME) holds a character a launcher entry cannot use"
      ;;
  esac
  folder=$HOME/.local/coris.app
  mkdir -p "$HOME/.local"
  tmp=$(mktemp -d "$HOME/.local/.coris-install-XXXXXX")
else
  folder=/Applications/Coris.app
  [ -w /Applications ] || fail "cannot write /Applications; ask an administrator or install the zip by hand"
  tmp=$(mktemp -d "${TMPDIR:-/tmp}/coris-install-XXXXXX")
fi
trap 'rm -rf "$tmp"' EXIT
trap 'exit 1' HUP INT TERM

if [ -n "${CORIS_BUNDLE:-}" ]; then
  [ -f "$CORIS_BUNDLE" ] || fail "CORIS_BUNDLE is not a file: $CORIS_BUNDLE"
  asset=$(basename "$CORIS_BUNDLE")
  version=${asset#coris-}
  version=${version%-linux-x86_64.tar.gz}
  version=${version%-macos-"$arch".zip}
  [ "$asset" = "$(asset_name "$version")" ] || fail "CORIS_BUNDLE is not a Coris release for this system: $asset"
  cp "$CORIS_BUNDLE" "$tmp/$asset"
  sums=$(dirname "$CORIS_BUNDLE")/SHA256SUMS.txt
  [ -f "$sums" ] || fail "no SHA256SUMS.txt beside $CORIS_BUNDLE"
  cp "$sums" "$tmp/SHA256SUMS.txt"
else
  if command -v curl >/dev/null 2>&1; then
    download() { curl --proto '=https' --tlsv1.2 -fsSL -o "$2" "$1"; }
  elif command -v wget >/dev/null 2>&1; then
    download() { wget --https-only -q -O "$2" "$1"; }
  else
    fail "needs curl or wget"
  fi
  api=https://api.github.com/repos/$repo
  if [ "$channel" = stable ]; then
    download "$api/releases/latest" "$tmp/release.json" \
      || fail "could not find a Stable release (there may be none yet); try CORIS_CHANNEL=preview"
  else
    download "$api/releases?per_page=1" "$tmp/release.json" \
      || fail "could not read the release list from GitHub"
  fi
  tag=$(sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p' "$tmp/release.json" | head -n 1)
  [ -n "$tag" ] || fail "no release found on the $channel channel"
  version=${tag#v}
  asset=$(asset_name "$version")
  base=https://github.com/$repo/releases/download/$tag
  printf 'Downloading Coris %s…\n' "$version"
  download "$base/$asset" "$tmp/$asset" || fail "could not download $asset"
  download "$base/SHA256SUMS.txt" "$tmp/SHA256SUMS.txt" || fail "could not download SHA256SUMS.txt"
fi

if command -v sha256sum >/dev/null 2>&1; then
  sum=$(sha256sum "$tmp/$asset" | cut -d ' ' -f 1)
else
  sum=$(shasum -a 256 "$tmp/$asset" | cut -d ' ' -f 1)
fi
grep -Fqx "$sum  $asset" "$tmp/SHA256SUMS.txt" || fail "checksum mismatch for $asset"

mkdir "$tmp/unpacked"
if [ "$platform" = linux ]; then
  tar -xzf "$tmp/$asset" -C "$tmp/unpacked" || fail "could not unpack $asset"
  new=$tmp/unpacked/coris.app
  program=bin/coris
else
  ditto -x -k "$tmp/$asset" "$tmp/unpacked" || fail "could not unpack $asset"
  new=$tmp/unpacked/Coris.app
  program=Contents/MacOS/coris
fi
[ -x "$new/$program" ] || fail "$asset holds no $program"
# In a Coris terminal CORIS_EXE hands the command over to the running Coris.
reported=$(unset CORIS_EXE; "$new/$program" --version 2>/dev/null || true)
[ "$reported" = "coris $version" ] || fail "the downloaded program reports '$reported', not 'coris $version'"

# The previous copy is moved aside and put back if the new one cannot be
# moved in; the app's updater uses the same .previous name (056 research R4).
previous=$folder.previous
rm -rf "$previous"
if [ -e "$folder" ]; then
  mv "$folder" "$previous" || fail "could not move $folder aside"
fi
if ! mv "$new" "$folder"; then
  rm -rf "$folder"
  if [ -e "$previous" ]; then mv "$previous" "$folder"; fi
  fail "could not put Coris in $folder"
fi
rm -rf "$previous"

mkdir -p "$HOME/.local/bin"
ln -sfn "$folder/$program" "$link"

if [ "$platform" = linux ]; then
  apps=$HOME/.local/share/applications
  entry=$apps/dev.shoal.Coris.desktop
  mkdir -p "$apps"
  sed -e "s|^Exec=coris |Exec=\"$folder/bin/coris\" |" \
    -e "s|^Icon=dev\.shoal\.Coris\$|Icon=$folder/share/icons/hicolor/scalable/apps/dev.shoal.Coris.svg|" \
    "$folder/share/applications/dev.shoal.Coris.desktop" >"$entry.tmp"
  mv "$entry.tmp" "$entry"
  # The entry's name up to 0.1.0-alpha.23.
  rm -f "$apps/dev.coris.Coris.desktop"
  if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q "$apps" 2>/dev/null || true
  fi
fi

printf 'Coris %s (%s) installed in %s\n' "$version" "$channel" "$folder"
if [ "$channel" = preview ]; then
  echo "Later updates follow the channel chosen in Coris: Settings › General › Updates."
fi
if [ "$(command -v coris 2>/dev/null || true)" != "$link" ]; then
  case ${SHELL:-} in
    */zsh) line="echo 'export PATH=\"\$HOME/.local/bin:\$PATH\"' >> ~/.zshrc" ;;
    */bash) line="echo 'export PATH=\"\$HOME/.local/bin:\$PATH\"' >> ~/.bashrc" ;;
    */fish) line="fish_add_path -U ~/.local/bin" ;;
    *) line="export PATH=\"\$HOME/.local/bin:\$PATH\"" ;;
  esac
  printf '\nTo start Coris with "coris" in a terminal, add ~/.local/bin to your PATH:\n  %s\n' "$line"
fi
