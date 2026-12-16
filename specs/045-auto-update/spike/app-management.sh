#!/usr/bin/env bash
# T014a spike (045 research R8, R15). On macOS 13 or later, with a stand-in
# app (CorisSpike.app, never the real Coris.app):
#   (a) does codesign sign with the self-signed certificate, and is the
#       designated requirement `certificate leaf` rather than `cdhash`;
#   (b) can a helper copied out of the app rename /Applications/CorisSpike.app
#       and put the next version in place (allowed, a prompt, or EPERM);
#   (c) after the swap, does macOS ask again for ~/Documents.
#
# Usage: app-management.sh selfsigned [path/to/coris-cs.p12]
#        app-management.sh adhoc
# Run both, one after the other; each ends by removing what it made. The
# answers and the log go to results-<mode>.txt beside this script.

set -euo pipefail

mode=${1:?usage: app-management.sh selfsigned|adhoc [p12]}
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
app=/Applications/CorisSpike.app
staged_dir=/Applications/.coris-update-spike
support="$HOME/Library/Application Support/CorisSpike"
shared=/tmp/coris-spike
bundle_id=dev.coris.CorisSpike
results="$here/results-$mode.txt"
keychain=""
old_keychains=()

cleanup() {
    if [[ -f $results ]]; then
        {
            echo
            echo "## log"
            cat "$shared/spike.log" 2>/dev/null || echo "(no log)"
            echo "## left in /Applications"
            ls -d /Applications/CorisSpike.app* "$staged_dir"/* 2>/dev/null || echo "(nothing)"
        } >>"$results"
    fi
    rm -rf "${app:?}" "${app:?}.previous" "${staged_dir:?}" "${support:?}" "${shared:?}"
    tccutil reset All "$bundle_id" >/dev/null 2>&1 || true
    if [[ -n $keychain ]]; then
        security list-keychains -d user -s "${old_keychains[@]}"
        security delete-keychain "$keychain" || true
    fi
    rm -rf "${work:?}"
}
trap cleanup EXIT
trap 'echo "FAILED at line $LINENO: $BASH_COMMAND (exit $?)" | tee -a "$results"' ERR

ask() {
    local answer
    read -rp "$1 " answer
    printf '%s\n  -> %s\n' "$1" "$answer" >>"$results"
}

case $mode in
selfsigned)
    p12=${2:-$HOME/coris-cs.p12}
    read -rsp "Password of $p12: " password
    echo
    keychain="$work/spike.keychain-db"
    while IFS= read -r line; do
        old_keychains+=("$(echo "$line" | tr -d ' "')")
    done < <(security list-keychains -d user)
    security create-keychain -p spike "$keychain"
    security unlock-keychain -p spike "$keychain"
    security import "$p12" -k "$keychain" -P "$password" -T /usr/bin/codesign >/dev/null
    security set-key-partition-list -S apple-tool:,apple: -s -k spike "$keychain" >/dev/null
    security list-keychains -d user -s "$keychain" "${old_keychains[@]}"
    identity=$(security find-identity -p codesigning "$keychain" |
        awk '/Coris Code Signing/ { print $2; exit }')
    [[ -n $identity ]] || { echo "No 'Coris Code Signing' identity in $p12"; exit 1; }
    ;;
adhoc) identity=- ;;
*) echo "usage: app-management.sh selfsigned|adhoc [p12]"; exit 2 ;;
esac

{
    echo "# T014a spike, mode $mode, $(date)"
    sw_vers
    echo
} >"$results"

# Two versions of the stand-in app; each build has its own binary hash.
for v in 1 2; do
    bundle="$work/v$v/CorisSpike.app"
    mkdir -p "$bundle/Contents/MacOS"
    cc -O2 -DVERSION="\"$v\"" -o "$bundle/Contents/MacOS/CorisSpike" "$here/spike.c"
    cat >"$bundle/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>CorisSpike</string>
  <key>CFBundleIdentifier</key><string>$bundle_id</string>
  <key>CFBundleExecutable</key><string>CorisSpike</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$v.0</string>
  <key>CFBundleVersion</key><string>$v</string>
  <key>LSUIElement</key><true/>
</dict>
</plist>
PLIST
    echo "## (a) sign v$v with $identity" >>"$results"
    if codesign --force --sign "$identity" --identifier "$bundle_id" "$bundle" >>"$results" 2>&1; then
        echo "codesign: ok" >>"$results"
    else
        echo "codesign: FAILED" >>"$results"
        echo "codesign failed; see $results"
        exit 1
    fi
    codesign -d -r- "$bundle" 2>&1 | grep designated >>"$results" || true
done
echo >>"$results"

rm -rf "${app:?}" "${app:?}.previous" "${staged_dir:?}" "${support:?}" "${shared:?}"
mkdir -p "$shared"
tccutil reset All "$bundle_id" >/dev/null 2>&1 || true
ditto "$work/v1/CorisSpike.app" "$app"
mkdir -p "$staged_dir"
ditto "$work/v2/CorisSpike.app" "$staged_dir/CorisSpike.app"

echo
echo "Phase 1: v1 starts and reads ~/Documents. If macOS asks, press Allow."
open -W -n "$app" || true  # a fast exit makes -W fail with "No such process"
sleep 1
echo "## phase 1 (v1 first start)" >>"$results"
ask "Did macOS ask about the Documents folder? (y/n)"

echo
echo "Phase 2: v1 starts its helper, which swaps in v2 and starts it."
echo "Watch for any dialog (App Management, 'would like to modify apps', Documents)."
printf '%s\n%s\n' "$app" "$staged_dir/CorisSpike.app" >"$shared/next"
open -W -n "$app" || true  # a fast exit makes -W fail with "No such process"
sleep 8
echo "## phase 2 (swap by the helper)" >>"$results"
ask "Did a dialog appear? Describe it, or n:"
if [[ -d "$app.previous" ]]; then echo "swap: done" >>"$results"; else echo "swap: NOT done" >>"$results"; fi

echo
echo "Phase 3: v2 starts on its own (as after a quit) and reads ~/Documents."
open -W -n "$app" || true  # a fast exit makes -W fail with "No such process"
sleep 1
echo "## phase 3 (v2 first start of its own)" >>"$results"
ask "Did macOS ask about the Documents folder again? (y/n)"

echo
echo "Done. Results: $results"
cat "$results"
