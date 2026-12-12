# Implementation Plan: Git operations of the Git Graph

**Branch**: `feat/023-graph-git-operations` | **Date**: 2026-12-12 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/023-graph-git-operations/spec.md`, which depends on `005-git-graph` (table, commit menu, toolbar) and `021-source-control-review` (trust check, dialogs).

**Design reference**: `corisdev/coris-design` @ `26e4c8c`. The toolbar's Find and Fetch buttons come from `screens/SourceControl.dc.html`, and so does the commit menu. The alert levels come from `screens/Dialogs.dc.html`.

## Summary

This feature makes the faded commit-menu entries and the two toolbar buttons that `005` drew work.

- **`coris_git`**: `Repository` gains four writes, all run through the `git` program:
  - `create_tag` uses `git tag`, or `git tag -a -F -` when the tag has a message;
  - `merge_commit` uses `git merge --no-ff --no-edit`. A conflict is aborted, and a commit that is already merged is refused before anything runs;
  - `reset` uses `git reset --soft|--mixed|--hard`;
  - `fetch` uses `git fetch --all [--prune]`.

  It also gains three pure helpers, each with unit tests: `is_valid_tag_name`, `RepoStatus::discarded_by_hard_reset` (for FR-003) and `CommitInfo::matches` (for Find). `005`'s cherry-pick and revert abort gets a guard so that it never aborts an operation the user had already started (FR-002).
- **`coris_ui`**: Add Tag, Merge and Reset open new dialogs in `dialog.rs`, which are built on its frame with an `Info` level, inputs and radios. They then run new `Op`s through the git panel's `run`, which gives them the trust check, the busy state, the error dialog and the reload. A hard reset over local changes asks a second, destructive confirmation that names the count, taken from a fresh status read. Fetch is an `Op` with a `fetching` flag that the toolbar shows as a loader icon; its end emits `StatusChanged`, which rebuilds the walker. Find is a 32-high bar above the table that marks the loaded rows that match and steps through them with Enter and Shift+Enter.

## Technical Context

**Language/Version**: Rust, edition 2024, with the toolchain pinned in `rust-toolchain.toml` (unchanged).

**Primary Dependencies**: none new.
- The `git` program does the four writes.
- `git2` handles ancestry, state files and reference-name validation.
- `gpui_kit::component::{input, radio}` provide the dialog fields.

**Storage**: none. The Find query lives in the window for the session.

**Testing**:
- `coris_git` has unit tests for the three pure helpers, and integration tests in temporary repositories (`tests/operations.rs`) for tag, merge (clean, fast-forward possible, conflict aborted, already merged, unrelated local change kept, merge already in progress kept), reset (three modes), fetch (new commit, prune, bad remote), and the cherry-pick guard.
- `coris_ui` has `#[gpui_kit::test]` window tests for each dialog flow, the second confirmation of Hard, Fetch progress and reload, Find marks and keys, and the trust check before each operation.

**Target Platform**: macOS and Linux desktop.

**Project Type**: a desktop application in a Cargo workspace. This feature touches `crates/coris_git`, `crates/coris_ui` and `docs/ARCHITECTURE.md`.

**Performance Goals**:
- Fetch and the other writes run on the background executor, so the window never waits (FR-004).
- Find scans only the loaded rows (at most a few thousand `CommitInfo`) on each keystroke, which takes well under a frame.

**Constraints**:
- No GPUI or `git2` types in `coris_git`'s public API.
- `unsafe` is forbidden.
- Every write passes the trust check of `004` FR-019.
- A failed write leaves the repository as it was (FR-002).
- Credentials stay with the user's git helper and SSH agent.

**Scale/Scope**: four operations, one find bar, three dialogs; histories of 100,000+ commits are unaffected, because Find never walks beyond the loaded pages.

All Technical Context items are resolved; the decisions are in [research.md](./research.md).

## Constitution Check

| Principle | Status |
|---|---|
| I. Core crates without GPUI | Pass. The operations, the tag-name check, the hard-reset count and commit matching live in `coris_git`; the view holds the query and draws marks. |
| II. Core logic tested | Pass. Each new call has integration tests on real temporary repositories, and each pure helper has unit tests. |
| III. Untrusted repositories | Pass. All four operations are `Op`s of the git panel and pass the trust check before git runs. This includes Fetch, because `core.sshCommand`, credential helpers and the `reference-transaction` hook can come from the repository. The checks made before a call (ancestry, `MERGE_HEAD`) use `git2` and run nothing. |
| IV. No credentials | Pass. Fetch relies on the user's credential helper and SSH agent, and `GIT_TERMINAL_PROMPT=0` turns a missing credential into an error. Nothing is stored or logged beyond git's own output in the error dialog. |
| V. Library types behind ours | Pass. `ResetMode` and the new `GitError` variants are ours, and `git2` stays private. |
| VI. Simplicity | Pass. There is no new crate, trait or dependency. `Repository` gains methods as in `005` and `021`, and `SampleRepository` answers `Unsupported`. The dialogs extend `dialog.rs` and do not add a form framework. |

Re-checked after the Phase 1 design: unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/023-graph-git-operations/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── core-api.md        # coris_git additions
│   └── ui.md              # menu entries, dialogs, Fetch, Find
└── tasks.md               # /speckit-tasks
```

### Source Code

```text
crates/coris_git/src/lib.rs            # ResetMode, GitError::{InvalidTagName, AlreadyMerged, MergeConflict}, Repository additions, RepoStatus::discarded_by_hard_reset, CommitInfo::matches
crates/coris_git/src/branch.rs         # is_valid_tag_name beside is_valid_branch_name
crates/coris_git/src/repo.rs           # create_tag, merge_commit, reset, fetch; abort guard in pick_or_revert
crates/coris_git/tests/operations.rs   # integration tests
crates/coris_ui/src/dialog.rs          # Level::Info, add_tag, merge, reset
crates/coris_ui/src/git_panel.rs       # CommitOp::{Tag, Merge, Reset}, Op::{AddTag, Merge, Reset, Fetch}, run_fetch, RepoBlock.fetching, failure titles and messages
crates/coris_ui/src/graph_view.rs      # menu entries enabled, dialog wiring, Fetch and Find buttons, find bar, row marks, Cmd/Ctrl+F
crates/coris_ui/src/sample_repo.rs     # new trait methods answer Unsupported
crates/coris_ui/src/theme.rs           # GRAPH_FIND_HEIGHT
docs/ARCHITECTURE.md                   # commit graph: tag, merge, reset, fetch, find; context menu built
```

**Structure Decision**: there is no new module in `coris_git`. The four writes sit in `repo.rs` beside checkout, cherry-pick and revert. In the UI, the new dialogs go in `dialog.rs`, the find bar in `graph_view.rs`, and the operations in the git panel's `Op`, so they share its trust check and error handling.

## Phases

1. **Core helpers**: `ResetMode`, the error variants, `is_valid_tag_name`, `discarded_by_hard_reset` and `matches`, with unit tests.
2. **Core writes (US1, US2)**: `create_tag`, `merge_commit` with its abort and already-merged check, `reset`, `fetch`, and the `pick_or_revert` guard, with integration tests.
3. **UI, commit menu (US1)**: the new `Op`s, the `Info` level, the three dialogs, the second confirmation for Hard, the error titles, and window tests.
4. **UI, toolbar (US2)**: the Fetch button and the `fetching` flag; the Find button, bar, marks and keys; window tests.
5. **Polish**: the Deviations table in `spec.md`, `ARCHITECTURE.md`, and the walk through `quickstart.md` at 1440×900.

## Deviations to record in `spec.md`

| Where | Design | Built | Why |
|---|---|---|---|
| Add Tag, Merge, Reset dialogs | Not drawn; `Dialogs.dc.html` has only alert levels | The alert frame, with inputs (tag) and radios (reset); `Info` level for tag and merge | Same tokens as the designed dialogs. |
| Find | Only the button is drawn | A 32-high bar under the toolbar; matches among the loaded rows; "N of M+" while more history can load | The walk is paged; searching unloaded history would read every commit (research R5). |
| Fetch progress | Not drawn | A loader icon in place of the cloud, with the button inert | It is the smallest sign of progress that fits the icon button. |
| Merge | Not drawn | Always `--no-ff`, git's default message | Acceptance scenario 2 asks for a merge commit. |
| Keymap | `017` FR-008 lists the defaults | Adds "Find in Git Graph" (Ctrl F / Cmd F) | The design draws a Find button with no key. |
| Prune | "with prune as an option" | The core takes `prune`, and the button passes `false`, so git's `fetch.prune` config decides | `026-settings-git` owns the setting. |

## Complexity Tracking

There are no violations.
