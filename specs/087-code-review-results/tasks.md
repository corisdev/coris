# Tasks: Code review results

**Input**: `specs/087-code-review-results/` (`plan.md`, `spec.md`, `research.md`, `data-model.md`, `contracts/wire.md`, `contracts/core-api.md`, `contracts/ui.md`, `quickstart.md`)

**Tests**: required by the constitution (II), FR-012 and FR-013. Every task ships its tests in the same change. The gates use the fake agent only. Interactive UI gets GPUI window tests.

**Format**: `- [ ] T### [P?] [US?] description (paths)`. `[P]` = different files, no dependency on an unfinished task.

## Phase 1: Setup

- [X] T001 [P] `CLAUDE_CODE_REPORT_FINDINGS=1` in `Spawn::environment` of `crates/coris_agent/src/process.rs`, for `claude-code` only and before the entry's own `env` (research R1). Tests: set for Claude Code, not for Codex or a custom agent; the entry's `env` wins
- [X] T002 [P] `blob_id` in `crates/coris_git/src/repo.rs`, exported from `lib.rs`, no type of `git2` in it (research R5; `contracts/core-api.md`). Tests: the ids `git hash-object` gives for an empty text and for one with `\r\n`

## Phase 2: Foundational (blocks every story)

- [X] T003 New `crates/coris_agent/src/findings.rs` with its line in `lib.rs`: `CodeReview`, `Finding`, `Level`, `Outcome`, `ReviewEnd`, `Anchor`, `FindingRef`, `read` and `review_command`. Limits and fallbacks as defined in `data-model.md` "Saved with the transcript" and "Reading": `CodeReview.findings`, `CodeReview.unreadable`, `CodeReview.level`, `Finding.file`, `Finding.line`, `Finding.title`, `Finding.text`, `Finding.scenario`, `Finding.level`, `Finding.outcome`. Tests in new `findings/tests.rs`: every field missing, wrong and unknown; 300 entries; long texts cut at a character; none readable gives none; an empty list is a list; order by level, then the agent's (US1.2; FR-001, FR-007)
- [X] T004 `findings_call` and `report` in `ToolCallFields` of `crates/coris_agent/src/conversation.rs`, set by `tool_fields` in `crates/coris_agent/src/acp/v1.rs` (name in `name` or `_meta`) and `acp/v2.rs` (`name`); the tool's name stands in one place (`contracts/wire.md`; FR-002). Tests: each row of the table of steps, over both versions; another tool with a `findings` input is not a findings call (depends on T003)
- [X] T005 `Entry::CodeReview` in `crates/coris_agent/src/conversation.rs`: joined by call id, put in the call's place when it completes, later updates ignored, a failed call stays a tool call; a second list in a turn as defined in `data-model.md` "A second list in one turn" (`Finding.id`); a subagent's list stands in the session's transcript; `CodeReview.call`, `CodeReview.at` and `CodeReview.command`. The new arm in `transcript.rs` (Markdown for Copy and export) and in every other `match` on `Entry`. Tests: both columns of `contracts/wire.md` end in the same entry; no card from the first message; outcomes taken and ids kept; prose, and prose with a JSON block, give no card (US6.1) (depends on T004)
- [X] T006 Places in new `crates/coris_agent/src/findings/place.rs`: resolving `Finding.path` against the working copy, then the top of its repository, through the driver's `contained`; `Finding.anchor` and `Finding.blob` when the list arrives; `place` with the table of research R5, all as defined in `data-model.md` "Saved with the transcript" and "Place now". Called by `crates/coris_agent/src/driver.rs` before the entry is made (research R6; FR-008, FR-010). Tests: each row of that table; a block there twice; a copy elsewhere; `\r\n`; the first and last line; absolute paths, `..`, a link out, a folder, a subfolder of the repository; no anchor and another blob id is `Unclear` (SC-005) (depends on T002, T005)
- [X] T007 A step `Findings` for the fake agent in `crates/coris_agent/src/testing.rs`, and over version 2 in `testing/wire_v2.rs`: the messages of `contracts/wire.md`, with `outcome`, a failed call and a subagent as options. Test: a driver turn over each version gives the same entry (depends on T005)
- [X] T008 Ignored test `code_review_hands_its_findings_over` in `crates/coris_agent/tests/acp_versions.rs`: a temporary repository with one planted mistake and `commit.gpgsign` off, `/code-review low` over both versions, one card each; a third run with the variable at `0` in the entry's `env` gives none (research R1, "not tried"). Uses the plan of whoever runs it: run it once here, before any UI (depends on T001, T006)

**Checkpoint**: a real review becomes an entry. If T008 fails, stop: only User Story 6 is left and the spec waits.

## Phase 3: User Story 1 — Read the findings at a glance (P1) 🎯 MVP

**Goal**: one card in place of a page of text.

**Independent test**: the fake agent hands over four findings with three levels: one card with counts and rows, most severe first; a click on a row opens its explanation, one on its place opens the file at the line.

- [X] T009 [US1] A review that ends without a list, in `crates/coris_agent/src/conversation.rs`: `CodeReview.ended` as defined in `data-model.md` "Saved with the transcript", at the turn's end after `Stopped` or a failure, on a card of its own when the turn handed none over; none after a normal end (research R7). Tests: stopped and failed with and without a list; a turn that is no review; a normal end in words (US1.7)
- [X] T010 [P] [US1] `summary` and `first_rows` in `crates/coris_agent/src/findings.rs` (`data-model.md` "The card's counts"; US1.6). Tests: one and several, zeros left out, every important one with at least six, dismissed last (depends on T003)
- [X] T011 [US1] New `crates/coris_ui/src/review_card.rs`, called from `entry_element` of `crates/coris_ui/src/chat.rs`: title, counts, rows, open row, none, left out, "Show n more", the card without a list and its "Run again" (`contracts/ui.md` "Card"; design cards 1, 2, 8, 9; plan's `safe` Markdown from `plan_card.rs`; FR-003, FR-007). A place opens through `open_file_at`; without `Finding.path` it is no link. Rows over the first ones are built only when shown. Window tests with the fake agent: none, four and thirty; the independent test; "Show 24 more" keeps the position; "Run again" fills an empty message box, sends nothing, and is disabled over a draft; the plain "Stopped" line is not drawn as well (US1.1 to 1.7) (depends on T007, T009, T010)
- [X] T012 [US1] Narrow chat and long texts in `crates/coris_ui/src/review_card.rs`: under 360 px, path cut at its start with a tooltip, an open finding wraps; names for screen readers; level in words (design card 12; FR-011). Window tests: at 340 px; a row's name (depends on T011)
- [X] T013 [P] [US1] Saving in `crates/coris_agent/src/saved.rs`: the entry there and back; a session from before still reads (US1.8; FR-009). Window test in `crates/coris_ui/src/review_card_tests.rs`: closed and opened again, the card is there (depends on T006)

**Checkpoint**: US1 works alone. It ships together with US2.

## Phase 4: User Story 2 — Hand findings back to the agent (P1)

**Goal**: one press instead of copying text.

**Independent test**: "Fix This" sends one message with that finding only. While the agent works a second press queues, and removing the message opens the finding again.

The states are built whole here, as a finding needs a true state once its turn has ended.

- [X] T014 [US2] `Findings` with `FixRun`, `dismiss`, `undo_dismiss`, `begin` and `end`, and `states` in `crates/coris_agent/src/findings.rs`: `Findings.dismissed`, `Findings.runs`, `FixRun.differs` and `FixRun.last` as defined in `data-model.md` "Saved in the session's head", and the rules of "State of a finding" (FR-005, FR-006). Tests: each row, and the order of the rules; reject all, undo and Keep through `ReviewStore`; a queued message edited and removed; a run that never ended; a card that is gone (depends on T003)
- [X] T015 [US2] `OutgoingMessage.findings` in `crates/coris_agent/src/compose.rs` as defined in `data-model.md` "Saved in the session's head", and `message` in `findings.rs` with the text of `contracts/wire.md` "What a fix sends". Tests: one, several, moved, unclear, without a line; exactly the chosen ones (SC-003); a queued message whose text is edited keeps its findings (depends on T006, T014)
- [X] T016 [US2] The turn of a fix in `crates/coris_agent/src/driver.rs`: `begin_turn` keeps the texts of the findings' files, `end_turn` compares and emits `SessionEvent::FixEnded` before `TurnEnded`; also for a steered message; none for a message that never went out (research R3; plan "A turn that fixes"). Tests with the fake agent in `driver/tests.rs`: an edit by a tool, a file written behind Coris's back, another file, no edit, stopped, failed (depends on T007, T015)
- [X] T017 [US2] `Findings` of a session in `crates/coris_ui/src/agent_sessions.rs` and in the head in `crates/coris_agent/src/saved.rs`: `fix_findings` through `send_message`, `dismiss_findings`, `undo_dismiss`; `begin` at `TurnStarted`; Clear and the copy before it; what a fork takes, in `agent_sessions/checkpoints.rs`; states kept with the view and made again only when something they rest on changed (plan "One source for a state"; FR-004, FR-009). Tests: saved and read again; a session from before; Clear, fork, restore of a checkpoint; an error on sending leaves the finding as it was (depends on T013, T016)
- [X] T018 [US2] Fix This, ticks, Select important, the foot, Dismiss and Undo, and the states Queued with Show, Fixing and Dismissed in `crates/coris_ui/src/review_card.rs` (`contracts/ui.md` "Card"; design cards 3, 4; US2.1 to 2.6; SC-002). Window tests: the independent test; two ticked go out as one message; nothing is ticked at first; a queued, fixing or dismissed one cannot be; a draft stays; Dismiss sends nothing (depends on T011, T017)
- [X] T019 [US2] Keys in the context `CodeReview` in `crates/coris_ui/src/review_card.rs`, and their entries in `keymap_view.rs` if the others of the chat are there (`contracts/ui.md` "Keys"; FR-011). Window tests: every key; Esc with and without ticks; none of them acts while the message box has the focus (depends on T018)

**Checkpoint**: US1 and US2 can ship. A finding that was fixed shows its true state, without Review yet.

## Phase 5: User Story 3 — See what became of each finding (P2)

**Goal**: from a finding to what the agent changed for it.

**Independent test**: the fake agent edits the file of one finding and not of the other: "Changed +4 −1" and "Could not fix" with its last line. Reject the edit: the first is Open again.

- [X] T020 [US3] The states after a turn in `crates/coris_ui/src/review_card.rs`: Changed, File changed, No edit, Could not fix, Open with its reason, each with its buttons; the header counts them (`contracts/ui.md`, table of states; US3.1 to 3.3, 3.6). Window tests: the independent test; a file written behind Coris's back; a permission that waits stays Fixing (depends on T018)
- [X] T021 [US3] Review in `crates/coris_ui/src/review_diff.rs`: opens at the first change of that turn in the file, and a change of a fix has the line "For: …" (`contracts/ui.md` "Diffs"; design card 7; US3.4, 3.5). Window tests: opens at the right one of several; Reject, Undo and Keep change the card; two findings of one file (depends on T020)

**Checkpoint**: US3 works on top of US2.

## Phase 6: User Story 5 — When the code moves on (P2)

Before User Story 4, since a finding stands in the diff where its line is now.

**Goal**: no finding points at a wrong line.

**Independent test**: five lines put above one finding, the lines of another and the file of a third deleted: "was line 42", "these lines are gone", "the file is gone".

- [X] T022 [US5] Places of a session in `crates/coris_ui/src/agent_sessions.rs`: worked out off the interface's thread at the events of plan "Places", an open editor's text before the disk's; T015's message uses them. Window tests: an unsaved edit in an open editor, a save, an edit by the agent, a change on disk (depends on T017)
- [X] T023 [US5] The card in `crates/coris_ui/src/review_card.rs`: the texts of research R5, "The code has changed since this review" with Review again, only Dismiss without a file, the older card folded to one line (`contracts/ui.md` "Card"; design card 10; US5.1 to 5.5; FR-003). Window tests: the independent test; a fix of a moved finding says so; Review again sends nothing; a second review folds the first and changes none of its states (depends on T020, T022)

**Checkpoint**: US5 works without the diffs.

## Phase 7: User Story 4 — Findings beside the code (P2)

**Goal**: answer a finding where the code is.

**Independent test**: Review diff with one finding and one comment on neighbouring lines: each has its own edge, icon and name; Fix This works from there.

- [X] T024 [US4] Findings in `CommentRows` and `under` of `crates/coris_ui/src/diff_comments.rs`: which ones, where, open or folded, in the rows' signature; without a line above the file's first change (`contracts/ui.md` "Diffs"; design card 6; US4.1, 4.2, 4.5). Window tests: the independent test in Review diff and in a Changes diff; two at one line; a dismissed one and one of another session are not there (depends on T021, T022)
- [X] T025 [US4] Fix This, Comment and Dismiss there in `crates/coris_ui/src/diff_comments.rs`, and Show in Diff in `review_card.rs`, also from "File changed" (US4.3, 4.4). Window tests: each button; Show in Diff on a line in the diff, and on one in none (depends on T024)
- [X] T026 [US4] Walk Through: `walk` in `crates/coris_agent/src/findings.rs`, the button in `crates/coris_ui/src/review_card.rs`, "1 of 3" with Previous and Next in `crates/coris_ui/src/diff_comments.rs` (`contracts/ui.md` "Card" and "Diffs"; US4.6 to 4.8). Not in the design yet: look in `../shoal-design` for it first, else build it from the parts of card 6. Tests: the order, without dismissed ones and those in no diff. Window tests: over two files and back; the ends; fixed and dismissed on the way; disabled with none in the diff (depends on T025)

**Checkpoint**: every story but the last is built.

## Phase 8: User Story 6 — Agents that answer in words (P3)

**Goal**: nothing is lost against today.

**Independent test**: the fake agent answers a review command with prose that names files and lines: an ordinary message, no card.

- [X] T027 [US6] Window test of it in `crates/coris_ui/src/review_card.rs`, with the diff open: no card and no marks (US6.1). The core half is in T005 (depends on T024)

## Phase 9: Polish

- [X] T028 [P] `docs/ARCHITECTURE.md`: "Code review results" after "Plan review", with the variable and why states are worked out; `specs/030-agent-review/spec.md`: findings also stand in the diff (FR-014)
- [X] T029 [P] `site/content/docs/agents/review.mdx`: the card, what "Changed" and "File changed" do not say, that the review now runs in the session and fills its context, and the way to turn that off as T008 found it (FR-014; research R1)
- [X] T030 Views `findings` and `findings=<state>` in `crates/coris_ui/src/visual.rs`, listed in `crates/coris_ui/examples/shot.rs`; compare with `CodeReview.dc.html` cards 1 to 12, in the default theme and Just Black, as Coris has no light one (depends on T026)
- [X] T031 [P] A window test of 200 findings in `crates/coris_ui/src/review_card.rs`: only the shown rows are built, and states are not worked out again on a redraw (SC-004) (depends on T023)
- [ ] T032 The check by hand of `quickstart.md` with Claude Code and Codex (depends on T026)
- [X] T033 Quality gates: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (SC-001)

## Dependencies

- T003 → T004 → T005 → T006 → T008; T007 after T005.
- US1 needs the foundation. US2 needs US1's card (T011) and T013. US3 needs T018. US5 needs T017 and T020. US4 needs T021 and T022. US6 needs T024.
- `review_card.rs` is edited by T011, T012, T018, T019, T020, T023, T025, T026, T027 and T031, `findings.rs` by T003, T010, T014, T015 and T026, `agent_sessions.rs` by T017 and T022, `saved.rs` by T013 and T017, `diff_comments.rs` by T024, T025 and T026: never two at the same time.

## Parallel examples

- Setup: T001 (`process.rs`) with T002 (`coris_git`), both beside T003.
- Foundation: T007 (`testing.rs`) beside T006 (`place.rs`, `driver.rs`).
- US1: T010 (`findings.rs`) with T013 (`saved.rs`), while T009 is built.
- US2 and US5: T022 (`agent_sessions.rs`) beside T019 and T020 (`review_card.rs`).
- Polish: T028 with T029.

## Implementation strategy

1. Foundation up to T008: the real agent decides whether the rest is worth building.
2. US1, the MVP, then US2. They ship together (spec, Assumptions).
3. US3, US5, US4, each a release of its own if wanted. US6 is a test.

The gates of T033 run at the end of every story, not only at the end.
