#!/usr/bin/env bash
# Wraps a built coris binary in Coris.app and zips it.
# Usage: scripts/package-macos.sh <target-triple> <version> <out-dir>
# With CORIS_SIGN_IDENTITY set (the release workflow: the SHA-1 of the
# self-signed Coris certificate) the app is signed with it, so every release
# keeps the same identity and macOS keeps its permissions across updates
# (045 research R15); otherwise it is signed ad hoc. Neither is a Developer
# ID and the app is not notarized: Gatekeeper still asks once, but the bundle
# is consistent, so macOS does not call it damaged.
set -euo pipefail

target=${1:?target}
version=${2:?version}
out=${3:?out dir}
root="$(git rev-parse --show-toplevel)"
bin="$root/target/$target/release/coris"
arch=${target%%-*}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
app="$work/Coris.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/coris"

# App icon from the brand SVG (rsvg-convert: `brew install librsvg`).
command -v rsvg-convert >/dev/null || { echo "rsvg-convert is missing: the app would have no icon" >&2; exit 1; }
set_dir="$work/Coris.iconset"
mkdir "$set_dir"
for size in 16 32 128 256 512; do
  rsvg-convert -w $size -h $size "$root/assets/brand/coris-app-icon.svg" -o "$set_dir/icon_${size}x${size}.png"
  rsvg-convert -w $((size * 2)) -h $((size * 2)) "$root/assets/brand/coris-app-icon.svg" -o "$set_dir/icon_${size}x${size}@2x.png"
done
iconutil -c icns "$set_dir" -o "$app/Contents/Resources/Coris.icns"

short_version=${version%%-*}
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Coris</string>
  <key>CFBundleDisplayName</key><string>Coris</string>
  <key>CFBundleIdentifier</key><string>dev.coris.Coris</string>
  <key>CFBundleExecutable</key><string>coris</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$short_version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>CFBundleIconFile</key><string>Coris</string>
</dict>
</plist>
PLIST

# One signature over the whole bundle, after its last change.
codesign --force --deep --sign "${CORIS_SIGN_IDENTITY:--}" "$app"
codesign --verify --deep --strict "$app"

mkdir -p "$out"
zip_name="coris-$version-macos-$arch.zip"
ditto -c -k --keepParent "$app" "$out/$zip_name"
echo "$out/$zip_name"
