# Tasks: Editor commands of the menus (068)

**Input**: [spec.md](./spec.md), [plan.md](./plan.md), [research.md](./research.md) (R1–R12),
[data-model.md](./data-model.md), [contracts/core-api.md](./contracts/core-api.md),
[contracts/commands.md](./contracts/commands.md), [quickstart.md](./quickstart.md)

**Tests**: required by FR-004, FR-017 and the constitution. A core task includes its unit tests.
Each story ends with its window tests, which also cover the enabled state of the story's items.

**Format**: `[ID] [P?] [Story?] Description`. **[P]**: other files than the tasks beside it, and
nothing unfinished needed.

## Phase 1: Setup

- [x] T001 Work on branch `feat/068-editor-commands` (CONTRIBUTING.md) and check that `cargo test -p coris_project -p coris_git -p coris_workspace -p coris_settings -p coris_ui` passes before any change in `crates/`

## Phase 2: Foundational (blocks every story)

- [x] T002 [P] Create `crates/coris_project/src/edit.rs` with `Sel`, `Edit` and the helper that joins ordered small edits into one `Edit` and maps selections through them, merging those that meet; export it from `crates/coris_project/src/lib.rs`. Fields as in `data-model.md` `Sel.range`, `Sel.reversed`, `Edit.span`, `Edit.text`, `Edit.selections`. Unit tests: beyond ASCII, touching selections, active one first
- [x] T003 [P] In `crates/coris_workspace/src/menu.rs`, make `068-editor-commands` the owner of the 26 items of `contracts/commands.md`; adjust its owner test
- [x] T004 In `crates/coris_ui/src/editor.rs`, give the text area of `file_view` the key context `FileEditor`, and add `Editors::jump(id, line, column)` (R9): text instead of the rendered view, clamped cursor, focus, line in the middle, sharing the centering code of `show_match`
- [x] T005 Create `crates/coris_ui/src/edit_commands.rs`: the `FileEditor > Input && mode == editor` context constant, `init` for keys (called in `crates/coris_ui/src/lib.rs` before `keymap_view::init`), the predicates Text, Editable and File of `contracts/commands.md`, and `Shell::edit_handlers`, called from `menu_handlers` in `crates/coris_ui/src/menus.rs`. Add the When phrase "file editor focused" to `when_label` in `crates/coris_ui/src/keymap_view.rs` (R3)

**Checkpoint**: nothing changes for the user; all tests pass.

## Phase 3: User Story 1 — Move through code under review (P1) 🎯 MVP

**Goal**: Go to Line…, Next and Previous Change, Last Edit Location, all with Back.

**Independent test**: in a committed file with lines 10 and 200 changed, Next Change goes to each in
turn; Go to Line… with "120" goes to line 120; Last Edit Location returns to the last line typed on.

- [x] T006 [P] [US1] `Scope::Line` for `:` and `parse_line` in `crates/coris_workspace/src/palette.rs` (R8), with unit tests: `42`, `42:7`, empty, `0`, `x`, larger than `u32`
- [x] T007 [P] [US1] `changed_rows` and `next_change` in `crates/coris_git/src/diff.rs`, exported from `crates/coris_git/src/lib.rs` (R7), with unit tests: two changes 3 lines apart stay two, touching lines are one, a removal in the middle and at the end, wrapping both ways, backward from inside a change
- [x] T008 [P] [US1] Make `normalize` public in `crates/coris_project/src/doc.rs`, with a doc comment
- [x] T009 [US1] The `:` view in `crates/coris_ui/src/palette.rs`: the texts of `contracts/commands.md`, Enter runs `nav_sync`, `jump`, `record_place`, Enter on text that does not parse does nothing, a "Go to Line" row in the `?` list, and `Shell::open_palette_line`
- [x] T010 [US1] Create `crates/coris_ui/src/line_changes.rs`: `data-model.md` `Shell.line_changes`, read in the background from `head_commit`, `file_at` and `normalize` when a file is shown, after `EDIT_DELAY` and on `StatusChanged`, and dropped with its tab, beside the blame calls in `crates/coris_ui/src/lib.rs`; `Shell::go_to_line_change(forward)` reads once more, then jumps, clamped to the last line. Reuse `blame_repo` from `crates/coris_ui/src/blame_view.rs`
- [x] T011 [US1] In `crates/coris_ui/src/editor.rs`, set `data-model.md` `OpenDoc.own_text` in `write_through`, `reload_one` and `sync_twins`, and let `EditorsEvent::Edited` say whether the user made the edit (R9)
- [x] T012 [US1] `data-model.md` `Shell.last_edit` in `crates/coris_ui/src/lib.rs`, set from the user's `Edited` events and moved by `entry_renamed` in `crates/coris_ui/src/workspace_actions.rs`; `Shell::go_to_last_edit` in `crates/coris_ui/src/edit_commands.rs` reopens a closed file
- [x] T013 [US1] Handlers, keys and Keymap entries of Go to Line…, Next Change, Previous Change and Last Edit Location in `crates/coris_ui/src/edit_commands.rs` and `crates/coris_ui/src/keymap_view.rs`; with a diff tab in front the two change items call `Diffs::go_to_change`
- [x] T014 [US1] Window tests in `crates/coris_ui/src/edit_commands.rs` and `crates/coris_ui/src/line_changes.rs` for US1.1–1.8: also a CRLF file, an untracked file and no repository (disabled), an agent's write that does not move the last edit, a rendered Markdown file that switches to its text, a read-only file, and `ctrl-g` in the find bar doing nothing

**Checkpoint**: US1 works alone and can ship.

## Phase 4: User Story 2 — Edit whole lines (P1)

**Goal**: comments, moving, copying and duplicating, each undone in one step with its selections.

**Independent test**: select three lines of a Rust file, Ctrl / twice gives the text back, Alt ↓ moves
them down by one.

- [x] T015 [P] [US2] `crates/coris_project/src/edit/comments.rs`: `comment_forms` with the values of `data-model.md` `CommentForms.line` and `CommentForms.block`, `toggle_line_comment`, `toggle_block_comment` (R4). Unit tests for US2.1–2.3 and 2.8: every language, `.json` against `.jsonc`, blank lines, mixed indentation, a selection ending at column 0, several cursors
- [x] T016 [P] [US2] `crates/coris_project/src/edit/lines.rs`: `move_lines`, `copy_lines`, `duplicate`. Unit tests for US2.4–2.6 and 2.8: first and last line, no final newline, groups that touch, two cursors on one line, one group at the edge while another moves
- [x] T017 [US2] Create `crates/coris_ui/src/editor/edits.rs`: `Editors::apply_edit` (R2) with `data-model.md` `OpenDoc.steps`, `EditStep.before`, `EditStep.after`, `EditStep.span`, `EditStep.caret`, `EditStep.selections_before` and `EditStep.selections_after`; `on_change` in `crates/coris_ui/src/editor.rs` restores the selections on Undo and Redo. It does nothing when the file is read-only or an input method is composing
- [x] T018 [US2] Handlers, keys and Keymap entries of the seven items of this story in `crates/coris_ui/src/edit_commands.rs` and `crates/coris_ui/src/keymap_view.rs`
- [x] T019 [US2] Window tests for US2 and SC-005 in `crates/coris_ui/src/editor/edits.rs`: every command, then one Undo gives the same bytes and selections, over LF, CRLF, no final newline, "é" and emoji; Redo; typing before and after stays its own step; deleting a comment by hand is not taken for Undo; a file in two groups; disabled for read-only, plain text (comments), picture, rendered Markdown and chat; Alt ↑ in a Review tab still moves between changes

**Checkpoint**: US1 and US2 work.

## Phase 5: User Story 3 — Save and open files from the menu (P1)

**Goal**: Save All, Save As…, Revert File, Auto Save, New File, Open File….

**Independent test**: change three files, Save All: no dots, and the disk has the three texts. Save
As… on one: the tab has the new name and the old file is unchanged.

- [x] T020 [US3] `Editors::save_all` in `crates/coris_ui/src/editor.rs` (R10), returning `data-model.md` `SaveAll.skipped` and `SaveAll.failed`; `Shell::save_all` in `crates/coris_ui/src/editing.rs` shows one message
- [x] T021 [US3] `Editors::save_as` in `crates/coris_ui/src/editor.rs` and `Shell::save_as_file_dialog` in `crates/coris_ui/src/editing.rs`, in the order of R11: refusal, write, closing the target's tabs, new path, language, preview and picture state, language server hooks, watches, layout, and `Shell.last_edit`
- [x] T022 [US3] Revert File and the Auto Save toggle in `crates/coris_ui/src/editing.rs` (R12), with the Auto Save check in `menu_state` of `crates/coris_ui/src/menus.rs`
- [x] T023 [US3] New File: `start_new_entry` in `crates/coris_ui/src/files.rs` takes the folder to use, and the Explorer is shown first; Open File… in `crates/coris_ui/src/editing.rs` with `prompt_for_paths`, then `open_file` for each (R12)
- [x] T024 [US3] Handlers, keys (`NoAction` in `Terminal` for the two that have one) and Keymap entries of the six items in `crates/coris_ui/src/edit_commands.rs` and `crates/coris_ui/src/keymap_view.rs`; take `NewFile` out of the never-available list in the tests of `crates/coris_ui/src/menus.rs`
- [x] T025 [US3] Window tests for US3.1–3.10 and SC-006 in `crates/coris_ui/src/editing.rs`: a file changed on disk before its notice shows, "Keep mine", a file that cannot be written, one file in two groups, Save As… over a tab with and without edits, cancelled, failed, from a read-only tab, to another language; Revert then Undo; Auto Save in both modes; a refused binary and a file outside the folders; enabled states

**Checkpoint**: the three P1 stories work.

## Phase 6: User Story 4 — Edit in several places at once (P2)

**Goal**: add cursors, and select occurrences.

**Independent test**: with the cursor in a word that appears four times, press Ctrl D four times and
type: all four change, and one Undo restores them.

- [x] T026 [US4] `crates/coris_project/src/edit/select.rs`: `line_ends`, `word_at`, `occurrences`, `next_occurrence`, with unit tests for US4.2–4.5: wrapping, all selected, whole word against any text, case, words beyond ASCII
- [x] T027 [US4] `data-model.md` `OpenDoc.occurrences` and the two occurrence commands in `crates/coris_ui/src/editor/edits.rs` (R6), the one found last active
- [x] T028 [US4] Handlers, keys and Keymap entries of the five items in `crates/coris_ui/src/edit_commands.rs` and `crates/coris_ui/src/keymap_view.rs`; Add Cursor Above and Below dispatch the component's own actions to the editor (R3)
- [x] T029 [US4] Window tests for US4.1–4.6 in `crates/coris_ui/src/edit_commands.rs`: also a shorter line, a selection moved between two presses starting a new search, Escape, one Undo for typing, a read-only file, and `ctrl-d` in the find bar and the composer doing nothing

## Phase 7: User Story 5 — Brackets and whitespace (P3)

**Goal**: Go to Bracket, Expand and Shrink Selection, Render Whitespace.

**Independent test**: Go to Bracket goes from a function's "{" to its "}"; Expand Selection grows from
the word to the block; Render Whitespace shows a dot for each space.

- [x] T030 [P] [US5] `editor.render_whitespace` in `crates/coris_settings/src/lib.rs`, default and layers as `data-model.md` `EditorSettings.render_whitespace`, with a test in `crates/coris_settings/src/layers.rs`
- [x] T031 [P] [US5] `strings_and_comments(path, text)` in `crates/coris_ui/src/syntax.rs` (R5), with unit tests: Rust strings and comments, a template's interpolation as code, no grammar gives none
- [x] T032 [P] [US5] `matching_bracket` and `expand` in `crates/coris_project/src/edit/select.rs`, with unit tests for US5.1 and 5.2: either side of a bracket, inside a pair, no pair, brackets in strings, each step up to the whole file
- [x] T033 [US5] `data-model.md` `OpenDoc.expansion` with Expand and Shrink in `crates/coris_ui/src/editor/edits.rs` (R6), and Go to Bracket through `nav_sync` and `record_place` in `crates/coris_ui/src/edit_commands.rs`
- [x] T034 [US5] Render Whitespace: applied to every buffer beside word wrap in `crates/coris_ui/src/editor.rs`, toggled in `crates/coris_ui/src/editing.rs`, checked in `menu_state` of `crates/coris_ui/src/menus.rs`
- [x] T035 [US5] Handlers, keys and Keymap entries of the four items in `crates/coris_ui/src/edit_commands.rs` and `crates/coris_ui/src/keymap_view.rs`
- [x] T036 [US5] Window tests for US5.1–5.3 in `crates/coris_ui/src/edit_commands.rs`: also Shrink after an edit or a cursor move doing nothing, several cursors, the setting read again after a restart, and the text unchanged with whitespace shown

## Phase 8: Polish

- [x] T037 Window test in `crates/coris_ui/src/menus.rs` that goes through the items owned by `068-editor-commands` (SC-002): each is available in some state, is a palette command and is in the Keymap catalogue
- [x] T038 [P] FR-018: `docs/ARCHITECTURE.md` (the `coris_project` and `coris_git` rows, the editor), `specs/008-command-palette/spec.md` (going to a line), `specs/018-editor/spec.md` and `specs/035-menu-bar/spec.md` with its `contracts/menus.md` (the items now built)
- [x] T039 Walk through "By hand" in `specs/068-editor-commands/quickstart.md`, and time every `edit` function and `changed_rows` on 10,000 lines with `--release` (SC-003, SC-004); write the numbers into `specs/068-editor-commands/research.md` — timings done; the walk by hand is still to do
  *Accepted as done by the user on 2026-12-25, without a recorded check*
- [x] T040 Quality gates of `CLAUDE.md` over the whole workspace (`Cargo.toml`): fmt, clippy, tests (SC-001)

## Dependencies

```text
T001 → Phase 2 → US1 ─┐
               → US2 ─┤
               → US3 ─┼→ Phase 8
               → US4 ─┤
               → US5 ─┘
```

- The stories depend only on Phase 2, with two exceptions: `editor/edits.rs` is created in T017, so
  US4 (T027) or US5 (T033) creates it when built before US2; `edit/select.rs` is created in T026, or in
  T032 when US5 comes first. T021 moves `Shell.last_edit` only once T012 exists.
- Within a story: core, then `Editors`, then handlers, then window tests.
- US1: T009 needs T004 and T006; T010 needs T004, T007 and T008; T012 needs T011; T013 needs T009, T010
  and T012.
- US2: T017 needs T002; T018 needs T015, T016 and T017.
- US3: T024 needs T020 to T023, which share files and go in order.
- US4: T026, T027, T028, T029 in order. US5: T033 needs T031 and T032; T034 needs T030.

## Parallel opportunities

- Phase 2: T002 and T003.
- US1: T006, T007 and T008 (three crates).
- US2: T015 and T016.
- US5: T030, T031 and T032.
- Polish: T038 beside T037.
- US3 and US4 have none inside. Two stories at once meet in `edit_commands.rs`, `keymap_view.rs` and
  `editor.rs`: use separate worktrees or go in order.

## Implementation strategy

1. **MVP**: Phases 1 to 3. US1 is what review needs, and changes no text.
2. Then US2, US3, US4 and US5 in order, stopping at each checkpoint to run the story's independent
   test. Each can be a commit or pull request of its own; T038 then updates the documents for what has
   shipped.
3. Scope tests to the crate while working; run the full gates at the end of each story.
