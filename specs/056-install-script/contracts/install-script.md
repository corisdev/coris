# Contract: `install.sh`

Address: `https://corisdev.github.io/coris/install.sh` (source
`assets/site/install.sh`). Run as `curl -fsSL <address> | sh`. POSIX `sh`;
passes `shellcheck`.

## Inputs

| Variable | Values | Default |
|---|---|---|
| `CORIS_CHANNEL` | `stable`, `preview` | `stable` |
| `CORIS_BUNDLE` | path to a `coris-<v>-linux-x86_64.tar.gz` or `coris-<v>-macos-<arch>.zip`, with `SHA256SUMS.txt` in the same folder | unset: download |

## Steps (each failure stops with `coris install: <reason>` on stderr, exit 1)

1. System and processor: `Linux`/`x86_64`, `Darwin`/`arm64` or `x86_64`.
   Others: "unsupported system <os>/<arch>".
2. Download tool: `curl`, else `wget`; neither: "needs curl or wget".
3. Pre-checks: Linux, the home path has no `"`, `\`, `|`, `&`, newline;
   `~/.local/bin/coris` is absent or a link. macOS, `/Applications` writable.
4. Release (unless `CORIS_BUNDLE`): research R2. Version is the tag without `v`.
5. Download the asset and `SHA256SUMS.txt` into the temporary folder; check
   the asset's line (research R3): "checksum mismatch for <asset>".
6. Unpack; check `--version` is `coris <version>`.
7. Replace the program folder (research R4/R6), then the link, then (Linux)
   the launcher entry and `update-desktop-database` if present.
8. Print `Coris <version> installed in <folder>`; if
   `command -v coris` is not the link, print the line to add `~/.local/bin`
   to `PATH` for `$SHELL` (zsh, bash, fish; others the `sh` line).

A `trap` removes the temporary folder on every exit. Nothing outside the
temporary folder changes before step 7.

## Launcher entry after step 7 (Linux)

```ini
Exec="<home>/.local/coris.app/bin/coris" %F
Icon=<home>/.local/coris.app/share/icons/hicolor/scalable/apps/dev.coris.Coris.svg
```

All other lines are the tarball's entry unchanged.

## Removing Coris (README)

Linux: `rm -rf ~/.local/coris.app ~/.local/bin/coris ~/.local/share/applications/dev.coris.Coris.desktop`.
macOS: `rm -rf /Applications/Coris.app ~/.local/bin/coris`.
Settings and data are not removed.
