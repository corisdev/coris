# Feature Specification: Workbench feedback (folder dialog, status bar, search results, terminal)

**Feature Branch**: `feat/067-workbench-feedback` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-22

**Status**: Implemented

**Input**: User feedback: Open Folder and Add Folder to Workspace start where the last folder was picked; the status bar shows the real commits to sync and syncs on a click, as VS Code; the problem counts show only with language servers on; a search result opens in the middle of the view; the terminal has a right-click menu and Cmd/Ctrl+K clears it.

**Design reference**: `corisdev/coris-design` @ `02430e5`. The Deviations section lists the changes.

## Clarifications

### Session 2026-12-22

- Q: Does "keep the last opened folder" mean reopening it at start? → A: No, the folder dialog remembers its place. Coris still starts on the welcome screen (`009`).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Workbench (Priority: P1)

- Open Folder and Add Folder to Workspace share one place: the dialog starts in the parent of the folder picked last, also after a restart. When that place is gone, the system decides.
- The status bar names the branch of the Git Graph's repository while its tab is active, else of the active file's, else of the selected session's, else of the first one. With no repository it names none.
- Beside the branch, a branch with an upstream has Sync Changes: the sync icon and, when there are any, the commits to pull and push ("1↓ 2↑"). A click syncs, as the Changes header's button does, and the icon turns meanwhile. A branch with no upstream has Publish Branch instead (a cloud icon) when the repository has a remote. The bar counts commits only: "N staged · M changed" on the Git Graph tab is gone (`005`), as in VS Code.
- The error and warning counts show only while the language servers of the folder they count are on. View › Problems still opens the panel, which offers to turn them on (`019` US3).
- A search result, clicked or reached with F4, is in the middle of the view, also when it was already visible. Near the ends of the file the view stops at the end.

### User Story 2 - Terminal (Priority: P1)

- A right-click opens a menu with Copy (off with nothing selected), Paste and Clear, each with its key. Escape or a click outside closes it. A program that reads the mouse gets the right button instead; Shift + right-click opens the menu anyway.
- Cmd+K (macOS) or Ctrl+K (Linux) clears: the history and the screen go, the line of the cursor stays and moves to the top. A full-screen program keeps its screen and, on Linux, gets Ctrl+K itself. The key is listed in Settings › Keymap.

## Deviations from the design

- The counts read "1↓ 2↑" after a sync icon, as in the Changes header (design: "↑1 ↓0", no icon).
- No "N staged · M changed" on the Git Graph tab (design: drawn).
- The problem counts are hidden with servers off (design: always drawn).
- The terminal menu is not in the design; it follows the other menus.

## Requirements

- **FR-001** The folder dialog's start is kept in `state.sqlite3`. Unit test: it survives a reopen and is dropped when gone. Window test: picking folders saves it.
- **FR-002** Real branch and sync counts, click to sync. Window tests: a branch one commit ahead is pushed by the click; one with no upstream is published; no repository or no remote shows nothing.
- **FR-003** Problem counts only with servers on. Window test.
- **FR-004** A search result in the middle. Window test: a file just opened, one already open, the same result again after scrolling, word wrap, and a result near the top.
- **FR-005** `Terminal::clear`. PTY tests: the cursor's line, a wrapped line, a full-screen program.
- **FR-006** Terminal menu and key. Window tests.
- **FR-007** Every key hint uses the macOS symbols on macOS (⌘ K) and the Linux names elsewhere (Ctrl K), as `017` FR-005 asks. Unit test.
