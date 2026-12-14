# Feature Specification: Main window controls not covered by other specs

**Feature Branch**: `feat/012-main-window-controls`

**Created**: 2026-12-11

**Status**: Draft

**Input**: The parts of the design that no other spec covers: composer controls (agent menu, model, attach, commands, dictate, permission mode, attached file chip), the permission card in the chat, the language server switches outside Settings and the Problems panel, the title bar's workspace chip and session counters, the "+ Add" and "+ Add folder to workspace" entries, and the Terminal and file tabs with real data. It also lists the menus and forms the design names but does not draw, and the Brand screen. Depends on `003-main-shell`; relates to `006-new-session` (agents), `007-settings` (language server switches, agents) and `011-split-view` (chat in a pane).

**Design reference**: `corisdev/coris-design` @ `c6021cd`

**Screens**: `screens/Main.dc.html`; `screens/Split.dc.html` (the same permission card and composer in a pane); `screens/Dialogs.dc.html` (permission from another session, language server warning); `screens/SettingsPermissions.dc.html` (modes, command rules, trusted folders); `screens/SettingsGeneral.dc.html` (notifications); `screens/SettingsKeymap.dc.html` (approve and deny keys); `screens/Brand.dc.html` (listed only to record that it is out of scope)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Two parts

- **Part A, interface with sample data**: User Stories 1 to 5 as far as the design's `this.state` and `setState` calls go: the agent menu opens and picks an agent (`agentMenu`, `agent`), the permission card moves between pending, allowed and denied with Undo (`perm`), and the language server switch changes the chip, the status bar, the Problems panel and the editor's error line (`lsp`). Placeholder content comes from `crates/coris_ui/src/sample.rs`.
- **Part B, real data**: the same controls fed by the core crates: sessions, agents and permission decisions from `coris_agent` (M6 in `docs/ARCHITECTURE.md`); language server state and diagnostics from `coris_lsp` (M2) and its switch from `coris_settings` (M1); folders and the workspace from `coris_workspace` (M1); the Terminal tab from `coris_terminal` (M3); the file tab from the editor (M2). User Stories 6 and 7 are Part B only.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Approve or deny what the agent asks to run (Priority: P1)

A developer reads a pending request in the chat, sees the exact command, and allows it once, allows it from now on, or denies it.

**Why this priority**: Coris never approves a tool call on the user's behalf (constitution III); this card is where the user decides.

**Independent Test**: With the sample data, press each of the three buttons and Undo; the card and the messages after it change as in `Main.dc.html`.

**Acceptance Scenarios**:

1. **Given** a pending request, **When** the chat renders, **Then** a card with `approval-border`, `approval-background`, a radius of 8 and a padding of 14 shows "<agent> wants to run a command", the command in the code font at 13 on `sunken`, and the buttons "Allow once" (`agent` fill), "Always allow <command prefix>" and "Deny".
2. **Given** the card, **When** the user presses Allow once or Always allow, **Then** the card is replaced by a 32-high result row with a `success` check, "Run", the command in `muted` and its outcome on the right, followed by the agent's next message.
3. **Given** the card, **When** the user presses Deny, **Then** it is replaced by a row with a `danger` cross, "Denied", the command and an Undo button, followed by the agent's reply.
4. **Given** a denied request in Part A, **When** the user presses Undo, **Then** the card returns to pending.
5. **Given** the sessions sidebar and the title bar, **When** a request is pending, **Then** the session row shows the "Approve" chip and the Sessions header's "N needs you" pill includes it (`027` User Story 9; the title bar until `dae88b2`); when it is decided, both update.
6. **Given** Always allow, **When** the user presses it, **Then** an Allow command rule for the command's prefix (`<prefix> *`) is added to Settings › Permissions › Command rules (`015-settings-permissions`), scoped to the session's folder as the design's rules show ("cargo test *" · api), where the user can see and remove it.
7. **Given** a pending request that has focus, **When** the user presses Ctrl Enter or Ctrl Backspace (default keymap, `017-settings-keymap`), **Then** the request is allowed once or denied.

---

### User Story 2 - Choose the agent and see the composer's controls (Priority: P1)

The developer opens the agent menu under the message field, picks another agent, and sees the model, the permission mode and the attached file in the composer.

**Why this priority**: The composer is used for every message; the agent menu is the only designed control beyond typing and sending.

**Independent Test**: With the sample data, open the agent menu, pick Codex; the selector, the placeholder and the model change; pick Claude Code again.

**Acceptance Scenarios**:

1. **Given** the composer, **When** the user presses the agent selector ("Choose agent"), **Then** a menu 260 wide opens above it on `panel` with an AGENT heading and one 32-high row per agent: a `success` check on the current one, the name in `foreground-bright`, and "chat + terminal" in `muted`.
2. **Given** an agent that is not installed, **When** the menu renders, **Then** its row is in `muted`, says "Not installed", and cannot be picked.
3. **Given** the menu, **When** the user picks an agent, **Then** the menu closes, the selector shows that agent, the placeholder reads "Ask <agent>", and the model selector shows that agent's model (and effort, when the agent has one).
4. **Given** the menu, **When** the user presses "+ Add agent" (below a `border` divider), **Then** Settings opens at the Agents section (`007-settings`).
5. **Given** the composer, **When** a file is attached, **Then** a chip with the file name and a `×` shows above the field; pressing `×` removes it.
6. **Given** the attach button ("Attach a file"), **When** the user presses it, **Then** the system file dialog opens and the chosen file is added as a chip.
7. **Given** the permission mode control, **When** it renders, **Then** it shows a circled initial and the session's mode, one of the modes of Settings › Permissions (`015-settings-permissions`): Ask ("Every edit and every command asks first."), Accept edits ("File edits in the workspace go through; commands still ask."), Auto ("The agent decides. Deny rules and untrusted folders still apply."); a new session starts in the default mode set there. The menu that changes it for one session is not drawn (see Waiting for design).
8. **Given** a session that has already started, **When** the user picks another agent in the menu, **Then** [NEEDS CLARIFICATION: does picking another agent switch the running session to it, start a new session with the same context, or apply only to sessions that have not started?]

---

### User Story 3 - Turn language servers on and off where the problem is (Priority: P1)

The developer sees whether a folder's language servers are on from the Files tab and the status bar, and switches them from there or from the Problems panel, without opening Settings.

**Why this priority**: Language servers are off by default (constitution III); the user meets that state in the editor, not in Settings.

**Independent Test**: With the sample data, press the status bar switch; the Files chip, the status bar label, the Problems panel and the editor's error line all follow.

**Acceptance Scenarios**:

1. **Given** the Files tab, **When** a folder row renders, **Then** it ends with a chip with a 6 px dot (`success` on, `subtle` off) and "LSP on" or "LSP off".
2. **Given** the status bar, **When** it renders, **Then** it shows a 7 px dot and "<server> on for <folder>" or "Language servers off for <folder>" for the folder of the active file or session.
3. **Given** the Files chip or the status bar entry, **When** the user presses it, **Then** that folder's language servers switch on or off, and every place listed here updates; turning them on for a folder that is not trusted first shows the warning dialog of `007-settings`, User Story 2, scenario 7.
4. **Given** language servers off, **When** the Problems panel renders, **Then** it reads "Language servers are off for <folder>, so there are no diagnostics." with a "Turn on for <folder>" button, which switches them on.
5. **Given** language servers off, **When** the editor and the status bar render, **Then** the error line has no tint and the error and warning counts read 0.
6. **Given** a switch from any of these places, **When** it changes, **Then** the result is the same as switching the folder in Settings (`007-settings`, User Story 2), written to the same layer.

---

### User Story 4 - Act on problems (Priority: P2)

The developer reads the diagnostics of the open file and hands one to the agent.

**Why this priority**: Closes the loop between the language server and the agent, but reading problems works without it.

**Independent Test**: With the sample data and language servers on, press "Send to agent" on the error; the Chat tab opens.

**Acceptance Scenarios**:

1. **Given** the file tab with language servers on, **When** the Problems panel renders below the editor (on `panel`, `border` above, heading 24 high), **Then** the heading reads "PROBLEMS · N" and each row shows a `danger` dot for an error or a `warning` triangle for a warning, the message, and "<file> <line>:<col> · <server>" in `muted`.
2. **Given** an error row, **When** the user presses "Send to agent", **Then** the center switches to the Chat tab and the diagnostic is added to the composer of the current session as context.
3. **Given** the status bar, **When** diagnostics exist, **Then** it shows the error count after a `danger` dot and the warning count after a `warning` triangle.

---

### User Story 5 - Read the window's header and add what is missing (Priority: P2)

The developer sees the workspace's name and size, how many agents run and how many wait, and adds an agent or a folder from where they look for it.

**Why this priority**: Orientation and shortcuts; every action here is also reachable elsewhere.

**Independent Test**: With the sample data, the title bar chips read as in the design; "+ Add" opens Settings at Agents; "+ Add folder to workspace" opens a folder dialog.

**Acceptance Scenarios**:

1. ~~**Given** the title bar, **When** it renders, **Then** the workspace chip (26 high) shows the workspace name in `foreground-bright` and "workspace · N folders ▾" in `muted`.~~ Removed by design `de6c5d2`: the workspace name is in the command center (`008-command-palette`, User Story 4) and the workspace actions in the File menu (`035-menu-bar`).
2. ~~**Given** sessions running and waiting, **When** the title bar renders, **Then** it shows "N agents running" with an `agent` dot and "N needs approval" with `approval-border` and `agent` text.~~ Moved by design `dae88b2` to the Sessions header ("● N" and "N needs you"), `027-agent-sessions` User Story 9.
3. **Given** the AGENTS block at the bottom of the sessions sidebar, **When** the user presses "+ Add", **Then** Settings opens at the Agents section.
4. **Given** the Files tab, **When** the user presses "+ Add folder to workspace", **Then** the system folder dialog opens, and the chosen folder is added to the workspace as `001-app-shell` User Story 2 requires: it appears in the Files tab, the sessions sidebar and the Changes tab.

---

### User Story 6 - The Terminal tab runs the session's CLI (Priority: P2)

Part B. The Terminal tab shows the same session as the chat, running the agent's own CLI, plus any shells the user opens.

**Why this priority**: The terminal is the fallback when an ACP adapter breaks (`docs/ARCHITECTURE.md`); M3 is defined by `claude` running inside the app.

**Independent Test**: Select the Terminal tab of a Claude Code session; the CLI resumes the same session in its worktree; open a second tab with `+`.

**Acceptance Scenarios**:

1. **Given** the Terminal tab, **When** it renders, **Then** a 30-high bar shows one chip per terminal (the agent's CLI first, with a `primary` outline when active; then shells), a `+`, and on the right "Same session as Chat, shown as the raw CLI" in `muted`.
2. **Given** a session, **When** its Terminal tab opens, **Then** the agent's CLI runs in the session's directory (its worktree when it has one) and resumes the same session.
3. **Given** `+`, **When** pressed, **Then** a new shell opens in the session's directory as a new chip.
4. **Given** the terminal, **When** it renders, **Then** text is in the code font at 13 with a line height of 21, and keyboard input goes to the terminal while it has focus.

---

### User Story 7 - The file tab is an editor that shows the agent's lines (Priority: P3)

Part B. The file tab edits the file and marks the lines the agent added.

**Why this priority**: The editor belongs to M2; this story only fixes what the design adds to it.

**Independent Test**: Open a file the agent changed; its added lines carry the bar; the path bar shows folder, directories, file and the symbol at the cursor.

**Acceptance Scenarios**:

1. **Given** the file tab, **When** it renders, **Then** a 28-high path bar shows "folder › dir › … › file › symbol" in `muted`, the file in `foreground-bright`, and on the right "Green bar: lines the agent added".
2. **Given** lines the current session's agent added, **When** the editor renders, **Then** each has a 3 px `success` bar on its left edge.
3. **Given** a line with an error and language servers on, **When** the editor renders, **Then** the line has `removed-background`.
4. **Given** the tab label, **When** the file is changed in git, **Then** it shows the status letter in its color (for example `M` in `warning`).

### Edge Cases

- A workspace with no sessions: both Sessions header counts are hidden.
- A folder whose language has no known server: its Files chip reads "LSP off" and the switch explains there is nothing to start.
- A permission request that arrives while the user types: the card appears in the conversation; focus stays in the composer.
- A permission request for a session not on screen: the session row's Approve chip and the Sessions header's "needs you" pill show it, and the "agent permission from another session" dialog of `Dialogs.dc.html` opens (agent-colored frame, the session and folder, the command, "Open session", Deny, Allow once as the default). When Coris is in the background, Settings › General "An agent needs approval" decides whether a system notification is sent (`014-settings-general`).
- An attached file that is deleted before sending: its chip says it is missing and the message sends without it.
- Long commands in the permission card wrap inside the code block rather than widening the card.

## Requirements *(mandatory)*

### Functional Requirements

**Part A, interface with sample data**

- **FR-001**: The agent menu MUST open and close from the agent selector, mark the current agent, refuse agents that are not installed, and update the selector, placeholder and model on pick.
- **FR-002**: The permission card MUST move between pending, allowed and denied as in User Story 1, with Undo from denied back to pending.
- **FR-003**: One language server state per folder MUST drive the Files chip, the status bar entry, the Problems panel, the editor's error tint and the diagnostic counts; each of the three switches MUST toggle it.
- **FR-004**: "Send to agent" MUST select the Chat tab (as `003-main-shell` already does) and, in Part A, add the diagnostic text to the composer.
- **FR-005**: "+ Add" and "+ Add agent" MUST open Settings at the Agents section once `007-settings` exists; until then they render without effect.
- **FR-006**: Colors, sizes and fonts MUST come from `crates/coris_ui/src/theme.rs`; sample content from `crates/coris_ui/src/sample.rs`.

**Part B, real data** (depends on `coris_agent`, M6; `coris_lsp`, M2; `coris_settings` and `coris_workspace`, M1; `coris_terminal`, M3; the editor, M2)

- **FR-007**: Permission requests MUST come from the session's agent and each decision MUST go back to that session only; Coris MUST NOT decide on the user's behalf (constitution III). A request is decided without asking only by the session's mode, the per-action settings and the command rules the user set (`015-settings-permissions`); Deny rules and untrusted folders always apply.
- **FR-008**: Once a decision has reached the agent it MUST NOT be presented as reversible; Undo is shown only in Part A (see Out of scope).
- **FR-009**: The agent menu MUST list the agent registry with each agent's installed state, found without running it.
- **FR-010**: The language server switches MUST write the folder setting through `coris_settings`, and `coris_lsp` MUST start or stop that folder's servers without restarting Coris.
- **FR-011**: Diagnostics, their counts and the error tint MUST come from `coris_lsp` for the open file's folder only.
- **FR-012**: The Sessions header counts (title bar until design `dae88b2`) MUST count the workspace's running sessions and pending permission requests.
- **FR-013**: The Terminal tab MUST run the session's agent CLI in the session's directory through `coris_terminal`; Coris passes no credential to it (constitution IV).
- **FR-014**: The editor MUST mark lines added by the current session's agent, as recorded by `coris_agent`, not guessed from git authorship.

### Key Entities

- **Permission request**: session, kind (command, edit, …), the exact command or change, state (pending, allowed once, always allowed, denied), and for "always" the rule it creates.
- **Composer state**: agent, model and effort, permission mode, attached files, draft text.
- **Folder language server state**: on or off, the running servers, diagnostics per file.
- **Terminal**: a PTY bound to a session (its CLI) or a plain shell, with its working directory.

## Waiting for design

The design names these controls but does not draw what they open. They render without effect in this feature and get a spec when the design adds them:

| Control | Where | Spec it would extend |
|---|---|---|
| Model selector menu | Composer | this spec |
| Commands button ("Commands") | Composer | this spec |
| Dictate button ("Dictate") | Composer | this spec |
| Permission mode menu (the modes are known, the menu is not drawn) | Composer | this spec |
| "More" and "More commit actions" menus | Git panel | `004-git-panel` |
| Commit context menu ("checkout, cherry-pick, revert, branch and tag" in `docs/ARCHITECTURE.md`) | Git Graph | `005-git-graph` |
| Agent Edit and "+ Add agent" forms | Settings | `007-settings` |
| "Install guide" target | Welcome | `009-welcome` |

## Out of scope

- The Brand screen (`Brand.dc.html`): it documents the mark, app icon, lockups and brand colors, not a screen of the application. The assets it describes are already in `assets/brand/` (`002-rebrand-coris`); building installers and app icons belongs to packaging (M7).
- Undo of a permission decision in Part B: the agent protocol has no way to take a decision back once sent.
- Everything in "Waiting for design".
- Voice input, slash commands and model switching behavior, beyond showing the current model.

## Deviations from the design

To be filled in during implementation.

| Where | Design | Built | Why |
|---|---|---|---|

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: At 1440×900 with the sample data, the agent menu (260 wide, rows 32), the permission card and result rows (32), the Problems heading (24), the terminal bar (30) and the path bar (28) match `Main.dc.html` within 1 px.
- **SC-003**: Window tests show the agent menu, the three permission outcomes with Undo, and the language server switch updating all five places with the sample data.
- **SC-004** (Part B): A permission decision reaches the agent within 1 second of the click, and no tool call runs without one unless a rule the user created allows it.
- **SC-005** (Part B): Switching language servers from the status bar starts or stops them within 2 seconds.

## Assumptions

- The status bar's language server entry follows the folder of the active file tab, or of the selected session when no file tab is active.
- "chat + terminal" in the agent menu says the agent can run either way; an agent with only one mode would say so.
- The Sessions header counts are hidden when they are 0; the design shows only non-zero values.
- Sample commands, agents, models, diagnostics and terminal output in the design are illustrative.
