# Feature Specification: Multiple windows

**Feature Branch**: `feat/036-multi-window` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-14

**Status**: Implemented (manual walk of quickstart.md pending)

**Input**: User description: "Multiple windows: File › New Window (and the palette's Ctrl+Enter in Recent) opens another Coris window, each showing its own workspace (or the welcome screen) with its own sessions, agents, terminals, editors and layout. Covers: New Window behavior, opening a workspace already open in another window (focus that window instead), Close Window vs quitting with several windows (agent/terminal/unsaved confirmations per window), which windows reopen at startup when "Reopen last workspace" is set, menu enabled state per focused window, and session saving per workspace so two windows never write each other's sessions. Builds on 001-app-shell (one workspace per window), 008-command-palette (Ctrl+Enter opens in a new window), 009-welcome, 020-terminal (two windows each have their own terminals), 027-agent-sessions, 035-menu-bar (New Window has no binding until built)."

**Design reference**: `corisdev/coris-design` @ `a4072bc`

**Screens**: `screens/MenuBar.dc.html` (File › New Window, Ctrl Shift N), `screens/CommandPalette.dc.html` (Recent: "Select to open (hold Ctrl to open in a new window)"). The design draws no other screen for this feature: every window is the main window of `003-main-shell` or the welcome screen of `009-welcome`.

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Clarifications

### Session 2026-12-14

- Q: On macOS, what does closing the last window do? → A: Coris keeps running with no window, as Mac apps do; the Dock icon or New Window opens the welcome screen, ⌘Q quits. On Linux and Windows closing the last window quits.

## Relation to other specs

- `001-app-shell`: "One workspace per window; multiple windows are not required yet" (Assumptions). This spec lifts the second half; one workspace per window stays.
- `008-command-palette`: User Story 6, scenario 3, "Ctrl+Enter opens it in a new window", is built here.
- `009-welcome`: a new window with no workspace shows the welcome screen. The "agents running" chip on a recent workspace (Deviations, research R9) can now show: it counts the running sessions of a workspace open in another window.
- `014-settings-general`: "When Coris starts" › "Reopen last workspace" decides which windows come back (User Story 4).
- `020-terminal`: "Two Coris windows each have their own terminals; closing one window does not touch the other's" (Edge Cases) is built here.
- `027-agent-sessions`: sessions belong to the workspace of their window; the quit confirmation (User Story 5, scenario 6) also runs when one window closes.
- `035-menu-bar`: File › New Window gets its action and the binding Ctrl Shift N (⇧⌘N on macOS), which `035` held back "until it is built"; Close Window closes only the focused window.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Open a new window (Priority: P1)

A developer working in one repository wants a second one beside it, each with its own agents, without closing the first.

**Why this priority**: The heart of the feature; every other story assumes a second window exists.

**Independent Test**: With a workspace open, choose File › New Window; a second window shows the welcome screen; open another folder in it; both windows work, each with its own Explorer, sessions and terminals.

**Acceptance Scenarios**:

1. **Given** any window, **When** the user chooses File › New Window, runs "File: New Window" from the palette or presses Ctrl Shift N (⇧⌘N on macOS), **Then** a new window opens in front, showing the welcome screen, offset from the focused window so both can be seen.
2. **Given** two windows, **When** the user opens a folder, a workspace file, a recent workspace or a clone in one of them, **Then** only that window changes; the other keeps its workspace, tabs, sessions and terminals.
3. **Given** two windows with different workspaces, **When** an agent session runs in one, **Then** its row, status line, permission requests and notifications belong to that window only; the other window's sidebar does not list it.
4. **Given** two windows, **When** each opens a terminal, **Then** each terminal belongs to its window (`020-terminal`).
5. **Given** two windows, **When** the user changes a user-level setting in one (theme, keymap, a General setting), **Then** the other window applies it as well; a workspace-level setting applies only to the window showing that workspace.

---

### User Story 2 - Open a recent workspace in a new window (Priority: P2)

From the Recent quick pick a developer opens a workspace beside the current one rather than in place of it.

**Why this priority**: The fastest way to a second workspace; the palette already promises it.

**Independent Test**: Press Ctrl R, hold Ctrl and press Enter (or Ctrl-click) on a row; a new window opens with that workspace; the first window is unchanged.

**Acceptance Scenarios**:

1. **Given** the Recent quick pick (Ctrl R), **When** the user presses Ctrl+Enter or Ctrl-clicks a row (⌘ on macOS), **Then** a new window opens with that workspace, and the window the palette was opened from is unchanged, with no unsaved-files question.
2. **Given** the Recent quick pick, **When** the user presses Enter on a row, **Then** it opens in this window as before (`008`).

---

### User Story 3 - One window per workspace (Priority: P1)

A developer who asks to open a workspace that is already open in another window is taken to that window instead of getting a second copy.

**Why this priority**: Two windows on the same workspace would show two lists of the same sessions and could save over each other's sessions and layout; preventing it keeps every workspace's data in one place.

**Independent Test**: Open folder A in window 1; in window 2 open folder A again (Open Folder, Recent, Ctrl+Enter or a clone into it); window 1 comes to the front and window 2 is unchanged.

**Acceptance Scenarios**:

1. **Given** workspace A open in window 1, **When** the user opens A in window 2 by any route (Open Folder…, Open Workspace from File…, Open Recent, the welcome screen's recent list, Ctrl+Enter in Recent, a path on the command line), **Then** window 1 comes to the front, and window 2 keeps what it showed, with no unsaved-files or running-sessions question.
2. **Given** a workspace file and a single folder that is one of its folders, **When** both are opened, **Then** they are different workspaces and open in two windows; each lists only the sessions it started.
3. **Given** two windows, **When** each saves its sessions and layout, **Then** each writes only under its own workspace; reopening either workspace later shows only its own sessions, tabs and split.

---

### User Story 4 - Close a window, quit, and start again (Priority: P2)

A developer closes one window without disturbing the other, quits everything at once, and on the next start finds the windows they had.

**Why this priority**: Without it a second window is a trap: closing it could stop agents elsewhere, and quitting could lose a workspace.

**Independent Test**: Two windows, each with a running session. Close window 2: it asks about its own session only, and window 1 keeps running. Quit: one question names every running session. With "Reopen last workspace", start again: both workspaces come back in their own windows.

**Acceptance Scenarios**:

1. **Given** two windows, **When** the user closes one (Close Window, ⇧⌘W or Ctrl Shift W, the window's close button), **Then** only that window's unsaved files, running sessions and busy terminals are asked about, with the dialogs of quitting (`018`, `027` US5.6, `020`) titled "Close window?" instead of "Quit Coris?"; on confirmation its sessions are saved under its workspace and stopped and its terminals closed; the other window is untouched.
2. **Given** several windows, **When** the user quits (⌘Q, Coris › Quit Coris, File › Exit), **Then** unsaved files are asked about window by window, each window brought to the front for its question; then one "Quit Coris?" confirmation names the total of running sessions and busy terminals across all windows, or says every window will close when nothing runs; Cancel at any step keeps every window open.
3. **Given** "When Coris starts" set to "Reopen last workspace", **When** Coris starts with no path, **Then** every workspace that had a window open when Coris quit opens in its own window, in their former order, the one focused last in front; a workspace that can no longer be opened is skipped, and if none can, the welcome screen shows.
4. **Given** "When Coris starts" set to "Welcome" (the default), **When** Coris starts with no path, **Then** one window shows the welcome screen.
5. **Given** the user closes a window before quitting, **When** Coris starts again with "Reopen last workspace", **Then** that window's workspace does not come back.
6. **Given** the last open window on macOS, **When** the user closes it, **Then** it is asked about and closed as any window (scenario 1), and Coris keeps running with no window: the menu bar stays, with New Window, Open Folder…, Open Workspace from File…, Open Recent, Settings and Quit enabled; clicking the Dock icon, New Window or opening a workspace from the menu opens a window (the welcome screen, or that workspace). On Linux and Windows, closing the last window quits Coris after the same questions.
7. **Given** Coris running on macOS with no window, **When** the user quits, **Then** it quits without a question, and "Reopen last workspace" reopens the workspaces of the windows open when the last of them closed.

---

### User Story 5 - Menus follow the focused window (Priority: P3)

The menus and palette act on the window in front, and their enabled items match it.

**Why this priority**: Shared menus that act on the wrong window would be confusing, but this is mostly the existing behavior applied per window.

**Independent Test**: Window 1 shows a repository, window 2 the welcome screen; focus window 2: Git items are disabled; focus window 1: they are enabled and act on window 1.

**Acceptance Scenarios**:

1. **Given** two windows, **When** the focus moves between them, **Then** the menu items' enabled and checked states follow the focused window (`035` FR-012): a welcome-screen window disables the items that need a workspace.
2. **Given** a menu item, palette command or shortcut, **When** it runs, **Then** it acts on the focused window only; New Window, Open Recent, Settings and Quit are available in every window.

### Edge Cases

- The same file open in two windows (a folder in two different workspaces): each window has its own editor; saving in one is seen by the other as a change on disk and handled as any outside change (`018`).
- Two windows on workspaces that share a folder: each window's sessions are its own; an agent's permission request goes to the window of its session only.
- An agent's plan usage and quota are the agent's, not the window's: the usage shown for an agent is the same in every window.
- Trusting a folder in one window (or turning its language servers on) applies to every window that shows that folder.
- A recent workspace open in another window: the welcome screen and the Recent quick pick still list it; choosing it brings that window to the front (User Story 3).
- Cloning into an empty folder that another window has open: when the clone ends, that window comes to the front (User Story 3).
- A window's workspace folder is deleted while open: that window shows it unavailable as today (`001`); other windows are not affected.
- Quitting while a dialog is open in another window: that window comes to the front with its dialog; quitting waits for it.
- New Window while a modal dialog is open in the focused window: the new window still opens.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: File › New Window, its palette command and Ctrl Shift N (⇧⌘N on macOS) MUST open a new window showing the welcome screen, in front of the others.
- **FR-002**: Each window MUST show at most one workspace and keep its own tabs, editors, split, sidebars, layout, navigation history, terminals and agent sessions; an action in one window MUST NOT change another's.
- **FR-003**: Ctrl+Enter or Ctrl-click (⌘ on macOS) on a Recent row MUST open that workspace in a new window and leave the current window unchanged.
- **FR-004**: A workspace MUST be open in at most one window. Opening a workspace already open in another window, by any route, MUST bring that window to the front and leave the asking window unchanged. Two workspaces are the same when their identity used for saving (folder or workspace file) is the same.
- **FR-005**: Sessions, layout and open tabs MUST be saved per workspace; a window MUST NOT save, list or restore the sessions of a workspace it does not show.
- **FR-006**: Closing one window MUST ask, for that window only, about unsaved files, running sessions and busy terminals, with the dialogs used at quit titled "Close window?", and on confirmation save and stop its sessions and close its terminals; the other windows MUST keep running.
- **FR-007**: Quitting MUST ask about unsaved files window by window, then once about the running sessions and busy terminals of all windows together; Cancel at any step MUST leave every window open.
- **FR-007a**: The "Quit Coris?" confirmation MUST be asked even when nothing runs. With nothing running it is the confirm level of `013-dialogs`: Quit is the default button, so Enter quits, and "Don't ask again" sits at the left of the footer; on Quit the box sets the user setting `startup.confirm_quit` to false (Settings › General › Confirm before quitting turns it back on); with it off, quitting with nothing running asks nothing. While sessions or terminal programs run the confirmation is always asked, without the box.
- **FR-008**: With "When Coris starts" set to "Reopen last workspace", Coris MUST reopen every workspace that had a window open at quit, one window each, in their former order with the last focused in front, skipping those that cannot be opened; with none left, or with "Welcome", it MUST show one welcome window. A path given on the command line MUST open in one window, as today. (`058`: this is for a Coris that is starting; with one running, the `coris` command decides the window.)
- **FR-009**: User-level settings, the keymap, trusted folders, language-server switches and the recent list MUST be shared by all windows, and a change made in one MUST reach the others without a restart.
- **FR-010**: Menu items' enabled and checked states MUST follow the focused window, and every menu item, palette command and shortcut MUST act on the focused window only.
- **FR-011**: An agent's permission requests, notifications and alerts MUST go to the window of the session they concern; bringing that session to the front MUST bring its window to the front.
- **FR-012**: On macOS, closing the last window MUST keep Coris running with no window, until ⌘Q (Clarifications 2026-12-14); with no window, the Dock icon and New Window MUST open a welcome window, and Open Folder…, Open Workspace from File… and Open Recent MUST open their workspace in a new window. On Linux and Windows, closing the last window MUST quit Coris. Either way, the windows to reopen at start (FR-008) are those open when the last window was closed or Coris quit, whichever came first.
- **FR-013**: The welcome screen's "agents running" chip on a recent workspace MUST show the number of running sessions of that workspace when it is open in another window, and nothing otherwise.
- **FR-014**: The windows and their order to reopen at start (FR-008) MUST be kept in the user's state data, never in a settings layer or a workspace file, and MUST contain no credentials.

### Key Entities

- **Window**: one Coris window; shows the welcome screen or exactly one workspace; has its own tabs, sessions, terminals and layout; has a position in the window order.
- **Workspace**: as in `001-app-shell`; now open in at most one window at a time.
- **Open windows at quit**: the ordered list of workspaces that had a window when Coris quit or when the last window closed, whichever came first, and which window was focused last; read at start when "Reopen last workspace" is set.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A second window can be opened and a second workspace shown in it in under 5 seconds from the menu or the palette.
- **SC-002**: In window tests with two windows, no session, terminal, tab or layout of one window appears in or is saved under the other, in 100% of the open, close, quit and restart flows covered by User Stories 1 to 4.
- **SC-003**: Opening a workspace already open elsewhere never creates a second window for it (0 duplicates across every route of User Story 3, scenario 1).
- **SC-004**: Closing one of two windows leaves the other's running sessions running, with no interruption to their turns.
- **SC-005**: With "Reopen last workspace", 100% of the workspaces that had a window at quit and still exist come back on the next start.
- **SC-006**: With four windows open, typing in one window redraws that window only; the other windows are not redrawn.

## Assumptions

- The new window's size is the default window size; its position is offset from the focused window. Window positions and sizes are not restored across starts (out of scope, as they are today for the single window). Replaced by `044-window-placement`.
- A window shows a workspace or the welcome screen; there is no window holding only an editor, a chat or a terminal (tear-off windows are out of scope).
- Moving a tab, session or terminal from one window to another is out of scope.
- A macOS Window menu listing the open windows, and a Dock menu, are out of scope; the system's own window switching (⌘`, Mission Control) is enough.
- How agent processes are shared between windows is left to the plan; the user sees each window's sessions as its own, and the constitution's rules (no agent starts on its own, no auto-approval) hold in every window.
- Recent workspaces are recorded as today, when a workspace opens in any window.
