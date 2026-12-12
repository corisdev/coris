# Feature Specification: Welcome screen

**Feature Branch**: `feat/009-welcome`

**Created**: 2026-12-11

**Status**: Draft

**Input**: The window shown when no workspace is open: open a folder, a workspace file or clone a repository; recent workspaces; agents found on this computer. Depends on `003-main-shell`; the open and recent behavior builds on `001-app-shell` (FR-001, FR-003, FR-004).

**Design reference**: `corisdev/coris-design` @ `c6021cd`

**Screens**: `screens/Welcome.dc.html`; `screens/SettingsGeneral.dc.html` ("When Coris starts")

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Two parts

- **Part A, interface with sample data**: User Story 1 and the layout of User Stories 2 and 3, with placeholder recent workspaces and agents from `crates/coris_ui/src/sample.rs`. Choosing a recent workspace or Open folder shows the main window with its sample data.
- **Part B, real data**: the rest of User Stories 2 and 3. Opening folders and workspace files and the recent list need `coris_workspace` (M1 in `docs/ARCHITECTURE.md`, recent workspaces in SQLite); cloning needs `coris_git` (M4, the `git` CLI); running-agent counts and agent detection need `coris_agent` (M6).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Start from an empty window (Priority: P1)

A developer starts Coris with no workspace and sees how to begin.

**Why this priority**: It is the first screen a new user sees.

**Independent Test**: Start with no workspace; the screen matches `Welcome.dc.html` at 1440×900.

**Acceptance Scenarios**:

1. **Given** no workspace is open, **When** the window shows, **Then** the title bar shows only the Coris mark and "No workspace open" in `muted`, there are no sidebars, and the status bar reads "Ready".
2. **Given** the welcome content, **When** it renders, **Then** it is a column at most 720 wide, centered, with a padding of 40 by 24 and 28 between blocks: the Coris lockup (mark and "coris" in the code font at 34, weight 600, `foreground-bright`), the heading "Open a workspace" (26, weight 600), and the line "A workspace is one or more folders. Agents, files and git all work inside it." (14, `muted`).
3. **Given** the actions row, **When** it renders, **Then** it shows three 36-high buttons: "Open folder" on `primary`, then "Open workspace file" and "Clone repository".
4. **Given** a workspace was open when Coris last quit, **When** Coris starts again, **Then** Settings › General "When Coris starts" decides (`014-settings-general`): "Reopen last workspace" (the default) opens it, "Welcome" shows this screen; with no last workspace, or when it can no longer be opened, Welcome shows either way.

---

### User Story 2 - Open or reopen a workspace (Priority: P1)

The developer opens a folder, a `.coris-workspace` file, or one of the recent workspaces, or clones a repository to work on.

**Why this priority**: Nothing else in Coris works without an open workspace.

**Independent Test**: Choose Open folder, pick a directory; the main window shows it. Quit, start again; it is listed under RECENT.

**Acceptance Scenarios**:

1. **Given** the RECENT heading, **When** the list renders, **Then** it is a card with one 52-high row per recent workspace, newest first: the name in `foreground-bright` weight 500, and below it the path and the number of folders in the code font in `muted`.
2. **Given** a recent workspace with sessions still running, **When** its row renders, **Then** it shows a chip with an `agent` dot and "N agents running".
3. **Given** a recent row, **When** the user clicks it, **Then** that workspace opens in the window.
4. **Given** Open folder, **When** the user picks a directory in the system dialog, **Then** it opens as a one-folder workspace.
5. **Given** Open workspace file, **When** the user picks a `.coris-workspace` file, **Then** that workspace opens.
6. **Given** Clone repository, **When** the user presses it, **Then** [NEEDS CLARIFICATION: how does the user give the repository URL and the destination folder? No dialog is designed.]
7. **Given** a recent workspace whose file or folder no longer exists, **When** the user clicks it, **Then** the user is told the path is missing and the welcome screen stays.

---

### User Story 3 - Check which agents are available (Priority: P2)

Before opening anything, the developer sees which agent CLIs Coris found and how to get the missing ones.

**Why this priority**: Helps first-time setup; a workspace can be opened without it.

**Independent Test**: With the sample data, the agents card matches the design.

**Acceptance Scenarios**:

1. **Given** the AGENTS ON THIS COMPUTER heading, **When** the card renders, **Then** each known agent has a 40-high row: name (110 wide), its CLI command in the code font in `muted`, and "Found" in `success` or "Not found" in `muted`.
2. **Given** an agent that was not found, **When** its row renders, **Then** it ends with an "Install guide" link in `primary`, which [NEEDS CLARIFICATION: where does Install guide lead: the agent's own website in the browser, or a help page inside Coris?]
3. **Given** the card, **When** it renders, **Then** a line under it reads "Each agent signs in through its own CLI. Coris stores no API keys." in `muted` at 12.
4. **Given** real data, **When** the card renders, **Then** found or not found is decided by looking for the command, without running it.

### Edge Cases

- No recent workspaces: the RECENT block is hidden; the actions and the agents card stay.
- Many recent workspaces: the list shows the most recent ones that fit; older ones are not shown.
- Long names and paths are cut with an ellipsis and never wrap.
- The window is narrower than 720 plus padding: the column shrinks with the window.

## Requirements *(mandatory)*

### Functional Requirements

**Part A, interface with sample data**

- **FR-001**: With no workspace open, the window MUST show the welcome screen as in User Story 1.
- **FR-002**: The three actions, the recent list and the agents card MUST render as in User Stories 1 to 3.
- **FR-003**: Choosing a recent row MUST show the main window.
- **FR-004**: Colors, sizes and fonts MUST come from `crates/coris_ui/src/theme.rs`; sample content from `crates/coris_ui/src/sample.rs`. The lockup uses the brand assets already in `assets/brand/`.

**Part B, real data** (depends on `coris_workspace`, M1; `coris_git`, M4; `coris_agent`, M6)

- **FR-005**: Open folder and Open workspace file MUST use the system file dialog and open the choice as `001-app-shell` requires.
- **FR-006**: The recent list MUST come from the recent workspaces store of `docs/ARCHITECTURE.md`.
- **FR-007**: Opening anything from this screen MUST NOT run any program from the opened folder (constitution III).
- **FR-008**: Cloning MUST use the user's git credential helper and SSH agent; Coris asks for and stores no credential (constitution IV).
- **FR-009**: Agent detection MUST NOT run the agent.

### Key Entities

- **Recent workspace**: name, path of the workspace file or folder, number of folders, number of running sessions.
- **Agent entry**: name, CLI command, found state.

## Out of scope

Removing entries from the recent list, pinning, a "what's new" section, signing in to anything, installing agents from Coris.

## Deviations from the design

To be filled in during implementation.

| Where | Design | Built | Why |
|---|---|---|---|

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: At 1440×900 the column is 720 wide, buttons 36, recent rows 52 and agent rows 40, matching `Welcome.dc.html` within 1 px.
- **SC-003** (Part B): From a cold start, a user reopens a recent workspace with one click in under 3 seconds.
- **SC-004** (Part B): Showing the welcome screen starts no child process; agent detection only looks commands up.

## Assumptions

- "Agents running" on a recent workspace counts sessions that keep running after the workspace's window closed or that run in another window; if neither happens, the chip does not show.
- Sample workspace names, paths and agents in the design are illustrative.
