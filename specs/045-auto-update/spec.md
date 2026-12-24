# Feature Specification: Automatic updates

**Feature Branch**: `feat/045-auto-update` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-16

**Status**: Draft

**Replaced in part**: the Linux AppImage install kind is replaced by the Linux `coris.app` folder of [`056-install-script`](../056-install-script/spec.md) (FR-008).

**Input**: User description: Coris looks for a newer release when it opens, downloads it in the background, verifies it and applies it, either when the user restarts it or the next time Coris starts. Reference: the updater of `athasdev/athas` (signed manifest, AppImage replace, a marker file for package-managed installs, draft then publish).

**Design reference**: `../shoal-design` at `c1a87b0`. `screens/SettingsGeneral.dc.html`, Updates and privacy: the "Update channel" row with its hint "Coris 0.1.0 · checked 2 hours ago", Stable / Preview and "Check now", and the switch "Install updates automatically" with the hint "Applied the next time Coris starts" (On). `screens/Notifications.dc.html`, window banner: "Coris 0.2.0 is ready to install · Restart to update · ×" (one banner for the whole app, under the title bar, height 34). `screens/MenuBar.dc.html`: "Check for Updates…" in the Coris menu.

## Clarifications

### Session 2026-12-16

- Q: Which installs update themselves? → A: the macOS app (`Coris.app` replaced in place) and the Linux AppImage (added to the release by this spec). The Linux tarball, `.deb` and `.rpm` installs, and any location Coris cannot write to, only announce the new version and say how to get it. Coris never replaces files a package manager owns.
- Q: How is a download trusted? → A: CI signs `SHA256SUMS.txt` with an ed25519 key whose private half is a repository secret; the public half is built into the app. The app checks that signature, then the SHA-256 of the downloaded file against the signed list. Anything unsigned, or that does not match, is deleted and never run. Coris stores and sends no credentials.
- Q: Windows, Homebrew, apt/rpm repositories, notarization? → A: out of scope; later specs.
- Q: When is a verified update applied? → A: as the design says, "Applied the next time Coris starts": with "Install updates automatically" On, a ready update is applied when Coris quits, so the next start runs the new version. "Restart to update" applies it at once. With the switch Off, only "Restart to update" applies it. A ready file kept across a quit that did not apply it (switch Off, or the apply was refused) is verified again (signature and hash) at the next start before it is offered.
- Q: What if agent sessions or terminal commands are running at "Restart to update"? → A: Restart is a quit followed by a start. It asks about unsaved files per window as Quit does, then, only when agents or terminal commands are running, the Quit dialog with the title and button reading "Restart" and the text "Coris will restart to install X." above what is running; it has no "Don't ask again". With nothing running it restarts without asking (the user already chose to). Cancel keeps Coris running and the update ready. There is no "wait until idle".
- Q: What if the new version does not start? → A: the swap is done by a short-lived helper (Coris's own binary, no shell). After "Restart to update" it starts the new app and watches it for 10 seconds; if it crashes or exits with an error in that time, the helper restores the previous copy, starts it, and that start reports "Update failed". After an apply at quit, the helper runs the new binary once to ask its version; a binary that does not answer with the offered version is rolled back the same way.
- Q: Is the check a network request the user did not ask for? → A: yes, one the user can turn off (FR-002). It replaces `014` FR-010 (see Deviations).
- Q: Which releases does the Stable channel see while every release is a pre-release? → A: Stable offers pre-releases too while the running version is itself a pre-release; once a user runs a version without a pre-release suffix, Stable offers only such versions, as `014` says.
- Q: Does a macOS user have to grant permissions again after each update? → A: no. An ad hoc signature identifies the app by the hash of its binary, which changes with every build, so macOS would ask again for the protected folders (Documents, Desktop, Downloads, removable volumes), Full Disk Access and App Management. Release builds are therefore signed with one long-lived self-signed code signing certificate kept in the repository's secrets, so the app's identity (bundle id and certificate) stays the same across versions. It is not an Apple certificate: the first install still needs "Open Anyway", as today. Updates never show the Gatekeeper question, because a file fetched with `curl` carries no quarantine flag.
- Q: Does "Restart to update" bring back the windows? → A: yes. A start made by the update helper reopens the windows of the last session once, whatever the "Open on start" setting says; a normal start follows the setting as today.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - A new version arrives without a visit to the release page (Priority: P1)

- **Given** a self-updating install and "Install updates automatically" On, **When** Coris has been open 10 seconds, **Then** it asks GitHub Releases for the release list (per the Stable / Preview choice and the pre-release rule of Clarifications), and a newer release starts downloading in the background without blocking the window. The Updates row's hint shows "Downloading Coris X · N%".
- **Given** the download is verified, **When** it is ready, **Then** every window shows the banner "Coris X is ready to install · Restart to update · ×" and the hint shows "Coris X is ready".
- **Given** the user presses "Restart to update", **When** a window has unsaved changes, **Then** the unsaved-changes dialog comes first; **When** an agent or terminal command is running, **Then** the Quit dialog follows with "Restart" in place of "Quit", "Coris will restart to install X." and no "Don't ask again"; **When** nothing is running, **Then** Coris restarts without a further question. Cancelling anywhere leaves Coris running and the update still ready.
- **Given** Coris restarts for the update, **When** the new version starts, **Then** it reopens the windows of the last session (Clarifications), and the previous copy is removed once the new one has run for 10 seconds.
- **Given** a ready update and the switch On, **When** the user quits Coris through its Quit (the menu, the shortcut, or the last window's quit, also with no window open) without pressing Restart, **Then** the update is applied after Coris exits and the next start runs the new version.
- **Given** the banner's ×, **When** the user presses it, **Then** the banner is hidden for that version for 24 hours; the update stays ready (and with the switch On is applied at the next quit).
- While Coris stays open the check repeats every 6 hours; a version already downloaded or skipped is not downloaded again. The hint shows when the last check ran ("checked 2 hours ago").

### User Story 2 - Nothing unverified is ever applied (Priority: P1)

- **Given** a download that is cut off or whose hash does not match the signed list, **When** verification runs, **Then** the file is deleted, nothing is replaced, the Updates row's hint shows the reason (no banner), and the next check (at the next interval, not at once) tries that version again.
- **Given** a signed list whose signature does not verify with the built-in key, **When** verification runs, **Then** the files are deleted, the banner shows "Update to X failed" with the reason, and that version is not offered again until a newer one ships.
- **Given** a release without `SHA256SUMS.txt` or its signature, **When** Coris finds it, **Then** it is treated as having no installable update (an announcement with a link only).
- **Given** a signed list that does not name the asset of the offered version, or that is signed for another version, **When** verification runs, **Then** it fails like a bad signature (a valid older list cannot be replayed for a newer version).
- A kept file is trusted only after it passes the same check again at each start.
- A replacement that fails half way restores the previous app and reports the failure.
- **Given** the new app crashes or exits with an error within 10 seconds of "Restart to update" (a clean exit, such as the user quitting at once, is not a failure), or does not report the offered version after an apply at quit, **When** the helper sees it, **Then** the previous app is restored (and started, after a Restart), it shows "Update to X failed", and that version is not offered again until a newer one ships.
- **Given** macOS refuses to let Coris replace its own app (App Management on macOS 13 and later), **When** the swap is tried, **Then** nothing is changed, the failure names the reason and what to do (allow Coris in System Settings › Privacy & Security › App Management, or download the new version by hand), that install is treated as announce-only for the rest of that run, and the update stays ready: the version is not marked failed, so the next start offers it again and a quit or Restart tries the swap again once the user has allowed it.

### User Story 3 - Installs Coris must not touch only get told (Priority: P2)

- **Given** Coris runs from a Linux tarball folder, a `.deb`/`.rpm` install (binary under `/usr`), a folder it cannot write to, a build from source, or beside a file named `managed-by-package-manager`, **When** a newer release exists, **Then** the banner says "Coris X is available · Release notes · ×" and the hint says the same; nothing is downloaded. (A package manager command is shown once the apt/rpm repositories exist, in a later spec.)
- **Given** a macOS app outside a writable location (for example run from the disk image), **When** a newer release exists, **Then** it is announced the same way.
- The install kind is decided from the running executable and the environment alone, never from a network answer.
- A build from source (a debug build, or an executable under a Cargo `target/debug` or `target/release` folder) makes no automatic check; "Check now" still works and only announces.

### User Story 4 - Control: later, skip, off (Priority: P2)

- **Given** Settings › General › Updates and privacy, **When** it renders, **Then** it has the switch "Install updates automatically" with the hint "Applied the next time Coris starts" (On by default), as the design draws it. Off means no request is made on its own and nothing is applied at quit.
- With the switch Off, "Check now" (or "Check for Updates…" in the menu) still works: a newer version on a self-updating install shows "Coris X is available" with a "Download" button in the Updates row and is downloaded only when the user presses it; once ready, it is applied only by "Restart to update".
- The banner's × hides it for that version for 24 hours. "Skip this version" in the Updates row (shown while a version is offered or ready) hides that version until a newer one ships and deletes any downloaded copy; "Release notes" opens the release page.
- The choices survive a restart.

### User Story 5 - The release can be trusted before it is public (Priority: P2)

- **Given** a pushed `v*` tag, **When** the release workflow finishes building, **Then** it creates a **draft** release with the archives, the AppImage (x86_64), `SHA256SUMS.txt` and its signature; a verification step downloads them back and checks the signature and every hash; only then is the release published.
- **Given** the verification fails, **When** the workflow ends, **Then** the release stays a draft and the workflow fails; users never see it.

## Edge Cases

- Offline, GitHub unreachable or rate limited: no message on the automatic check; "Check now" says it could not check. No retry loop.
- The download is interrupted or Coris quits during it: the partial file is discarded; the next check starts over.
- Disk full or the data folder not writable: the Updates row's hint shows "Update to X failed" with the reason (no banner, as for any failure that is retried), nothing applied, tried again at the next interval.
- A release newer than the running version only in the other channel (a pre-release on Stable while the running version is not a pre-release): not offered.
- The user switches from Preview to Stable while a pre-release is ready: the ready copy is deleted if Stable would not offer it.
- The running version is newer than every release (a source build): nothing offered, never a downgrade.
- Two Coris windows open: one check, one download, one status; Restart restarts the app, not one window.
- A second instance started while the swap runs waits up to 5 seconds for it to finish, then starts normally; it never runs half replaced files.
- A swap cut off (power loss, the helper killed): the next start finishes the cleanup. A `Coris.app.previous` or `.failed` copy, a staging folder or a `pending.json` older than the running process is removed; a lock left behind by a helper that is no longer running is ignored, so no start waits for it.
- The data folder is shared by every Coris install of the user (an AppImage and a `.deb`, a release and a source build). A ready update belongs to the install that downloaded it: another install neither offers nor deletes it.
- An asset's size above a fixed cap (1 GiB) is refused.
- The first update from an ad hoc signed version (every release before this feature) to the first self-signed one changes the app's identity once: macOS may ask for the permissions above one last time.
- The signing certificate expires or is replaced: the identity changes once, with the same one-time questions; the certificate is made valid for 10 years so this is rare.
- Coris ends without its own Quit (logout, shutdown, a crash, the process killed): nothing is applied; the update stays ready and the next start verifies it again.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Coris MUST classify its install as self-updating (macOS app in a writable folder; Linux AppImage) or announce-only (everything else, including a `managed-by-package-manager` file beside the executable) from the executable path and environment only. Tests: the table of paths and environments.
- **FR-002**: The setting "Install updates automatically" (user only, default On) MUST gate every request Coris makes on its own and the apply at quit. Off: neither. Core tests for the gate; a window test for the General row. *(Extended by `061`: it also gates the daily check for newer agent adapters, which are never installed without a confirmation.)*
- **FR-003**: Release selection (Stable / Preview, drafts skipped, newest above the running version, pre-releases on Stable while the running version is a pre-release) MUST stay in `coris_workspace::updates` and also return the asset for this platform and the signed list's address.
- **FR-004**: Downloads MUST use the `curl` CLI as the existing check does (no HTTP or TLS stack), into a folder under Coris's data directory, from the release's own assets only, with a size cap. Never through a shell.
- **FR-005**: Verification MUST check the ed25519 signature of `SHA256SUMS.txt` against the built-in public key, that its signed comment names the offered version, then that the list names the offered asset and its SHA-256 matches, both after the download and again at each start for a file kept from an earlier run. Any failure deletes the file and applies nothing. A cut-off download or a hash mismatch is retried at the next interval; a bad signature, a wrong signed comment or a missing line marks the version as failed. Tests: valid, wrong key, tampered list, tampered asset, asset not in the list, list of an older version.
- **FR-006**: Applying on macOS MUST replace `Coris.app` with a rename that can be undone, and on Linux the AppImage the same way, through a helper (the Coris binary, started without a shell) that runs after Coris exits. After "Restart to update" it starts the new app, keeps the previous copy until the new app has run for 10 seconds, and restores and starts the previous copy if the new app crashes or exits with an error within those 10 seconds. After an apply at quit it runs the new binary to ask its version and restores the previous copy if the answer is not the offered version. A failed step, including a swap the system refuses, restores the previous copy. Tests on temporary folders: a failed step, a new app that fails at once, a new app that exits cleanly, a new app that stays, a quit apply with a wrong version.
- **FR-007**: "Restart to update" MUST go through the existing quit flow (unsaved files, then running agents and terminal commands) with "Restart" as the title and confirming button and no "Don't ask again", MUST skip the running-work question when nothing runs, and MUST never cancel work without that choice. Every Coris Quit, including the one with no window open, MUST start the apply at quit when an update is ready and the switch is On. The update stays ready if the user cancels. A start made by the helper reopens the last session's windows once. Tests: the outcomes on core state; window tests for the dialog and the reopen.
- **FR-008**: The 24-hour dismissal, "Skip this version", a version marked failed and the time of the last check MUST be kept in the state database, not in a settings layer; dismissal and skip MUST be forgotten for versions other than the one chosen.
- **FR-009**: The window banner MUST show a ready update ("Coris X is ready to install · Restart to update · ×"), an announced one ("Coris X is available · Release notes · ×") and a failure that is not retried ("Update to X failed · reason · ×"); a failure that is retried shows only in the hint. The Updates row's hint MUST show the running version and the last check, or the state (downloading with progress, ready, failed, available), and the row the actions of User Story 4. The state is core data (`coris_workspace`); the views render it. Window tests for the banner and the row.
- **FR-010**: The release workflow MUST sign `SHA256SUMS.txt` with the repository secret, publish a draft, verify it from the downloaded assets, then publish, and MUST fail without publishing when the secret is missing. The release job builds the AppImage next to the existing archives.
- **FR-011**: Coris MUST NOT log, store or send credentials or tokens; the only requests are the release list and the verified asset downloads.
- **FR-012**: `docs/ARCHITECTURE.md` MUST record the new dependencies (signature and hash crates), the install kinds and the signing key's location, in the same change.
- **FR-013**: At start, Coris MUST remove what a cut-off swap left behind and ignore a stale lock (Edge Cases), and MUST offer or delete a ready update only when it belongs to the running install. Tests on temporary folders.
- **FR-014**: The menu item "Check for Updates…" MUST run the same check as "Check now" without opening Settings, and tell its result in a toast of that window, as VS Code does: "Checking for updates…", then "There are currently no updates available.", "Coris X is available" with "Update" (or "Release Notes" on an announce-only install), "Coris X is ready" with "Restart to Update", or why it could not check. The title bar, the banner and the Updates row show the state as after "Check now". Window tests for the toasts.
- **FR-015**: Release builds of the macOS app MUST be signed with the self-signed certificate from the repository's secrets, so that two releases have the same designated requirement (bundle id and certificate, never a binary hash). The release workflow MUST fail when the certificate is missing, and MUST check the requirement of the built app. Builds without the certificate (local, forks) stay ad hoc signed.

### Key Entities

- **Install kind**: self-updating macOS app, self-updating AppImage, or announce-only (tarball, system package, read-only location, source build) with the page to show.
- **Update offer**: version, release page, platform asset, signed list address, state (available, downloading, ready, failed).
- **Update record**: skipped version, dismissed version with its time, failed version, time of the last check; in the state database.
- **Ready update**: the verified file, its signed list and signature, the version, and the install (kind and path) that downloaded it.
- **Signing key**: public half built in; private half only in the repository's secrets. The signature is in the minisign format (ed25519); its signed comment names the release (`coris v<version>`).
- **Code signing certificate**: a self-signed certificate for code signing with its private key, only in the repository's secrets; it gives the macOS app an identity that survives updates. Not related to the update signing key.

## Deviations

- Replaces `014` Clarification 2026-12-13 (checking only, "Install updates automatically" not built) and `014` FR-010 (the network is used for updates only on "Check now"): Coris now checks on its own and installs at the next start, unless the user turns it off. The design's switch is built as drawn.
- The design's Updates row shows only "Check now"; this spec adds the state's action beside it ("Download" with the switch Off, "Restart to update", "Release notes", "Skip this version"), because the banner is dismissable and the choices need a place that stays.
- The design draws only the "ready" banner; the announce and failure banners use the same frame (info variant for announce, warning variant for failure).
- Rule 3 of the constitution (untrusted code) holds: only signed, hash-checked files are applied, and nothing downloaded runs before it has been verified and the user has either pressed "Restart to update" or left the switch On.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: On a self-updating install with the switch On, a user who leaves Coris open is shown "ready to install" within 6 hours of a release being published, and runs the new version after one press of "Restart to update", or after the next quit and start, with no visit to a web page.
- **SC-002**: No file that fails the signature or hash check is ever applied, shown by tests for every failure in FR-005.
- **SC-003**: A package-managed or read-only install never has a file replaced by Coris.
- **SC-004**: With the switch Off, Coris makes no network request for updates until the user presses "Check now" or "Check for Updates…".
- **SC-005**: A release whose assets do not verify is never visible to users: it stays a draft.

## Assumptions

- Releases stay on GitHub, tagged `v<semver>`; the Stable / Preview rule of `014` is unchanged except for the pre-release rule of Clarifications.
- The macOS app is signed with a self-signed certificate (FR-015), not an Apple Developer ID, and is not notarized; a copy downloaded with `curl` carries no quarantine flag, so the replaced app opens without a Gatekeeper question. Whether macOS 13+ App Management lets such an app (no Team ID) replace its own bundle, and whether the permissions it was given carry over to the next version, is checked by a spike before the swap is built (`tasks.md`); if the swap is refused, User Story 2's last scenario is the behavior until the app is signed with a Developer ID (out of scope).
- The AppImage is built with a runtime that does not need `libfuse2`, so it opens on current Ubuntu and Fedora without extra packages.
- The private signing key is generated once by the maintainer and stored as a repository secret; rotating it means shipping an app with the new public key first (out of scope).
- Only x86_64 Linux and both macOS architectures are built today; an AppImage for arm64 follows when an arm64 build exists.
- Versions released before this feature have no updater: their users install the first version that has one by hand. Its release notes say so.
- The 6-hour interval and the 24-hour dismissal are defaults, not settings. A system notification for a ready update is out of scope.
