---

description: "Task list for the Git Graph and commit actions (M5)"
---

# Tasks: Git Graph and commit actions

**Input**: Design documents from `specs/005-git-graph/`

**Prerequisites**: plan.md, spec.md (Clarifications 2026-12-12), research.md (R1–R9), data-model.md, contracts/core-api.md, contracts/ui.md, quickstart.md

**Tests**: Requested. Constitution II requires a test for every core behavior. The lane function gets unit tests in `crates/coris_git/src/lanes.rs`; the walker, commit diffs and operations get integration tests in `crates/coris_git/tests/graph.rs` (temporary repositories, the `git` program through the wrapper of `crates/coris_git/tests/common/mod.rs`); window tests sit next to the UI code and use `GitRepository` over temporary repositories, as `crates/coris_ui/src/diff_view.rs` and `crates/coris_ui/src/branch_picker.rs` do.

**Organization**: One phase per user story in scope: US1 (read the graph, P1), US2 (act on a commit, P2), US5 graph part (repository selector, branch filter, large histories, P2). US3 is `021`; US4 moves to its own spec. Signatures are in [contracts/core-api.md](./contracts/core-api.md), ids and sizes in [contracts/ui.md](./contracts/ui.md), types in [data-model.md](./data-model.md), decisions in [research.md](./research.md).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1, US2, US5 from spec.md

## Starting state

Branch `feat/005-git-graph` from `feat/021-source-control-review` (`f1897f7`, diff view, hunk staging and branch picker wired). `coris_git::GraphRow` in `crates/coris_git/src/lib.rs` is an unused stub. The center tab bar in `crates/coris_ui/src/chat.rs` draws "Git Graph" as a plain label; the git panel's `graph-<repo>` header button is a `disabled_action` (`NOT_YET`); the status bar (`crates/coris_ui/src/status_bar.rs`) shows the sample session's branch. `DiffKey` (`crates/coris_ui/src/diff_view.rs`) has `File` and `Group`; `BranchPicker` (`crates/coris_ui/src/branch_picker.rs`) starts at its `Choose` step.

---

## Phase 1: Setup

- [X] T001 Create the empty modules `crates/coris_git/src/lanes.rs` and `crates/coris_git/src/graph.rs` (declared in `crates/coris_git/src/lib.rs`), `crates/coris_ui/src/graph_view.rs` (declared in `crates/coris_ui/src/lib.rs`) and the test file `crates/coris_git/tests/graph.rs` using `mod common;` (plan.md Source Code)
- [X] T002 [P] Add the theme tokens `GRAPH_HEADER_HEIGHT` (26), `GRAPH_ROW_HEIGHT` (30), `GRAPH_CELL_WIDTH` (64), `GRAPH_LANE_SPACING` (18), `GRAPH_LANE_X` (12), `GRAPH_DOT_RADIUS` (4.5), `GRAPH_LINE_WIDTH` (2), `GRAPH_AUTHOR_WIDTH` (110), `GRAPH_DATE_WIDTH` (76), `GRAPH_COMMIT_WIDTH` (64), `GRAPH_ROW_PADDING` (8), `ACTION_BAR_HEIGHT` (44), `TEXT_GRAPH_HEADER` (11), `GRAPH_HEADER_TRACKING` (0.06) in `crates/coris_ui/src/theme.rs` (contracts/ui.md, FR-005)

---

## Phase 2: Foundational (blocks every story)

- [X] T003 Replace the `GraphRow` stub in `crates/coris_git/src/lib.rs` with data-model.md `CommitInfo.id`, `CommitInfo.short_id`, `CommitInfo.parents`, `CommitInfo.summary`, `CommitInfo.author`, `CommitInfo.author_kind`, `CommitInfo.time`; `RefLabel` (`name`, `kind: RefLabelKind` with `Head`, `Branch`, `Remote`, `Tag`); `GraphRow.commit`, `GraphRow.refs`, `GraphRow.lane`, `GraphRow.color`, `GraphRow.segments`; `LaneSegment` (`from`, `to`, `kind: SegmentKind` with `Through`, `Join`, `Leave`, `color`); `AuthorKind` (`You`, `Other`); `CommitDiffs.files`, `CommitDiffs.total_files`; and the third value `DiffSide::Commit` (data-model.md `DiffSide::Commit`); fix every `match` on `DiffSide` in `coris_git` and `coris_ui` (hunk calls refuse `Commit`, labels name it)
- [X] T004 Add `graph`, `commit_diffs`, `checkout_commit`, `cherry_pick`, `revert_commit` to `coris_git::Repository` in `crates/coris_git/src/lib.rs` per contracts/core-api.md; stub them in `GitRepository` (`crates/coris_git/src/repo.rs`, `Err(GitError::Unsupported)` until their tasks) and in `crates/coris_ui/src/sample_repo.rs`; `cargo test --workspace` still passes

**Checkpoint**: the workspace builds with the new types; every story can start.

---

## Phase 3: User Story 1 - Read the history as a graph (Priority: P1) 🎯 MVP

**Goal**: A Git Graph tab showing one repository's commits as rows with lanes, ref chips, author, age and short id, loading in pages.

**Independent Test**: quickstart.md step 3 (items 1 and 3).

### Tests for User Story 1

- [X] T005 [P] [US1] Unit tests in `crates/coris_git/src/lanes.rs` (contracts/core-api.md, Tests, Lanes): linear history in lane 0 with `Leave` segments; a fork opens lane 1 with the next color; a merge gives a `Join`; an octopus merge; a freed lane is reused; HEAD's chain has color 0; a lane keeps its color down the rows; pushing a DAG in two pages equals one pass; a synthetic 100,000-commit DAG with 8 concurrent branches never exceeds 9 lanes
- [X] T006 [P] [US1] Integration tests in `crates/coris_git/tests/graph.rs` (contracts/core-api.md, Tests, Walker): a repository with a fork and a merge comes in topological order with parents first-parent-first; ref labels on the right commits (HEAD, `main`, `origin/main`, `v1.0.0`; no `origin/HEAD`), in the order of data-model.md `RefLabel`; `AuthorKind::You` for the configured `user.email`, `Other` for another author; `next_page(2)` boundaries, `done()` after the last page, `shown()` and `total()`; an empty repository has `total() == 0`; reading the graph runs no hook (a `post-checkout` hook writing a marker stays unrun)

### Implementation for User Story 1

- [X] T007 [US1] Implement `LaneState::push` in `crates/coris_git/src/lanes.rs` per research R2 and data-model.md `LaneState.lanes`, `LaneState.next_color`, returning the dot lane, its color and data-model.md `LaneSegment` values; no `git2` type (constitution V)
- [X] T008 [US1] Implement `GraphWalker` in `crates/coris_git/src/graph.rs` per research R1 and R4: `git2::Revwalk` with `TOPOLOGICAL | TIME`, HEAD, branches, remote branches and tags pushed, ids collected once; the ref-label map built once (tags peeled, `<remote>/HEAD` left out); `user.email` read for data-model.md `CommitInfo.author_kind`; `next_page(limit)` reopens the repository, reads data-model.md `CommitInfo` fields and feeds `LaneState::push` (with `is_head` for HEAD's commit); `shown()`, `total()`, `done()`; wire `GitRepository::graph(None)` in `crates/coris_git/src/repo.rs`
- [X] T009 [US1] `CenterTab::Graph` in `crates/coris_ui/src/lib.rs`; `editor::center_tab_id` gives `center-tab-Graph`; the "Git Graph" label in `crates/coris_ui/src/chat.rs` becomes a center tab after Terminal (not closable); the body shows `graph_view` for `CenterTab::Graph` (research R7)
- [X] T010 [US1] `Graph` entity in `crates/coris_ui/src/graph_view.rs` with data-model.md `Graph.repo`, `Graph.filter`, `Graph.rows`, `Graph.walker`, `Graph.total`, `Graph.loading`, `Graph.selected`, `Graph.error`: `open(repo, root, Arc<dyn Repository>)` builds the walker and reads the first 200 rows on the background executor; `load_more()` reads the next 200 unless `loading` or done; `reload()` rebuilds it keeping the selected commit when it still exists
- [X] T011 [US1] Render the header and rows in `crates/coris_ui/src/graph_view.rs` per contracts/ui.md The tab: `graph-view`, `graph-header` (26, the five column titles), `uniform_list` `graph-list` of `graph-row-<n>` (30): ref chips (lane color for branches and remotes, `FOREGROUND_BRIGHT` for HEAD, `WARNING` for tags), message with ellipsis, author ("You" for `AuthorKind::You`), age (`muted`; "2 min", "1 hour", "yesterday", "2 days" as a pure function with a unit test), short id in the code font; `graph-empty` "No commits yet"; `graph-loading` at the end while a page is read; a row within 40 of the end triggers `load_more` (FR-001, FR-008)
- [X] T012 [US1] Paint the graph cell in `crates/coris_ui/src/graph_view.rs` per research R3: a `canvas` of `GRAPH_CELL_WIDTH` × `GRAPH_ROW_HEIGHT` stroking each `LaneSegment` (vertical for `Through` and same-lane `Join`/`Leave`, cubic curves between lanes) at `GRAPH_LANE_X + GRAPH_LANE_SPACING · lane`, then the dot of `GRAPH_DOT_RADIUS` with a `BACKGROUND` ring; colors 0..3 map to `PRIMARY`, `AGENT`, `SUCCESS`, `PURPLE` (US1 scenarios 3 and 4)
- [X] T013 [US1] Entry points per contracts/ui.md Opening: enable `graph-<repo>` in `crates/coris_ui/src/git_panel.rs` (emits `OpenGraph(RepoId)`); "Review diff" in `crates/coris_ui/src/chat.rs`; the branch in `crates/coris_ui/src/status_bar.rs` (`status-branch`); the action `ShowGraph` bound to Ctrl+Shift+G in `crates/coris_ui/src/lib.rs` (registered like `ShowTerminal`); each shows the tab and opens the graph on the first repository when none is shown yet
- [X] T014 [US1] Keep the graph current in `crates/coris_ui/src/lib.rs`: on the git panel's `StatusChanged` for the shown repository, `Graph::reload` (research R7)
- [X] T015 [US1] Toolbar and status bar: the Agent and You legend chips at the right of the tab bar while the Graph tab is active in `crates/coris_ui/src/chat.rs`; with the Graph tab active `crates/coris_ui/src/status_bar.rs` shows the shown repository's branch, ahead and behind, "N staged · M changed", the conflict count in `WARNING` when not zero and `status-graph-count` "X commits shown of Y" (US1 scenarios 7 and 8, research R9)
- [X] T016 [US1] Window tests in `crates/coris_ui/src/graph_view.rs` over a temporary repository with a fork, a merge, a tag and 450 commits on `main`: `graph-proj` opens `graph-view` with `graph-row-0`; header height 26, row height 30; HEAD's row carries the `main` and `HEAD` chips; scrolling the list to the end loads the next page (`Graph.rows` grows from 200 to 400) and `status-graph-count` follows; Ctrl+Shift+G and `center-tab-Graph` show the tab; a commit made through the git panel appears at the top after its `StatusChanged`; an empty repository shows `graph-empty`

**Checkpoint**: US1 works alone: the user reads any repository's history as a graph.

---

## Phase 4: User Story 2 - Act on a commit (Priority: P2)

**Goal**: Select a commit, see its changes, and check it out, cherry-pick it, revert it or branch from it.

**Independent Test**: quickstart.md step 4.

### Tests for User Story 2

- [X] T017 [P] [US2] Integration tests in `crates/coris_git/tests/graph.rs` (contracts/core-api.md, Tests, `commit_diffs` and Operations): commit diffs of a modified, added, deleted, renamed and binary file, a root commit (against the empty tree), a merge commit (against its first parent), and a commit of 310 files (`files.len() == 300`, `total_files == 310`); `checkout_commit` detaches HEAD; a refused checkout returns `WouldOverwrite` with the files; `cherry_pick` adds a commit with the same change; `revert_commit` adds the inverse commit; a conflicting cherry-pick and a conflicting revert return `Command` and leave `git status --porcelain`, HEAD and the index as before; a merge commit is cherry-picked with `-m 1`

### Implementation for User Story 2

- [X] T018 [US2] Implement `commit_diffs` in `crates/coris_git/src/diff.rs` per research R6: `diff_tree_to_tree` of the first parent's tree (none for a root commit) and the commit's tree, 3 lines of context, `find_similar`; reuse the patch-to-`FileDiff` conversion of `read` (factor it into a function taking the old and new texts), with data-model.md `CommitDiffs.files` at most 300 in path order and `CommitDiffs.total_files`; old and new texts from the blobs
- [X] T019 [US2] Implement `checkout_commit`, `cherry_pick`, `revert_commit` in `crates/coris_git/src/repo.rs` per research R5 and the table of contracts/core-api.md Writes: `-m 1` for a commit with more than one parent; on failure of cherry-pick or revert, run the matching `--abort` when `CHERRY_PICK_HEAD` or `REVERT_HEAD` exists, then return git's output; a refused checkout is parsed with `branch::parse_would_overwrite`
- [X] T020 [US2] `DiffKey::Commit { root, id }` in `crates/coris_ui/src/diff_view.rs` (data-model.md `DiffKey::Commit`): `read_diffs` calls `commit_diffs`; such tabs are left out of `Shell::diff_tabs`; the header says "<short id> compared with its parent"; hunk actions are not drawn for `DiffSide::Commit`; when `total_files` exceeds the files shown a last row says "and N more files"
- [X] T021 [US2] Selection and action bar in `crates/coris_ui/src/graph_view.rs` per contracts/ui.md The tab: a click on `graph-row-<n>` sets data-model.md `Graph.selected` (`SELECTED` background), Up and Down move it while the list has focus; `graph-actions` (`ACTION_BAR_HEIGHT`, `PANEL`, top border) shows the message, "short id · author · age" and `graph-checkout`, `graph-cherry-pick`, `graph-revert`, `graph-branch` (disabled with nothing selected); under it the diff pane draws `Shell::diff_body` of data-model.md `Graph.diff` (opened with `DiffKey::Commit` on selection), or `graph-diff-empty` (FR-002)
- [X] T022 [US2] Run Checkout, Cherry-pick and Revert through the git panel in `crates/coris_ui/src/git_panel.rs`: `Op::CheckoutCommit(CommitId)`, `Op::CherryPick(CommitId)`, `Op::RevertCommit(CommitId)` (`writes()` and `reloads_refs()` true) and a public `run_commit_op`; failure titles "Couldn't check out the commit", "Couldn't cherry-pick the commit", "Couldn't revert the commit" with git's output under Details; `WouldOverwrite` on checkout goes to the failure dialog with the files in the message (FR-009, US5 scenario 4)
- [X] T023 [US2] Branch from a commit in `crates/coris_ui/src/branch_picker.rs` and `crates/coris_ui/src/graph_view.rs`: `BranchPicker::new_name_from(repo, choices, start, window, cx)` opens at the `NewName` step with a start point; Enter emits `PickerEvent::Create { name, start: Some(<full id>) }`; `graph-branch` loads `branch_choices` and opens it (Clarification 2026-12-12, US2 scenario 4)
- [X] T024 [US2] Window tests in `crates/coris_ui/src/graph_view.rs` over a temporary repository with `main` and `topic`: clicking the row of "topic work" fills `graph-actions` and the diff pane shows `diff-file-t.txt` with no `hunk-stage-0`; action bar height 44; `graph-branch` opens `branch-picker` at the name step, `fix/x` + Enter (trust confirmed) creates `fix/x` at that commit and switches to it; `graph-checkout` on an older commit detaches HEAD and the HEAD chip moves; `graph-cherry-pick` adds a row at the top; `graph-revert` adds the inverse commit; a conflicting cherry-pick opens `dialog` and `git status --porcelain` stays empty; the first action in an untrusted folder asks for trust

**Checkpoint**: US1 + US2: a user reads history and acts on any commit.

---

## Phase 5: User Story 5 - The screen shows the real repository (graph part, Priority: P2)

**Goal**: The repository selector and the branch filter choose what the graph shows, and a 100,000-commit history stays fast.

**Independent Test**: quickstart.md step 3 item 2 and step 5.

### Tests for User Story 5

- [X] T025 [P] [US5] Integration tests in `crates/coris_git/tests/graph.rs`: `graph(Some("topic"))` shows only commits reachable from `topic`; an unknown branch is `GitError::Git`; an `#[ignore]` test builds 100,000 commits with `git fast-import` and asserts `graph(None)` plus `next_page(200)` take under 1 s (SC-004)

### Implementation for User Story 5

- [X] T026 [US5] Branch filter in `crates/coris_git/src/graph.rs`: `graph(Some(name))` pushes only that branch's reference (local, then remote name) per contracts/core-api.md Reads
- [X] T027 [US5] Toolbar menus in `crates/coris_ui/src/graph_view.rs` per research R8 and contracts/ui.md The tab: chips `graph-repo` and `graph-filter` open data-model.md `Graph.menu` under them (look of `crates/coris_ui/src/workspace_menu.rs`) with `graph-repo-<name>` rows and `graph-filter-all` / `graph-filter-<branch>` rows (local branches from `branch_choices`); picking one sets data-model.md `Graph.repo` or `Graph.filter` and rebuilds the walker; a click outside closes the menu (US5 scenarios 2 and 3)
- [X] T028 [US5] Window tests in `crates/coris_ui/src/graph_view.rs` with two repository folders: `graph-repo` lists both and picking the second shows its commits and its branch in the status bar; `graph-filter-topic` leaves only `topic`'s commits and `graph-filter-all` restores them

**Checkpoint**: the M5 "done when" (smooth on 100,000 commits) can be measured.

---

## Phase 6: Polish & Cross-Cutting Concerns

- [X] T029 [P] Check `crates/coris_ui/src/graph_view.rs` for color and size literals; every value comes from `crates/coris_ui/src/theme.rs` (FR-005)
- [X] T030 [P] Update `docs/ARCHITECTURE.md`: M5 **done** (`005-git-graph`); the Commit graph section says the actions are on the action bar (the context menu is not designed) and that 3-way merge is a separate spec
- [X] T031 [P] Fill the Deviations table of `specs/005-git-graph/spec.md`: agent attribution and the "agent is running" checkout confirm wait for M6 (FR-012), lane colors by order rather than by agent, the diff pane's header text for a commit, the menus' look, anything the walk shows differently from the design
- [X] T032 Run `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` and `cargo test -p coris_git --test graph -- --ignored` (SC-001, SC-004)
- [X] T033 Walk quickstart.md steps 2 to 6 at 1440×900 against `../shoal-design/coris/screens/SourceControl.dc.html`; record every visible difference in the Deviations table and set the spec's Status to Implemented (SC-002)
  *Accepted as done by the user on 2026-12-25, without a recorded check*

---

## Dependencies & Execution Order

- Phase 1 → Phase 2 → stories. T003 before T004; T004 before every story.
- **US1** (T005–T016): T007 before T008; T008 before T010; T009 and T010 before T011; T011 before T012, T013, T015; T010 before T014.
- **US2** (T017–T024) needs US1's tab (T011) for the UI; its core (T017–T019) only needs Phase 2. T020 before T021; T021 before T022, T023.
- **US5** (T025–T028) needs US1's walker (T008) and tab (T011).
- Polish after the stories it checks.

### Parallel opportunities

- T002 with T001.
- Core tests T005, T006, T017, T025 can be written in parallel (two files: `lanes.rs`, `tests/graph.rs`, the latter shared, so write them in turn).
- US2's core (T018, T019) can be built while US1's UI is in progress.
- T029, T030, T031 in parallel.

## Implementation Strategy

1. **MVP**: Phases 1–3 (US1): reading the graph is useful on its own.
2. **Increment**: US2 (selection, diff pane, the four actions).
3. **Increment**: US5 (selector, filter, 100,000-commit check).
4. Polish and the visual walk; then squash onto `main` when the user asks.
