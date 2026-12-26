# Tasks: Pull request status

**Input**: `specs/074-pull-request-status/` (`plan.md`, `spec.md`, `research.md`, `data-model.md`, `contracts/`, `quickstart.md`)

**Tests**: required by the constitution (II), FR-012, FR-014 and FR-021. Every task ships its tests in the same change. The gates use the stand-in for `gh` only: no network, no login.

**Format**: `- [ ] T### [P?] [US?] description (paths)`. `[P]` = different files, no dependency on an unfinished task.

**While working**: nothing that changes GitHub is run against a real repository, except by the user in T031.

## Phase 1: Setup

- [x] T001 The stand-in `crates/coris_git/tests/fixtures/gh`: writes down arguments, environment, folder and input, answers from files, can hang; `serde_json` in `crates/coris_git/Cargo.toml`. Used by T002

## Phase 2: Foundational

- [x] T002 The process in new `crates/coris_git/src/github/gh.rs`: `contracts/gh.md` "Reading the answer", research R1, R2 (FR-001, FR-003). Tests: each row; environment and folder; 20 s; no token in arguments (depends on T001)
- [x] T003 `place`, `Place` in new `crates/coris_git/src/github.rs`: `Place.repo`, `.branch`, `.tip`, `.pushed` as in `data-model.md` "In memory" (research R3, R4). Tests: upstream of another name, no upstream, never pushed, detached, worktree, GitLab, Enterprise Server
- [x] T004 `PullRequest`, `Check`, `Review`, `Merging`, `Mark`, `Trouble` in `github.rs`; find and read in new `crates/coris_git/src/github/query.rs`: each field and both tables of `data-model.md` "In memory" (research R4, R8, R9; US1.7; FR-014). Tests: `quickstart.md` "Core" rows 2 to 4; an unknown word (depends on T002, T003)
- [x] T005 [P] `Schedule` in new `crates/coris_git/src/github/schedule.rs` (research R10; SC-001, SC-003). Tests: the table; ten sessions for an hour
- [x] T006 [P] `git.pull_request.status` in `crates/coris_settings/src/lib.rs`, user only, on by default; `hint_closed`, schema 18, in `crates/coris_workspace/src/state.rs` (`data-model.md` "Saved for the computer"). Tests: a folder's file cannot set it; a version 17 database
- [x] T007 The reader of all windows in new `crates/coris_ui/src/github.rs`: which places, one request at a time for a host, ref changes every 15 s, off with the setting (FR-004, FR-005, FR-006; SC-005). Window tests: untrusted, Done and switched off run nothing; two windows, one read; a push reads at once (depends on T004, T005, T006)

## Phase 3: User Story 1 — How the pull request stands (P1)

**Goal**: a look at the session tells it. **Independent test**: one failed and seven passed checks: "#128" with the failed mark, the failed check first in the popover.

- [x] T008 [P] [US1] The codicons `git-pull-request`, `git-pull-request-draft`, `git-pull-request-closed` in `assets/icons/codicons/`, `assets/icons/README.md`, `crates/coris_ui/src/icons/mod.rs`
- [x] T009 [US1] The chip in new `crates/coris_ui/src/github/chip.rs`, `chat.rs`, `sessions.rs`: `contracts/ui.md` "Chip" (US1.1, 1.2, 1.5). Window tests: each mark, none, the row, the name for a screen reader (depends on T007, T008)
- [x] T010 [US1] The popover in new `crates/coris_ui/src/github/popover.rs`: `contracts/ui.md` "Popover" (US1.3, 1.4). Window tests: the independent test; the passed ones open; "Check now"; Tab and Esc (depends on T009)

## Phase 4: User Story 6 — Set it up, or leave it (P2)

**Independent test**: without `gh` the hint shows; closed, it stays away after a restart.

- [x] T011 [US6] The hint, "Open terminal" with the command typed and not run, the grey chip in new `crates/coris_ui/src/github/bars.rs`, `terminal_commands.rs`; the switch in `git_settings_view.rs` (US6.1 to 6.5; FR-013). Window tests: each scenario; nothing was run in the terminal (depends on T010)

**Checkpoint**: US1 and US6 ship together.

## Phase 5: User Story 2 — A failed check to the agent (P1)

**Independent test**: "Add to message" puts sentence and log in the message box; the fake agent got nothing before Enter.

- [x] T012 [P] [US2] The end of a log in new `crates/coris_git/src/github/log.rs` (research R5). Tests: later steps, colours, times, a line of 1 MB, no step known, `gh` before and after 2.97 (depends on T002)
- [x] T013 [P] [US2] `AttachmentSource::Text` in `crates/coris_agent/src/compose.rs`, `saved.rs`, `transcript.rs`: `AttachmentSource::Text.content` as in `data-model.md` "Saved with the session"; `check_message` in new `crates/coris_agent/src/pull_request.rs` (US2.1, 2.4; FR-008, FR-009). Tests: with and without embedded context, there and back, no log, a check of another service (depends on T004)
- [x] T014 [US2] "Add to message" and the attachment's chip in `popover.rs`, `composer.rs` (US2.1 to 2.5; FR-007). Window tests: the independent test; a draft stays; the exact text; ×; the agent works (depends on T010, T012, T013)

## Phase 6: User Story 3 — Review comments to the agent (P2)

**Independent test**: two of three ticked: the message box holds those two.

- [x] T015 [US3] `threads` in `query.rs`, `thread_quotes` in `pull_request.rs` (US3.1, 3.5, 3.6; FR-009). Tests: resolved ones out, replies, order of files, bots, an outdated line (depends on T013)
- [x] T016 [US3] The list in new `crates/coris_ui/src/github/comments.rs` (US3.1 to 3.6). Window tests: the independent test; a place that is there, moved, gone (depends on T010, T015)

## Phase 7: User Story 4 — Be told, and finish (P2)

**Independent test**: running to failed in the background: one notification; merged: Archive is offered and nothing removed.

- [x] T017 [US4] `SavedPullRequest`, `told`, `PrLine`, `Entry::PullRequest` in `pull_request.rs`, `conversation.rs`, `saved.rs`, `transcript.rs`; `note` in `driver.rs` (`data-model.md` "Saved with the session", "What is told"; research R13). Tests: each row, once; a start; a new commit; an older session without the field (depends on T004)
- [x] T018 [P] [US4] `left_over`, and `-D` for a squashed branch in `crates/coris_git/src/repo.rs` (research R12). Tests: squash, commits after, the commit not here
- [x] T019 [US4] Notifications with `notifications.pull_request` in `coris_settings`, `general_view.rs`; the merged line, the bar, "Merged in #n" in `bars.rs`, `worktree_run.rs`, `dialog.rs` (US4.1 to 4.6). Window tests: the independent test; commits left over; `sessions.remove_after_merge` removes nothing because of this (depends on T011, T017, T018)

**Checkpoint**: US1 to US4 and US6 can ship. Coris only reads until here.

## Phase 8: User Story 7 — Merge when ready (P2)

**Independent test**: a pull request that waits for two checks: the dialog names both, Cancel sends nothing, the press sends one request, "On" only after the read says so.

- [x] T020 [US7] `row`, `ask`, `Question::press`, `Change` in new `crates/coris_git/src/github/merge.rs`: both tables of `data-model.md` "The switch"; the five requests in `gh.rs` (research R6, R7; FR-002, FR-016 to FR-021). Tests: both tables; the list of `contracts/gh.md` is all there is; no request names a branch to delete (depends on T004)
- [x] T021 [US7] The switch's row in new `switches.rs` (US7.1, 7.5, 7.6, 7.8 to 7.11, 7.13). Window tests: each state; dimmed and reached with Tab; an answer that was lost is not sent again (depends on T010, T020)
- [x] T022 [US7] The two dialogs in new `crates/coris_ui/src/github/merge_dialogs.rs` (US7.2 to 7.4, 7.7; `contracts/ui.md` "Dialogs"). Window tests: by keyboard with the focus on Cancel; Cancel sends nothing; became ready; the head moved; one method; a queue; two windows (depends on T021)
- [x] T023 [P] [US7] `merge_keeping_conflicts` in `repo.rs`; "Open Merge Editor" in `git_panel.rs`, `popover.rs` (research R14). Tests: conflicts stay, uncommitted changes refuse; window test: it asks (depends on T021)
- [x] T024 [US7] Merged by GitHub also while Coris was closed, turned off with who or why, need you, the archive dialog's line in `bars.rs`, `agent_sessions.rs`, `worktree_run.rs` (US7.10, 7.12). Window tests: each (depends on T019, T021)

## Phase 9: User Story 5 — Let the agent keep fixing (P3)

**Independent test**: three failures with different errors: three messages, each after the turn and all checks have ended; no fourth.

- [x] T025 [US5] `Fixing`, `fix_message`, the sameness of errors in `pull_request.rs`; `OutgoingMessage.fixing` in `compose.rs`, `queue.rs`, `saved.rs` (`data-model.md` "In memory: `Fixing`"; research R11; FR-010 to FR-012). Tests: the table as it stands; no text of people in a message; a cancelled check (depends on T013, T017)
- [x] T026 [US5] The switch and its tries in new `crates/coris_ui/src/github/fixing.rs`, `popover.rs`, `chat.rs` (US5.1 to 5.8). Window tests: the independent test; a draft, a permission, a queue hold it; the turn stopped; two sessions on one branch; a restart; the mode still asks for the push (depends on T014, T024, T025)

## Phase 10: User Story 8 — Both switches on (P3)

**Independent test**: one switch, then the other, in both orders: the second asks, Cancel leaves it off.

- [x] T027 [US8] The question, the sentence in the merge dialog, the yellow line, the order in the chat in `merge_dialogs.rs`, `popover.rs` (US8.1 to 8.5). Window tests: both orders; tries used up counts once (depends on T022, T026)

## Phase 11: Polish

- [x] T028 [P] Documents: `docs/ARCHITECTURE.md` (`gh` as an optional tool, what it is run for and when: FR-015), specs 014, 023, 026, 027 (FR-018), 028, 065, the site's git, agents, privacy and planned pages
- [x] T029 The ignored test `crates/coris_git/tests/github_live.rs`, run once here, reading only; views `pr[=…]` in `visual.rs` and `examples/shot.rs`, compared with cards 1 to 14 (depends on T027)
- [x] T030 The gates: `fmt`, `clippy`, `test` for the workspace (depends on all)
- [ ] T031 By hand, by the user: `quickstart.md` 1 to 8, 5 to 8 in a repository made for it

## Dependencies

T001 → T002 → T004 → T007 → T009 → T010 → T011. US2, US3 and US4 follow T010 and can go beside each other. US7 needs T010 and T004, its T024 also US4. US5 needs US2, US4 and T024. US8 needs US5 and US7.

**Beside each other**: T005, T006 and T008 at any time before T007 and T009; T012, T013 and T018 are in different files.

## Strategy

The first part worth having is US1 with US6 (T001 to T011). T019 is a good place to stop and ship: until there Coris changes nothing on GitHub. US7 before US5, since the merge is asked for
each time and US5 acts alone.
