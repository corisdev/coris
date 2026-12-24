# Implementation Plan: Git Graph and commit actions

**Branch**: `feat/005-git-graph` | **Date**: 2026-12-12 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/005-git-graph/spec.md`, narrowed by its Clarifications of 2026-12-12 to User Stories 1 and 2 and the graph part of User Story 5. User Story 3 moved to `021-source-control-review`; User Story 4 (3-way merge) moves to its own spec.

**Design reference**: `shoaldev/shoal-design` @ `02d270f`, `screens/SourceControl.dc.html` (graph header, rows, action bar, diff pane), `screens/Dialogs.dc.html`.

## Summary

The deliverable of milestone M5: a Git Graph tab that stays smooth on a repository of 100,000 commits.

- `coris_git`: `graph(filter)` opens a `GraphWalker` over the repository's history (topological order, `git2`), and `next_page(n)` returns the next rows with commit details, ref labels and lane geometry. Lane assignment is a pure function (`lanes.rs`, `LaneState::push`) with unit tests, as `docs/ARCHITECTURE.md` says. `commit_diffs(id)` reads a commit's changes against its first parent into `021`'s `FileDiff`. `checkout_commit`, `cherry_pick` and `revert_commit` run the `git` program; a cherry-pick or revert that stops on conflicts is aborted so the repository is left as it was. Branch from a commit is `021`'s `create_branch(name, Some(id))`.
- `coris_ui`: `CenterTab::Graph`; `graph_view.rs` draws the toolbar, the 26-high header, a `uniform_list` of 30-high rows whose graph cell is painted on a GPUI `canvas` (lanes 18 apart, dot radius 4.5, curves for forks and merges), the 44-high action bar, and under it the diff pane, which is `021`'s `diff_body` over a hidden `DiffKey::Commit` tab, read-only. The git panel's graph button, the tab bar's "Git Graph", the chat's "Review diff", the status bar's branch and Ctrl+Shift+G open it. The branch picker of `021` gets a "start point" so Branch opens it at its name step.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` (unchanged)

**Primary Dependencies**: none new. `git2` for the walk, refs and commit objects; the `git` program for checkout, cherry-pick, revert; GPUI's `canvas` and `PathBuilder` (already in `gpui_kit`) for the graph cell; `021`'s diff view and branch picker.

**Storage**: None. The selected repository, branch filter and selection live in the window for the session.

**Testing**: `coris_git` unit tests of the lane assignment (linear, fork, merge, octopus, long-lived lanes, page boundaries) and a 100,000-commit synthetic DAG; integration tests in temporary repositories (`tests/graph.rs`): order, refs, filter, paging, commit diffs, the three commit operations and their abort on conflict; an `#[ignore]` timing test over a `git fast-import` repository of 100,000 commits (SC-004). `#[gpui_kit::test]` window tests: tab opens from each entry point, row selection and action bar, diff pane of the selected commit, paging on scroll, filter and repository selector, Branch through the picker, failure dialog.

**Target Platform**: macOS and Linux desktop

**Project Type**: Desktop application, Cargo workspace; touches `crates/coris_git`, `crates/coris_ui`, `docs/ARCHITECTURE.md`, `docs/` keymap list if any.

**Performance Goals**: first page under 1 s on 100,000 commits and scrolling that keeps up with the pointer (SC-004): the walk runs once on the background executor and keeps only object ids (about 2 MB for 100,000), commit details are read a page (200 rows) at a time, rows are drawn by `uniform_list`.

**Constraints**: No GPUI and no `git2` types in `coris_git`'s public API; `unsafe` forbidden; reads run nothing from the repository; writes (checkout, cherry-pick, revert, create branch) pass the trust check of `004` FR-019.

**Scale/Scope**: Histories of 100,000+ commits, hundreds of refs.

## Constitution Check

| Principle | Status |
|---|---|
| I. Core crates without GPUI | Pass: walking, lanes, ref labels, commit diffs and operations are in `coris_git`; the view only paints rows it is given. |
| II. Core logic tested | Pass: the lane function is unit tested on hand-made DAGs and a 100,000-commit one; every call has an integration test on a real temporary repository. |
| III. Untrusted repositories | Pass: the graph, ref labels and commit diffs are read with `git2` (no hooks, no external diff or textconv); the three operations run `git` only after the trust check, through `004`'s `run`. |
| IV. No credentials | Pass: nothing here talks to a remote. |
| V. Library types behind ours | Pass: `GraphWalker`, `GraphRow`, `CommitInfo`, `RefLabel`, `LaneSegment` are ours; `Oid`, `Revwalk` stay private inside `GraphWalker`. |
| VI. Simplicity | Pass: no new crate or dependency. `GraphWalker` is a concrete struct, not a trait. `Repository` gains methods, as in `021`; `SampleRepository` (tests) answers `Unsupported`. |

Re-checked after design: unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/005-git-graph/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── core-api.md        # coris_git additions
│   └── ui.md              # Git Graph tab
└── tasks.md               # /speckit-tasks
```

### Source Code

```text
crates/coris_git/src/lib.rs            # CommitInfo, RefLabel, RefLabelKind, AuthorKind, GraphRow, LaneSegment, GraphWalker re-export, DiffSide::Commit, Repository additions (replaces the unused GraphRow stub)
crates/coris_git/src/lanes.rs          # LaneState::push, the pure lane assignment
crates/coris_git/src/graph.rs          # GraphWalker: revwalk, ref labels, paging
crates/coris_git/src/diff.rs           # commit_diffs (reuses the file conversion of 021)
crates/coris_git/src/repo.rs           # checkout_commit, cherry_pick, revert_commit
crates/coris_git/tests/graph.rs        # integration tests
crates/coris_ui/src/graph_view.rs      # Graph state, toolbar, header, rows, graph cell canvas, action bar, diff pane, menus
crates/coris_ui/src/diff_view.rs       # DiffKey::Commit, read-only rendering
crates/coris_ui/src/branch_picker.rs   # open at the name step with a start point
crates/coris_ui/src/git_panel.rs       # graph button, Op::CheckoutCommit/CherryPick/Revert, OpenGraph event
crates/coris_ui/src/chat.rs            # Git Graph tab, Review diff link
crates/coris_ui/src/status_bar.rs      # branch opens the graph; counts on this screen
crates/coris_ui/src/lib.rs             # CenterTab::Graph, Shell.graph, Ctrl+Shift+G
crates/coris_ui/src/sample_repo.rs     # new trait methods (tests only)
crates/coris_ui/src/theme.rs           # GRAPH_* sizes
docs/ARCHITECTURE.md                   # M5 done; context menu note
```

**Structure Decision**: no new crate; `coris_git` already owns the graph layout in `docs/ARCHITECTURE.md`. The UI adds one module beside `diff_view.rs`.

## Phases

1. **Core, lanes (US1)**: types, `LaneState::push`, unit tests including 100,000 commits.
2. **Core, walker (US1, US5)**: `GraphWalker` over `git2` with filter, ref labels, author kind, paging; integration tests.
3. **Core, commit diff and operations (US2)**: `commit_diffs`, `checkout_commit`, `cherry_pick`, `revert_commit` with abort; tests.
4. **UI, graph (MVP)**: tab, toolbar, header, rows with the canvas cell, selection, action bar, paging, entry points, status bar.
5. **UI, diff pane and actions**: commit diff in the pane, the four buttons, Branch through the picker, error dialog.
6. **Polish**: Deviations, `ARCHITECTURE.md`, 100,000-commit timing, visual walk.

## Complexity Tracking

No violations. Two scope notes, not violations: FR-012 (agent versus user commits from session records) and the "agent is running" confirm of Checkout need `coris_agent` (M6); until then a commit is "You" when its author email is the user's git identity and otherwise shows its author name, and Checkout does not ask about agents (Deviations).
