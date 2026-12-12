# Implementation Plan: Stashes and tags in the Git Graph

**Branch**: `feat/024-graph-stashes-tags` | **Date**: 2026-12-12 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/024-graph-stashes-tags/spec.md`, which depends on `005-git-graph` (walker, lanes, toolbar, commit menu) and builds on `023-graph-git-operations` (the `Op`s of the git panel, the dialogs, Find).

**Design reference**: `corisdev/coris-design` @ `26e4c8c`. The toolbar chips and lists, the filter field, the stash row and the stash menu come from `screens/SourceControl.dc.html`. The Changes tab without the Repositories section comes from `screens/Main.dc.html`.

## Summary

Stashes and tags move from the Repositories section of the Changes tab into the Git Graph.

- **`coris_git`**:
  - `refs(Stash)` and `refs(Tag)` now carry the commit each entry points to, the stash's base and whether it holds untracked files, and a description (the stash message, or the tag annotation or commit summary).
  - `Repository::graph` takes `GraphOptions` (filter, remotes, stashes, tags). The walker inserts each stash right above its base as a row whose only parent is the base, on a grey lane from `LaneState::push_stash`, and leaves tag labels out when tags are off.
  - Four writes, run through the `git` program after a reflog check that the stash index still names the same commit: `apply_stash`, `pop_stash`, `drop_stash` and `branch_from_stash`. A conflict is told apart from a refusal by reading the index, and it returns `StashApplied::Conflicts` with the stash kept (FR-002).
- **`coris_ui`**:
  - The toolbar gains Stashes and Tags chips with counts. All four chips open one list frame: a focused filter field, a heading that reads "N" or "N of M", rows with a name, a description and an age, "No matches", and a hint.
  - Clicking a stash or tag reveals its commit. That loads pages up to it when needed, and falls back to Show All when the branch filter hides it.
  - Stash rows draw a hollow grey dot and a `stash@{n}` chip, and their right-click menu offers Apply, Pop, Drop (confirmed), Create Branch from Stash (the branch picker) and the two copies, as new `Op`s of the git panel.
  - The Repositories section (`git_refs.rs`) is deleted, and Changes fills the panel.
  - The stash menu has no id line, as the commit menu has none since `afbc994` (a fix on `main`).

## Technical Context

**Language/Version**: Rust, edition 2024, with the toolchain pinned in `rust-toolchain.toml` (unchanged).

**Primary Dependencies**: none new.
- `git2` reads the lists, the stash reflog and the walk.
- The `git` program does the four writes.
- `gpui_kit::component::input` provides the filter field.

**Storage**: none. `show_stashes` and `show_tags` are fields set to `true` until `026-settings-git` stores them.

**Testing**:
- `coris_git` has unit tests for `push_stash`. Integration tests in temporary repositories cover the lists (`tests/graph.rs`), the stash rows in the walk, and the four writes with clean, conflicting, refused and stale cases (`tests/stash.rs`).
- `coris_ui` has `#[gpui_kit::test]` window tests for the chips, the filter, the reveal (loaded, beyond the first page, outside the filter), the stash menu and ops with the trust check, and the Changes tab without the section. A unit test covers `list_matches`.

**Target Platform**: macOS and Linux desktop.

**Project Type**: a desktop application in a Cargo workspace. This feature touches `crates/coris_git`, `crates/coris_ui` and `docs/ARCHITECTURE.md`.

**Performance Goals**:
- The lists are read on the background executor together with the walker.
- Inserting stashes costs one lookup of each base in the id list.
- A reveal far down the history reads pages on the background executor, so the window stays responsive with 100,000 commits.
- Filtering a list of a few thousand tags on each keystroke stays well under a frame.

**Constraints**:
- No GPUI or `git2` types in `coris_git`'s public API.
- `unsafe` is forbidden.
- Every write passes the trust check of `004` FR-019.
- A refused write changes nothing.
- A conflict keeps the stash (FR-002).
- A stale stash index never acts on another stash.

**Scale/Scope**: two new chips, one list frame shared by four chips, one new row kind, four stash operations, and one section removed.

All Technical Context items are resolved; the decisions are in [research.md](./research.md).

## Constitution Check

| Principle | Status |
|---|---|
| I. Core crates without GPUI | Pass. Listing, the stash rows and lanes, the reflog check and the conflict detection live in `coris_git`. The view keeps the filter query and draws. |
| II. Core logic tested | Pass. Each new read and write has integration tests on real temporary repositories; `push_stash` and `list_matches` have unit tests. |
| III. Untrusted repositories | Pass. The four writes are `Op`s of the git panel and pass the trust check before git runs (`git stash branch` runs `post-checkout`). The lists, the walk and the reflog check use `git2` and run nothing. |
| IV. No credentials | Pass. Nothing here talks to a remote. |
| V. Library types behind ours | Pass. `StashRef`, `StashApplied`, `StashMark`, `GraphOptions` and `GitError::StashMoved` are ours, and `git2` stays private. |
| VI. Simplicity | Pass. No new crate, trait or dependency. `RefDetail` is extended instead of adding a second listing. One list frame serves the four chips, and the module `git_refs.rs` is removed. |

Re-checked after the Phase 1 design: unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/024-graph-stashes-tags/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── core-api.md        # coris_git additions
│   └── ui.md              # toolbar lists, stash row and menu, Changes tab
└── tasks.md               # /speckit-tasks
```

### Source Code

```text
crates/coris_git/src/lib.rs            # RefDetail fields, GraphOptions, StashMark, GraphRow.stash, StashRef, StashApplied, GitError::StashMoved, Repository changes
crates/coris_git/src/refs.rs           # stash commit, base, untracked; tag commit and message
crates/coris_git/src/graph.rs          # GraphOptions, stash insertion, stash rows, tag labels switch, position()
crates/coris_git/src/lanes.rs          # STASH_COLOR, push_stash, unit tests
crates/coris_git/src/repo.rs           # graph(options); apply_stash, pop_stash, drop_stash, branch_from_stash; reflog check; conflict detection
crates/coris_git/tests/graph.rs        # lists and stash rows
crates/coris_git/tests/stash.rs        # the four writes
crates/coris_ui/src/graph_view.rs      # chips, list frame and filter, reveal, stash row drawing, stash menu, details note, show_stashes and show_tags
crates/coris_ui/src/git_panel.rs       # Op::{ApplyStash, PopStash, DropStash, StashBranch}, conflict warning, failure titles; refs always branches; Repositories fields removed
crates/coris_ui/src/git_refs.rs        # deleted
crates/coris_ui/src/lib.rs             # drop `mod git_refs`
crates/coris_ui/src/branch_picker.rs   # name step with a stash as target
crates/coris_ui/src/sample_repo.rs     # graph(options); new writes answer Unsupported
crates/coris_ui/src/theme.rs           # list widths, filter field tokens, stash lane color
docs/ARCHITECTURE.md                   # commit graph: stashes and tags; source control: no Repositories section
```

**Structure Decision**: no new module in `coris_git`. The lists stay in `refs.rs`, the rows in `graph.rs` and `lanes.rs`, and the writes in `repo.rs` beside `stash`. In the UI the lists and stash rows go in `graph_view.rs`, and the operations go in the git panel's `Op`, so they share its trust check, busy state and error handling.

## Phases

1. **Core reads**: the `RefDetail` fields, `GraphOptions`, `STASH_COLOR` and `push_stash`, stash insertion, `position`, and the tags switch, with unit and integration tests.
2. **Core writes (US2)**: `StashRef`, the reflog check, the four writes, conflict detection and `StashMoved`, with integration tests.
3. **UI, toolbar lists (US1)**: the list frame, filter, heading, hints and chips; the Repo and Branches lists moved to it; reveal; window tests.
4. **UI, stash rows (US2)**: drawing, the details note, the menu, the `Op`s, the Drop dialog, Create Branch from Stash, the copies, the conflict warning, and window tests.
5. **Remove the Repositories section (FR-003)**: delete `git_refs.rs` and the `GitPanel` fields; Changes fills the height; update the tests.
6. **Polish**: the Deviations table in `spec.md`, `ARCHITECTURE.md`, and the walk through `quickstart.md` at 1440×900, compared with the design using the `shot` example.

## Deviations to record in `spec.md`

| Where | Design | Built | Why |
|---|---|---|---|
| Tags hint | "right-click a tag to delete or push it" | "Click a tag to jump to its commit. Right-click a commit to add a tag." | Pushing tags is out of scope, and deleting a tag is not in this spec. |
| Repo list | The age column shows the language (Rust, TypeScript) | Empty | Coris detects no project language; the design's values are sample data. |
| Stash details | "Stash · untracked files not included." | "included" or "not included"; the files list only tracked changes | Untracked files sit in the stash's third commit (research R8). |
| Apply and Pop | Labels end in "…" | They run at once; only Drop asks | Same as Checkout… in `005`; the spec asks a confirmation for Drop only. |
| Stash placement | `stash@{0}` at the top | Right above its base | It is the top when the stash was made on HEAD; otherwise it stays next to its base (research R2). |
| Commit and stash menus | The full id (`menuHash`) heads the menu | No id line; the menu starts with its first entry | Asked by the user (2026-12-12), and the commit menu was fixed in `afbc994`; the id is in the details row and in Copy … Hash. |
| Branches hint | "Tick the branches to draw. “Show All” draws…" | Starts at "“Show All” draws…" | The filter picks one branch (`005`); there are no ticks. |
| Remotes | Removed with the Repositories section | Remote branches in the Branches list; remote management not shown until `026-settings-git` | FR-003 moves it to Settings → Git. |

## Complexity Tracking

There are no violations.
