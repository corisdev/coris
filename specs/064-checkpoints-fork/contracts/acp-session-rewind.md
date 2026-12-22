# Contract: session rewind and the forks around it (064)

ACP types stay in `coris_agent::acp` (constitution V). Feature: `unstable_session_rewind` on the
pinned `agent-client-protocol` 5.9.

## `initialize`

```json
{ "clientCapabilities": { "session": { "cursors": {}, "rewind": {}, "...": "as before" } } }
```

## Cursors

`cursor_update` as in `028`, read additionally for `capabilities.rewind`:

| Update | Coris |
|---|---|
| `capabilities.fork` present | `fork_cursor` of the user message the anchor places (unchanged) |
| `capabilities.rewind` present | `rewind_cursor` of the same message |
| either absent in a later update for the same id | that cursor is cleared for that capability |

## `session/rewind`

Request `{ "sessionId": "<agent id>", "cursorId": "<rewind_cursor of entry ix>" }`; response `{}`.

| Answer | Coris |
|---|---|
| success | entries `ix..` become one `EarlierAttempt`; `SessionEvent::Cut(Ok)` |
| error (refused, method not found, cursor before a compaction) | nothing changes; `SessionEvent::Cut(Err(message))`, shown in a toast; the code is not restored |

A running turn is stopped by the agent as `session/cancel` would; the driver also cancels its
own turn first (US2.7, US3.9).

## Fork kept aside (before the rewind)

`session/fork { sessionId, cwd }` without a cursor, then `session/close` when offered. Its id is
the attempt's `agent_session`. A failed fork does not stop the cut: the attempt has no
`agent_session` and offers Undo of the code only.

## Undo

`session/load { sessionId: agent_session, cwd }` with the replay unseen (as a reconnect), then the
Coris session's `agent_session_id` becomes it. When load is not offered, `session/resume`.

## Fork from here

`session/fork { sessionId, cwd: <new worktree>, cursorId: <fork_cursor> }` (`028`), with the new
worktree as `cwd`.

## Summary for another agent

The first prompt of the fork: an embedded resource
`{ "uri": "coris://session-summary", "mimeType": "text/markdown", "text": "<summary>" }` before
the user's text; when the agent's prompt capabilities lack `embeddedContext`, the summary as a
text block before it.
