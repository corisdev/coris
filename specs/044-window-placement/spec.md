# Feature Specification: Window placement and the Linux desktop entry

**Feature Branch**: `feat/044-window-placement` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-16

**Status**: Implemented

**Input**: User feedback: Coris opens at the size it had before it was closed; the Linux release shows the Coris name and logo.

**Design reference**: none; no screen changes.

## Clarifications

### Session 2026-12-16

- Q: Where is the placement kept? → A: with the workspace's layout in the state database, so a workspace's window comes back where it was whenever it is opened, not only at start. The window closed last is kept too, for a window with no workspace (the welcome screen) or a workspace opened for the first time. Never in a settings layer.
- Q: Linux? → A: the release archive carries a desktop entry and the icon; the window names the entry, so the dock and task switcher show the Coris name and logo once the entry is installed. Packages (AppImage, `.deb`) are out of scope.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - A window opens where it was closed (Priority: P1)

- **Given** a workspace whose window was resized or moved and then closed (or Coris quit), **When** that workspace opens in a window again, **Then** the window has that size and position on the same display.
- A window that was maximized or full screen opens so; leaving that state gives the size it had before.
- With several windows open at quit, each comes back with its own placement (`036` FR-008).
- A window with no saved placement opens beside the active window as before (`036` R11); with no window open, it takes the placement of the window closed last; with none, the default size, centred.
- A saved placement is not used when its display is gone, when the window would be larger than the display, or when its centre is off the display; the next rule above applies.

### User Story 2 - Coris in the Linux launcher (Priority: P2)

- The Linux archive holds `coris`, `dev.coris.Coris.desktop`, `dev.coris.Coris.svg`, `LICENSE` and `README.md`. The README says where to copy the entry and the icon.
- The window's application id is `dev.coris.Coris` (the macOS bundle identifier), so Wayland and X11 desktops pair the running window with the entry.
- The macOS package fails when the icon cannot be made, instead of shipping an app without one.

## Deviations

- Replaces the `036` assumption "Window positions and sizes are not restored across starts".

## Requirements

- **FR-001** `WindowPlacement` and `WindowPlacement::fits` (core), kept in `Layout`; the last window in the state database (schema version 5). Tests: the fit rule, the layout round trip, the version 4 migration.
- **FR-002** Window test: a resized window's size is saved on close and used for the workspace's next window and for the welcome screen; a placement no display holds gives the default size.
- **FR-003** On Wayland the compositor places windows: only the size and state come back.

## Success Criteria

- **SC-001** Closing Coris and opening it again shows every window at the size it was closed with, with no step by the user.
- **SC-002** After copying the two files as the README says, the Linux launcher lists "Coris" with its logo, and the running window shows that logo.
