# Implementation Plan: Chat details: messages, composer and transcript

**Branch**: `feat/028-chat-details` | **Date**: 2026-12-13 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/028-chat-details/spec.md`, built on `027-agent-sessions`.

**Design reference**: `shoaldev/shoal-design` @ `b0b3d17`. Screens: `ChatDetails.dc.html` (cards 1–7, 9) and `AgentFlow.dc.html` (cards 1, 8, 9).

**References**: the ACP crates 5.9.0 / schema 1.25.0 and the Claude Code adapter 0.117.1, read for what the agent really offers ([research.md](./research.md)).

## Summary

The chat gains instant sending with Retry, a queue that Coris owns and can steer, a message toolbar with Copy and Edit by fork, turn headers and footers, quotes, attachments, "@" mentions, inline skill tokens, and a session "⋯" menu (rename, copy, export, clear, compact, archive). All the logic is pure code in `coris_agent`; `coris_ui` only renders it.

- **`coris_agent`**
  - New modules:
    - `compose`: drafts, triggers, attachment checks, mention resolution (`resolve_mention`), prompt composition (R4, R10, R11);
    - `queue`: `MessageQueue` (R3);
    - `transcript`: Markdown, collapse, session context, context fill, the before-clear copy (R7, R8, R13).
  - `conversation`:
    - richer user entries (send state, message id, fork cursor);
    - `TurnRecord`;
    - `Compaction` entries;
    - the cursor and echo updates (R2, R5, R6, R9).
  - `driver`:
    - prompts with parts, `Accepted` and `SendFailed`;
    - steer via `_session/steering` with a fallback to a prompt;
    - `fork` at a cursor;
    - `clear`;
    - turn outcomes.
  - `acp`:
    - the new capabilities, both read and advertised;
    - `PromptPart` to `ContentBlock` (images base64-encoded);
    - cursor, compaction and echo conversion.
  - `saved`: version 2.
  - The fake agent gains capabilities, echo ids, cursors, compaction, steering, fork and close.
- **`coris_git`**: `diff_to(rev)`, for the Changes mention (R11).
- **`coris_terminal`**: `last_lines(n)`, for the Terminal mention (R11).
- **`coris_ui`**:
  - `chat.rs`: message states, the toolbar, collapse, turn header and footer, the selection menu, the compaction divider.
  - `composer.rs`: attachments, quotes, "+", "@" and "/" menus with inline tokens, paste and drop, the queue, the context-full hint.
  - A new `session_menu.rs` for the "⋯" menu, Rename, Export and Clear.
  - `history.rs`: Archived and Unarchive.
  - `editor.rs`: records `EditorCopy`.
  - `agent_sessions.rs`: wires the queue, fork, clear and capabilities.

## Technical Context

**Language/Version**: Rust, edition 2024, with the toolchain in `rust-toolchain.toml` (unchanged).

**Primary Dependencies**:
- `agent-client-protocol` 5.9 gains the features `unstable_session_fork` and `unstable_session_cursors` (R1).
- New for `coris_agent`: `base64` 0.22, pinned in `[workspace.dependencies]` and already in `Cargo.lock` through `gpui` (R4).
- Already in use: `gpui-kit` 0.13 (`Textarea` inline tokens, `on_paste`, `ExternalPaths`, `TextViewState::selected_text`), `git2` and `serde_json`.

**Storage**:
- `SavedSession` version 2 in the existing `agent_session` table (R14). There is no schema change.
- Exports are written only where the user chooses (FR-014).

**Testing**:
- **`coris_agent` unit tests**:
  - `trigger_at`, filtering, `mention_kinds` per capability, attachment limits and states;
  - `compose_prompt` for every row of the R4 table;
  - `MessageQueue` for every operation and outcome;
  - `Conversation` with cursors, echoes, compaction and the turn record;
  - transcript Markdown, export format, `collapse`, `session_context`, `context_fill`, the before-clear copy;
  - saved v1 → v2.
- **Driver tests with the in-process fake**: accepted and failed sends, Retry; steer injected and steer fallen back; fork at a cursor; clear (close, then new); compaction; the turn record (model, cost); a send while starting.
- **`coris_git`**: `diff_to`. **`coris_terminal`**: `last_lines`.
- **`coris_ui` window tests**: the list in contracts/ui.md (SC-007), including the capability-less agent (SC-004).

**Target Platform**: macOS and Linux desktop.

**Project Type**: a desktop application in a Cargo workspace.

**Performance Goals**:
- A sent message is drawn within one frame (SC-002): it is appended before any process work.
- An export of 2,000 entries takes under 1 s (SC-005).
- Mentions are resolved off the main thread at Send.
- Images are base64-encoded on the driver thread.

**Constraints**:
- No context is added that the user did not attach, mention or quote (FR-012), and no URL is fetched.
- Coris spends no tokens of its own (027 FR-018): Compact is a prompt only on the user's click, and Clear sends no prompt.
- No capability is imitated (FR-018).
- ACP types stay in `acp.rs` (constitution V).
- `unsafe` is forbidden.

**Scale/Scope**:
- 3 new core modules and 1 new UI module.
- 2 small additions to other core crates.
- One dependency, plus two features.

All Technical Context items are resolved in [research.md](./research.md).

## Constitution Check

| Principle | Status |
|---|---|
| I. Core crates without GPUI | Pass. The queue, compose rules, triggers, transcript, collapse, session context and context fill live in `coris_agent`. The views mirror `Draft` into gpui-kit tokens and forward actions. |
| II. Core logic tested | Pass. Every pure module has unit tests. The driver paths are tested against the fake agent, which gains capabilities, cursors, steering, fork, close and compaction. The UI has window tests (SC-007). The real adapter is checked by hand (quickstart §4). |
| III. Untrusted repositories | Pass. Nothing runs on open or restore. A read-only "(before clear)" copy never connects. Fork, steer and clear run only on a user action, and permissions are unchanged. |
| IV. No credentials | Pass. No new storage beyond transcripts. Attachments are read only at Send and are not logged, because the traffic log already redacts and truncates. |
| V. Library types behind ours | Pass. `PromptPart`, `CursorAnchor`, `Compaction` and `AgentInfo` are Coris types. `_session/steering` is built in `acp.rs` with `UntypedMessage`. `git2` stays in `coris_git`. |
| VI. Simplicity | Pass. No new crate or trait. One dependency (`base64`), which is used in this change. The queue is a plain struct. Mention sources are plain values the UI gathers, not a trait. |
| Platforms | Pass. Paths go through `std::path`, `file://` URIs are built from absolute paths with no hard-coded separator, and drop and paste go through gpui. |

Re-checked after the Phase 1 design: unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/028-chat-details/
├── plan.md
├── research.md            # R1–R14
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── core-api.md
│   └── ui.md
└── tasks.md               # /speckit-tasks
```

### Source Code

```text
Cargo.toml                                   # acp features unstable_session_fork + unstable_session_cursors; base64 0.22
crates/coris_agent/Cargo.toml                # base64
crates/coris_agent/src/compose.rs            # new: Draft, tokens, mentions, attachments, trigger_at, compose_prompt, EditorCopy
crates/coris_agent/src/queue.rs              # new: MessageQueue
crates/coris_agent/src/transcript.rs         # new: Markdown, export, collapse, session_context, context_fill, before_clear_copy
crates/coris_agent/src/conversation.rs       # User entry state/message_id/fork_cursor; TurnRecord; Compaction; Cursor, UserEcho updates
crates/coris_agent/src/driver.rs             # prompt parts, Accepted/SendFailed, steer, fork, clear, TurnEnded, turn record
crates/coris_agent/src/acp.rs                # capabilities; PromptPart → ContentBlock; cursor/compaction/echo; steering request; fork; close
crates/coris_agent/src/lib.rs                # SessionInfo fields; re-exports
crates/coris_agent/src/saved.rs              # VERSION 2, defaults
crates/coris_agent/src/testing.rs            # caps, echo ids, cursors, steering, fork, close, compaction, AcceptLate, RefusePrompt
crates/coris_agent/src/driver/tests.rs       # new driver tests
crates/coris_git/src/lib.rs, diff.rs         # diff_to
crates/coris_terminal/src/lib.rs             # last_lines
crates/coris_ui/src/chat.rs                  # message states, toolbar, collapse, header/footer, selection menu, compaction divider
crates/coris_ui/src/composer.rs              # attachments, quotes, + / @ / "/" menus, tokens, paste, drop, queue rows, context full
crates/coris_ui/src/session_menu.rs          # new: ⋯ menu, rename, copy, export, clear dialog, archive
crates/coris_ui/src/agent_sessions.rs        # send path, queue wiring, fork, clear, before-clear copy, capabilities, window tests
crates/coris_ui/src/history.rs               # Archived label, Unarchive
crates/coris_ui/src/editor.rs                # record EditorCopy on copy
crates/coris_ui/src/theme.rs                 # toolbar, thumbnail, quote bar, token colors, opacities
docs/ARCHITECTURE.md                         # Agents: queue/steer, fork at cursors, compaction, prompt content; deps table (base64, acp features)
```

**Structure Decision**:
- `compose`, `queue` and `transcript` are separate modules because each has its own tests and its own callers. `queue` is used by the UI and by `saved`; `transcript` by copy, export, mentions and clear.
- The "⋯" menu gets its own UI module (`session_menu.rs`) because `chat.rs` is already 2,600 lines and the menu owns a dialog and a file write.

## Phases

1. **Core foundations**: the features and `base64`; `compose` (drafts, triggers, attachments, `compose_prompt`), `queue` and `transcript`, with unit tests; `saved` v2.
2. **Conversation and protocol (US1, US2)**: the user entry states, message ids, `TurnRecord`, `Compaction` and `Cursor` updates; in `acp.rs` the capabilities, parts to blocks, and cursor, echo and compaction conversion; in the driver `Accepted`, `SendFailed`, `TurnEnded` and the turn record; the fake agent's additions; tests.
3. **Steer, fork and clear (US1, US2, US6)**: `_session/steering` with its fallback; `session/fork` at a cursor, with cursors kept during replay; `clear` (close, then new); tests.
4. **Other cores**: `coris_git::diff_to` and `coris_terminal::last_lines`, with tests.
5. **UI: sending and the queue (US1)**: instant entries, Sending and Failed with Retry, the queue rows and keys, Resume queue, Steer, the status line "Sending…". Window tests.
6. **UI: messages and turns (US2)**: the toolbar, Copy, Edit by fork, times, collapse, turn header and footer. Window tests.
7. **UI: quotes, attachments and mentions (US3, US4, US5)**: the selection menu and Quote; "+", drop and paste; thumbnails and warnings; the "@" and "/" menus with tokens; recording editor copies; resolving mentions at Send. Window tests.
8. **UI: the session menu (US6)**: Rename, Copy transcript, Export, Clear with the before-clear copy, Compact and context full, the compaction divider, Archive and Unarchive in the history. Window tests.
9. **Polish**: update Deviations and `ARCHITECTURE.md`; compare with `shot`; walk through quickstart §4 with the real adapter.

## Deviations to record in `spec.md`

Expected now; to be confirmed while building.

| Where | Design | Built | Why |
|---|---|---|---|
| "@" menu | Symbols and Problems | Not listed | `coris_lsp` is a stub until M2 (R11); US5.1 hides them without a running server |
| Attachments after restart | Thumbnails | Pasted images become a chip; unsent ones read "no longer available" | Image bytes are not saved in the transcript (R10, R14) |

## Complexity Tracking

There are no violations. Choices noted for review:

- **Unstable ACP features** (`unstable_session_fork`, `unstable_session_cursors`). Edit depends on them by clarification. They are confined to `acp.rs`, so a schema change touches that file alone (ARCHITECTURE Risks).
- **An extension method** (`_session/steering`). It is not in the ACP schema. It is sent only when the agent advertises `_meta.steering.supported`, and it falls back to `session/prompt` when the turn has already ended.
- **Coris's own queue instead of the adapter's prompt queueing.** Only Coris's queue can be edited, reordered, paused and saved, as the spec requires (R3).
