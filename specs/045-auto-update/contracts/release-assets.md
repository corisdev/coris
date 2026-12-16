# Contract: what a release holds (045)

A release the app can install holds all of these, named for its version `V` (no leading `v`):

| Asset | Used by |
|---|---|
| `coris-V-macos-aarch64.zip`, `coris-V-macos-x86_64.zip` | macOS app update (a zip of `Coris.app`, made by `ditto -c -k --keepParent`) |
| `coris-V-linux-x86_64.AppImage` | Linux AppImage update |
| `coris-V-linux-x86_64.tar.gz`, `coris-V-linux-x86_64.deb`, `coris-V-linux-x86_64.rpm` | downloads by hand; never fetched by the app |
| `SHA256SUMS.txt` | one line per asset above (`<64 hex>␣␣<name>`), made by `shasum -a 256` |
| `SHA256SUMS.txt.minisig` | minisign signature of `SHA256SUMS.txt`; trusted comment exactly `coris vV` |

Tag `vV`; a tag with a `-` suffix is a pre-release (unchanged).

## What the app checks, in order

1. The release has the platform asset, `SHA256SUMS.txt` and `SHA256SUMS.txt.minisig`; else announce-only.
2. The signature verifies `SHA256SUMS.txt` with the built-in key (`assets/update/coris.pub`).
3. The signed comment equals `coris vV` for the offered version.
4. `SHA256SUMS.txt` has a line for the asset's exact name.
5. The SHA-256 of the downloaded file equals that line.

Any failure: the files are deleted, nothing is applied, the state is *Failed*. Steps 2–4 mark the
version as failed for good; a cut-off download or a failure of step 5 is tried again at the next
interval (data-model.md, `UpdateState`).

## What CI checks before publishing

`scripts/verify-release.sh <tag>` on the draft's downloaded assets: step 2–5 above with the
`minisign` tool and `sha256sum -c`, and that every name in the table exists. The draft is published
only if it passes.

## Key

Private: the repository secret `MINISIGN_SECRET_KEY` (a passwordless minisign secret key file).
Public: `assets/update/coris.pub`, built into the app. Rotation is out of scope (spec).
