# Tasks: Split work between sessions

**Input**: `specs/090-split-work/` (`plan.md`, `spec.md`, `research.md`, `data-model.md`, `contracts/`, `quickstart.md`)

**Tests**: required by the constitution (II), FR-020 and FR-021. Every task ships its tests in the same change. The gates use the fake agent only.

**Format**: `- [ ] T### [P?] [US?] description (paths)`. `[P]` = different files, no dependency on an unfinished task.

## Phase 1: Foundational

- [x] T001 [P] The action `session_split` and `SessionInfo.mode` as an upper bound in `crates/coris_agent/src/permissions.rs`, `lib.rs` (`data-model.md` "Settings", "A part"; FR-003, FR-008). Tests: `allow` by hand, each mode, each pair of modes
- [x] T002 `Proposal`, `Draft`, `Split`, `PartState`, `Results` and their words in new `crates/coris_agent/src/split.rs` (`data-model.md`, all fields and limits; FR-004, FR-005, FR-011, FR-012). Tests in `split/tests.rs`: each row of the state table, due, changes, the text of the results
- [x] T003 `split_work` in `between/tools.rs`; `SessionCall::Split`, `How::Split`, `Why::{NotPossible, Closed}` and who may propose in `between.rs` (`contracts/core-api.md`; FR-001, FR-002, FR-005, FR-006). Tests: every mode, a part, an attempt, the count, an open split, denied in this turn (depends on T001, T002)
- [x] T004 `SessionInfo.{split, part}`, `OutgoingMessage.{proposed_by, results}` in `lib.rs`, `compose.rs`, `queue.rs`, `conversation.rs`, `saved.rs`, `transcript.rs` (FR-013, FR-017). Tests: there and back, a card and a running split after a restart, no steer and no edit, the prompt as it is (depends on T002)
- [x] T005 [P] The log without a part's prompt in `process.rs`, `driver.rs` (FR-018). Test: the lines of a turn (depends on T004)

## Phase 2: User Story 1 — Approve a split (P1)

**Goal**: one decision starts the parts. **Independent test**: three proposed in Auto, one agent changed, one part removed, "Start 2 Sessions": two sessions, two branches, the prompts as shown.

- [x] T006 [US1] Ground before the card, start after the press, the answer in new `crates/coris_ui/src/agent_sessions/split.rs`, `agent_sessions.rs`, `agent_sessions/between.rs` (US1.1, 1.3 to 1.5, 1.9; FR-002, FR-007, FR-008) (depends on T003, T004)
- [x] T007 [US1] One question for the setup of several worktrees in `worktree_run.rs` (edge case; FR-007). Window test: two parts, one dialog, both set up (depends on T006)
- [x] T008 [US1] The card and the steps in new `crates/coris_ui/src/split_view.rs`, `session_messages.rs` (`contracts/ui.md` "The card", "Steps"; US1.1, 1.2, 1.6, 1.7; FR-022). Window tests in new `agent_sessions/split_tests.rs`: the independent test, Deny, every mode, an early Enter, a problem, no repository, the dialog elsewhere (depends on T006)

## Phase 3: User Story 2 — Get the results back (P1)

**Goal**: one message, once. **Independent test**: two parts end at different times: nothing after the first, one message after the second, one turn.

- [x] T009 [US2] When results go, git, the message, "Send Results Now" in `agent_sessions/split.rs` (US2.1, 2.2, 2.4 to 2.7; FR-010 to FR-015). Window tests: the independent test, busy, a part that waits, early, written to again, out of the queue (depends on T008)
- [x] T010 [US2] The results and the prompt of a part in `split_view.rs`, `chat.rs`, `composer.rs` (`contracts/ui.md` "Results", "A part"; US2.3, 3.4). Window tests: marked, links, Review Changes, the whole answer (depends on T009)

## Phase 4: User Story 3 — See and stop the whole split (P1)

**Goal**: the parts under their lead, one action for all. **Independent test**: three running parts under the lead's row; "Stop All Parts" ends the turns, leaves the worktrees and sends nothing.

- [x] T011 [US3] The group in `sessions.rs` with fold, states, "Try Again" (`contracts/ui.md` "Sessions"; US3.1, 1.9). Window tests: order, fold with a part that needs the user (depends on T006)
- [x] T012 [US3] The line over the message box and Stop All Parts in `split_view.rs`, `agent_sessions/split.rs` (US3.2, 3.3, 3.5; FR-009, FR-016). Window tests: the independent test, a part still set up, a part's permission (depends on T009)
- [x] T013 [US3] Archive Parts… and the question for a lead with parts at work in `dialog.rs`, `split_view.rs`, `worktree_run.rs` (US3.6; FR-015). Window tests: merged, not merged, uncommitted; the lead archived (depends on T012)
- [x] T014 [US3] The commands in `session_menu.rs`, `menus.rs`, `crates/coris_workspace/src/menu.rs` (spec "Commands"). Window test: each place (depends on T013)

**Checkpoint**: User Stories 1 to 3 ship together.

## Phase 5: User Story 4 — Go on after a restart (P2)

- [x] T015 [US4] The split, its line and an open card after a restart in `split_view.rs`, `agent_sessions/split.rs` (US4.1 to 4.3; FR-017). Window test: the independent test (depends on T012)

## Phase 6: Polish

- [x] T016 [P] Settings › Permissions in `permissions_view.rs`. Window test: Ask and Deny only
- [x] T017 [P] Documents (FR-023): specs `015`, `027`, `065`, `066`, `089`, `docs/ARCHITECTURE.md`, the site's pages on chat, permissions and privacy
- [x] T018 The view `split` in `visual.rs`, `examples/shot.rs`; each card compared with the design (depends on T015)
- [x] T019 The gates (SC-001), and with `--features visual-test`
- [ ] T020 By hand with real agents: `quickstart.md` "By hand" (SC-005, SC-006)

## Dependencies

T001, T002 → T003, T004 → T006 → T008 → T009 → T010, T012 → T013 → T014, T015. T005, T007, T011, T016 and T017 stand beside them.

## Implementation strategy

Phases 1 to 4 are the first version: no story of the three is safe without the others. Phase 5 follows in the same change, as the saved states are there.
