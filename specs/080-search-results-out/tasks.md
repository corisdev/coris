# Tasks: Search results to the agent, and in a tab (080)

**Input**: [spec.md](./spec.md), [plan.md](./plan.md), [research.md](./research.md) (R1–R9),
[data-model.md](./data-model.md), [contracts/core-api.md](./contracts/core-api.md),
[contracts/ui.md](./contracts/ui.md), [quickstart.md](./quickstart.md)

**Tests**: required by FR-011, FR-013 and the constitution. A core task includes its unit tests; each
story ends with its window tests.

**Format**: `[ID] [P?] [Story?] Description`. **[P]**: other files than the tasks beside it, and nothing
unfinished needed.

## Phase 1: Setup

- [X] T001 Create branch `feat/080-search-results-out` from `main` and check that `cargo test -p coris_project -p coris_lsp -p coris_workspace -p coris_ui` passes before any change in `crates/`

## Phase 2: Foundational

**Purpose**: one way to search and one copy of a list. Every story needs both.

- [X] T002 In `crates/coris_project/src/search.rs`, add `Folder`, `Request` and `Plan` as in `contracts/core-api.md`, with what `SearchPanel::run` works out today: matcher, folder names for patterns, filter per folder, open files, `data-model.md` `Request.use_ignore`, one limit over all folders (R5). Unit tests: empty query, wrong expression, wrong pattern, two folders under one limit, open files only, ignore files on and off, cancelling
- [X] T003 In `crates/coris_ui/src/search.rs`, make `SearchPanel::run` use `Request::plan`, and move starting a plan in the background with its 50 ms batches into one function another view can call; keep the `Request` that gave the list, for later. No change in behaviour: the window tests of `010`, `055` and `072` pass unchanged (needs T002)
- [X] T004 Create `crates/coris_project/src/listing.rs`, declared in `crates/coris_project/src/lib.rs`, with `Listing`, `Subject`, `count` and `add`, following the rules under `data-model.md` `Listing.files` and `Listing.first`. In `crates/coris_project/src/search.rs`, a constructor of `LineMatch` from a whole line and its marks, cut as the search cuts. Unit tests: counts with several matches on a line, order after `add` in batches, a long line of a reference (needs T002)
- [X] T005 `ResultList::listing` in `crates/coris_project/src/results.rs` (R1). Unit tests: the whole list, a folder, a directory of the tree, a file, a match; tree and list order with folded rows (FR-004); after Dismiss (needs T004)

**Checkpoint**: Search works as before; its list can be copied.

## Phase 3: User Story 1 — Send the results to the agent (P1) 🎯 MVP

**Goal**: "Send to agent" puts the whole list in the message box and sends nothing.

**Independent test**: with a session in the Chat tab and 11 results in 4 files, press the link: the box holds the search, 4 files and 11 lines after what was typed, has the focus, and nothing is sent.

- [X] T006 [US1] In `crates/coris_project/src/listing.rs`, `heading` and `scope`: options, folders and patterns in the order of `contracts/ui.md`, long values cut, one result or file in the singular, a list cut at its limit, a symbol (R2). Unit tests for each
- [X] T007 [US1] In `crates/coris_project/src/listing.rs`, `quoted`, `message` for a `data-model.md` `Reader` (paths by `Reader.folders`, the worktree line by `Reader.elsewhere`) and `text`, with the five guarantees of `contracts/core-api.md` (R2, R3). Unit tests: lists under, at and over 16 KB whose sent and left-out matches add up (SC-003), a file cut in the middle, a 20 KB query, characters of several bytes, backticks, fences, `@name` and `/command` in lines and file names, files in and outside the reader's folder, several folders in `text`, the line break at the end (needs T006)
- [X] T008 [P] [US1] `ReferenceList::listing` in `crates/coris_project/src/references.rs`: order of the list, two places on one line as one line (R1). Unit tests, one with a file outside every folder (needs T004)
- [X] T009 [P] [US1] `CallTree::direct` in `crates/coris_lsp/src/calls.rs`. Unit tests: before the answer, folded, with a deeper level open, more than the limit
- [X] T010 [P] [US1] In `crates/coris_ui/src/tasking.rs`, let `add_to_composer` insert at the end of the box instead of calling `set_value`, with the same blank line, through a function that takes any input so that the New session box can use it (R4). Window test there: a mention in the draft is still a mention, and the caret is at the end; the tests of `033` and `077` pass unchanged
- [X] T011 [US1] Create `crates/coris_ui/src/sending_results.rs`, declared in `crates/coris_ui/src/lib.rs`: the shell puts a `Listing` into the box of the session in the Chat tab, else of New session, on the results' folder when all are in one. It fills `Reader` from the session's folder and worktree and the branches the git panel knows; no worktree line for results of the worktree itself (R4) (needs T007, T010)
- [X] T012 [US1] In `crates/coris_ui/src/search.rs`, make "Send to agent" work through a new `SearchEvent`, handled in `crates/coris_ui/src/lib.rs`; while the search runs it is faded with its reason and the summary ends in "…". "Open in editor" stays faded until T027 (needs T003, T005, T011)
- [X] T013 [US1] In `crates/coris_ui/src/references.rs`, make "Send to agent" work for places, and add it beside the summary of a tree of calls, whose first level becomes places through `lsp_places` (R1) (needs T008, T009, T011)
- [X] T014 [US1] The command "Send Search Results to Agent": action in `crates/coris_ui/src/searching.rs`, handler in `crates/coris_ui/src/lib.rs`, entries in `crates/coris_ui/src/palette.rs` and `crates/coris_ui/src/keymap_view.rs`, on when `contracts/ui.md` says (needs T012)
- [X] T015 [US1] Window tests in `crates/coris_ui/src/sending_results.rs` for US1.1–1.6 and the edge cases: after typed text, focus, no entry and no attachment (SC-004), options in the first line, no session, over 16 KB, a session in its own worktree, two folders, references and callers, a running search, no results, the command on and off, a session in a turn (needs T012–T014)

**Checkpoint**: a search becomes a task in one click.

## Phase 4: User Story 2 — Send only some of them (P1)

**Goal**: each row has a menu that opens, sends or copies what is under it.

**Independent test**: right-click a file with 6 matches and pick "Send to Agent": the box holds that file and its 6 lines only.

- [X] T016 [US2] In `crates/coris_ui/src/search.rs`, the row menu of `contracts/ui.md` by right click and Shift F10, as `crates/coris_ui/src/tests_panel.rs` does it (R9): it selects the row, gives the focus back to the list, disables Send to Agent and Copy while the search runs; Open on a file goes to its first match; Dismiss does what its button does (needs T012)
- [X] T017 [US2] Sending from the menu: a folder, directory or file as a `Listing` through `crates/coris_ui/src/sending_results.rs`; a match through `mention_in_chat` in `crates/coris_ui/src/problems.rs` with its line as a code span (R3, R4). Copy: `Listing::text`, or path, number and line for a match (needs T016)
- [X] T018 [US2] Window tests in `crates/coris_ui/src/search.rs` for US2.1–2.4 and FR-010: the items of every kind of row, in list and tree, by pointer and by keys; one file sent; a match as a mention with a line ending in `@name` that opens no menu; dismissed rows not sent; a match then the list, the mention kept; the clipboard; a match with no session (needs T017)

**Checkpoint**: User Stories 1 and 2 are complete and ship together.

## Phase 5: User Story 3 — Keep results in a tab (P2)

**Goal**: results stay in a tab of their own, with their own search.

**Independent test**: open results in a tab, run another search in the view: the tab still shows the first; Enter on a line opens the file there.

- [X] T019 [P] [US3] In `crates/coris_project/src/listing.rs`, `around` and `rows` with `Around` and `SheetRow` (R7). Unit tests: matches that touch, overlap and lie apart, start and end of a file, a line that changed, a file gone, too large or binary, without context
- [X] T020 [P] [US3] `Place::Results` in `crates/coris_workspace/src/nav.rs` with a unit test (R8)
- [X] T021 [US3] Create `crates/coris_ui/src/results_tab.rs` with `ResultsTab` as in `data-model.md` and `CenterTab::Results`: title, close, middle click, tab menu, groups and scrolling to it, in `crates/coris_ui/src/{lib,chat,groups_view,tab_menu,editor,diff_view}.rs`. Closed with the workspace, never saved (needs T003)
- [X] T022 [US3] In `crates/coris_ui/src/results_tab.rs`, draw the rows with the virtual list at the heights of R6, marks, brighter numbers of matches and selectable text. First try 50,000 rows; if it stutters, use `uniform_list` and note it in `research.md` R6 (needs T019, T021)
- [X] T023 [US3] In `crates/coris_ui/src/results_tab.rs`, the fields, options, counts and errors at the top; searching through the function of T003 with `data-model.md` `ResultsTab.running` and `ResultsTab.cancel`, stopped when the tab closes; Refresh; Send to agent and Copy All without context lines (US3.4, US3.6, FR-008) (needs T022)
- [X] T024 [US3] In `crates/coris_ui/src/results_tab.rs`, Context Lines: read in the background, `data-model.md` `ResultsTab.context`, again after Refresh, dropped when the list changed meanwhile (R7) (needs T023)
- [X] T025 [US3] Going to a line and back: Enter, double click and the moving keys of `contracts/ui.md` in `crates/coris_ui/src/results_tab.rs`, through `open_match` in `crates/coris_ui/src/searching.rs`; `Place::Results` in `record_place`, `place_is_live` and `show_place` of `crates/coris_ui/src/palette.rs`, with row and scroll kept (R8) (needs T020, T022)
- [X] T026 [US3] In `crates/coris_ui/src/results_tab.rs`, the find row over the tab's rows, and Copy of the selected text or line (R6, FR-007) (needs T022)
- [X] T027 [US3] "Open in editor" and "Open New Search Editor" in `crates/coris_ui/src/search.rs`, the latter seeded by the function `show_search` in `crates/coris_ui/src/searching.rs` uses (`055` US3); their two commands in `crates/coris_ui/src/{searching,lib,palette,keymap_view}.rs` (needs T023)
- [X] T028 [US3] "Open in editor" in `crates/coris_ui/src/references.rs`: a tab with the heading in place of the fields. Refresh asks again from `data-model.md` `ResultsTab.asked` with a task of the tab, apart from the References tab's question, in `crates/coris_ui/src/lsp.rs` (R6). Remove `inert_link` if nothing uses it (needs T008, T023)
- [X] T029 [US3] Window tests in `crates/coris_ui/src/results_tab.rs` for US3.1–3.7 and the edge cases: two tabs with their own searches, a tab kept through a search of the view, Enter then Go Back, context lines, a wrong expression, the empty tab with its seed, Send and Copy All without context, a changed file, find, copy over several rows, closing while it searches, moving to another group, references with Refresh and without a server, another workspace (needs T024–T028)
- [X] T030 [US3] An ignored test `ten_thousand_results` in `crates/coris_ui/src/results_tab.rs` for SC-005, and scrolling through it with context lines on (FR-009); write the times in `quickstart.md` (needs T024)

**Checkpoint**: every faded part of the Search view works.

## Phase 6: Polish

- [X] T031 [P] Documents (FR-014): `specs/010-search/spec.md` (FR-013, the summary line, Deviations), `specs/055-find-in-folder/spec.md` and `specs/072-replace-in-files/spec.md` (Left out), `specs/019-lsp/spec.md` (the answer on both links), and `docs/ARCHITECTURE.md` (the `coris_project` row, "Search and replace in files")
- [X] T032 [P] In `specs/080-search-results-out/spec.md`, the points of the plan's table: the scope row and plain code in Deviations, the code span in US2.2, the first level of calls in US1.6
- [X] T033 View `results=<query>` in `crates/coris_ui/src/visual.rs` and `crates/coris_ui/examples/shot.rs`; compare with `../shoal-design/coris/screens/SearchResults.dc.html` and fix what differs
- [X] T034 Full gates over `crates/`: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`
- [X] T035 The steps by hand of `specs/080-search-results-out/quickstart.md`, writing there what was checked and what was not
  *Accepted as done by the user on 2026-12-25, without a recorded check*

## Dependencies

```text
T001 → T002 → T003 ─┐
         └──→ T004 → T005 ─┴→ US1 (T006–T015) → US2 (T016–T018) → ship
                                   └──────────→ US3 (T019–T030) → Polish (T031–T035)
```

- US2 needs the sending of US1. US3 needs `message` and sending from US1, not US2.
- When US1 and US2 ship first, T031 to T035 run for them too, without the parts about the tab.

## Parallel work

- US1: T008, T009 and T010 beside T006 and T007.
- US2: none; its tasks share `search.rs`.
- US3: T019 and T020 together, beside T021. The later ones share `results_tab.rs`.
- Polish: T031 and T032.

## Strategy

1. **MVP**: Phases 1 to 3. The list goes to the agent with one click.
2. Phase 4, then the first release (spec, Assumptions).
3. Phase 5 as a second change. Tasks are ticked as they are done.
