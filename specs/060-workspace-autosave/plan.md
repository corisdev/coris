# Implementation Plan: Workspace autosave

**Branch**: `feat/060-workspace-autosave` | **Date**: 2026-12-22 | **Spec**: [spec.md](./spec.md)

## Summary

A workspace with a file rewrites its `folders` on disk whenever a folder is added or removed, touching nothing else in the file. A window that gets a second folder without having a file becomes an **Untitled** workspace: Coris writes a normal workspace file under `<user data>/workspaces/`, so the existing key, layout, sessions, reopen-at-start and Workspace settings scope work without new tables. Closing its window asks Save / Don't save / Cancel with the design's three-choice dialog; so does replacing it in the same window. Save As carries its state to the chosen file and deletes the Untitled one. Any Untitled file left on disk is reopened at the next start without a path.

## Technical Context

**Language/Version**: Rust, toolchain pinned in `rust-toolchain.toml`

**Primary Dependencies**: `serde_json`, `rusqlite` 0.44 in `coris_workspace`; `gpui-kit` in `coris_ui`. No new dependency.

**Storage**: `*.coris-workspace` JSON files, some now in `<user data>/workspaces/`; the state database keeps its schema (version 8), rows are only copied or deleted.

**Testing**: `cargo test` — unit tests with tempdirs in `coris_workspace` (`file.rs`, `lib.rs`, `state.rs`), GPUI window tests in `coris_ui` (`workspace_actions.rs`, `editing.rs`, `startup.rs`, `windows.rs`).

**Target Platform**: macOS and Linux desktop; paths through `std::path`, user data directory from `coris_workspace::user_data_dir`.

**Project Type**: Desktop app (Cargo workspace).

**Performance Goals**: Adding or removing a folder writes one small JSON file on the interface thread; no visible pause (SC-005).

**Constraints**: Atomic writes (FR-002); no question at Quit (FR-006); opening an Untitled file runs nothing and trusts nothing.

**Scale/Scope**: 3 files in `coris_workspace`, about 6 in `coris_ui`, `docs/ARCHITECTURE.md`.

## Constitution Check

| Principle | Check | Status |
|---|---|---|
| I. Core crates do not depend on GPUI | Writing, naming, marking, copying and forgetting live in `coris_workspace`; `coris_ui` decides when to call them and shows the dialog. | Pass |
| II. Core logic is tested | Every row of `contracts/workspace-api.md` has a unit test; close dialog, title and Save As have window tests (R8). | Pass |
| III. Repository code is untrusted | The Untitled file is Coris's own, holds paths and settings only; trust stays in SQLite. | Pass |
| IV. No credentials | Not touched. | Pass |
| V. Protocol types stay inside wrappers | Not touched. | Pass |
| VI. Simplicity | No new crate, trait, table or dependency; one bool on `Workspace`; `copy_workspace` and `forget_workspace` have two uses each. | Pass |

Re-check after Phase 1: unchanged, pass. Complexity Tracking not needed.

## Project Structure

### Documentation (this feature)

```text
specs/060-workspace-autosave/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/workspace-api.md
├── checklists/requirements.md
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/coris_workspace/src/
├── file.rs              # shared atomic writer; write_folders; save_as reads settings/unknown keys from disk
├── lib.rs               # Workspace.untitled, name(), make_untitled, mark_untitled, is_unsaved
└── state.rs             # copy_workspace, forget_workspace

crates/coris_ui/src/
├── startup.rs           # open_path(path, untitled_dir); touch_recent skips Untitled; open_all reopens Untitled files
├── windows.rs           # passes the directory; Boot/AppState carries it
├── workspace_actions.rs # add/remove folder write; become Untitled; Save As carries state; question before replacing
├── editing.rs           # close question for Untitled; close_requested asks
└── files.rs, title_bar.rs  # title through Workspace::name() (no change expected)

docs/ARCHITECTURE.md     # Workspace section: rewrite on change, Untitled, start-up
```

**Structure Decision**: extend `coris_workspace` and the shell's existing workspace actions; no new module or crate.

## Design notes

1. **Core file writer** (`file.rs`): one private function for the folder list and one for the atomic write, shared by `save_as` and `write_folders` (R1, R7).
2. **Untitled** (`lib.rs`): `make_untitled(dir)`, `mark_untitled(dir)`, `is_unsaved()` (R2, R3).
3. **State** (`state.rs`): `copy_workspace` and `forget_workspace`, one transaction each (R5).
4. **Shell** (`workspace_actions.rs`): the old key, layout and sessions are saved *before* the folder is added; `sync_files` runs after the key has changed. `save_workspace_as` reports success, for the question's Save.
5. **Question** (`editing.rs`): `resolve_untitled(then)` ends both chains, close and replace (R6).
6. **Start-up** (`startup.rs`): Untitled files on disk are added to the windows to open (R9).
7. **Order of work**: core with its contract tests; US1, which can ship alone; then US2, US4 and US3. US3 comes last because its Save choice uses US4. US2 must not ship without US3 and US4: Untitled files would have no way to go away.
