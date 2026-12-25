# Tasks: Plan review

**Input**: `specs/069-plan-review/` (`plan.md`, `spec.md`, `research.md`, `data-model.md`, `contracts/`, `quickstart.md`)

**Tests**: required by the constitution (II) and FR-017. Every task that adds core behavior ships its tests in the same change; interactive UI gets GPUI window tests with the fake agent, in new `crates/coris_ui/src/plan_tests.rs`. What each test covers is in quickstart §2.

**Format**: `- [ ] T### [P?] [US?] description (paths)`. `[P]` = different files, no dependency on an unfinished task. The workspace builds and its tests pass after every task.

**Order of the stories**: US5 comes before US4 (both P2), so that comments are saved from the start (plan, "Order of work").

## Phase 1: Setup — confirm what the agents send

- [X] T001 Run Claude Code and Codex once each in a scratch repository, approving and refusing a plan, and fill the table of quickstart §1 in `specs/069-plan-review/quickstart.md`: the request's kind, input and options, `plan_update` before and after the answer (Coris must announce `plan` for this run: a local change, not kept), the mode reported, how the turn ends. To see the messages, add each agent as an agent whose command is a small script, kept outside the repository, that runs the adapter and copies its stdin and stdout to a file; delete the script and the files afterwards. Copy nothing private from the run. Where something differs from research R0, correct `specs/069-plan-review/research.md` first and stop if R1, R3 or R4 no longer holds. Needs both agents signed in: if one is not, ask the user and leave this task open

## Phase 2: Foundational (blocks every user story)

A plan request becomes an entry of its own, answered by the user only. The window still draws it as the permission card of today.

- [X] T002 [P] `Step::PlanText`, `Step::ask_plan` (also without a plan, as EnterPlanMode), `claude_plan_options`, `codex_plan_options` and a turn that ends as cancelled after the refusal, in `crates/coris_agent/src/testing.rs` (contract core-api "`coris_agent::testing`"; option ids, labels and kinds from research R0 as corrected by T001)
- [X] T003 `PermissionKind::Plan` in `crates/coris_agent/src/conversation.rs`, set for `switch_mode` before the "has a diff" rule in `crates/coris_agent/src/acp.rs`, and treated as `Other` in `crates/coris_agent/src/permissions.rs` (research R1); every match on the kind in `crates/coris_agent` and `crates/coris_ui` handles it. Tests: FR-007 (the same title with another kind is no plan request); no rule and no mode allows it, all Deny refuses it (FR-002)
- [X] T004 `PlanReview`, `PlanState` and `title`/`body` in new `crates/coris_agent/src/plan.rs`, `Entry::PlanReview` and the joining of text and request in `crates/coris_agent/src/conversation.rs`, exports in `crates/coris_agent/src/lib.rs` (research R2, R3; contract core-api "`Conversation`"; data-model.md `PlanReview.at`, `PlanReview.agent_id`, `PlanReview.text`, `PlanReview.request`, `PlanReview.answered_at` and its table of states). `waiting_plan`, `newest_plan`, `is_plan_call`, and the existing accessors, `cancel_pending` and `to_saved` cover plan requests. `crates/coris_agent/src/transcript.rs`, `crates/coris_agent/src/saved.rs` and `crates/coris_ui/src/{chat,agent_sessions,split}.rs` handle the new entry; the chat draws its request with the present permission card. Tests: US6.2 in both orders, US6.3, the approved text sent again, every state, a second request while one waits (depends on T003)
- [X] T005 In `crates/coris_agent/src/acp.rs`: announce the `plan` capability, `Update::PlanText`, the plan's text read from the request (`rawInput.plan`, else the text content; blank is none), and `PlanRemoved` with its id (research R1, R3; data-model.md `Update.PlanText`, `PlanRemoved.id`). Tests: FR-013, the to-do list as `items` beside a plan and `plan_removed` for either id (depends on T004)
- [X] T006 Plan requests in `crates/coris_agent/src/driver.rs`: a request with text becomes a plan entry; one refused by Coris, from a sub-agent or without text stays `Entry::Permission`; `decide` with `Option<String>` here and in `crates/coris_agent/src/process.rs` and its callers in `crates/coris_ui/src/agent_sessions.rs`; plan text counts as content of a remote turn, and `RemoteQuiet` waits while a request is pending (research R1, R5; contract core-api "`AgentProcess`"). Tests in `crates/coris_agent/src/driver/tests.rs`: with everything allowed the plan still waits (US2.4), a read-only session refuses it, `None` reads `ChangesAsked`, stop and agent exit read `NotAnswered`, a remote turn outlives 120 s of reading (depends on T002, T005)

**Checkpoint**: a plan is one entry, kept and answered correctly; the window looks as before.

## Phase 3: User Story 1 — Read the plan and approve it (P1) 🎯 MVP with US2

**Goal**: the whole plan is in the chat and the main button is the most careful choice.

**Independent test**: the fake agent sends a 46-line plan with four choices, auto first: the card shows the plan and its main button answers with the choice that asks for edits.

- [X] T007 [P] [US1] `Care`, `Choice`, `Choices` and `choices` in `crates/coris_agent/src/plan.rs` (research R4; contract core-api). Tests: the table of FR-004 and SC-002 with both agents' lists in every order, unknown choices, a negated label, one choice, no refusing choice
- [X] T008 [P] [US1] `Part`, `parts`, `drawn_lines` and `head` in new `crates/coris_agent/src/plan/parts.rs`, with `markdown` 1.0 pinned in `Cargo.toml` and used in `crates/coris_agent/Cargo.toml` (research R7; data-model.md `Part.kind`, `Part.range`, `Part.source`, `Part.depth`, `Part.marker`). Tests: nested lists, fences, tables, each character in one part, a parser panic falls back to one part
- [X] T009 [US1] The card in new `crates/coris_ui/src/plan_card.rs`, called from `crates/coris_ui/src/chat.rs` in place of the permission card, tokens in `crates/coris_ui/src/theme.rs` (contract ui "The card in the chat", state Waiting without the change line, drafts and Open; research R10): title, Copy as Markdown, the cut at 12 lines, "Show all" and "Show less"; one shared set of extensions without HTML, pictures as alt text; the plan's tool call is not drawn; parts are kept with the session's view in `crates/coris_ui/src/agent_sessions.rs`. The other states get a simple form, so that phase 4 can be released: the grey card without buttons for a plan only shown, and for an answered one the cut card with "Plan approved", "Changes asked" or "Plan not answered" in place of the buttons. Then start the ignored release test `plan_time` in `crates/coris_ui/src/plan_tests.rs` with the card's arrival and "Show all", and write both in quickstart §2; if "Show all" passes 200 ms, stop and propose the change of plan "Risks" to the user. Window tests: US1.1–1.3, FR-014, each other state (depends on T006, T008)
- [X] T010 [US1] The buttons and keys in `crates/coris_ui/src/plan_card.rs`, `crates/coris_ui/src/chat.rs`, `crates/coris_ui/src/agent_sessions.rs` and `crates/coris_ui/src/dialog.rs` (contract ui "Answering", without drafts and changes): main button, menu, "Keep planning" with focus in the composer, the confirmation of FR-005 that closes when the request no longer waits, Ctrl Enter and Esc. A `switch_mode` request without a plan and one from a sub-agent keep their card, with the same careful button and keys (research R1). Window tests: US1.4–1.9, FR-003, FR-006, Enter and 1–9 for a sub-agent's plan answer nothing, the session in two editor groups (an answer in one shows in the other), following stays off, the request withdrawn while the confirmation is open, a narrow chat (depends on T007, T009)

**Checkpoint**: a plan can be read and approved in the chat. Not to be released without US2.

## Phase 4: User Story 2 — Never approve unread (P1)

**Goal**: everything outside the chat leads to the plan and nothing there approves it.

**Independent test**: a session not on screen sends a plan request: neither the dialog nor the notification offers to allow it.

- [X] T011 [US2] The dialog's second form, "Read plan" and "Open session", in `crates/coris_ui/src/dialog.rs` and `crates/coris_ui/src/agent_sessions.rs`; revealing the card from there and from "go to it" (research R12; contract ui "Elsewhere"). Window tests: US2.2, Enter only opens, a request without a plan and one from a sub-agent (depends on T010)
- [X] T012 [US2] The chip "Plan" and the pill's reason in `crates/coris_ui/src/sessions.rs`. Window test: US2.1 (depends on T011)
- [X] T013 [US2] The notification in `crates/coris_ui/src/general_view.rs`: title, no Allow once, no text of the plan, and `AllowOnce` refused for a `Plan` request whatever was offered. Window tests: US2.3, FR-015, SC-001 (depends on T010)

**Checkpoint**: no plan can be approved unread. First releasable step.

## Phase 5: User Story 3 — Say what to change (P1)

**Goal**: a message refuses the plan and is the next one the agent gets; the next card shows what changed.

**Independent test**: with a plan waiting and a message queued earlier, send a message: the fake agent gets the refusal, then exactly that message.

- [X] T014 [P] [US3] `MessageQueue::push_next` in `crates/coris_agent/src/queue.rs` (research R5; data-model.md `QueuedMessage.next`; contract core-api "`MessageQueue`"). Tests: every outcome, paused or not, several rows, one row per call, `restored`
- [X] T015 [P] [US3] `round` in `crates/coris_agent/src/plan.rs` (research R6; data-model.md "Round"). Tests: after an approval, after Clear, a plan not answered, one only shown (US3.6, FR-011)
- [X] T016 [P] [US3] `Mark`, `compare` and `change_line` in new `crates/coris_agent/src/plan/compare.rs` (research R8). Tests: renumbered and moved steps, all new, nothing changed, each part named once
- [X] T017 [P] [US3] In `crates/coris_agent/src/driver.rs`: no "Stopped by you" when the turn ended because its plan was refused, and `TurnEnded` after an answer outside any turn (research R5). Tests in `crates/coris_agent/src/driver/tests.rs`
- [X] T018 [US3] `ask_for_changes` in `crates/coris_ui/src/agent_sessions.rs`, used by the composer's send and steer in `crates/coris_ui/src/composer.rs` and `crates/coris_ui/src/chat.rs`; other senders queue as today (research R5). Window tests: US3.1–3.3, a turn that ends cancelled and one that ends normally, 100 rounds with two messages queued (SC-004), attachments, a failed send, no refusing choice (depends on T010, T014, T017)
- [X] T019 [US3] "Plan <n>", the change line and "Show changes" in `crates/coris_ui/src/plan_card.rs`, the comparison kept with the session's view (contract ui; research R10). Window tests: US3.4, US3.5 (depends on T010, T015, T016)

**Checkpoint**: the three P1 stories are complete.

## Phase 6: User Story 5 — Look back at an answered plan (P2)

**Goal**: answered plans stay in the session, one line each, also after a restart.

**Independent test**: approve a plan, quit, start again: the line reads "Plan approved" and Open shows the same plan.

- [X] T020 [P] [US5] `PlanComments` in new `crates/coris_agent/src/plan/comments.rs` (research R9; contract `contracts/comment-message.md`; data-model.md `PlanComment.id`, `PlanComment.plan`, `PlanComment.part`, `PlanComment.quote`, `PlanComment.text`, `PlanComment.state`). Tests: the message for several lines, a code block, selected words, the order; adding, discarding and marking as sent
- [X] T021 [US5] `plan_comments` in `Head` and `SavedSession` in `crates/coris_agent/src/saved.rs`, and in the session, its fork, Clear and the copy before Clear in `crates/coris_ui/src/agent_sessions.rs` and `crates/coris_ui/src/agent_sessions/checkpoints.rs` (research R9, R13; data-model.md "Other changes", `Head.plan_comments`, `SavedSession.plan_comments`). Tests: both saved forms with plans in every state (SC-005), a session saved before this feature (US5.5), a waiting plan loads as not answered, a rewind past a commented plan and back (depends on T020)
- [X] T022 [US5] The answered line in `crates/coris_ui/src/plan_card.rs`, in place of the simple form of T009, with the time, the choice or the number of sent comments (contract ui, state Answered). Window tests: US5.1, US5.3, US5.4 after a restart (depends on T019, T021)
- [X] T023 [US5] The plan and its answer in Copy transcript and Export, in `crates/coris_agent/src/transcript.rs` (contract ui "Elsewhere"). Test there (depends on T004)
- [X] T024 [US5] The tab, read-only: `CenterTab::Plan` and `Shell.plan_tabs` in `crates/coris_ui/src/lib.rs`, new `crates/coris_ui/src/plan_tab.rs` with one row per part and the sent comments, and `crates/coris_ui/src/{groups_view,tab_menu,diff_view,editor}.rs`; Open on the card and the line (research R10, R11; contract ui "The tab"). Window tests: US4.1 (select the open tab, move, split), US5.2, the session deleted while its plan is open (depends on T022)

**Checkpoint**: every plan can be read again, in the chat's line and in a tab.

## Phase 7: User Story 4 — Comment on the plan in a tab (P2)

**Goal**: several precise comments go to the agent as one message.

**Independent test**: comment on step 2 and on selected words of step 3, press "Send and keep planning": one message holds both quotes with their comments, in the order of the plan.

- [X] T025 [US4] Comment button, field, drafts with Edit and Delete in `crates/coris_ui/src/plan_tab.rs`; a selection inside one part is the quote (research R10; data-model.md "PlanComment", Rules). Window tests: US4.2–4.4, a draft on an answered plan has only Delete (depends on T024)
- [X] T026 [US4] The bar with Discard and "Send and keep planning" in `crates/coris_ui/src/plan_tab.rs`, and the drafts put before the text of a composer message in `crates/coris_ui/src/agent_sessions.rs`; drafts become sent when `send_message` or `ask_for_changes` takes the message, not before (contract ui; research R9; FR-010). Window tests: US4.5, US4.7, Discard asks first, a refused send leaves the drafts, a second message while the first is queued does not repeat them, "Send" after "Keep planning" (depends on T018, T025)
- [X] T027 [US4] "<n> comments not sent" and "Approve without sending <n> comments?", joined with the confirmation of FR-005, in `crates/coris_ui/src/plan_card.rs` and `crates/coris_ui/src/dialog.rs`. Window tests: US4.6 by button, menu and Ctrl Enter (depends on T025)
- [X] T028 [US4] A tab opened while its plan waited goes on to the next plan of the round, keeping the text being typed as a draft of the earlier one, in `crates/coris_ui/src/plan_tab.rs` (research R11). Window tests: US4.8, the request withdrawn while the field is open, drafts after a restart (FR-010) (depends on T025)

**Checkpoint**: comments work and none is lost.

## Phase 8: User Story 6 — Agents that do not ask (P3)

**Goal**: a plan sent only as text reads in the same kind of card.

**Independent test**: the fake agent sends a plan and no request: a grey card without buttons, and nothing waits.

- [X] T029 [US6] The grey card of T009 completed in `crates/coris_ui/src/plan_card.rs`: folded, with Open (contract ui, state Shown). Window tests: US6.1–6.3, US6.4 with an agent without plans (FR-016) (depends on T024)

## Phase 9: Polish

- [X] T030 Complete `plan_time` in `crates/coris_ui/src/plan_tests.rs` with the tab and scrolling, run all of it again, and write the results and the machine in `specs/069-plan-review/quickstart.md` (SC-006) (depends on T029)
- [X] T031 The view `plan` in `crates/coris_ui/examples/shot.rs` and `crates/coris_ui/src/visual.rs`; compare cards 1 to 6 of `screens/PlanReview.dc.html` with the window, light and dark, and fix the differences the spec does not list as deviations (depends on T029)
- [X] T032 [P] `docs/ARCHITECTURE.md` (FR-018): how a plan reaches the chat, what is saved, the `coris_agent` row, `markdown` in Dependencies (depends on T029)
- [X] T033 [P] One line each pointing here, in `specs/014-settings-general/spec.md`, `specs/015-settings-permissions/spec.md`, `specs/027-agent-sessions/spec.md`, `specs/028-chat-details/spec.md` and `specs/030-agent-review/spec.md` (spec "Relation to other specs")
- [X] T034 Quality gates: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (root `Cargo.toml`). Read every log call this feature adds or passes text to: none holds text of a plan or a comment (FR-015) (depends on T030–T033)
- [X] T035 Walk through quickstart §3 with both real agents, results written in `specs/069-plan-review/quickstart.md` (SC-003). Say plainly what was not walked through (depends on T034)
  *Accepted as done by the user on 2026-12-25, without a recorded check*

## Dependencies

- T001 comes first: it confirms the facts that T002, T005 and T007 are built on.
- T003 → T004 → T005 → T006, with T002 beside them. T006 blocks every window task.
- US2 needs US1's card (T010). US3 needs US1. US5 needs US3's card (T019). US4 needs US5's tab (T024) and US3's sending (T018). US6 needs the tab (T024).
- `agent_sessions.rs`, `plan_card.rs`, `plan_tab.rs` and `plan_tests.rs` are shared by the stories: tasks on them run one after another.

## Parallel examples

- Phase 2: T002 beside T003.
- US1: T007 and T008 together, also beside T005 and T006 once T004 is done.
- US2: none; T011 and T013 share `plan_tests.rs`.
- US3: T014, T015, T016 and T017 together.
- US5: T020 beside US3's window tasks; T023 beside T022.
- US4 and US6: none.
- Polish: T032 and T033.

## Implementation strategy

1. **MVP: phases 1 to 4 (US1 and US2)**, released together. US1 alone would leave Allow once in the dialog and the notification.
2. Phase 5 makes "Keep planning" useful; with it all P1 stories are done.
3. Phases 6 and 7 add looking back and comments, phase 8 the agents that do not ask. Each can be released alone.
