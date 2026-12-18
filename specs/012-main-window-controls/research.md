# Research: Main window controls (012, update of 2026-12-18)

Facts below come from reading the code at `9973c1d` and the pinned Claude Code adapter
(`@agentclientprotocol/claude-agent-acp@0.117.1`).

## R1. Which CLI can open an ACP session, and how

**Decision**: Add an optional `resume` argument list to an agent's CLI command, with `{session}`
standing for the agent's session id. The built-in agents declare:

- Claude Code: `claude --resume {session}`.
- Codex: `codex resume {session}`, kept only if the walk-through confirms it (see below).

User agents may set `resume` under `[agents.<id>.cli]`. An agent without `resume` falls back to a
plain shell (FR-001). `coris_agent::AgentDefinition::resume_command(agent_session_id)` builds the
command and is unit tested.

**Rationale**: For Claude Code, the adapter's session id is the Claude Code session id:

- A new session gets `sessionId = randomUUID()`, passed to the SDK as `options.sessionId`.
- Load and resume pass `resume: params.sessionId`.

So `claude --resume <id>`, run in the session's directory, opens the same transcript.
`SessionInfo.agent_session_id` already holds that id and is saved with the session. For Codex,
`codex-acp` is not on this machine, so the id was not checked against `codex resume`. The quickstart
checks it; if they differ, Codex ships without `resume` and gets the shell fallback.

**Alternatives considered**:

- Hardcoding agent ids in `coris_ui`, as `open_cli_terminal` does for the task argument. Rejected
  because user agents could not take part.
- `claude --continue`. Rejected because it picks the most recent conversation in the directory,
  which is wrong when several sessions share a folder.

## R2. Keeping one writer on the conversation (FR-005)

**Decision**: Handing a session to the CLI happens in this order:

1. Refuse while a turn runs. The CLI waits; the bar says so (edge case).
2. Set the session's runtime flag `in_terminal`. The composer locks, and `send_message`, the queue
   and steering refuse.
3. Close the session in the adapter with `session/close` when the agent offers it (the same call
   Clear uses), otherwise forget it locally as `close` does today.
4. Start the CLI.

When the CLI's process exits (clean, failed or killed, or its chip closed), clear `in_terminal` and
reload the session at once (R3).

**Rationale**: The adapter process is shared by all of the agent's sessions, so stopping it is not
an option. Coris does not announce `sessionWriterGuard`, so the adapter would not refuse a second
writer itself; the lock is Coris's job. A load costs no model tokens.

**Alternatives considered**:

- Announcing `sessionWriterGuard`. Rejected: it changes how every session loads, and Codex has no
  equivalent.
- Letting both run. Excluded by the user's choice (spec Clarifications, Q1: A).

## R3. Showing the CLI's turns in the chat (FR-004)

**Decision** (revised during implementation): The local copy is kept, and only what the CLI added
is appended. After a hand-off, `AgentProcess::reload(session, dir, agent_session_id, turn, users)`
does the following, where `users` is the number of user messages in Coris's copy:

1. It loads the session with `session/load`.
2. It gathers the replay unseen.
3. When the load ends, it emits only the entries from the `users + 1`-th user message on, as the
   start of the new driver copy. The UI's mirror has already rebased onto the local entries.

Cases:

- The replay has fewer user messages than `users`: the agent lost history. Nothing is appended and
  `ContextLost` is shown.
- A failed load: the existing `ContextLost` path applies.
- An agent without `load_session` resumes without a replay, so the CLI's turns are not shown.

**Rationale**:

- Keeping the local copy loses nothing Coris recorded: permission outcomes, notices, quotes,
  attachments, and the review store's turns.
- Turn boundaries are user messages in both copies, so the cut does not depend on how the agent
  groups chunks.
- The Claude adapter's `loadSession` re-reads the transcript from disk even when the session is
  still in its memory, so it returns the CLI's turns.

**Alternatives considered**:

- Replacing the whole local copy with the replay (the first version of this decision). Rejected:
  it loses Coris-only entries.
- Appending by entry count. Rejected: entry grouping differs between replay and live streaming.
- Reading the CLI's JSONL. Rejected: it is an agent-private format.

## R4. Where the session's CLI lives among terminals

**Decision**: Keep the window's single `TerminalList`.

- A chat session's CLI is a tab with `session: Some(id)` and a new `bound: true` flag.
- Selecting the Terminal tab while a chat session is selected and has no bound tab starts its CLI
  (FR-002: only then).
- When the active chip is bound to a chat session, the bar's right side shows the legend.
- `+` opens a shell in the selected session's directory, or in today's `start_folder` when no
  session is selected.
- RUN AS Terminal sessions keep their current tab and get no legend.

**Decision on choosing what to start**: The choice is made in core, by `coris_agent::cli_launch` (data-model.md, CLI launch), and is unit tested; `terminals.rs` only renders its result (constitution I).

**Rationale**: A per-session list would restructure `020`'s view and the split view. The existing
`session` field already lets split view find a session's pane.

**Alternatives considered**: per-session terminal lists. Rejected as too broad for one bound chip.

## R5. Computing the lines the agent added (FR-006)

**Decision**: A pure function `ReviewStore::agent_lines(path, current_text) -> Vec<Range<usize>>`
(row ranges in the current text), in `coris_agent::review`, using `coris_git::diff_texts`, which
`review.rs` already uses.

1. Walk the file's turns in order with a set of marked rows.
2. Map the set from the previous text into the turn's `before` through a diff.
3. Add the rows of `before → after` hunks that are not `Rejected`.
4. Map the set through `after_last → current`, keeping only rows that are unchanged (context) in
   that diff.

**Rationale**:

- It covers several turns.
- A line the user changed drops out (scenario 3).
- A line the agent rewrote stays (it is added again).
- Rejected hunks are skipped as `tally()` already does.
- It uses no git history (FR-008): `diff_texts` is an in-memory text diff.

**Alternatives considered**:

- Byte ranges tracked live in the editor. Rejected: they survive edits inside the line, and they
  are lost on reload.
- The `similar` crate. Rejected: it would be a new direct dependency, and `diff_texts` is enough.

## R6. Drawing the bar

**Decision**: Use gpui-kit's `GutterDecoration` collection (an outermost gutter strip, 3 px by
default, which follows inserts above) with `theme::SUCCESS`. Recompute with R5 and
`collection.set(..)` on:

- `EditorsEvent::Edited`;
- a review change (`FileChanged`, keep, reject);
- a change of the selected session.

The computation runs on the background executor, and the latest request wins.

**Rationale**: The component already draws and shifts the strip. `theme::AGENT_LINE_BAR_WIDTH`
(3) exists unused. The recompute handles "a changed line loses it", which the component does not.

**Alternatives considered**: painting at row bounds like the blame canvas. Rejected as more code,
and it would sit left of blame instead of at the gutter edge the design shows.

## R7. The tab's status letter

**Decision**: `GitPanel` answers `change_of(abs_path) -> Option<ChangeKind>` from its `RepoBlock`
statuses. `Shell::file_tabs` fills a new `TabInfo.change`. `file_tab` draws
`coris_git::status_letter` in `git_panel::kind_color` after the label, before the unsaved dot.

**Rationale**: FR-009 asks for exactly what the Changes tab shows. `GitPanel`'s status is the
Changes tab's own data, refreshed on file and `.git` events and on window activation. Explorer
letters are private to `FilesPanel` and refreshed on a different trigger. The lookup from relative
path to kind is a helper on `coris_git::RepoStatus`, with tests.

## R8. Picking another agent in a started session (US4)

**Decision**: The agent control becomes a menu (`ComposerMenu::Agent`) built from the same
`agent_cards` as New session. Picking another found agent:

1. Opens the New session draft (`open_draft(folder)`), preselected with that agent.
2. Uses the "run in" default of Settings › General.
3. Moves the composer's text, attachments and mention tokens into the draft, and clears them from
   the old session.

Sending the draft starts the session through the existing `start` path. "Add Agent…" opens Settings
at the Agents section (new `open_settings_at`).

**Rationale**:

- It satisfies Q2: A (a new session with the draft, the old one untouched).
- It keeps FR-011 (nothing sent until the user sends): starting a session with a task sends the
  task.
- It reuses the worktree, trust and error handling of `NewSession::start`.

Spec scenario US4-4 is reworded to say the draft opens and sending starts the session.

**Alternatives considered**: starting the ACP session at once with no message. Rejected: it would
create worktrees and adapter sessions for a choice the user may abandon, and it needs a second
start path without a draft.
