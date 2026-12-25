---

description: "Task list for 035-menu-bar"
---

# Tasks: Application menu bar

**Input**: Design documents from `specs/035-menu-bar/` (plan.md, research.md R1–R12, data-model.md,
contracts/menus.md, quickstart.md)

**Tests**: required (constitution II; spec SC-001, SC-003, SC-004). Core tests in
`coris_workspace`, GPUI window tests in `coris_ui`.

**Organization**: by user story of spec.md. US2 (macOS) and US3 (disabled items) are P1; US4 (palette)
and US1 (Windows and Linux) are P2.

## Format: `[ID] [P?] [Story] Description`

---

## Phase 1: Setup

- [x] T001 Add `pub mod menu;` to `crates/coris_workspace/src/lib.rs` and an empty `crates/coris_workspace/src/menu.rs` with its module doc; add `mod menus;` to `crates/coris_ui/src/lib.rs` and an empty `crates/coris_ui/src/menus.rs` with its module doc

---

## Phase 2: Foundational (blocks every story)

- [x] T002 In `crates/coris_workspace/src/menu.rs` define `Menu`, `Item` (`Action`, `Toggle`, `Submenu`, `Separator`), `Contents` (`Fixed`, `Dynamic(Source)`, `Off`) and `Platform` as in data-model.md (`Menu.name`, `Menu.items`, `Item` fields, `Contents`)
- [x] T003 In `crates/coris_workspace/src/menu.rs` write `MENUS`: the nine menus of contracts/menus.md in order, each item with its label, action name and owner of spec FR-012
- [x] T004 In `crates/coris_workspace/src/menu.rs` add unit tests: nine menus named File … Help in order; every item and separator in board order per menu (a compact expected list per menu, from contracts/menus.md); every action name is `namespace::Name`; labels unique within a menu; no leading, trailing or doubled separator (data-model.md, Validation); each item's owner matches FR-012
- [x] T005 In `crates/coris_ui/src/menus.rs` declare every `menu::…` action of contracts/menus.md with `gpui_kit::actions!`, plus `OpenRecentEntry { index }`, `NewSessionInFolder { index }` and `OpenSettingsPage { index }` as actions with data (data-model.md, UI: Actions); add `StopTurn` and `MarkSessionDone` to the `agent` actions in `crates/coris_ui/src/agent_sessions.rs`
- [x] T006 Window test in `crates/coris_ui/src/menus.rs`: every action name in `coris_workspace::menu::MENUS` (and the Coris menu) builds with `cx.build_action(name, None)` (the data actions are not built from a string; skip them by `Contents`)
- [x] T007 In `crates/coris_ui/src/menus.rs` write `MenuState` (data-model.md `MenuState.checks`, `MenuState.recent`, `MenuState.folders`) and `fn build(menus: &[coris_workspace::menu::Menu], state: &MenuState, cx: &App) -> Vec<gpui_kit::Menu>`: action items via `cx.build_action`, toggles `.checked(...)`, `Fixed` submenus listed, `Dynamic` ones from `state`, `Off` submenus `Menu::disabled(true)` with no items, Edit items with their `OsAction` (R7)

**Checkpoint**: the table exists and is tested; GPUI menus can be built from it.

---

## Phase 3: User Story 2 - Menus in the macOS menu bar (P1) 🎯 MVP

**Goal**: the system menu bar shows Coris and the nine menus; the title bar draws none.

**Independent test**: quickstart.md "By hand on macOS" steps 1–5; window test reads the menus back from the test platform.

- [x] T008 [US2] In `crates/coris_workspace/src/menu.rs` add `for_platform(Platform) -> Vec<Menu>` (R8, contracts/menus.md "Coris (macOS only)"): the Coris menu first; File without Exit, its separator and Preferences ›; Help without its last group and the separator before it; `Other` returns `MENUS`; unit tests for both
- [x] T009 [US2] In `crates/coris_ui/src/menus.rs` add `fn sync(shell: &mut Shell, cx: &mut Context<Shell>)`: compute `MenuState` (word wrap and blame of the active file tab, sidebars shown, recents newest first at most 10, folder names), and when it differs from the last one sent call `cx.set_menus(build(&for_platform(current), &state, cx))`; call it from `Shell::new` and wherever the shell already notifies after a workspace, tab, settings or sidebar change in `crates/coris_ui/src/lib.rs` (R6)
- [x] T010 [US2] In `crates/coris_ui/src/agent_sessions.rs` bind `agent::NewSession` to ⌘N / Ctrl N with no context and move `agent::RejectAgentHunk` to ⌘⌥N / Ctrl Alt N (R4); add `ctrl-n` to the keys a focused terminal keeps for its program in `crates/coris_ui/src/terminals.rs`; update `crates/coris_ui/src/keymap_view.rs` (the default-bindings test that expects New Session unbound) and the `027` deviation row of Reject in `specs/027-agent-sessions/spec.md`
- [x] T011 [US2] In `crates/coris_ui/src/menus.rs` bind `menu::CloseWindow` ⇧⌘W / Ctrl Shift W and `menu::Quit` ⌘Q (macOS) (contracts/menus.md, "Default bindings"); add both to the keymap catalogue in `crates/coris_ui/src/keymap_view.rs`
- [x] T012 [US2] Window test in `crates/coris_ui/src/menus.rs`: after opening a folder, `cx.get_menus()` holds the menus of `for_platform` for this platform with the labels of contracts/menus.md; opening a file and toggling word wrap updates the check of View › Word Wrap
- [x] T013 [US2] Window test in `crates/coris_ui/src/agent_sessions.rs`: ⌘N / Ctrl N opens the draft from an editor; the Reject key moved (`reject_agent_hunk` tests use the new key)

**Checkpoint**: on macOS the menus show with their keys; items act or are disabled through US3.

---

## Phase 4: User Story 3 - Items that cannot act are disabled (P1)

**Goal**: about 50 items act (contracts/menus.md "Now: yes"), each only under its **When**; every other item is disabled and stays in place.

**Independent test**: window tests on `Window::is_action_available` per condition; quickstart.md macOS steps 4, 7, 8.

- [x] T014 [US3] In `crates/coris_ui/src/lib.rs` (Shell's root element) register the File handlers of contracts/menus.md under their **When**: Open Folder…, Open Workspace from File…, Open Recent entries (`OpenRecentEntry`), Add Folder to Workspace…, Save Workspace As…, Save As…, Preferences pages (`OpenSettingsPage`), Close Window (through the existing close confirmation), Quit (`begin_quit`); make `editor::Save` and `editor::CloseTab` registered only while a file tab is active (or a diff for CloseTab, as today)
- [x] T015 [US3] In `crates/coris_ui/src/lib.rs` register the View and Go handlers under their **When**: `menu::ShowExplorer`, `ShowSearch`, `ShowSourceControl` (select the right tab, showing the sidebar), `graph::ShowGraph` only with a repository, `terminals::ShowTerminal`, `editor::ToggleWordWrap` and `editor::ToggleFileBlame` only with an active file tab (blame with a repository), `palette::GoBack` / `GoForward` only when there is a place that way, `palette::GoToSymbolInEditor` only with a file tab, `menu::GoToSession` (the palette's session mode)
- [x] T016 [US3] In `crates/coris_ui/src/lib.rs` and `crates/coris_ui/src/agent_sessions.rs` register the Session handlers: `NewSessionInFolder` (`open_draft` on that folder), `menu::SessionHistory` (`toggle_history`), `agent::StopTurn` only while the selected session's turn runs (the cancel the Stop button does), `agent::MarkSessionDone` only when a session not in Done is selected (`mark_session_done`), `menu::AgentsAndUsage` (the agent usage popover); point the palette's "Mark as Done" at the action
- [x] T017 [US3] In `crates/coris_ui/src/lib.rs` and `crates/coris_ui/src/menus.rs` register the Git, Terminal and Help handlers: `menu::GitSettings` (Settings at Git), `menu::Documentation`, `menu::ReleaseNotes`, `menu::ReportIssue` (`cx.open_url`, the URLs of R11, no query), `menu::KeyboardShortcuts` (Settings at Keymap), `menu::CheckForUpdates` (Settings › General's check, as its button does), `menu::About` (a `crates/coris_ui/src/dialog.rs` information dialog with name, version, Apache-2.0)
- [x] T018 [US3] Window tests in `crates/coris_ui/src/menus.rs` for availability (spec US3 scenarios 1–5): with no file open `editor::Save`, `editor::CloseTab` and `editor::ToggleWordWrap` are unavailable and with one they are; `agent::StopTurn` only while a turn runs (fake agent with `Step::WaitCancel`); `graph::ShowGraph` only in a repository; `menu::Pull`, `menu::NewFile` and `menu::RenameSession` never; dispatching an unavailable action does nothing (scenario 5)
- [x] T019 [US3] Window test in `crates/coris_ui/src/menus.rs`: each enabled handler of T014–T017 does what its item says, one assertion each (Open Recent entry opens it, Preferences page opens Settings there, Show Search selects the Search tab, New Session in Folder opens the draft on that folder, Stop Turn ends the turn, About shows the dialog, Report Issue records the URL through the test platform's `opened_url`)

**Checkpoint**: the menus act as the contract says; unbuilt items are disabled and visible.

---

## Phase 5: User Story 4 - Every item is a palette command (P2)

**Goal**: one name per action across menu and palette ("Git: Pull (Rebase)").

**Independent test**: spec US4 Independent Test; window test below.

- [x] T020 [P] [US4] In `crates/coris_workspace/src/menu.rs` add `palette_title` and `palette_entries` (data-model.md, Functions; contracts/menus.md "Palette names"): trailing "…" removed, each action once, "Session: New Session" with the alias "File: New Session", one command for Command Palette… and Show All Commands; unit tests for titles, the alias and uniqueness
- [x] T021 [US4] In `crates/coris_ui/src/palette.rs` list `palette_entries()` as commands: title, the action's binding label, enabled when `window.is_action_available(action)` was true before the palette took focus, run by `window.dispatch_action` (R10); remove the hand-written commands whose action now has a menu item (New Session, Open Settings, Open Folder…, Open Workspace from File…, Open Recent…, Add Folder to Workspace…, Show Graph, Find in Files, New Terminal, Split Right, Go to File…, Go to Session…, Go to Symbol in Editor…, Back, Forward, Toggle Word Wrap, Toggle File Blame, Mark as Done) and update the tests that search for their old names
- [x] T022 [US4] Window test in `crates/coris_ui/src/palette.rs`: ">" and "git pull" lists "Git: Pull" disabled and "Git: Pull (Rebase)"; ">file: new session" finds "Session: New Session"; running "File: Open Folder" and "View: Split Right" does what the menu item does (SC-003)

---

## Phase 6: User Story 1 - Menus on Windows and Linux (P2)

**Goal**: no menu drawn; the model is handed to the platform; every item reachable by palette and key.

**Independent test**: quickstart.md "By hand on Linux".

- [x] T023 [US1] Window test in `crates/coris_ui/src/menus.rs` built for `Platform::Other`: `set_menus` receives the nine menus with File › Exit and Help › About Coris; the title bar has none of the menu labels (`title_bar.rs` renders no text "File")

---

## Phase 7: Polish

- [x] T024 [P] `docs/ARCHITECTURE.md`: `coris_workspace` row gains the menu table (`menu`); a short "Menus" section: the table, availability as GPUI's action availability, `MenuState` rebuilds, the palette from the same table
- [x] T025 [P] `specs/035-menu-bar/spec.md`: Status "Implemented" with what acts now; record deviations met while building (if any) in its table
- [x] T026 Run `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` and fix what they report
- [x] T027 Walk through `specs/035-menu-bar/quickstart.md` on macOS
  *Accepted as done by the user on 2026-12-25, without a recorded check*

---

## Dependencies & Execution Order

- Phase 1 → Phase 2 → stories. T003 before T004; T005 before T006–T007.
- US2 (Phase 3) needs Phase 2. US3 (Phase 4) needs T005 and T009 (menus shown) for the manual check, but its window tests need only T005. US4 (Phase 5) needs T003; T021 needs the handlers of US3 for "enabled". US1 (Phase 6) needs T007–T009.
- Within US3, T014–T017 all touch `crates/coris_ui/src/lib.rs`: run them in order.

## Parallel Opportunities

- T020 (core, `coris_workspace`) beside any `coris_ui` task.
- T024 and T025 beside each other once the code is done.

## Implementation Strategy

1. MVP: Phases 1–3 (macOS menus with keys; items with existing handlers act through GPUI dispatch).
2. Phase 4: conditions and the new handlers; this is where "disabled, never hidden" becomes true.
3. Phase 5: the palette from the table.
4. Phase 6 and Polish. Commit per phase: `feat(workspace): … (035)` for the core table,
   `feat(ui): … (035)` for the rest.
