# Feature Specification: Install script and Linux self-update from the tarball

**Feature Branch**: `feat/056-install-script` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-21

**Status**: Draft

**Input**: User description: Install script and Linux self-update from the tarball, learned from Zed (zed.dev/install.sh, crates/auto_update). Replaces the Linux packaging decisions of 045-auto-update, 046-linux-packages and 054-package-repository. Linux ships only the tarball: remove the AppImage, the .deb, the .rpm, the apt/dnf repository on GitHub Pages and the app code that only served them; keep the tarball, SHA256SUMS and its minisign signature. No migration support for existing .deb/.rpm/repository installs beyond README and release notes. One `curl -fsSL <url> | sh` installs Coris on Linux (into `~/.local/coris.app`, `~/.local/bin/coris`, a launcher entry with its icon, no root, no shell files edited) and on macOS (`Coris.app` in `/Applications`, `~/.local/bin/coris`); Stable or Preview through an environment variable. A Linux install in a writable `coris.app` folder replaces itself on update like the macOS app; other installs only announce. Where the script is hosted is decided in the plan.

**Design reference**: none. No new screen; the existing Update button, banner and Updates row of `045`/`047` apply to the new install kind unchanged.

## Clarifications

### Session 2026-12-21

- Q: Why change the Linux packaging again? → A: a `.deb`/`.rpm` install cannot update itself, and the repository of `054` still makes the user run `sudo apt upgrade`; the user reported that Coris "shows the update but cannot install it". Zed installs on Linux into the user's home and replaces itself there with no root; Coris does the same.
- Q: Which Linux downloads stay? → A: only the tarball. The AppImage, `.deb`, `.rpm` and the apt/dnf repository are removed from the release (user decision).
- Q: What happens to people who installed a `.deb`/`.rpm`, added the repository, or run an AppImage? → A: nothing is done for them (user decision). The README and the first release notes of this feature say to remove the old install and run the script. Their Coris keeps working; it no longer finds a newer version in its own format.
- Q: Does the script also install on macOS? → A: yes, like Zed's (user decision): one command for both systems.
- Q: Does the script check what it downloads? → A: yes, the file's SHA-256 against the release's `SHA256SUMS.txt`, with tools every supported system has. The app's own updates keep checking the minisign signature as today (`045`).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Install on Linux with one command (Priority: P1)

A Linux user pastes the README's one command into a terminal. Coris is installed in their home folder without a password prompt, shows up in the desktop's app launcher with its icon, and `coris` starts it from a terminal.

**Why this priority**: it is the new way to get Coris on Linux; nothing else in this feature matters without it.

**Independent Test**: on a clean supported Ubuntu and a clean supported Fedora desktop, run the command as a normal user; Coris appears in the launcher with its icon and opens from there and from `coris` in a new terminal.

**Acceptance Scenarios**:

1. **Given** a supported Linux x86_64 desktop with no Coris, **When** the user runs the install command as a normal user, **Then** Coris is placed in `~/.local/coris.app`, `~/.local/bin/coris` starts it, and nothing outside the user's home is written.
2. **Given** the install has finished, **When** the user opens the desktop's app launcher, **Then** Coris is listed with its icon, and choosing it opens Coris.
3. **Given** `~/.local/bin` is not on the user's `PATH`, **When** the install finishes, **Then** it prints the line to add for the user's shell, and edits no shell file.
4. **Given** Coris is already installed by the script, **When** the user runs the command again, **Then** the installed copy is replaced by the newest release of the channel, and the launcher entry still opens it.
5. **Given** the downloaded file does not match its checksum in the release's list, **When** the script checks it, **Then** it stops with a message saying so, and the existing install (if any) is untouched.

---

### User Story 2 - A Linux install updates itself (Priority: P1)

A user who installed with the script sees the title bar's Update button when a newer release is out, as macOS users do today. Pressing it downloads and checks the update; Coris restarts into the new version. No password, no terminal.

**Why this priority**: it is the problem reported: Linux shows the update but cannot install it.

**Independent Test**: install release N with the script, publish N+1 (a test release), press Update in Coris N, restart; Coris N+1 runs from the same place and the launcher entry still opens it.

**Acceptance Scenarios**:

1. **Given** Coris installed by the script in a folder the user can write, **When** a newer release of the chosen channel is found, **Then** Coris offers Update exactly as it does for a macOS app (`045`, `047`), not only "Release notes".
2. **Given** the user pressed Update, **When** the download finishes and its signature and checksum verify, **Then** Coris restarts into the new version, and the whole `coris.app` folder is the new release's (no file of the old one is left).
3. **Given** the download or its check fails, or the folder cannot be replaced, **When** Coris reports it, **Then** the installed version is unchanged and still starts.
4. **Given** "Install updates automatically" is Off, **When** time passes, **Then** Coris neither checks nor downloads on its own (`045` FR-002 unchanged).
5. **Given** Coris runs from a folder the user cannot write, from a source build, or with a `managed-by-package-manager` file beside its executable, **When** a newer release is found, **Then** Coris only announces it, as today.

---

### User Story 3 - Install on macOS with the same command (Priority: P2)

A macOS user runs the same command. `Coris.app` is placed in `/Applications`, and `coris` in a terminal opens it.

**Why this priority**: macOS already has a download that updates itself; the command is a convenience that keeps one install line for both systems.

**Independent Test**: on an Apple silicon Mac and an Intel Mac with no Coris, run the command; Coris opens from Launchpad and from `coris`, and it is the build for that Mac's processor.

**Acceptance Scenarios**:

1. **Given** a Mac with no Coris, **When** the user runs the command, **Then** `Coris.app` for the Mac's processor is in `/Applications`, it opens without a damaged-app warning, and `~/.local/bin/coris` opens it.
2. **Given** `Coris.app` already in `/Applications`, **When** the command runs again, **Then** it is replaced by the newest release of the channel.
3. **Given** the user cannot write `/Applications`, **When** the command runs, **Then** it stops with a message naming the problem, and changes nothing.
4. **Given** the install has finished, **When** a newer release is out, **Then** Coris updates itself as a macOS app does today.

---

### User Story 4 - Stable or Preview (Priority: P2)

A user who wants pre-releases sets the channel when running the command; the script installs the newest Preview release, and Coris then follows the channel chosen in its settings.

**Why this priority**: Coris is in pre-release now; until a final release exists, Stable has nothing to install (Edge Cases).

**Independent Test**: run the command with the Preview channel set; the newest pre-release is installed. Run it without; the newest final release is installed.

**Acceptance Scenarios**:

1. **Given** no channel is set, **When** the command runs, **Then** the newest final (non-pre-release) release is installed.
2. **Given** the Preview channel is set, **When** the command runs, **Then** the newest release, pre-releases included, is installed.
3. **Given** a channel name other than Stable or Preview, **When** the command runs, **Then** it stops and names the accepted values.

---

### User Story 5 - The release builds only what is used (Priority: P2)

A maintainer cuts a release. Linux gets one tarball; no AppImage, `.deb`, `.rpm` or package repository is built, signed, checked or published. The release still fails before publishing when anything it does build is wrong, including the install script.

**Why this priority**: every unused format costs build time, secrets and checks, and can fail a release for no user.

**Independent Test**: run the release workflow for a test tag; the draft holds the macOS zips, the Linux tarball, `SHA256SUMS.txt` and its signature (and the install script, if the plan hosts it there); the install script installs the draft's tarball in a clean container.

**Acceptance Scenarios**:

1. **Given** a release tag, **When** the release workflow runs, **Then** it builds no AppImage, `.deb` or `.rpm`, needs no package signing key, and starts no repository publishing.
2. **Given** the Linux tarball, **When** it is unpacked, **Then** it holds one `coris.app` folder with the program, the launcher entry and the icon in the places the script and the updater expect.
3. **Given** a draft release, **When** the release checks run, **Then** the install script installs the draft's Linux tarball in a clean supported container as a normal user and the installed `coris --version` reports the release's version; a failure stops the release before it is published.
4. **Given** the package repository of `054`, **When** this feature ships, **Then** its workflow, scripts and secrets are removed, and nothing publishes to it again.

### Edge Cases

- Linux on a processor other than x86_64 (no tarball exists): the script stops and says the processor is not supported yet; nothing is written.
- A system other than Linux or macOS: the script stops and names the supported systems.
- Neither `curl` nor `wget`: the script stops and says to install one.
- Stable chosen while no final release exists yet: the script stops and suggests the Preview channel.
- No network, or the release site answers with an error: the script stops with the reason; nothing is written.
- Coris is running while the script replaces it: the running copy keeps running; the next start runs the new one.
- An install interrupted halfway (the script killed, disk full): the previous `coris.app` is either still whole or already replaced, never a mix; files the script downloaded go to a temporary folder that is removed.
- `~/.local/bin/coris` exists and is not the script's link (another program): the script replaces it only when it is a link; otherwise it stops and says why.
- The launcher's caches are not refreshed by the system: the script refreshes them when the usual tools are present and does not fail without them.
- A Linux install that was copied somewhere else by hand (still a `coris.app` folder): it updates itself in place if its folder is writable, announces otherwise.
- An AppImage, `.deb` or `.rpm` of an earlier version: it keeps running and finds no newer release in its own format; the user follows the README to switch (Clarifications).
- A distribution that packages Coris itself: it adds the `managed-by-package-manager` file (`045`), and Coris only announces new versions.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The project MUST provide one install script, reachable at a fixed public address that does not change between releases, that installs the newest release of the chosen channel on Linux x86_64 and on macOS (Apple silicon and Intel). The README's install section MUST show it as one command.
- **FR-002**: The script MUST choose the release from the project's published releases: Stable (default) is the newest final release; Preview is the newest release including pre-releases. The channel MUST be chosen with one environment variable; other values MUST stop the script with the accepted values.
- **FR-003**: The script MUST verify the downloaded file's SHA-256 against the release's `SHA256SUMS.txt` before changing anything, and MUST stop without changes when it does not match or the list cannot be read.
- **FR-004**: On Linux the script MUST, as the user and without asking for a password: put the release's `coris.app` folder at `~/.local/coris.app`, replacing an existing one as a whole; make `~/.local/bin/coris` a link to the program inside it; install the launcher entry under `~/.local/share/applications/` with its program and icon given as full paths inside `~/.local/coris.app`; and refresh the launcher's caches when the tools for it exist. It MUST write nothing outside the user's home.
- **FR-005**: On macOS the script MUST put the release's `Coris.app` for the Mac's processor in `/Applications`, replacing an existing one as a whole, and make `~/.local/bin/coris` a link to its program.
- **FR-006**: The script MUST NOT edit shell startup files. When `~/.local/bin` is not on `PATH`, it MUST print the line to add for the user's shell.
- **FR-007**: The script MUST work with `curl` or `wget` and the tools a default Linux desktop and macOS have, MUST stop with a clear message for an unsupported system, processor or missing download tool, and MUST remove its temporary files on every exit.
- **FR-008**: Coris MUST classify a Linux executable inside a `coris.app` folder (the tarball's layout) whose parent folder it can write as self-updating, wherever that folder is; this replaces the AppImage install kind. All other rules of `045` FR-001 stay: a source build, a `managed-by-package-manager` file beside the executable, or a folder it cannot write make it announce-only. Tests: the table of paths and environments.
- **FR-009**: A self-updating Linux install MUST update from the release's Linux tarball with the same download, minisign and checksum checks, staging, restart and failure handling as the macOS app (`045`, `047`); the whole `coris.app` folder MUST be replaced, and a failure at any step MUST leave the installed version whole and startable.
- **FR-010**: The release MUST build, for Linux, only the tarball, laid out as one `coris.app` folder holding the program, the launcher entry and the icon; it MUST NOT build an AppImage, `.deb` or `.rpm`, and MUST NOT need a package signing key.
- **FR-011**: The release checks MUST run the install script against the draft's Linux tarball in a clean supported container as a normal user, and check that the installed program starts and reports the release's version, before the release is published. A failure MUST stop the release.
- **FR-012**: The package repository of `054` (its workflow, scripts, key handling and the trigger from the release workflow) MUST be removed, with the app code that only served removed formats: the AppImage install kind and its asset, and the update command hint for package installs.
- **FR-013**: The README MUST describe the install command for both systems, the Preview channel, how to remove an install (the folder, the link and the launcher entry), and that earlier AppImage, `.deb`, `.rpm` and repository installs no longer receive new versions and should be removed before running the script. The first release with this feature MUST say the same in its notes.
- **FR-014**: `docs/ARCHITECTURE.md` MUST describe the new install kind, the tarball's layout and the install script, and drop the removed formats.

### Key Entities

- **Install script**: one public script; inputs are the system, the processor and the channel; output is an installed Coris or a message saying why not.
- **Linux tarball**: the only Linux download of a release; one `coris.app` folder (program, launcher entry, icon, license). Its name in `SHA256SUMS.txt` is what the script and the updater look up.
- **Install kind**: how Coris was installed: macOS app, Linux `coris.app` folder (both self-updating when writable), or announce-only.

## Deviations

- `045` FR-001 names the Linux AppImage as the self-updating Linux install; this spec replaces it with the Linux `coris.app` folder (FR-008) and removes the AppImage. `045`'s spec is updated to point here.
- `046` (the `.deb` and `.rpm`) and `054` (the apt/dnf repository) are withdrawn by FR-010 and FR-012; their specs are marked as replaced by this one.
- The script checks the SHA-256 only, not the minisign signature, because minisign is not installed by default; the app's updates still check the signature (Clarifications).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: On a clean supported Linux desktop, a new user goes from the README to Coris open from the app launcher, with its icon, with one pasted command and no password, in under 2 minutes on a normal connection.
- **SC-002**: A Linux install by the script goes from "a newer version is out" to running it with one press of Update and a restart, with no terminal and no password.
- **SC-003**: Every release publishes one Linux download instead of four, and the release needs no package signing key and no second publishing workflow.
- **SC-004**: No release is published whose install script fails to install its own Linux tarball (FR-011).
- **SC-005**: A failed install or update never leaves Coris unable to start: the previous version still starts in 100% of the failure cases listed in Edge Cases.

## Assumptions

- Supported Linux systems are those of `046` (Ubuntu 24.04 or later, Debian 13, Fedora 41 or later, x86_64); the tarball's program needs the same system libraries it needs today, which the README lists for systems that lack them.
- The release's `SHA256SUMS.txt`, its minisign signature, the macOS zips and their signing and notarization stay as they are.
- The macOS app's program in `Coris.app` starts Coris when run from a terminal, so the `coris` link points at it; no separate command-line tool is added.
- Data, settings and the trusted-folder list are stored outside the install and survive replacing it, as today.
- An existing `.deb`/`.rpm` or repository source is never removed by Coris or the script; the user removes it (FR-013).
- Linux on arm64 stays out of scope, as before.
