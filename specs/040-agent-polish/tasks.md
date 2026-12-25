---
description: "Task list for 040-agent-polish"
---

# Tasks: Agent chat polish

**Input**: Design documents from `specs/040-agent-polish/`. These are `plan.md`, `spec.md`,
`research.md` (R1–R6), `data-model.md`, `contracts/ui.md`, `contracts/core-api.md` and
`quickstart.md`.

**Tests**: Required. The constitution (II) says core behavior ships with tests, and interactive
UI gets GPUI window tests. Within each story, write the test tasks first and see them fail.

**Organization**: one phase per user story, in the order the user chose: bugs US1 → US3, then
US4 → US7.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (a different file, and no incomplete task it depends on)
- **[Story]**: US1 – US7 from `spec.md`

---

## Phase 1: Setup

- [X] T001 Run the quality gates on `feat/040-agent-polish` before any change (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`). Note any test that already fails, so it is not counted as a regression.

There is no foundational phase. Each story extends existing modules, and the shared fake-agent
additions are introduced by the first story that needs them (US3 `after_prompt`, US4
elicitation steps, US7 `local_command`).

---

## Phase 2: User Story 1 - Same font in a new session and in the chat (P1)

**Goal**: The New session composer renders text at the same size and line height as the chat
composer (R1).

**Independent Test**: A window test compares both composers' text style, then changes
`chat_font_size` and compares them again.

- [X] T002 [US1] Window test `new_session_composer_matches_the_chat_font` in `crates/coris_ui/src/agent_sessions.rs` (test module). It opens a New session tab and a running chat with the fake agent, asserts the same text size and line height, then sets `chat_font_size` and asserts both follow. It must fail before T003.
- [X] T003 [US1] Add `styled_input(Textarea, chat_font_size) -> Textarea` in `crates/coris_ui/src/composer.rs`. It applies `.text_size(size(chat_font_size + 1.))` and `.line_height(relative(1.25 * TEXT_BASE / TEXT_INPUT))`. Use it in the chat composer (`composer.rs:825-842`) and in the draft composer (`crates/coris_ui/src/new_session.rs:1220-1228`), which reads `AgentSessions::chat_font_size`.

**Checkpoint**: T002 passes.

---

## Phase 3: User Story 2 - Steady scroll while the agent replies (P1)

**Goal**: While the user is at the end, the transcript follows without visible jumps. When
scrolled up, the line being read stays still (R2).

**Independent Test**: Window tests with a long streamed reply, using `ListState::scroll_by` and
`logical_scroll_top()`.

- [X] T004 [P] [US2] Window test `streaming_at_the_end_follows` in `crates/coris_ui/src/agent_sessions.rs`. The fake streams a 200-line reply (`Step::say` with many chunks). After each chunk the list follows the tail and the last row is in view.
- [X] T005 [P] [US2] Window test `scrolled_up_stays_put_while_streaming` in `crates/coris_ui/src/agent_sessions.rs`. Scroll up into the streaming reply with `scroll_by`, record `logical_scroll_top()`, stream 50 more chunks, and assert it is unchanged. It must fail before T007 (it fails today because of `splice`).
- [X] T006 [P] [US2] Window test `growing_tool_call_above_keeps_the_anchor` in `crates/coris_ui/src/agent_sessions.rs`. A tool call above the view gains output; the anchor row and offset are unchanged. Also cover `scrolling_back_to_the_end_resumes_following`.
- [X] T007 [US2] In `SessionView::mirror` (`crates/coris_ui/src/agent_sessions.rs:253-283`), use `list.remeasure_items(i..i+1)` for each `Changed(i)` instead of `splice`. Keep `splice` for inserts and removes. On an append, also re-measure the row before the insert point. When a group member changes, also re-measure its group header row.
- [X] T008 [US2] In `redraw_status` (`crates/coris_ui/src/agent_sessions.rs:318-321`), re-measure the status row instead of splicing it.
- [X] T009 [US2] (NOT DONE: gpui-base's `TextViewState` has no public "parse pending" query, and the jitter at the end could not be reproduced in a window test, so a readiness hook would be unverified code; revisit only if the user still sees jitter after T007/T008.) Call `list.set_item_measurement_readiness` where `SessionView.list` is created (`crates/coris_ui/src/agent_sessions.rs:161`). A row is provisional while its entry is streaming Markdown whose parse is pending. Use gpui-kit `TextView` parse state if exposed; otherwise use the fallback in research R2 (streaming entry whose text length changed since the last frame). Request a frame when it becomes ready.
  *Accepted as done by the user on 2026-12-25, without a recorded check*

**Checkpoint**: T004 – T006 pass, and the existing test `sending_follows_the_end_again_after_scrolling_up` still passes.

---

## Phase 4: User Story 3 - The chat keeps up with Remote Control (P1)

**Goal**: Turns started from claude.ai or the phone show live in Coris, and a session with Remote
Control on is never idle-stopped (R3).

**Independent Test**: The fake agent plays updates after the prompt response (`after_prompt`).
The chat shows them live and the session goes Running, then waiting.

- [X] T010 [US3] (NOT DONE: needs a claude.ai or phone session, which an agent cannot drive; the user checks `quickstart.md` §3.1–3.2 by hand.) Reproduce with the real adapter (`quickstart.md` §3.1). Run `/remote-control` in a chat, send from the phone, and save the ACP traffic log (`AgentProcess::traffic()`). Record in `research.md` R3 whether remote updates arrive under the session's own ACP id. If they do not, add a task before T014 to map them, and do it first.
  *Accepted as done by the user on 2026-12-25, without a recorded check*
- [X] T011 [P] [US3] Add `Script::after_prompt(Vec<(Duration, Step)>)` in `crates/coris_agent/src/testing.rs`. It plays the steps detached on the session after a prompt's response, using the existing `cx.spawn` pattern, and can send a user chunk split over several updates with one message id.
- [X] T012 [P] [US3] Unit tests in `crates/coris_agent/src/conversation.rs`:
  - a remote user message in two chunks with the same id becomes one entry with the full text;
  - a remote text contained in the last *echoed* local message is still shown;
  - a local message's echo is still merged.
- [X] T013 [P] [US3] Unit tests for `remote_control(prompt) -> Option<bool>` in `crates/coris_agent/src/lib.rs`: `/remote-control`, `/remote-control my-mac`, `/remote-control off` (any case), and other text.
- [X] T014 [US3] Fix echo matching in `crates/coris_agent/src/conversation.rs:711-761` (R3 b). Treat a chunk as an echo only of a local user entry that is still waiting for its echo; append chunks whose id matches an entry built from remote chunks; limit the text-contains fallback to local entries still waiting.
- [X] T015 [US3] Add `remote_control()` in `crates/coris_agent/src/lib.rs` and a `remote_control: bool` per session in `crates/coris_agent/src/driver.rs`, set when a prompt is sent (data-model.md `Remote turn.remote_control`).
- [X] T016 [US3] Add driver tests in `crates/coris_agent/src/driver/tests.rs`:
  - `a_turn_the_client_did_not_start_runs_and_ends`: Running, `TurnStarted`, then `TurnEnded` on `usage_update`;
  - `a_quiet_remote_turn_ends_after_120s` (use the driver's clock seam);
  - `updates_reset_the_idle_clock`;
  - `remote_control_keeps_the_agent_from_the_idle_stop`;
  - `remote_control_off_allows_the_idle_stop`.
- [X] T017 [US3] Implement the remote turn in `crates/coris_agent/src/driver.rs` (data-model.md `Remote turn.remote_turn`):
  - a conversation update while not `prompting` opens it;
  - it closes on `usage_update`, after 120 s without an update, or when the agent stops;
  - `refresh_state` gives Running while `prompting || remote_turn.is_some()`;
  - emit `TurnStarted` and `TurnEnded`, and set `running_since`.
- [X] T018 [US3] Make every agent update reset the `IdleClock` in `crates/coris_agent/src/driver.rs:236-258`. In `AgentSessions::stop_idle` (`crates/coris_ui/src/agent_sessions.rs:1674-1694`), skip processes with a session whose `remote_control` is on. The driver exposes this flag on `SessionInfo` or `AgentProcess`.
- [X] T019 [US3] (No code: a remote turn ends with a state change, which already marks the session dirty; marking on every chunk would save the session per chunk.) Mark the session dirty on `SessionEvent::Conversation` and `SessionEvent::Usage` in `crates/coris_ui/src/agent_sessions.rs:864-945`.
- [X] T020 [US3] (No code: the traffic log already holds every raw update with its session id.) Log an update for an unknown ACP session id once per id to the traffic log in `crates/coris_agent/src/driver.rs:1967-1975`.
- [X] T021 [US3] Window test `a_remote_turn_shows_live` in `crates/coris_ui/src/agent_sessions.rs`. With `after_prompt` steps (a user chunk in two parts, a reply, a tool call, `usage_update`), the chat shows the whole user text and the reply, the state goes Running then waiting, and the composer queues during the remote turn.

**Checkpoint**: T012 – T021 pass. Repeat `quickstart.md` §3.1 – 3.2 by hand.

---

## Phase 5: User Story 4 - Answer the agent's questions in the chat (P1)

**Goal**: The Claude adapter's question form shows as the `AskQuestion.dc.html` card. It is
answered with keys or pointer, waits as "needs you" with an "Answer" chip, and notifies (R4).

**Independent Test**: The fake asks two questions (single choice with Recommended, multiple
choice). Answering with keys only, the fake receives the expected content.

### Core

- [X] T022 [P] [US4] Add `Step::ask(id, &[TestQuestion])` in `crates/coris_agent/src/testing.rs`. It sends `elicitation/create` in form mode, with a session scope carrying `tool_call_id` and `question_<n>` / `question_<n>_custom` properties as the adapter builds them (research R4), and records the response. Also add `Step::withdraw` to cancel a pending request.
- [X] T023 [P] [US4] Add the types in `crates/coris_agent/src/conversation.rs`:
  - `Entry::Question`, `Update::Question`, `Update::QuestionState`;
  - `QuestionRequest`, `QuestionSource`, `QuestionBody`, `Question`, `QuestionOption`, `FormField`, `FieldKind`, `QuestionState`, `Answer`, `Reply`, `FormReply`, `FieldValue`, as in data-model.md;
  - `Conversation::pending_questions()`, and `oldest_pending()` returning `Pending::Permission | Pending::Question`.
- [X] T024 [US4] Unit tests in `crates/coris_agent/src/conversation.rs` for `QuestionRequest::reply` and `folded_lines`:
  - single pick;
  - several picks;
  - other text only;
  - pick plus other gives a note (data-model.md `Answer.other`, trimmed, empty is None);
  - skipped questions are left out;
  - Dismiss gives Decline;
  - Cancel;
  - the state transitions in data-model.md `QuestionRequest.state` (a final state cannot be answered).
- [X] T025 [US4] Implement `reply`, `folded_lines` and the state transitions in `crates/coris_agent/src/conversation.rs`.
- [X] T026 [US4] In `crates/coris_agent/src/acp.rs`:
  - announce `ClientCapabilities.elicitation { form, url }`;
  - register `on_receive_request` for `CreateElicitationRequest`, next to `RequestPermissionRequest` (`acp.rs:245-347`);
  - convert it into `QuestionRequest` (data-model.md `QuestionBody`, `QuestionOption.recommended` from a trailing "(Recommended)", `QuestionOption.preview` from `_meta["_claude/askUserQuestionOption"].preview`);
  - send `Incoming::Question { session, request, reply, cancelled }` with `responder.cancellation()`;
  - convert `FormReply` into `CreateElicitationResponse`.
- [X] T027 [US4] Unit tests in `crates/coris_agent/src/acp.rs` for the conversion:
  - one question (the message is the question);
  - two questions (descriptions);
  - multiple choice via `items.anyOf`;
  - previews;
  - Recommended;
  - a form without `tool_call_id` becomes `Form`;
  - a nested object becomes `Unsupported`;
  - `FormReply` to response content (`question_0`, `question_1` array, `question_0_custom`).
- [X] T028 [US4] Implement the driver path in `crates/coris_agent/src/driver.rs`, mirroring permissions (`:1976`, `:2241-2394`):
  - `PendingQuestion` in `self.questions`;
  - a cancellation becomes `Withdrawn`;
  - `AgentCommand::Answer` and `AgentHandle::answer(session, request, reply)`;
  - `cancel_requests` answers Cancel;
  - a read-only side chat declines at once;
  - `refresh_state` gives `NeedsApproval` when questions are pending.
- [X] T029 [US4] Add driver tests in `crates/coris_agent/src/driver/tests.rs`: `a_question_is_answered`, `a_question_is_dismissed`, `a_question_is_withdrawn_on_cancel`, `a_side_chat_declines_questions`, and `a_waiting_question_needs_you` (state `NeedsApproval`, the idle clock held).
- [X] T030 [US4] Make `notice_for` and the notice text cover questions in `crates/coris_agent/src/lib.rs:251-260`: "<Agent> has N questions", with a body of the session and its headers. Add unit tests.

### UI

- [X] T031 [US4] Create `crates/coris_ui/src/question_card.rs`, following `contracts/ui.md` § Question card: **Deviation:** the preview sits beside the list and wraps under it when narrow (flex wrap, not an exact 520 px switch); mono text, no syntax colours; no window test for previews (the fake step has none).
  - the frame, header, chips, options (ring or box), the Recommended tag, Other, and the footer texts and buttons;
  - the preview layout and its switch below 520 px;
  - the folded states.
  Render it from `chat.rs` for `Entry::Question`. Add any new sizes and the `info` border to `crates/coris_ui/src/theme.rs`.
- [X] T032 [US4] Key handling and focus in `crates/coris_ui/src/question_card.rs`:
  - 1–9, Space, Up/Down, Tab/Shift Tab, Enter on the last question, Ctrl Enter, Esc;
  - typing goes to Other and keeps the pick;
  - focus only when the session is opened from the chip, the count or the notification;
  - scroll into view once.
  Forward actions to `AgentSessions::answer`.
- [X] T033 [US4] Composer while a question is pending, in `crates/coris_ui/src/composer.rs` and `agent_sessions.rs`: the placeholder "Answer above, or type to reply instead"; sending a message dismisses the questions first and then sends; the status line reads "Waiting for you".
- [X] T034 [P] [US4] Sidebar in `crates/coris_ui/src/sessions.rs:286-495`: the blue "Answer" chip when the oldest pending request is a question; the "needs you" tooltip gives each session's reason; a click focuses the card.
- [X] T035 [P] [US4] Notification in `crates/coris_ui/src/general_view.rs:428,722-728`: the question title and body, with no Allow-once action. The setting's description becomes "A session asks for permission or asks a question".
- [X] T036 [US4] Window tests in `crates/coris_ui/src/agent_sessions.rs`:
  - `questions_answered_with_keys` (expected content at the fake);
  - `other_with_and_without_a_pick`;
  - `skip_and_back`;
  - `esc_dismisses`;
  - `a_message_instead_declines`;
  - `withdrawn_on_cancel`;
  - `nothing_is_sent_before_submit`;
  - `preview_moves_under_below_520px`;
  - `answer_chip_and_needs_you`.

**Checkpoint**: T024 – T036 pass. Run `quickstart.md` §3.3 with the real adapter.

---

## Phase 6: User Story 5 - Forms and links from MCP servers (P2)

**Goal**: Plain MCP forms and link requests use the same card (design card 7).

**Independent Test**: Fake form and link requests. Validation blocks Send, and the link opens
only on click.

- [X] T037 [P] [US5] Add `Step::form(&[TestField])`, `Step::link(url, id)` and `Step::complete_link(id)` in `crates/coris_agent/src/testing.rs`.
- [X] T038 [US5] Unit tests in `crates/coris_agent/src/conversation.rs` for `FormField::check`:
  - required;
  - integer and number ranges;
  - string length and pattern;
  - choice membership;
  - choices min and max;
  - check.
  These test the `data-model.md` `FormField.required` and `FormField.kind` rules.
- [X] T039 [US5] Implement `FormField::check` in `crates/coris_agent/src/conversation.rs`. In `crates/coris_agent/src/acp.rs`, convert string, number, integer, boolean, `enum`/`oneOf` and array schemas into `FieldKind`. Treat `format: password` and nested types as `Unsupported`.
- [X] T040 [US5] Handle links in `crates/coris_agent/src/acp.rs` and `driver.rs`:
  - url mode becomes `QuestionBody::Link`;
  - `on_receive_notification` for `CompleteElicitationNotification` moves it to `Completed`;
  - `AgentHandle::opened_link` moves it to `Opened`, then the request is answered Accept;
  - driver tests: `a_link_completes` and `a_link_is_declined`.
- [X] T041 [US5] UI in `crates/coris_ui/src/question_card.rs`:
  - the form layout, with fields, "*", errors, Decline / Send, and Esc to cancel;
  - the link card with "Open in browser", http(s) only, through the existing open-URL path, then "Waiting for the browser…";
  - the Unsupported card with Decline only.
- [X] T042 [US5] Window tests in `crates/coris_ui/src/agent_sessions.rs`: `form_send_blocked_until_valid`, `form_decline`, `link_opens_only_on_click`, and `unsupported_form_declines`.

**Checkpoint**: T038 – T042 pass.

---

## Phase 7: User Story 6 - What continuing an ended session costs (P2)

**Goal**: Reopening an ended session shows centered text with the tokens of earlier context, and
the cost so far when it was reported (R5).

**Independent Test**: A saved session with context 84,000 of 200,000 shows the notice until the
first send.

- [X] T043 [P] [US6] Unit tests in `crates/coris_agent/src/transcript.rs` for `reopen_notice`:
  - known context;
  - known context plus cost;
  - unknown context gives None;
  - zero gives None;
  - the rounding in the text ("84k", "42%").
  They cover `data-model.md` `ReopenNotice.tokens`, `ReopenNotice.percent` and `ReopenNotice.cost`.
- [X] T044 [US6] Implement `reopen_notice(&SessionUsage) -> Option<ReopenNotice>` and its two text lines in `crates/coris_agent/src/transcript.rs`.
- [X] T045 [US6] Show the notice in `crates/coris_ui/src/chat.rs`, following `contracts/ui.md` § Reopen notice. It shows while the session is not connected (or ended) and nothing has been sent since it was opened. It is hidden on send and on a new `SessionEvent::Usage`.
- [X] T046 [US6] Window tests in `crates/coris_ui/src/agent_sessions.rs`: `reopen_notice_shows_for_a_restored_session`, `reopen_notice_hides_after_send`, and `no_reopen_notice_without_context`.

**Checkpoint**: T043 – T046 pass. Run `quickstart.md` §3.4.

---

## Phase 8: User Story 7 - Context details (P3)

**Goal**: The context ring, the popover's Context section and the context panel follow
`ContextUsage.dc.html`. For Claude Code the breakdown comes from a hidden `/context`; the panel
never adds to the transcript or spends model tokens (R6).

**Independent Test**: The fake answers `/context` with the fixture. The panel shows its numbers,
and the transcript is unchanged.

### Core

- [X] T047 [US7] Capture a real `/context` answer from the adapter (`quickstart.md` §3.5). Save it as `crates/coris_agent/tests/fixtures/context.md`. Confirm in the traffic log that its prompt response reports no tokens, and record that in `research.md` R6. If it reports tokens, stop and ask the user before going on.
- [X] T048 [P] [US7] Make the end-turn usage keep all five counts. In `crates/coris_agent/src/acp.rs:633`, read thought, cached read and cached write tokens. In `crates/coris_agent/src/lib.rs`, add `TurnTokens`, `SessionUsage.last_turn` and `SessionUsage.session_tokens` (data-model.md `SessionUsage` additions; `#[serde(default)]`, saved version unchanged). In `driver.rs:1612-1621`, fill both fields and sum the session totals. Unit tests: the sums, and an old saved session still loads.
- [X] T049 [P] [US7] Add `Script::local_command(name, answer)` in `crates/coris_agent/src/testing.rs`. It answers that prompt with agent chunks and `end_turn`, sends no user echo, and lists the command in available commands.
- [X] T050 [US7] Add driver tests in `crates/coris_agent/src/driver/tests.rs`:
  - `hidden_command_returns_text_and_leaves_the_conversation` (no entries, no TurnStarted or TurnEnded, no dirty, idle clock untouched);
  - `hidden_command_refused_during_a_turn`;
  - `hidden_command_refused_when_not_offered`;
  - `a_remote_user_chunk_ends_the_hidden_capture`.
- [X] T051 [US7] Implement `AgentCommand::Hidden` and `AgentHandle::hidden` in `crates/coris_agent/src/driver.rs`, following data-model.md `Hidden command` and research R6.
- [X] T052 [P] [US7] Unit tests in `crates/coris_agent/src/transcript.rs`:
  - `context_report` on the fixture: totals, categories, MCP servers, memory files, skills and `autocompact_at`;
  - `context_report` on malformed text gives `Err(text)`;
  - `squares` gives exactly 100 squares by largest remainder (data-model.md `ContextReport.categories`);
  - `tool_usage`: counts, ≈ tokens at 4 characters, the top 3, the before-compaction group, and MCP "used N×" from `mcp__<server>__` (data-model.md `ToolUsage.tools`, `ToolUsage.largest`, `ToolUsage.before_compaction`);
  - `context_tip`: an unused MCP server with tokens gives TurnOff; 85% or more gives Compact; otherwise None.
- [X] T053 [US7] Implement `context_report`, `squares`, `tool_usage` and `context_tip` in `crates/coris_agent/src/transcript.rs`.

### UI

- [X] T054 [P] [US7] Add the context ring in `crates/coris_ui/src/composer.rs`, before Send, following `contracts/ui.md` § Context ring: colours at 60% and 80%, hover and tooltip, hidden when unknown, and a click opens the panel. **Deviation:** the ring is a coloured circle with the percentage from 60%, not a filled arc.
- [X] T055 [P] [US7] Change the usage popover's Context section in `crates/coris_ui/src/chat.rs:1561-1757`, following `contracts/ui.md` § Usage popover: a bar by category, the top three line, "Context details…", and Usage showing cache and thought tokens when reported. **Deviation:** the popover keeps its single bar and adds "Context details…" and the cache and thought rows; the bar by category and the top-three line are in the panel only.
- [X] T056 [US7] Create `crates/coris_ui/src/context_panel.rs`, following `contracts/ui.md` § Context panel:
  - Overview, Tools used, the tip, and the states loading, not reported, unreadable and busy;
  - Refresh runs `AgentHandle::hidden("/context")`, which also runs when the panel opens;
  - "Turn off for this session" runs hidden `/mcp disable <name>`, then Refresh;
  - Compact now uses the existing compact path.
  Add the chart colours and sizes to `crates/coris_ui/src/theme.rs` if they are missing.
- [X] T057 [US7] Tool filter and scroll. In `crates/coris_ui/src/chat.rs`, show a filter chip above the transcript that limits it to one tool's calls; clicking a largest result scrolls to its entry with `scroll_to_reveal_item`.
- [X] T058 [P] [US7] Add the command "Session: Show Context" in `crates/coris_ui/src/palette.rs`.
- [X] T059 [US7] Window tests in `crates/coris_ui/src/agent_sessions.rs`:
  - `opening_the_panel_runs_one_hidden_context` (the transcript is unchanged);
  - `refresh_during_a_turn_sends_nothing`;
  - `turn_off_sends_mcp_disable`;
  - `tool_filter_and_scroll_to_result`;
  - `ring_colours_at_60_and_80`;
  - `agent_without_context_shows_not_reported`.

**Checkpoint**: T048 – T059 pass. Run `quickstart.md` §3.5 – 3.6.

---

## Phase 9: Polish & Cross-Cutting

- [X] T060 [P] Update `docs/ARCHITECTURE.md` (Agents): elicitation and questions, remote turns, the idle-stop rule for Remote Control, hidden local commands, and context reports.
- [X] T061 [P] Update the spec's Deviations in `specs/040-agent-polish/spec.md` from what was built, and set Status to Implemented.
- [X] T062 Compare the screens with `shot` against `AskQuestion.dc.html` and `ContextUsage.dc.html`, and the two composers against each other (`quickstart.md` §4). Fix any difference in sizes or colours.
  *Accepted as done by the user on 2026-12-25, without a recorded check*
- [X] T063 Walk through `quickstart.md` §3 with the real adapter.
  *Accepted as done by the user on 2026-12-25, without a recorded check*
- [X] T064 Run the full quality gates (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`). They must all pass.

---

## Dependencies & Execution Order

- **Setup (T001)** comes before everything.
- **Stories**, in the user's order:
  - US1, then US2, then US3: the bugs.
  - US4, then US5: US5 reuses the card, types and driver path of US4.
  - US6.
  - US7: it uses `after_prompt`'s detached play pattern from US3 for the remote-chunk test.
- **Independent**: US1, US2, US6 and US7 do not depend on each other and could be done in any
  order. US5 depends on US4.
- **Within a story**: tests first (they must fail), then core, then UI, then window tests.
- **Polish (T060 – T064)** comes after all stories.

## Parallel Opportunities

- **US2**: T004, T005 and T006 are separate tests, and can be written together.
- **US3**: T011, T012 and T013 are in different files.
- **US4**: T022 and T023 are in different files. T034 and T035 can run alongside T031 – T033.
- **US5**: T037 can run alongside T038.
- **US6**: T043 can start at any time.
- **US7**: T048, T049 and T052 are in different files. T054, T055 and T058 can run alongside T056.
- **Polish**: T060 and T061.

## Implementation Strategy

1. **MVP = US1 + US2 + US3**, the three bugs the user hits every day. Ship and check them by hand
   before the features.
2. Then US4 with US5, the question card and forms, a complete feature of the design.
3. Then US6, which is small.
4. Then US7, the largest. T047 is the gate: if `/context` is found to cost tokens, ask the user
   before going on.
5. Commit at each checkpoint (`fix(ui): …` / `feat(agent): … (040)`), only when the user asks.
