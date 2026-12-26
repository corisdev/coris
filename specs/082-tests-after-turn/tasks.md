# Tasks: Run tests after the agent's turn

**Input**: `specs/082-tests-after-turn/` (`plan.md`, `spec.md`, `research.md`, `data-model.md`, `contracts/`, `quickstart.md`)

**Tests**: required by the constitution (II), FR-014 and FR-015. Every task ships its tests in the same change. The gates use the fake agent and a fake `cargo` only.

**Format**: `- [ ] T### [P?] [US?] description (paths)`. `[P]` = different files, no dependency on an unfinished task.

## Phase 1: Foundational

- [x] T001 [P] The table `tests_after_turn`, reading and saving, and its rows that go with the trust in `crates/coris_workspace/src/state.rs` (`data-model.md` "Choice"; FR-002). Tests: an older database, a folder below, trust given again
- [x] T002 [P] `Choice`, `Base`, `picks_after`, `package_names`, `command_after` in new `crates/coris_project/src/testing/after_turn.rs` (`data-model.md` "Files"; FR-004, FR-006, FR-013). Tests in `after_turn/tests.rs`: written, new, gone, ignored, written since; packages in packages, a file in none, All Tests
- [x] T003 `Turns` in `after_turn.rs` (`data-model.md` "Turns", each row; FR-003, FR-007, FR-013). Tests: each row, three working copies, two sessions in one (depends on T002)
- [x] T004 [P] `TestsLine` in new `crates/coris_agent/src/tests_line.rs`; `Entry::Tests`, `Update::Tests`, `show_tests` in `conversation.rs`, `driver.rs`; the export in `transcript.rs`; Compare in `attempts.rs` (`data-model.md` "The line"; FR-008, FR-010, FR-011). Tests: the words of each state, in place, as saved, no part of a prompt

## Phase 2: User Story 2 — Turn it on, knowing what it does (P1)

**Goal**: on only after the dialog. **Independent test**: a trusted folder: the dialog names command and risk, Cancel leaves it off; without trust it cannot be on.

- [x] T005 [US2] The choice, the dialog and trust in new `crates/coris_ui/src/after_turn.rs`, `dialog.rs` (US2.2 to 2.4; FR-001) (depends on T001, T002)
- [x] T006 [US2] The folder row's menu and the eye in `tests_panel.rs` (`contracts/ui.md` "The Tests view"; US2.1, 2.5). Window tests in new `after_turn/tests.rs`: the independent test, trust taken and given, a saved choice, another copy (depends on T005)
- [x] T007 [US2] The command in `palette.rs`, `keymap_view.rs`, `after_turn.rs` (spec "Commands"). Window test: one folder, two folders (depends on T005)

## Phase 3: User Story 1 — Know after each turn whether tests pass (P1)

**Goal**: the line under the turn. **Independent test**: a fake agent breaks a test: the tests of that package run once, the line says so, the agent receives nothing.

- [x] T008 [US1] Starting a run apart from telling why not, the note of its row, failures to a given session in `testing.rs` (research R7; FR-005). Tests of `077` stay green (depends on T003)
- [x] T009 [US1] The ends of turns, reading files, `look`, starting, the end of a run, 10 minutes in `after_turn.rs`, `agent_sessions.rs` (research R3, R4, R6, R9; US1.1, 1.6; FR-001, FR-003, FR-009). Window tests: the independent test, a command that writes, an ignored file, nothing changed, a turn stopped, a queue, sub-agents, off, not trusted, a repository that asks (depends on T004, T005, T008)
- [x] T010 [US1] The line in new `tests_line.rs`, `chat.rs` (`contracts/ui.md` "The line"; US1.2 to 1.4; FR-008 to FR-010). Window tests: each action, no actions after a later run, "Send failures" sends nothing (depends on T009)
- [x] T011 [US1] The row in `sessions.rs` (US1.5). Window test: testing, failed, a later run passes, the next turn (depends on T009)

**Checkpoint**: User Stories 1 and 2 ship together.

## Phase 4: User Story 3 — Several agents at once (P2)

**Goal**: one run at a time. **Independent test**: three sessions end together: one run goes on, two wait, each gets its own result.

- [x] T012 [US3] Waiting, Run Now, Cancel, a new turn, one copy for two sessions, a run of the user, a closed session in `after_turn.rs` (US3.1, 3.2; FR-007; edge cases). Window tests: the independent test and each of these (depends on T010)
- [x] T013 [US3] Compare in `compare_view.rs` (US3.3). Window test: the counts of an attempt (depends on T009)

## Phase 5: Polish

- [x] T014 [P] Documents (FR-016): specs `077`, `066`, `docs/ARCHITECTURE.md`, the site's page on tests
- [x] T015 The view `after-turn` in `visual.rs`, `examples/shot.rs`; each card compared with the design (depends on T012)
- [x] T016 The gates (SC-001), and with `--features visual-test`
- [ ] T017 By hand with a real agent: `quickstart.md` "By hand" (SC-002, SC-004, SC-006)

## Dependencies

T001, T002 → T005 → T006, T007. T002 → T003 → T008 → T009 → T010, T011, T013 → T012. T004 → T009. T014 stands beside them.

## Implementation strategy

Phases 1 to 3 are the first version. Phase 4 follows in the same change: sessions run in parallel today, and T003 already keeps the order.
