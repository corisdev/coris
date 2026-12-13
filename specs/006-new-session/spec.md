# Feature Specification: New session dialog

**Feature Branch**: `feat/006-new-session`

**Created**: 2026-12-11

**Status**: Superseded by `027-agent-sessions`, which built the whole dialog with real data and answered its open questions (see `027` spec, Dependencies)

**Input**: The dialog that starts an agent session: agent, folder, chat or terminal, new worktree or in place, branch, task description. Depends on `003-main-shell`.

**Design reference**: `corisdev/coris-design` @ `c6021cd`

**Screens**: `screens/NewSession.dc.html`; `screens/SettingsGeneral.dc.html` (the "New sessions" defaults)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Two parts

- **Part A, interface with sample data**: User Stories 1 and 2. The dialog opens, every choice can be made, the summary line follows the choices, and Start session closes the dialog and adds a placeholder session to the sessions sidebar. Agents, their installed state, folders and branches come from `crates/coris_ui/src/sample.rs`.
- **Part B, real data**: User Story 3. Detecting installed agents and starting a chat session needs `coris_agent` (registry and ACP sessions, M6 in `docs/ARCHITECTURE.md`); a terminal session needs `coris_terminal` (M3); creating a worktree and listing base branches needs `coris_git` (M4) and `coris_agent` (worktrees, M6); the folder list comes from `coris_workspace` (M1).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Describe and start a session (Priority: P1)

A developer opens the dialog, picks an agent and a folder, describes the task and starts the session.

**Why this priority**: Starting a session is the entry point to everything the product does.

**Independent Test**: With the sample data, open the dialog from "+ New session", type a task, press Start session; the dialog closes and the new session appears under its folder in the sessions sidebar.

**Acceptance Scenarios**:

1. **Given** the main window, **When** the user presses "+ New session" in the sessions sidebar or runs "New session" (Ctrl N) from the command palette, **Then** a dialog 600 wide opens, centered over the window, on a dimmed backdrop, with a `panel` background, a `border-strong` outline and a radius of 12.
2. **Given** the dialog, **When** it renders, **Then** it shows a 48-high header with the title "New session" (15, weight 600, `foreground-bright`) and a close button, then the sections AGENT, FOLDER, RUN AS, WHERE IT WORKS and TASK, each with an upper-case 11 px label in `muted`.
3. **Given** the AGENT section, **When** it renders, **Then** each known agent is a card with its name and its state ("Found on this computer" or "Not installed"); the selected card has a `primary` outline and the others `border-strong`.
4. **Given** the FOLDER section, **When** it renders, **Then** each workspace folder is a chip 26 high, and the chosen folder has a `primary` outline.
5. **Given** the TASK field, **When** it renders, **Then** it is three lines high on `sunken` with the placeholder "Describe the task. Type @ to mention a file."
6. **Given** a filled dialog, **When** the user presses Start session (`agent` background), **Then** the dialog closes and the new session is selected in the sessions sidebar under its folder.
7. **Given** the dialog, **When** the user presses Cancel, the close button or Escape, **Then** the dialog closes and nothing is started.
8. **Given** an agent that is not installed, **When** the user selects it, **Then** it cannot be selected: its card is dimmed and names the missing command (answered in `027-agent-sessions`, User Story 2 scenario 3).
9. **Given** an empty task, **When** the user presses Start session, **Then** the session starts and waits for the first message from the composer (answered in `027-agent-sessions`, User Story 2 scenario 6).

---

### User Story 2 - Choose how and where the agent works (Priority: P1)

The developer chooses whether the agent runs as a native chat or as its own CLI in a terminal, and whether it works on its own worktree and branch or directly in the folder.

**Why this priority**: Isolation decides whether parallel agents overwrite each other's work; the mode decides which interface the user gets.

**Independent Test**: With the sample data, change each choice; the summary line and the branch row follow.

**Acceptance Scenarios**:

1. **Given** RUN AS, **When** it renders, **Then** it offers two cards: "Chat" ("Native chat over ACP, with approvals and diff review") and "Terminal" ("Its own CLI, in a terminal tab").
2. **Given** WHERE IT WORKS, **When** it renders, **Then** it offers "New git worktree" ("Its own branch and folder, so agents do not collide") and "In the folder itself" ("Edits your working copy directly").
3. **Given** "New git worktree" is selected, **When** the section renders, **Then** a row below the cards shows a Branch field in the code font, the word "from", and a base branch selector chip.
4. **Given** "In the folder itself" is selected, **When** the section renders, **Then** the branch row is hidden.
5. **Given** any choice, **When** it changes, **Then** the footer summary reads "<agent> in <folder>, as chat | in a terminal, on its own worktree | in your working copy" in `muted` at 12.
6. **Given** the dialog opens, **When** no choice has been made, **Then** the agent is the "Default agent" and WHERE IT WORKS follows "Run in" from Settings › General (`014-settings-general`); RUN AS starts on Chat, as in the design.

---

### User Story 3 - The session really starts (Priority: P2)

Part B. The agents listed are those Coris finds on the computer, and Start session creates the worktree if asked and starts the agent in the chosen mode.

**Why this priority**: Turns the dialog into the M6 entry point.

**Independent Test**: With Claude Code installed, start a chat session on a new worktree; the branch and worktree exist, and the chat receives the task as the first message.

**Acceptance Scenarios**:

1. **Given** the agent registry, **When** the dialog opens, **Then** it lists the built-in and user-added agents, each marked found or not installed by looking for its command, without starting it.
2. **Given** New git worktree and a branch name, **When** the session starts, **Then** a worktree is created on a new branch of that name from the chosen base branch, and the agent runs in it.
3. **Given** Chat, **When** the session starts, **Then** the agent's ACP adapter starts and receives the task as its first prompt.
4. **Given** Terminal, **When** the session starts, **Then** the agent's CLI runs in a new terminal tab in the chosen directory, with the task passed if the CLI accepts one.
5. **Given** a branch name that already exists or is not valid, **When** the user presses Start session, **Then** the dialog stays open and says why.
6. **Given** a worktree, **When** it is created, **Then** it is placed in its own directory under the "Worktree location" of Settings › General (one directory per session; the design shows `~/.coris/worktrees`)
7. **Given** a start that fails (agent exits, worktree cannot be created), **When** it fails, **Then** the user sees the reason and no half-made session is left in the sidebar.

### Edge Cases

- A folder that is not a git repository: New git worktree is unavailable and In the folder itself is selected.
- A workspace with one folder: the FOLDER section shows that folder alone, selected.
- No agents found at all: the dialog still opens and every card shows "Not installed"; what Start session does then follows the answer to User Story 1, scenario 8.
- Long folder names and branch names are cut with an ellipsis.

## Requirements *(mandatory)*

### Functional Requirements

**Part A, interface with sample data**

- **FR-001**: The dialog MUST open from "+ New session" and from the command palette's "New session", and close on Cancel, close and Escape.
- **FR-002**: The user MUST be able to choose one agent, one folder, one run mode and one isolation mode; each group allows exactly one selection.
- **FR-003**: The branch row MUST show only with New git worktree.
- **FR-004**: The summary line MUST reflect the current choices.
- **FR-005**: Start session MUST close the dialog and add the session to the sessions sidebar under its folder.
- **FR-006**: The dialog MUST take keyboard focus when it opens, keep focus inside while open, and return it on close.
- **FR-007**: Colors, sizes and fonts MUST come from `crates/coris_ui/src/theme.rs`; the backdrop's dimming is added there as a token. Sample content MUST come from `crates/coris_ui/src/sample.rs`.

**Part B, real data** (depends on `coris_agent`, M6; `coris_terminal`, M3; `coris_git`, M4; `coris_workspace`, M1)

- **FR-008**: Agents MUST come from the agent registry; detection MUST NOT run the agent.
- **FR-009**: Folders MUST come from the open workspace; base branches from the chosen folder's repository.
- **FR-010**: A worktree session MUST create its branch and worktree before the agent starts, and MUST NOT touch the folder's own working copy.
- **FR-011**: Starting a session MUST NOT approve any tool call on the user's behalf (constitution III).
- **FR-012**: Coris MUST NOT ask for or store any credential for the agent (constitution IV).

### Key Entities

- **Session request**: agent, folder, run mode (chat, terminal), isolation (worktree with branch and base, or in place), task text.
- **Agent entry**: name, installed state, as in the registry of `docs/ARCHITECTURE.md`.

## Out of scope

Mentioning files with `@` in the task (the placeholder names it; the completion list is not designed), choosing a model or permission mode in the dialog, templates of tasks, starting several sessions at once. Removing a worktree after its branch is merged is a setting of `014-settings-general`.

## Deviations from the design

To be filled in during implementation.

| Where | Design | Built | Why |
|---|---|---|---|

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: At 1440×900 the dialog is 600 wide with a 48-high header, matching `NewSession.dc.html` within 1 px.
- **SC-003**: Window tests show opening, every choice, the branch row toggling, the summary, Cancel and Start session with the sample data.
- **SC-004**: A user starts a session from the dialog in under 20 seconds.
- **SC-005** (Part B): Two worktree sessions on the same folder never write to each other's files.

## Assumptions

- The folder preselected is the folder of the session selected in the sidebar, or the first workspace folder when none is selected.
- The base branch defaults to the repository's default branch: in the design the folder is on an agent branch while the selector shows `main`.
- The branch field starts with a suggested name the user can edit, beginning with the "Branch prefix" of Settings › General (the design shows `agent/`); how the rest is suggested is left to the plan.
- Sample agent names, folder names, branch names and task text in the design are illustrative.
