# Implementation Plan: Interactive rebase

**Branch**: `feat/025-interactive-rebase` | **Date**: 2026-12-12 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/025-interactive-rebase/spec.md`, which depends on `005-git-graph` (commit menu, walker) and `023-graph-git-operations` (the commit `Op`s of the git panel, the trust check on writes).

**Design reference**: `shoaldev/shoal-design` @ `26e4c8c`. The screen comes from `screens/InteractiveRebase.dc.html`, the menu entry from `screens/SourceControl.dc.html`.

## Summary

"Rebase current branch on this Commit…" opens an Interactive Rebase tab in the center column.

- **`coris_git`**:
  - `rebase_plan(onto)` lists the commits of `onto..HEAD`, oldest first, without merges, each marked `published` when a remote branch already holds it (FR-002).
  - `RebaseTodo` holds the screen's list and its rules: cycle, move, set action, squash groups and their default messages, the count after the rebase, and what blocks Start. It is pure and unit-tested.
  - `start_rebase` writes the todo and runs `git rebase -i --empty=drop <onto>` with `GIT_SEQUENCE_EDITOR` copying our todo in and `GIT_EDITOR=:`. Reword and squash become `pick`/`fixup` plus an `exec git commit --amend -F <file>`, so git never opens an editor (FR-004).
  - `continue_rebase` and `abort_rebase` wrap `--continue` and `--abort`. Abort restores the branch exactly (FR-001).
  - `RepoStatus.rebase` reads the progress and the reason of a stop from `<gitdir>/rebase-merge`, so a stop survives a restart.
  - `GitError::HeadMoved` refuses a stale list.
- **`coris_ui`**:
  - A new `rebase_view` module and `CenterTab::Rebase` draw the design. Rows have an action chip, a note, age, short id and a drag grip, and the base row comes last. Above the legend sit the published notice, the message field for reword and squash groups, a keyboard legend, Start Rebase and Abort.
  - When the rebase stops, the tab shows where and why, with Continue and Abort. Start, Continue and Abort are `Op`s of the git panel. The status bar shows the stage.

## Technical Context

**Language/Version**: Rust, edition 2024, with the toolchain pinned in `rust-toolchain.toml` (unchanged).

**Primary Dependencies**: none new.
- `git2` reads the plan and the remote reachability.
- The `git` program (2.26 or later, for `--empty`) runs the rebase.
- GPUI's `on_drag`/`on_drop` through `gpui-kit` handles reorder, and `gpui_kit::component::input` the message fields.

**Storage**: the rebase's own files: `<gitdir>/coris-rebase/` (our todo and messages, removed after Done and Abort) and git's `<gitdir>/rebase-merge/`. Nothing in settings.

**Testing**:
- `coris_git` unit tests cover `RebaseTodo`, the todo script, quoting, and progress parsing.
- Integration tests in `tests/rebase.rs` run on temporary repositories with a bare remote. They cover the plan, every action, the three kinds of stop, continue, abort equality (FR-001), `HeadMoved`, a dirty tree, and editors configured to fail (FR-004).
- `coris_ui` has `#[gpui_kit::test]` window tests for opening, cycling, keys, drag, message fields, the notices, the stages through a test double, and the status bar.

**Target Platform**: macOS and Linux desktop.

**Project Type**: a desktop application in a Cargo workspace. This feature touches `crates/coris_git`, `crates/coris_ui` and `docs/ARCHITECTURE.md`.

**Performance Goals**:
- The plan is two bounded walks (`onto..HEAD`, then remotes minus `onto`), read on the background executor.
- Changing an action or moving a row recomputes the groups over at most a few hundred rows, well under a frame.
- The rebase itself runs on the background executor, so the window stays responsive.

**Constraints**:
- No GPUI or `git2` types in `coris_git`'s public API.
- `unsafe` is forbidden.
- Every write passes the trust check of `004` FR-019.
- git never opens an editor.
- A refused Start or Continue changes nothing.
- Abort leaves HEAD, refs, index and tree as before Start.
- A stale plan never runs.

**Scale/Scope**: one new screen and tab, four core calls, one pure todo type, one status field, one error, three `Op`s and one menu entry enabled.

All Technical Context items are resolved; the decisions are in [research.md](./research.md).

## Constitution Check

| Principle | Status |
|---|---|
| I. Core crates without GPUI | Pass. The plan, the todo rules (cycle, groups, messages, problems), the script, the progress reading and the writes live in `coris_git`. `rebase_view` keeps the selection and the stage and draws. |
| II. Core logic tested | Pass. `RebaseTodo` and the parsing have unit tests. Each write and each kind of stop has integration tests on real temporary repositories, including the FR-001 equality check. |
| III. Untrusted repositories | Pass. Start, Continue and Abort are `Op`s of the git panel and pass the trust check before git runs: a rebase runs `pre-rebase`, `post-checkout`, `commit-msg` and `post-rewrite` hooks. The plan and the progress reading use `git2` and plain file reads and run nothing. |
| IV. No credentials | Pass. Nothing here talks to a remote. The published notice reads local remote-tracking refs, and Coris does not push. |
| V. Library types behind ours | Pass. `RebasePlan`, `PlannedCommit`, `RebaseTodo`, `RebaseAction`, `RebaseOutcome`, `RebaseProgress`, `StopReason` and `GitError::HeadMoved` are ours. The layout of `rebase-merge` is read only inside `coris_git`. |
| VI. Simplicity | Pass. No new crate, trait or dependency. `RebaseTodo` is a type, not a trait. Progress rides on `RepoStatus` instead of a new polling call. |
| Platforms | Note. git runs the sequence editor (`cp`) and the `exec` lines through its own `sh` (research R2). Coris spawns no shell and builds no separators by hand (`std::path` for the files). Git for Windows ships `sh` and `cp`, so this adds nothing that makes Windows harder. |

Re-checked after the Phase 1 design: unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/025-interactive-rebase/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── core-api.md        # coris_git additions
│   └── ui.md              # the screen, the menu entry, the status bar
└── tasks.md               # /speckit-tasks
```

### Source Code

```text
crates/coris_git/src/rebase.rs         # new: RebaseAction, RebaseTodo, groups, messages, problems; todo script; rebase-merge parsing; unit tests
crates/coris_git/src/lib.rs            # types re-exported; RepoStatus.rebase; GitError::HeadMoved; trait: rebase_plan, start_rebase, continue_rebase, abort_rebase
crates/coris_git/src/repo.rs           # run_git envs; rebase_plan (walks, published); the three writes; coris-rebase folder
crates/coris_git/src/status.rs         # fills RepoStatus.rebase
crates/coris_git/tests/rebase.rs       # new: integration tests
crates/coris_git/tests/common/mod.rs   # bare remote and hook helpers
crates/coris_ui/src/rebase_view.rs     # new: RebaseScreen, rows, drag, message fields, notices, footer, keys, window tests
crates/coris_ui/src/lib.rs             # CenterTab::Rebase; Shell holds the screen; mod rebase_view
crates/coris_ui/src/chat.rs            # the tab in the strip and its body
crates/coris_ui/src/editor.rs          # center_tab_id for Rebase
crates/coris_ui/src/graph_view.rs      # menu entry enabled; disabled on HEAD and stash rows; opens the screen
crates/coris_ui/src/git_panel.rs       # Op::{StartRebase, ContinueRebase, AbortRebase}; failure titles; HeadMoved
crates/coris_ui/src/status_bar.rs      # rebase stage text and click
crates/coris_ui/src/sample_repo.rs     # new calls answer Unsupported; rebase: None
crates/coris_ui/src/theme.rs           # action colors, row and footer sizes, notice background
docs/ARCHITECTURE.md                   # commit graph: interactive rebase
```

**Structure Decision**: one new module on each side. `coris_git::rebase` holds everything about the todo and the progress files, and `repo.rs` keeps the calls that spawn git, as for the other writes. `coris_ui::rebase_view` is a module of its own because `graph_view.rs` is already near 3,000 lines and the screen has its own keys, drag and stages. Its writes still go through the git panel's `Op` for the shared trust check and busy state.

## Phases

1. **Core rules**: `RebaseAction`, `RebaseTodo` (cycle, moves, groups, messages, problems), the todo script and quoting, with unit tests.
2. **Core reads**: `rebase_plan` with merges and `published`, `RebaseProgress` parsing, `RepoStatus.rebase`, with tests.
3. **Core writes (US1)**: `run_git` envs, `start_rebase`, `continue_rebase`, `abort_rebase`, `HeadMoved`, and the integration tests (FR-001, FR-004).
4. **UI, preparing (US1.1–2)**: tab, header, rows, action chip, drag, keys, message fields, notices, problem line, footer, the menu entry, window tests.
5. **UI, running and stopped (US1.3–4)**: the `Op`s, Done, the stopped view with Continue and Abort, reopening on a rebase in progress, the status bar, window tests.
6. **Polish**: the Deviations table in `spec.md`, `ARCHITECTURE.md`, and the walk through `quickstart.md` at 1440×900, compared with the design using the `shot` example.

## Deviations to record in `spec.md`

| Where | Design | Built | Why |
|---|---|---|---|
| Messages | No message field; reword note "stops to edit the message" | A Message field under a reword row or a squash group; the note reads "uses the message below" | FR-004: no editor, the message comes from the screen (research R3). |
| Legend | "`/` search" | Left out | Not in the spec's scope; the list is a few rows. |
| "Oldest first ▾" chip | A dropdown | A static label "Newest first" | See spec.md: drawn newest first since 2026-12-17; `coris_git` keeps git's todo order. |
| Stopped state | Not drawn | Header line with the stop and its reason, Continue and Abort in the footer | US1.4 needs it; the design shows only preparation. |
| Merges in range | Not drawn | A notice that merges are flattened | `--rebase-merges` is out of scope; git drops merges (research R1). |
| Start | Always shown enabled | Disabled with a reason for local changes, nothing to rebase, a melding first row, all dropped, or an empty message | git would refuse or fail halfway; refusing earlier changes nothing. |

## Complexity Tracking

There are no violations. The use of git's `sh` for the sequence editor and the `exec` amend lines is recorded under Platforms in the Constitution Check and in research R2.
