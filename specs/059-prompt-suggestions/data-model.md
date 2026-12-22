# Data model: Suggested next message (059)

All of it lives in memory. Nothing is saved with the session, in the state database or in a log
(FR-010, research R9).

## `chat.suggest_next` (setting, `coris_settings`)

| Field | Type | Default | Rule |
|---|---|---|---|
| `ChatSettings::suggest_next` | `bool` | `true` | User only: the key joins `USER_ONLY`, so a workspace or folder file that sets it is ignored and the General page locks the section at those scopes (`014`). Saved at once, like every switch row. |

## `NextMessage` (`coris_agent::suggestion`)

One per session, in `SessionView` (not `SessionInfo`, which is saved).

| Field | Type | Meaning |
|---|---|---|
| `text` | `Option<String>` | The suggestion as the agent sent it, line breaks included. `None`: nothing held. |
| `dismissed` | `bool` | Esc was pressed while it showed. Lifted when the agent sends a new text. |

### Transitions

| Event | Effect |
|---|---|
| `arrive(Some(t), queued: false)` | `text = Some(t)`, `dismissed = false` |
| `arrive(Some(_), queued: true)` | nothing kept (US3.2) |
| `arrive(None, _)` (withdrawal, empty list, blank or no plain-text suggestion) | `text = None` |
| `spend()`: a message sent (Send, Steer, the queue), the state becomes a live turn, Clear, Start new conversation, setting off | `text = None`, `dismissed = false` |
| `dismiss()`: Esc while shown | `dismissed = true` |
| Tab, a click on the key, typing, deleting, undo | no change: only the composer's text changes |

### `Moment` and `shown`

`NextMessage::shown(&Moment) -> Option<&str>` returns the text when all hold, else `None`:

| `Moment` field | Source in `coris_ui` | Shown only when |
|---|---|---|
| `composer_empty` | the textarea's value is empty (attachments do not count) | `true` |
| `live_turn` | `SessionInfo.state.is_live_turn()` | `false` |
| `queued` | `SessionInfo.queue` has a message waiting | `false` |
| `waiting` | `pending_request()` or `pending_question()` | `false` |
| `enabled` | `chat.suggest_next` | `true` |

and `text` is `Some` and `dismissed` is `false`. FR-007's table test enumerates these fields.

`suggestion::one_line(&str) -> String`: line breaks (`\r\n`, `\n`, `\r`) become single spaces,
for the grey line only. Tab inserts `text` unchanged.

## Events (`coris_agent` driver → `coris_ui`)

| Item | Change |
|---|---|
| `acp::AgentUpdate::Suggestion(Option<String>)` | new, crate-private: the chosen text of a `prompt_suggestions_update` (research R3) |
| `SessionEvent::Suggestion(Option<String>)` | new, public: forwarded for a top-level session; dropped for a child session and during a replay |
| `Spawn::suggestions: bool` | new: whether the process declares the capability (research R2) |
| `AgentProcess::set_suggestions(bool)` | new command: whether sessions opened from now on carry `promptSuggestions: false` |

No ACP type leaves `acp.rs` (constitution V): the driver and the UI see `String` and `bool`.
