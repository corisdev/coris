# Research: Agent chat polish

Sources read on 2026-12-15:

- The code on `feat/040-agent-polish` (= `main` after `039`).
- `agent-client-protocol` 5.9.0 and `agent-client-protocol-schema` 1.25.0 (`Cargo.lock`).
- The Claude Code adapter `@agentclientprotocol/claude-agent-acp` 0.117.1 (`dist/`).
- `gpui-pre` 0.3.16 `src/elements/list.rs` and `gpui-component` 0.13 `input/`, which `gpui-kit`
  re-exports.

Each decision names the user story or requirement it serves.

## R1. Composer font (US1, FR-001)

**Finding**:
- The chat composer (`composer.rs:825-842`) sets
  `.text_size(size(chat_font_size + 1.))` and
  `.line_height(relative(1.25 * TEXT_BASE / TEXT_INPUT))`, which is 15 px by default.
- The New session composer (`new_session.rs:1220-1228`) sets neither. gpui-component's `Input`
  then applies its own `Size::Medium` (`text_sm`, 0.875 rem) and `LINE_HEIGHT`. The
  `.text_size(TEXT_BASE)` on the outer div (`new_session.rs:1302`) does not reach the input.

**Decision**: one function in `composer.rs`, `styled_input(Textarea, chat_font_size) -> Textarea`.
It applies the text size and line height and is used by both composers. The draft reads
`AgentSessions::chat_font_size`, as the chat does.

**Rationale**: two callers, so the shared function is justified, and they cannot drift apart
again.

**Alternatives considered**: copying the two calls into `new_session.rs`. This was rejected
because that is how the two composers drifted apart in the first place.

## R2. Transcript scroll (US2, FR-002)

**Finding** (from `agent_sessions.rs:161, 253-321`, `chat.rs:889, 1065`, `list.rs:485-524`):

- `SessionView.list` is a `ListState` with `FollowMode::Tail`.
- `mirror` calls `list.splice(i..i+1, 1)` for every `Changed(i)`. The streaming reply changes on
  every chunk, and tool calls change as their output fills.
- `splice` sets the scroll anchor to `{item_ix: start, offset_in_item: 0}` when the anchor row is
  in the range. A user who has scrolled up inside a long streaming reply is therefore thrown back
  to the top of that reply on every chunk. **This is the jump.**
- The status row is spliced every second (`redraw_status`, `:2010-2022`).
- Streamed Markdown is parsed in the background (gpui-base `text/state.rs:378-391`). The first
  layout after a chunk measures the old parse, and the row grows a frame later. At the end of
  the list the bottom therefore moves twice per chunk. **This is the jitter.**
- A row's look depends on its neighbours: streaming caret, toolbar, group member `last`, the
  group header's call count. On an append, `mirror` re-measures only the new rows, so the
  previous last row keeps a stale height.

**Decision**:

1. `mirror` uses `list.remeasure_items(i..i+1)` for a changed row. This keeps the absolute
   offset inside the anchor row. `splice` is kept only for inserts and removes. On an append it
   also re-measures the row before the insert point, and the group header when a member changes.
2. `redraw_status` re-measures the status row instead of splicing it.
3. `list.set_item_measurement_readiness` reports a row as provisional while its Markdown parse
   is pending. The list then keeps the previous height until the parse commits, so the row grows
   once.
   - If gpui-kit's `TextView` exposes no "parse pending" query, the row is marked provisional
     while its entry is the one streaming and its text length changed since the last frame.
4. Following: Coris keeps `FollowMode::Tail`. It turns following back on when the user scrolls
   to within 1 px of the end, which the list already does. Sending sets `Tail`, as today.

**Rationale**: `remeasure_items` is the list's own call for "this item changed, keep the
position" (its doc names streaming text). This needs no new state.

**Alternatives considered**:
- Saving and restoring `logical_scroll_top` around each splice. This was rejected: the anchor
  offset is already lost inside `splice`, and restoring it fights the list's own anchoring.
- Throttling chunks. This was rejected: it hides the jump without fixing it, and it adds latency.

## R3. Remote Control (US3, FR-003, FR-004)

**Adapter** (`v1/acp-agent.js:5194-5225`):

- The adapter reads Claude Code's stream all the time, not only during a `session/prompt`.
- A human message typed in another client (`isRemoteHumanMessage`) is sent as
  `user_message_chunk` updates carrying the message id, plus a cursor.
- The reply follows as ordinary updates, and the `result` sends a `usage_update` (`:4545`).
- No `session/prompt` response exists for such a turn, because Coris never asked for it.

**Coris today** (`acp.rs:249-257`, `driver.rs:1967-2183`, `conversation.rs:711-761`,
`agent_sessions.rs:2037-2048`):

1. Updates reach `driver.update` and are applied whether or not a prompt is in flight.
2. The session never becomes Running: `refresh_state` gives Running only while `prompting`. So
   there is no status line, no caret and no turn footer, and the composer sends at once instead
   of queueing.
3. **Echo matching drops remote text.** A `UserChunk` is compared with the newest user entry.
   - The second and later chunks of a remote message (same id) match the remote entry itself and
     are dropped as an "echo".
   - Without ids, a text contained in the last local message (`/remote-control …`) is dropped.
4. `Conversation` and `Usage` events do not mark the session dirty, so remote messages are not
   saved until something else is.
5. **The idle stop kills the adapter.**
   - Updates do not reset the `IdleClock`; only a Running or NeedsApproval state does.
   - After 30 min with no local turn, `stop_idle` stops the process, and that ends Remote
     Control.
   - This matches "stands still and the remote messages never appear" for anyone who drives the
     session from the phone for more than half an hour.
6. An update whose ACP session id is unknown is buffered without a trace (`driver.rs:1972`).

**Decision**:

- **(a)** Conversation updates that arrive while no prompt is in flight open a *remote turn*:
  - The session becomes Running, `running_since` is set, and `TurnStarted` is emitted.
  - The turn ends at the next `usage_update`, which the adapter sends at every `result`, or when
    the agent stops: `TurnEnded` with stop reason "end_turn".
  - Edge: an agent that never sends usage. A remote turn with no update for 120 s ends as well.
- **(b)** Echo matching only treats a chunk as an echo of a *local* message. That means a user
  entry Coris created from the composer, with send state Sending or Sent, and not yet echoed.
  - A chunk whose id equals the id of an entry built from a remote chunk is appended to that
    entry.
  - The text-contains fallback applies only to local entries that are still waiting for their
    echo.
- **(c)** Every `Conversation` and `Usage` event marks the session dirty.
- **(d)** The idle stop:
  - Every update from the agent counts as activity and resets the clock.
  - A session whose last `/remote-control` command was not `off` is never stopped for idleness.
  - `coris_agent::remote_control(text) -> Option<bool>` parses the command, with unit tests.
- **(e)** An update for an unknown ACP session is logged once per id in the traffic log.
- **(f)** First task: reproduce with the real adapter and read the ACP traffic log
  (`AgentProcess::traffic()`). If remote updates arrive under another session id, fix (e) into a
  real mapping before the rest.

**Testing**: the fake agent gains `Script::after_prompt: Vec<(Duration, Step)>`. These steps
are played on the session, detached, after a prompt's response, as the existing `cx.spawn`
pattern in `testing.rs` does. This simulates a turn the client did not ask for.

**Alternatives considered**:
- Asking for the adapter's AIR "autonomous turn" extension. This was rejected: it is for one
  other client, as in `028` R1.
- Turning the idle stop off entirely. This was rejected: 027 R9 still holds for sessions nobody
  drives.

## R4. Agent questions and forms (US4, US5, FR-005 – FR-008)

**Protocol**:

- Elicitation is stable v1 in schema 1.25. No feature flag is needed (`v1/mod.rs:6,25`).
- Client capability: `ClientCapabilities.elicitation = { form: {}, url: {} }`.
- Request `elicitation/create` (`CreateElicitationRequest { mode, message }`):
  - `Form { scope, requested_schema }`. The scope is a session with an optional `tool_call_id`,
    or a request.
  - `Url { scope, elicitation_id, url }`.
- Response `CreateElicitationResponse { action: Accept{content} | Decline | Cancel }`.
- Notification `elicitation/complete { elicitation_id }`.
- In crate 5.9 they are registered with `on_receive_request` and `on_receive_notification` in the
  same chain as `RequestPermissionRequest` (`acp.rs:245-347`). The responder's `cancellation()`
  signals a withdrawal.

**Adapter** (`elicitation.js:122-293`, `acp-agent.js:7385, 8208`):

- AskUserQuestion becomes a form only when `elicitation.form` is announced; otherwise the tool is
  disallowed and Claude asks in plain text.
- Request schema:
  - Per question `question_<n>`, titled with its header.
  - The description holds the question text when there are several questions; with one, the
    question is the `message`.
  - A single choice is a `string` with `oneOf`; several is an `array` with `items.anyOf`.
  - Each option's preview is in `option._meta["_claude/askUserQuestionOption"].preview`.
  - `question_<n>_custom` is a `string` field, the Other box.
  - `required` is never set. The scope carries the `toolCallId`.
- No "Recommended" flag is sent. The model writes "(Recommended)" into the label.
- Reply:
  - `Accept` with `question_<n>` (label, or an array of labels) and an optional
    `question_<n>_custom`.
  - A single choice with a pick plus custom text becomes a note on the pick.
  - A blank answer is "skipped".
  - `Decline` means dismissed (the model is told the user skipped). `Cancel` aborts the tool.
- MCP forms (`mcpElicitationToCreateRequest`) carry no tool call and **no server name**; link
  requests carry `elicitationId`.

**Decision**:

- `acp.rs` announces form and url support.
- It converts a request into a Coris `QuestionRequest` (data-model.md):
  - **Questions**: when the scope has a `tool_call_id` and the properties follow the
    `question_<n>` / `question_<n>_custom` pattern.
  - **Form**: plain fields, for anything else the converter understands.
  - **Unsupported**: otherwise; the card offers Decline only.
  - **Link**: for url mode.
- "Recommended" is read from a trailing "(Recommended)" in the label, which is then removed from
  the shown label but kept in the value sent back.
- The reply is built in `coris_agent` (`QuestionRequest::reply`) and converted to
  `CreateElicitationResponse` in `acp.rs`:
  - Submit → `Accept`. The Other text is sent as `question_<n>_custom`. Skipped questions are
    left out.
  - Esc and "send a message instead" → `Decline`.
  - Turn cancel, session close or crash → `Cancel`.
  - A responder cancellation → the state `Withdrawn`.
- **Driver**: it mirrors the permission path.
  - `Incoming::Question { session, request, reply, cancelled }` → `PendingQuestion` in
    `self.questions` → `Update::Question(QuestionRequest)`.
  - `AgentCommand::Answer { session, request, answer }`.
  - `cancel_requests` covers questions too.
- **State**: `refresh_state` gives `NeedsApproval` when permissions *or* questions are pending.
  That is the existing "needs you" state, so the idle clock, `waiting()`, `next_waiting()` and
  notifications need no new state.
  - The sidebar chip is "Answer" when the oldest pending request is a question.
  - `notice_for` and `general_view` word the notification "has N questions: <headers>".
- **Side chats** (read only): a question is answered `Decline` at once, as permissions are
  rejected.

**Rationale**: the permission path already handles focus, waiting, cancellation, persistence and
notification. A parallel entry kind reuses all of it.

**Alternatives considered**:
- A new `SessionState::NeedsAnswer`. Rejected: it would touch every state match and the idle
  clock for no behavior the spec asks.
- Showing the MCP server's name. Not possible: the adapter does not send it. The card says
  "MCP server". Recorded as a deviation.

## R5. Reopen notice (US6, FR-009)

**Finding**:
- `SessionInfo.usage` (context used and size, tokens, cost, spent) is saved with the session
  and survives reopening.
- `SessionInfo.connected` (not saved) is false for restored sessions, after an idle stop, a
  shutdown or a crash.
- Sessions imported from the agent's history get `usage: Default`, so their context is unknown.
- Reopening goes through `AgentSessions::reconnect` (`agent_sessions.rs:1272-1317`).

**Decision**:
- `coris_agent::reopen_notice(&SessionUsage) -> Option<ReopenNotice { tokens, percent, cost }>`
  returns `None` when the context is unknown or zero.
- The chat shows it, centered and muted, above the composer, while the session is
  `!connected` (or ended) and no message was sent since it was opened.
- Text:
  - "Continuing this session sends about 84k tokens of earlier context (42% of the window)
    again, likely without the cache."
  - When the agent reported a cost, a second line follows: "So far this session cost $0.84."
- No price list. A new `usage_update` after reconnecting, or a send, hides it.

**Spec adjustment**: US6.1 said "a cost estimate follows". The agent reports only the cost so
far, so the notice shows that, labelled as such.

## R6. Context details (US7, FR-010, FR-011)

**Design** (`ContextUsage.dc.html` @ `c1a87b0`): the composer ring, the popover's Context section
with "Context details…", and a panel with Overview (100 squares, categories, MCP servers, memory
files, skills, tip) and Tools used. The breakdown comes from Claude Code's `/context`, run in the
background and never shown in the chat.

**Finding**:
- `usage_update` gives the context used and size and the cost. The end-turn `Usage`
  (`unstable_end_turn_token_usage`, already on) gives input, output, thought, cache read and
  cache write; Coris reads only input and output (`acp.rs:633`).
- The adapter lists `/context` in `LOCAL_ONLY_COMMANDS` (`message-filters.js:12`). The SDK answers
  it locally, without the model and without echoing the user message, and replay hides it
  (`REPLAY_HIDDEN_COMMANDS`). Sent as a `session/prompt` with the text `/context`, its answer
  comes back as agent message chunks, and the prompt ends with `end_turn`.
- `/mcp disable <server>` runs `query.toggleMcpServer` through the SDK control API
  (`mcp-command.js:291`), again without the model.
- The usage popover (`chat.rs:1561-1757`) has one single-colour bar today.

**Decision**:
- **Hidden command** (driver): `AgentCommand::Hidden { session, text, reply }`.
  - Sent only when the session is connected, no turn runs (local or remote), the queue is not
    sending, and the agent lists the command in its available commands. Otherwise
    `reply(Err(Busy | Unsupported))`.
  - While it runs, the session's conversation updates go to a buffer instead of the
    conversation. No `TurnStarted` or `TurnEnded`, no state change, no footer, no dirty mark.
    The idle clock is not touched.
  - The prompt response hands the buffered agent text to `reply(Ok(text))`.
  - A local send during a hidden command waits for it (it is short and local).
- **Parsing** (`coris_agent::context_report(text) -> Result<ContextReport, String>`):
  - Reads the Markdown that Claude Code prints: totals ("48.2k / 200k tokens (24%)"), the
    category table, the MCP tools table grouped by server, the memory files table and the
    skills section.
  - Tolerant to column order and to "k" and "M" suffixes.
  - `Err(text)` when the totals or the category table cannot be found. The panel then shows the
    text as plain text.
  - The exact sample is captured from the real adapter in phase 7 and kept as a test fixture.
- **Tools used** (`coris_agent::tool_usage(&Conversation) -> ToolUsage`):
  - Per tool name: its calls, and ≈ tokens of its result text at 4 characters per token.
  - The 3 largest results, with their entry index.
  - Results before the last compaction go to a separate group.
- **Tip** (`coris_agent::context_tip(&ContextReport, &ToolUsage, fill)`):
  - An MCP server with tokens > 0 and no call in this session gives "Turn off for this
    session", sent as `/mcp disable <name>` (hidden), then Refresh.
  - From 85% full: "Compact now · frees ≈ N", where N = Messages minus about 2k for the
    summary. It uses the existing Compact path.
- **Ring and popover**: from `SessionUsage.context` only. The popover's top three categories come
  from the last `ContextReport` when there is one, else "Messages ≈" from `tool_usage` and text.
- **Turn tokens**: `SessionUsage.last_turn` and `session_tokens` keep all five counts. They are
  shown in the popover's Usage section.
- **Other agents** (no `/context` in their commands): the ring, the total and Tools used; the
  breakdown says "Not reported by <agent>".

**Rationale**: this is the design. `/context` is local, so the user's concern (no hidden turn,
no tokens) holds, provided Coris hides its update stream from the transcript.

**Risks**:
- The `/context` Markdown is Claude Code's display format and may change. The parse error path
  keeps the panel usable; the fixture test flags the change.
- A remote turn could start while `/context` runs. Updates carrying a user message chunk end the
  hidden capture: the buffer is dropped, `reply(Err(Busy))`, and those updates go to the
  conversation.

**Alternatives considered**:
- Only the totals and Coris's estimates (the first answer, b). Superseded by the design.
- The adapter's `getContextUsage` control request. It is not exposed over ACP.

### R6 check: a real `/context` answer (T047)

Run on 0.117.1 with a one-shot ACP client (initialize, `session/new`, one `session/prompt` of
`/context`).

- The prompt response is `stopReason: end_turn` and every token count in `usage` and in
  `_meta.quota.token_count` is 0. The command is local and costs no model tokens, so the hidden
  capture can go on.
- The answer comes as two `agent_message_chunk` updates (Markdown) with no user echo, and the
  adapter sends `available_commands_update` around it.
- Sections: `Context Usage` (model, "Tokens: 26.4k / 400k (7%)"), "Estimated usage by category"
  (table with System prompt, System tools, MCP tools, MCP server instructions, deferred tool
  groups, Memory files, Skills, Messages, Free space, Autocompact buffer), "MCP Tools" (tool,
  server, tokens), "Memory Files" (type, path, tokens) and "Skills" (skill, source, "~tokens").
- It has no "tools used" or "largest results" section, and no explicit "compacts at" line: the
  buffer row (33k) is what is reserved.
- Saved, with the home folder renamed, as `crates/coris_agent/tests/fixtures/context.md`.
- The adapter sends the whole answer **twice** (the message and then the result), so the capture
  reads the text said twice as one answer (`driver.rs` `once`). The fixture holds one copy.
