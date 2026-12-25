# Tasks: Merge editor

**Input**: `specs/032-merge-editor/` (plan.md, research.md R1–R12, data-model.md, contracts/ui.md)

**Tests**: required by the constitution (II) and SC-002, SC-003.

## Phase 1: Foundational (core, blocks every story)

- [x] T001 [P] In `crates/coris_git/src/merge.rs` add `chunks(base, current, incoming)` (data-model.md `Chunk`; R1): two `git2::Patch::from_buffers` line diffs walked together, overlapping or touching changes merged into one conflict, alike changes clean, zealous trimming of common lines at a conflict's ends; unit tests (one-sided, alike, conflict, add/add, adjacent, trimming)
- [x] T002 In `crates/coris_git/src/merge.rs` add `Decision`, `Conflict` and `MergeDoc` (data-model.md): `open` from a `MergeFile` (R5), accept, remove, ignore, reset, reset all, accept all, `edit`, `set_text`, undo/redo with typed edits joined (R4), `remaining`, `file_text` (markers, Current's line endings) and `complete_text` (R7); unit tests for each transition of US1 scenarios 6–10, Accept Combination only when adds only, edits inside and outside conflicts, undo across decisions and typing, markers, CRLF, reopening a saved file
- [x] T003 In `crates/coris_git/src/lib.rs` and `repo.rs` add `MergeFile`, `MergeOperation` (with `describe`), `ConflictKind`, `GitError::Unmergeable` and `Repository::merge_file` (R2), plus a fake in tests where `Repository` is faked; temporary-repository tests: a real `git merge` conflict gives the stages, names "Merging main into agent/refund", and Coris's conflicts match git's marker blocks (`MergeDoc::open` on git's working file leaves every conflict unhandled and the tab unchanged); delete/modify and binary refused; stash apply and rebase names

## Phase 2: User Story 1 - Resolve in three panes (P1)

- [x] T004 [US1] Add `crates/coris_ui/src/merge_view.rs` with `Merges` and `MergeTab` (data-model.md UI; R8): read on the background executor, one tab per file, `CenterTab::Merge(MergeId)` in `lib.rs`, the tab in the tab bar (`editor.rs` ids, merge icon, danger name, bold `!`, dot) and its body in `groups_view.rs`
- [x] T005 [US1] Open from the git panel's `OpenMerge` (Resolve) and a click on a Merge Changes row (`git_panel.rs`), selecting an open tab (R9); a refused file shows a notice with its kind
- [x] T006 [US1] The panes (R6): path bar, pane headers (names, short ids, remaining count, Reset to base), Incoming and Current read-only editors over the editable Result, conflict boxes and tints, overview ticks, action rows and label rows on spacers with buttons over them, alignment spacers, scroll sync; theme tokens in `theme.rs` (FR-013)
- [x] T007 [US1] Actions: accept, remove, combination, ignore, reset, reset all; typed edits forwarded to `MergeDoc::edit`; Undo and Redo captured from the Result (R4); the unsaved dot
- [x] T008 [US1] Complete Merge (R7): primary when all handled, else the dialog of US1.15 (`dialog.rs`); writes, stages through `Repository::stage` in the background, closes the tab and refreshes the git panel; a failure opens the error dialog and keeps the tab
- [x] T009 [US1] Status bar: conflict count and "Merging … · file" (US1.16)
- [x] T010 [US1] Window tests in `merge_view.rs` (SC-003): open from Resolve and from a row click; accept, remove, ignore, reset; the remaining count; Complete Merge both ways; the file staged in a temporary repository

## Phase 3: User Story 2 - Close or save without completing (P1)

- [x] T011 [US2] Cmd/Ctrl S writes `file_text()` without staging; closing a changed tab asks with the merge save dialog (US2.1–2.4) through `editing.rs`; Close All and Close Saved include merge tabs; the stale state (Edge Cases) from the git panel's refresh
- [x] T012 [US2] Window tests: each dialog answer; Save with Conflicts writes markers and leaves the file in Merge Changes; reopening shows earlier decisions as Manually Edited without the dot

## Phase 4: User Story 3 - Move around a long file (P2)

- [x] T013 [US3] Toolbar (US3.1) with Previous/Next conflict (focus, wrap, scroll every pane), Open file, Collapse Unchanged Regions with "N hidden lines" folds in every pane, drag handles between panes with double-click to reset
- [x] T014 [US3] Window tests: next wraps and focuses; collapse folds and a click unfolds; Open file opens a file tab

## Phase 5: User Story 4 - Accept a whole side, compare with base (P2)

- [x] T015 [US4] Accept all from a side; Compare with base opens a diff tab of base against that side (a blob diff key in `diff_view.rs` and `coris_git`); Show Non-Conflicting Changes tints clean changes
- [x] T016 [US4] Tests: accept all keeps the other side's lone decisions; the compare tab opens

## Phase 6: User Story 5 - Resolve with the session's agent (P3)

- [x] T017 [US5] In `coris_git::merge` add `agent_prompt` and `apply_agent_reply` (R10) with unit tests (all answered, some missing, unreadable)
- [x] T018 [US5] In `agent_sessions/side_chat.rs` add `resolve_with_agent`: pick the file's session, fork read only, send, collect the reply at the end of the turn, close and delete the fork; the toolbar button with spinner and disabled tooltips (US5.3); window test with the fake agent: the proposal fills the Result, nothing written, the session's transcript unchanged

## Phase 7: User Story 6 - Layouts, revisions, annotations (P3)

- [x] T019 [US6] More actions menu: Mixed/Column layout, Base top/center, Show Non-Conflicting Changes, Split Editor Right, Close All, Close Saved
- [x] T020 [US6] Show the commit of this line, previous/next revision, File annotations menu with Toggle File Blame on Incoming and Current and the other three disabled "Not available yet"
- [x] T021 [US6] Window tests: column layout and base pane order; blame toggle

## Phase 8: Polish

- [x] T022 [P] `docs/ARCHITECTURE.md`: the merge module and tab
- [x] T023 [P] `specs/032-merge-editor/spec.md` Status and deviations met while building
- [x] T024 Run `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`
- [x] T025 Walk `specs/032-merge-editor/quickstart.md` in the app and compare with `MergeEditor.dc.html`
  *Accepted as done by the user on 2026-12-25, without a recorded check*

## Dependencies

Phase 1 → US1 → US2 → US3, US4 → US5, US6. T001 and T003 are independent.
