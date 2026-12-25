# Tasks: Side chat

**Input**: `specs/029-side-chat/` (plan.md, research.md R1–R12, data-model.md, contracts/ui.md)

**Tests**: required by the constitution (II) and SC-001, SC-005.

## Phase 1: Foundational (core, blocks every story)

- [x] T001 In `crates/coris_agent/src/lib.rs` add `AgentCaps.delete`, `SideMode` and `SessionModes::side_mode` (data-model.md `SideMode`, research R4) with unit tests: Claude Code's modes (plan chosen), Codex's (read-only chosen), an asking current mode kept, no modes kept, only skipping modes unavailable
- [x] T002 In `crates/coris_agent/src/acp.rs` make `fork_session`'s cursor optional (R1), add `close_session` and `delete_session`, and read `sessionCapabilities.delete` into the agent info; keep Edit (`028`) passing its cursor
- [x] T003 In `crates/coris_agent/src/testing.rs` let the fake agent offer `delete` (`Script::caps` or a field) and answer and record `session/delete:<id>`
- [x] T004 In `crates/coris_agent/src/driver.rs` add the read-only rule (data-model.md, Driver; R3): `read_only` on the session record, Edit/Command/Other permission requests denied with `READ_ONLY_REASON` before the policy, `fs/write_text_file` refused; `AgentProcess::fork_side` (no cursor, read only, `set_mode` answered before `Forked`, a failure fails the session), `close_side` (cancel, close, delete per caps), `set_read_only`
- [x] T005 Driver tests in `crates/coris_agent/src/driver/tests.rs`: fork without cursor recorded as `session/fork:<id>:`; set_mode recorded before the first prompt; edit and command requests answered with reject and recorded Denied with the reason, a read request asks; a write refused; `close_side` records cancel, close and delete; `set_read_only(false)` lets an edit request ask again; the main session's turn keeps streaming while the fork answers (SC-002)

## Phase 2: User Story 1 - Ask about the session without adding to it (P1)

**Independent test**: spec US1.

- [x] T006 [US1] In `crates/coris_ui/src/agent_sessions.rs` add `SideChat` and `AgentSessions.side` (data-model.md `SideChat`, R2): `session()`/`session_mut()` find side views; `offers_side_chat(main)`; `open_side_chat(main, quote)`; `send_side(main)` making the fork at the first question (R1, R4, R11) and prompting later questions; events of the fork routed to its view; `listed()` leaves out side and hidden forks (R6)
- [x] T007 [US1] In `crates/coris_ui/src/chat.rs` add `ChatKind` (`Main`, `Pane`, `Side`) in place of `in_pane` and update `groups_view.rs` and `split.rs`; with an open side chat lay out chat and panel side by side; the `Side` kind draws contracts/ui.md "Panel": header, intro line, transcript, composer placeholder and Read only chip (`composer.rs`), footer without agent and model; theme constants in `theme.rs`
- [x] T008 [US1] Resizing the panel by `side-chat-resize`, clamped 280..=480 (FR-008)
- [x] T009 [US1] Entry points (contracts/ui.md, R9): `side-chat-button` in the session header, lit while open; "Ask in a Side Chat" first in the selection menu of an agent reply; `menu::OpenSideChat` handler in `menus.rs` while offered; Ctrl Shift ; / ⌘⇧; bound with no context, in the keymap catalogue; all hidden or inert when not offered (US1.9)
- [x] T010 [US1] Window tests in `crates/coris_ui/src/agent_sessions.rs`: the three entry points open the panel (quote from the selection, empty otherwise, focus in its composer); a question forks (fake records the fork) and the answer shows in the panel while the main turn keeps running and its transcript gains nothing; a second Ask adds a quote; width limits; an agent without fork and one with only skipping modes show no entry point

## Phase 3: User Story 2 - Bring an answer back (P1)

- [x] T011 [US2] Insert on a side answer (toolbar `side-chat-insert-<ix>`, and "Insert as quote" in the selection menu inside the panel) adds the answer as a quote to the main draft and focuses the main composer; nothing is sent (FR-002)
- [x] T012 [US2] Window test: Insert puts the answer above the main draft as a quote, the fake receives no prompt on the main session

## Phase 4: User Story 3 - Close it or keep it (P2)

- [x] T013 [US3] Close (× or Esc in the panel): at once without answers, else the dialog "Close the side chat? Its answers are deleted." (Cancel / Close); then `close_side` and the fork id into `hidden_forks` (FR-006)
- [x] T014 [US3] Keep as a session (R7): the view moves to `sessions` titled "Side: <first line>", saved, read only lifted, main's mode set, listed under the folder; the main stays selected
- [x] T015 [US3] Main session ended, closed or deleted, and quit: its side chat closes without asking (R10)
- [x] T016 [US3] Window tests: close asks once with answers and records close and delete on the fake; close without answers asks nothing; Keep lists "Side: …" in the sidebar and an edit request then asks; ending the main closes the panel

## Phase 5: Polish

- [x] T017 [P] `docs/ARCHITECTURE.md`, Agents: the side chat (fork without cursor, read only in the driver, kept apart from the list)
- [x] T018 [P] `specs/029-side-chat/spec.md` Status, and deviations met while building
- [x] T019 Run `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`
- [x] T020 Walk `specs/029-side-chat/quickstart.md` with the Claude Code adapter
  *Accepted as done by the user on 2026-12-25, without a recorded check*

## Dependencies

Phase 1 → US1 → US2 and US3 (both need the panel). T001–T003 are independent of each other.

## MVP

Phase 1 and US1: ask in a side chat and close it with the × at once.
