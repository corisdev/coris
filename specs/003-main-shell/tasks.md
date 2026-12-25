---

description: "Task list for the main window shell"
---

# Tasks: Main window shell from the design

**Input**: Design documents from `specs/003-main-shell/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/ui-shell.md, quickstart.md

**Tests**: The spec names five window tests (spec, "Deviations from the design", last paragraphs;
SC-002). They are listed under the story they check. No other tests are requested.

**Organization**: Tasks are grouped by user story. Region sizes, element ids and tab ids are in
[contracts/ui-shell.md](./contracts/ui-shell.md); view state and placeholder fields in
[data-model.md](./data-model.md).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependencies)
- **[Story]**: Which user story this task belongs to (US1, US2, US3, US4)

## Starting state

Commit `a13475d` on this branch already builds most of the shell. For each task, read the existing
code first and change only what is missing or wrong; mark the task done when the code meets it.
The known open work is research R3: about 130 `px(n)` literals outside `theme.rs` (FR-001). Each
region task below includes replacing that region's literals with the tokens added in T004.

---

## Phase 1: Setup

**Purpose**: Confirm the branch, the starting state and the test harness

- [X] T001 Confirm the current branch is `003-main-shell` and `cargo test --workspace` passes from the root `Cargo.toml`; note any failure before changing code
- [X] T002 Confirm `crates/coris_ui/Cargo.toml` enables `gpui-kit` feature `test-support` under `[dev-dependencies]` only, that the root `Cargo.toml` has no new dependency (FR-008, research R4), and that `docs/ARCHITECTURE.md` lists the "UI tests" row

---

## Phase 2: Foundational (tokens, fonts, sample data, root view)

**Purpose**: Everything every region reads: `theme.rs`, `widgets.rs`, `sample.rs`, the `Shell` view

**⚠️ CRITICAL**: Region tasks use the tokens from T004; finish this phase first

- [X] T003 Check every color in the README token table of `../shoal-design` at `0a29a70` against `crates/coris_ui/src/theme.rs` with the loop in quickstart.md step 2; correct `theme.rs` where they differ (FR-002, research R1)
- [X] T004 Add to `crates/coris_ui/src/theme.rs` a spacing scale on the design's 2 px step (`SPACE_2`, `SPACE_4`, `SPACE_6`, `SPACE_8`, `SPACE_10`, `SPACE_12`, `SPACE_14`, `SPACE_16`), the icon sizes the regions use, and the window-button offset (12, 13) now written in `lib.rs`; for a value off the step, check `../shoal-design/coris/screens/Main.dc.html` and either name it with a comment saying where it is used or use the nearest step (research R3)
- [X] T005 In `crates/coris_ui/src/theme.rs`, rename `RADIUS_BUBBLE` to `RADIUS_INPUT` (the design's name for 10) and keep `RADIUS_COMPOSER` 12 only if `Main.dc.html` draws the composer at 12, otherwise use `RADIUS_INPUT`; update its uses in `crates/coris_ui/src/chat.rs` and `crates/coris_ui/src/composer.rs` (research R3)
- [X] T006 [P] In `crates/coris_ui/src/widgets.rs`, check `Fonts::install` picks `UI_FONT` / `MONO_FONT` when installed and the fallbacks otherwise, once at start (data-model.md `Fonts.ui`, `Fonts.mono`; research R2); replace its `px(n)` literals with `theme.rs` tokens
- [X] T007 [P] In `crates/coris_ui/src/sample.rs`, check the placeholder data against data-model.md: `Session.folder` names an entry of `FOLDERS`; exactly one `Session.selected` is true; `TreeRow.dir` rows come before file rows at each depth in `API_TREE` and `WEB_TREE`; `TreeRow.status`, `Change.color` and `OPEN_FILE_STATUS` use `theme` constants, never literals (FR-001, FR-003)
- [X] T008 In `crates/coris_ui/src/lib.rs`, check `Shell` holds data-model.md `Shell.center` (initial `Chat`), `Shell.right` (initial `Files`), `Shell.composer` (placeholder `Ask <agent>` from `sample::selected_session()`) and `Shell.mark`, and that only `select_center` / `select_right` change the tabs (research R5); replace the window-button `point(px(12.), px(13.))` with the tokens from T004

**Checkpoint**: Tokens complete; `cargo build -p coris_ui` passes

---

## Phase 3: User Story 1 - The window has the designed frame (Priority: P1) 🎯 MVP

**Goal**: Title bar 40, left sidebar 264, center, right sidebar 320, status bar 26, in the token colors

**Independent Test**: `cargo test -p coris_ui regions` and `sidebars_keep`; run the app at 1440×900 and compare with `Main.dc.html`

### Tests for User Story 1

- [X] T009 [US1] Check `regions_have_the_designed_sizes` in `crates/coris_ui/src/lib.rs` asserts the five sizes of contracts/ui-shell.md "Regions" by element id at 1440×900 (SC-002, US1 scenario 1)
- [X] T010 [US1] Check `sidebars_keep_their_width_in_a_narrower_window` in `crates/coris_ui/src/lib.rs` asserts 264, 320 and the center width at 1200×800 (US1 scenario 4)

### Implementation for User Story 1

- [X] T011 [US1] In `crates/coris_ui/src/lib.rs` `Render for Shell`, check the column layout: title bar, a row of `sessions` / `center` (`flex_1`, `min_w_0`) / `right-sidebar`, status bar; `BACKGROUND` behind the center, 1 px `BORDER` dividers (US1 scenarios 1, 2, 4)
- [X] T012 [P] [US1] In `crates/coris_ui/src/title_bar.rs`, check id `title-bar`, height `TITLE_BAR_HEIGHT`, `PANEL` background, the mark at `MARK_SIZE` then `sample::WORKSPACE_NAME`, the command field at `COMMAND_FIELD_WIDTH`; replace its `px(n)` literals with tokens (US1 scenario 3)
- [X] T013 [P] [US1] In `crates/coris_ui/src/status_bar.rs`, check id `status-bar`, height `STATUS_BAR_HEIGHT`, `PANEL` background, content from `sample::AHEAD_BEHIND`, `LSP_STATUS`, `AGENT_PROTOCOL`, `running_count()`, `approval_count()`; replace its `px(n)` literals with tokens

**Checkpoint**: The frame matches the design; US1 tests pass

---

## Phase 4: User Story 2 - Sessions are listed by folder (Priority: P1)

**Goal**: Sessions grouped under their folder, each with title, agent and state

**Independent Test**: Run the app; groups, order and labels match `Main.dc.html`

### Implementation for User Story 2

- [X] T014 [US2] In `crates/coris_ui/src/sessions.rs`, check: id `sessions`, width `LEFT_SIDEBAR_WIDTH`, `PANEL` background; a header with the `new-session` control that does nothing; one group per `sample::FOLDERS` entry in order, with the sessions whose data-model.md `Session.folder` matches (US2 scenarios 1, 3)
- [X] T015 [US2] In `crates/coris_ui/src/sessions.rs` `session_card`, `state` and `detail`, check each row shows the title truncated with an ellipsis on one line, the agent, and the indicator for data-model.md `SessionState` (`NeedsApproval`, `Running(label)`, `Done`); the row with `Session.selected` uses `SELECTED` and the 2 px agent-colored bar (spec deviation table); replace the file's `px(n)` literals with tokens (US2 scenario 2, edge case)

**Checkpoint**: US1 and US2 render together

---

## Phase 5: User Story 3 - The center shows the conversation and a composer (Priority: P1)

**Goal**: Center tab bar, chat column of at most 760, composer controls in the designed order

**Independent Test**: `cargo test -p coris_ui center_tabs`; run the app and compare the chat column and composer

### Tests for User Story 3

- [X] T016 [US3] Check `center_tabs_switch_the_center_column` in `crates/coris_ui/src/lib.rs` clicks `center-tab-Terminal`, `center-tab-File`, `center-tab-Chat` and asserts exactly one of `chat-view`, `terminal-view`, `file-view` is present each time, ending with `Shell.center == Chat` (US3 scenario 3)

### Implementation for User Story 3

- [X] T017 [US3] In `crates/coris_ui/src/chat.rs` `tab_bar` and `center_tab`, check the tab ids of contracts/ui-shell.md, `TAB_BAR_HEIGHT`, the active tab marked, and clicks calling `Shell::select_center` (US3 scenario 3)
- [X] T018 [US3] In `crates/coris_ui/src/chat.rs` `chat`, check id `chat-view`; messages in a column of at most `CHAT_MAX_WIDTH`, centered; the user's message at most `MESSAGE_MAX_WIDTH`; agent reply, `TOOL_CALLS` with `tool-call-<index>` "Open" selecting `CenterTab::File`; the permission card with `PERMISSION_CHOICES` that do nothing; `show-changes` selecting `RightTab::Changes` (US3 scenario 1, FR-006)
- [X] T019 [US3] In `crates/coris_ui/src/chat.rs` `terminal`, `terminal_line`, `file` and `highlight`, check ids `terminal-view` and `file-view`, the file's error line and problems list, and `send-to-agent` selecting `CenterTab::Chat`; then replace every `px(n)` literal in `chat.rs` with tokens
- [X] T020 [P] [US3] In `crates/coris_ui/src/composer.rs`, check the input placeholder "Ask <agent>", and beneath it, left: attach, commands, agent selector showing `sample::selected_session().agent`, model selector; right: microphone, permission mode, send; none has an effect; replace its `px(n)` literals with tokens (US3 scenarios 2, 4)

**Checkpoint**: All P1 stories work; the MVP window is complete

---

## Phase 6: User Story 4 - The right sidebar switches between Files, Changes and Search (Priority: P2)

**Goal**: Three tabs with a tree, a change list and a search placeholder

**Independent Test**: `cargo test -p coris_ui right_tabs show_changes`; click each tab in the app

### Tests for User Story 4

- [X] T021 [P] [US4] Check `right_tabs_switch_the_right_sidebar` and `show_changes_opens_the_changes_tab` in `crates/coris_ui/src/lib.rs` assert exactly one of `files-view`, `changes-view`, `search-view` after each click, ending with `Shell.right == Files` (US4 scenario 1)

### Implementation for User Story 4

- [X] T022 [US4] In `crates/coris_ui/src/right_sidebar.rs` `render` and `right_tab`, check id `right-sidebar`, width `RIGHT_SIDEBAR_WIDTH`, `PANEL` background, tab ids of contracts/ui-shell.md, the active tab marked, clicks calling `Shell::select_right` (US4 scenario 1)
- [X] T023 [US4] In `crates/coris_ui/src/right_sidebar.rs` `files` and `tree_row`, check id `files-view`, one section per `sample::FOLDERS` entry, rows indented by data-model.md `TreeRow.depth`, folders (`TreeRow.dir`) before files, `TreeRow.status` letter in its color, names truncated on one line (US4 scenario 2, edge case)
- [X] T024 [US4] In `crates/coris_ui/src/right_sidebar.rs` `changes`, `change_group` and `search`, check id `changes-view` with staged and unstaged groups split by data-model.md `Change.staged`, each row with name, `Change.dir` and status in `Change.color`, at `ROW_HEIGHT_COMPACT`; id `search-view` with the field look-alike and note; then replace every `px(n)` literal in `right_sidebar.rs` with tokens (US4 scenario 3)

**Checkpoint**: All four stories work

---

## Phase 7: Polish & Cross-Cutting Concerns

- [X] T025 Run the two `grep` checks of quickstart.md step 2 over `crates/coris_ui/src/*.rs`; both print nothing (FR-001)
- [X] T026 Run quickstart.md step 3 and confirm `gpui` is named only in `crates/coris_ui/Cargo.toml` (FR-005, FR-008)
- [X] T027 Run `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` from the root `Cargo.toml` and fix what they report (SC-001)
- [X] T028 Run `cargo run -p coris` at 1440×900 and 1200×800 beside `../shoal-design/coris/screens/Main.dc.html`; add every visible difference not yet listed, and remove rows no longer true (for example after T004 moved spacing to the step), in "Deviations from the design" of `specs/003-main-shell/spec.md` (SC-003)
  *Accepted as done by the user on 2026-12-25, without a recorded check*
- [X] T029 Walk through `specs/003-main-shell/quickstart.md` end to end, including the check that no child process starts (FR-007)
  *Accepted as done by the user on 2026-12-25, without a recorded check*

---

## Phase 8: User Story 5 - Title bar of design `dae88b2`

- [X] T030 [US5] (mark and counters removed 2026-12-14; the workspace chip waits for `035`) In `crates/coris_ui/src/title_bar.rs` remove the mark, the workspace chip and the `running-counter` / `approval-counter` chips; keep the command center centred, the sidebar buttons and Settings (FR-009); drop what becomes unused (`MARK_SIZE`, the mark image passed from `lib.rs`, `chip_text`, the workspace menu toggle if nothing else opens it). The workspace chip goes only once `035-menu-bar` gives its items (Open Folder…, Add Folder to Workspace…, Save Workspace As…, Close Folder) a menu and palette commands, so nothing is lost on Linux
- [X] T031 [US5] Window test: the title bar has no `workspace-chip`, `running-counter` or `approval-counter`, and `command-center`, the two sidebar buttons and `title-settings` are present
- [X] T032 [US5] Right icon bar: Tasks and Timeline icons after Source Control, opening `033-tasks` and `034-timeline` once they exist (disabled until then)

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: none
- **Foundational (Phase 2)**: after Setup; T004 blocks every literal replacement in later phases
- **User stories (Phases 3–6)**: after Phase 2; independent of each other (each works in its own region files)
- **Polish (Phase 7)**: after all stories; T028 after T025–T027

### User Story Dependencies

- **US1 (P1)**: after Phase 2
- **US2 (P1)**: after Phase 2; renders inside the US1 frame but is checked on its own
- **US3 (P1)**: after Phase 2; T018 and T019 edit the same file as T017, so run them in order
- **US4 (P2)**: after Phase 2; T022–T024 edit the same file, so run them in order

### Within Each Story

Tests are checks of existing tests; run them before and after the implementation tasks. Tasks on
the same file run in order.

### Parallel Opportunities

- T006 and T007 (different files) after T004–T005
- After Phase 2, the four stories can proceed in parallel: they touch `title_bar.rs` /
  `status_bar.rs`, `sessions.rs`, `chat.rs` / `composer.rs` and `right_sidebar.rs` respectively.
  Test tasks T009, T010, T016 and T021 all read `lib.rs`; edit it from one task at a time.
- Within US1: T012 and T013. Within US3: T020 beside T017–T019.

---

## Parallel Example: after Phase 2

```bash
Task: "T012 [US1] title_bar.rs: check frame and replace literals"
Task: "T013 [US1] status_bar.rs: check content and replace literals"
Task: "T014 [US2] sessions.rs: check grouping"
Task: "T020 [US3] composer.rs: check control order and replace literals"
Task: "T022 [US4] right_sidebar.rs: check tabs"
```

---

## Implementation Strategy

### MVP First

1. Phase 1 and Phase 2 (tokens are the only real code change expected here)
2. Phase 3 (US1): the frame, with its window tests green
3. Stop and compare with `Main.dc.html` at 1440×900

### Incremental Delivery

1. US1 frame → US2 sessions → US3 center and composer (all P1, the full MVP window)
2. US4 right sidebar (P2)
3. Phase 7: literal checks, gates, deviations table, quickstart

---

## Notes

- Only tab selection and the three tab-selecting links have an effect (FR-006); do not add hover or
  click behavior to other controls.
- Do not start any process, read any project file, or add a dependency (FR-007, FR-008).
- Commit after each phase.
