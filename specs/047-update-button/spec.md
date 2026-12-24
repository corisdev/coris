# Feature Specification: Update button

**Feature Branch**: `feat/047-update-button` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-16

**Status**: Draft

**Input**: User description: keep checking for updates on its own; when a newer version exists, show an Update button beside the two sidebar toggles; only a press downloads it, with the download's percent inside the button; when it is done, restart and update at once, asking first only when work is still running. Rename "Install updates automatically" to "Check for updates automatically"; Off means Coris never checks on its own.

**Design reference**: `../shoal-design` at `c1a87b0`. The design has no Update button; its size and colors follow the title bar's controls (height 22, the primary fill of the dialogs' confirm button). The switch keeps its place in `screens/SettingsGeneral.dc.html`, Updates and privacy, with a new label and hint.

## Changes to `045`

`045` stays in force except for what follows.

- **Check, never download on its own.** "Check for updates automatically" (`updates.auto_check`, user only, default On) gates only the automatic checks (10 s after start, then every 6 hours). Off: Coris makes no request on its own; "Check now" and "Check for Updates…" still work. Replaces `045` FR-002 and User Story 1's background download.
- **Update button.** A newer version this install can apply shows the button "Update" in every window's title bar, before "Toggle Sessions Sidebar". A press downloads and verifies it (`045` FR-004, FR-005); meanwhile the button reads "Updating N%" and fills from the left, and does nothing when pressed.
- **Restart when ready.** A verified download starts "Restart to update" at once (`045` FR-007): unsaved files are asked about first, then the Quit dialog with "Restart" appears only when agents or terminal commands are running; with nothing running Coris restarts without asking. Cancel keeps the update ready and the button reads "Restart to Update"; a press restarts. An update kept from an earlier run shows the same.
- **Apply at quit.** A ready update exists only because the user pressed Update, so any Quit applies it, whatever the switch says. Replaces the switch's gate in `045` FR-007.
- **Banners.** The "ready to install" banner is gone (the button replaces it). An announce-only install keeps "Coris X is available · Release notes · ×". A failed download, also one the next check offers again, shows "Update to X failed · reason · ×", since the user asked for it; the button disappears until the next check offers the version again.
- **Settings.** The switch reads "Check for updates automatically" with the hint "Off: Coris never checks on its own". The Updates row's "Download" reads "Update" and does what the title bar's button does.

## Acceptance

- With the switch Off, no request is made on its own for 13 hours; "Check now" makes one.
- A check that finds a newer version downloads nothing; the title bar shows "Update"; a press downloads once.
- While downloading, the button reads "Updating 42%" at 42 of 100 bytes.
- A verified download with nothing running starts the helper in mode `restart` without a dialog.
- A ready update: every window shows "Restart to Update" and no banner; a press restarts; a Quit with the switch Off applies it.
- A failed download shows the failure banner and hides the button.

## Out of scope

The Update button on the welcome screen's title bar (it has no sidebar toggles); a cancel for a running download.
