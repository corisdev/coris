# Implementation Plan: Side chat

**Branch**: `feat/029-side-chat` | **Date**: 2026-12-14 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/029-side-chat/spec.md`; the one open question was
settled on 2026-12-14 (no side chat when the fork cannot be made read only or asking).

**Design reference**: `shoaldev/shoal-design` @ `dae88b2`. Screens: `SideChat.dc.html` (cards 1–3),
`ChatDetails.dc.html` (card 2).

## Summary

A side chat is a fork of the session made with ACP `session/fork` without a cursor, so the agent
copies up to the latest position it can (R1). `coris_agent`'s driver opens it read only: edit,
command and unknown permission requests are refused with "Refused: the side chat is read only" and
file writes fail (R3); when the agent has a reading mode (or an asking one) the fork is switched to it
before the first question, and when every mode skips permissions the side chat is not offered (R4,
Clarifications). Closing cancels, closes and deletes the fork with the agent (R5). In the window,
`AgentSessions` keeps side chats beside its session list, so the sidebar, counts and saving never see
them (R2), and the chat renderer draws one as a 340 px panel right of the chat (R8). Insert puts an
answer into the main draft as a quote; Keep as a session moves the fork into the list (R7).

## Technical Context

**Language/Version**: Rust, edition 2024, the toolchain pinned in `rust-toolchain.toml` (unchanged).

**Primary Dependencies**: no new dependency. `agent-client-protocol` 5.9 with the features already
on (`unstable_session_fork`, `unstable_session_cursors`); `session/delete` is stable.

**Storage**: none; side chats are never saved. A kept one is saved as any session (`027`).

**Testing**: `coris_agent` unit and driver tests against the scripted fake agent (which gains
`delete`); `coris_ui` window tests for SC-005 (R12).

**Target Platform**: macOS and Linux (Windows not made harder).

**Project Type**: desktop application in a Cargo workspace; touches `coris_agent`, `coris_ui`,
`docs/ARCHITECTURE.md`.

**Performance Goals**: SC-002: the side chat shares the agent's process and event pump; the main
session's updates are not delayed by it.

**Constraints**: constitution III (no request approved on the user's behalf; refusing is allowed),
V (fork, close and delete stay inside `coris_agent`), `027` FR-018 (no replay).

**Scale/Scope**: about 4 driver commands, one pure function, one UI module for the panel's pieces,
three entry points.

## Constitution Check

| Principle | Check |
|---|---|
| I. Core crates do not depend on GPUI | Pass: the read-only rule, the mode choice, fork, close and delete are in `coris_agent`; the UI forwards. |
| II. Core logic is tested | Pass: `side_mode` unit tests and driver tests against the fake agent (R12). |
| III. Repository code is untrusted | Pass: the fork only loses permissions; nothing is approved for the user; not offered when the agent would act without asking. |
| IV. No credentials | Pass: none involved. |
| V. Protocol types stay inside | Pass: `fork_session`, `close`, `delete` use ACP types only inside `coris_agent::acp`. |
| VI. Simplicity | Pass: no new crate or trait; the panel reuses `chat::chat` through a `ChatKind` (R8) instead of a second renderer. |

Re-checked after Phase 1: unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/029-side-chat/
├── spec.md
├── plan.md              # this file
├── research.md          # R1–R12
├── data-model.md
├── quickstart.md
├── contracts/
│   └── ui.md            # entry points, panel, ids
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/coris_agent/src/
├── lib.rs               # AgentCaps.delete, SideMode, SessionModes::side_mode + tests
├── acp.rs               # fork_session cursor optional, close_session, delete_session, delete cap
├── driver.rs            # read_only sessions, fork_side, close_side, set_read_only, refusals
├── driver/tests.rs      # driver tests (R12)
└── testing.rs           # fake agent: delete capability and session/delete

crates/coris_ui/src/
├── agent_sessions.rs    # SideChat, AgentSessions.side, open/send/insert/close/keep, key, tests
├── chat.rs              # ChatKind, the panel's header, intro, Insert, chat + panel row
├── composer.rs          # placeholder and Read only chip for the side composer
├── menus.rs             # OpenSideChat handler while offered
├── groups_view.rs, split.rs  # pass ChatKind
└── theme.rs             # SIDE_CHAT_WIDTH / MIN / MAX, purple line token

docs/ARCHITECTURE.md     # Agents: the side chat
```

**Structure Decision**: existing crates and modules only.

## Complexity Tracking

None.
