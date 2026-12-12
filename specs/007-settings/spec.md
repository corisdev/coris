# Feature Specification: Settings screen

**Feature Branch**: `feat/007-settings`

**Created**: 2026-12-11

**Status**: Draft

**Input**: The Settings tab: section navigation, the User / Workspace / per-folder scope, per-folder language server switches with a preview of `settings.toml`, and the agents table. Depends on `003-main-shell`; builds on the settings layers of `001-app-shell`.

**Design reference**: `corisdev/coris-design` @ `c6021cd`

**Screens**: `screens/Settings.dc.html`; `screens/Dialogs.dc.html` (the warning before turning on language servers); `screens/SettingsPermissions.dc.html` (trusted folders, read only here)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Two parts

- **Part A, interface with sample data**: User Stories 1 to 3 on placeholder folders, servers and agents from `crates/coris_ui/src/sample.rs`. Switches change sample state and the preview follows; nothing is written to disk and no server starts.
- **Part B, real data**: User Story 4. Reading and writing the three layers needs `coris_settings` (M1 in `docs/ARCHITECTURE.md`); saving the workspace layer needs `coris_workspace` (M1); the server list, running state, Restart and per-server switches need `coris_lsp` (M2); the agents table needs the registry in `coris_agent` (M6).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Open settings and find a section (Priority: P1)

A developer opens Settings from the title bar and moves between sections.

**Why this priority**: Every other story happens inside this screen.

**Independent Test**: With the sample data, open Settings; the tab, navigation and layout match `Settings.dc.html`.

**Acceptance Scenarios**:

1. **Given** the main window, **When** the user presses the settings button in the title bar or runs "Open settings" (Ctrl ,) from the command palette, **Then** a Settings tab opens and is active in the center column, and the right sidebar is hidden.
2. **Given** the Settings tab, **When** it renders, **Then** a navigation column 180 wide on `panel`, with a `border` divider, lists General, Agents, Language servers, Permissions, Appearance and Keymap as rows 30 high; the current section has the `selected` background and `foreground-bright` text, the others `muted`.
3. **Given** the content area, **When** it renders, **Then** it has a padding of 20 by 28 and sections 22 apart, each with a heading at 16, weight 600, `foreground-bright`, and a description line in `muted`.
4. **Given** the status bar, **When** Settings is active, **Then** it reads "Settings" on the left and, on the right, where the last change was saved ("Saved to <file>").
5. **Given** the navigation, **When** the user selects General, Permissions, Appearance or Keymap, **Then** that page replaces the content area (`014-settings-general`, `015-settings-permissions`, `016-settings-appearance`, `017-settings-keymap`); Agents and Language servers are sections of this page, and selecting either brings it into view.

---

### User Story 2 - Turn language servers on per folder (Priority: P1)

The developer turns language servers on for a folder they trust, sees which servers run, and sees what will be written to the folder's settings file.

**Why this priority**: Language servers run code from the folder, so they are off by default (constitution III); this screen is where the user opts in.

**Independent Test**: With the sample data, switch a folder on and off; the label, the server list and the preview follow.

**Acceptance Scenarios**:

1. **Given** the Language servers section, **When** it renders, **Then** it explains "Off by default, because a language server runs code from the folder. Turn them on per folder." and shows a card with one 44-high row per folder: folder name, language, the folder's servers in the code font, "On" or "Off", and a switch.
2. **Given** a switch, **When** it is on, **Then** its track is `success` and the knob on the right; off, the track is `border-strong` and the knob on the left.
3. **Given** a folder switched on, **When** the section renders, **Then** a second card lists that folder's servers in 40-high rows: a running server shows "Running · <folder>" in `success` with Restart and Turn off; a server switched off shows "Off for <folder>" in `muted` with Turn on.
4. **Given** any switch change, **When** the preview renders, **Then** the code block on `sunken` shows the folder's `.coris/settings.toml` as it will be written: `[lsp] enabled = true|false`, plus a `[lsp.servers.<name>] enabled = false` table for each server switched off.
5. **Given** the scope chips (User, Workspace, one per folder), **When** the user picks one, **Then** it gets a `primary` outline and the hint reads "A folder's setting overrides the workspace, which overrides the user."
6. **Given** a scope, **When** the user flips a folder's switch, **Then** the change is written to the selected scope's layer, and the preview and the status bar name that layer's file. This follows the Settings pages added in design `c6021cd` (User → `~/.config/coris/settings.toml`, Workspace → the `.coris-workspace` file, a folder → `<folder>/.coris/settings.toml`); `Settings.dc.html` still titles its preview with the folder's file while Workspace is selected, which the implementation records as a deviation.
7. **Given** a folder that is not trusted (Settings › Permissions, `015-settings-permissions`), **When** the user turns its language servers on, **Then** the warning dialog of `Dialogs.dc.html` asks "Turn on language servers for <folder>?", names the server and says it runs code from the folder; Cancel is the default, "Turn on" is neutral, and a "Trust this folder" check box (checked) marks the folder trusted when the user turns them on. A trusted folder switches without the dialog.

---

### User Story 3 - See the configured agents (Priority: P2)

The developer checks which agents Coris knows, how each is started, and whether each was found on the computer.

**Why this priority**: Needed to diagnose why an agent does not start, but sessions work without visiting it.

**Independent Test**: With the sample data, the table matches the design.

**Acceptance Scenarios**:

1. **Given** the Agents section, **When** it renders, **Then** it explains "The chat command starts the agent's ACP adapter. The CLI command runs it in a terminal." and shows one 44-high row per agent: name (100 wide), chat command in the code font cut with an ellipsis, CLI command (60 wide), state ("Found" in `success`, "Not found" in `muted`) and an Edit button.
2. **Given** the table, **When** it renders, **Then** a "+ Add agent" button follows it.

---

### User Story 4 - Settings are real and take effect (Priority: P2)

Part B. The screen reads the three layers, writes changes to the right file at once, and language servers start or stop as the switches say.

**Why this priority**: Makes the M2 per-project switch usable from the interface.

**Independent Test**: Turn on language servers for one folder; its `.coris/settings.toml` gains `[lsp] enabled = true`, rust-analyzer starts, and diagnostics appear; turn it off and the server stops.

**Acceptance Scenarios**:

1. **Given** a folder switch, **When** it changes, **Then** the setting is saved immediately, the status bar names the file written, and `coris_lsp` starts or stops that folder's servers.
2. **Given** Restart on a running server, **When** pressed, **Then** that server alone restarts for that folder.
3. **Given** a settings file changed outside Coris, **When** it is saved, **Then** the screen shows the new values (as `001-app-shell` requires).
4. **Given** a settings file with a syntax error, **When** the screen opens, **Then** it shows the error and does not overwrite the file.
5. **Given** the agents table, **When** it renders, **Then** it lists the registry's agents and their found state, checked without running them.

### Edge Cases

- A folder with no known language servers: its row says so and has no switch.
- A server that fails to start: its row shows the failure instead of "Running", and the switch stays on.
- A read-only settings file: the switch does not move and the user is told why.
- A workspace that has never been saved: the workspace scope says where it will be saved, or is unavailable.

## Requirements *(mandatory)*

### Functional Requirements

**Part A, interface with sample data**

- **FR-001**: Settings MUST open as a center tab from the title bar and from the command palette, and hide the right sidebar while active.
- **FR-002**: The navigation MUST mark the current entry; Agents and Language servers MUST bring their section into view, the other entries MUST open their own page.
- **FR-003**: Each folder switch MUST toggle, and the server card and preview MUST follow it as in User Story 2.
- **FR-004**: The scope chips MUST allow one selection at a time.
- **FR-005**: Edit, + Add agent, Restart, Turn off and Turn on render; Edit and + Add agent have no effect in this feature.
- **FR-006**: Colors, sizes and fonts MUST come from `crates/coris_ui/src/theme.rs`; sample content from `crates/coris_ui/src/sample.rs`.
- **FR-007**: The warning dialog MUST follow the warning level of `013-dialogs`.

**Part B, real data** (depends on `coris_settings` and `coris_workspace`, M1; `coris_lsp`, M2; `coris_agent`, M6)

- **FR-008**: Changes MUST be written to the layer chosen by the scope, in the formats of `docs/ARCHITECTURE.md` (user and folder TOML files, the workspace file's `settings` key).
- **FR-009**: Language servers MUST start only for folders whose resolved settings turn them on; the default is off (constitution III). Turning them on for a folder that is not trusted MUST go through the warning dialog.
- **FR-010**: The preview MUST show exactly what is written to the file.
- **FR-011**: No credential MUST be shown, asked for or stored on this screen (constitution IV).

### Key Entities

- **Scope**: User, Workspace, or one folder; each maps to one settings layer.
- **Folder language server setting**: master switch plus per-server overrides.
- **Server state**: running, off, or failed, per (folder, server).
- **Agent entry**: name, chat command, CLI command, found state.

## Out of scope

The General, Permissions, Appearance and Keymap pages (specs 014 to 017); the agent edit and add forms (not designed); editing settings files as text from this screen; themes and key bindings (M7).

## Deviations from the design

To be filled in during implementation.

| Where | Design | Built | Why |
|---|---|---|---|

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: At 1440×900 the navigation is 180 wide, folder rows 44, server rows 40 and agent rows 44, matching `Settings.dc.html` within 1 px.
- **SC-003**: Window tests show the switches, server card and preview following each other with the sample data.
- **SC-004** (Part B): A server starts or stops within 2 seconds of its switch changing, without restarting Coris.
- **SC-005** (Part B): Opening Settings starts no process.

## Assumptions

- Agents and Language servers form one scrolling page, as both navigation entries link to `Settings.dc.html`; the other entries are separate pages.
- Changes save immediately; there is no Save button, as the status bar's "Saved to …" suggests.
- Sample folder names, languages and server names in the design are illustrative.
