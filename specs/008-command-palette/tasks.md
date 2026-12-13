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
