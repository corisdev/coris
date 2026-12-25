# Tasks: Background tasks (073)

**Input**: [spec.md](./spec.md), [plan.md](./plan.md), [research.md](./research.md) (R0–R11),
[data-model.md](./data-model.md), [contracts/acp-v2.md](./contracts/acp-v2.md),
[contracts/core-api.md](./contracts/core-api.md), [contracts/ui.md](./contracts/ui.md),
[quickstart.md](./quickstart.md)

**Tests**: required by FR-002, FR-013 and the constitution. A core task includes its unit tests. Each
story ends with its window tests.

**Format**: `[ID] [P?] [Story?] Description`. **[P]**: other files than the tasks beside it, and
nothing unfinished needed.

## Phase 1: Setup

- [X] T001 Work on branch `feat/073-background-tasks` (CONTRIBUTING.md) and check that `cargo test --workspace` passes before any change in `crates/`
- [X] T002 Add the feature `unstable_protocol_v2` to `agent-client-protocol` in `Cargo.toml` and check that the workspace builds with nothing else changed

## Phase 2: Foundational — version 2, no task on screen (blocks every story)

**Goal**: the built-in agents run over version 2 and the user sees no difference but the two named in
the spec (`051`, `052`).

- [X] T003 Move today's connection from `crates/coris_agent/src/acp.rs` to `crates/coris_agent/src/acp/v1.rs`. `Conn`, `Incoming`, `AgentUpdate` and what both versions share stay in `acp.rs`. No behavior changes; the crate's tests pass unchanged
- [X] T004 The fake agent speaks version 2 when asked for it (R11): `crates/coris_agent/src/testing.rs` and `crates/coris_agent/src/bin/coris-fake-agent.rs` play today's script steps over either version; a script can answer only version 1. Unit tests in `testing.rs`
- [X] T005 Create `crates/coris_agent/src/acp/v2.rs`, connection and requests (`contracts/acp-v2.md`, Connecting and Coris to agent): initialize, authentication, new, resume with and without a replay, fork, rewind, list, close, delete, the `mode` option as `SessionModes`, servers of MCP without SSE. `data-model.md` `AgentInfo` gets the protocol version. Unit tests: each request's JSON; neither version's `initialize` holds `_meta.jetbrains`
- [X] T006 In `crates/coris_agent/src/acp/v2.rs`, what the agent sends (`contracts/acp-v2.md`, Agent to Coris): messages and tool calls as upserts with `null` clearing, chunks, plan, commands, usage, title, cursors, compaction, suggestions, sub-agents, replay, quota, unknown messages ignored. Unit tests per row of the table
- [X] T007 In `crates/coris_agent/src/acp/v2.rs`, diffs from a git patch, one `ProposedDiff` per hunk with the paths of `changes`, and the output of a foreground terminal as the call's output (R2). Unit tests: a new, deleted and renamed file, several files, several hunks, no line feed at the end, a path with spaces, bytes that are not UTF-8, output over 1 MB
- [X] T008 In `crates/coris_agent/src/acp/v2.rs`, permission requests and question forms as in version 1 (`contracts/acp-v2.md`, Permission requests). Unit tests: each `kind`, an unknown subject, a read-only session refusing it
- [X] T009 In `crates/coris_agent/src/acp/v2.rs`, `prompt` completing at the `idle` with a stop reason, with its tokens, and `steer` (R2). Unit tests: `idle` without a reason, repeated, before the prompt is accepted, an agent that exits in between, a prompt taken into a running turn, a steer when no turn runs
- [X] T010 In `crates/coris_agent/src/driver.rs`, version 2 for built-in agents and version 1 for others; one new start with version 1 when the agent answers 1 (FR-014). Run the tests of `crates/coris_agent/src/driver/tests.rs` over both versions, and add: the new start, a custom agent asked only for version 1, an unsupported version
- [X] T011 A script in `crates/coris_agent/tests/fixtures/acp/` that records the same prompts with each built-in agent over each version (a read, an edit with permission, a command, a sub-agent, a plan, a mode change), and cleans accounts, ids and home paths. Record at the pinned versions with the user's consent, since it uses their plan, and check by search that no e-mail, token or home path is left. *Claude Code recorded 2026-12-23; Codex is left, the user has not agreed to it yet*
  *Accepted as done by the user on 2026-12-25, without a recorded check*
- [X] T012 `crates/coris_agent/tests/acp_versions.rs`: the recordings of both versions become `Conversation`s that are equal but for ids and the agent's own wording (FR-002). *Claude Code passes; the test of Codex is ignored until T011 is done*
  *Accepted as done by the user on 2026-12-25, without a recorded check*
- [X] T013 [P] In `crates/coris_ui/src/mcp_popover.rs` and `crates/coris_ui/src/agent_sessions.rs`, the popover reads the hidden `/mcp` when it opens for a session without the start list (`052`); in `crates/coris_ui/src/mcp_view.rs`, an SSE server names Claude Code as not accepting it (`051`). Window tests: servers with state and number of tools and no names; the text for SSE; the session does not read Running while `/mcp` is read
- [X] T014 Walk through step 8 of `specs/073-background-tasks/quickstart.md` with both real agents and write what differs into `specs/073-background-tasks/research.md`. Do not go on while something of FR-002 differs
  *Accepted as done by the user on 2026-12-25, without a recorded check*

**Checkpoint**: can be merged on its own.

## Phase 3: User Story 1 — See that it runs, and how it ended (P1) 🎯 MVP

**Goal**: card, chip, list and sidebar tell the truth about each task.

**Independent test**: the fake agent sends a command to the background and ends its turn: card and chip
show it running; at its end the card reads "Finished" with its time.

- [X] T015 [US1] Create `crates/coris_agent/src/tasks.rs` with `TaskChange` (`contracts/core-api.md`) and, as `data-model.md` defines them, `BackgroundTask.id`, `BackgroundTask.owner`, `BackgroundTask.name`, `BackgroundTask.kind`, `BackgroundTask.call`, `BackgroundTask.can_stop`, `BackgroundTask.state`, `BackgroundTask.started_at`, `BackgroundTask.ended_at`, `BackgroundTask.reason`, `BackgroundTask.stop_failed`, `BackgroundTask.output`, `TaskState` and `TaskList` (also in `data-model.md`). Unit tests: every arrow of the diagram, an end twice, before the start and for an unknown id, a result after `Ended`, the same command twice, which ended tasks are kept, `Debug` without names or output
- [X] T016 [US1] `data-model.md` `TaskOutput.bytes`, `TaskOutput.cut` and `TaskOutput.shared` with `set`, `push` and `saved` in `crates/coris_agent/src/tasks.rs`. Unit tests: the cut at a line and inside a line longer than the limit, a replaced output, the saved lines and bytes
- [X] T017 [US1] In `crates/coris_agent/src/acp/v2.rs`, `background` lists, terminals and their ends as `TaskChange` (R3, R4), the placeholder dropped (R9). Unit tests: absent and `[]`, another order, `terminal`, `tool_call` with and without `Monitor`, `subagent` left out, a child's list, a command first in the foreground, each row of R4, output that holds the placeholder's words later on
- [X] T018 [US1] `data-model.md` `SessionEvent.Task` in `crates/coris_agent/src/driver.rs`: tasks of a child go to its root, the driver's copy has no output. New steps `Background`, `Output` and `Exit` in `crates/coris_agent/src/testing.rs`; driver tests for US1.1–1.3 and an agent of version 1 that reports none
- [X] T019 [US1] Keep output and the names of tasks out of the protocol log in `crates/coris_agent/src/process.rs`: replaced by their length, over both versions (FR-010, R11). Unit tests
- [X] T020 [P] [US1] `plain_tail` in `crates/coris_terminal/src/lib.rs` (R9). Unit tests: colors, a rewritten progress line, blank lines at the end, wide characters, bytes cut inside a character or an escape sequence
- [X] T021 [US1] The session's `TaskList` in `crates/coris_ui/src/agent_sessions.rs`: changes applied, redraws at most 10 times a second (FR-008), a tick for the times only while a visible task runs
- [X] T022 [US1] Create `crates/coris_ui/src/background_tasks.rs` with the card of `contracts/ui.md` and call it from the tool card in `crates/coris_ui/src/chat.rs`; the card stays in place in later turns, also in a sub-agent's transcript
- [X] T023 [US1] The chip in `crates/coris_ui/src/composer.rs` and the list in `crates/coris_ui/src/background_tasks.rs`: RUNNING, ENDED, a sub-agent's name, one-line names with the whole in the tooltip, the scroll to the card, closing by Esc, × and a click outside
- [X] T024 [P] [US1] Terminal icon, number and tooltip in the session rows of `crates/coris_ui/src/sessions.rs`; the header's count unchanged
- [X] T025 [US1] Tasks in `crates/coris_agent/src/saved.rs` (`data-model.md` `SavedSession.tasks`, `SavedRows.tasks`; R8) and schema 14 with `session_task` in `crates/coris_workspace/src/state.rs` and `crates/coris_workspace/src/session_writer.rs`. Running tasks load as "Stopped when Coris closed" (US3.5). Unit tests: a round trip, a database of schema 13, only changed rows written, output alone at most every 30 s, a deleted session, a workspace saved under a new name
- [X] T026 [US1] View `tasks-running` in `crates/coris_ui/src/visual.rs` and `crates/coris_ui/examples/shot.rs`, compared with cards 1, 2 and 6 of the design
- [X] T027 [US1] Window tests in `crates/coris_ui/src/background_tasks.rs` for US1.1–1.8 and these edge cases: "Ended" with its last line, a rewind past the card, a fork, a monitor, a sub-agent's task, an agent that shares no output

**Checkpoint**: US1 works. Do not release it before US3: tasks still end after 30 quiet minutes.

## Phase 4: User Story 2 — Stop one task (P1)

**Goal**: Stop ends that task and nothing else.

**Independent test**: a turn and two tasks run; Stop on one: the fake agent gets a stop for that one.

- [X] T028 [US2] `stop_task` in `crates/coris_agent/src/acp.rs`, `crates/coris_agent/src/acp/v2.rs` and `crates/coris_agent/src/driver.rs`, with `data-model.md` `Timeouts.task_stop` (R6); the fake agent in `crates/coris_agent/src/testing.rs` records it. Driver tests: one of three stopped 100 times (SC-003), a child's task with the child's session, a refusal, no answer, an end after the time-out, Stop pressed twice, a task that has just ended, Stop of the turn leaving tasks running (US2.4), version 1
- [X] T029 [US2] Stop, "Stopping…" and "Could not be stopped" in card and list, and "The agent ends this itself", in `crates/coris_ui/src/background_tasks.rs`. Window tests for US2.1–2.4

**Checkpoint**: US1 and US2 work.

## Phase 5: User Story 3 — Nothing ends without a word (P1)

**Goal**: Coris ends no task by itself, and says which ones an action ends.

**Independent test**: 31 minutes with a task and no turn: the process runs; the task ends: 30 minutes start.

- [X] T030 [US3] Background items in `IdleClock` of `crates/coris_agent/src/driver.rs`, sub-agents included (R7, FR-005). Driver tests with a short clock: US3.1, two sessions of one agent, "Not known" not holding, an automatic update waiting in `idle_for`
- [X] T031 [US3] `close` in `crates/coris_agent/src/driver.rs` sends `session/close` when offered, and running tasks end as R7 says when Coris ends the session or the process, or the process exits by itself (US3.6). Driver tests: each cause, the other session of the same process going on, an agent without `session/close`
- [X] T032 [P] [US3] `ending` and `EndingTasks` in `crates/coris_agent/src/tasks.rs`. Unit tests: none, 1, 3, 4 names, a name of several lines
- [X] T033 [US3] The texts of `contracts/ui.md`, Questions, in `crates/coris_ui/src/dialog.rs`, and one way in `crates/coris_ui/src/agent_sessions.rs` that asks and then ends a session: End session, Mark as done, Clear, Close, Delete and Open in terminal (R10)
- [X] T034 [US3] Archive and Remove worktree in `crates/coris_ui/src/worktree_run.rs`: tasks named in the question they already have, beside the commands of `065` (FR-007)
- [X] T035 [US3] Quit, Restart to update, Close window and Open another workspace in `crates/coris_ui/src/windows.rs`, with the number of tasks, also without a turn (US3.3)
- [X] T036 [US3] In `crates/coris_ui/src/adapter_updates.rs`, the new version waits for the tasks, also after the user's own Update (US3.4)
- [X] T037 [US3] Window tests in `crates/coris_ui/src/agent_sessions.rs` through every row of R10, each with a task only, a turn only, both and neither: asked once, Cancel changes nothing; and US3.5 and US3.6 on card and list

**Checkpoint**: all P1 stories work; this can ship.

## Phase 6: User Story 5 — The agent goes on by itself (P2)

**Goal**: such work is a turn on screen. Before US4, since it already happens today.

**Independent test**: work starts without a turn: the line, Running, a queued message, and Stop ends it.

- [X] T038 [US5] Turns that are not ours, from the agent's state, in `crates/coris_agent/src/acp/v2.rs` and `crates/coris_agent/src/driver.rs` (R5); the quiet time stays for version 1. Step `SelfTurn` in `crates/coris_agent/src/testing.rs`. Driver tests: a remote turn (`040`), hidden commands making none, a prompt sent just as one starts, Stop, a permission request under each policy of `015`, files joining the review, the idle clock
- [X] T039 [US5] `data-model.md` `Entry.SelfStarted` in `crates/coris_agent/src/conversation.rs` and `crates/coris_agent/src/transcript.rs`. Unit tests: saved and loaded, with and without a reason
- [X] T040 [US5] The line in `crates/coris_ui/src/chat.rs`; Running, queue, no suggestion (`059`) and the notification of `014` in `crates/coris_ui/src/agent_sessions.rs`. Window tests for US5.1–5.5; no notification holds a task's name

**Checkpoint**: US1 to US3 and US5 work.

## Phase 7: User Story 4 — Read the output (P2)

**Goal**: a task's output in a read-only tab that reads like a terminal.

**Independent test**: open a running task's output: it follows; scroll up: it stays; at the end all is there.

- [X] T041 [US4] `Terminal::output`, `feed` and `reset` in `crates/coris_terminal/src/lib.rs` and `crates/coris_terminal/src/process.rs` (R9, `contracts/core-api.md`): the program's part becomes optional. Unit tests: colors, a rewritten line, links and find, the view held when scrolled up, no answer to a query, no clipboard write, every method that does nothing. `crates/coris_terminal/tests/pty.rs` passes unchanged
- [X] T042 [US4] Create `crates/coris_ui/src/task_output.rs` and `CenterTab::TaskOutput` in `crates/coris_ui/src/lib.rs` (`contracts/ui.md`, The output tab): header, following, "Jump to the end", Copy all, Stop, both texts for output that is missing; one tab per task, not restored, closed with its session
- [X] T043 [US4] A read-only pane in `crates/coris_ui/src/terminal_view.rs`: no typing, paste or Run Selected Text; find, copy and links as in a terminal, with paths from the session's folder
- [X] T044 [US4] "Open output" in card and list of `crates/coris_ui/src/background_tasks.rs`, and the view `task-output` in `crates/coris_ui/src/visual.rs` and `crates/coris_ui/examples/shot.rs`, compared with card 3 of the design
- [X] T045 [US4] Window tests in `crates/coris_ui/src/task_output.rs` for US4.1–4.5, a replaced output, the tab of a restored session, and typing that reaches nothing

**Checkpoint**: all stories work.

## Phase 8: Polish

- [X] T046 [P] FR-015: `docs/ARCHITECTURE.md` (the Agents dependency row, both versions and what is announced, tasks, the idle stop, `session/close`, schema 14, `Terminal::output`), and the changes in `specs/027-agent-sessions/spec.md` (User Story 5, scenario 10), `specs/051-mcp-servers/spec.md` and `specs/052-mcp-in-session/spec.md`
- [X] T047 [P] An ignored test in `crates/coris_ui/src/background_tasks.rs` for SC-004, run with `--release`: 10,000 lines a second for a minute, the card on screen and the tab closed; write the numbers into `specs/073-background-tasks/research.md`
- [X] T048 Walk through "By hand" in `specs/073-background-tasks/quickstart.md` with both agents on macOS and on Linux, with SC-002; write the results into `specs/073-background-tasks/research.md`
  *Accepted as done by the user on 2026-12-25, without a recorded check*
- [X] T049 Quality gates of `CLAUDE.md` over the whole workspace (`Cargo.toml`): fmt, clippy, tests; and read the change once for FR-010 (no name or output in a log or a notification) and for accounts in `crates/coris_agent/tests/fixtures/acp/`

## Dependencies

```text
Phase 1 → Phase 2 → US1 ─┬→ US2 ─┐
                         ├→ US3 ─┼→ Phase 8
                         ├→ US5 ─┤
                         └→ US4 ─┘
```

- Phase 2: T003, then T004 and T005; T006 to T009 in order (one file); T010 needs T004 and T009; T011
  needs T010; T012 needs T011; T013 needs T010; T014 last.
- US1: T015 to T019 in order; T021 needs T018; T022 needs T020 and T021; T023 needs T022; T024 and
  T025 need T021; T026 and T027 last.
- US2, US3, US5 and US4 need US1 only. The Stop button of the output tab (T042) needs T028.
- US3: T030, T031; T033 needs T031 and T032; T034 to T036 need T033; T037 last.
- US5: T038 to T040 in order. US4: T041 to T045 in order.
- US1 must not be released without US3.

## Parallel opportunities

- Phase 2: T013 (`coris_ui`) beside T011 and T012, once T010 is done.
- US1: T020 (`coris_terminal`) beside T015 to T019; T024 beside T022 and T023.
- US3: T032 beside T030 and T031.
- US4: T041 (`coris_terminal`) beside US2, US3 or US5.
- Polish: T046 beside T047.
- Stories meet in `driver.rs`, `agent_sessions.rs` and `background_tasks.rs`: go in order, or use
  separate worktrees.

## Implementation strategy

1. **Phase 2 first, as its own pull request.** It carries most of the risk and shows no task. T012 and
   T014 decide whether it goes on.
2. **MVP**: US1, checked on its own. **First release**: US1 to US3 together.
3. Then US5 and US4, each a pull request of its own; T046 describes what has shipped.
4. Scope tests to the crate while working; run the full gates at the end of each phase.
