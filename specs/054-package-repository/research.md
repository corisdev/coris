# Research: apt and dnf repository for the Linux packages

## R1. Hosting and publishing

- **Decision**: GitHub Pages of `corisdev/coris`, published as a **Pages deployment from a workflow** (`actions/upload-pages-artifact` + `actions/deploy-pages`), not a `gh-pages` branch. Pages' source is set once to "GitHub Actions" (`quickstart.md`, maintainer setup). The site URL is `https://corisdev.github.io/coris/`.
- **Rationale**: a deployment replaces the whole site at once and keeps no binaries in git (FR-007) — better than a force-pushed orphan branch, which still sends ~400 MB per push and leaves unreachable objects behind. Pages is free for a public repository; the site limit is 1 GB, the artifact is ~400 MB at most (R5).
- **Alternatives**: orphan `gh-pages` branch (the input; rejected above). Cloudsmith OSS (approval needed, a third party). Cloudflare R2 (account and own domain). PPA/COPR (spec Clarifications).

## R2. Where the repository is built: its own workflow on `main`

- **Decision**: a new workflow `.github/workflows/package-repository.yml`, triggered by `workflow_dispatch` only, on `main`. The release workflow's `publish` job starts it after the release is published (`gh workflow run package-repository.yml --ref main`, `actions: write`). It builds the site from the **list of published releases**, not from one tag. `concurrency: { group: package-repository, cancel-in-progress: false }`.
- **Rationale**:
  - The site is a function of all releases (retention, two channels), so building it from the release list makes every run complete and re-runnable by hand (User Story 4 s4, Edge Cases "two tags").
  - The `github-pages` environment allows deployments from the default branch only; a run on `main` needs no extra environment rule for tags.
  - `GITHUB_TOKEN` cannot trigger `release: published` workflows, but `workflow_dispatch` is allowed.
  - Only one run at a time; GitHub keeps one pending run, the newest, which is the one that matters.
- **Alternatives**: a job inside `release.yml` (runs from the tag's ref, needs a tag rule on `github-pages`, and a re-run rebuilds from an old checkout). `on: release` (not triggered by the workflow's own token).

## R3. Which releases are listed, and how they are checked

- **Decision**: `scripts/build-package-repository.sh` reads the releases with `gh release list`/`gh release view` (published, not drafts). A release is **eligible** when it has `coris-V-linux-x86_64.deb` and `.rpm` and its `.rpm` is signed by the Coris key (R4). Before use, each downloaded file is checked against the release's `SHA256SUMS.txt` and its minisign signature, with `scripts/verify-release.sh`'s rules (key `assets/update/coris.pub`). Stable takes the 3 newest final releases; Preview the 3 newest of all (finals included).
- **Rationale**: the site republishes only what the release already signed. "Signed `.rpm`" marks releases built by this feature, so older ones (no source in the package, unsigned `.rpm`) are left out without a hard-coded first version.
- **Alternatives**: a constant first version (needs editing); trusting the assets without the minisign check (the site would trust whatever the release holds).

## R4. Key, signatures and tools

- **Decision**:
  - One OpenPGP key, **RSA 4096, no expiry**, primary key used for signing, uid `Coris Packages`. Its armored private key, without passphrase, is the secret `PACKAGE_SIGNING_KEY`. Its public key is committed as `assets/linux/coris-archive-keyring.asc` (holds `UNSET` until the maintainer creates the key, like `assets/update/coris.pub`).
  - **apt**: `apt-ftparchive` builds `Packages`, `Packages.gz` and `Release`; `gpg --clearsign` makes `InRelease` and `gpg -abs` makes `Release.gpg`. The `.deb` is not signed (apt trusts the index).
  - **dnf**: the `.rpm` is signed at build time by nfpm (`rpm.signature.key_file`, from the secret, in the Linux build job), so `gpgcheck=1` works; `createrepo_c` builds `repodata/`, and `repomd.xml.asc` is `gpg --detach-sign --armor` of `repomd.xml`, so `repo_gpgcheck=1` works too.
  - Tools: `apt-utils`, `createrepo-c`, `gnupg` from the pinned `ubuntu-24.04` runner's archive (FR-011); nfpm stays the pinned release of `046`.
  - Every job that uses the secret checks that its fingerprint matches the committed public key, and fails when the secret is missing or the file is `UNSET` (FR-004).
- **Rationale**: apt and dnf verify OpenPGP only. RSA 4096 is accepted by every supported apt (gpgv/sqv) and by rpm-sequoia on Fedora; ed25519 would also work but gains nothing here. No expiry avoids the rpm database keeping an expired key (rpm imports a key once); replacement is the R8 procedure. A passphrase stored in a second secret next to the key adds no protection.
- **Alternatives**: re-signing the `.rpm` in the repository job (it would no longer match `SHA256SUMS.txt`); `gpgcheck=0` with only `repo_gpgcheck=1` (works, but users and Fedora's defaults expect signed packages, and dnf5's metadata check is the less exercised path).

## R5. Site layout and size

- **Decision**:

  ```text
  /coris-archive-keyring.asc
  /apt/dists/{stable,preview}/InRelease, Release, Release.gpg
  /apt/dists/{stable,preview}/main/binary-amd64/Packages, Packages.gz, by-hash/SHA256/<hash>
  /apt/pool/main/c/coris/coris-<version>-linux-x86_64.deb (one copy per version, release name)
  /rpm/{stable,preview}/repodata/…, repomd.xml.asc
  /rpm/{stable,preview}/coris-<version>-linux-x86_64.rpm
  /index.html                                               (a short page: what this is, the README link)
  ```

  At most 6 versions (3 + 3, overlapping when finals exist): apt pool ≤ ~200 MB, rpm ≤ ~200 MB, total under 500 MB (SC-004).
- **Rationale**: the standard `dists`/`pool` layout lets apt sources name a suite per channel. Release declares `Acquire-By-Hash: yes` with `by-hash` copies, and createrepo_c's metadata names already carry their checksum, so a client never mixes a new index with an old file while Pages' CDN cache (about 10 minutes) catches up.
- **Alternatives**: flat apt repository (no suites); one rpm folder with two metadata sets (createrepo_c lists a whole folder, so it would list both channels).

## R6. The source the package adds (FR-013)

- **Decision**:
  - The package ships a source template for its channel, chosen by `scripts/package-linux.sh` from the version (pre-release → `preview`): `.deb` → `/usr/share/coris/coris.sources`, `.rpm` → `/usr/share/coris/coris.repo` (package files, from `assets/linux/coris.sources` and `assets/linux/coris.repo` with `@CHANNEL@`).
  - The key is a package file: `/usr/share/keyrings/coris-archive-keyring.asc` (deb, named by `Signed-By`), `/etc/pki/rpm-gpg/RPM-GPG-KEY-coris` (rpm, named by `gpgkey=file://`).
  - `assets/linux/postinst.sh` (after its cache refresh): if `/var/lib/coris/repository-added` is absent, copy the template to `/etc/apt/sources.list.d/coris.sources` or `/etc/yum.repos.d/coris.repo` **unless that file exists**, then create the marker. No network.
  - New `assets/linux/postremove.sh` (nfpm `postremove`): cache refresh as today, and on `purge` (deb) or `0` (rpm, last copy removed) delete the source and the marker.
- **Rationale**: the marker gives "add once": the first package of this feature on a system adds the source — also as an upgrade from an older `.deb`, which is the reported case — and later upgrades never re-add a removed source or switch a changed channel (spec FR-013, Edge Cases). A dpkg conffile cannot do this: dpkg replaces an unmodified conffile when its content changes, so a final-release package would switch a Preview source to Stable.
- **Alternatives**: dpkg conffile / rpm `%config(noreplace)` (channel switch above; rpm `.rpmnew` noise); Chrome's cron job that re-adds the source (overrides the user's choice); a debconf question (deb only, interactive).

## R7. Checks before and after publishing (FR-005, FR-014)

- **Decision**:
  - `scripts/check-linux-packages.sh` (release build, `046`) also checks, per image: after install the source and key are at their paths and name the expected channel; after `remove` (deb) the source stays, after `purge` (deb) / `remove` (rpm) the source and marker are gone; installing again after the user deleted the source does not re-add it.
  - New `scripts/check-package-repository.sh <site-dir> <version>`: in clean `ubuntu:24.04` and `fedora:43` containers, mounts the built site, writes a source pointing at it (`file:` URI, same channel and key settings as the package's), installs `coris` with signature checks on (`apt` default, `dnf` with `gpgcheck=1 repo_gpgcheck=1`), and compares `coris --version` with the newest version of that channel. Run for both channels before the deploy; a failure stops it.
  - After deploy, the job fetches `InRelease` and `repomd.xml(.asc)` from the live URL and verifies them with `gpgv` against the committed key.
- **Rationale**: proves signing, layout and installation without touching the live site; the live check catches a Pages misconfiguration.

## R8. Key replacement

- **Decision**: `coris-archive-keyring.asc` may hold several public keys. To replace: add the new public key to the file, release (packages ship both keys; site serves both), then switch `PACKAGE_SIGNING_KEY` to the new key in a later release, then drop the old key. Written in `CONTRIBUTING.md`.
- **Rationale**: FR-008; users receive the new key through an upgrade signed with the old one.

## R9. The Updates hint of a package install (User Story 5, FR-010)

- **Decision**: `coris_workspace::updates::install` gains `UpdateCommand { Apt, Dnf }`: `InstallProbe` reads whether `/etc/apt/sources.list.d/coris.sources` or `/etc/yum.repos.d/coris.repo` exists (a file test, nothing run), and `classify` keeps `Announce(SystemPackage)` and records the command. `UpdateModel::hint` for an announced version of such an install reads `Coris X is available · sudo apt upgrade` (or `sudo dnf upgrade`). The banner keeps its text and "Release notes".
- **Rationale**: the command is shown only when it will work (the Coris source exists); without it the text is today's. A core function with table tests (Principle II); the view only renders the string.
- **Alternatives**: `/etc/os-release` family (shows `apt upgrade` even without the source, where it would not update Coris).
