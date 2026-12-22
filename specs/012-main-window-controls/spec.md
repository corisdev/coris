# Feature Specification: Main window controls not covered by other specs

**Feature Branch**: `feat/012-main-window-controls`

**Created**: 2026-12-11 · **Updated**: 2026-12-18 (brought up to date with the code and design `7c0beff`; only what is still unbuilt is left in scope); 2026-12-22 (the Terminal tab no longer opens the CLI by itself, user feedback)

**Status**: Implemented (open: the real Claude Code and Codex walkthrough, T030; the visual comparison with the design, T032)

## Clarifications

### Session 2026-12-22

- Q: Should selecting the Terminal tab of a chat session open its agent's CLI? → A: No (user feedback): selecting the tab shows a plain terminal of the session, never the CLI by itself; the CLI opens only from the bar's "Open <agent> CLI" button, or the locked composer's "Show Terminal" (US1 sc. 1, 4a, 5; FR-001, FR-002).
- Q: Which terminal does the Terminal tab show when another session's terminal is open? → A: The selected session's own (user feedback): the one shown last, or a new shell in the session's folder or worktree when it has none. The other terminals stay in the bar and keep running (US1 sc. 1, FR-002).

### Session 2026-12-18

- Q: May the chat and the CLI work on the same conversation at once? → A: No, one at a time: while the CLI runs, the chat's composer is locked ("Continuing in Terminal"); when the CLI exits, the chat loads the new turns (US1 sc. 3, FR-005).
- Q: What does picking another agent in a started session do? → A: It starts a new session with that agent in the same folder and moves the draft to it; the old session stays (US4 sc. 4, FR-011). Made precise in plan R8: a New session draft opens with the text, and sending it starts the session, since starting with a task sends that task.

**Input**: User description: "012". Resume this spec. Written on 2026-12-11 (design `c6021cd`) for every control of the main window no other spec covered; since then `019-lsp`, `027-agent-sessions`, `037-workspace-polish`, `048-chat-context` and `052-mcp-in-session` built most of it. This update records where each part went and keeps four things nobody owns yet: the Terminal tab that shows a chat session as its agent's raw CLI, the bar on lines the agent added, the git status letter on a file tab, and picking another agent in the composer of a session.

**Design reference**: `corisdev/coris-design` @ `7c0beff`

**Screens**: `screens/Main.dc.html` (Terminal tab bar with "Same session as Chat, shown as the raw CLI"; file tab with its status letter and the path bar legend "Green bar: lines the agent added"; the composer's "Choose agent" menu); the same parts in `screens/Timeline.dc.html`, `screens/Tasks.dc.html` and `screens/Split.dc.html`.

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Built elsewhere

The stories of the first version, and where they were built. They are not part of this feature any more.

| First version | Now | Built by |
|---|---|---|
| US1 permission card: Allow once, Always allow (adds a command rule), Deny, result rows, sidebar "Approve" chip and "N needs you" | Built | `027-agent-sessions` (card, outcomes), `015-settings-permissions` (rules), `027` US9 (counters) |
| US1 Undo of a denied request | Dropped | Part A only; an agent cannot take a decision back (first version, Out of scope) |
| US1 permission from another session (dialog, system notification) | Built | `013-dialogs`, `014-settings-general` |
| US1 Ctrl Enter / Ctrl Backspace to allow or deny a focused request | Not built | `017-settings-keymap` lists it as a deviation (no keys bound for these); it stays there, not here |
| US2 model selector, permission mode chip and menu, Commands button, attach button and file chips | Built | `027-agent-sessions`, `048-chat-context`, `052-mcp-in-session` |
| US2 agent menu in the composer of a session | **Left: User Story 4 below** | — |
| US3 language server switch in the status bar, Problems "Turn on for <folder>", error tint and counts | Built | `019-lsp`, `053-lsp-install-prompt` |
| US3 "LSP on / LSP off" chip on the Files folder rows | Removed | User feedback, `037-workspace-polish` |
| US4 Problems panel and "Send to agent" | Built | `019-lsp` |
| US5 workspace chip and counters in the title bar | Removed by the design | `de6c5d2`, `dae88b2` (`003-main-shell` FR-009) |
| US5 "Add Folder to Workspace…" | Built | `001-app-shell`, `037-workspace-polish` |
| US5 "Add Agent…" opening Settings › Agents | Built | `027-agent-sessions` (New session) |
| US6 Terminal tab with real terminals, `+` for a shell | Built | `020-terminal` |
| US6 the agent's CLI bound to the chat session ("Same session as Chat") | Built | `012` (this spec) |
| US7 file tab as an editor, path bar with the symbol at the cursor, error line | Built | `018-editor`, `019-lsp` |
| US7 bar on lines the agent added, path bar legend | Built | `012` (this spec) |
| US7 git status letter on the file tab | Built | `012` (this spec) |

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See a chat session as its agent's raw CLI (Priority: P1)

The developer presses "Open <agent> CLI" on the Terminal tab of a chat session and gets the agent's own CLI on the same conversation, to use something the chat does not offer, then goes back to the chat.

**Why this priority**: The terminal is the fallback when an ACP adapter lacks a feature or breaks (`docs/ARCHITECTURE.md`); the design's Terminal tab promises exactly this, and today it opens an unrelated shell.

**Independent Test**: Start a Claude Code chat session, send one message, select the Terminal tab and press "Open Claude Code CLI": `claude` opens on that conversation with the message visible; quit it and select Chat: the session continues.

**Acceptance Scenarios**:

1. **Given** a chat session whose agent has a CLI that can resume its sessions (Claude Code, Codex), **When** the user selects the Terminal tab, **Then** it shows the session's terminal that was shown last, or a new shell in the session's directory when it has none, with every other terminal still in the bar, and the bar offers "Open <agent> CLI"; **When** the user presses it, **Then** the agent's CLI starts in the session's directory (its worktree when it has one), resumes the same conversation, and shows as the first chip, outlined in `primary` while active.
2. **Given** that terminal bar, **When** it renders, **Then** "Same session as Chat, shown as the raw CLI" shows on the right in `muted`.
3. **Given** the CLI is open on the session, **When** the user returns to Chat, **Then** only one of them works on the conversation at a time: while the CLI runs, the chat shows the conversation as it was and its composer is locked with "Continuing in Terminal" and a button that selects the Terminal tab; the agent's chat connection stays closed until the CLI exits.
4. **Given** the CLI exits, **When** the user selects Chat, **Then** the chat shows the turns made in the CLI and the next message continues from them.
4a. **Given** the CLI exited while the Terminal tab is still shown, **When** the tab renders, **Then** no CLI starts by itself; the bar offers "Open <agent> CLI".
5. **Given** a session whose agent has no CLI, or whose CLI cannot resume a session, **When** the user presses "Open <agent> CLI", **Then** a plain shell opens in the session's directory as today (`020-terminal`), and the right of the bar says the agent's CLI cannot open this session.
6. **Given** the bar, **When** the user presses `+`, **Then** a shell opens in the session's directory as a new chip after the CLI.
7. **Given** a terminal session (RUN AS Terminal, `027` User Story 6), **When** its Terminal tab renders, **Then** nothing changes: the CLI is the session itself and the legend is not shown.

---

### User Story 2 - See which lines the agent added (Priority: P2)

The developer opens a file the agent changed in this session and sees the lines it added marked, to know what to read first.

**Why this priority**: Shortens review of the agent's work; the diff and the timeline (`034-timeline`) already give the same information in other places.

**Independent Test**: Let the agent add a function to a file, open the file: each line of the function has the bar and the path bar shows the legend; type on one of them: that line loses its bar.

**Acceptance Scenarios**:

1. **Given** lines the selected session's agent added to the open file, **When** the editor renders, **Then** each has a 3 px `success` bar on its left edge.
2. **Given** such a file, **When** the path bar renders, **Then** "Green bar: lines the agent added" shows on its right in `muted`; it is not shown when the file has no such line.
3. **Given** a marked line, **When** the user edits it or the agent rewrites it in a later edit that the session records, **Then** the bar follows the line's current state: a line the user changed loses it; a line the agent rewrote keeps it.
4. **Given** lines above a marked line are added or removed, **When** the editor renders, **Then** the bar stays on the same text.
5. **Given** an edit the user rejected in review (`030-agent-review`), **When** the editor renders, **Then** its lines carry no bar.
6. **Given** the agent's lines, **When** Coris decides which lines to mark, **Then** it uses only the session's own record of its edits, never git authorship or commit metadata (decided 2026-12-13: Coris does not attribute commits to agents).

---

### User Story 3 - The file tab shows the file's git status (Priority: P2)

The developer sees on each file tab whether the file is changed in git.

**Why this priority**: Small, and asked for twice in other specs' deviations; makes changed files stand out among open tabs.

**Independent Test**: Open a tracked file, edit and save it: its tab shows `M` in `warning`; commit it: the letter goes away.

**Acceptance Scenarios**:

1. **Given** an open file that is changed in git, **When** its tab renders, **Then** the tab shows the file's status letter after its name in that status's color, the same letter and color as the Changes tab (for example `M` in `warning`).
2. **Given** an unchanged file, or a file outside any repository, **When** its tab renders, **Then** it shows no letter.
3. **Given** the file's git status changes (save, stage, commit, discard, switch branch, a change made outside Coris), **When** the Changes tab updates, **Then** the tab's letter updates with it.
4. **Given** a tab with unsaved edits, **When** it renders, **Then** the unsaved mark and the letter both show; the letter describes the file on disk.

---

### User Story 4 - Pick the agent in the composer (Priority: P3)

The developer opens the agent selector under the message field of a session and picks another agent.

**Why this priority**: The design draws it, but New session already chooses the agent; this only matters for changing agent mid-way.

**Independent Test**: In a Claude Code session with a draft, open the agent selector, pick Codex: a New session draft with Codex holds the text and the Claude Code session is unchanged.

**Acceptance Scenarios**:

1. **Given** the composer of a session, **When** the user presses the agent selector ("Choose agent"), **Then** a menu 260 wide opens above it on `panel` with an AGENT heading and one 32-high row per agent of the registry: a `success` check on the session's agent, the name in `foreground-bright`, and what it can run ("chat + terminal", "chat", "terminal") in `muted`.
2. **Given** an agent that is not installed, **When** the menu renders, **Then** its row is in `muted`, says "Not installed", and cannot be picked.
3. **Given** the menu, **When** the user presses "Add Agent…" below a `border` divider, **Then** Settings opens at the Agents section.
4. **Given** a session that has already started, **When** the user picks another agent, **Then** a new session draft opens with that agent in the same folder (its worktree choice as the default of Settings › General), the composer's draft text and attachments move to it, and the old session stays as it was in the sidebar; sending the draft starts the new session.
5. **Given** the menu is open, **When** the user presses Esc or clicks outside it, **Then** it closes and nothing changes.

### Edge Cases

- The CLI crashes, or the user closes its chip: this counts as the CLI exiting; the chat unlocks and loads the turns the CLI made.
- A chat turn is still running when the user presses "Open <agent> CLI": the CLI does not start until the turn ends or the user stops it; the bar says so.

- The session's worktree was removed: the Terminal tab says the directory is gone and offers no CLI; Chat behaves as `027` already defines.
- The CLI was found when Coris started and removed since: starting it fails in the terminal with the shell's message; the chip stays so the user can read it.
- The agent's conversation was never saved by the agent (no message sent yet): "Open <agent> CLI" starts the CLI with a new conversation in the session's directory and says so on the right of the bar instead of the "Same session" legend.
- A file the agent created entirely: every line has the bar, and the tab shows `U` or `A`.
- A file edited by two sessions: only the selected session's lines are marked; selecting the other session marks its lines.
- A file reloaded from disk after a change made outside Coris: bars stay only on lines whose text still matches what the agent wrote.
- A file open in two groups of a split (`011-split-view`): both show the same bars and letter.
- A conflicted file: the tab shows `!` in its conflict color.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: "Open <agent> CLI" on the Terminal tab of a chat session MUST start the agent's CLI on the same conversation in the session's directory when the agent's registry entry says how to resume a session; otherwise it MUST open a plain shell and say why.
- **FR-002**: Starting a session, selecting it, selecting its Terminal tab or restoring a workspace MUST NOT start its CLI; only "Open <agent> CLI" does.
- **FR-003**: Coris MUST pass no credential to the CLI and MUST NOT read or store any credential the CLI uses (constitution IV); the CLI runs with the user's environment as in `020-terminal`.
- **FR-004**: After the CLI has worked on the conversation, the chat MUST show those turns before its next message is sent, and MUST NOT lose any turn made in either place.
- **FR-005**: While a session's CLI runs, the chat MUST NOT send to the agent; it MUST lock its composer and reconnect only after the CLI exits, so that no turn of one overwrites a turn of the other.
- **FR-006**: The editor MUST mark with a bar exactly the lines of the open file that the selected session's agent added or rewrote, as recorded by that session, and whose text has not changed since; edits rejected in review MUST NOT be marked.
- **FR-007**: The path bar legend MUST show only when the open file has at least one marked line.
- **FR-008**: Marks MUST NOT be derived from git blame, authors, trailers or branch names.
- **FR-009**: A file tab MUST show the git status letter and color of its file as the Changes tab shows them, and MUST update whenever the Changes tab updates.
- **FR-010**: The composer's agent selector MUST list the agent registry with each agent's installed state, found without running the agent, and MUST NOT let a missing agent be picked.
- **FR-011**: Picking another agent in a started session MUST open a new session draft with that agent in the same folder and move the draft and attachments to it, leaving the old session unchanged; nothing MUST be sent to either agent until the user sends the draft.
- **FR-012**: Colors, sizes and labels MUST come from `crates/coris_ui/src/theme.rs` and match the design screens listed above.

### Key Entities

- **Session terminal**: the terminal bound to a chat session: the agent's CLI on that conversation, its directory, whether it is running, and any shells the user added after it.
- **Agent-added lines**: per session and per file, the lines the agent's recorded edits produced and still present unchanged in the file.
- **File tab status**: the git status of the file a tab shows, as known to the Changes tab.

## Deviations from the design

| Where | Design | Built | Why |
|---|---|---|---|
| Composer agent menu, moving a draft | The draft moves to the new session | Text, skills and attachments move; a mention moves as its "@label" text | The New session draft has no mentions; carrying them would need mentions in the draft first. |
| Terminal tab while the chat's turn runs | — | "Waiting for the chat's turn to end"; the user then presses "Open <agent> CLI" | The CLI is not started by itself when the turn ends. |
| Terminal tab of a chat session | Selecting the tab shows the session as its agent's raw CLI | The tab shows the session's own terminal, a plain shell; "Open <agent> CLI" on its bar opens the CLI | User feedback (2026-12-22): selecting Terminal must not switch to the agent's CLI. |
| Codex resume | `codex resume <id>` | Built in, not yet checked against a real Codex | T030 is still open; if it does not open the ACP session, Codex's `resume` is removed. |

## Out of scope

- The Dictate button and voice input.
- The Brand screen (`Brand.dc.html`): not a screen of the application (first version, Out of scope).
- Undo of a permission decision.
- Attributing commits or blame lines to agents.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: With every agent that keeps a `resume` command after the walk-through (Claude Code; Codex if its session id is confirmed, otherwise recorded as a deviation), pressing "Open <agent> CLI" on the Terminal tab of a chat session shows the same conversation in the agent's CLI in under 3 seconds, and after quitting it the chat shows every turn made there, in 100% of the walk-through runs.
- **SC-003**: In tests over recorded edits, the marked lines equal the lines the agent added and the user did not change afterwards, with no line missing and none extra.
- **SC-004**: A file tab's status letter matches the Changes tab within 1 second of every change the Changes tab shows.
- **SC-005**: At 1440×900 the terminal bar (30 high), the path bar legend, the bar (3 px), the tab letter and the agent menu (260 wide, rows 32) match `Main.dc.html` within 1 px.
- **SC-006**: Window tests cover the agent menu (open, missing agent, Esc), the tab letter, and the bar following edits above and on a marked line.

## Assumptions

- "Selected session" for the bar is the session selected in the sessions sidebar; with none selected, no line is marked.
- Claude Code and Codex CLIs can open a conversation started through their ACP adapters by its id; other agents declare in their registry entry whether and how they can (the registry already has a CLI command per agent, `027` User Story 6).
- The CLI chip is named after the program in the foreground, as `020-terminal` already does.
- The status letters and colors are the ones `coris_git` already gives the Changes tab; no new letter is introduced.
- The bar uses the edits the session already records for review and the timeline (`030-agent-review`, `034-timeline`); no new recording is needed.
