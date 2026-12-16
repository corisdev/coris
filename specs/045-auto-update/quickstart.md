# Quickstart: validating automatic updates (045)

## 1. One-time key setup (maintainer)

```sh
brew install minisign            # or: sudo apt install minisign
minisign -G -E -W -p assets/update/coris.pub -s ~/coris-update.key   # -E: ed25519, -W: no password
gh secret set MINISIGN_SECRET_KEY < ~/coris-update.key
git add assets/update/coris.pub
```

Code signing certificate for macOS (once; research R15):

```sh
cat > /tmp/coris-cs.cnf <<'CNF'
[req]
distinguished_name = dn
x509_extensions = ext
prompt = no
[dn]
CN = Coris Code Signing
[ext]
keyUsage = critical, digitalSignature
extendedKeyUsage = critical, codeSigning
basicConstraints = critical, CA:false
CNF
openssl req -x509 -newkey rsa:2048 -nodes -days 3650 -config /tmp/coris-cs.cnf \
  -keyout ~/coris-cs.key -out ~/coris-cs.crt
# -legacy: OpenSSL 3 (so macOS can import the .p12); with LibreSSL leave it out
openssl pkcs12 -export -legacy -inkey ~/coris-cs.key -in ~/coris-cs.crt -out ~/coris-cs.p12
base64 -i ~/coris-cs.p12 | gh secret set MACOS_SIGNING_P12
gh secret set MACOS_SIGNING_PASSWORD        # the export password typed above
```

Keep `~/coris-cs.p12` and its password somewhere safe (a password manager) and delete
`~/coris-cs.key`: a new certificate changes the app's
identity and makes macOS ask for its permissions again once.

The secret key files never go in the repository. The public key is built into the app; it
replaces the placeholder `UNSET` that `assets/update/coris.pub` holds until then (with the
placeholder no install can update itself, and the release workflow refuses to sign).

## 2. Core tests (no network, no window)

```sh
cargo test -p coris_workspace updates      # install kinds, verify, offer states, apply, helper
cargo test -p coris_settings               # updates.auto_check default and layering
```

The signed fixtures under `crates/coris_workspace/tests/fixtures/updates/` come from a throw-away
test key (`minisign -G -E -W -p test.pub -s test.key`; the secret half is not committed, rerun the
command to sign new fixtures); its public half is the one the tests pass to
`verify`. Expected: valid, wrong key, tampered list, tampered asset, asset not listed, older
signed comment, missing signature all behave as `contracts/release-assets.md` says.

## 3. Window tests

```sh
cargo test -p coris_ui update              # banner, General rows, Restart dialog, reopen
```

## 4. The gates

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## 5. End to end on a real release (once)

1. Install release `N` (macOS: drag `Coris.app` to `/Applications`; Linux: the AppImage in `~/Applications`).
2. Push tag `N+1`. Watch the run: sign → draft → verify → publish. Check the release is a
   draft until the verify job is green and that `gh release list` shows it afterwards.
3. Open the installed app. Within a minute Settings › General shows the download, then the
   banner "Coris N+1 is ready to install · Restart to update". Press it: the app returns at
   `N+1` with the same windows (Settings › General shows the version).
4. Repeat with `N+2` but quit instead of restarting: the next start is `N+2`.
5. Break it on purpose in a throw-away tag (a build that exits at once): the app restores the
   previous version and shows "Update to … failed"; the version is not offered again.
6. Turn "Install updates automatically" off, restart: no request is made until "Check now"
   (watch with `lsof -i` or a proxy), and a ready update is not applied at quit.
7. macOS 13 or later: note whether the swap needed the App Management permission (research R8),
   and that a folder permission given to `N` (open a project in `~/Documents`) is not asked
   again by `N+1`. `codesign -d -r- /Applications/Coris.app` shows `certificate leaf`, not
   `cdhash`.
8. Linux: open the AppImage on a current Ubuntu without `libfuse2` installed.
