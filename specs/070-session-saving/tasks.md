# Tasks: Session saving that never gets in the way

**Input**: `specs/070-session-saving/` (`plan.md`, `spec.md`, `research.md`, `data-model.md`, `contracts/session-saving.md`, `quickstart.md`)

**Tests**: required by the constitution (II) and FR-011. Every task that adds core behavior ships its tests in the same change; interactive UI gets GPUI window tests with the fake agent. Test names and expectations are in quickstart §2.

**Format**: `- [ ] T### [P?] [US?] description (paths)`. `[P]` = different files, no dependency on an unfinished task. The workspace builds and its tests pass after every task.

## Phase 1: Setup — measure today's code

- [X] T001 Add the ignored release test `saving_time` in new `crates/coris_ui/src/agent_sessions/saving_tests.rs` (declared `#[cfg(test)]` in `crates/coris_ui/src/agent_sessions.rs`): a `StateStore` on disk and made-up sessions of 0.6, 3.2 and 9.7 MB, one of them with an Earlier attempt of several MB; it prints each measure of the table in quickstart §1. It must time the save through the window's own calls, so that the same test runs before and after
- [X] T002 Run it on today's code and write the "Before" column, with the machine, in `specs/070-session-saving/quickstart.md`. If the numbers differ much from the spec's Assumptions, say so there; SC-001 and SC-002 keep their limits (depends on T001)

## Phase 2: Foundational (blocks every user story)

The core can store and load the new form; the window still saves the old way.

- [X] T003 [P] Schema 13 in `crates/coris_workspace/src/state.rs`: `session_head`, `session_entry`, `session_file` (data-model "Tables"); `journal_mode=WAL`, `wal_autocheckpoint=0` and `wal_checkpoint(TRUNCATE)` in `open`, not for a read-only database (research R6); `in_memory` on a shared `vfs=memdb` name (research R5); `copy_workspace` and `forget_workspace` cover all four session tables. Tests: schema 11 and 12 databases with sessions open at 13 with their rows unchanged; two in-memory stores do not see each other; copy and forget; a newer database opens read-only and stays unchanged
- [X] T004 `SessionWriter`, `Job`, `SessionRows`, `Done` in new `crates/coris_workspace/src/session_writer.rs`, `StateStore::session_writer` in `crates/coris_workspace/src/state.rs`, `SessionMissing` in `StateError`, exports in `crates/coris_workspace/src/lib.rs` (contract "`coris_workspace::session_writer`"; research R5, R6): the ordered queue, the lazy connection, partial saves in one `BEGIN IMMEDIATE` transaction, whole saves in batches of about 1 MB with the head and the deletion of the old row last (research R7), no write for an unchanged head without parts, deletion from all four tables. Tests: each guarantee of the contract; quickstart's `coris_workspace` table except the killed process (T017), schema and copy (T003) (depends on T003)
- [X] T005 [P] The saved form of one entry (research R3) in `crates/coris_agent/src/conversation.rs`, used by `cancel_pending` where it applies and by `SavedSession::from_live` in `crates/coris_agent/src/saved.rs`; the existing tests of both pass unchanged
- [X] T006 Marks in `crates/coris_agent/src/conversation.rs` (data-model.md `Conversation.unsaved`; `mirror`, new `clear`) and `crates/coris_agent/src/review.rs` (data-model.md `ReviewStore.unsaved`; `record`, `keep`, `reject`, `undo`), both skipped by serde and ignored by `==`; taking marked parts, and building a `ReviewStore` from file rows and the turn order. Tests: each method marks only its own part; a cut forgets later marks; a file whose changes are gone is taken as a deletion (depends on T005)
- [X] T007 `SaveState`, `Collected`, `SessionSave`, `SavedRows` and `SavedSession::from_rows` in `crates/coris_agent/src/saved.rs`, exports in `crates/coris_agent/src/lib.rs` (contract "`coris_agent::saved`"; data-model.md `Head.version`, `Head.entries`, `Head.turns`, `SaveState.form`, `SaveState.taking`, `SaveState.writing`; research R4, R9). A path that is not UTF-8 is an error, not a panic. Tests: quickstart's `coris_agent` table except the interrupted turn (T014), above all the fixed-seed series of changes against a whole save (FR-011), and the no-environment and no-image-bytes tests on the new form (FR-010) (depends on T006)

**Checkpoint**: the core saves parts and loads them back equal to a whole save.

## Phase 3: User Story 1 — Work stays smooth with long sessions (P1) 🎯 MVP

**Goal**: the window saves only what changed, off its thread.

**Independent test**: with a session of about 10 MB, end a turn and rename the session while typing; `saving_time` stays under 2 ms at a time and the rename writes less than 100 KB.

- [X] T008 [US1] Switch the window to the new form, in one change: `SessionView.save: SaveState` and `AgentSessions` collecting sessions and deletions instead of `take_dirty`; `reset_transcript` uses `Conversation::clear`; the save loop in `Shell::schedule_save` with `collect` steps of 1 ms, one session per step, `run` on the background executor, then `take_done` (plan "The save loop"; research R4, R8: 1 s); `flush_sessions` in the order of plan "Flush"; `StateStore::load_sessions` returns `StoredSession` and `restore_sessions` parses each session once; `StateStore::save_session` and `delete_session` go. In `crates/coris_ui/src/agent_sessions.rs`, `crates/coris_ui/src/lib.rs`, `crates/coris_workspace/src/state.rs`, and the tests in `crates/coris_ui/src/workspace_actions.rs` and `crates/coris_ui/src/windows.rs` that use the old calls. All existing session tests pass
- [X] T009 [US1] Window tests in `crates/coris_ui/src/agent_sessions/saving_tests.rs`: a rename and a new turn write only the head and the new entries (US1.2, US1.3); several sessions whose turns end together are all saved (US1.4); Clear leaves no old entry in the saved copy; a side chat is not saved, and is once it is kept as a session (`029`) (depends on T008)
- [X] T010 [US1] A session placed in the middle marks the sessions after it, so the saved order is the shown one, in `crates/coris_ui/src/agent_sessions/checkpoints.rs`. Window test: a fork between two sessions keeps its place after a restart (depends on T008)
- [X] T011 [US1] Run `saving_time` and fill the "After" rows for a turn's end and a rename in `specs/070-session-saving/quickstart.md`. If one large Earlier attempt passes 2 ms, make `Restore.dropped` in `crates/coris_agent/src/conversation.rs` an `Arc` and measure again (plan "Risks") (depends on T008)

**Checkpoint**: saving no longer holds the interface; still only at a turn's end.

## Phase 4: User Story 2 — A crash costs seconds, not the turn (P1)

**Goal**: a running turn is saved every second or so, and reads well after a crash.

**Independent test**: stream for a minute with the fake agent, kill the process, start again: the chat is at most 5 s behind.

- [X] T012 [US2] `SessionEvent::Conversation`, `FileChanged`, `Usage`, `Modes` and `Config` mark their session in `crates/coris_ui/src/agent_sessions.rs`; side chats, resolvers and drafts stay unmarked (research R8)
- [X] T013 [US2] Window tests in `crates/coris_ui/src/agent_sessions/saving_tests.rs`: a turn is in the database before it ends, no more than once a second (US2.1, FR-003); one long message is saved while it grows; an agent waiting for a permission causes no write (US2.5) (depends on T012)
- [X] T014 [US2] `from_rows` adds the missing `TurnSummary` of an interrupted turn with changes in `crates/coris_agent/src/saved.rs`; `from_json` does not (research R10). Test: quickstart's "Interrupted turn with changes"
- [X] T015 [US2] Window test in `crates/coris_ui/src/agent_sessions/saving_tests.rs`: sessions loaded from a copy of the database taken mid-turn read Idle with cancelled tools, offer Keep and Reject, and the fake agent received nothing (US2.2, US2.3); the next turn's changes stay apart from the interrupted one's (depends on T012, T014)
- [X] T016 [US2] Run `saving_time` with a turn streaming and note the longest hold in `specs/070-session-saving/quickstart.md` (depends on T012)
- [X] T017 [P] [US2] New `crates/coris_workspace/tests/kill.rs`: a child process of the test binary saves in a loop and is killed at varying moments, 20 times; each time the database passes `integrity_check` and every session loads whole (US2.4, FR-005)

**Checkpoint**: a killed Coris comes back with the turn.

## Phase 5: User Story 3 — Nothing is lost on the way out (P1)

**Goal**: quit, close, switch, delete, rename and failures keep what the user left.

**Independent test**: end a turn and quit at once, 50 times: the last message is there each time.

- [X] T018 [US3] Failures in `crates/coris_ui/src/agent_sessions.rs` and `crates/coris_ui/src/lib.rs` (research R9): the message shown once until a save works; a failed session tried again at its next change and at quit; a failed deletion kept for the next save; `SessionMissing` makes the next save whole and shows nothing. Window tests with refused writes: US3.4
- [X] T019 [US3] `stop_agents` in `crates/coris_ui/src/agent_sessions.rs` marks every session except those in the old form with no change (research R7). Window tests: quit, close window and open another workspace right after a turn, 50 times (US3.1, SC-004); an unchanged session writes nothing at quit (depends on T018)
- [X] T020 [US3] Window tests in `crates/coris_ui/src/agent_sessions/saving_tests.rs` and `crates/coris_ui/src/workspace_actions.rs`: a session deleted during a save stays deleted (US3.2); Save Workspace As and Add Folder during a save leave the newest content under the new name (US3.3, FR-007); after a copy that failed, the next save repairs the new name; two windows save at once (depends on T018)

**Checkpoint**: every way out keeps the last change.

## Phase 6: User Story 4 — Existing sessions keep working (P1)

**Goal**: an update loses nothing and slows nothing.

**Independent test**: open a copy of a v0.1.0-alpha.20 database with sessions in every state and compare each one.

- [X] T021 [P] [US4] A fixture in new `crates/coris_workspace/tests/fixtures/state-alpha20.sql`, written with the code of tag `v0.1.0-alpha.20` (schema 11, sessions of versions 1 and 2, in every state, with review, comments, queue, flags, and one unreadable), with made-up names and paths only
- [X] T022 [US4] Window tests in `crates/coris_ui/src/agent_sessions/saving_tests.rs` on that fixture: every session lists and reads the same, the unreadable one is reported and its row unchanged (US4.1, US4.3); opening and quitting without a change converts nothing (US4.2); after a change the old row is gone and the session reads the same (FR-009) (depends on T019, T021)
- [X] T023 [US4] Run `saving_time` for the first save of an old session, both quits and showing a restored session; fill the remaining "After" rows in `specs/070-session-saving/quickstart.md` (SC-001, SC-006, SC-007) (depends on T019)

**Checkpoint**: safe to update.

## Phase 7: Polish

- [X] T024 [P] `docs/ARCHITECTURE.md` (FR-012): the `coris_workspace` and `coris_agent` rows, "Session state" in Dependencies, the paragraph on `StateStore` in Workspace (a second connection per window, WAL, the new tables), "Saved sessions" in Agents (when, where, both forms)
- [X] T025 [P] The deviation "Saving" in `specs/027-agent-sessions/spec.md` points to this spec (FR-012)
- [X] T026 Quality gates: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`
- [X] T027 Manual walk-through of quickstart §3 on macOS, results written in `specs/070-session-saving/quickstart.md`: the alpha.20 copy (SC-005), 20 kills of a real turn (SC-003), typing while turns end, going back to alpha.20 (US4.4). Say plainly what was not walked through (depends on T026)
  *Accepted as done by the user on 2026-12-25, without a recorded check*

## Dependencies

- T001 → T002, before any other change.
- T003 → T004. T005 → T006 → T007. The two chains can run side by side.
- T008 needs T004 and T007; it blocks every later task except T014 (T007), T017 (T004), T021, T025.
- US2 needs US1. US3 needs US1 only. US4 needs T019.
- `agent_sessions.rs` and `saving_tests.rs` are shared by the stories: tasks on them run one after another.

## Parallel examples

- Phase 2: T003 and T005 together, then T004 beside T006 and T007.
- US1: nothing beside T008; then T010 beside T009.
- US2: T014 and T017 beside T012.
- US3: none; its tasks share files.
- US4: T021 any time after T002.
- Polish: T024 and T025.

## Implementation strategy

1. **MVP: phases 1 to 3.** The stutter is gone, measured. Do not release it alone: failures are only as well handled as today until T018, and quitting may convert old sessions until T019.
2. Phase 4 adds saving during a turn, phase 5 the ways out, phase 6 proves the update.
3. All four stories are P1: release them together.
