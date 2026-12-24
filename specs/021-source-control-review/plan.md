# Implementation Plan: Diff view, hunk staging and branches

**Branch**: `feat/021-source-control-review` | **Date**: 2026-12-12 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/021-source-control-review/spec.md`

**Design reference**: `shoaldev/shoal-design` @ `fc62caf` (`screens/SourceControl.dc.html` diff pane, `screens/Main.dc.html` Changes tab, `screens/Dialogs.dc.html`). Current with the design repository's `origin/main`.

## Summary

The rest of milestone M4. `004-git-panel` shows real repositories; this feature lets the user read a change, accept it hunk by hunk, and move between branches.

- `coris_git`: `diff(path, side)` reads one file's diff with `git2` into our own `FileDiff` / `Hunk` / `DiffLine` types (no `git2` type leaks, constitution V), with the old and new full texts for highlighting. `hunk_patch` turns one hunk back into a patch; `stage_hunk`, `unstage_hunk` and `discard_hunk` feed it to `git apply` (`--cached`, `--cached --reverse`, `--reverse`) on stdin. `branch_choices` lists local and remote branches for the picker; `switch`, `create_branch` run `git switch`, and a refused switch comes back as `GitError::WouldOverwrite(files)` so the UI can offer the four choices; `stash_and_switch`, `migrate_and_switch` and `force_switch` implement them. `is_valid_branch_name` checks names without running anything.
- `coris_ui`: `CenterTab::Diff(DiffId)` and a `Diffs` entity (open diff tabs, like `Editors`); `diff_view.rs` draws Unified and Split with a `uniform_list` of 21 high rows, line tints, line numbers and syntax colors from the editor's highlighter, and the hover actions on each hunk header; `branch_picker.rs` is the popup with filter field, create entries and branch rows; `dialog.rs` gains the switch dialog. The git panel's row click opens the diff, View Changes / View Staged Changes are enabled, and the header's branch button opens the picker.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` (unchanged)

**Primary Dependencies**: none new. `git2` 0.21 (already in `coris_git`) for reading diffs and branches; the `git` program for every write (`004` research R2); `gpui-component`'s `SyntaxHighlighter` and the One Dark Pro theme already used by the editor (`018`); `coris_project::doc::language_for` for the language of a path.

**Storage**: None. The Unified/Split choice lives in the window for the session (spec US1 scenario 7); diff tabs are not saved in the layout.

**Testing**: `coris_git` integration tests in temporary repositories (`tempfile`, as in `004`): diffs of modified, added, deleted, untracked, renamed, binary and no-newline files; staging, unstaging and discarding the first of two hunks leaves the second; `hunk_patch` round trips; switch, track a remote branch, create, create from, refused switch reports the files, stash/migrate/force. `#[gpui_kit::test]` window tests for the diff tab (open from a row, modes, hunk hover actions, update after a write), the picker (filter, keys, create) and the switch dialog. Manual walk in quickstart.md.

**Target Platform**: macOS and Linux desktop

**Project Type**: Desktop application, Cargo workspace; touches `crates/coris_git`, `crates/coris_ui`, `docs/ARCHITECTURE.md` and the `005` and `004` specs' cross references.

**Performance Goals**: a 5,000-line diff in under 1 s and smooth scrolling (SC-003): the diff is read and highlighted on the background executor, rows are drawn by `uniform_list`; status and diff reload within 1 s of a write or a change on disk (SC-005, FR-005).

**Constraints**: No GPUI and no `git2` types in `coris_git`'s public API; `unsafe` forbidden; reads never run repository code (FR-015: `git2` runs no external filter drivers or hooks); every write passes the trust check of `004` FR-019.

**Scale/Scope**: Files up to tens of thousands of lines; repositories with hundreds of branches (the picker filters in memory).

## Constitution Check

| Principle | Status |
|---|---|
| I. Core crates without GPUI | Pass: diff model, patch building, branch listing and every git call are in `coris_git`; `coris_ui` draws and forwards. |
| II. Core logic tested | Pass: every function of contracts/core-api.md has integration tests against real temporary repositories (R9). |
| III. Untrusted repositories | Pass: diffs and branch lists are read with `git2`, which runs no hooks and no external filters (R1); hunk writes, switch and create run `git` only after the trust check of `004` FR-019 (FR-012). |
| IV. No credentials | Pass: nothing here talks to a remote; remote branches come from the last fetch. |
| V. Library types behind ours | Pass: `FileDiff`, `Hunk`, `DiffLine`, `DiffSide`, `BranchChoice`, `SwitchOutcome` are ours; `git2::Patch`, `DiffHunk` stay private. |
| VI. Simplicity | Pass: no new crate, trait or dependency. The `Repository` trait of `004` gains methods rather than a second trait; `SampleRepository` (tests only) implements the new methods with `Unsupported` where tests do not need them (R10). |

Re-checked after design: unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/021-source-control-review/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── core-api.md        # coris_git additions
│   └── ui.md              # diff tab, hunk actions, branch picker, switch dialog
└── tasks.md               # /speckit-tasks
```

### Source Code

```text
crates/coris_git/src/lib.rs           # DiffSide, FileDiff, Hunk, DiffLine, LineKind, BranchChoice, GitError::WouldOverwrite/InvalidName/Unsupported; Repository trait additions
crates/coris_git/src/diff.rs          # diff(): git2 → FileDiff; hunk_patch()
crates/coris_git/src/branch.rs        # branch_choices(), is_valid_branch_name(), parse of the refused-switch file list
crates/coris_git/src/repo.rs          # stage_hunk, unstage_hunk, discard_hunk, switch, create_branch, stash_and_switch, migrate_and_switch, force_switch
crates/coris_git/tests/diff.rs        # diff and hunk integration tests
crates/coris_git/tests/branch.rs      # branch integration tests
crates/coris_ui/src/diff_view.rs      # Diffs entity, DiffTab, Unified/Split rendering, hunk hover actions, highlighting
crates/coris_ui/src/branch_picker.rs  # the picker popup
crates/coris_ui/src/dialog.rs         # switch_refused() dialog, discard_hunk() destructive dialog
crates/coris_ui/src/git_panel.rs      # row click → OpenDiff event; View Changes / View Staged; branch button → OpenBranchPicker; hunk ops through run()
crates/coris_ui/src/chat.rs           # diff tabs in the center tab bar and body
crates/coris_ui/src/lib.rs            # CenterTab::Diff, Shell.diffs, picker state, event wiring, watcher → diffs
crates/coris_ui/src/sample_repo.rs    # new trait methods (tests only)
crates/coris_ui/src/theme.rs          # DIFF_HEADER_HEIGHT 36, SPLIT_HEADER_HEIGHT 28, LINE_NUMBER_WIDTH 34, picker sizes
docs/ARCHITECTURE.md                  # M4 done
specs/004-git-panel/spec.md           # Clarifications: the row click now opens the diff (021)
```

**Structure Decision**: no new crate. `coris_git` already owns diff and branches in `docs/ARCHITECTURE.md`; the UI adds two modules beside `git_panel.rs`, as `018` did with `editor.rs`/`editing.rs`.

## Phases

1. **Core, diff (US1)**: types, `diff()` for both sides, untracked/added/deleted/renamed/binary/no-newline, tests.
2. **Core, hunks (US2)**: `hunk_patch`, `stage_hunk`, `unstage_hunk`, `discard_hunk`, tests with two hunks.
3. **Core, branches (US3)**: `branch_choices`, name check, `switch` (local, remote DWIM), `create_branch`, refused switch, stash/migrate/force, tests.
4. **UI, diff tab (MVP)**: `CenterTab::Diff`, `Diffs`, row click, Unified, then Split, highlighting, reload on watcher, View Changes / View Staged.
5. **UI, hunk actions**: hover actions on hunk headers, discard dialog, trust check, error dialog.
6. **UI, branches**: picker, create, switch dialog, header and status bar refresh.
7. **Polish**: Deviations, ARCHITECTURE M4 done, `004` clarification note, quickstart walk.

## Complexity Tracking

No violations.
