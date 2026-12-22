# Tasks: Checkpoints, restore and fork

**Input**: `specs/064-checkpoints-fork/` (`plan.md`, `spec.md`, `research.md`, `data-model.md`, `contracts/acp-session-rewind.md`, `quickstart.md`)

**Tests**: required by the constitution (II). Every task that adds core behavior ships its tests in the same change. Interactive UI gets GPUI window tests with the fake agent. No test runs a real adapter.

**Format**: `- [ ] T### [P?] [US?] description (paths)`. `[P]` = different files, no dependency on an unfinished task.

## Phase 1: Setup

- [x] T001 Add `"unstable_session_rewind"` to the `agent-client-protocol` features in `Cargo.toml` `[workspace.dependencies]` (research R1); first used in T005

## Phase 2: Foundational (blocks every user story)

- [x] T002 [P] `coris_git::checkpoint` in new `crates/coris_git/src/checkpoint.rs`: `save`, `exists`, `changes`, `restore`, `restore_onto_head`, `remove` (data-model "Checkpoint"; research R3, R4). Tests from quickstart's core table: tracked/untracked/ignored, SC-001 (HEAD, branch, index bytes, stash unchanged), FR-002 (hooks and `core.fsmonitor` never run), US1.7 (no change → same id), SC-003 round trip, `only`, a removed linked worktree, unborn HEAD, and an ignored timing test for SC-002
- [x] T003 [P] Conversation in `crates/coris_agent/src/conversation.rs`: `Entry::User.checkpoint` (saved) and `.rewind_cursor` (not saved); `Update::Cursor.rewind`; `Update::Checkpoint(CheckpointRef)` on the last user entry; `Entry::EarlierAttempt`; `Conversation::cut(ix, attempt)` and `uncut(attempt_ix)`; a `UserPrompt` clears `undo` on every attempt. Tests: rewind cursor placement and clearing, cut moves `ix..` into one attempt, uncut puts them back in place, undo cleared by the next prompt, attempt counts (messages)
- [x] T004 [P] `SessionInfo.parent`, `SessionInfo.checkpoints` (not saved), `AgentCaps.rewind` in `crates/coris_agent/src/lib.rs`; `OutgoingMessage.context` in `crates/coris_agent/src/compose.rs` and its prompt parts (embedded resource or a leading text block, contract "Summary"). Tests: saved session round trip keeps `parent`; `compose_prompt` with context for both prompt capabilities
- [x] T005 ACP in `crates/coris_agent/src/acp.rs`: declare `session.rewind`; read `capabilities.rewind` on cursors into `Update::Cursor.rewind`; `Conn::rewind(session, cursor)` (contract) (depends on T001, T003). Tests: the declared capability; cursor parsing
- [x] T006 Fake agent in `crates/coris_agent/src/testing.rs`: a `rewind` option that announces rewind cursors before each user message and answers `session/rewind` by dropping the history from that message (recorded in `Script::calls` as `rewind:<cursor>`); record the `cwd` of `session/fork` (depends on T005)
- [x] T007 Driver in `crates/coris_agent/src/driver.rs`: `checkpoints` flag with `Open`/`Fork`; checkpoint before the prompt (`Done::Checkpointed`, research R2) with `SessionEvent::Checkpoint`; a Stop while saving sends nothing; `Cut { session, ix, keep }` (fork at the end when `keep` and the agent forks, close it, rewind, cut) with `SessionEvent::Cut`; `Uncut` (load the kept fork unseen, put entries back) (depends on T002, T003, T005, T006). Tests in `crates/coris_agent/src/driver/tests.rs`: checkpoint id on the user entry before the fake sees the prompt; failure notice and the prompt still sent; Cut sends fork then rewind and leaves one attempt; Cut refused leaves the conversation; Uncut re-attaches to the kept fork
- [x] T008 [P] `transcript::summary(title, entries)` in `crates/coris_agent/src/transcript.rs` (research R8). Tests: messages in full, replies cut, tool calls as lines, the 24 KB limit

**Checkpoint**: the core saves, cuts, restores and summarises; nothing is drawn yet.

## Phase 3: User Story 1 — A checkpoint before every message (P1) 🎯 MVP

- [x] T009 [US1] Pass `checkpoints` when opening chat sessions in `crates/coris_ui/src/agent_sessions.rs` (research R10: discoverable non-bare repository, chat, not read-only, not side chat); mirror `SessionEvent::Checkpoint` failures as a notice toast (US1.6). Window tests: US1.1, US1.5
- [x] T010 [US1] Checkpoint line and toolbar in `crates/coris_ui/src/chat.rs`: "Checkpoint · <time>" with the `history` icon and tooltip (US1.3); the bordered group with Edit message, Restore checkpoint, Fork from here, Copy, each shown only when usable (US1.4, FR-004); a checkpoint found missing shows plain time (research R9). Window tests: US1.3, US1.4

## Phase 4: User Story 2 — Edit an earlier message (P1)

- [x] T011 [US2] Inline editor in `crates/coris_ui/src/chat.rs` and `crates/coris_ui/src/agent_sessions/checkpoints.rs`: `SessionView.editing`, the textarea with the message, the "Also restore the code to <time>" tick and hint, Cancel/Send, the "<N> messages after this one move to an earlier attempt" line; Esc cancels; Send stops a running turn, restores the code when ticked, `Cut`, then prompts the new text (US2.1–2.7). Edit replaces `028`'s fork-into-a-new-session. Window tests: US2 independent test, US2.4, US2.5, US2.6

## Phase 5: User Story 3 — Restore to a checkpoint (P1)

- [x] T012 [US3] Restore dialog in `crates/coris_ui/src/dialog.rs`: title, Conversation and Code ticks, file list with sizes, hand-edited files in yellow with their own unticked tick, the warning, main button following the ticks, the turn-will-stop line (US3.1–3.3, 3.6, 3.8, 3.9)
- [x] T013 [US3] Restore flow in `crates/coris_ui/src/agent_sessions/checkpoints.rs`: save "now", compute changes split by the review store (research R5), restore ticked files, `Cut` with the message back in the composer (research R11), reload open buffers of restored files (US3.4, 3.5)
- [x] T014 [US3] Divider "Restored to <time> · Undo" and the "Earlier attempt · N messages · +lines" row with Fork it, unfolding read-only (US3.7) in `crates/coris_ui/src/chat.rs`; Undo restores code and/or `Uncut`. Window tests: US3 independent test, US3.6, US3.8

## Phase 6: User Story 4 — Fork from here (P2)

- [x] T015 [US4] Fork dialog in `crates/coris_ui/src/dialog.rs`: Name, Agent (segmented), From, Branch (taken name disables Fork session), the tick with its hint (US4.1, 4.2)
- [x] T016 [US4] Fork flow in `crates/coris_ui/src/agent_sessions/checkpoints.rs`: trust check, `add_worktree` at the checkpoint's HEAD, `restore_onto_head`, then `fork` at the cursor with the new cwd or a new session whose first message carries the summary; `parent` set (US4.3–4.5) (depends on T008)
- [x] T017 [US4] Entry points: message toolbar, session header "⋯" "Fork session…" (latest checkpoint) in `crates/coris_ui/src/session_menu.rs`, Earlier attempt "Fork it"; forks listed indented under their parent in `crates/coris_ui/src/sessions.rs` (US4.6, 4.7, 4.8). Window tests: US4 independent test, US4.5

## Phase 7: Polish

- [x] T018 Delete a session's checkpoints with the session (FR-011) in `crates/coris_ui/src/agent_sessions.rs`; test
- [x] T019 `docs/ARCHITECTURE.md`: Agents "Checkpoints, rewind and fork (`064`)"; `coris_git` row; Dependencies row for the new feature flag; the `git2` write deviation
- [x] T020 Quality gates: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`
- [x] T021 A checkpoint found missing (its ref deleted or the repository rewritten) shows the plain time and hides Restore and Fork (research R9); today Restore and Fork report the missing checkpoint in a toast instead

## Dependencies

T001 → T005 → T006 → T007. T002, T003, T004, T008 in parallel. US1 needs T007; US2 and US3 need US1; US4 needs T008 and US1.
