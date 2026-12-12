# Feature Specification: Settings, General page

**Feature Branch**: `feat/014-settings-general`

**Created**: 2026-12-11

**Status**: Draft

**Input**: The General page of Settings: startup, files (auto save, ignored files, unsaved tabs), notifications, defaults for new sessions (agent, worktree or folder, worktree location, branch prefix, cleanup after merge), updates and privacy, with the User / Workspace / folder scope and settings marked "user only". Depends on `007-settings` (the Settings tab, navigation and scope chips); its values feed `006-new-session`, `009-welcome`, `010-search`, `012-main-window-controls` and `013-dialogs`.

**Design reference**: `corisdev/coris-design` @ `c6021cd`

**Screens**: `screens/SettingsGeneral.dc.html`

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Two parts

- **Part A, interface with sample data**: User Stories 1 to 3. The page, its sections, segmented controls, switches and fields change sample state as the design's `this.state` does (`start`, `save`, `run`, `chan` and eight switches), and the hints follow; nothing is written to disk.
- **Part B, real data**: User Story 4. Reading and writing the layers needs `coris_settings` (M1 in `docs/ARCHITECTURE.md`); each setting then takes effect in the crate that owns its behavior: startup and restored sessions in `coris_workspace` (M1); hiding ignored files in `coris_project` (M1); auto save and the unsaved tab question in the editor (M2); notifications, the default agent, worktrees, branch prefix and cleanup in `coris_agent` (M6); updates in packaging (M7). Usage data and crash reports have no crate or milestone yet (see the clarification in User Story 3).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See and change how Coris starts and saves (Priority: P1)

A developer opens Settings › General and sets what happens at startup and how files are saved.

**Why this priority**: General is the first entry of the navigation and the page most users visit first.

**Independent Test**: With the sample data, open General and change each control in the left column; the hints and labels follow as in `SettingsGeneral.dc.html`.

**Acceptance Scenarios**:

1. **Given** the Settings tab, **When** the user selects General in the navigation (`007-settings`), **Then** the content area shows the scope row, the heading "General" with "How Coris starts, saves files, runs new sessions and tells you when an agent needs you.", and two columns 24 apart, each a stack of sections 16 apart.
2. **Given** the scope row, **When** it renders, **Then** "Editing" in `muted` is followed by the chips User, Workspace and one per folder (26 high), the selected one with a `primary` outline and `foreground-bright` text, and the note "Settings marked "user only" are not available per workspace or folder."
3. **Given** a section, **When** it renders, **Then** its caption is in capitals at 11, weight 600, `muted`, with "· USER ONLY" where the design marks it, above a card on `panel` with a `border-strong` outline and a radius of 8, whose rows are 44 high, divided by `border` lines, with the name in `foreground-bright` and a one-line hint in `muted` at 12 cut with an ellipsis.
4. **Given** STARTUP · USER ONLY, **When** the user picks "Reopen last workspace" or "Welcome", **Then** the hint reads "Opens your last workspace" or "Shows recent workspaces".
5. **Given** "Restore sessions", **When** it renders, **Then** its hint reads "Reopened sessions are paused until you resume them" and the switch toggles On and Off.
6. **Given** FILES, **When** the user picks Auto save "Off", "After delay" or "On focus change", **Then** the hint reads "Saved when you press Ctrl S", "Saved 1 s after you stop typing" or "Saved when the tab loses focus".
7. **Given** FILES, **When** it renders, **Then** "Hide ignored files" ("Entries matched by .gitignore are left out of Files and Search") and "Confirm before closing unsaved tabs" ("Shows the Save changes dialog") each have a switch.
8. **Given** a segmented control, **When** it renders, **Then** its options sit in one `border-strong` outline with a radius of 6, 24 high, at 12; the chosen option has the `selected` background and `foreground-bright` text, the others `muted`.
9. **Given** a switch, **When** it renders, **Then** it is 34×20 with a radius of 10 and a 16 `foreground-bright` knob, `success` with the knob right when on and `border-strong` with the knob left when off, with "On" or "Off" in `muted` at 12 before it.
10. **Given** the status bar, **When** General is active, **Then** it reads "Settings" on the left and "Saved to <file>" on the right, naming the file of the selected scope.

---

### User Story 2 - Defaults for new sessions (Priority: P1)

The developer sets which agent new sessions start with and whether they run in their own worktree.

**Why this priority**: `006-new-session` and the composer (`012-main-window-controls`) take their defaults from here.

**Independent Test**: With the sample data, change each control in NEW SESSIONS; the hint follows.

**Acceptance Scenarios**:

1. **Given** NEW SESSIONS, **When** it renders, **Then** "Default agent" ("Preselected in New session and in the composer") shows a dropdown chip 26 high with the agent's name and "▾".
2. **Given** "Run in", **When** the user picks "New worktree" or "The folder itself", **Then** the hint reads "On its own branch and directory" or "Directly in your working tree".
3. **Given** "Worktree location" ("One directory per session") and "Branch prefix" ("Prefix for branches an agent creates"), **When** they render, **Then** each value sits in a field 190 wide and 26 high in the code font on `sunken` with a `border-strong` outline and a radius of 6, and the user can edit it.
4. **Given** "Remove worktree after merge" ("The branch is kept until you delete it"), **When** it renders, **Then** it has a switch.

---

### User Story 3 - Notifications, updates and privacy (Priority: P2)

The developer decides how Coris tells them an agent needs them, and what Coris sends over the network.

**Why this priority**: Useful once agents run in the background (M6) and once builds are released (M7).

**Independent Test**: With the sample data, the two sections render and their switches and channel control change.

**Acceptance Scenarios**:

1. **Given** NOTIFICATIONS · USER ONLY, **When** it renders, **Then** "An agent needs approval" ("When the session is not on screen") and "An agent finishes or fails" ("When Coris is in the background") each show a dropdown chip ("System notification ▾" in the design), and "Play a sound" ("With either notification") has a switch.
2. **Given** UPDATES AND PRIVACY · USER ONLY, **When** it renders, **Then** "Update channel" shows the version and when updates were last checked as its hint, a Stable / Preview segmented control and a "Check now" chip; "Install updates automatically" ("Applied the next time Coris starts") has a switch.
3. **Given** UPDATES AND PRIVACY, **When** it renders, **Then** "Send anonymous usage data" ("Feature counts only. Never code, prompts or file names.") and "Send crash reports" ("Stack traces of Coris itself") each have a switch, off by default.
4. **Given** usage data or crash reports switched on, **When** Coris runs, **Then** [NEEDS CLARIFICATION: does Coris send usage data and crash reports at all, and if so to whom? `docs/ARCHITECTURE.md` has no crate, service or milestone for them, and this decides whether these two rows are built or left out.]
5. **Given** "Check now" or automatic updates, **When** used, **Then** [NEEDS CLARIFICATION: how does Coris find and install updates? M7 plans packaging for macOS and Linux but no update mechanism, and Linux packages are often updated by the system's package manager instead.]

---

### User Story 4 - The settings are saved and take effect (Priority: P2)

Part B. Each control reads its resolved value, writes changes to the selected scope at once, and the feature that owns the setting follows it.

**Why this priority**: Makes the page real; each effect lands with the milestone of its owner.

**Independent Test**: Choose "Welcome" under When Coris starts and restart Coris; the Welcome screen appears and `~/.config/coris/settings.toml` holds the choice. Turn off "Hide ignored files" for one folder; ignored entries appear in Files for that folder only.

**Acceptance Scenarios**:

1. **Given** a control, **When** it changes, **Then** the setting is written at once to the layer of the selected scope and the status bar names the file written.
2. **Given** a section marked "user only", **When** the scope is Workspace or a folder, **Then** its settings are not written to that scope; they live only in the user layer.
3. **Given** "When Coris starts", **When** Coris starts, **Then** it reopens the last workspace or shows Welcome (`009-welcome`).
4. **Given** "Restore sessions" on, **When** a workspace reopens, **Then** its sessions come back paused until the user resumes them.
5. **Given** Auto save and "Confirm before closing unsaved tabs", **When** the editor (M2) saves or closes a tab, **Then** it follows them; the question is the unsaved changes dialog of `013-dialogs`.
6. **Given** "Hide ignored files", **When** Files and Search list entries, **Then** entries matched by `.gitignore` are left out or shown as set (`010-search`).
7. **Given** the NEW SESSIONS values, **When** New session opens (`006-new-session`), **Then** they are its defaults: agent, worktree or folder, the worktree under "Worktree location", and the branch named with "Branch prefix".
8. **Given** "Remove worktree after merge" on, **When** a session's branch is merged, **Then** its worktree is removed and the branch is kept.
9. **Given** the notification settings, **When** a session that is not on screen needs approval, or one finishes or fails while Coris is in the background, **Then** Coris notifies as set, with a sound if "Play a sound" is on.

### Edge Cases

- A worktree location that does not exist or cannot be written: the value is kept, and creating a worktree reports the problem when a session starts (`006-new-session`).
- An empty branch prefix: branches are named without a prefix.
- A settings file with a syntax error: the page shows the error and does not overwrite the file (as `007-settings`).
- The default agent is not installed: the chip still names it, and New session handles it as `006-new-session` says.
- A workspace or folder layer that sets a "user only" setting by hand: it is ignored, and the user layer's value applies.

## Requirements *(mandatory)*

### Functional Requirements

**Part A, interface with sample data**

- **FR-001**: General MUST open from the Settings navigation and show the sections and rows of `SettingsGeneral.dc.html` in two columns.
- **FR-002**: Segmented controls MUST allow one choice and update their hint; switches MUST toggle and update their On / Off label.
- **FR-003**: "Worktree location" and "Branch prefix" MUST be editable text in the code font.
- **FR-004**: The dropdown chips render; their menus are not drawn and open nothing in this feature (see Waiting for design).
- **FR-005**: Colors, sizes and fonts MUST come from `crates/coris_ui/src/theme.rs`; sample content from `crates/coris_ui/src/sample.rs`.

**Part B, real data** (depends on `coris_settings`, `coris_workspace` and `coris_project`, M1; the editor, M2; `coris_agent`, M6; packaging, M7)

- **FR-006**: Changes MUST be saved at once to the selected scope's layer; settings of sections marked "user only" MUST be read and written only in the user layer.
- **FR-007**: Each setting MUST take effect in the feature that owns it, as User Story 4 lists, without restarting Coris, except "When Coris starts" and "Install updates automatically", which by their meaning act at the next start.
- **FR-008**: Usage data and crash reports MUST be off by default and MUST NOT include code, prompts, file names or credentials (constitution IV; the design's own wording).
- **FR-009**: Nothing from a folder MUST run because of a setting on this page (constitution III).

### Key Entities

- **General settings**: startup choice, restore sessions, auto save mode, hide ignored files, confirm unsaved tabs, two notification choices, sound, default agent, run in, worktree location, branch prefix, remove worktree after merge, update channel, automatic updates, usage data, crash reports.
- **User-only setting**: a setting that exists only in the user layer.

## Waiting for design

| Element | Where | Spec once drawn |
|---|---|---|
| Notification choice menu (only "System notification" is shown) | NOTIFICATIONS | this spec |
| Default agent menu | NEW SESSIONS | this spec |
| How "user only" sections look while Workspace or a folder is selected | whole page | this spec |

## Out of scope

The other Settings pages (`007-settings`, `015-settings-permissions`, `016-settings-appearance`, `017-settings-keymap`); the system notification's own look; the update download and install itself (packaging, M7); the unsaved changes dialog (`013-dialogs`).

## Deviations from the design

To be filled in during implementation.

| Where | Design | Built | Why |
|---|---|---|---|

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: At 1440×900 rows are 44 high, switches 34×20, segmented options 24 and fields 190×26, matching `SettingsGeneral.dc.html` within 1 px.
- **SC-003**: Window tests show each segmented control and switch updating its hint or label with the sample data.
- **SC-004** (Part B): A changed setting is in its file within 1 second, and the status bar names that file.
- **SC-005** (Part B): With default settings, Coris sends nothing about its use or its crashes.

## Assumptions

- The design's initial values are the defaults: Reopen last workspace, Restore sessions on, Auto save Off, Hide ignored files on, Confirm unsaved tabs on, System notification for both, sound off, New worktree, `~/.coris/worktrees`, `agent/`, Remove worktree after merge on, Stable, automatic updates on, usage data and crash reports off.
- "Claude Code" as default agent, the folder names, "Coris 0.1.0 · checked 2 hours ago" and the paths in the design are sample data.
- Ctrl S in the Auto save hint is shown for Linux; on macOS it is ⌘ S, as `017-settings-keymap` says.
