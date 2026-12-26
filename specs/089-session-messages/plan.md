# Implementation Plan: Between sessions

**Branch**: `feat/089-session-messages` | **Date**: 2026-12-26 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/089-session-messages/spec.md`

**Design reference**: `shoaldev/shoal-design` @ `94ba595`: `screens/SessionMessages.dc.html` cards 1–12.

## Summary

The open questions are answered (research R1 to R5). Coris gives an agent its tools over the ACP pipe that is already open, with a new id for each
session, so a call is known by where it came from. A module `between` in `coris_agent` decides, counts and words everything; the driver carries calls and
answers; `AgentSessions` does what was decided; `coris_ui` draws it. Claude Code's own way between sessions is switched off in Coris.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml`.

**Primary Dependencies**: none new. `agent-client-protocol` gets its feature `unstable_mcp_over_acp`.

**Storage**: a new entry in the saved transcript, a field in a message and in a queue row; four keys in `permissions`. No new table.

**Testing**: `cargo test` with the fake agent, which calls the tools over `mcp/message`; GPUI window tests; one ignored test with the real adapter
([quickstart](./quickstart.md)).

**Target Platform**: macOS and Linux; nothing that is harder on Windows.

**Project Type**: desktop app (Cargo workspace).

**Performance Goals**: a call that needs no question is answered at once; numbers for archiving are measured off the interface's thread.

**Constraints**: nothing is delivered, listed, read or archived before the user allowed it (SC-003).

**Scale/Scope**: a workspace with up to some hundred sessions; seven user stories.

## Constitution Check

*Checked before research and again after the design: passes.*

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Rules, count, delivery and words are in `coris_agent::between`; the interface does and draws. |
| II. Core logic is tested | yes | The table of the quickstart; window tests of FR-020. |
| III. Untrusted until the user says | yes | No tools in a folder that is not trusted, looked at again at each call. Message and archive cannot be allowed in a file. The driver's "allow once" to the agent's question allows nothing: Coris decides at the call (R4). |
| IV. No credentials | yes | No token exists. The server's id stays in memory and out of the log; so do the texts. |
| V. Protocols behind our own types | yes | `mcp/message` is read and answered in `acp`; the driver gets a tool's name and its arguments. |
| VI. Simplicity | yes | One module in core and two in the interface, no trait, no new crate or dependency. |

## Project Structure

### Documentation (this feature)

```text
specs/089-session-messages/
├── spec.md
├── plan.md
├── research.md            # R1–R10
├── data-model.md
├── contracts/{wire,core-api,ui}.md
├── quickstart.md
└── tasks.md
```

### Source Code (repository root)

```text
crates/coris_agent/src/
├── between.rs                       # NEW: calls, decision, count, delivery, words
├── between/tools.rs                 # NEW: the tools, their arguments and limits
├── acp.rs, acp/{v1,v2}.rs           # the server in session requests, mcp/message, Claude Code's options
├── driver.rs                        # calls that wait, the agent's own question
├── conversation.rs, saved.rs        # Entry::Session
├── compose.rs, queue.rs             # OutgoingMessage.from, QueuedMessage.kept
├── permissions.rs, mcp.rs           # four actions; McpLaunch.own, the reserved name
├── process.rs, transcript.rs        # the log, the export
└── testing.rs                       # a step that calls a tool
crates/coris_agent/tests/acp_versions.rs   # ignored: one real call
crates/coris_ui/src/
├── send_to_session.rs               # NEW: the picker, the text in the other message box
├── session_messages.rs              # NEW: cards, steps, the lines over the message box, suggested tasks
├── agent_sessions/between.rs        # NEW: does what was decided
├── agent_sessions.rs, chat.rs, composer.rs, sessions.rs, session_menu.rs, menus.rs, palette.rs, new_session.rs, permissions_view.rs
└── visual.rs
docs/ARCHITECTURE.md
specs/{015,027,028,065}-*/spec.md
site/content/docs/                   # chat, permissions, privacy
```

**Structure Decision**: a `Between` belongs to one window, as its sessions do. It is plain data in core; `AgentSessions` owns it.

## Design notes

**The call waits, not the message.** While the user is asked, or the ten are used up, the agent's tool call is open. So the sender is told once, with the
truth, and nothing has to be sent to it later. A stopped turn ends the question.

**One order of rules** for the first look and for the user's answer. A card that stood for an hour is decided with what is true now.

**The pause comes before the question.** At ten, "Continue" shows the whole waiting text and is the permission for it. Two questions for one message would
teach the user to press without reading.

**Archive means Done.** An agent's archive marks the session done, as `065` does, with or without a worktree. `028`'s "Archive session" of a session without a
worktree closes it; that stays the user's.

## Order of work

1. **US1**: ships alone.
2. The ground: actions, `between`, wire, driver, fake agent.
3. **US2, US3, US4 and the list of US5**: together.
4. **US5** rest, **US6**, **US7**.
5. Documents (FR-022), gates, screenshots, checks by hand.

## Risks

| Risk | Handling |
|---|---|
| Codex was read, not tried | Without the capability it gets no tools and US1 still works; by hand 2 |
| The protocol part is marked unstable | One feature of one crate, read in one module; without it the tools are gone and the rest stays |
| Claude Code renames `ListAgents` or the setting | Its messages would again go around Coris. The ignored test looks for the tool |
| An older Coris reads a session with such an entry | It cannot read it, as with every new kind of entry before |

## Spec adjustments found while planning

Made in `spec.md`, marked "Planning, 2026-12-26":

1. The assumptions "not tried yet" are replaced by R1 to R5.
2. The quote with its source is text in the message box (R6).
3. At ten messages Continue also allows the waiting one when the two are not allowed.
4. What happens after the call was answered reaches the agent with its next call (R10).
5. The limits of R9.

## Complexity Tracking

No violation.
