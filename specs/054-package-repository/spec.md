# Feature Specification: apt and dnf repository for the Linux packages

**Feature Branch**: `ci/054-package-repository` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-21

**Status**: Draft

**Replaced**: the apt/dnf repository is withdrawn; Linux installs and updates through [`056-install-script`](../056-install-script/spec.md).

**Input**: User description: apt/dnf repository on GitHub Pages so .deb/.rpm installs of Coris update through the package manager (apt upgrade / dnf upgrade). The release workflow, after the release is verified and published, builds a signed apt repository (apt-ftparchive, InRelease/Release.gpg) and a signed rpm repository (createrepo_c, repomd.xml.asc, packages signed or gpgcheck via repo metadata) from the release's .deb and .rpm and publishes them to GitHub Pages (orphan gh-pages branch force-pushed, keeping only the last few versions to stay under Pages' 1 GB limit). Stable and Preview (pre-release) channels as separate suites/repos. A new OpenPGP signing key kept as a repository secret (minisign cannot be used by apt/dnf); public key published on the Pages site; workflow fails without publishing when the secret is missing. README Linux install section: one-time commands to add the key and source for apt and dnf, then install/upgrade; the plain .deb/.rpm download stays. In the app: a package install stays announce-only (045/046), and the announce banner/hint may name the upgrade command. Cost: $0 on GitHub Pages (public repo). Builds on 045-auto-update and 046-linux-packages, which deferred the repository to a later spec. Out of scope: PPA/COPR, arm64, signing the .deb/.rpm files themselves beyond what the repository needs.

**Design reference**: none. No new screen; at most the text of the existing announce banner and Updates hint of `045` changes (FR-010).

## Clarifications

### Session 2026-12-21

- Q: Why a repository? → A: a `.deb`/`.rpm` install only announces a new version (`045` FR-001, `046` FR-008), and the user reported that as "Linux shows the update but cannot install it". With a repository, the system's own updater (`apt upgrade`, `dnf upgrade`, the Software/Discover update list) installs new versions; Coris still never replaces files a package manager owns.
- Q: Where is it hosted, and what does it cost? → A: GitHub Pages of the public `shoaldev/coris` repository: no cost. Pages allows a 1 GB site and about 100 GB of transfer a month; one release's `.deb` and `.rpm` are about 66 MB together, so the repository keeps only the newest few versions (FR-006).
- Q: Why not a PPA or COPR? → A: both rebuild from source on their own builders (Launchpad builds have no network); Coris's Rust and GPUI build does not fit that. Out of scope.
- Q: Why a new key? → A: apt and dnf verify OpenPGP signatures only; the minisign key that signs `SHA256SUMS.txt` cannot be used.
- Q: Does installing the downloaded `.deb`/`.rpm` also add the repository? → A: yes, as Chrome's and VS Code's packages do. The package carries the repository source and the public key, so one install of the file is enough for every later upgrade, and an existing `.deb`/`.rpm` install joins the repository with its next manual upgrade. The source names the channel of the package's own version: a pre-release adds Preview, a final release adds Stable. This changes `046` FR-002 (Deviations).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Ubuntu/Debian users get new versions with apt upgrade (Priority: P1)

A user on Ubuntu adds the Coris repository once (two commands from the README), installs Coris with `sudo apt install coris`, and from then on new versions arrive with `sudo apt upgrade` or the system's update tool, like any other app.

**Why this priority**: it is the problem reported: a package install sees the new version but cannot get it without downloading a file by hand.

**Independent Test**: on a clean supported Ubuntu, run the README's commands, install `coris`, publish a newer test release, then `sudo apt update && sudo apt upgrade` installs it with no warning about signatures.

**Acceptance Scenarios**:

1. **Given** a clean supported Ubuntu or Debian, **When** the user installs a downloaded `.deb` of this feature or later (`sudo apt install ./coris-<v>-linux-x86_64.deb`), **Then** the Coris source and key are added with it, and the next `sudo apt update && sudo apt upgrade` after a newer release installs that release with no other step.
2. **Given** a clean supported Ubuntu or Debian, **When** the user runs the README's one-time commands and `sudo apt install coris`, **Then** Coris installs from the repository with its dependencies, and apt reports no unsigned or untrusted source.
3. **Given** Coris N installed from the repository and release N+1 published, **When** the user runs `sudo apt update && sudo apt upgrade` (or the desktop's update tool), **Then** Coris N+1 is installed.
4. **Given** Coris N installed earlier from the downloaded `.deb`, **When** the user adds the repository and upgrades, **Then** the same `coris` package is upgraded in place (no conflict, no second copy).
5. **Given** a repository file whose signature does not match the published key, **When** apt reads it, **Then** apt refuses it and installs nothing from it.

---

### User Story 2 - Fedora users get new versions with dnf upgrade (Priority: P1)

The same as User Story 1 with the `.rpm`: the user adds the repository once, `sudo dnf install coris`, and `sudo dnf upgrade` brings new versions.

**Why this priority**: Fedora is the other family `046` supports.

**Independent Test**: on a clean supported Fedora, add the repository with the README's command, install, publish a newer test release, then `sudo dnf upgrade` installs it with signature checks on.

**Acceptance Scenarios**:

1. **Given** a clean supported Fedora, **When** the user installs a downloaded `.rpm` of this feature or later, **Then** the Coris repository and key are added with it, and a later `sudo dnf upgrade` installs a newer release.
2. **Given** a clean supported Fedora, **When** the user runs the README's one-time command and `sudo dnf install coris`, **Then** Coris installs, and dnf checks the repository's signature (it is not turned off).
3. **Given** Coris N installed from the repository and release N+1 published, **When** the user runs `sudo dnf upgrade`, **Then** Coris N+1 is installed.

---

### User Story 3 - Stable or Preview (Priority: P2)

A user picks Stable (final releases only) or Preview (pre-releases too) when adding the repository, matching the Updates channel of `045`.

**Why this priority**: every release today is a pre-release (`0.1.0-alpha.N`); without Preview the repository would be empty until `0.1.0`.

**Independent Test**: publish a pre-release and then a final release; a Stable source offers only the final one, a Preview source offers both, the newest first.

**Acceptance Scenarios**:

1. **Given** a published pre-release, **When** a Stable source is updated, **Then** it does not offer it; a Preview source does.
2. **Given** a published final release, **When** either source is updated, **Then** both offer it.
3. **Given** a Preview user on `0.1.0-alpha.9`, **When** `0.1.0` is published, **Then** the upgrade installs `0.1.0` (versions order as in `046` FR-004).

---

### User Story 4 - The release publishes the repository safely (Priority: P1)

The maintainer pushes a `v*` tag as today; after the release is verified and published, the workflow updates the repository on its own. A missing signing key or a failed step leaves the repository as it was.

**Why this priority**: a broken or unsigned repository makes `apt update` fail for every user who added it.

**Independent Test**: run the workflow on a test tag with and without the signing secret; check the published site, and that without the secret nothing is published and the job fails.

**Acceptance Scenarios**:

1. **Given** a tag whose release passed the verify job and was published, **When** the repository job runs, **Then** the site holds the new version's `.deb` and `.rpm` in the right channels, signed metadata, and the public key.
2. **Given** the signing secret is missing, **When** the repository job runs, **Then** it fails and the site is unchanged; the GitHub release itself stays published.
3. **Given** the job has built the site, **When** it checks it before publishing, **Then** a clean Ubuntu and a clean Fedora container add the repository from the built files, install `coris` with signature checks on, and `coris --version` prints the tag's version; a failure stops the publish.
4. **Given** a re-run for the same tag, **When** the job runs again, **Then** the result is the same site (no duplicate entries).

---

### User Story 5 - Coris says how to update a package install (Priority: P3)

A user whose Coris came from the package sees, in the existing announce banner and Updates hint, how to get the new version instead of only "Release notes".

**Why this priority**: helpful but not required; the system's update tool already shows the new version.

**Independent Test**: run a package install with a newer release offered; the banner and hint name the upgrade command for that system.

**Acceptance Scenarios**:

1. **Given** a package install (`045` `SystemPackage`) and a newer release, **When** the banner shows, **Then** it reads "Coris X is available · Release notes · ×" as today, and the Updates hint adds the update command for the system (`sudo apt upgrade` on a Debian-family system, `sudo dnf upgrade` on a Fedora-family one); nothing is downloaded and nothing is run.

### Edge Cases

- A version is removed from the site by the retention rule while a user is still on it: upgrading still works (only newer versions are needed); installing that exact old version from the repository no longer does (the release page still has the file).
- The release of a tag is published but the repository job fails: the release is fine; the repository stays on the previous version until a re-run succeeds. The maintainer sees the failed job.
- Two tags pushed close together: repository jobs run one at a time, and each builds from the current list of releases, so neither loses the other's version.
- The signing key expires or is replaced: users must fetch the new public key; the README names where it is, and the old key stays valid until the new one is published (FR-008).
- A user removes the Coris source file to stop updates: the next upgrade from a downloaded file does not bring it back (configuration file rule of FR-013).
- A user installed the README's source first and then a downloaded package: the package's source has the same file name and the package keeps the existing file, so there is one source.
- A Preview user installs a final-release `.deb`: the source already exists and is kept; the channel does not switch on its own.
- A user added the repository but also has the AppImage: each install keeps its own update path (`046` Edge Cases).
- A system without network access to GitHub Pages: `apt update` reports the source as unreachable; nothing else changes.
- A distribution older than the supported minimum (`046` Assumptions): the package refuses to install, as from the file.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: After a release passes the verify job and is published (`045` FR-010), the release workflow MUST build an apt repository and a dnf repository from the `.deb` and `.rpm` of the published releases and publish them to the repository's GitHub Pages site.
- **FR-002**: Each repository MUST have two channels: Stable (final releases only) and Preview (final and pre-releases), named as `045`'s Updates channels.
- **FR-003**: The repository metadata MUST be signed with an OpenPGP key kept only as a repository secret; the public key MUST be published on the same site, and the README MUST give its fingerprint. Users MUST NOT need to turn off signature checks.
- **FR-004**: A missing signing secret MUST fail the release workflow before the release is created (as a missing minisign or macOS signing secret does today), since the packages carry the key and the `.rpm` is signed. Once a release is published, a failure of the repository job MUST leave the site as it was; the release itself is not affected.
- **FR-005**: Before publishing, the job MUST install `coris` from the built site on a clean container of the oldest supported Ubuntu and Fedora (`046` Assumptions) with signature checks on, run `coris --version` and compare it with the tag; a failure stops the publish.
- **FR-006**: The site MUST keep the newest 3 versions of each channel and drop older ones, so it stays well under the Pages size limit; the files come from the GitHub releases, not from earlier builds of the site.
- **FR-007**: Publishing MUST replace the whole site in one step (no history of binaries kept in git), and repository jobs MUST NOT run at the same time.
- **FR-008**: The public key file MUST be able to hold more than one key, so a replacement key can be published before the old one stops signing.
- **FR-009**: The README's Linux section MUST give, for apt and for dnf, the one-time commands to add the key and the Stable or Preview source, then the install command; say that upgrades then come through the system's updater; and keep the direct `.deb`/`.rpm` downloads, the AppImage and the tarball.
- **FR-010**: A package install MUST stay announce-only (`045` FR-001, `046` FR-008): Coris downloads nothing and runs nothing for it. Its Updates hint MAY add the system's update command (User Story 5); the command is shown as text only.
- **FR-011**: The tools that build and sign the repository MUST run only in CI, pinned to a version (distribution packages of the pinned runner image, or a pinned download checked by SHA-256); no Rust dependency is added.
- **FR-012**: `docs/ARCHITECTURE.md` and `CONTRIBUTING.md` (Releases) MUST record the repository, the site layout, the key, its secret, and how to replace the key, in the same change.
- **FR-013**: Each `.deb` and `.rpm` MUST also install the Coris repository source (in the system's source folder, under the same file name the README's commands use, so the two never make a duplicate source) and the public key it names. The source MUST point at Preview when the package's version is a pre-release and at Stable otherwise. The package adds the source once per system: an upgrade, also to another channel's version, keeps a source the user changed (another channel) or removed, and does not switch the channel on its own; `apt purge` / `dnf remove` remove the source (and the record that it was added). The key is an ordinary package file, replaced by upgrades, so a new key (FR-008) reaches users through their next upgrade. Installing the package MUST NOT run any network command; the source is used at the next `apt update` / `dnf` run.
- **FR-014**: The install check of `046` FR-007 MUST also check that the source and key are at their paths after install and gone after purge or remove.

### Key Entities

- **Repository site**: the Pages site with the apt repository (per channel: signed index of packages), the dnf repository (per channel: signed metadata), the package files of the kept versions, and the public key.
- **Channel**: Stable or Preview; which releases it lists.
- **Signing key**: OpenPGP key pair; private part only in the repository secret, public part and fingerprint published.

## Deviations

- The input publishes through a force-pushed orphan `gh-pages` branch; `plan.md` (research R1) publishes the site as a GitHub Pages deployment from a workflow instead, which keeps no binaries in git at all (FR-007).
- The input leaves the package files unsigned; the `.rpm` is signed with the same key, because dnf checks package signatures by default (research R4). The `.deb` stays unsigned (apt checks the signed index).
- `046` FR-002 says each package installs the binary, launcher entry, icon and license "and nothing else". This spec adds the repository source and the public key to both packages (FR-013, Clarifications); `046`'s spec is updated to point here.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: On a clean supported Ubuntu and Fedora, a user goes from nothing to Coris installed with one install command (the downloaded file) or at most 3 commands (the README's source), and every later release reaches them through the system's normal update with no extra step.
- **SC-002**: Within 30 minutes of a release being published, its version is offered by the repository in the right channels.
- **SC-003**: No repository state is ever published that fails signature checks or that the workflow's own install check did not pass.
- **SC-004**: The site stays under 500 MB, and hosting costs nothing.
- **SC-005**: A package install never has a file replaced by Coris (`045` SC-003, `046` SC-004 still hold).

## Assumptions

- The repository is public, so GitHub Pages is free; Pages is turned on once by the maintainer (source: GitHub Actions or the `gh-pages` branch, decided in `plan.md`). The site URL is `https://shoaldev.github.io/coris/` unless a custom domain is set later.
- Only x86_64, as in `046`.
- The `.deb` stays unsigned (apt trusts the signed index); the `.rpm` is signed (Deviations).
- The README suggests Preview while every release is a pre-release, and Stable once `0.1.0` is out.
- The maintainer creates the key and stores the secret once; how is written in `CONTRIBUTING.md` (FR-012).
