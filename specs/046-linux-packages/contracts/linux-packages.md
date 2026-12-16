# Contract: Linux packages in a release (046)

Extends `specs/045-auto-update/contracts/release-assets.md`. For version `V` (no leading `v`):

| Asset | Install | Updates |
|---|---|---|
| `coris-V-linux-x86_64.AppImage` | `chmod +x`, run | itself (`045`) |
| `coris-V-linux-x86_64.deb` | `sudo apt install ./coris-V-linux-x86_64.deb` | announced; install the newer file |
| `coris-V-linux-x86_64.rpm` | `sudo dnf install ./coris-V-linux-x86_64.rpm` | announced; install the newer file |
| `coris-V-linux-x86_64.tar.gz` | unpack, run `./coris` | announced |

All four are lines of `SHA256SUMS.txt`; `scripts/verify-release.sh` fails when any is missing or
does not match.

## Scripts

`scripts/package-linux.sh <target-triple> <version> <out-dir>`
- Downloads nfpm (pinned, SHA-256 checked) into a temporary folder.
- Fails with `package-linux: <soname> is linked but not declared` for an undeclared `NEEDED`
  entry, and `package-linux: needs GLIBC_x.y, packages declare 2.39` for a newer glibc.
- Writes `<out-dir>/coris-<version>-linux-x86_64.deb` and `.rpm`; prints both paths.

`scripts/check-linux-packages.sh <version> <dir>`
- For `ubuntu:24.04`, `debian:trixie` (the `.deb`) and `fedora:43` (the `.rpm`): install from
  `<dir>`, check `coris --version` prints `<version>`, check the three files of `data-model.md`,
  remove, check they are gone. In `debian:trixie`, check that the package version sorts below the
  version without its pre-release suffix when it has one.
- Exits non-zero naming the image and the step that failed. Needs Docker.

## Coris at run time

Unchanged: `/usr/bin/coris` is `InstallKind::Announce(AnnounceReason::SystemPackage)` (`045`
FR-001); the banner says "Coris X is available · Release notes · ×".
