# Feature Specification: Linux .deb and .rpm packages

**Feature Branch**: `feat/046-linux-packages` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-16

**Status**: Draft

**Replaced**: the `.deb`, `.rpm` and AppImage are no longer built; Linux installs with the script of [`056-install-script`](../056-install-script/spec.md).

**Input**: User description: Linux .deb and .rpm packages. The release workflow builds coris-<v>-linux-x86_64 .deb and .rpm next to the tarball and AppImage, with nfpm (one config for both). The package installs the binary to /usr/bin/coris, the existing assets/linux/dev.shoal.Coris.desktop to /usr/share/applications and the icon to /usr/share/icons/hicolor/scalable/apps, so Coris appears in the launcher with its name and logo. Runtime dependencies are declared (libxkbcommon, libxkbcommon-x11, vulkan loader, wayland client, fontconfig, openssl, alsa as the binary needs; Debian and Fedora names), xdg-desktop-portal recommended. A package install is announce-only for updates (045: binary under /usr, plus a managed-by-package-manager marker beside it), never self-replaced. The packages are covered by SHA256SUMS.txt and its signature and by the verify job. README Install section lists the .deb/.rpm with apt/dnf install commands. No apt/rpm repository in this spec (later). Reference: athasdev/athas ships deb/rpm via Tauri bundler with desktopTemplate packaging/linux/athas.desktop and depends/recommends lists.

**Design reference**: none. No screen changes; the announce banner and the Updates row of `045` are reused as they are.

## Clarifications

### Session 2026-12-16

- Q: Why packages when the AppImage exists? → A: an AppImage does not add itself to the launcher; a package does (launcher entry, icon, `coris` on `PATH`) and is removed cleanly by the package manager. The AppImage stays the download that updates itself.
- Q: Does a package install update itself? → A: no. `045` FR-001 already treats a Linux executable under `/usr` as announce-only (`SystemPackage`): the banner says "Coris X is available · Release notes · ×" and nothing is downloaded. The user installs the newer package file the same way as the first one.
- Q: Does the package also ship the `managed-by-package-manager` marker? → A: no. The packages install only under `/usr/bin`, which `045` already classifies as a system package, so the marker would be a stray file in `/usr/bin` with no effect. The marker stays for installs outside `/usr` (for example a third-party package under `/opt`).
- Q: An apt or dnf repository, so `apt upgrade` picks up new versions? → A: out of scope; a later spec (`054-package-repository`). Until then the announce banner's "Release notes" is how users find the new package.
- Q: arm64 packages? → A: only when an arm64 Linux build exists (as `045` says for the AppImage).
- Q: Which Linux versions are supported? → A: the release binary of `v0.1.0-alpha.7` was built on `ubuntu-latest`, now Ubuntu 26.04, and needs glibc 2.43, so today's tarball and AppImage start only on Ubuntu 26.04+ and Fedora 44+. The Linux release build (and the cache it reads) is pinned to the `ubuntu-24.04` runner: glibc 2.39, so every Linux asset runs on Ubuntu 24.04+, Debian 13+ and Fedora 40+. A runner upgrade no longer raises the minimum silently.
- Q: An earlier branch `ci/linux-packages` (commit `5502d2f`, never merged) built the packages with `cargo-deb` and `cargo-generate-rpm` from `[package.metadata]` in `crates/coris/Cargo.toml`. → A: this spec replaces it. The tool is chosen in `plan.md` (the input proposes nfpm, one file for both formats); that branch is a reference for the file list and the pre-release version rule, and is deleted once this feature is merged.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Install Coris on Debian or Ubuntu and find it in the launcher (Priority: P1)

A user on Ubuntu downloads the `.deb` from the release page, installs it with one command, and opens Coris from the application menu like any other app.

**Why this priority**: this is the gap the user hit: the AppImage and the tarball do not appear in the launcher without manual steps.

**Independent Test**: on a clean Ubuntu (the oldest supported version, see Assumptions), `sudo apt install ./coris-<v>-linux-x86_64.deb` pulls the missing libraries, then Coris shows in the application menu with its name and logo, opens from there, and `coris --version` works in a terminal.

**Acceptance Scenarios**:

1. **Given** a clean supported Ubuntu or Debian, **When** the user runs `sudo apt install ./coris-<v>-linux-x86_64.deb`, **Then** the package installs with every library Coris needs to start, and no manual library install is needed.
2. **Given** the package is installed, **When** the user opens the application menu, **Then** "Coris" is listed with the Coris icon; opening it starts Coris, and the running window is grouped under that entry and icon in the dock or task bar.
3. **Given** the package is installed, **When** the user runs `coris` or `coris <folder>` in a terminal, **Then** Coris starts (opening the folder).
4. **Given** the user opens a folder with "Open with" in the file manager, **When** they pick Coris, **Then** Coris opens that folder (the entry already declares folders).

---

### User Story 2 - Install Coris on Fedora (Priority: P1)

The same as User Story 1 with the `.rpm` and `sudo dnf install ./coris-<v>-linux-x86_64.rpm`.

**Why this priority**: Fedora is the other large desktop family; one packaging setup covers both.

**Independent Test**: on a clean Fedora (the oldest supported version), the `.rpm` installs with its dependencies, and Coris shows in the launcher with its icon and starts.

**Acceptance Scenarios**:

1. **Given** a clean supported Fedora, **When** the user runs `sudo dnf install ./coris-<v>-linux-x86_64.rpm`, **Then** it installs with every library Coris needs to start.
2. **Given** the package is installed, **When** the user opens the launcher, **Then** Coris is listed with its icon and starts from there.

---

### User Story 3 - Upgrade and remove through the package manager (Priority: P2)

A user who installed a package is told about a new version by Coris, downloads the newer package, installs it over the old one, and can remove Coris completely.

**Why this priority**: an install that cannot be upgraded or removed cleanly is worse than the tarball.

**Independent Test**: install release N, then install release N+1 over it; then remove the package.

**Acceptance Scenarios**:

1. **Given** a package install of version N and a newer release N+1, **When** Coris checks for updates, **Then** it shows "Coris N+1 is available · Release notes · ×" (as `045` User Story 3) and downloads nothing and replaces nothing.
2. **Given** version N is installed, **When** the user installs the package of N+1, **Then** it replaces N as an upgrade (no conflict, no "already installed" error), and the launcher entry and icon stay.
3. **Given** a pre-release package (for example `0.1.0-alpha.7`), **When** the user later installs the final `0.1.0`, **Then** the package manager treats `0.1.0` as newer than `0.1.0-alpha.7`; and `0.1.0-alpha.8` is newer than `0.1.0-alpha.7`.
4. **Given** Coris is installed from the package, **When** the user removes it (`sudo apt remove coris`, `sudo dnf remove coris`), **Then** the binary, the launcher entry and the icon are gone, and the user's Coris data and settings in their home folder are left untouched.

---

### User Story 4 - The packages are trusted like the other downloads (Priority: P2)

**Why this priority**: the release already promises that every asset is listed in the signed checksums and checked before the release is published (`045` User Story 5).

**Independent Test**: run the release workflow on a test tag and check that the draft's `SHA256SUMS.txt` lists both packages and the verify job fails when one is missing or altered.

**Acceptance Scenarios**:

1. **Given** a pushed `v*` tag, **When** the release workflow builds, **Then** the draft release holds `coris-<v>-linux-x86_64.deb` and `coris-<v>-linux-x86_64.rpm` next to the tarball and the AppImage, and both are lines of the signed `SHA256SUMS.txt`.
2. **Given** a draft whose `.deb` or `.rpm` is missing or does not match its line, **When** the verify job runs, **Then** it fails and the release stays a draft.
3. **Given** the packages were just built, **When** the workflow checks them before the release, **Then** each is installed on a clean container of its distribution, `coris --version` prints the tag's version, and the launcher entry and icon are at their paths; any failure fails the workflow.

### Edge Cases

- The user also has a tarball copy in `~/.local/bin/coris` and a launcher entry they copied to `~/.local/share/applications` (README's tarball steps): the user's own entry wins in most launchers. The README says to remove the hand-copied files when switching to a package.
- An AppImage and a package installed side by side: both work; each install keeps its own update behavior (`045` Edge Cases: a ready update belongs to the install that downloaded it).
- A distribution older than the build machine's C library: the package refuses to install (declared minimum), rather than installing a binary that cannot start.
- A distribution not based on Debian or Fedora (Arch, NixOS, …): not covered; the tarball and the AppImage remain.
- Installing an older package over a newer one: the package manager refuses unless the user forces a downgrade; Coris does nothing special.
- The launcher does not show the icon at once on some desktops: the package refreshes the desktop and icon caches after install and remove where the distribution expects it.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The release workflow MUST build `coris-<v>-linux-x86_64.deb` and `coris-<v>-linux-x86_64.rpm` from the same release binary as the tarball and the AppImage, from one packaging definition shared by both formats.
- **FR-002**: Each package MUST install the binary at `/usr/bin/coris`, `assets/linux/dev.shoal.Coris.desktop` at `/usr/share/applications/dev.shoal.Coris.desktop`, the app icon at `/usr/share/icons/hicolor/scalable/apps/dev.shoal.Coris.svg`, and the license where the format expects it; and nothing else (no marker file, see Clarifications). `054-package-repository` FR-013 adds the repository source and its public key.
- **FR-003**: Each package MUST declare, with the distribution's own package names, the shared libraries the binary links to and the Vulkan loader it opens at run time, so that installing the file on a clean supported system is enough to start Coris. It MUST recommend (not require) `xdg-desktop-portal`. The list MUST be checked against the binary's actual library needs when it is built (a check, not only a hand-kept list).
- **FR-004**: Package versions MUST order as the release tags do: a pre-release suffix sorts before the final version (`0.1.0-alpha.7` < `0.1.0-alpha.8` < `0.1.0`).
- **FR-005**: The package name MUST be `coris` in both formats, so a newer file upgrades an installed one and `apt remove coris` / `dnf remove coris` remove it.
- **FR-006**: Both packages MUST be in `SHA256SUMS.txt` (so covered by its signature), and `scripts/verify-release.sh` MUST require both names.
- **FR-007**: Before the release is created, the workflow MUST install each package on a clean container of the oldest supported version of its distribution, run `coris --version` and compare it with the tag, and check the launcher entry and icon paths; a failure fails the workflow.
- **FR-008**: A package install MUST stay announce-only for updates with no change to Coris itself (`045` FR-001 `SystemPackage`); the existing test of that path is the check. No app code changes in this spec. (`054-package-repository` adds the repository the package joins, so upgrades come through the package manager.)
- **FR-009**: The README's Linux install section MUST list the `.deb` and `.rpm` with their `apt install ./…` and `dnf install ./…` commands, say that they add Coris to the launcher and do not update themselves (Coris tells you when a new version is out), keep the AppImage as the self-updating choice and the tarball for other distributions, and say to remove hand-copied launcher files when switching.
- **FR-010**: `docs/ARCHITECTURE.md` MUST record the packaging tool, how it is pinned in CI, and the release assets, in the same change.
- **FR-011**: The packaging tool MUST run only in CI and on the maintainer's machine, pinned to a version and checked by SHA-256 as `appimagetool` is; it adds no Rust dependency.
- **FR-012**: The Linux release build, and the workflow that fills its cache, MUST run on a pinned Ubuntu 24.04 runner, so that every Linux asset needs at most glibc 2.39; the build MUST fail when the binary asks for a newer glibc than the packages declare.

### Key Entities

- **Release asset set (Linux x86_64)**: tarball, AppImage, `.deb`, `.rpm`, each listed in the signed `SHA256SUMS.txt`.
- **Package definition**: name `coris`, version from the tag (pre-release rule of FR-004), files of FR-002, dependencies and recommendations per distribution (FR-003).

## Deviations

- The input asks for a `managed-by-package-manager` marker beside the binary; it is left out because `/usr` already makes the install announce-only (Clarifications).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: On a clean supported Ubuntu and Fedora, a user goes from the downloaded file to Coris open from the application menu with one install command and no other step.
- **SC-002**: Every release from this feature on has the `.deb` and `.rpm` assets, listed in the signed checksums, and no release is published whose packages fail to install or start in the workflow's check.
- **SC-003**: Installing a newer package over an older one, and removing it, succeed with no error and leave no Coris file in system folders after removal.
- **SC-004**: A package install never has a file replaced by Coris (`045` SC-003 still holds).

## Assumptions

- Supported: Ubuntu 24.04+, Debian 13+, Fedora 40+ (glibc 2.39, Clarifications). Debian 12 and Ubuntu 22.04 are not supported.
- Only x86_64; the release workflow already builds only x86_64 Linux.
- Packages are not signed with a distribution key (GPG); trust comes from the signed `SHA256SUMS.txt`, like the other assets. Package signing comes with the apt/dnf repository spec.
- The packaging tool is the input's proposal (nfpm); `plan.md` confirms it or names the reason for another.
- The input names fontconfig, OpenSSL and ALSA as dependencies; the `v0.1.0-alpha.7` binary links none of them. `plan.md` (research R2) lists what it actually links and opens.
- The launcher entry and icon files already exist (`assets/linux/dev.shoal.Coris.desktop`, `assets/brand/coris-app-icon.svg`) and are not changed.
