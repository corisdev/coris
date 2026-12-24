# Implementation Plan: Checkpoints, restore and fork

**Branch**: `feat/064-checkpoints-fork` | **Date**: 2026-12-22 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/064-checkpoints-fork/spec.md`

**Design reference**: `shoaldev/shoal-design` @ `3f880c2`: `screens/Checkpoints.dc.html` cards 1–4
and the protocol notes; `screens/Main.dc.html` (checkpoint line, restore and fork dialogs).

## Summary

Before each prompt the driver saves the session's working copy as a commit on
`refs/coris/checkpoints/<session>` with `git2` and a temporary index: tracked and untracked files,
no hook, nothing the user sees in git (R2, R3). The user message shows "Checkpoint · <time>" and a
toolbar with Edit message, Restore checkpoint, Fork from here and Copy. Coris declares ACP's
unstable `session.rewind`; the Claude Code adapter 0.119.0 then marks cursors it can rewind to,
and `session/rewind` cuts the same session before a message (R1). Before cutting, the driver forks
the conversation at its end and keeps that fork, so the dropped part becomes an Earlier attempt
that can be undone or forked (R6). Code is restored by writing the files that differ between two
checkpoint trees, never through `git checkout` (R4). Fork from here creates a branch and worktree
at the checkpoint's HEAD, writes the checkpoint's files into it, and forks the agent's
conversation at the cursor, or sends Coris's own summary to another agent (R7, R8).

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml`.

**Primary Dependencies**: no new dependency. `agent-client-protocol` 5.9 gains the
`unstable_session_rewind` feature in `[workspace.dependencies]` (R1). `git2` 0.21 (in use) for
checkpoints. `gpui-kit` 0.13 for the inline editor and dialogs.

**Storage**: checkpoints in the repository's object store under a hidden ref; their ids and the
Earlier attempts in the saved transcript (existing SQLite JSON); `SessionInfo.parent` with the
session.

**Testing**: `cargo test`; `coris_git` on temporary repositories (with hooks and an fsmonitor
that must not run); `coris_agent` conversation and driver tests with the fake agent (rewind,
fork, capability); `coris_ui` GPUI window tests per [quickstart](./quickstart.md).

**Target Platform**: macOS and Linux; paths through `std::path`.

**Project Type**: desktop app (Cargo workspace).

**Performance Goals**: SC-002: under 300 ms added before a prompt for 10,000 files with few
changes (stat cache of a copied index, in-process `git2`, off the driver and UI threads).

**Constraints**: never touch HEAD, the branch, the index or the stash; run nothing from the
repository; never imitate a rewind the agent does not offer; no ACP type outside `acp.rs`.

**Scale/Scope**: one checkpoint per message per session; one ref per session.

## Constitution Check

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Checkpoints in `coris_git::checkpoint`; the cut, the attempt, the summary, cursors and the driver flow in `coris_agent`. `coris_ui` draws the line, the toolbar, the inline editor, the dialogs and the attempt, and forwards actions. |
| II. Core logic is tested | yes | Quickstart's core tables; window tests for each User Story. |
| III. Untrusted until the user says | yes | A checkpoint and a restore run nothing from the repository (`git2`, no hooks, filters or fsmonitor). Creating a fork's worktree runs `git` and keeps `027`'s trust check. Nothing is auto-approved. |
| IV. No credentials | yes | Nothing stored or sent. |
| V. Protocols behind our own types | yes | Rewind types stay in `acp.rs`; the driver sees `rewind_cursor: Option<String>` and `Cut`. `git2` types stay in `coris_git`. |
| VI. Simplicity | yes, one noted deviation | No crate, trait or dependency; one feature flag on a pinned dependency used in the same change. One new module (`coris_git::checkpoint`). See Complexity Tracking. |

Post-design re-check: unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/064-checkpoints-fork/
├── plan.md
├── research.md                    # R1–R11
├── data-model.md
├── quickstart.md
├── contracts/acp-session-rewind.md
└── tasks.md                       # /speckit-tasks
```

### Source Code (repository root)

```text
Cargo.toml                                  # agent-client-protocol: + "unstable_session_rewind"
crates/coris_git/src/
├── checkpoint.rs                           # new: save, exists, changes, restore, restore_onto_head, remove
└── lib.rs                                  # mod checkpoint; pub use
crates/coris_agent/src/
├── acp.rs                                  # session.rewind capability; cursor rewind; rewind(); summary resource
├── conversation.rs                         # Entry::User.checkpoint/rewind_cursor; Entry::EarlierAttempt; cut/uncut
├── driver.rs                               # checkpoint before prompt (Done::Checkpointed); Cut; Uncut; events
├── compose.rs                              # OutgoingMessage.context → prompt parts
├── transcript.rs                           # summary(entries)
├── testing.rs                              # fake: rewind capability and request, record forks' cwd
└── lib.rs                                  # SessionInfo.parent, .checkpoints; AgentCaps.rewind
crates/coris_ui/src/
├── agent_sessions.rs                       # checkpoints flag on open; cut/restore/undo/fork orchestration; delete ref
├── agent_sessions/checkpoints.rs           # new: restore and fork flows split from agent_sessions.rs
├── chat.rs                                 # checkpoint line, toolbar buttons, inline editor, divider, attempt row
├── dialog.rs                               # restore_checkpoint(), fork_session()
├── sessions.rs                             # forks indented under their parent
└── session_menu.rs                         # "Fork session…"
docs/ARCHITECTURE.md                        # Agents: checkpoints, rewind, fork; coris_git row
```

**Structure Decision**: one new core module (`coris_git::checkpoint`, git plumbing like `merge`
and `rebase`); the rest extends the files that already own conversations, the driver and the chat.
`agent_sessions.rs` is past 10,000 lines, so the new flows go in a sibling module as
`side_chat.rs` does.

## Design notes

**Checkpoint on send.** `Session.checkpoints` comes from the UI with `Open`/`Fork`. In
`begin_turn`, when on: draw the message, set Running, spawn the save on a thread, push
`Done::Checkpointed`. On it: set the entry's `checkpoint` (Update::Checkpoint), or emit a notice
"No checkpoint was saved: <reason>"; then `conn.prompt` unless a cancel came meanwhile.

**Toolbar.** `toolbar()` gains Restore checkpoint (`discard`-style `history` codicon) and Fork from
here (`repo-forked`) beside Copy and Edit, in the bordered group of the design. Edit shows with a
rewind cursor; Restore with a checkpoint (Code) or a rewind cursor (Conversation); Fork with a
checkpoint that exists. The time line reads "Checkpoint · <time>" with the `history` icon and the
tooltip.

**Inline edit.** `SessionView.editing` holds a textarea filled with the message; the bubble is
replaced by it, the tick, Cancel and Send. Send: stop a running turn, `restore code` (if ticked)
then `Cut` and, on `Cut(Ok)`, prompt the new message. Esc / Cancel drop `editing`.

**Restore.** The dialog's file list comes from `checkpoint::changes(now, checkpoint)` computed on
open (after saving "now" as a checkpoint), split by the review store into agent and hand files
(R5). Restore: stop the turn if running; code → `restore(now, checkpoint, ticked)`;
conversation → `Cut` with the composer receiving the message (R11). The attempt keeps `now` as
`code`. Undo → `restore(checkpoint, now)` and/or `Uncut`.

**Fork.** Dialog values → `fork_session` in `checkpoints.rs`: trust check, `add_worktree` on a
background task, `restore_onto_head`, then either `fork` at the cursor (same agent, tick on) or a
new session with `pending_context` set to the summary, which the first Send attaches.

**Delete.** Deleting a session calls `checkpoint::remove` in the background.

## Spec adjustments found while planning

- **Rewind is the protocol's `session/rewind`** (R1), not only `_session/rewind`; the spec's
  Assumption is updated. Claude Code ≥ 0.119.0 offers it.
- **Restore › Conversation drops the message too** and puts it back in the composer (R11);
  US3.4 is updated. A rewind can only cut before a user message.

## Complexity Tracking

| Violation | Why Needed | Simpler Alternative Rejected Because |
|---|---|---|
| `coris_git` writes objects and a ref with `git2`, not the `git` CLI (`CLAUDE.md` Git rule) | FR-002: no hook may run, and nothing from the repository's config (fsmonitor, filters) may run in a folder that may be untrusted; SC-002 speed | The CLI runs `core.fsmonitor` and filter drivers from `.git/config`, and four processes per message; `git stash create` omits untracked files |
