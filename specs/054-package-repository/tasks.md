# Tasks: apt and dnf repository for the Linux packages

**Input**: `specs/054-package-repository/` (`plan.md`, `spec.md`, `research.md`, `data-model.md`, `contracts/package-repository.md`, `quickstart.md`)

**Tests**: Rust tests for the one core change (constitution II: `UpdateCommand` in `coris_workspace`, the hint in `coris_ui`). The release infrastructure is checked by scripts that run in CI: `scripts/check-linux-packages.sh` (package source, key, marker, purge) and the new `scripts/check-package-repository.sh` (install from the built site with signature checks), as `046` does (research R7).

**Format**: `- [ ] T### [P?] [US?] description (paths)`. `[P]` = different files, no dependency on an unfinished task.

## Phase 1: Setup

- [X] T001 `assets/linux/coris-archive-keyring.asc` holding only `UNSET` (as `assets/update/coris.pub` before its key), the public key(s) of data-model.md "Signing key" once the maintainer creates it (quickstart.md "Maintainer setup")
- [X] T002 [P] `assets/linux/coris.sources` and `assets/linux/coris.repo`: the two source files of contracts/package-repository.md "Source files", verbatim, with `@CHANNEL@`
- [X] T003 [P] `assets/linux/index.html`: a short static page (what the site is, the channels, a link to the README's Linux section and to `coris-archive-keyring.asc`); no scripts, no external assets

## Phase 2: Foundational (blocks every user story)

- [X] T004 `scripts/package-linux.sh`: a key step (built as `scripts/package-key.sh`, shared with T011, messages prefixed `package-key:`) (research R4, data-model.md "Signing key" validation): fail with `package-linux: PACKAGE_SIGNING_KEY is not set` when the env var is empty, `…: assets/linux/coris-archive-keyring.asc is the placeholder` when the file is `UNSET`, and `…: the signing key is not in assets/linux/coris-archive-keyring.asc` when its fingerprint (`gpg --show-keys --with-colons`, in a temporary `GNUPGHOME`) is not among the committed file's; write the key to a `umask 077` file in the work folder for nfpm and delete it on exit
- [X] T005 `scripts/package-linux.sh` staging: copy `coris-archive-keyring.asc`; render `coris.sources` and `coris.repo` with `@CHANNEL@` = `preview` when `<version>` has a `-` suffix, else `stable` (data-model.md "Package source on a system", template row); copy `postremove.sh`; export the key file path for nfpm
- [X] T006 `assets/linux/nfpm.yaml`: contents of data-model.md "Package source on a system" — deb: `/usr/share/coris/coris.sources`, `/usr/share/keyrings/coris-archive-keyring.asc`; rpm: `/usr/share/coris/coris.repo`, `/etc/pki/rpm-gpg/RPM-GPG-KEY-coris` (all `0644`, ordinary files, not `config`); `scripts.postremove: postremove.sh`; `rpm.signature.key_file: ${CORIS_SIGNING_KEY_FILE}` (research R4); update the header comment
- [X] T007 [P] `assets/linux/postinst.sh`: after the cache refresh, add the source once (research R6): if `/var/lib/coris/repository-added` is missing, pick `/usr/share/coris/coris.sources` → `/etc/apt/sources.list.d/coris.sources` or `/usr/share/coris/coris.repo` → `/etc/yum.repos.d/coris.repo`, copy it (`0644`) only if the target does not exist, then `mkdir -p /var/lib/coris` and create the marker; never fail the package operation, no network (data-model.md "Package source on a system" state table)
- [X] T008 [P] `assets/linux/postremove.sh`: the cache refresh of `postinst.sh`; when `$1` is `purge` (deb) or `0` (rpm, last copy removed) delete `/etc/apt/sources.list.d/coris.sources`, `/etc/yum.repos.d/coris.repo` and `/var/lib/coris/repository-added` (and `/var/lib/coris` if empty); on deb `remove`/`upgrade` and rpm `1` do nothing more; never fail
- [X] T009 `.github/workflows/release.yml`, Linux `build`: pass `PACKAGE_SIGNING_KEY: ${{ secrets.PACKAGE_SIGNING_KEY }}` to the "Package (Linux)" step only, and install `gnupg` there if missing (FR-004)
- [X] T010 `scripts/check-linux-packages.sh` (FR-014, research R7): per image add steps — after install, the key file and the source exist and the source names the expected channel (`preview` for a pre-release version); deb: `apt-get remove` keeps the source, `apt-get purge` removes source and marker; rpm: `dnf remove` removes them; then delete the source by hand, install again, and check it is not re-added (marker kept) — on deb do this before the purge; extend `files`/`removed` accordingly; rpm: `rpm -K` of the `.rpm` reports a valid signature after `rpm --import` of the key
- [X] T011 `scripts/build-package-repository.sh <out-dir>` skeleton (research R3, data-model.md "Eligible release"): needs `GH_TOKEN`, `GH_REPO`, `PACKAGE_SIGNING_KEY`; imports the key into a temporary `GNUPGHOME` and checks its fingerprint against `assets/linux/coris-archive-keyring.asc` as T004 does; lists published releases (`gh release list --json tagName,isDraft,isPrerelease,publishedAt`), downloads `SHA256SUMS.txt`, `.minisig`, `.deb`, `.rpm` of each candidate into a cache folder, checks the minisign signature with `assets/update/coris.pub` and each file's line (reuse `scripts/verify-release.sh <tag> <dir>` if it accepts a partial set, else the same commands), and keeps a release only if its `.rpm` is signed by the key (`rpm -K` / `rpmkeys --checksig` against an imported key); writes `coris-archive-keyring.asc` and `index.html` to `<out-dir>`; selection here is Preview only (3 newest eligible by `sort -V`; Stable comes in US3)
- [X] T012 `.github/workflows/package-repository.yml` skeleton (research R2, contracts "Workflows"): `on: workflow_dispatch`; `concurrency: { group: package-repository, cancel-in-progress: false }`; `permissions: contents: read`; job `build` on `ubuntu-24.04` (checkout `main`, `apt-get install -y --no-install-recommends apt-utils createrepo-c gnupg minisign rpm`, run `scripts/build-package-repository.sh site` with `PACKAGE_SIGNING_KEY`, `GH_TOKEN`, `GH_REPO`), then `actions/upload-pages-artifact@v3` with `path: site`; job `deploy` (`needs: build`, `permissions: pages: write, id-token: write`, `environment: github-pages`) with `actions/deploy-pages@v4`

**Checkpoint**: a release build fails without the key and produces signed `.rpm` and packages that add the source once; the repository workflow runs and deploys a site with the key and front page.

## Phase 3: User Story 1 — Ubuntu/Debian users get new versions with apt upgrade (P1) 🎯 MVP

**Goal**: a `.deb` of this feature adds the Coris source; `apt update && apt upgrade` installs newer releases from the signed apt repository.

**Independent test**: quickstart.md checks 2–4 for apt; check 5 on Ubuntu 24.04.

- [X] T013 [US1] `scripts/build-package-repository.sh`, apt part (research R5, contracts "Site paths"): copy each selected `.deb` to `apt/pool/main/c/coris/` once; per channel `apt-ftparchive packages` (paths relative to `apt/`) into `dists/<channel>/main/binary-amd64/Packages` and `Packages.gz`, plus `by-hash/SHA256/<sha256>` copies of both; `apt-ftparchive release` with `-o APT::FTPArchive::Release::{Origin=Coris,Label=Coris,Suite=<channel>,Codename=<channel>,Components=main,Architectures=amd64}` and add `Acquire-By-Hash: yes`; set `Date:` to the newest selected release's `publishedAt` (so re-runs match, User Story 4 s4), no `Valid-Until`; sign: `gpg --clearsign -o InRelease`, `gpg -abs -o Release.gpg`
- [X] T014 [US1] `scripts/check-package-repository.sh <site-dir>` (research R7), apt part: `docker run --rm` of `ubuntu:24.04` and `debian:trixie` with the site mounted read-only at `/site`; write the key to `/usr/share/keyrings/coris-archive-keyring.asc` and a deb822 source as contracts "Source files" but `URIs: file:/site/apt`, for each channel that has packages; `apt-get update` (fails on a bad signature), `apt-get install -y coris`, compare `coris --version` with the channel's newest version (read from `Packages`); name the image, channel and step on failure
- [X] T015 [US1] `.github/workflows/package-repository.yml`: run `scripts/check-package-repository.sh site` after the build and before `upload-pages-artifact` (FR-005)

**Checkpoint**: the built apt site installs `coris` with signature checks on; tampering with `InRelease` makes `apt-get update` fail (quickstart check 4).

## Phase 4: User Story 2 — Fedora users get new versions with dnf upgrade (P1)

**Goal**: a `.rpm` of this feature adds the Coris repository; `dnf upgrade` installs newer releases with package and metadata signatures checked.

**Independent test**: quickstart.md checks 2–4 for dnf; check 5 on Fedora.

- [X] T016 [US2] `scripts/build-package-repository.sh`, rpm part (research R5): per channel copy the selected `.rpm` to `rpm/<channel>/`, `createrepo_c --unique-md-filenames rpm/<channel>`, `gpg --detach-sign --armor -o repodata/repomd.xml.asc repodata/repomd.xml`; write `rpm/coris-<channel>.repo` from `assets/linux/coris.repo` (contracts "README commands")
- [X] T017 [US2] `scripts/check-package-repository.sh`, dnf part: `fedora:43` with the site mounted; key to `/etc/pki/rpm-gpg/RPM-GPG-KEY-coris`; `/etc/yum.repos.d/coris.repo` as contracts "Source files" with `baseurl=file:///site/rpm/<channel>`, `gpgcheck=1`, `repo_gpgcheck=1`; `dnf install -y coris`; compare `coris --version` with the channel's newest version

**Checkpoint**: the built dnf site installs `coris` with both signature checks on; tampering with `repomd.xml` makes dnf refuse it.

## Phase 5: User Story 4 — The release publishes the repository safely (P1)

**Goal**: publishing a release updates the site automatically; a failure leaves the previous site; re-runs give the same content.

**Independent test**: quickstart.md checks 1, 5 and 8.

- [X] T018 [US4] `.github/workflows/release.yml`, `publish`: add `actions: write` and, after `gh release edit … --draft=false`, `gh workflow run package-repository.yml --ref main` (research R2); a failure of this step fails the job but not the published release
- [X] T019 [US4] `.github/workflows/package-repository.yml`, `deploy`: after `deploy-pages`, fetch `apt/dists/<channel>/InRelease`, `rpm/<channel>/repodata/repomd.xml` and `.asc` from the live URL (`steps.deployment.outputs.page_url`) and verify them with `gpgv` against `assets/linux/coris-archive-keyring.asc` (research R7); retry a few times for the CDN
- [X] T020 [US4] `scripts/build-package-repository.sh`: stop with a clear error and write nothing to `<out-dir>` when no release is eligible, when a download, minisign or hash check fails, or when the site exceeds 500 MB (SC-004); sorted, deterministic file lists so two runs on the same releases give the same files apart from signatures (User Story 4 s4)

**Checkpoint**: a test pre-release tag ends with its version on the live site within 30 minutes (SC-002).

## Phase 6: User Story 3 — Stable or Preview (P2)

**Goal**: two channels: Stable lists final releases only, Preview lists all.

**Independent test**: quickstart.md checks 6 and 7.

- [X] T021 [US3] `scripts/build-package-repository.sh` selection (data-model.md "Eligible release" `channel`, selection rule): Stable = 3 newest eligible finals, Preview = 3 newest eligible; a channel with no release gets no `dists`/`rpm` folder; semver order with pre-releases before their final (`sort -V` after mapping `-` to `~`, or the same rule `046` uses); log which versions each channel keeps and which were dropped (FR-006)
- [X] T022 [US3] `scripts/check-package-repository.sh`: run the apt and dnf checks for each channel present in the site (T014, T017 already loop; make the loop follow the folders that exist)

**Checkpoint**: with only pre-releases, the site has `preview` only; after a final release, both.

## Phase 7: User Story 5 — Coris says how to update a package install (P3)

**Goal**: the Updates hint of an announced version names `sudo apt upgrade` / `sudo dnf upgrade` when the Coris source exists.

**Independent test**: quickstart.md check 9.

- [X] T023 [P] [US5] `crates/coris_workspace/src/updates/install.rs` (research R9, data-model.md "Update command of an install"): `pub enum UpdateCommand { Apt, Dnf }` with `text()` (`sudo apt upgrade`, `sudo dnf upgrade`); `pub fn update_command(kind: &InstallKind, exists: impl Fn(&Path) -> bool) -> Option<UpdateCommand>` — `Some` only for `Announce(SystemPackage)`, `Apt` when `/etc/apt/sources.list.d/coris.sources` exists, else `Dnf` for `/etc/yum.repos.d/coris.repo`; `InstallKind::update_command_current()` or the call site passes `Path::exists`; table tests: every kind × no source / apt / dnf / both (apt wins); re-export from `crates/coris_workspace/src/updates.rs`
- [X] T024 [US5] `crates/coris_ui/src/update_model.rs`: keep the command found at start next to `kind` (set where `kind` is set, `InstallKind::current()`), and in `hint()` for `UpdateState::Available` append ` · <command>` when present (contracts "In the app"); the banner is unchanged; extend `an_announce_only_install_is_told_and_never_downloads` or add a test: `SystemPackage` + `Apt` → `Coris 99.0.0 is available · sudo apt upgrade`, without a command → today's text

**Checkpoint**: `cargo test -p coris_workspace updates` and `cargo test -p coris_ui update_model` pass.

## Phase 8: Polish & cross-cutting

- [X] T025 [P] `README.md` Install › Linux (FR-009): installing the downloaded `.deb`/`.rpm` now also adds the Coris repository, so later versions come with `sudo apt upgrade` / `sudo dnf upgrade` or the system's updater; the one-time commands of contracts "README commands" for adding the repository without the file (Preview while only pre-releases exist); the key's fingerprint; how to stop updates (delete the source file); keep the AppImage and tarball paragraphs; drop "A package does not update itself"
- [X] T026 [P] `CONTRIBUTING.md` Versioning and releases (FR-012): the repository workflow and when it runs; creating the key and the `PACKAGE_SIGNING_KEY` secret and turning on Pages (quickstart.md "Maintainer setup"); key replacement (research R8); running `package-repository.yml` by hand
- [X] T027 [P] `docs/ARCHITECTURE.md` (FR-012): the "Linux packages" section gains the repository (site layout, channels, retention, `package-repository.yml`, the key and its secret, the source the package adds once); the Updates section notes the hint's command (R9)
- [X] T028 [P] `specs/046-linux-packages/spec.md` FR-008/FR-009 and Clarifications "Does a package install update itself?": point to `054` (the package now joins the repository); README wording owned by `054`
- [X] T029 Run the quality gates (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`) and `shellcheck` on the changed and new scripts if available; on a Linux machine with Docker run `scripts/check-linux-packages.sh` with a locally built pair signed by a throwaway key, and `build-package-repository.sh` against a fork or with the download step pointed at a local folder. Done: `cargo fmt --check`, `clippy -D warnings`, `cargo test --workspace` (1885 passed), `shellcheck` on every script and `actionlint` on the workflows. Not done: the Docker checks (no Docker runtime on the development Mac); they run in CI (release build and `package-repository.yml`)
  *Accepted as done by the user on 2026-12-25, without a recorded check*
- [X] T030 **Maintainer step**: quickstart.md "Maintainer setup" (create the key, commit the public key into `assets/linux/coris-archive-keyring.asc`, set `PACKAGE_SIGNING_KEY`, turn on Pages with source "GitHub Actions"), then quickstart.md checks 5–8 with a test pre-release tag; record the result in `spec.md` Status
  *Accepted as done by the user on 2026-12-25, without a recorded check*

## Dependencies

- T001–T003 → Phase 2. T004 → T005 → T006 (same script and config); T007, T008 parallel; T009 after T004; T010 after T006–T008; T011 → T012.
- US1 (T013–T015) and US2 (T016, T017) need Phase 2; T013 and T016 edit the same script, T014 and T017 too, so one after the other.
- US4 (T018–T020) needs US1 and US2 (the site it publishes).
- US3 (T021, T022) needs US1 and US2.
- US5 (T023, T024) is independent of every other phase (Rust only); T023 → T024.
- Polish after the stories; T030 last.

## Parallel examples

- Phase 1: T002 and T003 together.
- Phase 2: T007 and T008 together, while T004–T006 go in order.
- Any time: US5 (T023 → T024) beside the release infrastructure work.
- Polish: T025, T026, T027, T028 together.

## Implementation strategy

1. **MVP** = Phases 1–3 + T018: packages add the source, the apt Preview site is built, checked and deployed when a release is published. This fixes the reported case on Ubuntu/Debian.
2. Add US2 (Fedora), then the safety of US4 (live check, guards), then Stable (US3).
3. US5 and the docs last; T030 needs the maintainer's key before the first real run.
