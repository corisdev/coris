# Research: Install script and Linux self-update from the tarball

Learned from Zed's `install.sh` (zed.dev/install.sh) and `crates/auto_update`
(read 2026-12-21): the tarball unpacks to `~/.local/zed.app`, a link in
`~/.local/bin`, the launcher entry copied to `~/.local/share/applications/`
with `Icon=` and `Exec=` rewritten by `sed` to full paths; no shell file is
edited; updates replace the whole `zed.app` folder with no root, effective
on restart; a packager turns updates off with `ZED_UPDATE_EXPLANATION`.
Zed checks no checksum and no signature in either path; Coris does (R3, R8).

## R1 Where the script lives

- **Decision**: `assets/site/install.sh`, served by GitHub Pages at
  `https://corisdev.github.io/coris/install.sh`. The Pages site becomes
  `assets/site/` (the script and a one-page `index.html` pointing to the
  README), deployed by `.github/workflows/pages.yml`, which replaces
  `package-repository.yml` and keeps its trigger: `release.yml`'s publish job
  starts it on `main` after a release is published (`054` R2: a deployment to
  the `github-pages` environment runs from the default branch), and it can be
  run by hand. After deploying, it checks that the live script is the
  committed one.
- **Rationale**: a short, fixed address (FR-001); the live script changes
  only when a release is published, so it never runs ahead of the assets it
  downloads; deploying the new site replaces the apt/dnf repository in one
  step (FR-012), and old repository users see apt/dnf report the source as
  gone, which points them to the README (Clarifications). $0, as today.
- **Alternatives**: `raw.githubusercontent.com/.../main/...` (no workflow,
  but a longer address, and every merge to `main` goes live before a
  release); a release asset at `releases/latest/download/install.sh`
  (GitHub's "latest" skips pre-releases, so it does not exist until 0.1.0).

## R2 Finding the release

- **Decision**: the script asks GitHub's REST API without credentials:
  Stable `GET /repos/corisdev/coris/releases/latest` (newest final release,
  drafts and pre-releases excluded by GitHub), Preview
  `GET /repos/corisdev/coris/releases?per_page=1` (newest published release,
  pre-releases included). It takes the first `"tag_name"` with `sed` and
  downloads `https://github.com/corisdev/coris/releases/download/<tag>/<asset>`
  and `SHA256SUMS.txt` from there. The channel is `CORIS_CHANNEL`
  (`stable`, default, or `preview`). A Stable 404 (no final release yet) stops
  with "no Stable release yet; use CORIS_CHANNEL=preview".
- **Rationale**: same selection as the app's (`045` FR-003) without `jq`;
  60 unauthenticated requests an hour per address is far above one install.
- **Alternatives**: parsing the redirect of `/releases/latest` (Stable only);
  requiring `jq` (not installed by default).

## R3 Checking the download

- **Decision**: SHA-256 of the asset against its exact line in the release's
  `SHA256SUMS.txt` (`sha256sum` on Linux, `shasum -a 256` on macOS), before
  anything outside the temporary folder is touched; then the unpacked
  program's `--version` must print `coris <version>`. Downloads use HTTPS only
  (`curl --proto '=https' --tlsv1.2 -fsSL`, `wget --https-only -q -O`).
- **Rationale**: FR-003 with tools every supported system has. The signature
  stays the app's job (spec Deviations).
- **Alternatives**: minisign when installed (two code paths for one check;
  rejected for simplicity).

## R4 The Linux tarball and the install folder

- **Decision**: `coris-<v>-linux-x86_64.tar.gz` (name unchanged) holds one
  folder, `coris.app/`: `bin/coris`, `share/applications/dev.coris.Coris.desktop`,
  `share/icons/hicolor/scalable/apps/dev.coris.Coris.svg`, `LICENSE`,
  `README.md` (contracts/release-assets.md). The script unpacks into
  `~/.local/.coris-install-XXXXXX` (same file system), checks it (R3), then
  renames `~/.local/coris.app` to `~/.local/coris.app.previous`, the new one to
  `~/.local/coris.app`, and removes the previous one; if the second rename
  fails the first is undone.
- **Rationale**: one folder is what the app replaces (FR-009); the
  `.previous` name is the one the app's helper uses, so a cut-off install is
  repaired by the app's existing leftover cleaning at its next start.
- **Alternatives**: keep the flat `coris-<v>-linux-x86_64/` folder (the app
  would have to know two layouts); `/opt` (needs root).

## R5 The launcher entry

- **Decision**: copy `coris.app/share/applications/dev.coris.Coris.desktop`
  to `~/.local/share/applications/`, with `sed` replacing `Exec=coris` by
  `Exec="<home>/.local/coris.app/bin/coris"` and `Icon=dev.coris.Coris` by the
  icon's full path. A home path holding `"`, `\`, `|`, `&` or a newline stops the
  script before any change. `update-desktop-database ~/.local/share/applications`
  runs when present. No icon theme cache is needed: the icon is a full path.
  `~/.local/bin/coris` becomes a link to `~/.local/coris.app/bin/coris`; an
  existing `~/.local/bin/coris` that is not a link stops the script.
- **Rationale**: FR-004, Zed's approach; the entry points at a fixed path, so
  an update by the app needs no change to it.
- **Alternatives**: `Icon=dev.coris.Coris` with the icon copied into
  `~/.local/share/icons` (one more file to remove, and a cache to refresh).

## R6 macOS

- **Decision**: `uname -m` `arm64` → `aarch64`, `x86_64` → `x86_64`; download
  `coris-<v>-macos-<arch>.zip`, check it (R3), `ditto -x -k` into a temporary
  folder, check `Coris.app/Contents/MacOS/coris --version`, then replace
  `/Applications/Coris.app` with the same rename pair as R4. `/Applications`
  not writable stops the script before downloading. `~/.local/bin/coris`
  links to `/Applications/Coris.app/Contents/MacOS/coris`. A download by
  `curl`/`wget` gets no quarantine attribute, so no Gatekeeper prompt.
- **Rationale**: FR-005; the self-signed app (`045` macOS identity) is
  unchanged.
- **Alternatives**: a `.dmg` like Zed (Coris publishes zips).

## R7 The Linux install kind

- **Decision**: `InstallKind::LinuxApp { folder }` replaces
  `InstallKind::AppImage`: on Linux, an executable at `<folder>/bin/coris`
  where `<folder>` is named `coris.app` and its parent is writable. `classify`
  order: source build → `managed-by-package-manager` → `LinuxApp` (Linux) →
  `MacApp` (macOS) → `Announce(Other)`. `InstallProbe::current` resolves the
  executable with `std::fs::canonicalize`, so a start through
  `~/.local/bin/coris` (a link) classifies the real folder. `name()` is
  `linux-app`; the asset is `coris-<v>-linux-<arch>.tar.gz`. Removed:
  `InstallKind::AppImage`, `InstallProbe::appimage`, `AnnounceReason::SystemPackage`
  (a binary under `/usr` is `Other`), `UpdateCommand` and `UpdateModel::update_command`.
- **Rationale**: FR-008 and FR-012; the place is read from the running
  executable, like Zed, not fixed to `~/.local`.
- **Alternatives**: any writable folder holding `bin/coris` (a hand-built
  tree would replace itself with a release; the `coris.app` name is the
  opt-in).

## R8 Staging and swapping a Linux update

- **Decision**: `stage` for `LinuxApp` unpacks the verified tarball into the
  staging folder with the `tar` and `flate2` crates (already pinned in the
  workspace, used by `coris_lsp`; `Archive::unpack` refuses entries outside
  the folder and keeps the executable bit), requires exactly one top folder
  named `coris.app` with an executable `bin/coris`, and checks
  `bin/coris --version` prints `coris <version>` (the Linux counterpart of the
  macOS `CFBundleVersion` check). Launch path: `<folder>/bin/coris`. The swap,
  watch, roll back, result file and leftover cleaning of the helper are used
  as they are: they rename the target, which is a folder on macOS already.
- **Rationale**: FR-009 with no new mechanism; a running Linux program keeps
  its open files when its folder is renamed away.
- **Alternatives**: the `tar` command (one more external program, error text
  from a shell); rsync like Zed (not a default tool, and not atomic).

## R9 The release pipeline

- **Decision**: the Linux packaging step builds only the new tarball (R4).
  Removed: `scripts/package-appimage.sh`, `package-linux.sh`,
  `check-linux-packages.sh`, `build-package-repository.sh`,
  `check-package-repository.sh`, `package-key.sh`; `assets/linux/AppRun`,
  `nfpm.yaml`, `postinst.sh`, `postremove.sh`, `coris.sources`, `coris.repo`,
  `coris-archive-keyring.asc`, `index.html` (moved to `assets/site/`); the
  `PACKAGE_SIGNING_KEY` use; the AppImage, `.deb`, `.rpm` names in
  `scripts/verify-release.sh`. Added: `scripts/check-install.sh`, run by the
  release job before the draft is created: it runs `assets/site/install.sh`
  with `CORIS_BUNDLE=<dist>/<tarball>` (the script then reads that file and
  the `SHA256SUMS.txt` beside it instead of downloading, like Zed's
  `ZED_BUNDLE_PATH`) as a normal user in clean `ubuntu:24.04` and `fedora:43`
  containers, and checks the folder, the link, the entry's `Exec=`/`Icon=`
  and `coris --version`; the macOS jobs run the script with their zip the
  same way on the runner. A `shellcheck` step covers `assets/site/install.sh`
  in CI.
- **Rationale**: FR-010, FR-011, SC-003, SC-004.
- **Alternatives**: testing the published release (too late: FR-011 needs a
  check before publishing).

## R10 The README and the old installs

- **Decision**: the Linux and macOS install sections become the one command
  (`curl -fsSL https://corisdev.github.io/coris/install.sh | sh`, with
  `CORIS_CHANNEL=preview` shown while only pre-releases exist), the list of
  what it writes, how to remove it, and one paragraph for AppImage,
  `.deb`/`.rpm` and repository users (remove the package and
  `/etc/apt/sources.list.d/coris.sources` or `/etc/yum.repos.d/coris.repo`,
  then run the command). The manual zip download for macOS stays. The
  maintainer deletes the `PACKAGE_SIGNING_KEY` secret by hand (quickstart).
- **Rationale**: FR-013; user decision: no migration code.
