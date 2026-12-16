#!/usr/bin/env bash
# Wraps a built coris binary in an AppImage (x86_64), the Linux download that
# updates itself (045 research R9).
# Usage: scripts/package-appimage.sh <target-triple> <version> <out-dir>
# appimagetool and the static type 2 runtime are pinned releases checked by
# SHA-256; the runtime needs no libfuse2 on the user's machine.
set -euo pipefail

target=${1:?target}
version=${2:?version}
out=${3:?out dir}
root="$(git rev-parse --show-toplevel)"
bin="$root/target/$target/release/coris"

tool_url="https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage"
tool_sha256="ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0"
runtime_url="https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64"
runtime_sha256="2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
tools="$work/tools"
mkdir "$tools"
curl -fsSL --proto '=https' -o "$tools/appimagetool" "$tool_url"
curl -fsSL --proto '=https' -o "$tools/runtime" "$runtime_url"
(
  cd "$tools"
  printf '%s  appimagetool\n%s  runtime\n' "$tool_sha256" "$runtime_sha256" | sha256sum -c -
)
chmod +x "$tools/appimagetool"

app="$work/Coris.AppDir"
mkdir -p "$app/usr/bin"
cp "$bin" "$app/usr/bin/coris"
install -m 755 "$root/assets/linux/AppRun" "$app/AppRun"
cp "$root/assets/linux/dev.coris.Coris.desktop" "$app/"
cp "$root/assets/brand/coris-app-icon.svg" "$app/dev.coris.Coris.svg"
ln -s dev.coris.Coris.svg "$app/.DirIcon"

mkdir -p "$out"
image="$out/coris-$version-linux-x86_64.AppImage"
# --appimage-extract-and-run: the runner needs no FUSE.
ARCH=x86_64 "$tools/appimagetool" --appimage-extract-and-run \
  --runtime-file "$tools/runtime" --no-appstream "$app" "$image"
chmod 755 "$image"
echo "$image"
