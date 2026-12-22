# Implementation Plan: Suggested next message

**Branch**: `feat/059-prompt-suggestions` | **Date**: 2026-12-22 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/059-prompt-suggestions/spec.md`

**Design reference**: `corisdev/coris-design` @ `02430e5`: `screens/PromptSuggestions.dc.html`
(cards 1–6), `screens/SettingsGeneral.dc.html` and `screens/SettingsGeneralWorkspace.dc.html`
("Chat · user only").

## Summary

Coris declares ACP's unstable `session.promptSuggestions` client capability. The agent sends one
`prompt_suggestions_update` after a turn, and an empty one to withdraw it. `acp.rs` picks the first
plain-text suggestion. The driver forwards it as `SessionEvent::Suggestion(Option<String>)`.
`coris_agent::suggestion::NextMessage` keeps it per session in memory and decides when it shows
(FR-007). The composer draws it as one grey line with a "Tab" key; Tab inserts it as an undoable
edit, Esc dismisses it. "Suggest the next message" (`chat.suggest_next`, user only, on) turns it
off in two ways. A process started while it is off does not declare the capability. Each session
opened while it is off, and every side chat, carries `_meta.claudeCode.options.promptSuggestions
= false`, so Claude Code makes no extra request.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` (unchanged).

**Primary Dependencies**: no new dependency. `agent-client-protocol` 5.9 (pinned) gains the
`unstable_prompt_suggestions` feature in `[workspace.dependencies]` (R1). `gpui-kit` 0.13:
`TextareaState::insert` for an undoable insert (R6).

**Storage**: none. The setting is one key in the user's settings file. The suggestion is in memory
only (FR-010, R9).

**Testing**: `cargo test`. `coris_settings`: default, user only. `coris_agent`: the `NextMessage`
state table (FR-007), `one_line`, update parsing per the contract table, the capability and the
`_meta` `false` (recorded by the fake agent), the driver's event, dropping for children and
replays, the side fork's `false`. `coris_ui`: GPUI window tests with the fake agent's
`Step::suggest` for every User Story scenario that involves keys, focus or rendering
([quickstart](./quickstart.md)).

**Target Platform**: macOS and Linux; nothing platform-specific.

**Project Type**: desktop app (Cargo workspace).

**Performance Goals**: no work per keystroke beyond reading the composer's emptiness at render. One
small extra request per turn is the agent's, and only when on (SC-004).

**Constraints**: never send a suggestion without the user's Tab and Send (FR-003, SC-003). Never
move the chat or resize the composer when it appears (SC-005). No ACP type outside `acp.rs`.

**Scale/Scope**: at most one suggestion per session; the open sessions of each window.

## Constitution Check

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Parsing, the event, the state and its rules (`NextMessage`, `Moment`, `one_line`) and the setting are in `coris_agent` and `coris_settings`. `coris_ui` reads `shown(...)`, draws the line and forwards Tab, the click and Esc. |
| II. Core logic is tested | yes | Each rule has a unit test; the keys, focus, undo and settings page have window tests (Testing). |
| III. Untrusted until the user says | yes | The text is the agent's and is shown as plain text. A leading "/" or "@" runs nothing and opens no menu (edge case). It is sent only after Tab and Send. No permission rule changes. |
| IV. No credentials | yes | Nothing is stored or transmitted beyond what the user sends. |
| V. Protocols behind our own types | yes | `PromptSuggestionsUpdate`, `PromptSuggestion` and the capability stay in `acp.rs`; the driver and UI see `Option<String>` and `bool`. |
| VI. Simplicity | yes | No crate, trait or dependency. One feature flag on a pinned dependency, used in the same change. One small core module. The setting reuses `switch_row` and the user-only mechanism. |

No violation, so there is no Complexity Tracking table.

Post-design re-check: unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/059-prompt-suggestions/
├── plan.md
├── research.md                         # R1–R10
├── data-model.md                       # setting, NextMessage, Moment, events
├── quickstart.md                       # automated checks, manual walk-through
├── contracts/
│   └── acp-prompt-suggestions.md       # initialize, session _meta, the update and how it is read
└── tasks.md                            # /speckit-tasks
```

### Source Code (repository root)

```text
Cargo.toml                                 # agent-client-protocol: + "unstable_prompt_suggestions"
crates/coris_settings/src/lib.rs           # ChatSettings::suggest_next (default true); USER_ONLY += "chat.suggest_next"
crates/coris_agent/src/
├── suggestion.rs                          # new: NextMessage, Moment, one_line + table tests
├── lib.rs                                 # mod suggestion; re-exports
├── acp.rs                                 # initialize(suggest): capability; session meta(launch, suggest):
│                                          #   options.promptSuggestions=false; prompt_suggestions_update
│                                          #   → AgentUpdate::Suggestion(Option<String>)
├── process.rs                             # Spawn::suggestions
├── driver.rs                              # suggestions flag, AgentCommand/AgentProcess::set_suggestions,
│                                          #   side forks false, SessionEvent::Suggestion; drop for children/replay
└── testing.rs                             # Step::suggest; record the declared capability
crates/coris_ui/src/
├── agent_sessions.rs                      # SessionView.suggestion; on_session_event (arrive, spend on live state,
│                                          #   Clear); spend on send/steer/queue; set_suggestions; Spawn flag
├── composer.rs                            # UseSuggestion action, "tab" in "Suggestion > Input"; the grey line,
│                                          #   tooltip and "Tab" keycap; empty placeholder while shown
├── chat.rs                                # chat_key: Esc dismisses a shown suggestion (after popups, requests)
├── general_view.rs                        # "CHAT · USER ONLY": "Suggest the next message"
└── editing.rs                             # apply_settings → AgentSessions::set_suggestions
docs/ARCHITECTURE.md                       # Agents: what Coris declares for suggestions and when (FR-012)
```

**Structure Decision**: no new crate. `coris_agent::suggestion` is a file beside `queue.rs`, which
holds the queue rules the same way. The driver only forwards the text: whether it shows depends
on the composer, which only the UI knows, so the decision is a pure function over a `Moment` the
UI fills (FR-007).

## Design notes

**Arrival.** `acp::session_update` maps `PromptSuggestionsUpdate` to `AgentUpdate::Suggestion`
(R3). The driver sends `SessionEvent::Suggestion` for a top-level session that is not replaying.
`AgentSessions::on_session_event` ignores it for side chats, resolvers and the warm session. For
a listed session it calls `suggestion.arrive(text, queue non-empty)`, or drops it while the
setting is off, then `cx.notify()`.

**Spending.** In `on_session_event`, `State(s)` with `s.is_live_turn()` when the session was not
live spends it. So do `send_from`, steer, `send_queued`, `clear` / Start new conversation, and
`set_suggestions(false)`.

**Rendering.** The chat computes `Moment` from `SessionInfo` and the composer's value and asks
`shown`. When it returns a text: the textarea's placeholder is set to "" (beside
`sync_composer_placeholder`, which still owns "Ask <agent>" and the `040` text), the composer
wrapper adds the `Suggestion` key context, and an absolutely placed row over the first line
draws `one_line(text)` muted and cut with "…", a tooltip with the whole text, and
`keycap("Tab")` at the right, clickable (`composer-suggestion-tab`) (R7). Two editor groups
showing the same session read the same `SessionView`, so they agree.

**Keys.** `UseSuggestion` → `composer.insert(text)` (one undo step, cursor at end), then focus
(R6). Esc → `suggestion.dismiss()` in `chat_key`, after popups, the sub-agent pane, the side chat
and a waiting request; while a request waits no suggestion shows, so the existing Esc there is
unchanged.

**Setting.** `ChatSettings::suggest_next` (key `chat.suggest_next`) is in `USER_ONLY`, so
`strip_user_only` ignores it in workspace and folder files. The General page adds the section
after NOTIFICATIONS with `switch_row("suggest-next", "Suggest the next message", "One small extra
request after each turn", "chat.suggest_next", …)`; the caption ends in "USER ONLY", so it locks
at other scopes as `014` describes. `apply_settings` passes the value to `AgentSessions`, which
stores it, hands it to each new `Spawn`, sends `set_suggestions` to running processes and spends
every suggestion when it turns off (R5).

**Architecture.** `docs/ARCHITECTURE.md` gets a "Suggested next message (`059`)" item under
Agents: the capability and when it is declared, the `_meta` `false` and when it is sent, the
plain-text pick, and that the suggestion is never saved (FR-012).

## Spec adjustments found while planning

None needed to the behaviour. Two notes, added to the spec's Assumptions in this change:

- `031` (drafts in hidden sessions) is not built yet. Today's commit-message ask (`004` FR-014) is
  an ordinary visible turn of the selected session, so the suggestion after it is that of any
  turn. When `031` is built, its sessions are opened with `promptSuggestions: false` (R8).
- Turning the setting on reaches a session when it is opened again in an adapter process that
  started with the setting on; a process that started while off brings none until it starts
  again (R2). This is within US4.5 ("may come only after the session is reconnected").

## Adjustments found while building

- **Tab** is a capture of the textarea's own `IndentInline` (what `tab` dispatches in the input),
  as the list editing of `037` already does, instead of a new `UseSuggestion` action and a
  `Suggestion` key context. The effect is the same, and Tab keeps its present meaning whenever
  no suggestion is shown. No new keymap entry.
- **Placeholder.** `AgentSessionsEvent::SuggestionChanged(id)` is emitted when a suggestion
  arrives, ends or is dismissed, and when the setting changes. The shell then runs
  `sync_composer_placeholder`, which empties the placeholder while a suggestion would show.
  `TextareaState` has no public getter for its placeholder, so the window tests check the line
  and the composer text, not the placeholder string.
- **`AgentSessions::set_suggestions`** takes the context to emit that event. It also sends
  `set_suggestions` to every running process of the window.
- **`AgentProcess::in_process`** takes the `suggestions` flag, as `Spawn` does, so the window
  tests can start the fake with the setting off.
- **Unknown sessions.** A suggestion for an agent session id not yet known is buffered with
  the other updates, like any other update (no special case). A session that is still opening
  gets no prediction from the adapter.
- **`composer::render`** carries the suggestion in its existing settings tuple (clippy's
  argument limit).
