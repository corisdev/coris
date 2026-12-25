# Tasks: One task, several agents, and Compare (066)

**Input**: [plan.md](./plan.md), [research.md](./research.md), [data-model.md](./data-model.md),
[quickstart.md](./quickstart.md)

## Phase 1: Foundational

- [x] T001 [P] `coris_agent::attempts`: `AttemptOf`, letters, `attempt_branches` (R1), `working_secs`, `tokens_text`, `test_counts`, `is_test_command`, `last_agent_test`, `FileSize`, `file_rows`, `changes_text`; tests
- [x] T002 `SessionInfo.attempt` (serde default), `StartSession.attempt`, `AgentSessions::set_attempt`

## Phase 2: User Story 1 — Start the same task with two agents (P1)

- [x] T003 [US1] New session: "+ agent" (disabled with its tooltip in the folder itself), attempt pickers with ×, "<N> attempts, one worktree each", "Start both" / "Start all"
- [x] T004 [US1] `Shell::start_attempts`: worktrees from one base, base commit read, setup and first message each; failures in toasts (R2)
- [x] T005 [US1] Sessions: attempts together under "▾ <title>", Compare once two have changes, rows "<letter> · <agent>" and the branch. Window tests

## Phase 3: User Story 2 — Compare attempts and keep one (P1)

- [x] T006 [US2] `CenterTab::Compare` and `compare_view`: columns (Changes, Tests, Time, Tokens, Keep disabled while running), files table, three-way view with the pair picker, reload when an attempt's turn ends (R5, R6)
- [x] T007 [US2] Keep: attempt cleared, the others archived (branch kept, dirty worktree kept, runs stopped), the kept worktree's changes opened (R7). Window test

## Phase 4: Polish

- [x] T008 `docs/ARCHITECTURE.md`
- [x] T009 Quality gates
- [x] T010 Attempt rows' state as the design words it ("Done · 4m", "1 test failed" in red) when idle; running and waiting keep the usual state
- [x] T012 A failed attempt shows its reason in its own row under the group (US1.6), dismissed with ×

## Phase 5: User Story 2 — what is left (P1)

Planned 2026-12-25 ([plan.md](./plan.md), “Status and what is left”). T011 and T013 keep their
numbers from the first round; the order to work in is the order below.

**Goal**: Keep opens Review diff, Compare follows its attempts while they work, and a file opens in
aligned, colored panes that scroll as one.

**Independent test**: with two attempts, open Compare and a file, and let A run another turn that
edits it: Keep A is disabled, the size and the view follow the edit, the rows stay level. When the
turn ends, Keep A opens A's Review diff.

### Keep opens Review diff (R7)

- [x] T011 [US2] In `keep_only` of `crates/coris_ui/src/compare_view.rs`, open the kept session with `Shell::open_review`; call `open_kept_changes` only when `review.changes()` is empty. Window tests there: Keep after the agent edited a file and after it committed (the Review diff tab is active and lists the change), and Keep with an empty review (Changes open)

### Compare follows its attempts (R8)

- [x] T014 [US2] In `crates/coris_ui/src/compare_view.rs`, let one read run at a time (`data-model.md` `CompareTab.reading`, `CompareTab.again`), match its results to columns by session id, and keep the pair by session id (`data-model.md` `CompareTab.pair`), closing the file view when one of the pair left the group. Window test: with three attempts and C picked, archiving B leaves the pair A and C
- [x] T015 [US2] In `on_agent_event` of `crates/coris_ui/src/agent_sessions.rs`, read Compare again on every `StateChanged` of a member, a turn's start included, and on `FileChanged` of a path inside a member's worktree (after T014). Window tests in `crates/coris_ui/src/compare_view.rs`: Keep A is disabled while A runs another turn and enabled after it; a file A edits changes its size before the turn ends

### The three-way view (R6)

- [x] T016 [P] [US2] `Layout::of_chunks` in `crates/coris_git/src/merge.rs` (`data-model.md`, “Layout::of_chunks”); tests in `crates/coris_git/src/merge/tests.rs`: unchanged lines share a row in all three versions after a change on one side, on both sides alike and on both sides differently, and with an empty version
- [x] T017 [P] [US2] Move `PaneView`, `Padding` and the scroll following of `crates/coris_ui/src/merge_view.rs` to a new `crates/coris_ui/src/synced_panes.rs` (`data-model.md` `SyncedPanes`), registered in `crates/coris_ui/src/lib.rs`; no change in behavior: the window tests of `merge_view.rs` pass unedited
- [x] T013 [US2] New `crates/coris_ui/src/compare_file.rs`, registered in `crates/coris_ui/src/lib.rs`: `CompareFile` with read-only Base, A and B panes on `SyncedPanes` and `Layout::of_chunks`, the change tint and the overview ruler's ticks, LF texts, “Not in this version”, and the reason when a file cannot be shown (`data-model.md` `CompareFile.read`, `CompareFile.panes`) (after T016, T017). Window tests there: a clicked file has level rows and tints, scrolling one pane moves the others, a file new in A, a binary file
- [x] T018 [US2] In `crates/coris_ui/src/compare_view.rs`, show `CompareFile` in place of the `ThreeWay` text panes and remove what that leaves unused; read its texts again with the columns, leaving the view alone when they are the same and keeping the scroll offset when they are not (after T013, T015). Window test: an edit by A during its turn shows in the open view at the same offset

## Phase 6: Polish of what is left

- [x] T019 Update the `066` paragraph of `docs/ARCHITECTURE.md` (Keep opens Review diff, the aligned view, when Compare reads again) and name `synced_panes` where the merge editor's panes are described
- [x] T020 Quality gates of `CLAUDE.md`: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`
- [x] T021 Walk the “By hand” steps of `specs/066-parallel-attempts/quickstart.md` in the app and compare with `Checkpoints.dc.html` card 6
  *Accepted as done by the user on 2026-12-25, without a recorded check*

## Dependencies and order

- Phases 1–4 are done; User Story 1 has nothing left.
- T011 stands alone. T014 → T015. T016 and T017 → T013. T013 and T015 → T018. Then T019 → T020 → T021.
- **Parallel**: T016 (`coris_git`) and T017 (`merge_view.rs`, `synced_panes.rs`) touch different
  files, and neither waits for T011, T014 or T015. T011, T014, T015 and T018 share
  `compare_view.rs`, so they go one after another.

## Implementation strategy

T011, T014 and T015 first: small, and they fix what Keep does wrong today; they can ship without the
rest. The three-way view (T016, T017, T013, T018) is a second increment. Run the gates (T020) before
each one ships.
