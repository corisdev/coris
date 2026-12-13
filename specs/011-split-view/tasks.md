---

description: "Task list for the split view"
---

# Tasks: Split view

**Input**: Design documents from `specs/011-split-view/`

**Prerequisites**: plan.md, spec.md (clarified 2026-12-13), research.md (R1–R7), data-model.md, contracts/ui.md, quickstart.md

**Tests**: Requested (constitution II). The saved layout gets a unit test in `coris_workspace`; interactive behavior gets window tests in `crates/coris_ui/src/split.rs` with the in-process fake agent.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1, US2, US3 from spec.md

---

## Phase 1: Foundational

- [X] T001 [P] Add `SplitLayout` and `Layout.split: Option<SplitLayout>` in `crates/coris_workspace/src/lib.rs` (data-model.md), with a test: round trip, and a layout without the field loads with `split: None`.
- [X] T002 [P] Add `session: Option<SessionId>` to `TerminalTab` in `crates/coris_ui/src/terminals.rs`, set by `open_cli_terminal` in `crates/coris_ui/src/agent_sessions.rs` for terminal sessions (R2).
- [X] T003 Make `chat` in `crates/coris_ui/src/chat.rs` render a given session (`Option<SessionId>`) and, in a pane, without its title row; the Chat tab passes the selected session as before.

## Phase 2: User Story 1 — Watch two sessions side by side (P1)

**Independent test**: two fake sessions; Split right shows both, each with its header, the right sidebar hidden; Close split returns the main layout.

- [X] T004 [US1] New module `crates/coris_ui/src/split.rs`: `Split` (data-model.md), the `SplitRight` action bound to `ctrl-\` (R5, and `KEYS_FOR_PROGRAMS` on Linux), `split_right` with the next running session (R4), `close_split`, `pane_sessions`; add `PANE_HEADER_HEIGHT` to `theme.rs`.
- [X] T005 [US1] Render the panes in `crates/coris_ui/src/lib.rs` and `split.rs` while the Chat tab is active (R3): two equal panes divided by a `border` line, each with its header (contracts/ui.md) and its chat or terminal or note; the right sidebar hidden unless shown. No divider handle (US2.4); below the minimum window width the panes may clip, as `003` allows.
- [X] T006 [US1] Tab bar in `crates/coris_ui/src/chat.rs`: "Split right" works; in the split, "Close split" and "Show sidebar". Status bar in `crates/coris_ui/src/status_bar.rs`: "2 panes" and each pane's branch.
- [X] T007 [US1] Window tests in `split.rs`: Split right (equal widths within 1 px, 30-high headers, no right sidebar, the other session on the right, the same session when alone), Close split (sidebar back, sessions still running), the key binding.

## Phase 3: User Story 2 — Arrange panes by hand (P2)

- [X] T008 [US2] `focus_pane` in `split.rs`: a mouse down in the unfocused pane swaps it with the selection (R1) and moves the keys to its terminal or composer (US3.3); `show_split_sidebar`. A session chosen in the sidebar goes to the focused pane.
- [X] T009 [US2] Window tests: Show sidebar keeps both panes and narrows them equally; clicking the right pane then choosing a session puts it on the right; both panes on one session render.

## Phase 4: User Story 3 — Both panes are live (P2)

- [X] T010 [US3] `shows_session` in `split.rs`; the permission-elsewhere dialog in `crates/coris_ui/src/agent_sessions.rs` is not raised for a session a pane shows (FR-008).
- [X] T011 [US3] Save the split in `save_layout` and restore it after the sessions in `crates/coris_ui/src/workspace_actions.rs`, with `Shell::new` in `crates/coris_ui/src/lib.rs` restoring the sessions before the layout (FR-010). The layout is also saved when the focused pane's session changes (`Split.saved_focus`, data-model.md).
- [X] T012 [US3] Window tests: a permission card in the right pane, no dialog, the decision reaches that session only; a terminal session's pane shows its terminal and the keys follow the pane clicked (US3.3); both panes stream at once (SC-004); choosing a session for the focused pane saves the layout; the split and its sessions are restored after reopening.

## Phase 5: Polish

- [X] T013 Update `docs/ARCHITECTURE.md` (Workspace layout, M6 note), fill the spec's Deviations table, tick `027` T053 and update its deviation row.
- [X] T014 Run the quality gates and the visual check against `Split.dc.html`.

## Phase 6: Drag a tab to an edge (US2.1, FR-003)

- [X] T015 [US2] Drag the Chat or Terminal tab, or a session row, to the left or right edge of the center column to split with it; show "Drag a tab to an edge to split" in the status bar once it works.

## Phase 7: Convergence

- [X] T016 Pick the right pane's session in the sessions sidebar's order (grouped by workspace folder, newest first), not the list's creation order, and correct the assertion in `the_focused_pane_takes_the_sidebar_selection` per US1/AC8 (contradicts)
- [X] T017 Bind `ctrl-\` to `NoAction` in the `Terminal` context on macOS too, so a focused terminal keeps SIGQUIT, with a test, per plan R5 (contradicts)
- [X] T018 Keep the focused pane on its session when that session is closed (conversation stays) or deleted ("This session was removed."), instead of jumping to the newest session, with window tests, per Edge Cases (contradicts)
- [X] T019 Count `Split::other` as shown only while the Chat tab is active, so a request of the unfocused pane's session raises the dialog when no pane is visible, with a test, per FR-008 (partial)
- [X] T020 Show the folder's current branch in the pane header and the status bar for a session that runs in the folder, not only for a worktree session, or record the deviation, per US1/AC2 (partial)
