# Implementation Plan: Install script and Linux self-update from the tarball

**Branch**: `feat/056-install-script` | **Date**: 2026-12-21 | **Spec**: [spec.md](./spec.md)

## Summary

One POSIX `install.sh`, served by GitHub Pages at
`https://corisdev.github.io/coris/install.sh`, installs the newest release of
the chosen channel: on Linux the tarball's `coris.app` folder into
`~/.local`, a `~/.local/bin/coris` link and a launcher entry with full paths
(no root); on macOS `Coris.app` into `/Applications`. It checks the SHA-256
against `SHA256SUMS.txt` and the unpacked `--version` before changing
anything. In the app, `InstallKind::LinuxApp` replaces the AppImage kind: a
writable `coris.app` folder updates itself through the existing download,
minisign check, staging and helper swap, unpacked with the `tar`/`flate2`
crates already in the workspace. The release builds only the tarball for
Linux, checks the script against it in clean containers before the draft,
and the Pages workflow deploys the script instead of the apt/dnf repository.
AppImage, `.deb`, `.rpm`, the repository and `UpdateCommand` are removed.
Approach from Zed (research intro).

## Technical Context

**Language/Version**: Rust (pinned in `rust-toolchain.toml`); POSIX `sh` for the install script; Bash for maintainer scripts (as today)

**Primary Dependencies**: existing only: `tar` 0.4 and `flate2` 1 (pinned in `[workspace.dependencies]`, now also used by `coris_workspace`), `minisign-verify` and the rest of `045`'s update code; GitHub Actions `upload-pages-artifact`/`deploy-pages` (already used)

**Storage**: none new (`<data>/update/` of `045` unchanged)

**Testing**: `cargo test` (classify table, staging/swap with tarballs built in tests, `UpdateModel` tests moved from AppImage to `LinuxApp`); `shellcheck`; `scripts/check-install.sh` in containers in the release job

**Target Platform**: Linux x86_64 (glibc 2.39+, `046` floor), macOS arm64/x86_64

**Project Type**: desktop app + release tooling

**Performance Goals**: install in under 2 minutes on a normal connection (SC-001); the tarball is one download (~35 MB)

**Constraints**: no root on Linux; nothing outside `$HOME` written on Linux; no shell file edited; no credentials (unauthenticated GitHub API); a failure leaves the previous install whole

**Scale/Scope**: 1 new script (~200 lines), 1 new check script, ~10 files deleted, `updates/install.rs` and `updates/apply.rs` changed, `update_model.rs` tests renamed, README/ARCHITECTURE/CONTRIBUTING updated

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle | Status |
|---|---|
| I. Core crates do not depend on GPUI | Pass: install kind, staging and helper stay in `coris_workspace::updates`; `coris_ui` only loses `update_command`. |
| II. Core logic is tested | Pass: `classify` table, `stage`/swap/roll back for `LinuxApp`, refusals (research R8); the script is linted and run by `check-install.sh` before every release. |
| III. Repository code is untrusted | Pass: nothing here opens a folder or runs repository code. |
| IV. No credentials | Pass: the script and the app make unauthenticated requests only; the package signing secret is removed. |
| V. Protocols behind our types | Pass: `tar`/`flate2` types stay inside `updates::apply`. |
| VI. Simplicity | Pass: no new crate, trait or dependency (`tar`/`flate2` are pinned and named for archives); net removal of two packaging formats, a repository and their scripts. |
| Platforms | Pass: `std::path` only; the script covers Linux and macOS; Windows is not made harder (it never had a self-update kind). |

Post-design re-check: unchanged, all pass. No Complexity Tracking entries.

## Project Structure

### Documentation (this feature)

```text
specs/056-install-script/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── install-script.md
│   └── release-assets.md
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
assets/site/install.sh                     new: the install script (contracts/install-script.md)
assets/site/index.html                     moved from assets/linux/index.html, rewritten
assets/linux/dev.coris.Coris.desktop       kept (tarball's entry)
assets/linux/{AppRun,nfpm.yaml,postinst.sh,postremove.sh,coris.sources,coris.repo,coris-archive-keyring.asc}   removed
scripts/check-install.sh                   new: runs install.sh on a dist tarball in containers
scripts/{package-appimage,package-linux,check-linux-packages,build-package-repository,check-package-repository,package-key}.sh   removed
scripts/verify-release.sh                  Linux names: tarball only
.github/workflows/release.yml              Linux step builds the coris.app tarball, runs check-install.sh (Linux and macOS); publish starts pages.yml
.github/workflows/pages.yml                replaces package-repository.yml: deploys assets/site/, checks the live script
.github/workflows/ci.yml                   shellcheck assets/site/install.sh
crates/coris_workspace/Cargo.toml          + tar, flate2 (workspace)
crates/coris_workspace/src/updates/install.rs   LinuxApp; canonical exe; AppImage, SystemPackage, UpdateCommand removed
crates/coris_workspace/src/updates/apply.rs     stage LinuxApp from the tarball; AppImage branch removed
crates/coris_workspace/src/updates/{offer,fetch,mod}.rs   tests and re-exports follow
crates/coris_ui/src/update_model.rs        update_command removed; AppImage tests become LinuxApp
crates/coris_ui/src/general_view.rs        SystemPackage test case follows
README.md, CONTRIBUTING.md, docs/ARCHITECTURE.md, CHANGELOG (release notes)
specs/045-auto-update/spec.md, specs/046-linux-packages/spec.md, specs/054-package-repository/spec.md   note "replaced by 056"
```

**Structure Decision**: no new crate or module; the feature changes
`coris_workspace::updates` and the release tooling, and adds one
user-facing script under `assets/site/`, the folder Pages publishes.
