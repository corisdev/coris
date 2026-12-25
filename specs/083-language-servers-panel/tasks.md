# Tasks: Language servers panel and scrollbars in the top dropdowns (083)

**Input**: [spec.md](./spec.md), [plan.md](./plan.md), [research.md](./research.md) (R0–R10),
[data-model.md](./data-model.md), [contracts/core-api.md](./contracts/core-api.md),
[contracts/ui.md](./contracts/ui.md), [quickstart.md](./quickstart.md)

**Tests**: required by FR-014 and the constitution. A core task includes its unit tests; each story
ends with its window tests.

**Format**: `[ID] [P?] [Story?] Description`. **[P]**: other files than the tasks beside it, and
nothing unfinished needed.

**Order**: User Stories 1 and 2 are both P1. Story 2 comes first because it stands alone and gives
the panel its scrollbar (plan, Order of work).

## Phase 1: Setup

- [X] T001 Create branch `feat/083-language-servers-panel` (the worktree is on a detached HEAD) and check that `cargo test -p coris_lsp -p coris_workspace -p coris_settings -p coris_ui` passes before any change in `crates/` (the `coris_ui` tests were not run to the end before the change; the other three passed)

## Phase 2: Foundational

None: no work blocks every story. What User Story 1 needs from the core is in its phase.

## Phase 3: User Story 2 — A scrollbar in long top dropdowns (P1)

**Goal**: the quick pick, the branch picker and the theme picker (`crates/coris_ui/src/theme_picker.rs`, on `main` since `37b36ce`) show a scrollbar when their list is longer than its box, as the system does.

**Independent test**: open the quick pick with more results than fit and scroll; repeat with few results.

- [X] T002 [US2] Create `crates/coris_ui/src/scrollbars.rs` with the mode as a pure function of system, desktop and answer (the table of research R7), and `top_dropdown(handle)`: the absolute layer with the component's `Scrollbar`, viewport from its layout, track 12 wide (R6). Unit tests for every row of the table, run on every platform, including an empty or unknown `gsettings` answer
- [X] T003 [US2] In `crates/coris_ui/src/scrollbars.rs`, read GNOME's `overlay-scrolling` once at start, on Linux only, when `XDG_CURRENT_DESKTOP` contains `GNOME`, off the UI thread, into a global; call it where `crates/coris_ui/src/lib.rs` sets the app up. No program is run on other systems or desktops, nor in tests
- [X] T004 [US2] In `crates/coris_ui/src/palette.rs`, wrap `quick-pick-list` in a box that does not scroll and holds `top_dropdown`; the list keeps its height limit, its scroll handle and its place above the footer, in every mode and in the steps of adding an MCP server
- [X] T005 [P] [US2] In `crates/coris_ui/src/branch_picker.rs`, give `branch-picker-list` a scroll handle and `top_dropdown`, and scroll to the highlight on ↑ and ↓, counting the "branches" and "remote branches" headings (R6)
- [X] T006 [US2] Window tests in `crates/coris_ui/src/palette.rs` and `crates/coris_ui/src/branch_picker.rs` for US2.1, 2.4, 2.5 and 2.6: nothing to press at the edge when the list fits, dragging the thumb scrolls and chooses no row, closes nothing and leaves the focus in the field, a shorter list after typing, a row under a hidden scrollbar can be clicked, the branch highlight stays in view past both headings

**Checkpoint**: User Story 2 works for the two dropdowns that exist today.

## Phase 4: User Story 1 — See and control language servers in a panel (P1) 🎯 MVP

**Goal**: the status bar item opens the panel of the design; the old menu is gone.

**Independent test**: with two folders whose servers run, stop and start one server and one folder and open a log, using only the panel.

- [X] T007 [P] [US1] `Urgency` and `ServerState::urgency` in `crates/coris_lsp/src/lib.rs` as in `contracts/core-api.md` and the Urgency table of `data-model.md` (R8). Unit tests: every state, a running server with progress, the order, the maximum of a mixed list
- [X] T008 [P] [US1] Add the View Logs glyph to `assets/icons/codicons/` from `microsoft/vscode-codicons`, matching the path drawn in `Main.dc.html`, and to the table in `crates/coris_ui/src/icons/mod.rs` (R10)
- [X] T009 [US1] Rename `crates/coris_ui/src/lsp_menu.rs` to `crates/coris_ui/src/lsp_panel.rs`, with `LspMenu`, the `Shell` field and the methods named for the panel, and follow it in `crates/coris_ui/src/lib.rs` and `crates/coris_ui/src/visual.rs`. No change in behaviour; the tests pass unchanged
- [X] T010 [US1] In `crates/coris_ui/src/lsp_panel.rs`, draw the panel as an overlay of `Shell` (R1) in place of the anchored menu and its backdrop: frame, field, list with `data-model.md` `LspPanel.scroll` and `top_dropdown`, and footer, with the sizes, roles and new test ids of `contracts/ui.md`. Today's search and folding keep working in it. The list shrinks in a small window; the field and footer stay. With no folder open the footer's first two buttons and the fold button are disabled
- [X] T011 [US1] In `crates/coris_ui/src/lsp_panel.rs`, the rows of US1.3–1.6 and 1.10: folder dot from `Urgency` and summary, the server's long state beside its name, View Logs, Restart Server and Stop / Start Server as icon buttons on the hovered row, install rows of `053`. Remove the submenu and what only it used
- [X] T012 [US1] What closes the panel (the table of `contracts/ui.md`, R3): actions in `crates/coris_ui/src/lsp_panel.rs` stay open, or close first when they ask or lead elsewhere; `lsp_offer_missing` in `crates/coris_ui/src/lsp_offer.rs` says whether it showed something; `data-model.md` `LspPanel.tick` redraws once a minute while open
- [X] T013 [US1] One dropdown at a time (R1, US1.11): the openings in `crates/coris_ui/src/lsp_panel.rs`, `crates/coris_ui/src/palette.rs`, `crates/coris_ui/src/theme_picker.rs` and `watch_picker` in `crates/coris_ui/src/branch_picker.rs` close the others before reading the focus, so `data-model.md` `LspPanel.restore` never names a closed field
- [X] T014 [US1] Window tests in `crates/coris_ui/src/lsp_panel.rs` and `crates/coris_ui/src/lsp_offer.rs` for US1.1–1.11, changing those that used the menu and submenu: place and width, the three ways to close with the focus given back, each dot colour, a long failure reason, a server restarted with the panel open, scroll and search kept when a state changes, the trust question and an offer closing it, Stop All during a search, each pair of dropdowns, a folder removed while open, no folder open, 40 folders in a small window, the scrollbar on `lsp-panel-list`

**Checkpoint**: the panel replaces the menu; both P1 stories are done.

## Phase 5: User Story 3 — Find a folder in the panel (P2)

**Goal**: the match is marked and everything can be reached by keyboard.

**Independent test**: reach one folder's Stop button by keyboard only.

- [X] T015 [US3] In `crates/coris_ui/src/lsp_panel.rs`, filter and mark with `coris_project::search::Query` in place of `list_matches` (R9), on `data-model.md` `LspPanel.query`; the placeholder and "No matching folders"
- [X] T016 [US3] In `crates/coris_ui/src/lsp_panel.rs`, `data-model.md` `LspPanel.highlight` with `Spot` and its transitions, and every row of the key table in `contracts/ui.md` in one `capture_key_down` (R2); buttons show on the highlighted row, the marked button has an outline, and the list scrolls to the highlight
- [X] T017 [US3] Window tests in `crates/coris_ui/src/lsp_panel.rs` for US3.1–3.5: empty at each opening, spaces and case, a name outside ASCII, the marked range, ↑ and ↓ across folders and servers and back to the field, ← and → in the field and on a folder, Tab and Shift Tab through a row's buttons, the fold button and the footer, Enter and Space, typing from a row, a highlight whose row disappears

**Checkpoint**: the panel works without the mouse.

## Phase 6: User Story 4 — Folders stay collapsed (P2)

**Goal**: collapsed folders are kept in the workspace file.

**Independent test**: collapse a folder in a saved workspace, quit, start, open the panel: it is collapsed.

- [X] T018 [P] [US4] `Workspace::collapsed_from` and `Workspace::collapsed_value` in `crates/coris_workspace/src/file.rs`, and `save_as` rewriting the list for the new folder (R5), following the rules of `data-model.md` `Settings.lsp.collapsed_folders`. The path rule is shared with `folder_list`. Unit tests: those listed in `contracts/core-api.md`
- [X] T019 [P] [US4] Test in `crates/coris_settings/src/layers.rs` that `lsp.collapsed_folders` of any type leaves `resolve()` unchanged and that a value in the user or project layer is not returned for the workspace layer (R4); in `crates/coris_settings/src/write.rs` that writing it keeps the other keys, `folders` included
- [X] T020 [US4] In `crates/coris_ui/src/workspace_actions.rs` and where `crates/coris_ui/src/lib.rs` builds a window, fill `data-model.md` `Shell.lsp_collapsed` when a workspace opens, and not when it becomes Untitled or is saved elsewhere (R4)
- [X] T021 [US4] In `crates/coris_ui/src/lsp_panel.rs`, save on every fold through `SettingsStore::write`, with only an error toast and no re-planning of servers; nothing written without a workspace file. Collapse All and Expand All act on all folders, also during a search, and a folder with no rows under it does not fold
- [X] T022 [US4] Window tests in `crates/coris_ui/src/lsp_panel.rs` for US4.1–4.6 and the edge cases: the file after each fold, a second window opened from it, a collapsed folder during a search, Untitled, a single folder that writes nothing, becoming Untitled and Save As keeping what is shown, two folders of the same name, a read-only and a broken file left as they are with a toast that names them

**Checkpoint**: all stories work.

## Phase 7: Polish

- [X] T023 [P] FR-015: `specs/019-lsp/spec.md` (User Story 1, scenarios 7, 10, 11 and 13 to 16, the design reference, FR-006, FR-020 and SC-008 where they name the menu, the deviation about its search) and `docs/ARCHITECTURE.md` (the `lsp.collapsed_folders` key in the workspace file)
- [X] T024 [P] Rename the view to `lsp-panel=<file>` in `crates/coris_ui/src/visual.rs` and `crates/coris_ui/examples/shot.rs`
- [X] T025 Compare the `shot` of `lsp-panel` with `Main.dc.html` @ `f1d61ac` at 1440×900 (SC-006) and correct `crates/coris_ui/src/lsp_panel.rs`; record any new deviation in `specs/083-language-servers-panel/spec.md`
- [X] T026 Walk through "By hand" in `specs/083-language-servers-panel/quickstart.md` on macOS, on GNOME and on another Linux desktop, and write the results into `specs/083-language-servers-panel/research.md` (R7, SC-001, SC-002, SC-005)
  *Accepted as done by the user on 2026-12-25, without a recorded check*
- [X] T027 Quality gates of `CLAUDE.md` over the whole workspace (`Cargo.toml`): fmt, clippy, tests

## Dependencies

```text
T001 → US2 (T002–T006) → US1 (T007–T014) ─┬→ US3 (T015–T017) ─┬→ Phase 7
                                          └→ US4 (T018–T022) ─┘
```

- US1 needs only T002 of US2, for the panel's list.
- US2: T002, then T003, T004 and T005; T006 last.
- US1: T009, T010, T011, T012, T013, T014 in order; T011 also needs T007 and T008.
- US3: T015, T016, T017 in order.
- US4: T020 and T021 need T018; T022 last. It does not need US3, but both change `lsp_panel.rs`.
- T025 needs T024; T027 is last.

## Parallel opportunities

- US2: T005 beside T004, once T002 is done.
- US1: T007 and T008, beside each other and beside T009 and T010.
- US4: T018 and T019 (two crates), also while US3 is being built.
- Polish: T023 and T024.

## Implementation strategy

1. **MVP**: Phases 1, 3 and 4. They answer both halves of the request: scrollbars and the new panel.
   Phase 3 can ship alone.
2. Then US3 and US4, stopping at each checkpoint to run the story's independent test.
3. Each story can be a commit of its own ending in `(083)`. Scope tests to the crate while working
   and run the full gates at the end of each story.

## Folders that are on first, collapsed at first (US1 s3a, US4, 2026-12-24)

- [X] T028 [US4] `lsp.expanded_folders` in place of `lsp.collapsed_folders`: `Workspace::expanded_from`, `expanded_value` and `save_as` in `crates/coris_workspace/src/file.rs`, `Shell.lsp_expanded`; unit and window tests turned around
- [X] T029 [US1] Folders that are on first, their place kept while the panel is open, in `crates/coris_ui/src/lsp_panel.rs`; window test `folders_that_are_on_come_first`
