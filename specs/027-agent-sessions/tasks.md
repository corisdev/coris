---

description: "Task list for agent sessions over ACP"
---

# Tasks: Agent sessions over ACP

**Input**: Design documents from `specs/027-agent-sessions/`

**Prerequisites**: plan.md, spec.md, research.md (R1–R16), data-model.md, contracts/core-api.md, contracts/ui.md, quickstart.md

**Tests**: Requested, because constitution II requires a test for every core behaviour.
- Pure logic gets unit tests next to the code.
- The driver is tested against the scripted fake agent: in process for most tests, as the `coris-fake-agent` subprocess in `crates/coris_agent/tests/process.rs`.
- git writes are tested in `crates/coris_git/tests/worktree.rs`.
- Window tests (`#[gpui_kit::test]`) run in `crates/coris_ui` with the in-process fake.
- No test uses the network or a real agent.

**Organization**: one phase per user story of spec.md, in priority order: US1, US2, US3, US3a, US4 (P1), US5 (P2), US6 (P3).
- Signatures are in [contracts/core-api.md](./contracts/core-api.md).
- Texts, keys and rendering are in [contracts/ui.md](./contracts/ui.md).
- Types, fields and rules are in [data-model.md](./data-model.md).
- Decisions are in [research.md](./research.md), with their Zed and Athas sources.
- The direction (lighter, faster, no tokens spent, chat polished like Claude Code for VS Code) is in spec.md, Clarifications and Look and feel.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1, US2, US3, US3a, US4, US5, US6 from spec.md

## Starting state

The work starts from `feat/027-agent-sessions`, branched from `main` at `b10fd9d`.
- `crates/coris_agent/src/lib.rs` holds only `Command`, `AgentDefinition`, `builtin_agents` (with `npx` commands), `SessionId`, `SessionWorkdir`, `PermissionDecision` and `AgentError`. Its dependencies are `serde` and `thiserror`, and no crate depends on it.
- `crates/coris_ui` draws sessions, the chat and the composer from `crates/coris_ui/src/sample.rs`: `SESSIONS`, `TOOL_CALLS`, `PERMISSION_CHOICES`, `USER_PROMPT`, `AGENT_REPLY`, `CHANGE_SUMMARY`, `AGENTS`, `MODEL_NAME`, `PERMISSION_MODE`. They are drawn by `sessions.rs` (`render`, `session_card`), `chat.rs` (`chat`) and `composer.rs` (`render`).
- There is no New session dialog. `dialog.rs` has the `013` frame and helpers such as `quit_with_terminals` and `failure`.
- Quit goes through `Shell::begin_quit` in `crates/coris_ui/src/editing.rs`.
- The editor's `Docs` (`crates/coris_ui/src/editor.rs`) has `find(path)`, `text(id)`, `is_modified(id)`, `save(id)` and `reload(id)`.
- Git writes go through the git panel's trust check (`git_panel.rs`, `004` FR-019).
- The settings `Settings { lsp, files, editor, startup, terminal }` are resolved by `SettingsStore::resolve` in `crates/coris_settings/src/layers.rs`.
- The state database (`crates/coris_workspace/src/state.rs`) is at schema version 1.
- The login shell is resolved in `crates/coris_terminal/src/shell.rs`.

---

## Phase 1: Setup

- [X] T001 Add `agent-client-protocol = "5.9"` (no features) to `[workspace.dependencies]` in `Cargo.toml`, add the `signal` feature to the workspace `nix`, and add `coris_agent = { path = "crates/coris_agent" }` to the internal crates (plan.md Technical Context).
- [X] T002 Update `crates/coris_agent/Cargo.toml`:
  - dependencies: `agent-client-protocol`, `futures`, `serde`, `serde_json`, `thiserror`, `coris_git` and `nix` (Unix only);
  - dev-dependencies: `tempfile`;
  - feature `test-support = []`;
  - `[[bin]] name = "coris-fake-agent" path = "src/bin/coris-fake-agent.rs" required-features = ["test-support"]`;
  - `[[test]] name = "process" required-features = ["test-support"]`.
- [X] T003 [P] Create empty modules with doc comments, and declare them in `crates/coris_agent/src/lib.rs`: `registry.rs`, `conversation.rs`, `review.rs`, `process.rs`, `driver.rs`, `acp.rs` (doc: the only module that may name `agent_client_protocol`, Principle V), `saved.rs`, `worktree.rs`, and `testing.rs` behind `#[cfg(any(test, feature = "test-support"))]`. Also create `src/bin/coris-fake-agent.rs` with a stub `main`, and `tests/process.rs` with `#![cfg(unix)]`.
- [X] T004 [P] In `crates/coris_ui/Cargo.toml`, add `coris_agent` to dependencies and `coris_agent = { workspace = true, features = ["test-support"] }` to dev-dependencies. Create `crates/coris_ui/src/agent_sessions.rs` and `crates/coris_ui/src/new_session.rs` with doc comments, and declare them in `crates/coris_ui/src/lib.rs`.
- [X] T005 [P] Add the sizes and tokens of research R15 and contracts/ui.md to `crates/coris_ui/src/theme.rs`: the thought row, plan row, inline diff (12 lines max), notice box, number-hint chip, "↓ New messages" pill, the 120 ms fade, the caret width, and the review tab's hunk header. Reuse the existing colours; add a colour token only where none fits.

---

## Phase 2: Foundational (blocks every story)

- [X] T006 [P] In `crates/coris_agent/src/conversation.rs`, define the entry types of data-model.md:
  - `Entry` with variants `User`, `Agent`, `Thought` (`message_id`, duration), `Plan`, `Tool`, `Permission`, `Notice`, `TurnSummary`;
  - `ToolCall` (`ToolCall.id`, `ToolCall.kind`, `ToolCall.title`, `ToolCall.status`, `ToolCall.locations`, `ToolCall.command`, `ToolCall.output`, `ToolCall.diffs`, `ToolCall.added`, `ToolCall.removed`, `ToolCall.started_at`, `ToolCall.ended_at`) and `ToolKind`;
  - `ProposedDiff`, `PlanItem`, `Notice`;
  - `PermissionRequest` (`PermissionRequest.id`, `PermissionRequest.tool_call`, `PermissionRequest.kind`, `PermissionRequest.options`, `PermissionRequest.state`), `PermissionOption`, `PermissionOptionKind`;
  - `Update` (Coris's own form of a session update), `Change`, and an empty `Conversation`.

  All derive `Serialize`/`Deserialize`. Remove `PermissionDecision` from `lib.rs`.
- [X] T007 [P] In `crates/coris_agent/src/lib.rs`, add `SessionId::new()` (`s-<unix millis>-<counter>`, data-model.md `SessionId`), extend `SessionWorkdir::Worktree` with `branch` and `base`, and define `RunMode`, `SessionInfo`, `SessionState`, `ChangeTally`, `SessionModes`, `ModeChoice` and `ConfigChoice` (data-model.md Session). Add the `AgentError` variants of contracts/core-api.md. Unit-test that ids are unique.
- [X] T008 [P] Add `InstallRecipe` (data-model.md `InstallRecipe.npm_package`, `InstallRecipe.version`, `InstallRecipe.bin`) and `AgentDefinition.install` in `crates/coris_agent/src/lib.rs`. Set the built-ins to the pinned recipes of R12, `@agentclientprotocol/claude-agent-acp` and `@agentclientprotocol/codex-acp`, with the current published versions written in a const each and the date they were checked. Update the existing test.
- [X] T009 Implement `Registry`, `AgentEntry`, `Installed`, `CommandLookup` (`resolve_acp` in the order managed → PATH → pinned `npx`, using file checks only, FR-002), `ResolvedCommand` and `install_command` in `crates/coris_agent/src/registry.rs`, per contracts/core-api.md and data-model.md Registry. Add unit tests on a temp directory with fake executables: resolution order, a missing program reported, user overrides by id, an invalid entry skipped (US6.5), nothing executed.
- [X] T010 [P] Implement `TrafficLog` (a ring of 2,000 lines) and `redact` (env values, `sk-…`, `Bearer …`, long hex or base64) in `crates/coris_agent/src/process.rs` (R16). Unit-test the redaction.
- [X] T011 [P] Add `SessionSettings { default_agent, run_in, worktree_location, branch_prefix }` with the `014` defaults, and `AgentSettings { name, acp, cli, env }`, in `crates/coris_settings/src/lib.rs`. In `crates/coris_settings/src/layers.rs`:
  - add `SettingsStore::agents()`, reading the user layer only;
  - strip `[agents]` from the workspace and project layers in `resolve`, with a `LayerError` "agents can only be defined in the user settings" (R12).

  Unit-test both.
- [X] T012 [P] Add the `agent_session` table and the migration to schema version 2, with `save_session`, `delete_session` and `load_sessions` ordered by position, in `crates/coris_workspace/src/state.rs` (data-model.md `coris_workspace`). Unit-test the migration from v1, the round trip, and per-workspace isolation.
- [X] T013 [P] Add `login_environment()` to `crates/coris_terminal/src/shell.rs` and export it from `lib.rs`, per R13: login shell `-l -c 'env -0'`, 2 s timeout, no TTY, keeping PATH and locale; append the user bin directories that exist; fall back to the process environment; cache with `OnceLock`. The shell runs with `current_dir($HOME)`, never in a workspace folder; a unit test checks the directory the fake shell script sees. Unit-test the parser and the PATH merge with a fake shell script.
- [X] T014 Implement the script model in `crates/coris_agent/src/testing.rs`: `Script`, its steps (contracts/core-api.md `testing::Script`), and `to_file`/`from_file` as JSON. Add an in-process fake agent built with `agent_client_protocol::Agent.v1()` that serves `initialize`, `session/new` and `session/prompt` by playing the steps, connected through `Channel::duplex()` (R3). The steps beyond text are added by the stories that need them.

**Checkpoint**: `cargo test --workspace` passes, and the new types and settings exist. The UI is unchanged.

---

## Phase 3: User Story 1 — Start a chat session with an agent (P1) 🎯 MVP

**Goal**: New session starts a real agent in a folder, sends the task, and streams the reply, thoughts and plan into the chat.

**Independent test**: With the in-process fake (and by hand with Claude Code), start "In the folder itself" with a task. The row goes Starting → Running → Idle, and the text, the "Thought for Ns" line and the plan appear as they stream.

### Core

- [X] T015 [US1] In `crates/coris_agent/src/conversation.rs`, implement `Conversation::apply` for agent and thought chunks with the `messageId` rules, dropping user echoes, and `plan`/`plan_update`/`plan_removed` (R8). Unit tests: consecutive chunks, a chunk resuming an earlier message across a tool call but never across a user prompt, the echo dropped, the plan replaced and patched.
- [X] T016 [US1] In `crates/coris_agent/src/process.rs`, implement the spawn per R1:
  - `std::process::Command` with the `Spawn` fields (data-model.md; contracts/core-api.md `Spawn`), `current_dir`, the env layering of R13 (`NO_BROWSER=1`, `ANTHROPIC_API_KEY=""` for `claude-code`, then the entry's `env`), and `process_group(0)` on Unix;
  - three threads (stdin writer, stdout lossy line reader, stderr reader into a 200-line ring and the traffic log) bridged to `futures::mpsc`;
  - a `Lines` transport built from them;
  - the stop sequence: stdin closed, SIGTERM to the group, 2 s, then SIGKILL (R9).
- [X] T017 [US1] In `crates/coris_agent/src/acp.rs`, implement:
  - `initialize`: v1 only, fs read/write, `auth.terminal`, the `terminal-auth` `_meta`, no terminal (R4). It races the process exit with the 250 ms rule and refuses other protocol versions (R9);
  - `session/new` with `cwd`;
  - `session/prompt` from text;
  - the conversion of every v1 `SessionUpdate` into `Update`, dropping unknown kinds;
  - `-32601` for methods not offered.

  No SDK type leaves this module.
- [X] T018 [US1] In `crates/coris_agent/src/driver.rs`, implement `AgentProcess::start`, `in_process`, `open`, `prompt` and `close` (contracts/core-api.md):
  - one driver thread per process (`block_on`), the `AgentCommand`/`AgentEvent`/`SessionEvent` channels (data-model.md), and routing by ACP session id;
  - buffering of updates that arrive before `session/new` returns (R2);
  - the `SessionInfo.state` transitions of data-model.md;
  - `Process(StillStarting)` after 20 s;
  - Cancel while starting runs the stop sequence and removes the sessions still in Starting, leaving no row behind (US1.11–12).
- [X] T019 [US1] Add the in-process tests in `crates/coris_agent/src/driver.rs` (`#[cfg(test)]`, using `testing`):
  - start emits Starting → Ready;
  - a prompt streams chunks, then a thought, then a plan, in order;
  - Idle after the turn, and a second prompt works;
  - two sessions on one process are routed to their own events (SC-010 shape);
  - updates arriving before the session id are buffered;
  - a version mismatch is refused.
- [X] T020 [US1] Implement `coris-fake-agent` in `crates/coris_agent/src/bin/coris-fake-agent.rs`: the in-process fake over stdio through `Lines`, `--script <file|demo>`, a built-in `demo` script (quickstart §2), and `--idle-secs` / `--no-load` flags. In `crates/coris_agent/tests/process.rs`, test through `CARGO_BIN_EXE_coris-fake-agent`:
  - a missing program;
  - initialize racing exit (exit code and stderr hint win);
  - a streamed reply;
  - the stop sequence leaves no process in the group.

### UI

- [X] T021 [US1] In `crates/coris_ui/src/agent_sessions.rs`, build `AgentSessions` (Entity), `AgentProcesses` and `SessionView` (data-model.md `coris_ui`):
  - the registry from `builtin_agents()` and `SettingsStore::agents()`, using `CommandLookup` with `login_environment()` and `<data dir>/agents`;
  - processes started on first use and kept per agent id;
  - an event pump task that drains `AgentEvent`, coalesced per frame, into `SessionView.conversation` and `SessionView.info`;
  - selection.

  `Shell` in `crates/coris_ui/src/lib.rs` holds the entity.
- [X] T022 [US1] Build the New session dialog in `crates/coris_ui/src/new_session.rs` per `006` and contracts/ui.md: AGENT cards with found / fetched on first start / not installed; FOLDER chips; RUN AS; WHERE IT WORKS showing "In the folder itself" only for now (the worktree branch row comes in US4); TASK; the summary line; Start session; Cancel and Escape; focus trapped. It opens from "+ New session" in `crates/coris_ui/src/sessions.rs` and from the command palette entry "New session" (Ctrl N). Defaults come from `Settings.sessions` (data-model.md `SessionSettings.default_agent`, `SessionSettings.run_in`).
- [X] T023 [US1] Add Install to the missing built-in cards in `crates/coris_ui/src/new_session.rs`: on click it runs `install_command` on the background executor with the login environment, shows a progress line, then the last lines of npm's output or a selectable card. Nothing installs without the click (FR-002).
- [X] T024 [US1] Rewrite `crates/coris_ui/src/sessions.rs` to draw real `AgentSessions` per contracts/ui.md: groups by folder plus "Other"; the row with title, agent, branch or "in your working copy", tally, chip and state; the hollow dot when disconnected; click to select. Remove the use of `sample::SESSIONS`.
- [X] T025 [US1] Rewrite the chat body in `crates/coris_ui/src/chat.rs` as a virtualised `gpui::list` per R15 and contracts/ui.md:
  - the user bubble;
  - agent Markdown through `TextView`, with a copy button on code blocks and a caret while streaming;
  - the Thought line, collapsed;
  - the plan checklist;
  - the notices "Still starting… · Cancel" and the failure box with the stderr hint, Retry and Open in terminal (US1.11–12);
  - follow-bottom with the "↓ New messages" pill.

  Text is re-parsed only for changed entries. The header chips show the agent, folder, branch and own worktree.
- [X] T026 [US1] Rewrite `crates/coris_ui/src/composer.rs`: per-session draft `InputState`, the placeholder "Ask <agent>", ⏎ to send, ⇧⏎ for a newline, disabled with a reason in Starting, Done and Failed, the agent shown fixed, and the controls inside the rounded field (R15).
- [X] T027 [P] [US1] Drive the title bar and status bar counters (running sessions, pending requests) from `AgentSessions` in `crates/coris_ui/src/title_bar.rs` and `crates/coris_ui/src/status_bar.rs`, replacing `sample::running_count` and `sample::approval_count`.
- [X] T028 [US1] Add window tests in `crates/coris_ui/src/agent_sessions.rs` and `crates/coris_ui/src/new_session.rs`, with the in-process fake injected through a test constructor of `AgentProcesses`:
  - the dialog opens, choices change the summary, Cancel and Escape close it;
  - a missing agent cannot be selected, and with none found Start is disabled;
  - Start adds a selected row in Starting, then streamed text and the Thought line appear;
  - an empty task gives Idle;
  - the counters follow;
  - Install on a missing built-in runs a stubbed install command (injected through `AgentProcesses`' test constructor), shows the progress line, then the error text on failure or a selectable card on success; no install runs without the click.

**Checkpoint**: MVP. A real chat with one agent works end to end.

---

## Phase 4: User Story 2 — Follow what the agent does (P1)

**Goal**: Tool calls appear as compact one-line rows that change in place, with output, line counts and Open.

**Independent test**: The fake reads a file and runs `ls`. Two rows appear, spinner → ✓, with output expandable, and an edit shows `+n −m` with an inline diff.

- [X] T029 [US2] In `crates/coris_agent/src/conversation.rs`, implement `tool_call` as an upsert that keeps the output gathered so far, and `tool_call_update` as a patch that creates a placeholder for an unknown id. Map the kinds to verbs (R8), and fill `ToolCall.added` / `ToolCall.removed` from `ToolCall.diffs` through `coris_git::diff_texts`. Unit tests for each rule.
- [X] T030 [P] [US2] Add `diff_texts(path, old: Option<&str>, new: Option<&str>) -> FileDiff` and `DiffSide::Proposed` to `crates/coris_git/src/diff.rs` and `lib.rs`, built on `git2::Patch::from_buffers` (R10). Unit tests: create, delete, modify, an empty diff, and CRLF text. Match `DiffSide::Proposed` everywhere `DiffSide` is matched in `crates/coris_ui`.
- [X] T031 [US2] Add `tool`, `tool_upsert` and `update` steps with output and diff contents to `crates/coris_agent/src/testing.rs`, and driver tests in `crates/coris_agent/src/driver.rs`: a row's status sequence, an upsert keeping output, an unknown-id update.
- [X] T032 [US2] Draw tool calls in `crates/coris_ui/src/chat.rs` per R15:
  - each row 32 high with a glyph, verb, target and result on the right;
  - consecutive calls in one quiet frame without inner dividers;
  - click to expand the output (200 lines, "Show all");
  - Open for file targets, opening the editor in the session's directory;
  - an inline diff of up to 12 lines under edit calls, with "Show full diff" opening a read-only diff tab of `DiffSide::Proposed` through `crates/coris_ui/src/diff_view.rs`.
- [X] T033 [US2] Show the turn summary "<n> files changed +a −r" from `SessionView`'s tally in `crates/coris_ui/src/chat.rs`. Review, Keep all and Reject all are wired in US3a; for now Show changes opens the Changes tab on the session's directory (US2.6).
- [X] T034 [US2] Window tests in `crates/coris_ui/src/chat.rs`: rows appear in order and change glyph in place, expand and collapse, Open opens a file tab, the inline diff shows, and consecutive calls share one frame.

---

## Phase 5: User Story 3 — Decide what the agent may do (P1)

**Goal**: Permission requests appear inline with the agent's options, number keys, ⏎ and Esc, and are answered only by the user or as cancelled.

**Independent test**: The fake asks to run `cargo test`. The card shows three buttons with number hints. Pressing 3 denies, and the fake receives a refusal and continues.

- [X] T035 [US3] In `crates/coris_agent/src/acp.rs` and `crates/coris_agent/src/driver.rs`, handle `session/request_permission` per R5:
  - add an `Entry::Permission` with options mapped by kind (data-model.md `PermissionRequest.options`, `PermissionOption.kind`);
  - store the responder; `State(NeedsApproval)`;
  - `decide` answers `Selected` only for the request's own options (data-model.md validation rules);
  - `Cancelled` on `$/cancel_request`, on a new request for the same tool call, on cancel, close and shutdown.
- [X] T036 [US3] Add the `ask_permission` / `then_on` steps to `crates/coris_agent/src/testing.rs`, and driver tests in `crates/coris_agent/src/driver.rs`:
  - each option kind reaches the fake;
  - a stale or foreign option is ignored;
  - a replaced request becomes Cancelled;
  - the request stays pending without any timer (US3.7);
  - NeedsApproval enters and leaves.
- [X] T037 [US3] Draw the inline permission card in `crates/coris_ui/src/chat.rs` per contracts/ui.md and R15:
  - the command code block, or the diff with Open diff;
  - buttons from the options, labelled Allow once / the agent's "Always allow …" / Deny, or Accept/Reject for edits, each with a number hint;
  - the outcome line after a decision.

  Number keys, ⏎ and Esc act on the oldest pending request when the composer is empty (US3.8). Keymap entries go into the existing keymap.
- [X] T038 [US3] Add the "agent permission from another session" dialog to `crates/coris_ui/src/dialog.rs`, opened by `crates/coris_ui/src/agent_sessions.rs` when a request arrives for a session no pane shows. One dialog at a time, oldest first, with Open session, Deny and Allow once (US3.6). The session row shows the Approve chip.
- [X] T039 [US3] Window tests in `crates/coris_ui/src/chat.rs` and `crates/coris_ui/src/dialog.rs`: the three outcomes by click and by number key, Esc denies, the card shows only offered options, the other-session dialog opens and decides, and the counters follow.

---

## Phase 6: User Story 3a — Review what the agent changed (P1)

**Goal**: Writes land at once and are recorded. Edits the agent writes itself are captured too. The user keeps or rejects them per hunk, file or turn.

**Independent test**: The fake changes two files, one through `fs/write_text_file` and one behind Coris's back. Both appear in Review. Rejecting one hunk reverts only that hunk on disk.

- [X] T040 [US3a] Implement `ReviewStore` in `crates/coris_agent/src/review.rs` (data-model.md Review: `FileChange.before`, `FileChange.after`, `FileChange.hunks`, `FileChange.source`; contracts/core-api.md), with hunks from `coris_git::diff_texts`:
  - `record`, `files`, `keep`, `reject` (reverse hunks against the current text, or `NoLongerApplies`), `reject_turn`, `close_turn`, `tally`.

  Unit tests: a create, delete or modify rejected; one hunk of three rejected; the user edited the same lines (no longer applies, US3a.6); the user edited other lines (still applies); `close_turn` keeps the pending hunks.
- [X] T041 [US3a] Handle `fs/read_text_file` and `fs/write_text_file` in `crates/coris_agent/src/acp.rs` and `crates/coris_agent/src/driver.rs` per R4:
  - the path rule: absolute, canonicalised, inside the session's directory, else an error (FR-012);
  - reads go through `FileReadRequested` and `answer_read`, with the disk after 2 s and `line`/`limit` 1-based;
  - writes go through `FileWriteRequested` and `answer_write`, then `FileChanged { before, after, FsWrite }`.
- [X] T042 [US3a] Implement the snapshot capture in `crates/coris_agent/src/driver.rs` (R5): on an edit, delete or move tool call starting, read the target files (`ToolCall.locations`, diff paths); on completion, emit `FileChanged { source: Snapshot }`. A call that arrives already completed uses `ProposedDiff.old_text`.
- [X] T043 [US3a] Add the `read`, `write` and `edit_behind_back` steps to `crates/coris_agent/src/testing.rs`, and driver tests in `crates/coris_agent/src/driver.rs`:
  - a read outside is refused;
  - a read answered with unsaved text, and a read falling back to disk after 2 s;
  - a write outside is refused;
  - a write emits `FileChanged`;
  - an edit behind Coris's back is captured.
- [X] T044 [US3a] Wire the editor in `crates/coris_ui/src/agent_sessions.rs` and `crates/coris_ui/src/editor.rs`:
  - answer `FileReadRequested` with `Docs::text` when `is_modified`, else `None`;
  - for `FileWriteRequested` on an open doc, apply the text as one edit transaction, save, and answer `written: true`; otherwise answer `false`;
  - on `FileChanged`, reload a clean tab and feed `SessionView.review`.
- [X] T045 [US3a] Build the review tab in `crates/coris_ui/src/diff_view.rs`: the turn's files listed, unified hunks, Keep and Reject per hunk and per file, Keep all and Reject all in the bar, and the toast "no longer applies". Rejections write through the editor when the file is open. The turn summary in `crates/coris_ui/src/chat.rs` gets Review, Keep all and Reject all, and shows the result line afterwards (US3a.3–5).
- [X] T046 [US3a] Mark the agent's pending hunks in the editor gutter, with Keep/Reject in place and ⌘Y / ⌘N, in `crates/coris_ui/src/editor.rs` (US3a.4).
- [X] T047 [US3a] Window tests in `crates/coris_ui/src/diff_view.rs` and `crates/coris_ui/src/agent_sessions.rs`:
  - a write lands and appears in Review;
  - Reject one hunk changes only that hunk on disk;
  - Reject all for a turn;
  - a dirty open tab receives the agent's write through the buffer;
  - unreviewed changes count as kept at the next prompt.

---

## Phase 7: User Story 4 — Several agents in parallel, each on its own worktree (P1)

**Goal**: Sessions run on their own branch and worktree, in parallel, without touching each other or the working copy.

**Independent test**: Two fake sessions with New git worktree write different files. Each file exists only in its worktree, and the folder's `git status` is clean. This is the M6 done-when with real agents (SC-002).

- [X] T048 [P] [US4] Implement `suggest_branch`, `worktree_dir` and `expand_home` in `crates/coris_agent/src/worktree.rs` (R11), with no model call (FR-018). Unit tests: kebab case, the 40-character cut, `-2`/`-3` for taken names, `session-<n>` for an empty task, `/` mapped to `-` in the directory, `~` expanded.
- [X] T049 [P] [US4] Implement `default_branch`, `worktrees`, `add_worktree` and `remove_worktree` in a new `crates/coris_git/src/worktree.rs`, with `WorktreeInfo` and the trait methods in `crates/coris_git/src/lib.rs` and implementations in `crates/coris_git/src/repo.rs`, per contracts/core-api.md `coris_git`, returning data-model.md `WorktreeInfo` (`WorktreeInfo.path`, `WorktreeInfo.branch`, `WorktreeInfo.head`, `WorktreeInfo.locked`). Implement them as `Unsupported` in `crates/coris_ui/src/sample_repo.rs`.
- [X] T050 [US4] Integration tests in a new `crates/coris_git/tests/worktree.rs`, using `tests/common/mod.rs`:
  - add on a new branch from a base;
  - an existing branch refused;
  - an invalid name refused;
  - a failure after branch creation deletes the branch (FR-013);
  - remove refused when dirty;
  - remove keeps the branch (FR-014);
  - `default_branch` with and without `origin/HEAD`.
- [X] T051 [US4] Complete WHERE IT WORKS in `crates/coris_ui/src/new_session.rs`:
  - New git worktree, disabled for non-git folders;
  - the branch field with the name from `suggest_branch` using data-model.md `SessionSettings.branch_prefix`, the worktree under data-model.md `SessionSettings.worktree_location` through `worktree_dir`, and the base chip with local branches and the default branch preselected;
  - the warning about a shared working copy;
  - validation under the branch field;
  - on Start, the trust check, then `add_worktree` on the background executor, then the session opened in the worktree.

  Any failure keeps the dialog open and creates nothing (US4.1–3, US4.7).
- [X] T052 [US4] Show the branch and the "own worktree" chip in rows and chat chips, and resolve tool call paths and Open against the worktree, in `crates/coris_ui/src/sessions.rs` and `crates/coris_ui/src/chat.rs` (US4.4). Keep each session's draft and scroll position when switching (US4.5).
- [X] T053 [US4] Bind each Chat pane of the split view to its own session in `crates/coris_ui/src/lib.rs` (the focused pane takes the sidebar selection), with its own composer and cards (US4.6).
- [X] T054 [US4] Add "Remove worktree" to the row menu in `crates/coris_ui/src/sessions.rs`, for ended worktree sessions: confirmation through `dialog.rs`, refusal with the reason when dirty, otherwise removal with the branch kept (US4.8).
- [X] T055 [US4] Window tests in `crates/coris_ui/src/new_session.rs` and `crates/coris_ui/src/agent_sessions.rs`, on a temp repository:
  - the suggested branch;
  - an invalid or existing name keeps the dialog open;
  - two worktree sessions each write only into their own worktree, and the folder stays clean;
  - switching keeps drafts;
  - Remove worktree refuses when dirty and succeeds when clean.

---

## Phase 8: User Story 5 — Stop, resume and end a session (P2)

**Goal**: Stop works, sessions end, crashes and idle stops reconnect, quitting is safe, and restored chats show instantly and continue.

**Independent test**: Stop a long fake turn ("Stopped by you"). Kill one agent's process: the other agent keeps streaming, and the next message reconnects. Quit and start again: chats are listed at once, and a message continues through `session/load` without duplicated history.

- [X] T056 [US5] Implement `cancel` in `crates/coris_agent/src/driver.rs` and `crates/coris_agent/src/acp.rs`: `session/cancel`; pending permissions and running tool calls become Cancelled; an "aborted"/"cancelled" error after a cancel counts as `StopReason::Cancelled`; the turn ends locally after 10 s; `Notice::Stopped` (R9).
- [X] T057 [US5] Implement crash handling in `crates/coris_agent/src/driver.rs`: on connection close or process exit, fail the pending requests and give every session with a live turn `Notice::Disconnected` with the stderr hint, `State(Idle)` and `connected = false` (data-model.md `SessionState`). Implement the idle clock (`idle_for`) and the `Process(Stopped { idle })` event.
- [X] T058 [US5] Implement resume in `crates/coris_agent/src/acp.rs` and `crates/coris_agent/src/driver.rs`, per R7:
  - `open` with `resume` tries `session/load` (replayed updates dropped until the response), then `session/resume`, then a new session with `Notice::CannotResume`;
  - a failed load gives `Notice::ContextLost` and a new session;
  - the agent's id is read from and written to data-model.md `SessionInfo.agent_session_id`.
- [X] T059 [P] [US5] Implement `SavedSession` in `crates/coris_agent/src/saved.rs` (data-model.md Saved session: pending permissions saved as Cancelled, no env and no stderr), with `from_json` refusing unknown versions. Unit tests for the round trip, the version check, and the absence of env values.
- [X] T060 [US5] Add the `wait_cancel`, `abort_error`, `exit`, `supports_load` (with replay) and `garbage` steps to `crates/coris_agent/src/testing.rs`, and tests in `crates/coris_agent/src/driver.rs`:
  - Stop;
  - the abort error counted as cancelled;
  - the 10 s local end (with a short test override);
  - load dropping the replay;
  - resume;
  - cannot resume;
  - context lost;
  - a garbage line skipped without failing.
- [X] T061 [US5] Process tests in `crates/coris_agent/tests/process.rs`:
  - a crash mid-turn, then reconnect and continue;
  - two agents where killing one leaves the other streaming (SC-007);
  - the idle stop with `--idle-secs`, then reconnect;
  - shutdown kills the process group.
- [X] T062 [US5] UI lifecycle in `crates/coris_ui/src/composer.rs`, `crates/coris_ui/src/chat.rs` and `crates/coris_ui/src/sessions.rs`:
  - Send becomes Stop, and Esc in an empty composer stops (US5.1);
  - "Stopped by you";
  - End session, then Done with the composer disabled (US5.4);
  - the "Disconnected · Reconnect" notice; the next message reconnects by restarting the agent's process and resuming every session that needs it (US5.5);
  - the idle check every 60 s in `crates/coris_ui/src/agent_sessions.rs` stops agents idle 30 min that support load (US5.10), with the hollow dot.
- [X] T063 [US5] Save and restore in `crates/coris_ui/src/agent_sessions.rs`:
  - save through `StateStore::save_session`, debounced to 800 ms on the background executor, at turn end, at Done/Failed, and at quit;
  - at start, load the workspace's sessions as Done and show them from the saved copy without contacting an agent (SC-011);
  - the first message or Resume opens with `resume`, taken from data-model.md `SessionInfo.agent_session_id`;
  - a missing worktree reads "worktree removed" (US5.7–9).
- [X] T064 [US5] Quit: in `Shell::begin_quit` (`crates/coris_ui/src/editing.rs`), when sessions are live, show the `013` confirmation "Quit Coris? <n> agent sessions are running and will be stopped." through `crates/coris_ui/src/dialog.rs`; on confirmation, save and shut down every `AgentProcess` (US5.6, FR-008).
- [X] T065 [US5] Window tests in `crates/coris_ui/src/agent_sessions.rs`:
  - Stop, Esc stop, End session;
  - a crash shows Disconnected and the next message continues;
  - restore lists the chats instantly, and a message resumes without duplicated entries;
  - the quit confirmation, with sessions saved after it.

---

## Phase 9: User Story 6 — Add an agent and run any agent in a terminal (P3)

**Goal**: Agents defined in the user settings appear and work. Any agent's CLI runs in a terminal tab, which is also where logins happen.

**Independent test**: Add `[agents.fake]` pointing at `coris-fake-agent` in a test settings file. It is listed after the built-ins, and a chat with it streams. Terminal mode opens the CLI in a terminal tab.

- [X] T066 [US6] Read `SettingsStore::agents()` into the registry and refresh the dialog when settings reload, in `crates/coris_ui/src/agent_sessions.rs`. Report invalid entries where settings errors are reported (US6.1, US6.5). Disable Chat for an agent without `acp` in `crates/coris_ui/src/new_session.rs` (US6.2).
- [X] T067 [US6] Terminal sessions in `crates/coris_ui/src/terminals.rs` and `crates/coris_ui/src/agent_sessions.rs`:
  - RUN AS Terminal opens a `020` terminal tab with the agent's CLI in the working directory, with the task as an argument for `claude-code` and `codex`;
  - the row follows the process;
  - "Open in terminal" from the row menu and from the failure notice (US6.3–4).
- [X] T068 [US6] Login in `crates/coris_agent/src/acp.rs` and `crates/coris_ui/src/chat.rs`:
  - map `auth_required` and initialize's auth methods to `Notice::LoginNeeded`, showing the agent's message and its methods;
  - a terminal method runs the agent's login command in a terminal tab;
  - `authenticate` is sent only for the method the user picked, never with a secret (R9, FR-015).
- [X] T069 [US6] Composer modes and model in `crates/coris_ui/src/composer.rs` and `crates/coris_agent/src/acp.rs`: `set_mode` and `set_config` on the `model` option; the controls hidden when absent; `current_mode_update` and `config_option_update` followed; a mode that skips permissions listed last in `danger` and confirmed once per session (R6).
- [X] T070 [US6] Tests in `crates/coris_agent/src/driver.rs`, `crates/coris_ui/src/new_session.rs` and `crates/coris_ui/src/terminals.rs`:
  - in `crates/coris_agent/src/driver.rs`: login needed, `set_mode` and `set_config` reaching the fake;
  - window tests in `crates/coris_ui/src/new_session.rs` and `crates/coris_ui/src/terminals.rs`: a user agent listed and started; a CLI-only agent shows Terminal only; Terminal mode opens a tab; confirmation for a mode that skips permissions.

---

## Phase 10: Polish & cross-cutting

- [X] T071 [P] Add "Show ACP log" to the row menu: a read-only tab of `AgentProcess::traffic()`, in `crates/coris_ui/src/sessions.rs` and `crates/coris_ui/src/lib.rs` (R16).
- [X] T072 [P] Remove the agent-session samples (`SESSIONS`, `TOOL_CALLS`, `PERMISSION_CHOICES`, `USER_PROMPT`, `AGENT_REPLY`, `CHANGE_SUMMARY`, `AGENTS`, `MODEL_NAME`, `PERMISSION_MODE`, `ATTACHED_FILE` and the helpers) from `crates/coris_ui/src/sample.rs`, keeping only what remaining tests need (FR-017). Update the `003` window tests in `crates/coris_ui/src/lib.rs` that relied on them.
- [X] T073 Check FR-018 with a test in `crates/coris_agent/src/driver.rs`: across start, a prompt, restore, reconnect, reject and a second session, the fake receives `session/prompt` only for the user's prompts.
- [X] T074 [P] Update `docs/ARCHITECTURE.md`:
  - Agents section: a process per agent, review after the write, pinned installs, the login environment, worktree commands in `coris_git` with naming in `coris_agent`;
  - the dependencies table (`agent-client-protocol` in use);
  - the crate graph (`coris_ui → coris_agent → coris_git`);
  - the M6 row, done.
- [X] T075 Walk through `specs/027-agent-sessions/quickstart.md` §2–§4 with `coris-fake-agent`, and §5 with Claude Code and Codex side by side (SC-002; SC-003–006 timings, with SC-003 frame times measured through GPUI's frame timing while scrolling the fake's 2,000-entry script; SC-010 memory with `ps`). Record in the Deviations table of `specs/027-agent-sessions/spec.md` how each adapter delivered edits (fs write or snapshot).
- [X] T076 Compare the chat, the dialog and the review tab at 1440×900 with `Main.dc.html` and `NewSession.dc.html` using `cargo run -p coris_ui --features visual-test --example shot`, and against the R15 patterns. Fill the Deviations table in `specs/027-agent-sessions/spec.md`, including the plan.md entries that held.
- [X] T077 Add a test in `crates/coris_agent/tests/boundary.rs` that scans `crates/coris_agent/src` and fails when `agent_client_protocol` appears outside `acp.rs`, `testing.rs` and `bin/coris-fake-agent.rs` (FR-016, Principle V).
- [X] T079 Design `c31c1b2`: the composer's model menu (descriptions, Effort from the agent's thought-level option) and mode menu (icons, descriptions, ⇧⇥), with `ConfigKind` and `ConfigValue` in `coris_agent`, the fake agent's efforts, window tests, and `shot … chat=model|chat=mode`.
- [X] T080 Design `4ec2942`, core: in `crates/coris_agent` add `SessionUsage` to `SessionInfo` (saved), map `usage_update` and the prompt response's usage (feature `unstable_end_turn_token_usage`), add `session/list` (`AgentProcess::list_sessions`, `AgentEvent::Listed`, `ListedSession`) and show the `session/load` replay of a session that has no transcript yet; the fake agent lists sessions and reports usage; driver tests (FR-020, FR-021).
- [X] T081 Design `4ec2942`, sidebar: history and + icon buttons; the history popover (tabs, search, rows, footer) in `crates/coris_ui/src/history.rs`; opening a listed session imports it and loads it; window tests (US7.1–8).
- [X] T082 Design `4ec2942`, chat header: the usage button and popover in `crates/coris_ui/src/chat.rs`; window test (US7.9–11).
- [X] T083 Close session (menu and × on hover; `SessionInfo::closed`, saved; reopened from the history) and "Remove from list" renamed "Delete session"; window test (US7.12–14).
- [X] T084 Design `33b7fe5`: the chat as a timeline in `crates/coris_ui/src/chat.rs` (rail, dots, spinner; groups of consecutive tool calls with `ToolGroup` in `coris_agent`; rows with output and diff in place; the plan as a checkbox card); window test (US2.1–5).
- [X] T085 Design `ab12363`: the status line under the transcript in `crates/coris_ui/src/chat.rs` (spinner, one verb per turn, also while a tool call runs, elapsed time, Esc to interrupt; still under reduce motion, with a 1 s redraw in `agent_sessions.rs`); window test (US2.7).
- [X] T086 Design `ec65498`: agents and usage at the foot of the sidebar. Core: ACP `quota` (`unstable_quota`) in `acp.rs`, `QuotaPool`/`QuotaMeter`/`tightest_limit`, `AgentProcess::refresh_quota`, `AgentEvent::Quota`, `SessionUsage::spent`; the fake agent reports quota; driver test. UI: `crates/coris_ui/src/agent_usage.rs` (rows, meters, popover), `shot … chat=agents`; window test (US7.15–16, FR-022).
- [X] T087 Session titles and the agent's commands. Core: map `session_info_update` (title) and `available_commands_update` in `acp.rs` to `SessionEvent::Title` / `SessionEvent::Commands`, `SlashCommand` in `SessionInfo` (saved), `matching_commands` and `insert_command`; the fake agent's `Step::Title` / `Step::Commands`; driver and unit tests. UI: the first message names a session still titled "New session", the agent's title replaces it; the Commands button and menu in `crates/coris_ui/src/composer.rs` (keys in the "Commands > Input" context); window tests (US1.14–15, FR-023–024).
- [X] T088 The status line as the transcript's last row in `crates/coris_ui/src/chat.rs`, without the stop hint, the clock with seconds right after the verb; the sessions entity is notified every second while a turn runs (kept list rows redraw only for what they read); window and unit tests (US2.7).
- [X] T089 The time each turn ended: `Entry::TurnEnd { at }` added by `end_turn` in `coris_agent`; in `crates/coris_ui/src/chat.rs` the time ("3:42 PM") under the turn at the right, the date, time and zone in its tooltip (`jiff`); unit and window tests.
- [X] T078 Run the gates: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (SC-001).

---

## Phase 11: User Story 8 — Mark a session as done (P2)

- [X] T090 [US8] `SessionInfo.done` (serde default) in `crates/coris_agent/src/lib.rs`, kept with the saved session and never sent to the agent (FR-027); unit test `the_done_flag_is_saved_and_old_files_load_without_it` in `saved.rs`
- [X] T091 [US8] `AgentSessions::mark_done` ends an open session as `end` does and sets the flag; `reconnect` clears it, so a message or a resume brings the session back to its folder group (US8.5); `Shell::mark_session_done` asks first during a turn (US8.3); the "Mark as done" button before the usage button and the palette command "Session: Mark as Done"
- [X] T092 [US8] The sessions sidebar lists done sessions only in a "Done <count>" group after every folder group, folded at start, rows "<folder> · <agent> · <state>" (FR-028); the ended state reads "Ended" (Clarifications 2026-12-13); window tests `mark_as_done_moves_a_session_to_the_done_group_until_it_is_used` and `marking_a_running_session_done_asks_first`


---

## Phase 12: User Story 1b — Start a session from a draft chat (P1)

- [X] T093 [US1b] `crates/coris_ui/src/new_session.rs` becomes the draft: the pickers Folder, Where, Branch, Agent and Run as (one menu at a time, a filter box on Folder and Branch, Install and "Add Agent…" in the Agent menu, "Add Folder to Workspace…" in the Folder menu), the heading, the composer whose Enter sends, the line under it (US1b.4–9); `Request.switch_to` for "Folder itself" on another branch (FR-026)
- [X] T094 [US1b] The shell keeps `Shell.draft`: "+", Ctrl N and a folder's own "+" open it in the Chat tab ("New session", italic, hollow dot, close mark); the sidebar's "New session · Draft" row under its folder; the first message creates the session, worktree or branch switch first, and focuses its composer; a failure keeps the draft; closing it creates nothing (FR-025, US1b.10–12)
- [X] T095 [US1b] Window tests: the test helper `start` goes through the draft; `no_agent_means_no_start_and_a_closed_draft_leaves_nothing`, `a_folder_plus_opens_the_draft_there_and_the_row_follows`, `enter_starts_the_session_on_the_branch_picked_for_the_folder`; the worktree, terminal and split tests use the pickers
- [X] T096 [US5] Esc no longer stops a turn (asked by the user): `chat_key` drops the cancel; `stop_ends_the_turn_and_end_session_disables_the_composer` checks that Esc in an empty composer leaves the turn running
- [X] T097 [US9] `crates/coris_ui/src/sessions.rs`: the running count (`sessions-running`, dot and number, tooltip with the titles) and the "N needs you" pill (`sessions-needs-you`) after "SESSIONS", each hidden at zero; remove `running-counter` and `approval-counter` from `title_bar.rs` (`003` T030)
- [X] T098 [US9] `AgentSessions::waiting` and `next_waiting` (beside the former `oldest_waiting`): the next waiting session after a given one, oldest request first, wrapping; the pill and the new command "Session: Go to Next Waiting Session" (Ctrl Shift A / ⌘⇧A) select it
- [X] T099 [US9] Window test `the_sessions_header_counts_and_the_pill_cycles_through_waiting_sessions`: counts hidden at zero, shown with the sessions' states; the pill and the key cycle through two waiting sessions; the title bar has no counters

---

## Dependencies & Execution Order

- **Setup (T001–T005)** → **Foundational (T006–T014)**, which blocks every story.
- **US1 (T015–T028)**, the MVP, comes before the others because it builds the driver, the dialog, the sidebar, the chat and the composer they extend.
- **US2 (T029–T034)** after US1.
- **US3 (T035–T039)** after US1. It can run alongside US2, except where both edit `chat.rs` (US2's T032 before US3's T037).
- **US3a (T040–T047)** after US2 (T030 `diff_texts`, T033 summary) and US3 (card diff).
- **US4 (T048–T055)**: the core tasks T048–T050 can start right after Foundational. The UI tasks need US1.
- **US5 (T056–T065)** after US1. T059 can start after Foundational. T063 needs T012.
- **US6 (T066–T070)** after US1. T068 also needs the US5 notices.
- **Polish (T071–T078)** last; the gates (T078) run last.

## Parallel examples

- **Setup**: T003, T004 and T005 together.
- **Foundational**: T006, T007, T008, T010, T011, T012 and T013 together (different crates and files). T009 after T008; T014 after T006.
- **US1**: T016 (process) and T015 (reducer) together. T021 after T018. T027 in parallel with T024–T026.
- **US2**: T030 (`coris_git`) in parallel with T029 once the latter's tests stub the counts.
- **US4**: T048 and T049 together, and in parallel with any UI story.
- **US5**: T059 in parallel with T056–T058.

## Implementation strategy

1. **MVP**: Setup, Foundational, then US1. Check one real chat with Claude Code by hand (quickstart §5, steps 1–3 with one agent).
2. **The heart of M6**: US2, then US3, then US3a. Tool calls, decisions and review make it usable for real work.
3. **Done-when**: US4. Claude Code and Codex side by side on worktrees (SC-002).
4. **Daily use**: US5 (stop, crash recovery, restore), then US6 (custom agents, terminal, login).
5. **Polish**: update the docs, record the deviations, run the gates. Commit per phase with `feat(agent): … (027)` or `feat(ui): … (027)`.

## Phase 13: Convergence

Clarifications of 2026-12-17: restored sessions read "Idle" (US5.7, FR-005a) and the cache clock (User Story 10). Core first, each with its tests in the same change (constitution II); the clock's arithmetic stays in `coris_agent` (constitution I).

- [X] T100 [US5] Restore a chat session that was open with its agent as Idle and not connected: in `crates/coris_agent/src/saved.rs` `SavedSession::from_live` saves Starting, Idle, Running and Needs approval as `Idle` (Done and Failed kept; pending permissions and running tool calls still Cancelled), and a terminal session is restored as `Done`; the copy `AgentSessions::clear` makes through `before_clear_copy` stays ended as today. Sessions already saved as `Done` stay "Ended" (no migration). Update the unit test at `saved.rs` that expects `Done` and add one per live state and one for a terminal session per US5/AC7, FR-005a (contradicts)
- [X] T101 [US5] Window tests in `crates/coris_ui/src/agent_sessions.rs`: after save and `restore`, a session that was Idle or Running reads "Idle" with the stopped-process mark and the menu items "End session" and "Reconnect", one the user ended reads "Ended", and sending a message to the restored one reconnects and continues; fix the existing restore tests that assert `SessionState::Done`; update the doc comment of `AgentSessions::restore` per US5/AC7, US5/AC8, SC-012 (contradicts)
- [X] T102 [US10] Add `cache_window_minutes: Option<u32>` (serde default) to `AgentDefinition` in `crates/coris_agent/src/lib.rs`; `builtin_agents()` sets 60 for Claude Code and none for Codex; an `[agents.<id>]` entry in the settings cannot set it. Unit test on the built-ins (built as `cache_window_minutes(id) -> Option<u64>` beside `install_guide`, not a field: a settings entry that replaces a built-in's commands replaces its whole definition and would lose the window) per FR-031, Key Entities: Agent (missing)
- [X] T103 [US10] Add `last_turn_ended_at: Option<u64>` (unix millis, serde default) to `SessionInfo`, set from `SessionEvent::TurnEnded` for every outcome, saved and restored with the session; a session saved before the field has none. Unit test in `saved.rs`, window test that it survives `restore` per FR-030, US10/AC7 (missing)
- [X] T104 [US10] Add the clock's arithmetic to `coris_agent` as one pure function of the window, the last turn's end and the current time, returning none, warm with whole minutes left (rounded down), or expired; unit tests at 0, 55, 56, 59.5, 60 and 61 minutes of a 60-minute window, with no window and with no finished turn per FR-029, US10/AC1–AC3, AC5 (missing)
- [X] T105 [US10] Draw the clock before the context ring in `crates/coris_ui/src/composer.rs`: `muted` with the tooltip "Prompt cache: warm for about <n> min" ("less than a minute" below one), the ring's yellow at five minutes or less, `subtle` with "Prompt cache: likely expired. The next message sends the whole context again." after the window; hidden during a turn, for a terminal session and when T104 returns none; redrawn once a minute while shown. Colors and sizes from `theme.rs`. Window tests for each state and for a restart between two readings; one test that the fake agent received no request for it per US10/AC1–AC5, AC7, AC8, SC-013 (missing)
- [X] T106 [US10] Add the row "Cache" under the total in the Context popover (`048-chat-context`), reading "warm for about <n> min" or "likely expired", absent when the session has no clock; window test per US10/AC6 (missing)
- [ ] T107 [US10] Check the assumption with the real Claude Code adapter: finish a turn, restart Coris (and, separately, wait for the idle stop), send a message inside the window and read the cached tokens of that turn. Record the result in the spec's Assumptions; if the resumed turn does not use the cache, make T104 return expired once the session is not connected, with its test per Assumptions (prompt cache after a resume), FR-029 (missing)
- [X] T108 Update `specs/027-agent-sessions/data-model.md` (`SessionInfo.last_turn_ended_at`, `AgentDefinition.cache_window_minutes`, the saved state of a live session) and the spec's Status line once T100–T106 are built; add a row to Deviations for the clock built without a design screen; run the three quality gates per plan: data model, SC-001 (partial)
