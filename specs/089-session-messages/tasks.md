# Tasks: Between sessions

**Input**: `specs/089-session-messages/` (`plan.md`, `spec.md`, `research.md`, `data-model.md`, `contracts/`, `quickstart.md`)

**Tests**: required by the constitution (II), FR-019 and FR-020. Every task ships its tests in the same change. The gates use the fake agent only.

**Format**: `- [ ] T### [P?] [US?] description (paths)`. `[P]` = different files, no dependency on an unfinished task.

## Phase 1: Setup

- [x] T001 The feature `unstable_mcp_over_acp` in `Cargo.toml`

## Phase 2: User Story 1 — Send text to another session (P1)

**Goal**: text into another message box, in two steps. **Independent test**: send an answer to a session of another agent: a quote with its source, the draft still there, nothing sent.

- [x] T002 [P] [US1] `Peer`, `handed` and the reasons a session cannot take text (`receive`) in new `crates/coris_agent/src/between.rs` (US1.3, 1.4; FR-002). Tests: one line, many, an empty and a full draft; each state
- [x] T003 [US1] The picker in new `crates/coris_ui/src/send_to_session.rs`: `contracts/ui.md` "Send to Session…"; the toast; "New session" (US1.1 to 1.7). Window tests: by keyboard, filter, a disabled row, none, Ctrl Enter, Esc (depends on T002)
- [x] T004 [US1] The command on a message, a selection, in "⋯", in the Session menu and the palette: `chat.rs`, `session_menu.rs`, `menus.rs`, `palette.rs`; "Draft" in `sessions.rs` (FR-001). Window tests: each place; the mark goes when sent or emptied (depends on T003)

**Checkpoint**: US1 ships alone.

## Phase 3: Foundational

- [x] T005 [P] Four actions in `crates/coris_agent/src/permissions.rs`: `never_allow`, `for_sessions` (`data-model.md` "Settings"; FR-007). Tests: by hand `allow`, each layer, each mode; the old six decide as before
- [x] T006 `SessionCall`, `Asked`, `parse`, `tools` in new `crates/coris_agent/src/between/tools.rs`: `Message.text`, `Task.prompt`, `Rename.name`, `Task.title`, `Task.reason`, `Read.last`, `Task.folder` as defined in `data-model.md` "Saved with the transcript". Tests: each limit; a sender in the arguments is ignored (depends on T002)
- [x] T007 `SessionStep`, `Between`, `World`, `list`, `read`, `Loss`, words in `between.rs`: `data-model.md` "How a call is decided", "The count", "Archive" (FR-006, FR-010, FR-013, FR-018, FR-019). Tests: the table of `quickstart.md` (depends on T005, T006)
- [x] T008 `Entry::Session`, `OutgoingMessage.from`, `QueuedMessage.kept` in `conversation.rs`, `compose.rs`, `queue.rs`, `saved.rs`, `transcript.rs`, as defined in `data-model.md` "Saved with the transcript" (research R7, R8; FR-011). Tests: there and back; a waiting step is saved as ended; "/compact"; recall leaves it out; the export names the sender (depends on T007)
- [x] T009 The wire, `contracts/wire.md`, in `acp.rs`, `acp/v1.rs`, `acp/v2.rs`; `McpLaunch.own` and the reserved name in `mcp.rs`; `AgentCaps.sessions`; Claude Code's options (research R1 to R5). Tests: each row, over both versions (depends on T001, T006)
- [x] T010 Calls in `driver.rs`: `SessionCall`, `CallGone`, `show_step`, `end_call`; the agent's question for these tools; what ends a call (`contracts/core-api.md`; FR-004, FR-005). The fake agent calls a tool: `testing.rs`. Tests: two sessions of one process; another server's id; stop, close, clear, cancel (depends on T008, T009)
- [x] T011 [P] The log without ids and texts in `process.rs` (`contracts/wire.md` "Traffic log"; FR-005, FR-016). Tests: each line of a whole turn

## Phase 4: User Stories 2, 3 and 4 with the list of 5 (P1)

**Independent test**: in Auto the card asks; Deny delivers nothing; "Allow for these two sessions" lets two fake agents talk until exactly ten were delivered.

- [x] T012 [US2] New `crates/coris_ui/src/agent_sessions/between.rs`: gives the server, decides, delivers, answers (US2.1 to 2.6, 5.2; FR-008, FR-012, FR-014). Window tests: SC-003 in every mode; idle, busy, a waiting permission (depends on T010)
- [x] T013 [US2] The cards for listing, reading and sending, the steps, the need-you count, the dialog of another session in new `crates/coris_ui/src/session_messages.rs` and `chat.rs` (`contracts/ui.md`; US2.1, 2.4, 2.6, 5.1; FR-008, FR-021). Window tests: each answer; 500 ms; the agent's own row is gone (depends on T012)
- [x] T014 [US3] The received card and the queue row, `session_messages.rs`, `composer.rs`; `Removed` to the sender (US3.1 to 3.5). Window tests: idle, busy, removed, no Edit, no steer (depends on T013)
- [x] T015 [US4] The line over the message box, the pause in both sessions (US4.1 to 4.5). Window tests: the independent test; Continue and Stop Messages from the other session; the user's word (depends on T014)

**Checkpoint**: US2, US3, US4 and the list ship together.

## Phase 5: User Story 5 — Read, rename, archive (P2)

- [x] T016 [US5] Reading and renaming with Undo and "Always allow renaming" (US5.3, 5.4). Window tests: each (depends on T013)
- [x] T017 [US5] Archiving: `Loss` measured twice, the card, the tick, Reopen; `worktree_run.rs` (US5.5 to 5.7; FR-009). Window tests: the independent test; changed while it waits; Enter on the focused Deny (depends on T013)

## Phase 6: User Story 6 — Why it did not arrive (P2)

- [x] T018 [US6] Closed, does not start, archived, terminal: the row that waits, Start Turn, Remove, Try again, the notes (US6.1 to 6.3; FR-015). Window tests: each row of the table; after a restart (depends on T014)

## Phase 7: User Story 7 — Suggested tasks (P3)

- [x] T019 [US7] The card, Do It Here, Dismiss with Undo in `session_messages.rs`; the draft in `new_session.rs` (US7.1 to 7.4; FR-017). Window tests: the independent test; ten; a folder outside (depends on T013)

## Phase 8: Polish

- [x] T020 [P] Settings › Permissions in `permissions_view.rs`. Window test: no Allow for the two
- [x] T021 [P] Documents (FR-022)
- [x] T022 Views in `visual.rs` and `examples/shot.rs`; compare with cards 1 to 11 (depends on T019)
- [x] T023 Ignored test `a_session_lists_the_others` in `crates/coris_agent/tests/acp_versions.rs`; run it once here (depends on T010)
- [x] T024 The gates of SC-001 (depends on all)
- [ ] T025 By hand: `quickstart.md` 1 to 5, Codex among them (SC-005)

## Dependencies

US1 needs only T001 and T002. T005 to T011 → T012 → T013 → T014 → T015; T016, T017, T019 follow T013, T018 follows T014. T005, T011 and T020 can go beside others.
