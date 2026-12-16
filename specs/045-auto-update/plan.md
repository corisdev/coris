# Implementation Plan: Automatic updates

**Branch**: `feat/045-auto-update` | **Date**: 2026-12-16 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/045-auto-update/spec.md`

**Design reference**: `../coris-design` at `c1a87b0`: `SettingsGeneral.dc.html` (Updates and privacy), `Notifications.dc.html` (window banner), `MenuBar.dc.html` (see the spec).

## Summary

Coris checks the GitHub release list when it starts and every 6 hours, downloads the newer release's
asset for this install with the `curl` CLI, verifies it against a minisign-signed `SHA256SUMS.txt`
and applies it when the user presses "Restart to update" or, with "Install updates
automatically" On, when Coris quits. Everything that decides or verifies lives in
`coris_workspace` (no GPUI): the install kind, the offer and its state, the preferences, the
verification, the staging, the swap and the cleanup of a cut-off swap. `coris_ui` owns one app-wide model (`UpdateModel`) that runs
the checks and downloads in the background and feeds the window banner and the General page;
Restart reuses the quit flow. A second entry point of the `coris` binary, `--update-helper`, swaps
the app after Coris exits and rolls back if the new one fails (a 10-second watch after Restart, a
`--version` probe after a quit). The release
workflow signs the checksums, adds an AppImage, and publishes through a draft that is verified
first.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` (unchanged).

**Primary Dependencies**: two new, both in `[workspace.dependencies]` and used by `coris_workspace`
in this change: `minisign-verify` 0.3 (no dependencies of its own; ed25519, the minisign format)
and `sha2` 0.10 (already in `Cargo.lock` through other crates). `semver`, `serde_json`, `rusqlite`
and the `curl` CLI are already in use. The `ditto` tool of macOS unpacks the app archive.
Research R1, R2.

**Storage**: the state database (`state.sqlite3`) gets schema version 6 with one table,
`update_state` (R6). Downloads live in `<data dir>/update/` (`paths::user_data_dir`). The built-in
public key is `assets/update/coris.pub`, included at build time.

**Testing**: `cargo test`. Core: unit tests with temporary folders and a throw-away test key whose
signed fixtures are checked in; the downloader and the release source are closures so no test uses
the network. UI: GPUI window tests for the banner, the General rows, the Restart dialog and the reopen after an update.
CI: the draft-verify job is the end-to-end check of signing (`quickstart.md`).

**Target Platform**: macOS (arm64, x86_64) and Linux x86_64. Self-update: macOS app, Linux
AppImage.

**Project Type**: desktop app (Cargo workspace).

**Performance Goals**: the check and the download never block a window; verification of a
release-sized file (tens of MB) takes under a second on the background executor.

**Constraints**: macOS 13+ App Management may refuse the swap of an app without a Team ID (research R8; a spike, T014a, comes before the swap code). Release builds of the macOS app are signed with a self-signed certificate so its identity, and the permissions the user gave it, survive updates (R15). No HTTP or TLS stack (curl CLI only); no shell; no credentials; `unsafe` is
forbidden; `std::path` everywhere (Windows is not harder to add).

**Scale/Scope**: one check per 6 hours, one asset of tens of MB per release.

## Constitution Check

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | All logic is in `coris_workspace` (`updates`), `coris_settings` (one setting) and the `coris` binary's helper entry. `coris_ui` has the model that schedules work, and the views. |
| II. Core logic is tested | yes | Every FR names its test (`tasks.md` pairs each task with one); window tests for the banner, the General rows, the Restart dialog and the reopen after an update. |
| III. Untrusted until the user says | yes | Only files whose signature and hash pass are ever kept or applied; nothing downloaded runs before Restart (the helper is Coris's own binary, copied from the running one). |
| IV. No credentials | yes | The only requests are the public release list and the public assets; the update signing key and the code signing certificate are CI secrets and are never in the app. |
| V. Protocols behind our own types | yes | `minisign-verify` and `curl` do not appear in any public type; `coris_workspace::updates` exposes `Verified`, `Offer`, `InstallKind`. |
| VI. Simplicity | yes, with one watch item | Two dependencies, no new crate. The helper is a flag of the existing binary, not a second binary. Restart reuses the quit flow instead of a new idle-wait state. The one extra moving part, the 10-second watch, is a spec requirement (Clarifications). |

No violation, so there is no Complexity Tracking table. `014` FR-010 and the 2026-12-13
clarification are replaced on purpose and recorded in the spec's Deviations.

## Project Structure

### Documentation (this feature)

```text
specs/045-auto-update/
├── plan.md
├── research.md          # decisions R1–R12
├── data-model.md        # types and state of the update
├── quickstart.md        # key setup, local run, CI check
├── contracts/
│   ├── release-assets.md   # what a release must hold, names, signed comment
│   └── update-helper.md    # the `--update-helper` entry and its files
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
assets/update/coris.pub                 # public key (new)
assets/linux/AppRun                     # AppImage entry (new)
scripts/package-appimage.sh             # AppDir + appimagetool (new)
scripts/verify-release.sh               # signature and hashes of a draft's assets (new)
scripts/package-macos.sh                # CORIS_SIGN_IDENTITY, else ad hoc
.github/workflows/release.yml           # sign, AppImage, draft, verify, publish
Cargo.toml                              # minisign-verify, sha2 in [workspace.dependencies]
crates/coris/src/main.rs                # `--update-helper` and `--version` before the UI starts
crates/coris_settings/src/lib.rs        # UpdateSettings.auto_check (default true)
crates/coris_workspace/
├── Cargo.toml                          # + minisign-verify, sha2
├── src/updates.rs                      # existing: `newest` also returns assets; pre-release rule
├── src/updates/install.rs              # InstallKind from exe path + environment
├── src/updates/verify.rs               # signature, signed comment, hash
├── src/updates/fetch.rs                # curl calls (list, asset with progress), staging dir
├── src/updates/apply.rs                # stage, swap, rollback, the helper (two modes), leftovers
├── src/updates/offer.rs                # Offer + UpdateState transitions + UpdateRecord
└── src/state.rs                        # schema 6: update_state
crates/coris_ui/src/
├── update_model.rs                     # app-wide model: schedule, run, state (new)
├── banner.rs                           # info variant, action and dismiss (design)
├── lib.rs                              # `banner()` asks the model; the global
├── general_view.rs                     # "Install updates automatically"; the Updates row uses the model
├── menus.rs                            # "Check for Updates…" calls the model
├── startup.rs                          # CORIS_AFTER_UPDATE reopens the last session once
├── dialog.rs                           # `dialog::quit` gains the restart form
└── windows.rs                          # `restart_for_update`; apply at quit (both quit paths)
docs/ARCHITECTURE.md                    # dependencies, install kinds, key location, data flow
```

**Structure Decision**: no new crate. `updates` becomes a folder module next to the existing
`updates.rs` (Rust 2018 layout), one file per concern, so a file stays readable. The helper
lives in `apply.rs` and is reached from `main` through `coris_workspace`, which the binary may
depend on.

## Design notes

**Flow.** `UpdateModel` (UI) starts after the first window opens. It first removes the leftovers
of a cut-off swap (unless a helper is at work) and reads `update-result.json`, then (only for a
release build with the switch On; a source build makes no automatic check) 10 s later and then
every 6 h it runs `fetch::release_list` on the background executor, hands the JSON to
`updates::newest` with the channel, the running version and `InstallKind`, and applies
`UpdateRecord` (skipped, dismissed, failed) and stores `last_checked`. A self-updating install
with a new `Offer` moves to *Downloading*: `fetch::asset` (curl to a `.part` file; progress is
the file's size over the release's `size`), then `fetch::sums`, then `verify::all`. Success moves
the file to `<data>/update/ready/` with a `ready.json` (version, asset, SHA-256, install kind and
target) and the state to *Ready*. At each start the model re-verifies a kept file of its own
install before showing *Ready*.

**Restart and quit.** `windows::restart_for_update` is `quit` with a restart flag; with nothing
running it does not ask, otherwise `dialog::quit` shows its restart form (R12). The final step writes `pending.json` (mode `restart`), copies the running executable to
`<data>/update/helper`, starts it with `--update-helper` and a piped stdin, and quits through
`finish_quit`. A plain quit with *Ready* and the switch On does the same with mode `quit`, in
`finish_quit` and in the early `cx.quit()` taken when no window is open.

**Helper** (contract in `contracts/update-helper.md`): waits for end of file on stdin (the parent
is gone), holds `swap.lock` while it swaps, then either starts the new app with
`CORIS_AFTER_UPDATE=1` and watches it 10 s (`restart`) or asks `--version` (`quit`). Rollback on
failure, deletion of the previous copy on success, `update-result.json` for the next start.

**Install kind** from the running executable and `APPIMAGE`, `managed-by-package-manager` beside the
executable, and a write probe in the folder to be replaced (R5). A swap macOS refuses turns the
running install announce-only until restart (R8).

## Spec adjustments found while planning

Applied to `spec.md` in this change: the package manager command moves to the later apt/rpm spec
(no repository exists to name yet); a clean exit within 10 seconds is not a failed update; the
signature is minisign-format ed25519 with the release in its signed comment.

Applied after the review of 2026-12-16: the design's switch and hint ("Install updates
automatically", "Applied the next time Coris starts") and its window banner replace the status
bar item and the "Check for updates automatically" label; Restart reuses the quit flow (no
"wait until idle"); Stable sees pre-releases while running one; transient failures are retried;
the windows come back after Restart; leftovers and shared data folders; App Management.
