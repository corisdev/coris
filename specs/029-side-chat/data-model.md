# Data model: Side chat

## Core: `coris_agent`

**`AgentCaps`** (existing) gains `delete: bool`, from `sessionCapabilities.delete`.

**`SideMode`** (new), what the fork's mode becomes (research R4):

| Variant | Meaning |
|---|---|
| `Set(String)` | send `session/set_mode` with this id before the first question |
| `Keep` | leave the mode the fork starts in |
| `Unavailable` | every mode skips permissions: no side chat for this session |

`SessionModes::side_mode(&self) -> SideMode`; unit tested for Claude Code's and Codex's modes,
no modes, and only skipping modes.

**Driver** (`AgentProcess`), new commands:

| Command | Effect |
|---|---|
| `fork_side(source, session, workdir, mode: Option<String>)` | `session/fork` without cursor; the new session is read only; with `mode`, `session/set_mode` answered before `Forked { from }` is emitted; failures fail the session |
| `close_side(session)` | cancel a running turn, `session/close` if `close`, `session/delete` if `delete`, forget it |
| `set_read_only(session, bool)` | Keep clears it |

Driver session record gains `read_only: bool`. Rules (R3): permission kinds Edit, Command, Other
→ Denied, reason `READ_ONLY_REASON` = "Refused: the side chat is read only"; `fs/write_text_file`
→ error. Read and Fetch follow the policy.

## UI: `coris_ui::agent_sessions`

**`SideChat`** (new), one per main session at most (FR-005):

| Field | Type | Notes |
|---|---|---|
| `main` | `SessionId` | the session it belongs to; key of `AgentSessions.side` |
| `view` | `SessionView` | its own id, transcript, composer, quotes; `info.agent_session_id` once forked |
| `forked_at` | `Option<u64>` | Unix ms when the fork was made; `None` before the first question ("up to now") |
| `pending` | `Option<OutgoingMessage>` | the first question while the fork is being made |
| `width` | `f32` | 340 by default, clamped to 280..=480 (FR-008) |

`AgentSessions` gains `side: HashMap<SessionId, SideChat>` and `hidden_forks: BTreeSet<String>`
(agent session ids of closed forks, left out of `listed()`). The resize drag carries a unit
`SideChatDrag`; a session has at most one side chat, so the drag needs no id. The close
confirmation is the shared destructive dialog, so no field records it.

**Offered** (entry points shown): the agent has fork and the main's `side_mode()` is not
`Unavailable`, and the main session is a chat session not in Done or read only.

## State transitions

```text
(none) ──open──▶ Open, not forked ──first question──▶ Forking ──Forked──▶ Open, forked
                       │                                 │  fail: question "Not sent", Retry
                       │                                 ▼
                       └──────────── close (no answers: at once; else confirm) ──▶ (none)
Open, forked ──Keep──▶ ordinary session in `sessions` (read only lifted, main's mode)
main ended / closed / deleted / quit ──▶ close without asking
```
