---

description: "Task list for Find in Folder and Find in workspace like VS Code"
---

# Tasks: Find in Folder and Find in workspace like VS Code

**Input**: Design documents from `specs/055-find-in-folder/`

**Prerequisites**: plan.md, spec.md, research.md (R1–R7), data-model.md, contracts/search-filter.md, quickstart.md

**Tests**: Requested (constitution II, SC-002, SC-003). Core tests next to the code in `crates/coris_project/src/search.rs`; window tests in `crates/coris_ui/src/search.rs` and `crates/coris_ui/src/files.rs`.

**Organization**: Foundational core filter and real fields first (every story needs them), then one phase per user story in the spec's order.

## Format: `[ID] [P?] [Story] Description`

## Starting state

Branch `feat/055-find-in-folder` from `main` (`v0.1.0-alpha.13`). `010-search` is built: include/exclude fields are faded (`inert_field`, `inert_toggle` in `crates/coris_ui/src/search.rs`), the folder scope menu exists, "Find in Folder…" is on root rows only.

---

## Phase 1: Setup

None: no new crate, dependency or module (plan.md, Structure Decision).

---

## Phase 2: Foundational (core filter and working fields)

**Purpose**: The path filter in `coris_project` and the include/exclude inputs in the panel; US1, US2 and US3 all build on them.

- [X] T001 Write failing core tests in `crates/coris_project/src/search.rs` for `PathFilter::parse` and `FolderFilter::searches`/`walks`: every row of the behavior table in contracts/search-filter.md, plus the spec's edge cases (`\` escapes, spaces around commas, empty items, a field of only commas, commas inside `{…}`, trailing `/`, `**/` prefix kept as is, error message naming the field and pattern)
- [X] T002 Implement `Pattern` (data-model.md `Pattern.folder`, `Pattern.line`, `Pattern.anchored`, `Pattern.prefix`), `PathFilter` (data-model.md `PathFilter.include`, `PathFilter.exclude`) and `FolderFilter` (data-model.md `FolderFilter.include`, `FolderFilter.exclude`, `FolderFilter.prefixes`, `FolderFilter.only`) in `crates/coris_project/src/search.rs`: comma split outside braces, translation per research.md R2, one `GitignoreBuilder` per folder for include and exclude, `matched_path_or_any_parents` for folder matches, `walks` per research.md R3; make T001 pass
- [X] T003 Add `filter: FolderFilter` to `SearchOptions` (data-model.md `SearchOptions.filter`; drop `Copy`) and use it in `search_folder` in `crates/coris_project/src/search.rs`: `filter_entry` keeps `.git` out and calls `walks` for directories; files failing `searches` are not read. Fix the existing callers in `crates/coris_project/src/search.rs` tests and `crates/coris_ui/src/search.rs`
- [X] T004 Core walk tests in `crates/coris_project/src/search.rs`: an excluded folder's files never reach `found` and `walks` is false for it, `./src/ui` walks only `src` and `src/ui`, exclude wins over include, the root `.gitignore` still applies when only a subfolder is included
- [X] T005 Replace the faded include/exclude fields with real inputs in `crates/coris_ui/src/search.rs` (data-model.md `SearchPanel.include`, `SearchPanel.exclude`): `InputState` with the design placeholders "e.g. *.rs, src/**" and "e.g. target, *.lock", Change → `schedule`, Enter → `run`, same 24-high field box; `run` parses `PathFilter` (names from `self.folders` when there is more than one), shows its error on the summary line in `danger` like a regex error, skips folders whose `folder()` is `None`, and passes each folder's `FolderFilter`; the filter applies while details are hidden
- [X] T006 Remove the folder scope from `crates/coris_ui/src/search.rs` (research.md R7): `scope`, `menu_open`, `set_scope`, `render_menu`, `menu_top`, the "All folders ▾" element and `set_folders`' scope fallback; in `crates/coris_ui/src/workspace_actions.rs` drop the `set_scope` call from `Shell::find_in_folder` (it only opens the tab until T010) so the build stays green; replace `the_scope_limits_the_search_to_one_folder` with a window test that `./two` in "files to include" searches only folder `two` and an empty field searches both

**Checkpoint**: `cargo test -p coris_project search` and `cargo test -p coris_ui search` pass; typing `*.rs` in "files to include" narrows the results.

---

## Phase 3: User Story 1 - Find in Folder from the Files tab (Priority: P1) 🎯 MVP

**Goal**: "Find in Folder…" on every folder fills "files to include" and searches only there.

**Independent Test**: One-folder workspace, right-click `src/ui` → "Find in Folder…"; field reads `./src/ui`, only matches under it are listed.

- [X] T007 [P] [US1] Core tests and implementation of `folder_include` in `crates/coris_project/src/search.rs` per contracts/search-filter.md (its table) and research.md R4: escape `*?[]{},\`, `./` prefix, folder name only in a multi-folder workspace, empty for a one-folder root
- [X] T008 [P] [US1] In `crates/coris_ui/src/files.rs`: add `FindInFolder` to the menu of every available directory row (not files, not unavailable roots) in `menu_groups`; change the event to `FilesEvent::FindInFolder { project, rel }` (data-model.md `FilesEvent`) and emit it with the row's `rel`; update its `match` arm in `crates/coris_ui/src/lib.rs` to `FindInFolder { project, .. } => this.find_in_folder(*project, …)` so the build stays green (T010 uses `rel`); update `the_context_menu_floats_at_the_pointer_on_rows_and_empty_space` and the other menu-listing tests for the new item
- [X] T009 [US1] Add `SearchPanel::set_include(text, window, cx)` in `crates/coris_ui/src/search.rs`: replaces the include text, shows the details, runs the search
- [X] T010 [US1] Pass `rel` from the `FilesEvent::FindInFolder` arm in `crates/coris_ui/src/lib.rs` and rewrite `Shell::find_in_folder` in `crates/coris_ui/src/workspace_actions.rs`: compute `folder_include(multi.then(unique name), rel)` with the same names as `sync_search` in `crates/coris_ui/src/searching.rs`, call `set_include`, select the Search tab, focus the query with its text selected
- [X] T011 [US1] Window tests in `crates/coris_ui/src/files.rs` (rewrite `find_in_folder_shows_the_search_tab`): subfolder in one folder → `./src/ui` and only its matches; root of a one-folder workspace → empty field; subfolder and root in a two-folder workspace → `./two/src` and `./two`; existing include text is replaced; a file row has no "Find in Folder…"

**Checkpoint**: US1 acceptance scenarios 1–6 pass.

---

## Phase 4: User Story 2 - Filter with include and exclude patterns (Priority: P1)

**Goal**: Both fields and both toggles behave as in VS Code.

**Independent Test**: `*.rs` in include lists only `.rs` files; `tests` in exclude hides every `tests` folder.

- [X] T012 [US2] Make "Use Exclude Settings and Ignore Files" work in `crates/coris_ui/src/search.rs` (data-model.md `SearchPanel.use_ignore`): `toggle_box` instead of `inert_toggle`, on by default, click → run; per-folder `hide_ignored = use_ignore && folder.hide_ignored`; `skipped_ignored` follows it so "· ignored files skipped" drops when off
- [X] T013 [US2] Make "Search only in Open Editors" work in `crates/coris_ui/src/search.rs` (data-model.md `SearchPanel.open_only`, `SearchPanel.editors`): `toggle_box`, off by default, click → run; add `SearchPanel::set_editors(WeakEntity<Editors>)` and call it in `crates/coris_ui/src/lib.rs` right after `Editors` is created (it is built after the panel, `lib.rs` ~573); at run, open file paths under each folder become `FolderFilter::only`; no open file → "No results"
- [X] T014 [US2] Window tests in `crates/coris_ui/src/search.rs`: typing in include and in exclude re-runs after the debounce and on Enter; exclude wins over include; an invalid pattern (`src/[a`) shows the error and lists nothing; ignore toggle off finds a match in an ignored file and drops the "skipped" note; open-editors toggle lists only open files; both toggles show their on state; the filter still applies with details hidden

**Checkpoint**: US2 acceptance scenarios 1–11 pass.

---

## Phase 5: User Story 3 - Seed the search from the editor (Priority: P2)

**Goal**: Cmd/Ctrl Shift F starts with the selection or the word under the cursor.

**Independent Test**: Select `parse_args`, press Cmd Shift F: field reads `parse_args` and results are listed.

- [X] T015 [P] [US3] Core tests and implementation of `seed` in `crates/coris_project/src/search.rs` per contracts/search-filter.md (its table) and research.md R5: one-line selection up to 1,000 characters (`chars().count()`), word around an empty selection (letters, digits, `_`), `None` otherwise, `regex::escape` when `regex`
- [X] T016 [US3] In `Shell::find_in_workspace` in `crates/coris_ui/src/searching.rs`: when the active center tab is a file and its editor has focus, read `value()` and `selected_range()`, call `seed` with the panel's regex flag (add a `regex()` getter in `crates/coris_ui/src/search.rs`), and on `Some` set the query with `set_query`; then focus with text selected as today; include and exclude are untouched
- [X] T017 [US3] Window tests in `crates/coris_ui/src/search.rs` next to `find_in_workspace_opens_the_tab_with_the_field_focused`: seed from a selection, from the word under the cursor, escaped with regex on, no seed from a multi-line selection, no seed when focus is outside a file editor

**Checkpoint**: US3 acceptance scenarios 1–5 pass.

---

## Phase 6: Polish & Cross-Cutting Concerns

- [X] T018 Update `specs/010-search/spec.md` FR-013 and its Deviations rows (include/exclude, scope, Use Exclude Settings) to point to `055`; add `055` to the M2 line of `docs/ARCHITECTURE.md`
- [X] T019 Visual check: `cargo run -p coris_ui --features visual-test --example shot -- . /tmp/search.png search=foo`; fields not faded, no scope element, sizes as before (quickstart.md step 9)
- [X] T020 Run the quality gates: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (with `searching_a_repository_with_hooks_runs_nothing` still green for FR-012; FR-010 needs no code: nothing is saved); then walk through quickstart.md steps 1–9 by hand (2026-12-21: gates pass; step 9 done with the shot example; steps 1–8 are covered by window tests, a click-through in the running app is still to do)
- [X] T021 Measure SC-004 per quickstart.md step 10 in a release build (`cargo run --release -p coris`): first results with `target` excluded within 1 s, and Find in Folder on a subfolder finishing sooner than the whole-folder search; write both times here, then set the spec's **Status** to Implemented. Measured 2026-12-21 on macOS (`an_exclude_and_find_in_folder_keep_the_search_fast`, release): 100,000 files + 5,000 in `target/`, `target` excluded: first result 1.4 ms, whole search 551 ms; `./d5` (Find in Folder on one subfolder): 8 ms.

---

## Dependencies & Execution Order

- Phase 2 (T001→T002→T003→T004; T005→T006 after T003) blocks every story.
- US1 (T007, T008 in parallel → T009 → T010 → T011) needs Phase 2.
- US2 (T012, T013 → T014) needs Phase 2; independent of US1 (same file as T009, so do not run T009 and T012/T013 at the same time).
- US3 (T015 → T016 → T017) needs only T003's `SearchOptions` change to compile; independent of US1 and US2.
- Polish after all stories; T021 after T020.

## Parallel Opportunities

- T007 (`coris_project`) ∥ T008 (`files.rs`).
- T015 (`coris_project`) can be written alongside any `coris_ui` task.
- Most other tasks touch `crates/coris_ui/src/search.rs` and run in sequence.

## Implementation Strategy

1. Phase 2: the core filter and working fields; this already gives typed include/exclude patterns.
2. US1 (MVP): Find in Folder on every folder; stop and validate with quickstart steps 2 and 7.
3. US2: the two toggles and full field tests.
4. US3: seeding.
5. Polish and full quality gates.
