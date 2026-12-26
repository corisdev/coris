# Feature Specification: Settings, General page

**Feature Branch**: `feat/014-settings-general`

**Created**: 2026-12-11

**Status**: Implemented, with User Story 5 (`AgentFlow.dc.html` card 7, design `8ccec54`; FR-012 to FR-014) built on 2026-12-14

**Input**: The General page of Settings: startup, files (auto save, ignored files, unsaved tabs), notifications, defaults for new sessions (agent, worktree or folder, worktree location, branch prefix, cleanup after merge), updates and privacy, with the User / Workspace / folder scope and settings marked "user only". Depends on `007-settings` (the Settings tab, navigation and scope chips); its values feed `006-new-session`, `009-welcome`, `010-search`, `012-main-window-controls` and `013-dialogs`.

**Design reference**: `shoaldev/shoal-design` @ `8ccec54` (synced 2026-12-13 from `c6021cd`: the scope chips now switch scope, with set-here dots, "From …" labels, Reset and locked user-only sections)

**Screens**: `screens/SettingsGeneral.dc.html` (unchanged up to `dae88b2` but for the shared chrome: title bar and status bar, owned by `003`, `035` and `019`); `screens/AgentFlow.dc.html` card 7 (system notification and sound)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Two parts

- **Part A, the page**: User Stories 1 to 3. The page, its sections, segmented controls, switches and fields, on the real settings: there is no sample state; every control reads the value that applies at the selected scope and writes its change at once (plan research R1, as `017`).
- **Part B, the effects**: User Story 4. Each setting takes effect in the crate that owns its behavior: startup and restored sessions in `coris_ui` and `coris_workspace`; hiding ignored files in `coris_project`; auto save and the unsaved tab question in the editor; notifications, the default agent, worktrees, branch prefix and cleanup in `coris_agent` and `coris_git`; the update check reads the release list in `coris_workspace` and asks for it from `coris_ui` (Clarification 2026-12-13). Usage data and crash reports are not built (Clarification 2026-12-13).

## Clarifications

### Session 2026-12-13

- Q: Are "Send anonymous usage data" and "Send crash reports" built, and where would they send? → A: neither row is built; Coris sends no usage data and no crash reports (a deviation from the design).
- Q: How far do updates go, with no update mechanism yet? → A: checking only. "Update channel" shows the running version, Stable / Preview chooses whether pre-releases count, and "Check now" asks GitHub Releases for a newer version and offers a link to download it; nothing is downloaded or installed, and "Install updates automatically" is not built. Replaced by `045-auto-update`, which checks on its own and builds the switch.
- Q: How real are the notification rows, with no system notifications in Coris yet? → A: real system notifications through `notify-rust` (macOS and Linux), sent when a session not on screen needs approval and when a session finishes or fails while Coris is in the background; "Play a sound" uses the notification's default system sound; the chips name "System notification" and open no menu.
- Q: Does "Remove worktree after merge" remove worktrees by itself? → A: yes, safely: when Coris reads the branches again (fetch, refresh, start), a session's worktree is removed if its branch is merged into the session's base, the worktree has no uncommitted changes and the session is not running; the branch is kept and a notice says what was removed.
- Q: Does the "Default agent ▾" chip open a menu, though the design does not draw one? → A: yes, a dropdown listing the registry's agents (built-in and user-added), those not installed dimmed as in New session; the notification chips open nothing (a deviation from the design).

### Session 2026-12-13 (design `8ccec54`: `AgentFlow.dc.html` card 7)

- Q: The board asks for "a new page or group: Settings › Notifications" with one choice per event. Page or group? → A: The NOTIFICATIONS · USER ONLY group of this page, with the board's four rows (answered 2026-12-14).
- Q: User Story 4, scenario 9 keeps the session title out of a notification; User Story 5, scenario 2 shows it with what the request wants. Which holds? → A: User Story 5: the title and one line of the request (FR-014); scenario 9 of User Story 4 is replaced (answered 2026-12-14).
- Q: Buttons and clicks on a notification exist only where the system reports them. What does macOS get? → A: The notification alone; "Allow once", "Open" and the click that selects the session work where the system reports them (Linux through D-Bus) (answered 2026-12-14).
- Q: Which events? → A: Four rows: "Agent needs you" (a permission request or a question), "Agent finished a turn", "Agent failed", each Always / When Coris is in the background (default) / Never, and "Play a sound", Off by default. They replace the two dropdown chips and the switch of User Story 3, scenario 1.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See and change how Coris starts and saves (Priority: P1)

A developer opens Settings › General and sets what happens at startup and how files are saved.

**Why this priority**: General is the first entry of the navigation and the page most users visit first.

**Independent Test**: In a workspace with two folders, open General and change each control in the left column; the hints and labels follow as in `SettingsGeneral.dc.html`.

**Acceptance Scenarios**:

1. **Given** the Settings tab, **When** the user selects General in the navigation (`007-settings`), **Then** the content area shows the scope row, the heading "General" with "How Coris starts, saves files, runs new sessions and tells you when an agent needs you.", and two columns 24 apart, each a stack of sections 16 apart.
2. **Given** the scope row, **When** it renders, **Then** "Editing" in `muted` is followed by the chips User, Workspace and one per folder (26 high), the selected one with a `primary` outline and `foreground-bright` text, the others `border-strong` and `foreground`; pressing a chip selects that scope. The note reads "Your defaults. A workspace or folder can override the settings that are not marked “user only”." at User, and "Showing what applies to this workspace. A dot marks a setting changed here." (or "… to <folder>. …") otherwise.
11. **Given** Workspace or a folder selected, **When** a layered setting (Auto save, Hide ignored files, Confirm before closing unsaved tabs, Default agent, Run in, Worktree location, Branch prefix, Remove worktree after merge) renders, **Then** it shows the value that applies there. A value set at this scope has a 6 `primary` dot before its name and a "Reset" chip that removes it from this scope; an inherited value shows "From User" or "From Workspace" after its name, at 11.5 in `subtle`.
12. **Given** Workspace or a folder selected, **When** a section marked "user only" renders, **Then** its caption has a 12 lock icon in `subtle` and, at the right, "Change in User settings" in `primary` at 12, which selects User; its card is at 0.45 opacity and ignores the pointer.
3. **Given** a section, **When** it renders, **Then** its caption is in capitals at 11, weight 600, `muted`, with "· USER ONLY" where the design marks it, above a card on `panel` with a `border-strong` outline and a radius of 8, whose rows are 44 high, divided by `border` lines, with the name in `foreground-bright` and a one-line hint in `muted` at 12 cut with an ellipsis.
4. **Given** STARTUP · USER ONLY, **When** the user picks "Reopen last workspace" or "Welcome", **Then** the hint reads "Opens your last workspace" or "Shows recent workspaces".
5. **Given** "Restore sessions", **When** it renders, **Then** its hint reads "Reopened sessions are paused until you resume them" and the switch toggles On and Off.
6. **Given** FILES, **When** the user picks Auto save "Off", "After delay" or "On focus change", **Then** the hint reads "Saved when you press Ctrl S", "Saved 1 s after you stop typing" or "Saved when the tab loses focus".
7. **Given** FILES, **When** it renders, **Then** "Hide ignored files" ("Entries matched by .gitignore are left out of Files, not dimmed"), "Use ignore files in search" ("Search and Go to File skip entries matched by .gitignore"; not in the design yet) and "Confirm before closing unsaved tabs" ("Shows the Save changes dialog") each have a switch.
8. **Given** a segmented control, **When** it renders, **Then** its options sit in one `border-strong` outline with a radius of 6, 24 high, at 12; the chosen option has the `selected` background and `foreground-bright` text, the others `muted`.
9. **Given** a switch, **When** it renders, **Then** it is 34×20 with a radius of 10 and a 16 `foreground-bright` knob, `success` with the knob right when on and `border-strong` with the knob left when off, with "On" or "Off" in `muted` at 12 before it.
10. **Given** the status bar, **When** General is active, **Then** it reads "Settings" on the left and "Saved to <file>" on the right, naming the file of the selected scope: `~/.config/coris/settings.json`, the workspace file, or `<folder>/.coris/settings.json`.

---

### User Story 2 - Defaults for new sessions (Priority: P1)

The developer sets which agent new sessions start with and whether they run in their own worktree.

**Why this priority**: `006-new-session` and the composer (`012-main-window-controls`) take their defaults from here.

**Independent Test**: Change each control in NEW SESSIONS; the hint follows and the value is written to the selected scope's file.

**Acceptance Scenarios**:

1. **Given** NEW SESSIONS, **When** it renders, **Then** "Default agent" ("Preselected in New session and in the composer") shows a dropdown chip 26 high with the agent's name and "▾"; pressing it opens a menu of the registry's agents, those not installed dimmed, and choosing one sets the default (Clarification 2026-12-13).
2. **Given** "Run in", **When** the user picks "New worktree" or "The folder itself", **Then** the hint reads "On its own branch and directory" or "Directly in your working tree".
3. **Given** "Worktree location" ("One directory per session") and "Branch prefix" ("Prefix for branches an agent creates"), **When** they render, **Then** each value sits in a field 190 wide and 26 high in the code font on `sunken` with a `border-strong` outline and a radius of 6, and the user can edit it.
4. **Given** "Remove worktree after merge" ("The branch is kept until you delete it"), **When** it renders, **Then** it has a switch.

---

### User Story 3 - Notifications, updates and privacy (Priority: P2)

The developer decides how Coris tells them an agent needs them, and what Coris sends over the network.

**Why this priority**: Useful once agents run in the background (M6) and once builds are released (M7).

**Independent Test**: The two sections render, their switch and channel control change and are written, and "Check now" shows its result.

**Acceptance Scenarios**:

1. *Replaced by User Story 5, scenario 1.* **Given** NOTIFICATIONS · USER ONLY, **When** it renders, **Then** "An agent needs approval" ("When the session is not on screen") and "An agent finishes or fails" ("When Coris is in the background") each show a dropdown chip ("System notification ▾" in the design), and "Play a sound" ("With either notification") has a switch.
2. **Given** UPDATES AND PRIVACY · USER ONLY, **When** it renders, **Then** "Update channel" shows "Coris <running version>" as its hint until "Check now" is pressed, then the result of the check (4 below), a Stable / Preview segmented control and a "Check now" chip. There is no "Install updates automatically" row (Clarification 2026-12-13).
3. **Given** UPDATES AND PRIVACY, **When** it renders, **Then** it has no "Send anonymous usage data" or "Send crash reports" row: Coris sends neither (Clarification 2026-12-13).
4. **Given** "Check now", **When** pressed, **Then** Coris asks GitHub Releases for the newest release of the chosen channel (Stable: releases only; Preview: pre-releases too). The hint then reads "Coris <version> is available" with a link that opens the release page in the browser, or "Up to date", or "Could not check: <reason>". Nothing is downloaded or installed, and Coris never checks unless the button is pressed.

---

### User Story 5 - System notifications per event (Priority: P2)

*`AgentFlow.dc.html` card 7. Built. Coris has no agent questions yet, so "Agent needs you" is a permission request. "Allow once", "Open" and a click work where the system reports them (Linux); macOS shows the notification only. Failures carry the session title, not the reason, which can hold the agent's output (FR-014).*

The developer works in another app while an agent runs; the operating system tells them when the agent needs them, finishes or fails, and lets them allow a request without switching back.

**Why this priority**: Agents run for minutes; without a notification the user polls the window.

**Independent Test**: Set "Agent needs you" to "When Coris is in the background", switch to another app, let the fake agent ask for permission: a system notification "<agent> needs your approval" appears with Allow once and Open; Allow once answers the request and Coris stays in the background.

**Acceptance Scenarios**:

1. **Given** NOTIFICATIONS · USER ONLY, **When** it renders, **Then** it lists "Agent needs you", "Agent finished a turn" and "Agent failed", each with a chip Always / When Coris is in the background / Never (default: in the background, "Agent failed" drawn as Always in the sample), and "Play a sound" with Off (default) / On. `074-pull-request-status` adds "Pull request needs you" with the same choices (`notifications.pull_request`).
2. **Given** an event whose setting allows it, **When** a session asks for permission, asks a question, finishes a turn or fails, **Then** a system notification shows the agent, what happened and the session's title with what it wants ("Add refund endpoint · wants to run cargo test -p api refund").
3. **Given** a notification, **When** the user clicks it, **Then** Coris comes to the front with that session selected.
4. **Given** a permission notification on a system that allows buttons, **When** the user presses "Allow once", **Then** the request is answered with the agent's allow-once option, exactly as the card's button would, without opening Coris; "Open" brings Coris to the session. No other option (Always allow, Deny) is offered from the notification. A plan's notification has no "Allow once" (`069-plan-review`, User Story 2).
5. **Given** Coris in the foreground, **When** an event happens, **Then** the in-app toasts (those of `013-dialogs`) stay as they are and the system notification follows the setting (only "Always" shows it).
6. **Given** "Play a sound" On, **When** a notification is shown, **Then** the system's notification sound plays with it.

---

### User Story 4 - The settings are saved and take effect (Priority: P2)

Part B. Each control reads its resolved value, writes changes to the selected scope at once, and the feature that owns the setting follows it.

**Why this priority**: Makes the page real; each effect lands with the milestone of its owner.

**Independent Test**: Choose "Welcome" under When Coris starts and restart Coris; the Welcome screen appears and `~/.config/coris/settings.json` holds the choice. Turn off "Hide ignored files" for one folder; ignored entries appear in Files for that folder only.

**Acceptance Scenarios**:

1. **Given** a control, **When** it changes, **Then** the setting is written at once to the layer of the selected scope and the status bar names the file written.
2. **Given** a section marked "user only", **When** the scope is Workspace or a folder, **Then** its settings are not written to that scope; they live only in the user layer.
3. **Given** "When Coris starts", **When** Coris starts, **Then** it reopens the last workspace or shows Welcome (`009-welcome`).
4. **Given** "Restore sessions" on, **When** a workspace reopens, **Then** its sessions come back paused until the user resumes them.
5. **Given** Auto save and "Confirm before closing unsaved tabs", **When** the editor (M2) saves or closes a tab, **Then** it follows them; the question is the unsaved changes dialog of `013-dialogs`.
6. **Given** "Hide ignored files" and "Use ignore files in search", **When** Files, and Search and Go to File, list entries, **Then** entries matched by `.gitignore` are left out or shown as each is set (`001` FR-006, `010-search`).
7. **Given** the NEW SESSIONS values, **When** New session opens (`006-new-session`), **Then** they are its defaults: agent, worktree or folder, the worktree under "Worktree location", and the branch named with "Branch prefix".
8. **Given** "Remove worktree after merge" on, **When** Coris reads the branches again (a fetch, a refresh or the start) and a session's branch is merged into the session's base, **Then** its worktree is removed if it has no uncommitted changes and the session is not running; the branch is kept, and a notice names the agent, the folder, the branch and the base ("Removed the worktree of Claude Code in shop: agent/fix was merged into main"). A worktree with changes, or a running session, is left alone.
9. *Replaced by User Story 5 (Clarifications 2026-12-14).* **Given** the notification settings, **When** a session that is not on screen needs approval, or one finishes or fails while Coris is in the background, **Then** Coris sends a system notification naming the agent and the folder of the session and what happened ("Claude Code in shop needs approval"), never the session title, which can be the first prompt, with the system's default sound if "Play a sound" is on. A notification never includes prompts, code or tool output (constitution IV).

### Edge Cases

- A worktree location that does not exist or cannot be written: the value is kept, and creating a worktree reports the problem when a session starts (`006-new-session`).
- A merged session whose worktree has uncommitted changes, or that is running: nothing is removed; the check runs again at the next read.
- An empty branch prefix: branches are named without a prefix.
- A settings file with a syntax error: the page shows the error, naming the file and the line, above the columns while the scope of that file is selected (User always shows the user file's error), and writing to that file fails with the error without overwriting it (as `007-settings`).
- The default agent is not installed: the chip still names it, and New session handles it as `006-new-session` says.
- A workspace or folder layer that sets a "user only" setting by hand: it is ignored, and the user layer's value applies.

## Requirements *(mandatory)*

### Functional Requirements

**Part A, the page**

- **FR-001**: General MUST open from the Settings navigation and show the sections and rows of `SettingsGeneral.dc.html` in two columns.
- **FR-002**: Segmented controls MUST allow one choice and update their hint; switches MUST toggle and update their On / Off label.
- **FR-003**: "Worktree location" and "Branch prefix" MUST be editable text in the code font.
- **FR-004**: The "Default agent" chip opens a menu of the registry's agents; the notification chips render and open nothing (only "System notification" exists).
- **FR-005**: Colors, sizes and fonts MUST come from `crates/coris_ui/src/theme.rs`; values from the settings layers (`coris_settings`), not sample data.

**Part B, the effects** (depends on `coris_settings`, `coris_workspace` and `coris_project`, M1; the editor, M2; `coris_agent`, M6; packaging, M7)

- **FR-006**: Changes MUST be saved at once to the selected scope's layer; settings of sections marked "user only" MUST be read and written only in the user layer.
- **FR-007**: Each setting MUST take effect in the feature that owns it, as User Story 4 lists, without restarting Coris, except "When Coris starts", which by its meaning acts at the next start.
- **FR-008**: Coris MUST NOT send usage data or crash reports; the page has no rows for them (Clarification 2026-12-13, constitution IV).
- **FR-009**: Nothing from a folder MUST run because of a setting on this page (constitution III).
- **FR-010**: Coris MUST contact the network for updates only when "Check now" is pressed, and MUST send nothing but the request for the release list. Replaced by `045-auto-update` FR-002.
- **FR-011**: System notifications MUST go through one dependency, `notify-rust`, pinned in `[workspace.dependencies]` and used only in `coris_ui`; when the system refuses a notification, Coris carries on without it.
- **FR-012**: (card 7) Each event MUST be decided by its own setting, Always / When Coris is in the background / Never, kept in the user layer only.
- **FR-013**: A notification's "Allow once" MUST answer only the request it was shown for and only if that request is still pending; a request already decided or cancelled MUST NOT be answered again.
- **FR-014**: Notifications MUST NOT carry file contents or command output beyond the one-line description of the request.

### Key Entities

- **General settings**: startup choice, restore sessions, auto save mode, hide ignored files, confirm unsaved tabs, sound, default agent, run in, worktree location, branch prefix, remove worktree after merge, update channel.
- **Notification channel**: shown on the two notification rows; only "System notification" exists, so it is not a setting.
- **User-only setting**: a setting that exists only in the user layer.

## Waiting for design

| Element | Where | Spec once drawn |
|---|---|---|
| Notification choice menu (only "System notification" is shown) | NOTIFICATIONS | this spec |

## Out of scope

The other Settings pages (`007-settings`, `015-settings-permissions`, `016-settings-appearance`, `017-settings-keymap`); the system notification's own look; the update download and install itself (packaging, M7); the unsaved changes dialog (`013-dialogs`).

## Deviations from the design

| Where | Design | Built | Why |
|---|---|---|---|
| Default agent | the menu is not drawn | a dropdown of the registry's agents | the default could not be changed otherwise (Clarification 2026-12-13) |
| Scope row | the Workspace chip is always live | disabled, with the tooltip "Save the workspace to keep workspace settings", while the workspace has no file | a value set there could not be saved (plan research R4) |
| Notification rows | "Play a sound" is an Off ▾ chip | a switch, as before | the same choice with the page's existing control |
| System notification | "Allow once" and "Open" everywhere | only on Linux | macOS reports no buttons through `notify-rust` (Clarifications 2026-12-14) |
| UPDATES AND PRIVACY | "Install updates automatically" switch | not built; "Check now" only links to the release | no update mechanism; the app is not notarized (Clarification 2026-12-13) |
| STARTUP | "Reopen last workspace" selected at first | "Welcome" is the default | Coris starts on the welcome screen unless the user picks otherwise (`009-welcome` Clarifications 2026-12-14) |
| UPDATES AND PRIVACY | "Send anonymous usage data" and "Send crash reports" switches | not built | Coris sends neither; there is no service to receive them (Clarification 2026-12-13) |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: At 1440×900 rows are 44 high, switches 34×20, segmented options 24 and fields 190×26, matching `SettingsGeneral.dc.html` within 1 px.
- **SC-003**: Window tests show each segmented control and switch updating its hint or label and writing its key.
- **SC-004** (Part B): A changed setting is in its file within 1 second, and the status bar names that file.
- **SC-005** (Part B): Coris sends nothing about its use or its crashes.

## Assumptions

- The design's initial values are the defaults: Welcome (changed from Reopen last workspace by `009-welcome`), Restore sessions on, Auto save Off, Hide ignored files off (on in the design; changed 2026-12-24 to dim them as VS Code does), Use ignore files in search on, Confirm unsaved tabs on, notifications when Coris is in the background for each event, sound off, New worktree, `~/.coris/worktrees`, `agent/`, Remove worktree after merge on, Stable.
- "Claude Code" as default agent, the folder names, "Coris 0.1.0 · checked 2 hours ago" and the paths in the design are sample data.
- Ctrl S in the Auto save hint is shown for Linux; on macOS it is ⌘ S, as `017-settings-keymap` says.
