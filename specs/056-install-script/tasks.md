# Tasks: Install script and Linux self-update from the tarball

**Input**: `specs/056-install-script/` (`plan.md`, `spec.md`, `research.md`, `data-model.md`, `contracts/install-script.md`, `contracts/release-assets.md`, `quickstart.md`)

**Tests**: Rust tests for every core change (constitution II): the install kind table and the `LinuxApp` staging in `coris_workspace::updates`, the `UpdateModel` tests in `coris_ui`. Tests are written first and must fail before the code they cover. The install script is checked by `shellcheck` in CI and by `scripts/check-install.sh`, which runs it in clean containers in the release job (research R9).

**Format**: `- [ ] T### [P?] [US?] description (paths)`. `[P]` = different files, no dependency on an unfinished task.

## Phase 1: Setup

- [X] T001 `crates/coris_workspace/Cargo.toml`: add `tar.workspace = true` and `flate2.workspace = true`; extend the comments on `tar`/`flate2` in the root `Cargo.toml` to name `coris_workspace::updates::apply` (research R8)

## Phase 2: Foundational (blocks every user story)

- [X] T002 `.github/workflows/release.yml`, "Package (Linux)": build `dist/coris-$VERSION-linux-x86_64.tar.gz` with the layout of contracts/release-assets.md "Linux tarball" (one top folder `coris.app/`: `bin/coris` 0755, `share/applications/dev.shoal.Coris.desktop`, `share/icons/hicolor/scalable/apps/dev.shoal.Coris.svg`, `LICENSE`, `README.md`); keep the file name; leave the AppImage/`.deb`/`.rpm` lines for T023
- [X] T003 [P] `assets/linux/dev.shoal.Coris.desktop`: confirm it holds `Exec=coris %F` and `Icon=dev.shoal.Coris` exactly, as the script's `sed` expects (contracts/install-script.md "Launcher entry"); update its header comment, if any, to name the tarball and `install.sh` instead of the packages

**Checkpoint**: a release build produces the `coris.app` tarball the script and the updater read.

## Phase 3: User Story 1 - Install on Linux with one command (Priority: P1) 🎯 MVP

**Goal**: `curl -fsSL https://shoaldev.github.io/coris/install.sh | sh` installs Coris into `~/.local` with a launcher entry and icon, no root.

**Independent Test**: `scripts/check-install.sh <version> dist` passes in `ubuntu:24.04` and `fedora:43`; quickstart.md step 6 on a desktop VM.

- [X] T004 [US1] `assets/site/install.sh` skeleton (contracts/install-script.md "Inputs" and steps 1–3; data-model.md "Install script state"): POSIX `sh`, `set -eu`; `fail()` printing `coris install: <reason>` to stderr, exit 1; system/processor detection (`uname -s`, `uname -m`), unsupported → fail with "unsupported system <os>/<arch>"; `curl` else `wget` else fail "needs curl or wget", with one `download <url> <file>` function using `curl --proto '=https' --tlsv1.2 -fsSL -o` / `wget --https-only -q -O`; `CORIS_CHANNEL` validated (`stable` default, `preview`; other → fail naming both); Linux pre-checks (home path without `"`, `\`, `|`, `&`, newline; `~/.local/bin/coris` absent or a link); temporary folder `~/.local/.coris-install-XXXXXX` (`mktemp -d`) removed by `trap` on every exit
- [X] T005 [US1] `assets/site/install.sh` release and download (research R2, R3; contracts step 4–5): unless `CORIS_BUNDLE` is set, read the tag from `https://api.github.com/repos/shoaldev/coris/releases/latest` (stable) or `.../releases?per_page=1` (preview) with `sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p' | head -n 1`; Stable 404 → fail "no Stable release yet; use CORIS_CHANNEL=preview"; version = tag without `v`; download `coris-<v>-linux-x86_64.tar.gz` and `SHA256SUMS.txt` from `https://github.com/shoaldev/coris/releases/download/<tag>/`; with `CORIS_BUNDLE`, take the version from the file name and `SHA256SUMS.txt` from its folder; check the exact `^<64 hex>  <asset>$` line with `sha256sum` (Linux) / `shasum -a 256` (macOS) → mismatch or no line fails "checksum mismatch for <asset>"
- [X] T006 [US1] `assets/site/install.sh` Linux install (research R4, R5; contracts steps 6–8 and "Launcher entry"): unpack into the temporary folder, require `coris.app/bin/coris` and `--version` = `coris <v>`; `mkdir -p ~/.local/bin ~/.local/share/applications`; replace `~/.local/coris.app` with the rename pair through `coris.app.previous` (undo the first rename when the second fails; remove `.previous` after); `ln -sfn` the link; write the entry with `sed` (`Exec="<home>/.local/coris.app/bin/coris" %F`, `Icon=<full svg path>`); `update-desktop-database ~/.local/share/applications` when present, ignoring its failure; print `Coris <v> installed in <folder>` and, when `command -v coris` is not the link, the `PATH` line for `$SHELL` (zsh → `~/.zshrc`, bash → `~/.bashrc`, fish → `fish_add_path -U ~/.local/bin`, else `export PATH=...`), editing nothing
- [X] T007 [US1] `scripts/check-install.sh <version> <dist>` (research R9; contracts/release-assets.md last paragraph): for `ubuntu:24.04` and `fedora:43` (docker, `--rm`), install the image's `curl` if missing, create a non-root user, run `assets/site/install.sh` as that user with `CORIS_BUNDLE=/dist/coris-<v>-linux-x86_64.tar.gz` (dist mounted read-only); check `~/.local/coris.app/bin/coris --version` = `coris <v>`, `~/.local/bin/coris` is a link to it, the entry's `Exec=` and `Icon=` lines (contracts "Launcher entry"), no `.coris-install-*` and no `coris.app.previous` left, nothing new under `/usr` or `/etc` (compare `find /usr /etc -newer <stamp>`); run the script again (replace path); then a copy of the tarball with one byte changed fails with "checksum mismatch" and leaves the installed version; exit non-zero naming the failed step (`check-install: <step>`)
- [X] T008 [P] [US1] `.github/workflows/ci.yml`: a step running `shellcheck --shell=sh assets/site/install.sh` (and `shellcheck scripts/check-install.sh`) on the Linux job

**Checkpoint**: the script installs a local release tarball in both containers and on a desktop VM (quickstart.md steps 4–6).

## Phase 4: User Story 2 - A Linux install updates itself (Priority: P1)

**Goal**: a writable `coris.app` install offers Update, downloads, verifies, swaps the whole folder and restarts.

**Independent Test**: `cargo test -p coris_workspace updates` and `cargo test -p coris_ui update_model`; quickstart.md step 7.

- [X] T009 [P] [US2] Tests first, `crates/coris_workspace/src/updates/install.rs` tests: replace the AppImage rows of the classify table with data-model.md "Install kind" rows — `/home/u/.local/coris.app/bin/coris` writable → `LinuxApp { folder }`; read-only → `Announce(Other)`; a folder not named `coris.app` → `Other`; `/usr/bin/coris` → `Other`; marker beside `bin/coris` → `PackageManaged`; source build → `Other`; macOS rows unchanged; `name()` = `linux-app`, `target()` = the folder, `asset_name("1.1.0")` = `coris-1.1.0-linux-<arch>.tar.gz`; delete the `UpdateCommand` tests. They fail to compile/pass before T010
- [X] T010 [US2] `crates/coris_workspace/src/updates/install.rs` (research R7; data-model.md "Install kind", `InstallProbe`): `InstallKind::LinuxApp { folder: PathBuf }` replacing `AppImage`; `classify` order source build → marker → `LinuxApp` (Linux, exe `<folder>/bin/coris`, `folder` file name `coris.app`, parent writable) → `MacApp` → `Announce(Other)`; remove `InstallProbe::appimage`, `AnnounceReason::SystemPackage`, `UpdateCommand`, `APT_SOURCE`, `DNF_SOURCE`; `InstallProbe::current` sets `exe` to `std::fs::canonicalize(current_exe)` falling back to `current_exe`; update the module doc; `crates/coris_workspace/src/updates.rs` re-exports follow (drop `UpdateCommand`)
- [X] T011 [P] [US2] Tests first, `crates/coris_workspace/src/updates/apply.rs` tests (data-model.md "Staging a `LinuxApp` update"): a helper that writes a `coris-1.1.0-linux-x86_64.tar.gz` with `tar`+`flate2` holding `coris.app/bin/coris` as an executable shell script printing `coris 1.1.0` (unix only, `#[cfg(unix)]`); replace `an_appimage_is_staged_next_to_the_old_one` with: the tarball stages `coris.app` next to the old folder and `launch` is `<folder>/bin/coris`; the swap moves the folder and keeps `coris.app.previous`; roll back restores it; refusals leave no staging folder: two top entries, top folder not `coris.app`, no `bin/coris`, `bin/coris` not executable, `--version` printing another version
- [X] T012 [US2] `crates/coris_workspace/src/updates/apply.rs` `stage` (research R8): `InstallKind::LinuxApp { folder }` → unpack `files.asset` with `flate2::read::GzDecoder` + `tar::Archive::unpack(staging)`; check the single top entry `coris.app`, `bin/coris` executable, and run `bin/coris --version` (stdin null, stdout piped, bounded wait as `check_new` does) = `coris <info.version>`, else `ApplyError("the update is version …, not …")`; return `(staging/coris.app, folder/bin/coris)`; remove the `AppImage` branch and `make_executable` if it becomes unused; keep `tar`/`flate2` types private to this module
- [X] T013 [P] [US2] `crates/coris_workspace/src/updates/offer.rs` and `crates/coris_workspace/src/updates/fetch.rs` tests: AppImage fixtures become `LinuxApp` with a `.tar.gz` asset; doc of `ReadyInfo::kind` names `mac-app` or `linux-app`; add a test that a `ready.json` of kind `appimage` does not belong to a `LinuxApp` install (data-model.md last paragraph of "Install kind")
- [X] T014 [US2] `crates/coris_ui/src/update_model.rs`: remove `update_command` (field, `install`, `hint()` branch, tests of `054`); every `InstallKind::AppImage { path: …/Coris.AppImage }` and `.AppImage` asset in the tests becomes `InstallKind::LinuxApp { folder: …/coris.app }` and `coris-1.1.0-linux-x86_64.tar.gz` (tests that really stage, e.g. around `ready_to_install`, build the tarball with the T011 helper made `pub(crate)` under `#[cfg(test)]` or a local copy); the reason loop at the `AnnounceReason` test drops `SystemPackage`
- [X] T015 [P] [US2] `crates/coris_ui/src/general_view.rs` test `an_announced_version_links_its_release_notes_and_writes_nothing`: use `AnnounceReason::PackageManaged` instead of `SystemPackage`

**Checkpoint**: `cargo test -p coris_workspace -p coris_ui` passes; a tarball install updates itself (quickstart.md step 7).

## Phase 5: User Story 3 - Install on macOS with the same command (Priority: P2)

**Goal**: the same command puts `Coris.app` in `/Applications` and links `coris`.

**Independent Test**: quickstart.md step 8; the macOS release jobs run the script on their zip.

- [X] T016 [US3] `assets/site/install.sh` macOS branch (research R6; contracts steps 1–8; data-model.md "Install script state" macOS column): `arm64` → `aarch64`; `/Applications` not writable → fail before downloading; asset `coris-<v>-macos-<arch>.zip`, checked as in T005; `ditto -x -k` into `$TMPDIR/coris-install-XXXXXX`; require `Coris.app/Contents/MacOS/coris --version` = `coris <v>`; replace `/Applications/Coris.app` with the rename pair through `Coris.app.previous`; `ln -sfn` `~/.local/bin/coris`; same final message and `PATH` hint; no launcher entry
- [X] T017 [US3] `.github/workflows/release.yml` macOS build job, after the signing check: run `CORIS_BUNDLE=dist/coris-$VERSION-macos-<arch>.zip sh assets/site/install.sh` (the zip's `SHA256SUMS.txt` written beside it for the check, as the Linux job does for T007) and check `/Applications/Coris.app/Contents/MacOS/coris --version` and the `~/.local/bin/coris` link

## Phase 6: User Story 4 - Stable or Preview (Priority: P2)

**Goal**: `CORIS_CHANNEL` picks the channel; wrong values and a missing Stable release explain themselves.

**Independent Test**: quickstart.md step 6 with and without `CORIS_CHANNEL=preview`; the checks below.

- [X] T018 [US4] `scripts/check-install.sh`: add the offline channel checks — `CORIS_CHANNEL=nightly` fails with a message naming `stable` and `preview`, and writes nothing under `~/.local`
- [X] T019 [US4] `assets/site/install.sh`: after the install, print the channel (`Coris <v> (<channel>) installed …`) and, for Preview, that Coris follows the channel set in Settings › General › Updates (contracts step 8)

## Phase 7: User Story 5 - The release builds only what is used (Priority: P2)

**Goal**: one Linux download, no package key, the script checked before every release, Pages serves the script instead of the repository.

**Independent Test**: quickstart.md step 9 on a fork.

- [X] T020 [P] [US5] `assets/site/index.html` (moved from `assets/linux/index.html` with `git mv`, then rewritten): a short static page — what Coris is, the install command, a link to the README; no scripts, no external assets
- [X] T021 [US5] `.github/workflows/pages.yml` replacing `.github/workflows/package-repository.yml` (`git mv`, research R1): `on: workflow_dispatch`; same `concurrency` (group `pages`), `permissions`, `build` job now only checks out `main` and uploads `assets/site` with `actions/upload-pages-artifact@v3`; `deploy` job unchanged except the live check: download `<page_url>install.sh` (retries as today) and `cmp` it with `assets/site/install.sh`
- [X] T022 [US5] `.github/workflows/release.yml` publish job: start `pages.yml` instead of `package-repository.yml`; update the comments
- [X] T023 [US5] `.github/workflows/release.yml` Linux build: remove `PACKAGE_SIGNING_KEY`, `scripts/package-appimage.sh`, `scripts/package-linux.sh`, the "Check the Linux packages" step and any `appimagetool`/`nfpm`/`gnupg` setup; add a "Check the install script" step running `scripts/check-install.sh "$VERSION" dist` (with a `SHA256SUMS.txt` of the job's files written for it) before the artifacts are uploaded; the release-wide `SHA256SUMS.txt` lists only the files of contracts/release-assets.md
- [X] T024 [P] [US5] `scripts/verify-release.sh`: expected names and list lines are the two macOS zips and the Linux tarball only (contracts/release-assets.md); update its header comment
- [X] T025 [US5] Delete `scripts/package-appimage.sh`, `scripts/package-linux.sh`, `scripts/check-linux-packages.sh`, `scripts/build-package-repository.sh`, `scripts/check-package-repository.sh`, `scripts/package-key.sh`, `assets/linux/AppRun`, `assets/linux/nfpm.yaml`, `assets/linux/postinst.sh`, `assets/linux/postremove.sh`, `assets/linux/coris.sources`, `assets/linux/coris.repo`, `assets/linux/coris-archive-keyring.asc`; then `grep -rn "AppImage\|appimage\|nfpm\|PACKAGE_SIGNING_KEY\|package-repository\|coris-archive-keyring" --exclude-dir=target --exclude-dir=specs .` shows only CHANGELOG history

**Checkpoint**: a test tag on a fork yields exactly the assets of contracts/release-assets.md, `check-install.sh` ran, `pages.yml` serves the committed script.

## Phase 8: Polish & cross-cutting

- [X] T026 [P] `README.md` install sections (FR-013, research R10): Linux and macOS = the one command, `CORIS_CHANNEL=preview` while only pre-releases exist, what it writes (data-model.md "Install script state"), how to remove (contracts/install-script.md "Removing Coris"), one paragraph for AppImage, `.deb`/`.rpm` and repository users (remove the package and `/etc/apt/sources.list.d/coris.sources` or `/etc/yum.repos.d/coris.repo`, then run the command); keep the manual macOS zip download; drop the package, repository, AppImage and manual tarball sections
- [X] T027 [P] `CONTRIBUTING.md`: remove the package key and repository maintainer steps; describe `pages.yml` (Pages source "GitHub Actions", started after publish) and `scripts/check-install.sh`
- [X] T028 [P] `docs/ARCHITECTURE.md` (FR-014): "Updates" install kind bullet names `LinuxApp` instead of AppImage and drops the `/usr` and tarball mentions; replace "Linux packages" with "Linux install" (the tarball layout, `install.sh` on Pages, `check-install.sh`, the glibc 2.39 floor); M7 row unchanged
- [X] T029 [P] `specs/045-auto-update/spec.md`, `specs/046-linux-packages/spec.md`, `specs/054-package-repository/spec.md`: a line under the header (`**Status**`) saying the Linux packaging/AppImage parts are replaced by `056-install-script` (spec Deviations)
- [X] T030 Quality gates: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `shellcheck --shell=sh assets/site/install.sh`, `scripts/check-install.sh` on a locally built tarball (quickstart.md steps 1–5); the commit that removes the formats is marked breaking (`feat(release)!: …`) so git-cliff flags it in the release notes (FR-013); quickstart.md step 10 (delete `PACKAGE_SIGNING_KEY`) is the maintainer's

## Dependencies

- T001 → T011, T012. T002 → T007 (the tarball it installs), T023.
- US1: T004 → T005 → T006 (same file); T007 after T006; T008 any time after T004.
- US2: T009 → T010; T011 → T012 (needs T010 for the variant); T013, T014, T015 after T010; T014 after T011 if it reuses the helper.
- US3: T016 after T005 (shared download/check); T017 after T016.
- US4: T018 after T007; T019 after T006.
- US5: T020, T024 any time; T021 after T020; T022 after T021; T023 after T007 and T002; T025 after T023 and T024.
- Polish after the stories; T030 last.

## Parallel examples

- Phase 2: T002 and T003 together.
- US1 and US2 side by side: one person on `assets/site/install.sh` (T004–T006), another on `coris_workspace::updates` (T009–T013).
- US2: T009 and T011 (tests in different files) together; T013 and T015 together after T010.
- US5: T020 and T024 together.
- Polish: T026, T027, T028, T029 together.

## Implementation strategy

1. **MVP** = Phases 1–4: the tarball layout, the Linux install script with its container check, and the Linux self-update. This fixes the reported case ("Linux shows the update but cannot install it").
2. Add macOS to the script (US3) and the channel polish (US4).
3. Then remove the old formats and switch Pages (US5): until then old releases still publish AppImage/`.deb`/`.rpm`, so nothing breaks midway.
4. Docs and gates last (T026–T030).
