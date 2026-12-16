# Implementation Plan: Linux .deb and .rpm packages

**Branch**: `feat/046-linux-packages` | **Date**: 2026-12-16 | **Spec**: [spec.md](./spec.md)

## Summary

The release workflow builds `coris-V-linux-x86_64.deb` and `.rpm` from the release binary with
nfpm (one `assets/linux/nfpm.yaml`), declaring the libraries the binary actually links and opens.
A script checks the binary's linked libraries and glibc level against what is declared, and a
second one installs each package in clean Ubuntu 24.04, Debian 13 and Fedora 43 containers before
the release is created. The Linux build moves to the pinned `ubuntu-24.04` runner so every Linux
asset needs at most glibc 2.39. No app code changes: a package install under `/usr` is already
announce-only (`045`).

## Technical Context

**Language/Version**: Bash scripts and GitHub Actions YAML; no Rust change.

**Primary Dependencies**: nfpm `v2.49.2`, CI only, pinned and checked by SHA-256 (research R1).
`binutils` (`readelf`, `objdump`) and Docker, already on the runner.

**Storage**: N/A

**Testing**: `scripts/check-linux-packages.sh` (container installs, research R5) in the release
workflow and locally; `scripts/verify-release.sh` requires the two names; the existing
`coris_workspace::updates::install` tests already cover `/usr/bin/coris` → `SystemPackage`.

**Target Platform**: Linux x86_64, Ubuntu 24.04+, Debian 13+, Fedora 40+.

**Project Type**: desktop app release packaging.

**Performance Goals**: N/A (adds about a minute to the Linux build job).

**Constraints**: glibc ≤ 2.39 (FR-012); nothing outside the package's listed files; no credentials.

**Scale/Scope**: 2 new assets per release; 3 new files, 4 changed files, docs.

## Constitution Check

| Principle | Status |
|---|---|
| I. Core crates do not depend on GPUI | No Rust change. Pass. |
| II. Core logic is tested | No new core behavior; the install classification for `/usr` is already tested. The packaging is checked by the container install script in CI. Pass. |
| III. Repository code is untrusted | Unaffected. The package's scripts only refresh desktop and icon caches. Pass. |
| IV. No credentials | No secret used for packaging; the existing signing step covers the new files. Pass. |
| V. Protocol types stay wrapped | N/A. |
| VI. Simplicity | One tool for both formats, no new crate, no Rust dependency, no marker file. Pass. |
| Platforms | Linux only; macOS untouched; no Windows impact. Pass. |

Re-checked after Phase 1: unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/046-linux-packages/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   └── linux-packages.md
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
assets/linux/nfpm.yaml                   # both packages: files, depends, recommends (new)
assets/linux/postinst.sh                 # refresh desktop and icon caches (new)
scripts/package-linux.sh                 # fetch nfpm, check the binary, build .deb and .rpm (new)
scripts/check-linux-packages.sh          # install/run/remove in clean containers (new)
scripts/verify-release.sh                # require and hash-check the .deb and .rpm
.github/workflows/release.yml            # ubuntu-24.04; package-linux.sh, check-linux-packages.sh
.github/workflows/cache-release.yml      # ubuntu-24.04 for the Linux row
README.md                                # Install › Linux: .deb, .rpm, AppImage, tarball; supported versions
docs/ARCHITECTURE.md                     # release assets, nfpm, build base
specs/045-auto-update/contracts/release-assets.md  # the .deb name
```

**Structure Decision**: packaging files next to the existing `assets/linux` launcher entry and
`AppRun`, scripts next to `package-appimage.sh` and `package-macos.sh`. The branch
`ci/linux-packages` is not merged; it is deleted after this feature lands.

## Complexity Tracking

None.
