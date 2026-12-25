# Tasks: Replace in Files (072)

**Input**: [spec.md](./spec.md), [plan.md](./plan.md), [research.md](./research.md) (R0–R11),
[data-model.md](./data-model.md), [contracts/core-api.md](./contracts/core-api.md),
[contracts/commands.md](./contracts/commands.md), [quickstart.md](./quickstart.md)

**Tests**: required by FR-016, FR-018 and the constitution. A core task includes its unit tests; each
story ends with its window tests.

**Format**: `[ID] [P?] [Story?] Description`. **[P]**: other files than the tasks beside it, and
nothing unfinished needed.

## Phase 1: Setup

- [X] T001 Work on branch `feat/072-replace-in-files` (CONTRIBUTING.md), and check that `cargo test -p coris_project -p coris_workspace -p coris_ui` passes before any change in `crates/`

## Phase 2: Foundational (blocks every story)

- [X] T002 In `crates/coris_project/src/search.rs`, fill `data-model.md` `LineMatch.mark` and `LineMatch.count` in `Matcher::lines`, and let the limit in `search_folder` cut `count` as well as `ranges` (R1); drop a byte order mark in `search_file` before matching. Unit tests: matches past the cut of a long line are counted; the limit inside a line; the sum of `count` never over the limit; `^word` on line 1 of a file with a byte order mark
- [X] T003 Create `crates/coris_project/src/results.rs`, exported from `crates/coris_project/src/lib.rs`: move the list out of `crates/coris_ui/src/search.rs` into `ResultList` without new behaviour (R10, `contracts/core-api.md`): `add`, rows, List and Tree, folding, Collapse All, F4's order, counts by `data-model.md` `LineMatch.count` (needs T002). Unit tests for each of these
- [X] T004 In `crates/coris_ui/src/search.rs`, draw from `ResultList` and remove what moved; show the real total beside "+" of a cut list instead of `LIMIT`. The window tests of `010` and `055` there pass unchanged, but for reading the list
- [X] T005 [P] In `crates/coris_project/src/doc.rs`, split `write_text` into making the bytes and `write_raw(path, data, sync)` (`contracts/core-api.md`, R3); `write_text` still syncs and its tests pass unchanged. Unit test: `write_raw` without sync keeps permissions, refuses a read-only file and leaves no temporary file
- [X] T006 Create `crates/coris_project/src/replace.rs`, exported from `crates/coris_project/src/lib.rs`, with `Replacement`, `Listed`, `Piece`, `LineOutcome`, `Applied` and `apply` (R2, needs T002). Unit tests for SC-002: LF, CRLF, mixed endings, a byte order mark, no final newline, text beyond ASCII; and: a changed, moved or missing line (SC-003), only the first `count` matches, several matches on a line once each, new text that matches again, `Same`, a line break in the new text with its `added` lines and the file's ending
- [X] T007 In `crates/coris_project/src/replace.rs`, `replace_file` with `FileDone` and `FileError` and the refusals of R3 (needs T005, T006). Unit tests: each reason of `data-model.md` `FileError.reason`; a directory of the path swapped for a symbolic link after the search; `sync` on and off; nothing written when nothing changed; permissions kept

**Checkpoint**: the core replaces in a file and holds the list, tested without a window; Search looks and
acts as before.

## Phase 3: User Story 1 — Replace everywhere (P1) 🎯 MVP

**Goal**: search, type the new text, press Replace All, confirm.

**Independent test**: "colour" 12 times in 5 files becomes "color" on disk; the list is empty and the
message says "Replaced 12 matches in 5 files".

- [X] T008 [P] [US1] In `crates/coris_project/src/search.rs`, `Matcher::preview` and `data-model.md` `LineMatch.long`, with `expand` taking its groups from either source (R7). Unit tests: a short line, a cut line with groups and `^`, a match over 1 KiB
- [X] T009 [P] [US1] Move `moved` from `crates/coris_ui/src/find_bar.rs` to `crates/coris_project/src/replace.rs` with a unit test, and use it in the find bar
- [X] T010 [US1] In `crates/coris_ui/src/search.rs`, turn the inert Replace field into an input that never starts a search and does nothing on Enter (FR-002), kept for the session (FR-004); draw the preview on match rows: old text struck through on `REMOVED_BACKGROUND`, new text on `ADDED_BACKGROUND`, "↵" for a line break, the indent dropped only up to the first match, the row's name for screen readers (`contracts/commands.md`). Nothing changes with the field empty or hidden (needs T008)
- [X] T011 [US1] In `crates/coris_ui/src/searching.rs`, take the seed out of `find_in_workspace` into one function, and add the handler of `menu::ReplaceInFiles`, which shows the Replace field and focuses the search field; its keys as in `contracts/commands.md`; register it in `crates/coris_ui/src/lib.rs` beside Find in Files; `ctrl-shift-h` in `KEYS_FOR_PROGRAMS` of `crates/coris_ui/src/terminals.rs`; its entry in `CATALOGUE` of `crates/coris_ui/src/keymap_view.rs`; the owner `072-replace-in-files` in `crates/coris_workspace/src/menu.rs`
- [X] T012 [US1] In `crates/coris_ui/src/editor.rs`, replace in an open file (R4): `Editors::replace_in_file` takes root, path, lines and `Replacement`; unchanged tab: `check`, `replace_file` with `sync`, the disk version and saved mark on every tab of the file, then the text through `apply_edit` with `replace::moved` for cursors, and the scroll kept; tab with unsaved edits: `apply` on its text only; composing: refused. It returns what the runner reports, and emits `Saved` for a written file. Tests: one Undo step, cursor and scroll, mixed line endings, two tabs of one file, unsaved text left unsaved with auto save off and saved by auto save on, the watcher raising no notice
- [X] T013 [US1] Create `crates/coris_ui/src/replacing.rs` (module in `crates/coris_ui/src/lib.rs`): the request of `data-model.md`, run by `Shell` with open files first and the rest in the background, batches every 50 ms, a cancel flag also set when the shell is dropped, and the report (R5). One at a time. A tab opened meanwhile takes its file off the queue, under the lock of R5 (FR-008). The runner takes the work per file as a function, as Undo uses it too (needs T007, T012)
- [X] T014 [US1] `ResultList::listed` and `ResultList::settle` in `crates/coris_project/src/results.rs` (R5): replaced rows leave, rows left in a file move down by the lines added above, skipped, same and failed rows stay. Unit tests for each. In `crates/coris_ui/src/search.rs`, `SearchEvent::Replace` with the lines of all rows, results taken back by generation, and a new search after a cut list
- [X] T015 [US1] Replace All in `crates/coris_ui/src/search.rs`: the button and `search::ReplaceAll` with its key in the `SearchPanel` context, enabled as in `contracts/commands.md`; the dialogs through `crates/coris_ui/src/dialog.rs` (`confirm` for Replace, `destructive` for Delete); its `CATALOGUE` entry
- [X] T016 [US1] In `crates/coris_ui/src/replacing.rs`, the message of FR-011 with the texts of `contracts/commands.md`; in `crates/coris_ui/src/search.rs`, "Replacing… n of m files" with Cancel in the summary line after one second (FR-010), and the link to the dialog of all failures, a new function in `crates/coris_ui/src/dialog.rs` (R11). The message has the key `files-change`. Unit tests for the texts: one and many, deleted, stopped, each part of the second line, more than three names. Window test: the link lists every failure and outlives a new search
- [X] T017 [US1] Window tests in `crates/coris_ui/src/replacing.rs` for US1.1–1.8 and the edge cases: the menu item enabled and the field seeded; the preview; Cancel in the dialog; files closed, open and unsaved; a file changed after the search, removed, read-only and not UTF-8; a file in two groups; Cancel part way; a new search while it runs; a file opened part way and edited, which stays unsaved with the disk untouched (FR-008); the window closed part way, with no file half written; a file with unsaved edits in another window, which then shows "Changed on disk"; a repository with hooks, where nothing ran and nothing is staged (FR-012); the agent's line that was replaced is no longer marked

**Checkpoint**: US1 works. It does not ship before US2 and US3 (spec, Assumptions).

## Phase 4: User Story 2 — Choose what to replace (P1)

**Goal**: Replace and Dismiss on every row, by mouse and by key.

**Independent test**: with 12 matches, dismiss a file of 3 and one match; the dialog says 8, and the
dismissed ones are unchanged on disk.

- [X] T018 [US2] In `crates/coris_project/src/results.rs`, `data-model.md` `ResultList.selected` over any row, with `select`, `select_beside` and fold by key; unit tests in List and Tree, and while files are added. In `crates/coris_ui/src/search.rs`, a focus handle and the `SearchList` context for the list; ↑ ↓ ← → and Enter as in the References list; F4 still steps through matches (R9)
- [X] T019 [US2] `ResultList::dismiss` in `crates/coris_project/src/results.rs`: what is under the row leaves the list and the counts, and the row that takes its place is selected; unit tests for each kind of row, the last row, and `listed` afterwards. In `crates/coris_ui/src/search.rs`, the Dismiss button on every row and `search::DismissSelected` with its keys in `SearchList`; its `CATALOGUE` entry
- [X] T020 [US2] In `crates/coris_ui/src/search.rs`, Replace on a match (no dialog, then the next match selected and opened) and on a file (no dialog), Replace All on a directory and a folder (dialog); buttons on hover and on the selected row, ids as in `contracts/commands.md`; `search::ReplaceSelected` with both forms of its key and its `CATALOGUE` entry; remove `NOT_YET` where nothing uses it any more
- [X] T021 [US2] Window tests in `crates/coris_ui/src/search.rs` for US2.1–2.6: buttons with the Replace field shown and hidden; Replace and Dismiss on each kind of row, in List and in Tree; Dismiss then Replace All with the count in the dialog; keys in the list; ⌘ ⌫ in a field deletes text only; no message after one line, and a message when it was skipped

**Checkpoint**: US1 and US2 work.

## Phase 5: User Story 3 — Take it back (P1)

**Goal**: one Undo for the whole replacement, and each file in its Timeline.

**Independent test**: replace 12 matches in 5 files and press Undo: the files hold the same bytes as
before.

- [X] T022 [P] [US3] In `crates/coris_project/src/replace.rs` (after T009, which edits it too), `UndoText` with `data-model.md` `UndoText.pieces` and `UndoText.left`, and `undo_file` (R6). Unit tests: the same bytes back for every case of T006; a file changed since is left alone; a removed file
- [X] T023 [P] [US3] `LocalHistory::record_all` in `crates/coris_workspace/src/local_history.rs`, sharing the rules of `record` (R8). Unit tests: size limit, the same text again, saves per file, pruned once
- [X] T024 [US3] In `crates/coris_ui/src/replacing.rs`, keep `Shell.replacing.last` (`data-model.md`, Undo record) when a replacement changed something; drop it when the workspace changes, beside `nav.clear()` in `crates/coris_ui/src/workspace_actions.rs`; run Undo by the table of R6 through the runner of T013, with progress and Cancel, and tabs through `crates/coris_ui/src/editor.rs`; files not reached stay in the record; then its message and a new search
- [X] T025 [US3] Undo in the message of `crates/coris_ui/src/replacing.rs`, and `search::UndoFilesChange` in `COMMANDS` of `crates/coris_ui/src/palette.rs` and `CATALOGUE` of `crates/coris_ui/src/keymap_view.rs`, with the reason it is not available
- [X] T026 [US3] In `crates/coris_ui/src/timelining.rs`, record the files that a replacement or its Undo wrote, 64 at a time in the background, and refresh the Timeline when it follows one of them (FR-015)
- [X] T027 [US3] Window tests in `crates/coris_ui/src/replacing.rs` for US3.1–3.4: Undo from the message and the palette; each row of R6's table; a second replacement; one that changed nothing keeps the record; Undo after Cancel; Undo cancelled, then run again; the message of a first replacement replaced by the second's; a file opened while Undo runs; another workspace; the Timeline's entry

**Checkpoint**: US1, US2 and US3 can ship.

## Phase 6: User Story 4 — Patterns and case (P2)

**Goal**: groups, escapes and Preserve Case, as the preview shows them.

**Independent test**: `get(\w+)\(\)` by `$1()` turns `getName()` into `Name()`; "user" by "client" with
Preserve Case turns "User" into "Client" and "USER" into "CLIENT".

- [X] T028 [US4] In `crates/coris_ui/src/search.rs`, make the Preserve Case toggle work, kept for the session, changing the preview without a search
- [X] T029 [US4] In `crates/coris_project/src/replace.rs`, a test over every option of User Story 4, on short and on cut lines, that `Matcher::preview` gives what `apply` writes (SC-005); add to the tests of `Matcher::replacement` in `crates/coris_project/src/search.rs` the cases of US4.1–4.4 it lacks
- [X] T030 [US4] Window tests in `crates/coris_ui/src/search.rs` for US4.1, US4.4 and US4.5: a pattern with groups and Preserve Case, the row's text equal to the line on disk after Replace

**Checkpoint**: all stories work.

## Phase 7: Polish and close

- [X] T031 [P] Update `docs/ARCHITECTURE.md`: `replace` in the `coris_project` row, `results` in the same row, the search with its replacement and Undo, `record_all` in local history
- [X] T032 [P] Update the specs that name these parts as not built (FR-019): `specs/010-search/spec.md` (FR-013 and its deviations), `specs/055-find-in-folder/spec.md` (Left out), `specs/035-menu-bar/spec.md` and `specs/035-menu-bar/contracts/menus.md`
- [X] T033 An ignored timing test in `crates/coris_project/src/replace.rs` for SC-004 (10,000 matches in 1,000 files, `--release`), the time of `record_all` for the same files, and the longest turn of the UI thread while a window replaces in them, which must stay under 16 ms (SC-004); write all three into `specs/072-replace-in-files/research.md`
- [X] T034 Add a view with the Replace field filled to `crates/coris_ui/examples/shot.rs` and `crates/coris_ui/src/visual.rs`; compare with `../shoal-design/coris/screens/Search.dc.html` and list any new difference in `specs/072-replace-in-files/spec.md` (Deviations)
- [X] T035 Walk through "By hand" in `specs/072-replace-in-files/quickstart.md` on macOS and on Linux, the digit keys and typing during a large replacement too; write down there what was not checked
  *Accepted as done by the user on 2026-12-25, without a recorded check*
- [X] T036 Read the change for `log`, `tracing` and `println!` calls that could hold contents, the search or the replacement (FR-017). Run the gates: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`; set the status in `specs/072-replace-in-files/spec.md`

## Dependencies

```text
T001 ─► T002 ─► T003 ─► T004
          └─► T006 ─► T007 ◄─ T005
                       └─► US1 (T008, T009 ─► T010 ─► T011 ─► T012 ─► T013 ─► T014 ─► T015 ─► T016 ─► T017)
                             ├─► US2 (T018 ─► T019 ─► T020 ─► T021)
                             ├─► US3 (T022, T023 ─► T024 ─► T025 ─► T026 ─► T027)
                             └─► US4 (T028 ─► T029 ─► T030)
                                   all ─► Close (T031, T032 ─► T033 ─► T034 ─► T035 ─► T036)
```

- US2, US3 and US4 need US1 but not each other. US2 and US4 both edit `search.rs`, so one person does
  them one after the other.
- T023 needs only Phase 2; T022 also needs T009. Both can start before US1 is done.

## Parallel examples

- **Foundational**: T005 (`doc.rs`) beside T002 (`search.rs`).
- **US1**: T008 (`search.rs` in the core) and T009 (`find_bar.rs`, `replace.rs`).
- **US3**: T022 (`coris_project`) and T023 (`coris_workspace`).
- **Close**: T031 and T032.
- **US2, US4**: none; their tasks build on each other or share a file.

## Implementation strategy

1. **MVP to try out**: Phase 2 and US1.
2. **First release**: US1, US2 and US3 together: replacing everywhere without a choice or an Undo is
   not safe to ship.
3. **Then** US4. Until T028, Preserve Case stays faded; patterns with groups already work.

Run `cargo test` and `clippy` for the crate touched after each task, and the full gates at each
checkpoint that ships.
