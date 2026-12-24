# Implementation Plan: Agent chat polish

**Branch**: `feat/040-agent-polish` | **Date**: 2026-12-15 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/040-agent-polish/spec.md`, built on `027-agent-sessions` and `028-chat-details`.

**Design reference**: `shoaldev/shoal-design` @ `c1a87b0`. Boards: `AskQuestion.dc.html`, `ContextUsage.dc.html`, and on `Main` the Sessions header, the usage popover and the composer ring. The reopen notice follows Claude Code in VS Code; it has no board.

**References**: the ACP crates 5.9.0 / schema 1.25.0, the Claude Code adapter 0.117.1, and `gpui-pre` 0.3.16 `list.rs` ([research.md](./research.md)).

## Summary

Three bugs and four additions to the agent chat. The work is in the order the user chose.

1. **Font (R1)**: one `composer::styled_input` is used by the chat composer and the New session
   composer.
2. **Scroll (R2)**: `mirror` re-measures changed rows in place (`remeasure_items`) instead of
   splicing them. `splice` reset the reading position on every chunk. A streaming Markdown row
   keeps its height until its parse commits.
3. **Remote Control (R3)**: reproduce first with the traffic log. Then:
   - updates outside a prompt open a *remote turn* (Running, footer);
   - echo matching no longer drops remote chunks;
   - conversation and usage events mark the session dirty;
   - agent activity resets the idle clock, and a session with Remote Control on is never
     idle-stopped.
4. **Questions and forms (R4)**: Coris announces ACP form and url elicitation.
   - `acp.rs` turns requests into a Coris `QuestionRequest` (questions, form, link).
   - The driver mirrors the permission path (pending map, cancel, "needs you").
   - The UI draws the question card from `AskQuestion.dc.html`, the "Answer" chip and the
     notification.
5. **Reopen notice (R5)**: `reopen_notice(&SessionUsage)` gives the tokens of earlier context.
   The chat shows them centered above the composer while the session is not connected.
6. **Context details (R6)**:
   - A composer ring, the popover's Context section and a context panel (Overview, Tools used).
   - For Claude Code the breakdown comes from `/context`, run as a *hidden command*. This is a
     local command the adapter answers without the model; its updates never reach the
     transcript.
   - `context_report` parses its answer, `tool_usage` estimates per tool, and `context_tip`
     suggests turning off an unused MCP server (`/mcp disable`, hidden) or compacting.
   - `SessionUsage` keeps all five end-turn token counts.

## Technical Context

**Language/Version**: Rust, edition 2024, with the toolchain in `rust-toolchain.toml` (unchanged).

**Primary Dependencies**:
- Unchanged.
- Elicitation is stable in `agent-client-protocol-schema` 1.25, so no feature is added (R4).
- `ListState::remeasure_items` and `set_item_measurement_readiness` come from `gpui-pre` 0.3.16
  through `gpui-kit` 0.13 (R2).

**Storage**: `SessionUsage` gains two `#[serde(default)]` fields. The saved format version is
unchanged.

**Testing**:
- **`coris_agent` unit tests**:
  - the elicitation → `QuestionRequest` conversion (questions, multiple choice, preview,
    Recommended, Other, plain forms, unsupported, link);
  - `reply` for each kind;
  - `FormField::check`;
  - `remote_control`;
  - `context_report` (on a fixture captured from the real adapter, plus malformed input),
    `squares`, `tool_usage` and `context_tip`;
  - `reopen_notice`;
  - `TurnTokens` sums;
  - echo matching with remote chunks.
- **Driver tests with the in-process fake**:
  - questions: answered, dismissed, withdrawn on cancel, declined in a side chat;
  - the remote turn opened and closed;
  - the idle clock reset by updates;
  - Remote Control exempt from the idle stop;
  - end-turn tokens;
  - the hidden command: no conversation updates, refused during a turn, refused when the command
    is not offered, a remote user chunk ending the capture.
- **`coris_ui` window tests**: the list in `contracts/ui.md`.
- **Real adapter**: checked by hand ([quickstart.md](./quickstart.md) §3).

**Target Platform**: macOS and Linux desktop.

**Project Type**: a desktop application in a Cargo workspace.

**Performance Goals**:
- No visible jump while scrolled up (SC-002).
- A streamed chunk re-measures one row, not the list.
- `tool_usage` and `context_report` are computed when the panel opens or refreshes, not on every
  chunk. The ring reads only `SessionUsage.context`.

**Constraints**:
- The only commands Coris sends on its own are `/context` and `/mcp disable`. They are sent only
  when the agent offers them, never during a turn, and never shown (FR-011).
- Answers are sent only on Submit (design card 8).
- A link opens only on the user's click, and only http(s) (constitution III).
- ACP types stay in `acp.rs` (constitution V).
- `unsafe` is forbidden.

**Scale/Scope**:
- 2 new UI modules (`question_card.rs`, `context_panel.rs`).
- New types in `conversation.rs`, `lib.rs` and `transcript.rs`.
- No new crate or dependency.

All Technical Context items are resolved in [research.md](./research.md).

## Constitution Check

| Principle | Status |
|---|---|
| I. Core crates without GPUI | **Pass.** Question parsing, answers, validation, the remote turn, Remote Control state, context parts and the reopen notice live in `coris_agent`. Views render them and forward keys. |
| II. Core logic tested | **Pass.** Every core addition has unit or driver tests with the fake agent. The fake agent gains `after_prompt` and elicitation steps. The UI has window tests for focus, keys and scroll. |
| III. Untrusted repositories | **Pass.** No answer is sent without Submit, and declining is always possible. Links open only on click and only for http(s). Permissions are unchanged. A read-only side chat declines questions. The hidden commands are fixed strings: they are local, read-only (`/context`), or a session-only toggle the user clicked (`/mcp disable`). |
| IV. No credentials | **Pass.** Form values go only to the agent and are not logged beyond the existing redacted traffic log. Fields the schema marks as `format: password` are not supported (the card says it cannot show the form). |
| V. Library types behind ours | **Pass.** `QuestionRequest`, `FormReply`, `TurnTokens` and `ContextPart` are Coris types. The ACP conversion is only in `acp.rs`. |
| VI. Simplicity | **Pass.** There is no new crate, trait or dependency. Questions reuse the permission path and the `NeedsApproval` state instead of adding a state. `styled_input` has two callers. |
| Platforms | **Pass.** Links open through the existing open-URL path, so no shell is hard-coded. |

Re-checked after the Phase 1 design: unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/040-agent-polish/
├── plan.md
├── research.md            # R1–R6
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── core-api.md
│   └── ui.md
└── tasks.md               # /speckit-tasks
```

### Source Code

```text
crates/coris_agent/src/acp.rs                # elicitation capability, request/notification handlers, conversion; end-turn TurnTokens; unknown-session log
crates/coris_agent/src/conversation.rs       # Entry::Question, QuestionRequest & co, reply, check; echo matching for remote chunks
crates/coris_agent/src/driver.rs             # Incoming::Question, PendingQuestion, Answer command, cancel; remote turn; dirty-worthy events; idle clock activity; remote_control flag
crates/coris_agent/src/lib.rs                # TurnTokens, SessionUsage fields, remote_control(), notice_for wording
crates/coris_agent/src/transcript.rs         # context_report, squares, tool_usage, context_tip, reopen_notice
crates/coris_agent/tests/fixtures/context.md # /context answer captured from the adapter
crates/coris_agent/src/testing.rs            # after_prompt, ask/form/link/complete_link steps, local_command
crates/coris_agent/src/driver/tests.rs       # driver tests
crates/coris_ui/src/composer.rs              # styled_input; placeholder while a question waits; context ring
crates/coris_ui/src/new_session.rs           # use styled_input and chat_font_size
crates/coris_ui/src/agent_sessions.rs        # mirror with remeasure_items, readiness, status row; dirty on Conversation/Usage; idle stop exemption; answer(); window tests
crates/coris_ui/src/chat.rs                  # question row, reopen notice, usage popover Context section, tool filter chip
crates/coris_ui/src/context_panel.rs         # new: Overview, Tools used, tip, states
crates/coris_ui/src/palette.rs               # "Session: Show Context"
crates/coris_ui/src/question_card.rs         # new: card, keys, preview layout, MCP form, link, folded card
crates/coris_ui/src/sessions.rs              # Answer chip, needs-you tooltip
crates/coris_ui/src/general_view.rs          # question notification text and setting description
crates/coris_ui/src/theme.rs                 # question card sizes, info border, chart colours if missing
docs/ARCHITECTURE.md                         # Agents: elicitation, remote turns, idle stop rule
```

**Structure Decision**: the question card and the context panel each get a module. `chat.rs` is
already about 4,000 lines, and each of them owns its own focus, keys and layouts. Everything else
extends existing modules.

## Phases

1. **Font (US1)**: `styled_input`; the window test.
2. **Scroll (US2)**: `mirror` re-measures rows instead of splicing them; the status row;
   readiness for streaming rows; window tests with `scroll_by`.
3. **Remote Control (US3)**:
   - Reproduce with the real adapter and the traffic log. If the session id differs, fix the
     mapping first.
   - Echo matching; the remote turn; dirty events; idle clock activity; `remote_control`; the
     exemption.
   - Fake `after_prompt`; driver and window tests.
4. **Questions, core (US4, US5)**:
   - Types, conversion and reply in `coris_agent`.
   - The driver path, cancel and side-chat decline.
   - Fake steps; unit and driver tests.
5. **Questions, UI (US4, US5)**:
   - The card, keys, preview, folded state, form, link and unsupported card.
   - The composer placeholder and sending a message instead.
   - The Answer chip, needs-you and the notification.
   - Window tests.
6. **Reopen notice (US6)**: `reopen_notice`; the chat row; tests.
7. **Context details (US7)**:
   - Capture a real `/context` answer as the fixture.
   - `TurnTokens`; the hidden command; `context_report`, `squares`, `tool_usage` and
     `context_tip`.
   - The ring, the popover section, the panel, the tool filter and Turn off.
   - Tests.
8. **Polish**:
   - Fill in the spec's Deviations.
   - Update `ARCHITECTURE.md`.
   - Compare with `shot`; run quickstart §3 with the real adapter; run the quality gates.

## Deviations to record in `spec.md`

| Where | Design | Built | Why |
|---|---|---|---|
| MCP form header | Server name ("issue-tracker needs details") | "MCP server needs details" | The adapter does not send the server's name (R4) |
| "Recommended" | A flag on the option | Read from "(Recommended)" in the label | The adapter sends no flag. The model writes it into the label (R4). |
| Reopen notice | "Cost estimate" (spec US6.1) | "So far this session cost $X" | Only the cost so far is reported. There is no price list (R5). |

## Complexity Tracking

There are no violations. Choices noted for review:

- **A remote turn ends on `usage_update` or after 120 s of quiet.** ACP v1 has no turn-end
  signal for a turn the client did not start. The adapter sends `usage_update` at each
  `result`. To be confirmed in phase 3 against the traffic log.
- **The questions are recognised by shape.** A `tool_call_id` plus `question_<n>` keys mark an
  AskUserQuestion form; there is no explicit marker. The fallback is a plain form, so a wrong
  guess still lets the user answer.
- **A hidden command.** Coris sends `/context` and `/mcp disable` on its own and keeps their
  answers out of the transcript, as the design asks. This is limited to the agent's own
  local-only commands that it lists, and never during a turn. If the adapter ever sends such a
  command to the model, the panel still works, but it would cost tokens; the fixture capture in
  phase 7 checks that the prompt response reports no tokens.
- **Parsing a display format.** `/context` prints Markdown meant for people. The parser is
  tolerant, an error falls back to plain text, and a fixture pins the format.
- **`NeedsApproval` now also covers questions.** The name is kept, and the chip and the
  notification pick the wording from the oldest pending request.
