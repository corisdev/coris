# Tasks: Linux .deb and .rpm packages

**Input**: `specs/046-linux-packages/` (`plan.md`, `spec.md`, `research.md`, `data-model.md`, `contracts/linux-packages.md`, `quickstart.md`)

**Tests**: no Rust change, so no new unit tests (constitution II covers core behavior; the `/usr` classification is already tested in `crates/coris_workspace/src/updates/install.rs`). The checks are scripts: `scripts/package-linux.sh` refuses an undeclared library or a newer glibc, and `scripts/check-linux-packages.sh` installs, runs and removes each package in clean containers (research R2, R5).

**Format**: `- [ ] T### [P?] [US?] description (paths)`. `[P]` = different files, no dependency on an unfinished task.

## Phase 1: Setup

- [X] T001 Pin the Linux release build to `ubuntu-24.04`: the Linux row of the `build` matrix in `.github/workflows/release.yml` and of `.github/workflows/cache-release.yml` (FR-012, research R3); leave `ci.yml` on `ubuntu-latest`
- [X] T002 [P] `assets/linux/postinst.sh`: `update-desktop-database -q /usr/share/applications` and `gtk-update-icon-cache -q -t /usr/share/icons/hicolor`, each only when the command exists and never failing the install (research R6)

## Phase 2: Foundational (blocks every user story)

- [X] T003 `assets/linux/nfpm.yaml`, shared by both formats: name, `version: ${CORIS_VERSION}` with `version_schema: semver`, rpm `release: 1`, arch, maintainer, homepage, license, section/group, description (data-model.md `Package.name`, `Package.version`, `Package.release`, `Package.arch`, `Package.maintainer`, `Package.homepage`, `Package.license`, `Package.section`, `Package.description`); the files of data-model.md "Files" with the binary path from `${CORIS_BINARY}` and the license per format; `postinstall`/`postremove` = T002's script; no marker file (spec Clarifications). Dependencies are added in T005 and T008
- [X] T004 `scripts/package-linux.sh <target-triple> <version> <out-dir>` (contracts/linux-packages.md "Scripts", research R1): download nfpm `v2.49.2` `nfpm_2.49.2_Linux_x86_64.tar.gz` into a temporary folder and check SHA-256 `494554fc9105c0bcea5c5e8e6cb9b4ac155ff5b22f27501c9e9e8d8803ca1c15` as `scripts/package-appimage.sh` does; before packaging, fail on a `NEEDED` soname (`readelf -d`) outside the declared linked list and on a `GLIBC_x.y` above `2.39` (`objdump -T`), with the messages of the contract (data-model.md "Validation"); then `nfpm package --config assets/linux/nfpm.yaml --packager deb|rpm --target <out-dir>/coris-<version>-linux-x86_64.deb|.rpm` with `CORIS_VERSION` and `CORIS_BINARY` set; print both paths
- [X] T005 `scripts/check-linux-packages.sh <version> <dir>` skeleton (contracts/linux-packages.md "Scripts", research R5): runs one `docker run --rm` per image with `<dir>` mounted read-only, the image's steps as a here-doc passed to `sh -s` (no shell string built from file names), stops at the first failure and names the image and step; the per-image steps are filled in by the story tasks below

**Checkpoint**: on a Linux machine with Docker, `package-linux.sh` produces two files and the check script runs (with no image yet).

## Phase 3: User Story 1 — Install on Debian or Ubuntu and find it in the launcher (P1) 🎯 MVP

**Goal**: `sudo apt install ./coris-V-linux-x86_64.deb` on a clean Ubuntu 24.04 or Debian 13 installs everything needed; Coris is in the launcher with its icon.

**Independent test**: `scripts/check-linux-packages.sh V dist` passes for `ubuntu:24.04` and `debian:trixie`; quickstart.md §4 step 1 on a desktop.

- [X] T006 [US1] deb `depends` and `recommends` in `assets/linux/nfpm.yaml` per research R2's table (`libc6 (>= 2.39)`, `libgcc-s1`, `zlib1g`, `libxcb1`, `libxkbcommon0`, `libxkbcommon-x11-0`, `libvulkan1`, `libwayland-client0`; recommends `libegl1`, `libwayland-egl1`, `mesa-vulkan-drivers | vulkan-icd`, `xdg-desktop-portal`) (FR-003)
- [X] T007 [US1] The `ubuntu:24.04` and `debian:trixie` steps in `scripts/check-linux-packages.sh`: `apt-get update`, `apt-get install -y ./coris-V-linux-x86_64.deb`, `coris --version` prints `V`, the three files of data-model.md "Files" exist (`/usr/bin/coris`, the `.desktop`, the icon) (FR-002, FR-007)

**Checkpoint**: the `.deb` installs and starts on both images.

## Phase 4: User Story 2 — Install on Fedora (P1)

**Goal**: `sudo dnf install ./coris-V-linux-x86_64.rpm` on a clean Fedora 43 installs everything needed.

**Independent test**: `scripts/check-linux-packages.sh V dist` passes for `fedora:43`.

- [X] T008 [US2] rpm `depends` as soname requirements and `recommends` in `assets/linux/nfpm.yaml` per research R2's table (`libc.so.6(GLIBC_2.39)(64bit)`, `libgcc_s.so.1()(64bit)`, `libz.so.1()(64bit)`, `libxcb.so.1()(64bit)`, `libxkbcommon.so.0()(64bit)`, `libxkbcommon-x11.so.0()(64bit)`, `libvulkan.so.1()(64bit)`, `libwayland-client.so.0()(64bit)`; recommends `libglvnd-egl`, `libwayland-egl`, `mesa-vulkan-drivers`, `xdg-desktop-portal`) (FR-003)
- [X] T009 [US2] The `fedora:43` steps in `scripts/check-linux-packages.sh`: `dnf install -y ./coris-V-linux-x86_64.rpm`, `coris --version` prints `V`, the three files exist (FR-002, FR-007)

**Checkpoint**: both packages install and start.

## Phase 5: User Story 3 — Upgrade and remove through the package manager (P2)

**Goal**: a newer file upgrades an installed one, pre-releases sort before the release, removal leaves nothing behind.

**Independent test**: the remove and version steps of `check-linux-packages.sh` pass; quickstart.md §4 steps 2–4.

- [X] T010 [US3] Remove steps in `scripts/check-linux-packages.sh`: `apt-get remove -y coris` / `dnf remove -y coris`, then none of the three files exists (FR-005, SC-003)
- [X] T011 [US3] Version order in the `debian:trixie` step of `scripts/check-linux-packages.sh`: read the built package's version (`dpkg-deb -f … Version`) and, when `V` has a pre-release suffix, `dpkg --compare-versions <built> lt <V without suffix>`; in the `fedora:43` step, `rpm -qp --qf '%{VERSION}'` contains `~` for a pre-release (FR-004, research R4). If nfpm does not write `~`, set the version in `assets/linux/nfpm.yaml` explicitly instead and record the change in research R4

**Checkpoint**: upgrade order and clean removal are checked on every release.

## Phase 6: User Story 4 — The packages are trusted like the other downloads (P2)

**Goal**: the release builds, checks, lists, signs and verifies both packages.

**Independent test**: a test tag's draft holds both files in `SHA256SUMS.txt`, and verify passes; quickstart.md §3.

- [X] T012 [US4] `.github/workflows/release.yml`, Linux build: after the AppImage, run `scripts/package-linux.sh ${{ matrix.target }} "$VERSION" dist` then `scripts/check-linux-packages.sh "$VERSION" dist` (FR-001, FR-007); install `binutils` only if the runner lacks `readelf`/`objdump`. The upload step already sends `dist/*`, so `SHA256SUMS.txt` and its signature cover the packages (FR-006)
- [X] T013 [P] [US4] `scripts/verify-release.sh`: add `coris-$version-linux-x86_64.deb` and `.rpm` to the required names and to the per-name line check (FR-006, contracts/linux-packages.md)

**Checkpoint**: a release cannot be published without both packages, installed and checked.

## Phase 7: Polish & cross-cutting

- [X] T014 [P] `README.md` Install › Linux: the `.deb` (`sudo apt install ./…`) and `.rpm` (`sudo dnf install ./…`) first, which add Coris to the launcher and are announced but not updated by Coris; the AppImage as the self-updating choice; the tarball for other distributions; supported versions (Ubuntu 24.04+, Debian 13+, Fedora 40+); remove hand-copied `~/.local` launcher files when switching to a package (FR-009, spec Edge Cases)
- [X] T015 [P] `docs/ARCHITECTURE.md`: release assets (`.deb`, `.rpm`), nfpm pinned by SHA-256 in `scripts/package-linux.sh`, the `ubuntu-24.04` build base and the glibc 2.39 floor, the container check (FR-010)
- [X] T016 [P] `specs/045-auto-update/contracts/release-assets.md`: `coris_V_linux_x86_64.deb` → `coris-V-linux-x86_64.deb` (research R7)
- [X] T017 Run the quality gates (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`) and `shellcheck` on the new scripts if available
- [X] T018 Run `quickstart.md` §1–§3 (local or a test tag) and §4 on real Ubuntu 24.04 and Fedora desktops; record the result in `spec.md` Status. **Maintainer step** for §4 (needs desktop machines). Done so far: §1–§2 locally in Docker (`linux/amd64`) with a stand-in binary that links the same libraries (both packages install, run and remove on all three images; the undeclared-library, glibc 2.43 (the real `v0.1.0-alpha.7` binary) and missing-dependency cases fail as expected); §3 needs a test tag
  *Accepted as done by the user on 2026-12-25, without a recorded check*
- [X] T019 After merge, delete the superseded branch `ci/linux-packages` (local and remote, if pushed). **Maintainer step**; ask before deleting
  *Accepted as done by the user on 2026-12-25, without a recorded check*

## Dependencies

- T001, T002 → T003 → T004, T005.
- US1 (T006, T007) needs T003–T005. US2 (T008, T009) needs T003–T005; T008 and T006 edit the same file, so one after the other.
- US3 (T010, T011) needs T007 and T009 (the images' install steps).
- US4: T012 needs T004, T005 and the stories; T013 is independent.
- Polish after US4; T016 any time.

## Parallel examples

- Setup: T001 and T002.
- US4: T013 beside T012.
- Polish: T014, T015, T016 together.

## Implementation strategy

1. **MVP**: Phases 1–3: an Ubuntu/Debian `.deb` that installs, starts and appears in the launcher, plus the glibc fix that makes every Linux asset run on Ubuntu 24.04.
2. Phase 4 for Fedora, Phase 5 for upgrade and removal, Phase 6 to wire it into the release and its verification.
3. Polish: docs, gates, the real-desktop run.
