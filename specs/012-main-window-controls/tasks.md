---
description: "Tasks for 012-main-window-controls (update of 2026-12-18)"
---

# Tasks: Main window controls not covered by other specs

**Input**: `specs/012-main-window-controls/`: `spec.md`, `plan.md`, `research.md` (R1–R8),
`data-model.md`, `contracts/cli-handoff.md`, `contracts/ui.md`, `quickstart.md`

**Tests**: Required. Constitution II asks for core tests in the same change, and SC-003 and SC-006
ask for unit and window tests. Within a story, write each test with or before its code, and make it
pass before ticking the task.

**Organization**: One phase per user story, in priority order (US1 P1, US2 P2, US3 P2, US4 P3). The
stories touch different code and can be built in any order. `plan.md` › Order of work suggests US3
→ US2 → US1 → US4 as the easiest path.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1 … US4 from `spec.md`

---

## Phase 1: Setup

- [X] T001 Create branch `feat/012-main-window-controls` from `main` (CONTRIBUTING.md, Branches), and commit the updated spec and plan documents of `specs/012-main-window-controls/` as `docs(spec): …(012)`

---

## Phase 2: Foundational

No shared prerequisite: each story builds on code that already exists (`027`, `018`, `020`, `004`).

**Checkpoint**: Stories can start.

---

## Phase 3: User Story 1 - See a chat session as its agent's raw CLI (Priority: P1) 🎯 MVP

**Goal**: Selecting the Terminal tab of a chat session runs the agent's CLI on the same conversation. The chat stays locked until the CLI exits, then shows the CLI's turns.

**Independent Test**: Run `quickstart.md` steps 1 and 3. Start a Claude Code chat and send one message, then select Terminal: `claude` resumes the conversation. Chat reads "Continuing in Terminal". Quit the CLI: the chat shows the turns made there.

### Core

- [X] T002 [P] [US1] Add `resume: Option<Vec<String>>` to `CommandSettings`, with serde default, schema and docs, in `crates/coris_settings/src/lib.rs` (`data-model.md` Agent CLI command.`resume`, settings form). Add a test reading `[agents.<id>.cli].resume` from the user layer.
- [X] T003 [US1] Add `resume` to `Command` and implement `AgentDefinition::resume_command(agent_session_id)` in `crates/coris_agent/src/lib.rs` (`data-model.md` Agent CLI command.`resume`).
  - Built-in Claude Code gets `["--resume", "{session}"]` and Codex gets `["resume", "{session}"]` (R1).
  - Add unit tests: built-ins; a user agent; no CLI; no `resume`; an empty id; a `resume` without `{session}` or with it twice (gives `None`).
  - In the same file, implement `cli_launch(info, def, dir_exists) -> CliLaunch` (`data-model.md` CLI launch.`CliLaunch`), the pure choice between resume, a fresh CLI and a shell with its reason. Unit test each row of the `contracts/cli-handoff.md` Fallbacks table, a RUN AS Terminal session, and a running turn (`Wait`).
- [X] T004 [US1] Add `SessionInfo.in_terminal` (`#[serde(skip)]`, `data-model.md` Session hand-off state.`SessionInfo.in_terminal`) in `crates/coris_agent/src/lib.rs`. Add a test that a saved and restored session reads `false`.
- [X] T005 [US1] Implement the driver's `hand_off(session)` in `crates/coris_agent/src/driver.rs` and expose it as `AgentProcess::hand_off(id)` in `crates/coris_agent/src/lib.rs` (R2, `contracts/cli-handoff.md` Sequence steps 2–3).
  - It refuses while a turn runs.
  - It sends `session/close` when the agent offers `close`, else forgets the session locally.
  - It makes the queue, steering, Clear, Edit and fork refuse while the session is handed off.
- [X] T006 [US1] Implement `OpenMode::ReloadFromAgent` in `crates/coris_agent/src/driver.rs`, with `AgentProcess::reload(id)` (R3, `data-model.md` Session hand-off state.`OpenMode::ReloadFromAgent`).
  - It clears the conversation, calls `session/load` with the replay shown, and rebases the mirror.
  - A failed load or a missing `load_session` falls back to the existing `ContextLost` and `CannotResume` paths.
- [X] T007 [US1] Extend the fake agent in `crates/coris_agent/src/testing.rs`: it records `session/close` and replays a scripted history on `session/load`. Add driver tests in `crates/coris_agent/src/driver.rs` (or its test module):
  - hand-off refused during a turn;
  - close sent only when offered;
  - a prompt refused while handed off;
  - reload replacing the entries with the replayed ones, including turns the local copy lacks;
  - reload with no `load_session` giving `CannotResume`;
  - after a reload, the review store's turns still point to the same turns of the replayed conversation, and the Coris-only entries kept by R3 are still there.

### UI

- [X] T008 [US1] Carry `resume` from settings into the agent definition in `user_definition` in `crates/coris_ui/src/agent_sessions.rs`.
- [X] T009 [US1] Add `TerminalTab.bound` (`data-model.md` Terminal tab.`bound`) in `crates/coris_ui/src/terminals.rs`. Implement `open_session_cli(id)` in `crates/coris_ui/src/agent_sessions.rs`:
  - wait for a running turn to end, with "Waiting for the chat's turn to end" shown in the bar;
  - ask `coris_agent::cli_launch` (T003) what to start, never deciding it in the view;
  - for `Resume`: set `in_terminal`, call `hand_off`, and start the command in `workdir.dir()` with the agent's `env` as a bound tab;
  - observe the pane's exit (any code, signal, or chip closed) to clear `in_terminal` and call `reload`.
- [X] T010 [US1] In `crates/coris_ui/src/terminals.rs`, start the selected chat session's CLI when the Terminal tab is selected and the session has no bound tab (FR-002).
  - RUN AS Terminal sessions are unchanged.
  - `+` opens a shell in the selected session's directory, else in today's `start_folder`.
  - Apply the fallbacks of `contracts/cli-handoff.md` as `cli_launch` returns them.
  - Only the action of selecting the Terminal tab starts a CLI, never a render. After the bound CLI exits (its tab removed on a clean exit), the Terminal tab shows "Open <agent> CLI again" (`terminal-reopen`) and starts nothing by itself (`contracts/cli-handoff.md` After exit).
  - The bound chip is first among the session's chips.
- [X] T011 [US1] Draw the right-side slot of the terminal bar (`terminal-legend`) in `crates/coris_ui/src/terminals.rs`: "Same session as Chat, shown as the raw CLI" when the active chip is bound, or the fallback and wait messages (`contracts/ui.md` Terminal bar).
- [X] T012 [US1] Lock the composer in `crates/coris_ui/src/composer.rs` while `in_terminal`: `disabled_reason` returns "Continuing in Terminal", and a `composer-show-terminal` button selects the Terminal tab. Make `send_message` refuse in `crates/coris_ui/src/agent_sessions.rs` (`contracts/ui.md` Composer while in terminal).
- [X] T013 [US1] Add window tests in `crates/coris_ui/src/agent_sessions.rs` (or the crate's window test module) with the fake agent and a fake terminal program:
  - selecting Terminal binds a CLI tab and shows the legend;
  - the composer is locked and sending is refused;
  - an exit unlocks the composer and reloads the replayed history;
  - an agent without `resume` gets a shell and the fallback message;
  - a RUN AS Terminal session shows no legend;
  - after the CLI exits while the Terminal tab stays selected, no second CLI starts and "Open <agent> CLI again" shows.

**Checkpoint**: US1 works with the fake agent. The real-CLI check is T030.

---

## Phase 4: User Story 2 - See which lines the agent added (Priority: P2)

**Goal**: A 3 px green bar on the lines the selected session's agent added or rewrote, following later edits. The path bar shows the legend.

**Independent Test**: Run `quickstart.md` step 4. Let the agent add a function and open the file: every line has the bar. Type above it: the bars move. Change a marked line: its bar goes.

- [X] T014 [US2] Implement `ReviewStore::agent_lines(path, current) -> Vec<Range<usize>>` in `crates/coris_agent/src/review.rs` with `coris_git::diff_texts` (R5, `data-model.md` Agent-added lines.`ReviewStore::agent_lines`).
  - Add unit tests:
    - one turn;
    - two turns on one file;
    - a rejected hunk;
    - a user edit inside a marked line;
    - lines inserted above;
    - a created file;
    - a deleted file;
    - an agent rewrite of a user-changed line;
    - path matching as given and canonical.
- [X] T015 [US2] Add a gutter decoration collection per open doc in `crates/coris_ui/src/editor.rs` (gpui-kit `GutterDecoration`, width `theme::AGENT_LINE_BAR_WIDTH`, color `theme::SUCCESS`, R6). Add `Editors::set_agent_lines(doc, rows)`, which replaces the collection's ranges.
- [X] T016 [US2] In `crates/coris_ui/src/lib.rs`, recompute agent lines for open docs on the background executor, keeping only the latest result per doc. Trigger it on:
  - `EditorsEvent::Edited`;
  - a doc reloaded from disk (`Editors::reload`, which goes through `set_value`/`replace_all` and may not emit `Edited`) or written through by the agent;
  - `AgentSessionsEvent::FileChanged`, keep and reject;
  - a change of the selected session (`AgentSessions::selected`).

  With no selected session there are no rows (spec Assumptions).
- [X] T017 [US2] Add `FileView.agent_legend`, filled in `Shell::file_view_of` (`crates/coris_ui/src/lib.rs`). Draw "Green bar: lines the agent added" (`path-bar-agent-legend`) after the spacer in the path bar in `crates/coris_ui/src/editor.rs`, only when rows exist (FR-007, `contracts/ui.md` Path bar legend).
- [X] T018 [US2] Add window tests in `crates/coris_ui/src/editor.rs` tests:
  - recorded edits mark the right rows and show the legend;
  - typing above shifts the rows;
  - editing a marked row removes its mark;
  - rejecting a hunk removes its rows;
  - reloading the doc after a change on disk keeps only the rows whose text still matches;
  - deselecting the session clears the rows and the legend.

**Checkpoint**: US2 works independently.

---

## Phase 5: User Story 3 - The file tab shows the file's git status (Priority: P2)

**Goal**: Each file tab shows the git status letter of its file, in the Changes tab's color, updated with the Changes tab.

**Independent Test**: Run `quickstart.md` step 5. Edit and save a tracked file: `M` in `warning`. Commit it: no letter.

- [X] T019 [P] [US3] Implement `RepoStatus::kind_of(rel_path) -> Option<ChangeKind>` in `crates/coris_git/src/lib.rs` (R7, `data-model.md` File tab status.`RepoStatus::kind_of`). Add tests for modified, added, untracked, renamed (new path), deleted, conflicted, and unchanged files.
- [X] T020 [US3] Add `GitPanel::change_of(abs_path)` in `crates/coris_ui/src/git_panel.rs`. It finds the `RepoBlock` whose root holds the path and asks `kind_of`.
- [X] T021 [US3] Add `TabInfo.change` (`data-model.md` File tab status.`change`) in `crates/coris_ui/src/editor.rs`. Fill it in `Shell::file_tabs` in `crates/coris_ui/src/lib.rs`. Make sure tabs re-render when the git panel's status changes: observe the `GitPanel` entity if the existing notify does not reach the tab strip.
- [X] T022 [US3] Draw the letter (`tab-status-{id}`) after the label, before the unsaved dot, in `file_tab` in `crates/coris_ui/src/chat.rs`, using `coris_git::status_letter` and `git_panel::kind_color` (`contracts/ui.md` File tab).
- [X] T023 [US3] Add a window test in `crates/coris_ui/src/chat.rs` tests (or the git panel tests) in a temporary repository:
  - a changed file's tab shows `M`;
  - after a commit and a status reload, the letter is gone;
  - an untracked file shows `U`;
  - a file outside a repository shows nothing.

**Checkpoint**: US3 works independently.

---

## Phase 6: User Story 4 - Pick the agent in the composer (Priority: P3)

**Goal**: The composer's agent control opens the agent menu. Picking another agent opens a New session draft with that agent and the moved text.

**Independent Test**: Run `quickstart.md` step 6. In a Claude Code session with a draft, pick Codex: a New session draft with Codex holds the text, and the old session is unchanged.

- [X] T024 [P] [US4] Add `open_agent_settings` in `crates/coris_ui/src/settings_view.rs`, and make New session's "Add Agent…" in `crates/coris_ui/src/new_session.rs` open `SettingsSection::Agents`.
- [X] T025 [US4] Extend `open_draft` in `crates/coris_ui/src/agent_sessions.rs` and `NewSession::new` in `crates/coris_ui/src/new_session.rs` to accept a preselected agent and a moved draft: text, attachments, token kinds (`data-model.md` Composer agent menu, moving a draft).
- [X] T026 [US4] Add `ComposerMenu::Agent` (`data-model.md` Composer agent menu.`ComposerMenu::Agent`) and the agent menu in `crates/coris_ui/src/composer.rs` (`contracts/ui.md` Composer agent menu). Base it on `new_session::agent_cards`:
  - 260 wide, an AGENT heading, 32-high rows;
  - a check on the session's agent;
  - "chat + terminal", "chat" or "terminal" under each name;
  - missing agents dimmed and not pickable;
  - "Add Agent…" after a divider;
  - Esc or a click outside closes it.

  Make `composer-agent` clickable except in a side chat.
- [X] T027 [US4] On picking another found agent, move the session's draft into a new draft through T025 and clear the old composer, in `crates/coris_ui/src/composer.rs` / `crates/coris_ui/src/agent_sessions.rs` (FR-011). Picking the session's own agent closes the menu.
- [X] T028 [US4] Add window tests in `crates/coris_ui/src/agent_sessions.rs` window tests (where the session helpers live):
  - the menu opens and closes (Esc, outside click);
  - a missing agent cannot be picked;
  - picking another agent opens a draft with that agent, the text and the attachments, and leaves the old session's state and conversation unchanged with nothing sent;
  - "Add Agent…" opens Settings at Agents.

**Checkpoint**: All four stories work.

---

## Phase 7: Polish & Cross-Cutting

- [X] T029 [P] Update `docs/ARCHITECTURE.md` › Agents: the **Terminal** bullet gets the hand-off (resume command, close, lock, reload from the agent), and **Review after the write** gets the agent-line bar computed from the review store.
- [ ] T030 Walk through `quickstart.md` steps 1–3 with the real Claude Code and Codex CLIs. If `codex resume <id>` does not open the ACP session (R1), remove Codex's built-in `resume` in `crates/coris_agent/src/lib.rs` and add a row to the spec's Deviations.
- [X] T031 [P] Update the deviation rows that wait for `012`:
  - `specs/018-editor/spec.md` (status letter, Green bar legend);
  - `specs/010-search/spec.md` (status letter);
  - `specs/020-terminal/spec.md` ("Same session as Chat");
  - `specs/019-lsp/spec.md` (bar "Not drawn").
- [X] T032 Compare the terminal bar, the path bar legend, the bar, the tab letter and the agent menu with `Main.dc.html` @ `7c0beff` at 1440×900 (SC-005), using `cargo run -p coris_ui --features visual-test --example shot`. Record any difference in the spec's Deviations table.
  *Accepted as done by the user on 2026-12-25, without a recorded check*
- [X] T033 Run the quality gates: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`. Then set the spec's **Status** to Implemented, with any step still open named.

---

## Dependencies & Execution Order

- **Setup (T001)** comes before everything else.
- **US1**:
  - T002 ∥ T003 → T004 → T005 → T006 → T007.
  - T008 needs T002 and T003.
  - T009 needs T005, T006 and T008, then T010 → T011 → T012 → T013.
- **US2**: T014 → T015 → T016 → T017 → T018.
- **US3**: T019 → T020 → T021 → T022 → T023.
- **US4**: T024 ∥ T025 → T026 → T027 → T028.
- **Between stories**:
  - No story depends on another.
  - US1 and US4 both edit `composer.rs` and `agent_sessions.rs`, so do them one after the other, not in parallel.
  - US2 and US3 both edit `editor.rs` and `lib.rs`; the same applies.
- **Polish**: T029, T031 ∥ any time after their story; T030 after US1; T032 and T033 last.

## Parallel examples

- **US1**: T002 (`coris_settings`) ∥ T003 (`coris_agent/lib.rs`).
- **Across stories**: T014 (`coris_agent/review.rs`) ∥ T019 (`coris_git`) ∥ T024 (`settings_view.rs`), as all three are core or isolated files.
- **Polish**: T029 ∥ T031 (docs only).

## Implementation strategy

1. **MVP**: Setup, then US1. This is the design's missing promise of the Terminal tab and the fallback when an adapter lacks a feature. Check it with T030 before moving on.
2. **Then US3**: small, and asked for in two specs' deviations.
3. **Then US2**: needs care with the background recompute.
4. **Then US4.**
5. **Finish with the Polish phase.** Each story is shippable alone; commit per story as `feat(<scope>): … (012)`.
