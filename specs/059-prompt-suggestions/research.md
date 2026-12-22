# Research: Suggested next message (059)

Each entry: the decision, why, and what else was weighed. Nothing in the spec is left open.

## R1. The protocol: ACP `prompt_suggestions_update`, behind `unstable_prompt_suggestions`

**Decision.** Coris turns on the `unstable_prompt_suggestions` feature of `agent-client-protocol`
(already pinned at 5.9 in `[workspace.dependencies]`; schema 1.25.0 has the types). At
`initialize` it declares `clientCapabilities.session.promptSuggestions = {}`
(`ClientSessionCapabilities::prompt_suggestions(PromptSuggestionsCapabilities::new())`), which
means suggestions made of `text` and `resource_link` blocks only. The agent then sends
`session/update` with `sessionUpdate: "prompt_suggestions_update"` and a `suggestions` list,
most likely first; an empty list withdraws what the client holds. The list is never part of
the history and is not replayed.

**Why.** It is the protocol's own form, so any agent that implements it works without a change in
Coris (FR-011). The pinned Claude Code adapter, 0.117.1, implements it: checked in its
`dist/prompt-suggestions.js` and `dist/v1/acp-agent.js` (`clientTakesPromptSuggestions`,
`PromptSuggestions`); 0.119.0, the newest, keeps the same code.

**Alternatives.** The adapter's older `session_info_update._meta.promptSuggestions` form: only for
the AIR client, and not a protocol type. Asking the agent in the conversation ("suggest a next
step"): ruled out by the spec's clarification and FR-002.

## R2. How "off" reaches the agent: two levers

**Decision.**

1. **Per process.** The capability is declared only when `chat.suggest_next` is on when the
   adapter process starts. A process started with it off never receives suggestions from any
   agent, Claude Code or another.
2. **Per session.** Every `session/new`, `session/load`, `session/resume`, `session/fork` and
   the `session/new` of Clear carries `_meta.claudeCode.options.promptSuggestions = false` when
   the setting is off at that moment, and always for a side chat's fork (FR-009). The adapter
   spreads `_meta.claudeCode.options` after its own `promptSuggestions: true`, so the client's
   `false` wins and Claude Code makes no prediction request for that session (checked in
   0.117.1: `createSession`, which serves all five requests). Other agents ignore the key, as they
   ignore `disallowedTools` today.

**Why.** The capability alone is one value per process, but one process serves every session of
an agent in a window, side chats included, and the setting can change while it runs. The
`_meta` option alone covers Claude Code only, and FR-008 forbids asking any agent when off. With
both, the spec's scenarios hold as written:

- US4.3: a session that starts, resumes or reconnects while off is opened with `false`, and a
  process started while off declares nothing.
- US4.4: a session already open keeps what it was opened with; Coris shows nothing (R5).
- US4.5: turning the setting on reaches a session when it is opened again in a process that
  declared the capability. A process that started while off brings suggestions only once it has
  started again (after its idle stop, a crash or an adapter update). The spec promises no more
  ("may come only after").

**Alternatives.** Always declaring the capability, as the design's note says: an unknown agent
could then spend requests while the setting is off. Restarting the processes when the setting
changes: stops running turns, which no setting is allowed to do. `CLAUDE_CODE_ENABLE_PROMPT_SUGGESTION=false`
in the environment: one value per process, the same limit as the capability.

## R3. Which suggestion, and its text

**Decision.** In `acp.rs`, the first suggestion of the list whose blocks are all `text` is used;
its blocks are joined in order. A suggestion with a `resource_link` or any other block is
skipped. If none is left, or the text is blank after trimming, the update counts as a
withdrawal. The driver gets a plain `Option<String>`.

**Why.** Edge cases "several" (first, the agent's most likely) and "not plain text" (the first
that is plain text, else none). Mentions in the composer are tokens with their own state
(`028`), and turning a link into one would be new behaviour the spec does not ask for.

## R4. When a suggestion is held, shown and spent

**Decision.** `coris_agent::suggestion::NextMessage` keeps, per session in memory, the text and
whether the user dismissed it (data-model). Rules:

- **Arrives**: a text replaces the held one and lifts a dismissal. A withdrawal drops it.
  A text that arrives while messages are queued is dropped (US3.2): the queue sends the next
  one as soon as the turn ends.
- **Spent** (FR-005): the user sends a message (Send, Steer, or the queue sends one), the
  session's state becomes a live turn (a prompt or work the agent started itself), Clear or
  Start new conversation, the setting turned off.
- **Shown** only while the composer has no text, no turn is live, no message is queued, no
  permission request or question waits, the setting is on and the user has not dismissed it
  (FR-001). Attachments do not count as text (US1.8).

A text that arrives while the turn is still live is held, not dropped: it belongs to that turn
and shows once the turn has ended (edge case "a moment before Coris marked the turn as ended").
A prediction that was in flight when the user sent the next prompt arrives during the new turn;
the agent then withdraws it, because the protocol asks it to when work starts, and the adapter
does (`workStarted`, `clear` on the next prompt). Coris does not try to tell these two cases
apart: from the client both look like an update during a live turn.

**Why.** Decided outside the view, from the session state, the composer being empty and the
setting (FR-007), so a table test covers it without a window.

**Alternatives.** Dropping every arrival during a live turn: loses the normal late arrival.
Tagging arrivals with the turn number: Coris cannot know which turn the agent answered.

## R5. "Off" hides at once, in every window

**Decision.** `chat.suggest_next` is read with the user's settings like `chat.installed_claude_code`
(`062`): `Shell::apply_settings` calls `AgentSessions::set_suggestions(on)` in each window. Off
spends the suggestion of every session of that window and sends `set_suggestions(false)` to each
running process (the per-session `_meta` of R2 for sessions opened from then on). On sends
`true`. Suggestions arriving while off are dropped on arrival.

## R6. The keys

**Decision.**

- **Tab**: a `UseSuggestion` action bound to `tab` in the key context `Suggestion > Input`. The
  composer's wrapper adds the `Suggestion` context only while a suggestion is shown, as the
  commands menu adds `Commands`. Without it Tab keeps its present meaning (FR-006, US2.4). In
  the "/" and "@" menus the composer has text, so no suggestion is shown and the menus keep Tab.
- **Inserting**: `TextareaState::insert` (gpui-kit 0.13), which records one undoable edit and
  puts the cursor at the end. Undo therefore empties the composer, and because inserting does
  not spend the suggestion, it shows again (US1.6). `set_value` is not used: it clears the undo
  history.
- **Esc**: `Shell::chat_key` already gives Esc to an open popup, then a sub-agent's transcript,
  then a side chat. After those, and after a waiting permission request, an empty composer with
  a shown suggestion dismisses it. Esc still never stops a turn.
- **Enter and Send** in an empty composer do nothing, as today; a test holds that the suggestion
  is not sent (US1.5, SC-003). **Shift Tab** is bound in `Composer > Input` and is untouched
  (US2.5).
- **Click on the Tab key**: focuses the composer, then inserts as Tab does (US1.3).

## R7. Showing it without moving anything

**Decision.** While a suggestion is shown the textarea's placeholder is empty and the composer
draws one line over its first row: the text with line breaks turned to spaces
(`suggestion::one_line`), muted colour, cut with "…" (`text_ellipsis`, no wrap), a tooltip with
the whole text, and `keycap("Tab")` at the right. It sits inside the existing row, so the
composer keeps its `COMPOSER_MIN_ROWS` height and the chat does not move (SC-005). In a narrow
chat the text is cut sooner; the key stays (`flex_shrink_0`). After Tab the full text, line
breaks included, is in the textarea, which grows as for any draft. The question placeholder of
`040` ("Answer above, or type to reply instead") is unaffected: no suggestion is shown while a
question waits.

**Alternatives.** Putting the text in the textarea's placeholder: it wraps over several lines,
cannot hold the key or a tooltip, and cannot be cut with "…".

## R8. Where no suggestion is asked for or shown

**Decision.**

- **Side chats (`029`)**: their fork is opened with `promptSuggestions: false` (R2), and a side
  session's events never reach a `NextMessage`.
- **Drafts (`031`)**: `031` is specified but not built. Today's "Ask the agent to write the
  message" (`004` FR-014) is an ordinary visible turn of the selected session, so the
  suggestion after it is that of any turn. When `031` builds its hidden sessions, they are opened
  with the same `false`. Recorded in the plan's "Spec adjustments".
- **A new session before its first message, a restored session, the first turn**: nothing is
  held, since nothing is saved (FR-010) and the adapter predicts nothing for a first prompt that
  has not run.
- **Sub-agents**: updates on a child session are dropped by the driver; a child has no composer.
- **A `session/load` replay**: dropped by the driver, as the protocol says it should never come.

## R9. Nothing is saved or logged

**Decision.** `NextMessage` lives in `SessionView`, not in `SessionInfo`, which is what is saved
(`AgentSessions::dirty`). No `tracing` call carries the text. The protocol traffic log stays
in memory only, as for every other message (`docs/ARCHITECTURE.md`, Credentials).

## R10. Tests with the fake agent

**Decision.** `coris_agent::testing` gains `Step::suggest(&[&str])` (a `prompt_suggestions_update`
with one text suggestion per item; an empty slice withdraws) and records whether `initialize`
declared `session.promptSuggestions` in `Script::calls` (`init:promptSuggestions`). The `_meta`
of each session request is already recorded (`mcp:<method>:<json>`), so the `false` of R2 can be
asserted. `AgentProcess::in_process` declares the capability, as a process started with the
setting on; `in_process_with` takes the flag for the "off" case.
