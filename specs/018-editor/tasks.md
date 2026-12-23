---

description: "Task list for the editor (M2 part 1)"
---

# Tasks: Editor

**Input**: Design documents from `specs/018-editor/`

**Prerequisites**: plan.md, spec.md, research.md (R1–R9), data-model.md, contracts/core-api.md, quickstart.md

**Tests**: Requested. Constitution II requires a test for every core behavior. Core tests are unit tests next to the code in `coris_project`, `coris_settings` and `coris_workspace`, on temporary directories; window tests sit in `crates/coris_ui/src/editor.rs`, next to the existing ones in `lib.rs`.

**Organization**: One phase per user story, in the spec's order. Signatures are in [contracts/core-api.md](./contracts/core-api.md), types in [data-model.md](./data-model.md), decisions in [research.md](./research.md).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1 to US6 from spec.md

## Starting state

Branch `feat/018-editor` from `feat/001-app-shell`. The Files tab selects on click and opens nothing. The File tab of the center column shows the sample view in `crates/coris_ui/src/chat.rs`.

---

## Phase 1: Setup

- [X] T001 Add the grammar features of plan.md (rust, toml, markdown, yaml, bash, python, javascript, typescript, html, css, go, c, cpp) to the `gpui-kit` entry in `Cargo.toml`; run `cargo check -p coris_ui` and note the added clean-build time in research.md R2

---

## Phase 2: Foundational (blocks every story)

- [X] T002 Create `crates/coris_project/src/doc.rs` and export it from `crates/coris_project/src/lib.rs`: the types `TextFormat` (data-model.md `TextFormat.bom`, `TextFormat.eol`, `TextFormat.final_newline`), `Eol`, `Loaded`, `DiskVersion`, `DiskState`, `SavedMark`, `OpenError`, `WriteError` per data-model.md and `MAX_FILE_BYTES` per contracts/core-api.md
- [X] T003 [P] Implement `read_text` in `crates/coris_project/src/doc.rs` per contracts/core-api.md (size check before reading, NUL in the first 8 KiB, UTF-8, BOM and CRLF stripped, data-model.md `TextFormat.bom`, `TextFormat.eol` (dominant ending, tie `Lf`) and `TextFormat.final_newline` recorded) with `OpenError` messages from data-model.md `OpenError`; tests: LF, CRLF, mixed, BOM, no final newline, empty, binary, 5 MiB + 1, invalid UTF-8, missing file
- [X] T004 [P] Implement `write_text`, `disk_version` and `check_disk` in `crates/coris_project/src/doc.rs` (restores data-model.md `TextFormat.bom`, `TextFormat.eol` on every line, `TextFormat.final_newline`; atomic temp file in the same directory, permissions kept, fsync, rename, symlink target replaced, no temp file left on error); tests: round trip equals the original bytes for LF, CRLF, BOM, no final newline; symlink kept; read-only directory fails cleanly; `check_disk` returns `Same`, `Changed`, `Missing`
- [X] T005 [P] Implement `SavedMark::new` and `is_modified` and `language_for` in `crates/coris_project/src/doc.rs`; tests: undo-to-saved is clean, same length different text is modified, an ignored release test that `is_modified` on 1 MiB takes under 5 ms (SC-002), extension table including `.rs`, `.toml`, `.md`, unknown → `text`
- [X] T006 [P] Add `EditorSettings` and `AutoSave` to `crates/coris_settings/src/lib.rs` per data-model.md `EditorSettings.auto_save` and `EditorSettings.confirm_close_unsaved` (keys `[editor] auto_save`, `confirm_close_unsaved`; not user-only); tests: defaults, each layer overrides, write one key to a scope
- [X] T007 [P] Add `OpenTab`, `Layout.open_tabs` and `Layout.active_tab` to `crates/coris_workspace/src/lib.rs` per data-model.md `OpenTab`; tests: round trip through `StateStore`, an old layout without the fields loads empty, unknown keys still kept
- [X] T008 Create `crates/coris_ui/src/editor.rs` with `Editors` (entity), `OpenDoc` and `DocId` per data-model.md `OpenDoc`, and `Editors::open(path, window, cx) -> Result<DocId, OpenError>` that calls `read_text`, builds an `EditorState` with `language_for`, line numbers on, soft wrap off; emits `EditorsEvent::{Changed, Notice}`
- [X] T009 Change `CenterTab::File` to `File(DocId)` in `crates/coris_ui/src/lib.rs`; remove the sample file view and `highlight()` from `crates/coris_ui/src/chat.rs`; render the active document through `Editors` there; update the `003` tests that click `center-tab-file` to open a temp file first (R8)

**Checkpoint**: core tests green; the app builds with no file open and shows Chat and Terminal.

---

## Phase 3: User Story 1 - Open, edit and save a file (P1)

**Goal**: Double-click opens a tab; typing marks it; Cmd/Ctrl S writes it.

**Independent Test**: spec US1.

- [X] T010 [US1] Give `FilesPanel` a focus handle and a key context with an `enter` binding, and add `FilesEvent::Open(PathBuf)` emitted by a double click and by Enter on the selected file row in `crates/coris_ui/src/files.rs`; shell forwards it to `Editors::open` and selects the new tab in `crates/coris_ui/src/lib.rs`; tabs are keyed by the canonicalized path, so a file reached through overlapping folders or a symlink opens one tab, labelled with the path it was opened by; opening an already open path selects its tab (FR-001); window tests: double click, Enter, same file twice, symlink
- [X] T011 [US1] Draw the file tab (name, dot when modified, close mark, `unique_names` for equal names, ids `center-tab-file-<n>` and `file-view`) and the 28 high path bar (folders `muted`, file `foreground-bright`, "›") in `crates/coris_ui/src/chat.rs` and `crates/coris_ui/src/editor.rs`, with values from `theme.rs` (FR-002, SC-006)
- [X] T012 [US1] Track modification: on `InputEvent::Change` compare with `SavedMark` and set the dot in `crates/coris_ui/src/editor.rs`; test with a window test that types, sees the dot, undoes, sees it gone (FR-004), then redoes, pastes and cuts through the key bindings (FR-003)
- [X] T013 [US1] Add the `Save` action with Cmd/Ctrl S in `crates/coris_ui/src/editor.rs`: `write_text` with the document's `TextFormat`, update `SavedMark` and `DiskVersion`, clear the dot (FR-005); on failure keep the buffer and emit `EditorsEvent::Notice` naming file and reason (FR-006); tests: saved bytes equal the buffer, failure on a read-only file keeps the dot
- [X] T014 [US1] Show `EditorsEvent::Notice` messages as a toast in `crates/coris_ui/src/lib.rs`

---

## Phase 4: User Story 2 - Several tabs and closing (P1)

**Goal**: Switch, close and quit safely.

- [X] T015 [US2] Keep cursor, selection, scroll and undo per document by keeping one `EditorState` entity per `OpenDoc` alive while open, in `crates/coris_ui/src/editor.rs`; window test switching tabs
- [X] T016 [P] [US2] Add `dialog::save_changes` in `crates/coris_ui/src/dialog.rs` per `Dialogs.dc.html` (warning icon, title "Save changes to <file>?", "Don't save" alone on the left, Cancel and Save primary on the right; Cancel takes focus like the existing dialogs)
- [X] T017 [US2] Close action (close mark, Cmd/Ctrl W) in `crates/coris_ui/src/editor.rs`: select the previous tab; when modified and `EditorSettings.confirm_close_unsaved` is on show `save_changes`, else drop edits (FR-007, FR-008); window tests for Save, Don't save, Cancel and the setting off
- [X] T018 [US2] Quit and remove-folder paths: `window.on_window_should_close` in `crates/coris_ui/src/lib.rs` runs the dialog once per modified document and stops on Cancel; `remove_folder` closes that folder's documents the same way; opening another folder or workspace into this window (`crates/coris_ui/src/workspace_actions.rs`, before the workspace is replaced) runs the same chain and Cancel keeps the current workspace (FR-009); window tests for quit, remove folder and replace
- [X] T019 [US2] Make the file tabs scroll horizontally and keep the active one in view in `crates/coris_ui/src/chat.rs`

**Checkpoint**: US1 and US2 form the MVP.

---

## Phase 5: User Story 3 - Auto save (P2)

- [X] T020 [US3] In `crates/coris_ui/src/editor.rs` read `EditorSettings.auto_save` from the resolved settings; `AfterDelay`: a 1 s timer restarted by each change; `OnFocusChange`: save the document when its buffer blurs (any focus move, including a tab switch), and all modified documents when the window deactivates; `Off`: nothing (FR-010)
- [X] T021 [US3] A failed auto save shows the message once and does not retry until the next edit (`save_failed` in data-model.md `OpenDoc`); tests with a fake clock for the delay, a tab switch for focus change, a read-only file for failure

---

## Phase 6: User Story 4 - Files that change on disk (P2)

- [X] T022 [US4] Watch the parent directory of each open document through the shell's `Watcher` (`watch_dir`/`unwatch_dir`, reference counted) and on `FsEvent::DirChanged` call `check_disk` for the documents in it, in `crates/coris_ui/src/lib.rs` and `crates/coris_ui/src/editor.rs` (FR-011, R5)
- [X] T023 [US4] `Changed` + clean: `read_text` and `set_value`, keep the cursor line number clamped to the new last line, no dot; `Changed` + modified: show the "Changed on disk" notice over the path bar, in the banner style of `001` (FR-017), with Reload (replace the buffer through `set_value` so undo restores the edits) and Keep mine (close the notice, store the new `DiskVersion`, keep the buffer modified); `Missing`: "Deleted on disk"; saving clears the notice and recreates a missing file (FR-011, FR-012)
- [X] T024 [US4] Ignore our own write (version equal after `write_text`); window tests: foreign change on a clean buffer, on a modified buffer, deletion, own save raises nothing

---

## Phase 7: User Story 5 - Files that are refused (P2)

- [X] T025 [US5] In `crates/coris_ui/src/lib.rs` map each `OpenError` to the message of data-model.md `OpenError` as a toast and add no tab (FR-013); window tests for binary, 5 MiB + 1, invalid UTF-8 and unreadable files

---

## Phase 8: User Story 6 - Open files come back (P3)

- [X] T026 [US6] Save `Layout.open_tabs` (root, relative path, cursor line) and `Layout.active_tab` from `Editors` in `crates/coris_ui/src/lib.rs` on every open, close, switch and on quit (data-model.md `OpenTab`)
- [X] T027 [US6] Restore them in `Shell::new`: open each file silently skipping failures, select the saved tab, set the cursor line (FR-014); window tests: two tabs return in order with the active one; a deleted file is skipped; unsaved edits are not restored

---

## Phase 9: Polish

- [X] T028 [P] Test that opening a file in a git repo with hooks runs nothing and spawns no child process (FR-015, SC-005) in `crates/coris_ui/src/editor.rs`
- [X] T029 [P] Performance checks: a 1 MiB `read_text` ignored test under 300 ms in release (SC-001) in `crates/coris_project/src/doc.rs`; note the typing check and a file with a 20,000-character line (edit and scroll stay smooth) in research.md R4 after trying them by hand (SC-002, edge case)
- [X] T030 [P] Confirm no file text reaches a log or message: grep `tracing`/`log` calls in `doc.rs` and `editor.rs` (FR-016)
- [X] T031 Update `docs/ARCHITECTURE.md` (M2 row: editor part done, search and LSP remaining), the spec Status to Implemented and the Deviations table
- [X] T032 Run the quickstart walk, then `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`

- [X] T033 [US7] Pin (FR-019): `OpenDoc.pinned` and `Editors::set_pinned` keep pinned tabs leftmost; the tab menu's Pin / Unpin item; Close Others, Close to the Right and Close All spare pinned tabs; a pinned tab draws its file icon only; `OpenTab.pinned` saves and restores it; window test `pinned_tabs_stay_left_survive_bulk_closes_and_come_back`

---

- [X] T034 Colours of VS Code (FR-027): `crates/coris_ui/src/one_dark_pro.json`, the queries of `crates/coris_ui/src/syntax.rs` and the bracket and usage colours of `crates/coris_ui/src/syntax_tokens.rs`, with unit tests

## Dependencies

- Phase 1 → Phase 2. T003–T007 are parallel after T002; T008 needs T002 and T003; T009 needs T008.
- US1 (T010–T014) needs Phase 2. US2 needs US1. US3 needs T013. US4 needs T013 and the watcher. US5 needs T008. US6 needs T010.
- US3, US4, US5 can run in any order after US1.

## Parallel example

After T002: T003, T004, T005, T006 and T007 touch different files and run together. T016 (dialog) runs beside T015.

## Implementation strategy

MVP is US1 + US2 (open, edit, save, close safely). Then US4 (agents write files) before US3; US5 and US6 last. Commit per phase with Conventional Commits, scope `editor`, suffix `(018)`.
