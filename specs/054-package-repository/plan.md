# Implementation Plan: apt and dnf repository for the Linux packages

**Branch**: `ci/054-package-repository` | **Date**: 2026-12-21 | **Spec**: [spec.md](./spec.md)

## Summary

A new workflow on `main`, started by the release workflow after a release is published, builds a signed apt repository (`apt-ftparchive`, `InRelease`) and a signed dnf repository (`createrepo_c`, `repomd.xml.asc`) from the `.deb`/`.rpm` of the newest published releases (3 per channel, Stable and Preview), checks them by installing from the built site in clean containers, and deploys the site to GitHub Pages ($0). The `.rpm` is signed at build time; every `.deb`/`.rpm` ships the public key and a source template, and adds the Coris source once on install, so installing one downloaded package is enough for later `apt upgrade` / `dnf upgrade`. In the app, a package install stays announce-only; its Updates hint names `sudo apt upgrade` / `sudo dnf upgrade` when the Coris source exists.

## Technical Context

**Language/Version**: Bash and GitHub Actions YAML; Rust 2024 (pinned toolchain) for the hint (R9).

**Primary Dependencies**: CI only — `apt-utils` (`apt-ftparchive`), `createrepo-c`, `gnupg` from the pinned `ubuntu-24.04` runner; nfpm `v2.49.2` (`046`, now also signing the `.rpm`); `actions/upload-pages-artifact`, `actions/deploy-pages`. No Rust dependency.

**Storage**: GitHub Pages site (≤ 500 MB); on systems, the source file and a marker under `/var/lib/coris` (research R6).

**Testing**: `scripts/check-linux-packages.sh` (source, key, marker, purge; Docker); new `scripts/check-package-repository.sh` (install from the built site with signature checks, Docker); live `gpgv` check after deploy; Rust unit tests for `UpdateCommand` in `coris_workspace::updates::install` and a `coris_ui` test for the hint.

**Target Platform**: Linux x86_64, Ubuntu 24.04+, Debian 13+, Fedora 40+ (`046`).

**Project Type**: desktop app release infrastructure, plus one hint text.

**Performance Goals**: a published release is offered by the repository within 30 minutes (SC-002); the repository workflow takes about 10 minutes.

**Constraints**: Pages site ≤ 1 GB (we stay ≤ 500 MB); no binaries in git; the private key only in a secret; package scripts never use the network; Coris runs nothing for a package install.

**Scale/Scope**: 1 workflow, 2 scripts, 5 asset files new; `release.yml`, `package-linux.sh`, `check-linux-packages.sh`, `nfpm.yaml`, `postinst.sh` changed; 2 Rust files; README, CONTRIBUTING, ARCHITECTURE.

## Constitution Check

| Principle | Status |
|---|---|
| I. Core crates do not depend on GPUI | The update command is found and named in `coris_workspace` (no GPUI); `coris_ui` only renders the hint string. Pass. |
| II. Core logic is tested | `UpdateCommand` detection gets table tests with injected file checks, as `classify` has today; the hint gets a `coris_ui` model test. Packaging and repository are checked by container scripts in CI. Pass. |
| III. Repository code is untrusted | Unaffected; Coris runs nothing for the update (FR-010). The package's scripts only copy a file and refresh caches, with no network. Pass. |
| IV. Coris holds no credentials | The signing key is a CI secret used by the release workflows, never by Coris (as `MINISIGN_SECRET_KEY` today). Coris only tests whether a file exists. Pass. |
| V. Protocol types stay wrapped | N/A. |
| VI. Simplicity | No new crate, trait or Rust dependency; one small enum. CI tools come from the runner's archive. Pass. |
| Platforms | Linux only; the probe reads two fixed `/etc` paths with `std::path` and is `None` on macOS. Pass. |

Re-checked after Phase 1: unchanged. No Complexity Tracking entries.

## Project Structure

### Documentation (this feature)

```text
specs/054-package-repository/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/package-repository.md
├── checklists/requirements.md
└── tasks.md            (/speckit-tasks)
```

### Source Code (repository root)

```text
.github/workflows/
├── release.yml                     # changed: key check + rpm signing in the Linux build; publish starts the repository workflow
└── package-repository.yml          # new: build, sign, check, deploy to Pages, live check (R2)
scripts/
├── package-linux.sh                # changed: stage key + channel source template; sign .rpm via nfpm
├── check-linux-packages.sh         # changed: source/key/marker/purge checks (R7)
├── build-package-repository.sh     # new: eligible releases → verified files → signed apt + rpm site (R3, R5)
├── package-key.sh                 # new: imports PACKAGE_SIGNING_KEY, checks it against the committed key (R4); used by the two scripts above
└── check-package-repository.sh     # new: install from the built site in containers (R7)
assets/linux/
├── nfpm.yaml                       # changed: key, template, postremove, rpm signature
├── postinst.sh                     # changed: add the source once (R6)
├── postremove.sh                   # new: cache refresh; on purge / last removal delete source + marker
├── coris.sources                   # new: apt source template (@CHANNEL@)
├── coris.repo                      # new: dnf source template (@CHANNEL@)
├── coris-archive-keyring.asc       # new: public key(s); UNSET until created
└── index.html                      # new: the site's front page
crates/coris_workspace/src/updates/install.rs   # UpdateCommand + probe + tests (R9)
crates/coris_ui/src/update_model.rs             # hint names the command + test (R9)
README.md, CONTRIBUTING.md, docs/ARCHITECTURE.md
```

**Structure Decision**: release infrastructure stays in `.github/workflows`, `scripts` and `assets/linux` beside the `046` files; the only Rust change is in the existing updates module and its model.

## Complexity Tracking

None.
