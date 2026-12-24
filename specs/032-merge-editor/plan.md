# Implementation Plan: Merge editor

**Branch**: `feat/032-merge-editor` | **Date**: 2026-12-14 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/032-merge-editor/spec.md`; its two open questions were
settled on 2026-12-14 (reopen from the saved file; the agent works on a read-only fork).

**Design reference**: `shoaldev/shoal-design` @ `dae88b2`. Screens: `MergeEditor.dc.html`,
`SourceControl.dc.html` (the Resolve entry point), `EditorDetails.dc.html` (drag handles, blame).

## Summary

`coris_git` gains a merge module: it reads the index's three stages and the operation's names (R2),
computes the chunks of a three-way merge from two `git2` line diffs (R1), and keeps the Result with
one decision per conflict, its own undo history, markers for Save and the agent's prompt and reply
(R3–R5, R7, R10). `coris_ui` gains a merge tab: four `EditorState` panes with decorations, spacers,
folds and scroll sync (R6), opened from the git panel's Resolve and row click (R9), closed through
the save flow (R8), and completed by writing and `git add` through the CLI (R7). The agent button
forks the file's session read only, as the side chat does (R10).

## Technical Context

**Language/Version**: Rust, edition 2024, the toolchain pinned in `rust-toolchain.toml` (unchanged).

**Primary Dependencies**: no new dependency. `git2` 0.21 (`Patch::from_buffers`, index conflicts),
`gpui-kit` 0.13 (editor spacers, folds, decorations, overview ruler).

**Storage**: none; view state is not saved (spec Key Entities).

**Testing**: `coris_git` unit tests and temporary-repository tests against real `git merge`;
`coris_ui` window tests (SC-003).

**Target Platform**: macOS and Linux (Windows not made harder: line endings kept per Current).

**Project Type**: desktop application in a Cargo workspace; touches `coris_git`, `coris_agent`
(none expected beyond reuse), `coris_ui`, `docs/ARCHITECTURE.md`.

**Performance Goals**: SC-004: 5,000 lines with 20 conflicts open in under 300 ms (the merge is two
diffs; the read runs on the background executor).

**Constraints**: FR-009 and `CLAUDE.md` (writes through the `git` CLI), FR-011 (opening runs
nothing), constitution III (the agent's requests still ask), SC-005 (only Save and Complete write).

**Scale/Scope**: one core module (~800 lines with tests), one UI module for the tab, hooks in the
shell, git panel, tab bar, status bar.

## Constitution Check

| Principle | Check |
|---|---|
| I. Core crates do not depend on GPUI | Pass: chunks, decisions, Result, undo, markers, prompt and reply in `coris_git::merge`; the view forwards. |
| II. Core logic is tested | Pass: R12. |
| III. Repository code is untrusted | Pass: opening only reads; `git add` runs on Complete Merge as a terminal would; the agent's fork is read only and asks. |
| IV. No credentials | Pass. |
| V. Protocol types stay inside | Pass: `git2` types stay in `coris_git`; the agent reuse goes through `AgentProcess`. |
| VI. Simplicity | Pass: no new crate, trait or dependency; panes reuse the editor (R6). |

Re-checked after Phase 1: unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/032-merge-editor/
├── spec.md
├── plan.md              # this file
├── research.md          # R1–R12
├── data-model.md
├── quickstart.md
├── contracts/
│   └── ui.md            # ids, dialogs, status bar
└── tasks.md
```

### Source Code (repository root)

```text
crates/coris_git/src/
├── merge.rs             # chunks, MergeDoc, decisions, undo, markers, reopen, agent prompt/reply + tests
├── lib.rs               # MergeFile, MergeOperation, ConflictKind, GitError::Unmergeable, Repository::merge_file
└── repo.rs              # merge_file: index stages, operation names; tests in a temporary repository

crates/coris_ui/src/
├── merge_view.rs        # Merges, MergeTab, the panes, toolbar, actions, dialogs + window tests
├── lib.rs               # CenterTab::Merge, Shell.merges, OpenMerge subscription
├── editor.rs, groups_view.rs  # the tab in the tab bar and its body
├── editing.rs           # close flow for merge tabs
├── git_panel.rs         # a Merge Changes row click opens the tab
├── dialog.rs            # merge variants of the save and complete dialogs
├── agent_sessions/side_chat.rs  # resolve_with_agent on a hidden read-only fork
├── status_bar (in lib.rs)  # conflict count and merging text
└── theme.rs             # merge tints and sizes
```

**Structure Decision**: one core module and one view module, following `rebase.rs`/`rebase_view.rs`.

## Complexity Tracking

None.
