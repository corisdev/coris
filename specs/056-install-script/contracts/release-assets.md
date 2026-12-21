# Contract: release assets (replaces the Linux rows of `045` contracts/release-assets.md)

| Asset | Content |
|---|---|
| `coris-<v>-macos-aarch64.zip`, `coris-<v>-macos-x86_64.zip` | unchanged |
| `coris-<v>-linux-x86_64.tar.gz` | one folder `coris.app/` (below) |
| `SHA256SUMS.txt`, `SHA256SUMS.txt.minisig` | unchanged; lines for the three files above |

Not published any more: `coris-<v>-linux-x86_64.AppImage`, `.deb`, `.rpm`.

## Linux tarball

```text
coris.app/
├── bin/coris                                              0755
├── share/applications/dev.coris.Coris.desktop             0644 (Exec=coris %F, Icon=dev.coris.Coris)
├── share/icons/hicolor/scalable/apps/dev.coris.Coris.svg  0644
├── LICENSE
└── README.md
```

`scripts/verify-release.sh` requires exactly these release files and lines.
`scripts/check-install.sh <version> <dist>` installs the tarball with
`install.sh` in clean `ubuntu:24.04` and `fedora:43` containers as a non-root
user and fails the release job when any check of contracts/install-script.md
fails.
