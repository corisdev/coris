---

description: "Task list for the workspace search (M2 part 2)"
---

# Tasks: Search in the workspace

**Input**: Design documents from `specs/010-search/`

**Prerequisites**: plan.md, spec.md, research.md (R1–R9), data-model.md, contracts/core-api.md, quickstart.md

**Tests**: Requested (constitution II, SC-003, SC-005). Core tests next to the code in `coris_project::search`; window tests in `crates/coris_ui/src/search.rs`.

**Organization**: One phase per user story, in the spec's order.

## Format: `[ID] [P?] [Story] Description`

## Starting state

Branch `feat/010-search` from `feat/018-editor`. The Search tab is a placeholder in `crates/coris_ui/src/right_sidebar.rs`.

---

## Phase 1: Setup

- [X] T001 Add `regex = "1"` to `[workspace.dependencies]` in `Cargo.toml` and to `crates/coris_project/Cargo.toml`

## Phase 2: Foundational (core search)

- [X] T002 Create `crates/coris_project/src/search.rs` and export it from `crates/coris_project/src/lib.rs`: `Query`, `Matcher`, `LineMatch`, `FileResult`, `SearchOptions`, `Outcome`, `LIMIT` per contracts/core-api.md and data-model.md (`Query.text`, `Query.match_case`, `Query.whole_word`, `Query.regex`, `LineMatch.line`, `LineMatch.column`, `LineMatch.text`, `LineMatch.ranges`)
- [X] T003 Implement `Query::matcher`, `Matcher::lines` and `Matcher::ranges` in `crates/coris_project/src/search.rs` (R1, R4); tests: literal with regex characters, case on and off, whole word, regex, invalid regex error, CRLF lines, several matches on a line, long-line cut keeps the first match visible with "…"
- [X] T004 Implement `search_folder` in `crates/coris_project/src/search.rs` (R2, R3, R5); tests: ignored files skipped and found with `hide_ignored` off, `.git` never searched, binary and over-5-MiB files skipped, nested `.gitignore` and `!` rules, symlink not followed, the limit truncates across two folders sharing a counter, a set cancel flag returns `cancelled`, an ignored release test for 100,000 files (SC-004)

**Checkpoint**: `cargo test -p coris_project` green.

## Phase 3: User Story 1 - Find text across folders (P1)

- [X] T005 [US1] Add `MATCH_HIGHLIGHT` and the search sizes (field padding, row insets 8/10/30, count chip 17) to `crates/coris_ui/src/theme.rs` (FR-012)
- [X] T006 [US1] Create `crates/coris_ui/src/search.rs`: `SearchPanel` with the field (`InputState`, id `search-field`), option chips (`search-case`, `search-word`, `search-regex`), the scope chip and its menu (`search-scope`, `search-scope-all`, `search-scope-<name>`), the summary (`search-summary`), and one `uniform_list` of rows (`search-folder-<name>`, `search-file-<name>-<rel>`, `search-match-<name>-<rel>-<n>`) with the design's sizes and colors
- [X] T007 [US1] Run the search in `crates/coris_ui/src/search.rs`: debounce 200 ms, Enter at once, background walk per folder of the scope with the folder's "Hide ignored files", streaming merge in path order, generation check, cancel on a new query; summary texts of US1 AS-3, AS-8, AS-9 and US3 AS-3
- [X] T008 [US1] Render `SearchPanel` in the Search tab of `crates/coris_ui/src/right_sidebar.rs`; the shell owns it, feeds it the workspace's folders and settings on start, folder changes and settings reloads, and focuses the field when the tab is selected (`crates/coris_ui/src/lib.rs`, `crates/coris_ui/src/workspace_actions.rs`)
- [X] T009 [US1] Window tests in `crates/coris_ui/src/search.rs`: typing finds matches grouped by folder and file, ignored files skipped with the summary note, each option re-runs, scope to one folder, collapsing a file, no results, invalid regex error

## Phase 4: User Story 2 - Go to a match (P1)

- [X] T010 [US2] Emit `SearchEvent::Open` on a match click and mark it selected in `crates/coris_ui/src/search.rs`; the shell opens the file, puts the cursor at line and column (clamped), in `crates/coris_ui/src/editing.rs`
- [X] T011 [US2] Match highlights in `crates/coris_ui/src/editor.rs`: per document a text decoration collection with `MATCH_HIGHLIGHT`, a line decoration provider for the current match row in `ELEVATED`, the current index from the opened position, and "Match K of N" on the right of the path bar (R7)
- [X] T012 [US2] Actions `NextMatch` (f4) and `PreviousMatch` (shift-f4) in `crates/coris_ui/src/editing.rs`, walking the panel's result list with wrap-around
- [X] T013 [US2] "Ln L, Col C" in `crates/coris_ui/src/status_bar.rs` from the active document's cursor (R9)
- [X] T014 [US2] Window tests: clicking a match opens the file at it with highlights and "Match K of N"; F4 and Shift F4 move and wrap; a file shortened after the search opens clamped; the status bar position

## Phase 5: User Story 3 - Quickly and safely (P2)

- [X] T015 [US3] Action `FindInWorkspace` (cmd-shift-f / ctrl-shift-f) in `crates/coris_ui/src/editing.rs`: select the Search tab, focus the field and select its text; window test
- [X] T016 [US3] Cancel the running search when the workspace changes or folders are removed, in `crates/coris_ui/src/search.rs`; window test that a new query replaces old results

## Phase 6: Polish

- [X] T017 [P] Test that a search over a repository with hooks runs nothing (FR-010) in `crates/coris_ui/src/search.rs`
- [X] T018 Update `docs/ARCHITECTURE.md` (M2: search done), the spec Status and Deviations
- [X] T019 Run the gates and the SC-004 release test; record the timing in research.md

## Phase 7: User Story 4 - View as Tree or List, Collapse All and Expand All (P3, added 2026-12-21)

- [X] T020 [P] [US4] Core: `result_tree(paths) -> Vec<TreeNode>` in `crates/coris_project/src/search.rs` (directory rows before files, sorted by name, single-directory chains compressed, depth per node) with unit tests
- [X] T021 [P] [US4] Vendor `expand-all.svg` from microsoft/vscode-codicons into `assets/icons/codicons/`, add `Codicon::ExpandAll` in `crates/coris_ui/src/icons/mod.rs`, note it in `assets/icons/README.md`
- [X] T022 [US4] In `crates/coris_ui/src/search.rs`: a `view` (List default, Tree) and folded directories; `rebuild` emits directory rows and depths in Tree; directory rows render and fold; file rows drop the directory text in Tree; match lines indent under their file
- [X] T023 [US4] In `crates/coris_ui/src/search.rs`: the title row's View as Tree / View as List button (no longer faded) and Collapse All / Expand All per FR-015; F4 follows the rows on screen and opens folded rows above the match
- [X] T024 [US4] Window tests in `crates/coris_ui/src/search.rs` per SC-003 (US4 part); then the gates

## Phase 8: User Story 5 - Find and replace inside one file (P2, added 2026-12-23)

- [X] T025 [US5] Core: line-by-line expressions, `Matcher::replacement` (groups, escapes) and Preserve Case in `crates/coris_project/src/search.rs` with unit tests
- [X] T026 [US5] `crates/coris_ui/src/find_bar.rs` in place of the component's panel, opened and closed from `crates/coris_ui/src/editor.rs`, with window tests; the `find` view of the screenshot example

## Phase 9: Preview tab for results (US2-8 to US2-10, added 2026-12-23)

- [X] T027 [US2] Results open in the focused group's preview tab (`crates/coris_ui/src/searching.rs`, `editor.rs`), kept open by a double click on it (`chat.rs`) or on the result and saved with the layout (`coris_workspace`), with window tests in `crates/coris_ui/src/search.rs`

## Dependencies

T001 → T002 → T003 → T004 → US1 → US2 → US3 → Polish. T005 can run beside T002–T004.

## Implementation strategy

US1 and US2 are the MVP. Commit per phase with scope `search`, suffix `(010)`.
