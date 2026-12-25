# Tasks: Multiple windows

**Input**: `specs/036-multi-window/` (plan.md, research.md R1–R12, data-model.md, contracts/ui.md, quickstart.md)

**Tests**: required by the constitution (II) and SC-002 to SC-005; listed with each story (research R12). Window tests open two windows over one shared in-memory `StateStore` (T002).

## Phase 1: Foundational (blocks every story)

- [X] T001 [P] In `crates/coris_workspace/src/state.rs` add `OpenWindow` (data-model.md `OpenWindow.position`, `OpenWindow.key`, `OpenWindow.path`, `OpenWindow.focused`), the `open_window` table in `SCHEMA` with `SCHEMA_VERSION` 4, `save_open_windows(&[OpenWindow])` (replaces every row in one transaction; refused on a read-only store like the other writes) and `open_windows() -> Vec<OpenWindow>` in `position` order; tests: round trip with order and the focused flag, a second save replaces the first, an empty list clears, a duplicate `OpenWindow.key` or more than one `OpenWindow.focused` row is refused with a `StateError` (data-model.md), a version-3 database gains the empty table on open and keeps its data (as `a_version_1_database_migrates_and_keeps_its_data`)
- [X] T002 Add `crates/coris_ui/src/windows.rs` (declared in `lib.rs`) with the `AppState` global (data-model.md `AppState.state`, `AppState.agents_dir`, `AppState.notices`; research R4). In `crates/coris_ui/src/lib.rs` `run` builds it once (opening `StateStore` as `Boot::open` does today, falling back to `in_memory` with the notice); in `crates/coris_ui/src/startup.rs` `Boot` holds `state: Rc<StateStore>` and takes it from `AppState` (`Boot::open(path, &AppState)`, `Boot::for_test(workspace, user_dir, state: Rc<StateStore>)`), the notices going to the first window only; `Shell.state` becomes `Rc<StateStore>` (no call site changes beyond the type: its methods take `&self`). Update every `Boot::for_test` caller and the `shot` example; existing tests pass unchanged
- [X] T003 In `crates/coris_ui/src/windows.rs` add the `Windows` global (data-model.md `Windows`; research R5): `open_main_window` in `crates/coris_ui/src/lib.rs` registers `(WindowHandle<Root>, WeakEntity<Shell>)` after opening; `App::on_window_closed` (registered once in `run`) removes closed handles; `showing(&WorkspaceKey, cx)` and `open_windows(cx) -> Vec<OpenWindow>` (welcome windows skipped, the active window `focused`). Placement per research R11 / contracts/ui.md "Window": origin = active window's origin + `theme::NEW_WINDOW_OFFSET` (24, 24, new in `crates/coris_ui/src/theme.rs`), kept on its display; centred with no active window. Test helpers in `crates/coris_ui/src/lib.rs` (`open_boot`) register test windows the same way, and a `open_second(cx, &first, workspace)` helper opens another window on the first one's `StateStore`
- [X] T004 [P] In `crates/coris_ui/src/dialog.rs` replace `quit_with_agents` / `quit_with_terminals` with `running_agents(title, confirm, count, ..)` / `running_terminals(title, confirm, count, ..)` and add `running_both(title, confirm, agents, terminals, ..)` (both lines, contracts/ui.md "Dialogs"); callers in `crates/coris_ui/src/agent_sessions.rs` and `crates/coris_ui/src/editing.rs` pass "Quit Coris?" / "Quit" for now, so behavior is unchanged

- [X] T004a In `crates/coris_ui/src/menus.rs` move `Shell.menus_sent` to a `MenusSent` global in `crates/coris_ui/src/windows.rs` (data-model.md `MenusSent`; research R8); `sync_menus` returns early unless `window.is_window_active()`; when the last window closes (`on_window_closed` in `crates/coris_ui/src/windows.rs`), resend with an empty `MenuState` whose `recent` comes from `AppState.state`

**Checkpoint**: one window behaves as today on the shared state connection; the registry knows it.

## Phase 2: User Story 1 - Open a new window (P1) 🎯 MVP

**Goal**: File › New Window gives an independent second window. **Independent test**: New Window shows Welcome beside the first window; opening a folder there leaves the first window's sessions, terminals and tabs alone.

- [X] T005 [US1] New Window (contracts/ui.md "Actions"): an app-level `cx.on_action` for `menu::NewWindow` in `crates/coris_ui/src/windows.rs` (registered from `menus::init`) opens `open_main_window(Boot` with an empty workspace`)`; in `crates/coris_ui/src/menus.rs` bind `ctrl-shift-n` / `cmd-shift-n` on macOS (`NEW_WINDOW_KEY`, as `CLOSE_WINDOW_KEY`); in `crates/coris_workspace/src/menu.rs` New Window's owner becomes `036` and its shortcut is the binding (`035` FR-003); its menu-model tests updated
- [X] T006 [P] [US1] Move the quota out of `AgentSessions` (research R7; data-model.md `AgentQuota`): an `AgentQuota` global in `crates/coris_ui/src/windows.rs`; `AgentSessions` in `crates/coris_ui/src/agent_sessions.rs` writes it when its process reports quota and `quota(agent_id)` reads it; `crates/coris_ui/src/agent_usage.rs` unchanged beyond the call
- [X] T007 [P] [US1] Trust seen by other windows (research R10): in the `observe_window_activation` handler of `Shell::new` in `crates/coris_ui/src/lib.rs`, when the window becomes active, re-read `is_trusted` for its folders and call `sync_git` only if one changed
- [X] T007a [P] [US1] In `crates/coris_settings/src/lib.rs` a unit test: two `SettingsStore`s on one `settings.json`; one writes a user value, the other reloads and resolves it (FR-009: how a setting reaches another window)
- [X] T008 [US1] Window tests in `crates/coris_ui/src/windows.rs`: dispatching New Window opens a second window showing `welcome`, offset from the first; opening a folder in it leaves window 1's workspace, Explorer and tabs unchanged; a session started in window 1 is not listed in window 2 and a session started in window 2 is saved under window 2's key only (SC-002); a terminal opened in each belongs to its window; a quota reported in window 1 shows in window 2's usage popover; trusting window 1's folder, then activating window 2 that shows the same folder, shows it trusted; a permission request from window 1's session opens its dialog in window 1 only, and `notice_action(Open)` for that session activates window 1 (FR-011). Settings and the keymap reach other windows through each window's file watcher, off in window tests: covered by T007a and quickstart step 11

**Checkpoint**: US1 complete; two independent windows.

## Phase 3: User Story 3 - One window per workspace (P1)

**Goal**: a workspace is never shown twice. **Independent test**: open A in window 1; open A in window 2 by each route; window 1 comes forward, window 2 is unchanged, no third window.

- [X] T009 [US3] In `crates/coris_ui/src/workspace_actions.rs` `open_path_or_notify` resolves the path's `WorkspaceKey` first (`open_path(&path)` then `key()`); if `Windows::showing` returns another window, `activate_window` it and return before the unsaved-files question; if it is this window, return (contracts/ui.md "Opening a workspace"). This covers Open Folder, Open Workspace from File, Open Recent, the welcome rows and clones
- [X] T010 [US3] In `crates/coris_ui/src/palette.rs` `open_recent(.., new_window: true)` does the same check before opening a window; the new window's `Boot` takes `AppState` (T002)
- [X] T011 [US3] FR-013: in `crates/coris_ui/src/welcome.rs` `WelcomeRecent.running` = the `live_count` of the window `Windows::showing` returns for that row's key, 0 otherwise (`009` research R9)
- [X] T012 [US3] Window tests in `crates/coris_ui/src/windows.rs`: with A in window 1, opening A in window 2 through `open_path_or_notify` (folder), a welcome recent row, and `open_recent(.., true)` activates window 1, leaves window 2 on `welcome`, and the window count stays 2 (SC-003); opening A in window 1 again changes nothing; a workspace file containing A and the folder A open in two windows (US3.2); window 2's welcome row for A shows the running chip while a session of window 1 runs

**Checkpoint**: US1 and US3 complete; no workspace can be shown twice.

## Phase 4: User Story 2 - Open a recent workspace in a new window (P2)

**Goal**: Ctrl+Enter / Ctrl-click in Recent opens beside. **Independent test**: Ctrl R, Ctrl+Enter on a row: a new window with it; this window unchanged, no unsaved question.

- [X] T013 [US2] In `crates/coris_ui/src/palette.rs` a Ctrl-click (⌘ on macOS) on a Recent row calls `open_recent(path, true)` as Ctrl+Enter does (`008` US6.3); no unsaved-files question for the current window
- [X] T014 [US2] Window tests in `crates/coris_ui/src/palette.rs`: Ctrl+Enter on a row opens a second window with that workspace and the first window keeps its workspace and a modified file without a dialog; Enter still opens in this window

**Checkpoint**: US2 complete.

## Phase 5: User Story 4 - Close a window, quit, and start again (P2)

**Goal**: closing asks about one window, quitting about all once, start-up reopens every window. **Independent test**: two windows with live sessions; Close Window asks about its own; Quit asks once with the total; restart with "Reopen last workspace" reopens both.

- [X] T015 [US4] In `crates/coris_ui/src/editing.rs` replace `begin_quit` with `confirm_close(title: Closing, then: Done)` (research R9): this window's unsaved files, then its running sessions (`dialog::running_agents`), then busy terminals (`dialog::running_terminals`), each titled "Close window?" / "Close" when closing; `then` runs once all are confirmed. `Shell::close_window`: `confirm_close`, then `stop_agents`, `save_layout`, and when `Windows` holds only this window, `state.save_open_windows(&windows.open_windows(cx))` (research R6, step 2; data-model.md `OpenWindow`), then `remove_window`. `menu::CloseWindow` in `crates/coris_ui/src/menus.rs` and `on_window_should_close` in `crates/coris_ui/src/lib.rs` use it (the latter returns false and closes from `then`). Remove the old quit path in `crates/coris_ui/src/agent_sessions.rs` (`confirm_agents_then_quit`) that the new flow replaces
- [X] T016 [US4] Quit (research R9, contracts/ui.md "Dialogs"): `menu::Quit` becomes app-level only, in `crates/coris_ui/src/windows.rs` (its window handler in `crates/coris_ui/src/menus.rs` removed): with no window, `cx.quit()`; otherwise, if a window has an open dialog (`WindowExt::has_active_dialog`), activate it and stop (the user quits again after answering it; spec Edge Cases); else walk `Windows` front to back (`window_stack`, else opening order), for each with modified files activate it and run its unsaved-files question (Cancel ends the walk), then sum `live_count` and busy terminals over all windows and, if any, show `dialog::running_both` "Quit Coris?" / "Quit" in the active window; on confirm `save_open_windows` (data-model.md `OpenWindow`; R6 step 1), every window `stop_agents` + `save_layout`, `cx.quit()`
- [X] T017 [US4] In `crates/coris_ui/src/startup.rs` replace `reopen_last` with `reopen_windows(settings, state) -> Vec<(Workspace, bool)>` (research R6): "Reopen last workspace" returns the saved `open_windows()` that still open (data-model.md `OpenWindow.path`, `OpenWindow.focused`), dropping the others, or, with an empty table, the most recent workspace as today; "Welcome" returns nothing. `run` in `crates/coris_ui/src/lib.rs` opens one window per entry (each with its own `Boot`), activates the focused one, and one welcome window when the list is empty; a command-line path opens one window as today. Unit tests: saved windows in order with the focused flag, a deleted folder dropped, empty table falls back to the most recent, "Welcome" opens nothing; the existing `the_last_workspace_reopens_and_a_deleted_one_falls_through` and `by_default_the_welcome_screen_shows` adapted
- [X] T018 [US4] No-window actions (research R8, contracts/ui.md "Actions"): in `crates/coris_ui/src/windows.rs` app-level handlers for `menu::OpenFolder`, `menu::OpenWorkspace` (`App::prompt_for_paths`, then a new window with the choice, through the FR-004 check), `menu::OpenRecentEntry` (from the last sent `MenuState.recent`) and the Settings pages (a welcome window, then its Settings tab); `App::on_reopen` in `run` opens a welcome window when `Windows` is empty
- [X] T019 [US4] Window tests in `crates/coris_ui/src/windows.rs`: Close Window in window 2 with a live session asks "Close window?", Cancel keeps it, Close stops window 2's session and window 1's session stays live (SC-004); closing a non-last window writes no `open_window` rows; closing the last one writes it; Quit with a modified file in each window asks in each (Cancel at the second keeps both open), then one "Quit Coris?" with the total of live sessions; confirm saves both windows' sessions under their keys and writes both `open_window` rows with the active one focused; New Window and Open Recent work through the app-level handlers when every window is closed; Quit while window 1 shows a dialog activates window 1 and quits nothing

**Checkpoint**: US4 complete; quitting and closing are safe with several windows.

## Phase 6: User Story 5 - Menus follow the focused window (P3)

**Goal**: the menu bar's checks and lists are the focused window's. **Independent test**: window 1 with a repository and Blame on, window 2 on Welcome; activating each sends its own `MenuState`.

- [X] T020 [US5] In `crates/coris_ui/src/lib.rs` the activation observer calls `sync_menus` when the window becomes active, so the `MenusSent` global of T004a is resent with that window's state
- [X] T021 [US5] Window tests in `crates/coris_ui/src/menus.rs`: with two windows, activating window 1 then window 2 updates `MenusSent` to each window's state (checks, folders); a menu action dispatched with window 2 active acts on window 2 only; New Window is available on a welcome window; with four windows, typing in window 1 renders no other window (SC-006, counted by a render counter on `Shell` under `cfg(test)`)

**Checkpoint**: all stories complete.

## Phase 7: Polish

- [X] T022 [P] `docs/ARCHITECTURE.md` Workspace section: several windows, one workspace each; the shared state connection; the `open_window` table; agent processes per window (research R3)
- [X] T023 [P] Spec updates (plan.md "Spec updates"): `specs/001-app-shell/spec.md` Assumptions; `specs/035-menu-bar/spec.md` (New Window binding and owner, Close Window closes the focused window); `specs/009-welcome/spec.md` Deviations (the running chip shows real data); `specs/027-agent-sessions/spec.md` US5.6 (counts every window's sessions); `specs/036-multi-window/spec.md` Status
- [X] T024 Run `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`
- [X] T025 Walk `specs/036-multi-window/quickstart.md` on macOS and Linux (Dock reopen, the no-window menu bar, Linux quitting on the last close)
  *Accepted as done by the user on 2026-12-25, without a recorded check*

## Dependencies

- Phase 1: T001 and T004 are independent; T002 → T003 → T004a. Phase 1 blocks every story.
- US1 (T005–T008) first: New Window is how the other stories get a second window in the app (tests can open one directly through T003's helper).
- US3 (T009–T012) depends only on Phase 1; T011 uses T003's `showing`.
- US2 (T013–T014) depends on T010.
- US4: T015 → T016 (shared confirmation pieces); T017 needs T001; T018 needs T005's app-level registration and T004a's no-window resend; T019 last.
- US5 (T020–T021) depends on Phase 1 (T004a).
- Polish after all stories.

## Parallel opportunities

- Phase 1: T001 (`coris_workspace`) ∥ T004 (`dialog.rs`) ∥ T002.
- US1: T006 (`agent_sessions.rs`, `agent_usage.rs`) ∥ T007 (`lib.rs` activation) after T005.
- US3 and US5 can proceed in parallel after Phase 1 (different files: `workspace_actions.rs`/`palette.rs`/`welcome.rs` vs `menus.rs`).
- Polish: T022 ∥ T023.

## Implementation strategy

1. **MVP**: Phase 1 + US1 + US3 (both P1). New Window works and a workspace can never be shown twice, so no data mixes between windows.
2. US2 (Ctrl+Enter already half works) and US4 (close, quit, restart), the latter before release: without it Quit only asks about one window.
3. US5, then Polish and the manual walk.
