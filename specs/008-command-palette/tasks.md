---

description: "Task list for the command palette"
---

# Tasks: Command palette

**Input**: Design documents from `specs/008-command-palette/`

**Prerequisites**: plan.md, spec.md (clarified 2026-12-13), research.md (R1–R11), data-model.md, contracts/ui.md, quickstart.md

**Tests**: Requested (constitution II, SC-003). Core logic is unit-tested in `coris_workspace` and `coris_project`; interactive behavior has window tests in `crates/coris_ui/src/palette.rs`, using a temporary folder, the in-process fake agent and the symbols from `sample.rs`.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1, US2, US3 from spec.md

---

## Phase 1: Foundational (core and theme)

- [X] T001 New module `crates/coris_workspace/src/palette.rs`, exported from `lib.rs`, containing:
  - `Scope`, `Group` (in display order), and `Query::parse`, which turns a leading `>` into `Scope::Commands` and a leading `@` into `Scope::Symbols` and trims the rest, per data-model.md `Query.scope` and `Query.text`;
  - `ItemKey` with `to_text`/`from_text`, per data-model.md `ItemKey`, with the stored forms from R6;
  - `Candidate` and `Ranked`.

  Tests: parsing of plain, `>` and `@` queries, spaces after the prefix, an empty query, and a round trip of every `ItemKey` variant through text, including paths that contain spaces.
- [X] T002 In `crates/coris_workspace/src/palette.rs`, add:
  - `score(query, &Candidate) -> Option<i32>`: the R3 subsequence scorer, ignoring case, with bonuses for consecutive characters and word starts, a gap penalty, and the file-name bonus from data-model.md `Candidate.name_start`;
  - `rank(&Query, sources)`: drops the groups the scope excludes, keeps each group's best `GROUP_LIMIT` (50), breaks ties shorter-first then alphabetically, and returns the groups in display order;
  - `recent_order`: recents that still resolve, newest first within each group. For a bare `>`, the caller lists all commands instead (data-model.md `Query.text`).

  Tests:
  - in-order, non-contiguous matching and non-matches;
  - case ignored;
  - a word start beats a mid-word match;
  - `tests/refund.rs` ranks above `src/refunds_old/mod.rs` for `refund`;
  - the per-group cap;
  - group order, with excluded groups dropped;
  - `recent_order` keeps order and skips unresolved keys.
- [X] T003 In `crates/coris_workspace/src/palette.rs`, add `binding_label` (R7). Tests: `cmd-,` gives `Ctrl ,`, `ctrl-k` gives `Ctrl K`, `ctrl-shift-f` gives `Ctrl Shift F`, `alt-enter` gives `Alt Enter`, and `cmd-shift-p` gives `Ctrl Shift P`.
- [X] T004 In `crates/coris_workspace/src/state.rs`, add the `palette_recent` table, raise `SCHEMA_VERSION` to 3, and add `touch_palette_recent` and `palette_recents` (data-model.md `palette_recent.workspace_key`, `palette_recent.key`, `palette_recent.opened_at`), keeping the newest `PALETTE_RECENT_LIMIT` (10) per workspace. A read-only store records nothing. Tests:
  - a touch moves an entry to the top;
  - the limit is 10;
  - workspaces are kept apart;
  - a stored key that does not parse is skipped;
  - a schema 2 database opens and upgrades to 3.
- [X] T005 [P] New module `crates/coris_project/src/files.rs`, exported from `lib.rs`, with `list_files(root, hide_ignored, cancel, batch)` (R5, data-model.md). It uses the Search tab's walk settings, lists files only as relative paths, and sends them in batches. Tests on a temporary folder:
  - nested files are listed;
  - `.git` is skipped;
  - a `.gitignore`d file is skipped only when `hide_ignored` is on;
  - a set `cancel` stops the walk.
- [X] T006 [P] Add the palette tokens to `crates/coris_ui/src/theme.rs`: `PALETTE_WIDTH`, `PALETTE_TOP`, `PALETTE_INPUT_HEIGHT`, `PALETTE_ROW_HEIGHT`, `PALETTE_KIND_WIDTH`, `PALETTE_LIST_MAX_HEIGHT`, `BACKDROP` and `BACKDROP_ALPHA` (R9, FR-005).
- [X] T007 [P] Add sample symbols to `crates/coris_ui/src/sample.rs`, under `#[cfg(test)]`: `fn refund_order` at `orders.rs:11` and `struct RefundRequest` at `models.rs:10`, as in the design (R1).

**Checkpoint**: `cargo test -p coris_workspace palette state` and `cargo test -p coris_project files` pass.

---

## Phase 2: User Story 1 — Jump anywhere from one field (P1) 🎯 MVP

**Goal**: Ctrl K or the title bar field opens the palette. Typing filters sessions, files and symbols; the arrows and Enter open one; Escape or a click outside closes the palette and gives focus back.

**Independent test**: Press Ctrl K, type part of a file name, press Down, then Enter. The file opens in the editor and the palette closes. Press Escape in a new palette: focus returns where it was.

- [X] T008 [US1] New module `crates/coris_ui/src/palette.rs`, registered in `crates/coris_ui/src/lib.rs`, containing:
  - the `Palette` entity (data-model.md `Palette.query`, `Palette.results`, `Palette.scroll`) and `PaletteEvent::{Close, Choose}`;
  - `Row`;
  - a render that follows the contracts/ui.md visual contract: backdrop, a 640 panel, a 48-high input with the "Esc" chip, headings shown only for non-empty groups, 34-high rows with the 64-wide kind column and a mono detail, a scrolling list of at most 420, the "Nothing matches" line for a non-empty query without results, and the footer;
  - the element ids from contracts/ui.md.

  Add `Shell.palette` and render `palette_overlay` last in `Shell::render`.
- [X] T009 [US1] In `crates/coris_ui/src/palette.rs`:
  - add the `palette::TogglePalette` action, bound to `cmd-k` on macOS and `ctrl-k` on Linux with no context, and register it with `palette::init` in both `init` lists of `lib.rs`;
  - add `ctrl-k` to `KEYS_FOR_PROGRAMS` in `crates/coris_ui/src/terminals.rs` (R8);
  - give the field in `crates/coris_ui/src/title_bar.rs` the id `command-field` and make a click on it call `toggle_palette`;
  - make `toggle_palette` save `window.focused(cx)` (data-model.md `Palette.restore`) and focus the input; make `close_palette` restore that focus.
- [X] T010 [US1] Sources in `crates/coris_ui/src/palette.rs`:
  - **Sessions** from `AgentSessions::sessions`: the kind is the folder, using `unique_names`; the detail is "agent · state".
  - **Files** from a background `list_files` per available folder, with each folder's "Hide ignored files" as in `Shell::sync_search`. Batches stream into the palette's index (data-model.md `Palette.files`), and the finished index is kept in `Shell.file_index` for the next open (R4). The kind is the folder and the detail is the parent directory.
  - **Symbols** from a list the shell passes in, empty in the app until `019-lsp` (R1).

  Rank on the background executor on every change and every new batch, discarding stale results by data-model.md `Palette.generation`. Keep the highlight by data-model.md `Palette.highlighted`; if that key is no longer listed, move it to the first row (FR-006).
- [X] T011 [US1] Keys and choosing in `crates/coris_ui/src/palette.rs`:
  - in `on_key_down`, `up` and `down` move through all rows without wrapping, with `scroll_to_item` keeping the row in view, `enter` chooses and `escape` closes;
  - a click on a row chooses it, and a click on the backdrop closes the palette;
  - `choose_palette_item` closes and restores focus first, then acts: a session is selected and the Chat tab is shown, a file opens with `open_file`, and a symbol opens its file at its line as `searching::open_match` does (R8).
- [X] T012 [US1] Recents in `crates/coris_ui/src/palette.rs`: choosing records the item with `StateStore::touch_palette_recent`, or in data-model.md `Shell.palette_recent` when the workspace has no key. An empty query shows `recent_order` over the current items; with no recents, no rows show (Clarification Q1, R6).
- [X] T013 [US1] Window tests in `crates/coris_ui/src/palette.rs`:
  - Ctrl K opens the palette with the input focused, and a click on `command-field` opens it too;
  - Escape and a click on the backdrop close it, and focus returns to the editor it came from;
  - typing filters, groups show in order (SESSIONS, FILES, SYMBOLS) and empty groups are hidden;
  - Down then Enter opens the file;
  - Enter on a session selects it;
  - Enter on a sample symbol opens its file at its line;
  - a click on a row opens it;
  - an empty query shows recents newest first, and none at first;
  - "Nothing matches" shows when nothing matches;
  - the highlighted row stays in view after many Downs;
  - on Linux, `ctrl-k` matches only `NoAction` in the `Terminal` context, extending the `020` R13 check in `terminals.rs`.

**Checkpoint**: US1 works on its own; `cargo test -p coris_ui palette` passes.

---

## Phase 3: User Story 2 — Narrow to commands or symbols (P2)

**Goal**: `>` shows only commands, `@` only symbols, and Ctrl Shift P opens the palette on `>`. Choosing a command runs it, and its current binding is shown.

**Independent test**: Type `>set`: only COMMANDS remains, with "Open settings · Ctrl ,", and Enter opens Settings. Type `@ref`: only SYMBOLS remains. Ctrl Shift P opens the palette reading `>`, with every available command listed.

- [X] T014 [US2] Command table in `crates/coris_ui/src/palette.rs` (R7, data-model.md `PaletteCommand.id`, `PaletteCommand.available`):
  - the rows listed in R7; New session and Open folder run `open_new_session` and `open_folder_dialog` and have no action, since they have no key;
  - a command whose `available` is false is not listed;
  - the detail is `binding_label` of the first binding found by `window.bindings_for_action_in_context` for the `Shell` context, or empty;
  - choosing a command gives focus to the shell, then runs the entry's `Shell` method (R8).
- [X] T015 [US2] In `crates/coris_ui/src/palette.rs`, add the `palette::OpenCommands` action, bound to `cmd-shift-p` on macOS and `ctrl-shift-p` on Linux with no context, and add `ctrl-shift-p` to `KEYS_FOR_PROGRAMS` in `crates/coris_ui/src/terminals.rs`. Add `open_palette_commands`, which opens the palette with `>` typed and the cursor at the end, or sets an open palette's query to `>`. A bare `>` lists every available command in table order (US2.2, R6).
- [X] T016 [US2] Window tests in `crates/coris_ui/src/palette.rs`:
  - `>set` leaves only COMMANDS, the row reads "Open settings" with detail `Ctrl ,`, and Enter opens the Settings tab;
  - `@ref` leaves only SYMBOLS;
  - Ctrl Shift P opens the palette with query `>` and all available commands;
  - pressing it again keeps the palette open on `>`;
  - "Show Git Graph" is not listed without a git folder;
  - on Linux, `ctrl-shift-p` matches only `NoAction` in `Terminal`.

**Checkpoint**: US1 and US2 both work.

---

## Phase 4: User Story 3 — Results come from the workspace (P2)

**Goal**: The palette ranks the workspace's own sessions and files by match quality, with files from every folder, without blocking typing.

**Independent test**: In a two-folder workspace, type part of a file name from the second folder. It appears with that folder in the kind column, and Enter opens it in the editor.

- [X] T017 [US3] Window tests in `crates/coris_ui/src/palette.rs`:
  - a file from the second folder is found and opens;
  - the same file name in two folders gives two rows told apart by the folder column;
  - an ignored file is not listed while that folder hides ignored files;
  - a better match arriving in a late batch keeps the highlight on the item the user moved to (FR-006);
  - FR-009 holds by construction for now: `coris_ui` does not depend on `coris_lsp`, so the palette cannot start a server, and no test is written. `019-lsp` MUST add one for a folder with a configured but disabled server.
- [X] T018 [US3] Add a performance test in `crates/coris_workspace/src/palette.rs`, marked `#[ignore]` and run in release by the quickstart: `rank` over 100,000 synthetic paths finishes well within the SC-004 budget of 200 ms (the ranking is the only per-keystroke work once the file list is known, R4). Record the timing in research.md R3.

**Checkpoint**: all user stories work.

---

## Phase 5: Polish

- [X] T019 [P] Update `docs/ARCHITECTURE.md` with the palette data flow (`coris_workspace::palette`, `coris_project::files`, `coris_ui::palette`, and the `palette_recent` table in the state database), and fill the Deviations table in `specs/008-command-palette/spec.md` from research.md R11.
- [X] T020 [P] Add a `palette[=query]` mode to the visual-test `shot` example in `crates/coris_ui/examples/`, and compare it with `CommandPalette.dc.html` at 1440×900, within 1 px (SC-002).
- [X] T021 Run the quality gates (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`) and walk through quickstart.md.

---

## Dependencies & execution order

- **Phase 1**: T001 → T002 → T003 (same file). T004 needs `ItemKey` from T001. T005, T006 and T007 are independent of all of them.
- **US1 (Phase 2)** needs T001–T007. Within it: T008 → T009 → T010 → T011 → T012 → T013.
- **US2 (Phase 3)** needs US1's overlay (T008–T011) and T003. T014 → T015 → T016.
- **US3 (Phase 4)** needs T010; its tasks are tests and a measurement, and can run after US1 and in parallel with US2. They touch the same test module, so the order is coordinated.
- **Polish** comes last. T019 and T020 can run in parallel.

## Parallel example

```text
# Phase 1, at once:
T001–T003 (coris_workspace/palette.rs)   T005 (coris_project/files.rs)
T006 (coris_ui/theme.rs)                 T007 (coris_ui/sample.rs)
# then T004 (coris_workspace/state.rs)
```

## Implementation strategy

1. **MVP**: Phase 1 plus US1. Ctrl K jumps to sessions, files and (sample) symbols, with recents. Stop and check with the US1 independent test.
2. Add US2: commands, the `>`/`@` prefixes and Ctrl Shift P.
3. Add US3: the multi-folder and late-result tests, and the performance measurement.
4. Polish: architecture document, deviations, visual check, gates.

---

# Part C: quick pick and command center (User Stories 4 to 6, design `de6c5d2` and `b0b3d17`)

**Input**: plan.md § Part C, research.md R12–R20, data-model.md § Part C, contracts/ui.md § Part C, quickstart.md § Part C.

**Tests**: Requested, as for Parts A and B (constitution II, SC-003). Core rules get unit tests in `coris_workspace`; the quick pick, the command center and the keys get window tests in `crates/coris_ui/src/palette.rs`. Tests that pressed Ctrl K or checked the old overlay (headings, kind column, backdrop) are rewritten in the story that replaces the behavior.

**Taken as decided** when `/speckit-tasks` ran after the plan: the Back/Forward answer of R17 and the macOS keys ⌃- / ⌃⇧- of R18. T022 writes both into the spec.

---

## Phase 6: Setup (spec in step with the plan)

- [X] T022 Update `specs/008-command-palette/spec.md`:
  - Fill the open Clarifications answer for Go Back / Go Forward with R17's rule: a per-window history of places, an editor tab with its caret line or a session's Chat tab; a jump of more than 10 lines in one file is a new place; only the app's own jumps are recorded.
  - Change the Edge Case "A command that cannot run now … is not listed" to "is listed; choosing it says why and runs nothing" (US5.2, R15).
  - In US4.1, the box outline becomes `border-strong` and the name `foreground` (R19).
  - Add SC-002 sizes for the quick pick: 600 wide, 4 from the top, a 28-high input and 24-high rows.
  - Add Deviations rows:
    - Back and Forward on macOS are ⌃- / ⌃⇧- (R18).
    - The Files placeholder drops ": to go to line" (R13).
    - The workspace chip stays until `035` (R12).
- [X] T023 [P] In `specs/017-settings-keymap/spec.md` FR-008a, write that Back and Forward are Alt ← / Alt → on Linux and ⌃- / ⌃⇧- on macOS (research R18 of `008`).

---

## Phase 7: Foundational (core rules, theme, widgets)

**Purpose**: plain logic and building blocks that US4 to US6 all use. No UI behavior changes yet, except where noted.

- [X] T024 In `crates/coris_workspace/src/palette.rs`:
  - add `Mode`, and change `Scope` and `Query::parse(mode, input)` as described in data-model.md `Mode`, `Scope` and `Query`;
  - remove `Scope::All`, and update the existing parse tests to the new signature.

  New tests:
  - In Files mode, `%x`, `#x`, `@x`, `?` and `>x` give `Text`, `Sessions`, `Symbols`, `Help` and `Commands`, with the rest trimmed.
  - In Files mode, plain text gives `Files`.
  - In Commands mode, input with and without a leading `>` gives `Commands`.
  - In Recent mode, `>x` gives `Recent` with text `>x`.
- [X] T025 In `crates/coris_workspace/src/palette.rs`, make `rank` merge sessions and files for `Scope::Files` (data-model.md `rank`), and change `recent_order` to return recents across groups in stored order. Add `command_order` (data-model.md `recent_order`). Tests:
  - a file that scores higher than a session is listed above it;
  - on equal scores the session comes first;
  - each kind is still capped at `GROUP_LIMIT`;
  - empty-input recents of a session and two files keep the stored order;
  - `command_order` puts recent ids first, newest first, then the rest in table order, with no duplicates and unknown recent ids dropped.
- [X] T026 [P] New module `crates/coris_workspace/src/nav.rs`, exported from `lib.rs`, with `Place`, `History`, `NAV_LIMIT` (50) and `NAV_JUMP_LINES` (10). The functions are those of data-model.md `History` (`History.places`, `History.at`, `Place.line` from 0). Tests:
  - visit, back and forward;
  - a visit after going back drops the places ahead;
  - same file 10 lines apart updates the line, 11 lines apart pushes;
  - a session visit always pushes;
  - the oldest place is trimmed past 50;
  - `set_line` changes the current file place and ignores a session;
  - `back` and `forward` skip places the predicate rejects, and return `None` without moving at either end or when every place is rejected;
  - `can_back` and `can_forward`;
  - `clear`.
- [X] T027 [P] In `crates/coris_workspace/src/state.rs`, add `RecentWorkspace::is_workspace_file` (data-model.md `coris_workspace::state`). Test: true for an entry touched with `WorkspaceKey::file`, false for `WorkspaceKey::folder`.
- [X] T028 [P] In `crates/coris_ui/src/theme.rs`, add the R19 tokens:
  - `QUICK_PICK_WIDTH` 600, `QUICK_PICK_TOP` 4, `QUICK_PICK_INPUT_HEIGHT` 28, `QUICK_PICK_ROW_HEIGHT` 24;
  - `QUICK_PICK_LIST_MAX_HEIGHT` 640, `QUICK_PICK_SHADOW_ALPHA` 0.45;
  - `KEY_CAP_HEIGHT` 18, `TEXT_KEY_CAP` 10.5, `NAV_BUTTON_SIZE` 26, `NAV_ICON_SIZE` 16.

  Reuse existing tokens wherever the value already exists (`RADIUS_CARD`, `RADIUS_ICON_BUTTON`, `RADIUS_CHIP`, `TEXT_BRANCH`). The old `PALETTE_*` and `BACKDROP*` tokens are removed in T047.
- [X] T029 [P] In `crates/coris_ui/src/widgets.rs`, add `key_cap(text)` (research R19: 18 high, min 14 wide, padding 0 4, radius 4, `elevated` with a `border-strong` outline, mono at `TEXT_KEY_CAP`, `foreground`). Also add `key_caps(label)`, which splits a `binding_label` string on spaces into caps.
- [X] T030 [P] In `crates/coris_ui/src/search.rs`, drop `#[cfg(feature = "visual-test")]` from `Search::set_query` (research R13), so the `%` prefix can use it.

**Checkpoint**: `cargo test -p coris_workspace` passes. `coris_ui` still builds with the old overlay: adapt its call sites to `Query::parse(Mode::Files, …)` and treat the old `Scope::All` paths as `Files`.

---

## Phase 8: User Story 4 — The command center opens a quick pick (P1) 🎯 MVP

**Goal**: The title bar's command center (Back, Forward, the name box) opens a 600-wide quick pick in Files mode. It has mode rows, recents, one ranked list, the `%`, `#`, `@` and `?` prefixes, and working Back and Forward.

**Independent Test**: Click the box: the quick pick opens under it with the seven mode rows and the recent items. Type "ord": the mode rows go away and `orders.rs` is first. Enter opens it. Open a second file and press Alt ← (⌃- on macOS): the first file is back.

- [X] T031 [US4] In `crates/coris_ui/src/title_bar.rs`, replace the "Jump to…" field with the command center (contracts/ui.md Part C, research R19):
  - `nav-back` and `nav-forward` icon buttons, dimmed when `Shell.nav` cannot move;
  - the `command-center` box, whose click runs `TogglePalette`;
  - the name: "<name> (Workspace)" when `workspace.file` is set, the folder name otherwise, and "No workspace open" with no folder (FR-015);
  - Back and Forward tooltips naming their current bindings.

  The workspace chip stays (R12).
- [X] T032 [US4] In `crates/coris_ui/src/palette.rs`, update the actions and keys (contracts/ui.md Part C, R18):
  - add the actions `GoToSymbolInEditor`, `GoBack` and `GoForward`, with their per-platform key constants;
  - leave `TogglePalette` unbound, removing `TOGGLE_KEY`;
  - wire the handlers in `crates/coris_ui/src/lib.rs` next to the existing palette actions;
  - replace `toggle_palette`, `open_palette_commands` and `open_palette_files` with `open_quick_pick(mode, input, …)`, keeping thin callers;
  - remove `Palette.only_files`.
- [X] T033 [US4] In `crates/coris_ui/src/palette.rs`, rewrite the overlay render as the quick pick (contracts/ui.md Part C, Visual contract and Element ids):
  - a transparent `quick-pick-dismiss` layer;
  - a 600 panel at top 4 with a shadow;
  - the input box with the per-mode placeholder;
  - one list with no headings, using row icons, details and tags (data-model.md `Row.tag`, `Row.detail`);
  - "No matching results";
  - the footer buttons, which switch mode.

  Remove the backdrop, the headings, the kind column and the Part A footer.
- [X] T034 [US4] In `crates/coris_ui/src/palette.rs`, show the mode rows (data-model.md `ModeRow`, and `Palette.modes_shown`) when the Files scope has empty text. Add a separator after them, and give each row key caps from its action's binding. Then:
  - Replace `highlighted: Option<ItemKey>` with data-model.md `Highlight`, kept by identity across results (FR-006).
  - Up and Down cross from the mode rows into the items.
  - Choosing a mode row sets its prefix, or switches to Recent mode for Open Recent (US4.5).
- [X] T035 [US4] In `crates/coris_ui/src/palette.rs`, build the Files-scope rows from the merged `rank` and `recent_order` (T025): "session · <folder> · <agent>" for sessions and "<folder> · <parent>" for files (research R14). Tag the first recent row "recently opened". Then add the scopes:
  - **`#`** lists the open sessions.
  - **`@`** keeps the `palette_symbols` whose path is the active editor tab's file (data-model.md `Palette.active_file`).
  - **`?`** lists the mode rows.
  - **`%`** shows one "Search for '<text>' in files" row. Enter emits `SearchText`, and `Shell::search_text` shows the Search view and calls `Search::set_query`.
- [X] T036 [US4] In `crates/coris_ui/src/palette.rs`, add Back and Forward (research R17):
  - Add the `Shell.nav` field (data-model.md `Shell.nav`) in `crates/coris_ui/src/lib.rs`.
  - `record_place` visits the place the center shows. It is called from `select_center` (`crates/coris_ui/src/lib.rs`), which every tab and session switch goes through, so `editing.rs` and `agent_sessions.rs` need no change; `nav_sync` stores the caret line of a file being left, and a jump inside one file (`open_match` in `crates/coris_ui/src/searching.rs`, a symbol in `choose_palette_item`) calls `nav_sync` before moving the caret and `record_place` after.
  - `go_back` and `go_forward` show the returned place without recording it. They reopen the file at its line, or select the session and its Chat tab. A file that no longer exists, or a closed session, is not live.
  - Call `nav.clear()` in `open_workspace` (`crates/coris_ui/src/workspace_actions.rs`).
- [X] T037 [US4] In `crates/coris_ui/src/terminals.rs` (Linux `KEYS_FOR_PROGRAMS`), add `ctrl-shift-o`, `alt-left` and `alt-right`, and remove `ctrl-k` (R18).
- [X] T038 [US4] Window tests in `crates/coris_ui/src/palette.rs`. Rewrite or remove the Part A tests that used Ctrl K, headings, kind columns or the backdrop; keep the ranking, late-batch and recents tests on the new ids.
  - **Command center.** The box reads the workspace name, and "No workspace open" with no folder. `nav-back` and `nav-forward` are dimmed at start.
  - **Opening.** A click on the box and `FILES_KEY` open Files mode with `quick-pick-input` focused, the seven mode rows, and the recents with the first tagged. Ctrl K (`cmd-k` / `ctrl-k`) opens nothing.
  - **Filtering.** Typing hides the mode rows and lists a file and a session in score order. Enter opens the file. Down from the last mode row reaches the first item.
  - **Mode rows and prefixes.**
    - Choosing "Go to Session" sets `#`, which lists sessions only.
    - `@` with a sample-symbol file active lists only that file's symbols.
    - `%refund` plus Enter shows the Search view with "refund" in its query.
    - `?` lists the modes.
  - **Back and Forward.**
    - Open file A, then file B: Back shows A, then Forward shows B, and the buttons' disabled states follow.
    - Moving more than 10 lines in A through a symbol jump makes a new place.
    - A session visit followed by Back returns to the file.
    - Back skips a deleted file.
  - **Closing.** Escape and a click on `quick-pick-dismiss` close, and focus returns.
  - **Terminal (Linux).** `alt-left` and `ctrl-shift-o` do nothing in a focused terminal.

**Checkpoint**: US4's independent test passes; the app has a working command center and Files mode.

---

## Phase 9: User Story 5 — Commands mode (P1)

**Goal**: `>` or Ctrl Shift P lists "Category: Name" commands with key caps, with the recently used first and tagged. An unavailable command says why; Backspace on `>` returns to Files mode.

**Independent Test**: Press Ctrl Shift P. The input holds `>` and the first row is tagged "recently used". Type "split": "View: Split Right" appears and runs on Enter. Choosing it again warns that it is not available, and the quick pick stays open.

- [X] T039 [US5] In `crates/coris_ui/src/palette.rs`, change `PaletteCommand` to `category` and to `available -> Result<(), &'static str>` (data-model.md `PaletteCommand`). Rewrite `COMMANDS` as the table of research R15, keeping the existing ids. The new entries call existing `Shell` methods (`open_workspace_dialog`, `pick_folder_to_add`) and the new ones (`open_quick_pick`, `go_back`, `go_forward`).
  - Rows show "Category: Name", which is the matched text, and key caps from the binding (T029).
  - Every command is listed.
- [X] T040 [US5] In `crates/coris_ui/src/palette.rs`:
  - Commands scope with empty text orders rows by `command_order` (T025) over the stored recents, and tags the first "recently used" when it is a recent.
  - Typing `>` in Files mode switches to Commands mode, and Backspace on a lone `>` returns to Files mode (data-model.md state transitions).
  - In `choose_palette_item`, a command whose `available` fails pushes the warning "<Category: Name> is not available: <reason>", keeps the quick pick open, and records no recent (contracts/ui.md, Shell methods).
- [X] T041 [US5] Window tests in `crates/coris_ui/src/palette.rs`:
  - `COMMANDS_KEY` opens on `>`, and every command row reads "Category: Name".
  - After running "Preferences: Open Settings", it is first and tagged "recently used".
  - "Open Settings" shows the key caps of its binding.
  - Choosing "View: Split Right" while split warns, keeps the quick pick open, and does not split again.
  - Backspace on `>` returns to Files mode with the mode rows.
  - `COMMANDS_KEY` while Files mode is open switches to `>`.

**Checkpoint**: US4 and US5 work.

---

## Phase 10: User Story 6 — Recent folders and workspaces (P2)

**Goal**: Ctrl R (⌃R on macOS) lists recent folders and workspaces with their paths. × forgets one; Enter opens one here after the unsaved check, and Ctrl+Enter opens it in a new window.

**Independent Test**: Press Ctrl R; the folders and workspaces opened before are listed with their paths, without the open one. Point at one and press ×: it leaves the list. Enter on another replaces the workspace in this window.

- [X] T042 [US6] In `crates/coris_ui/src/palette.rs`:
  - Add `OpenRecent`, `ctrl-r` on both platforms (R18), and handle it in `crates/coris_ui/src/lib.rs`.
  - Recent mode builds data-model.md `RecentRow`s from `state.recent(RECENT_LIMIT)`, leaving out the open workspace's key. `RecentRow.name` gets " (Workspace)" when `is_workspace_file`, and `RecentRow.parent` comes from `settings_view::short_path`.
  - Each row has the workspace or folder icon, and the first is tagged "folders & workspaces".
  - Filter with the scorer over "name parent".
  - Use the Recent placeholder, with "Ctrl" read as ⌘ on macOS.
- [X] T043 [US6] In `crates/coris_ui/src/palette.rs`:
  - × (`quick-pick-remove-{n}`) shows on the pointed and the highlighted row, and emits `Remove(key)`. `forget_recent_workspace` calls `state.forget_recent`, rebuilds the list and moves the highlight to the next row (FR-013).
  - Enter or a click emits `OpenRecent { new_window: false }`. `secondary-enter` or a secondary click emits it with `new_window: true`.
  - `Shell::open_recent` follows contracts/ui.md: `resolve_unsaved` over every dirty doc, then `startup::open_path`, `open_workspace`, `startup::touch_recent` and `nav.clear()`. If the path does not open, it shows a warning and keeps the entry. With `new_window` it calls `open_main_window(Boot::open(Some(path)))`, made `pub(crate)` in `crates/coris_ui/src/lib.rs`.
  - Opening executes nothing (FR-014).
- [X] T044 [US6] In `crates/coris_ui/src/terminals.rs`, add `ctrl-r` to the Linux `KEYS_FOR_PROGRAMS`, and bind `ctrl-r` to `NoAction` in the `Terminal` context on macOS (R18).
- [X] T045 [US6] Window tests in `crates/coris_ui/src/palette.rs`, with folders touched into the in-memory store:
  - `OpenRecent`'s key opens Recent mode listing them newest first, without the open workspace. A `.coris-workspace` entry reads "<name> (Workspace)", and the first row is tagged.
  - Typing filters by name and path.
  - × removes the row from the list and from `state.recent`, and the folder still exists.
  - Enter on a folder replaces the workspace (the explorer shows its root) and `nav-back` is dimmed.
  - With an unsaved tab and `confirm_close_unsaved` on, the unsaved dialog shows first.
  - A path deleted after touching shows a warning and stays listed.
  - The terminal test: `ctrl-r` does nothing in a focused terminal, on both platforms.

**Checkpoint**: all Part C stories work.

---

## Phase 11: Polish

- [X] T046 [P] In `crates/coris_ui/src/keymap_view.rs`, add the entries Open recent, Go to symbol in editor, Go back and Go forward, and show "Open command palette" (`TogglePalette`) as Not set. Update the keymap tests that pressed `TOGGLE_KEY` to use `FILES_KEY`, and tick FR-008a's palette parts in `specs/017-settings-keymap/tasks.md` if it tracks them.
- [X] T047 Remove the tokens only the old overlay used from `crates/coris_ui/src/theme.rs` (`PALETTE_*`, `BACKDROP`, `BACKDROP_ALPHA`), checking with `grep` that nothing else uses them. Also remove imports and helpers the rewrite left unused in `crates/coris_ui/src/palette.rs`.
- [X] T048 [P] Add a `quick-pick=<files|commands|recent>` mode to `crates/coris_ui/examples/shot.rs`. Compare the main window and the three modes with `Main.dc.html` and `CommandPalette.dc.html` at `de6c5d2`, at 1440×900, within 1 px (SC-002). Record any further deviation in the spec.
- [X] T049 [P] Update `docs/ARCHITECTURE.md` § Command palette:
  - the quick pick's modes and prefixes;
  - `coris_workspace::nav` and the per-window history;
  - Recent mode reusing the `recent` table;
  - Ctrl K being free.

  Update the `coris_workspace` row of the crate table to name `nav`.
- [X] T050 In `specs/008-command-palette/spec.md`, set **Status** to Implemented for User Stories 4 to 6 (FR-012 waits for `035-menu-bar`). Move the **Design reference** to `b0b3d17` and drop the **Design sync pending** line. Update `003-main-shell`'s status where it names the command center (US5.4).
- [X] T051 Run the quality gates (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`) and walk through quickstart.md § Part C.

---

## Part C dependencies & execution order

- **Setup (Phase 6)**: T022 and T023 come before anything else; they touch only specs and can run together.
- **Foundational (Phase 7)**: T024 → T025 (same file). T026, T027, T028, T029 and T030 are independent of each other and of T024.
- **US4 (Phase 8)** needs all of Phase 7. Order: T031 and T032, then T033 → T034 → T035 → T036 (all in `palette.rs`), then T037, then T038.
- **US5 (Phase 9)** needs T033–T034 and T025. Order: T039 → T040 → T041.
- **US6 (Phase 10)** needs T033–T034 and T027. Order: T042 → T043 → T044 → T045. It is independent of US5, but both edit `palette.rs`, so run them one after the other.
- **Polish (Phase 11)** comes after the stories. T046, T048 and T049 can run in parallel; T047 waits for T033; T050 and T051 come last.

## Part C parallel example

```text
# Phase 7, at once:
T024→T025 (coris_workspace/palette.rs)   T026 (coris_workspace/nav.rs)
T027 (coris_workspace/state.rs)          T028 (coris_ui/theme.rs)
T029 (coris_ui/widgets.rs)               T030 (coris_ui/search.rs)
# Phase 11, at once:
T046 (keymap_view.rs)   T048 (examples/shot.rs)   T049 (docs/ARCHITECTURE.md)
```

## Part C implementation strategy

1. **MVP**: Phases 6 and 7 plus US4. This gives the command center, Files mode with the mode rows and prefixes, and Back and Forward. It replaces Ctrl K with Ctrl P. Stop and check with US4's independent test.
2. **Add US5**: "Category: Name" commands, recently used first, and the unavailable warning.
3. **Add US6**: the Recent mode with ×, Enter and Ctrl+Enter.
4. **Polish**: keymap page, old tokens, visual check, architecture document, statuses, gates.
