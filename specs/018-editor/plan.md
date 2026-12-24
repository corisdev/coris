# Implementation Plan: Editor

**Branch**: `feat/018-editor` | **Date**: 2026-12-12 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/018-editor/spec.md`

**Design reference**: `shoaldev/shoal-design` @ `caee77e` (`screens/Main.dc.html` center column, `screens/Dialogs.dc.html` Save changes, `screens/SettingsGeneral.dc.html`). Current with the design repository's `origin/main`.

## Summary

Milestone M2, part 1. Double-clicking a file in the Files tab opens it in a center tab backed by `gpui-component`'s code editor (rope buffer, tree-sitter, line numbers, undo). Everything that is not drawing lives in core crates and is tested without a window:

- `coris_project::doc`: `read_text` (size, binary and UTF-8 checks, BOM, line-ending and final-newline facts), `write_text` (atomic, keeps permissions), `DiskVersion` and `check_disk` (changed or deleted on disk), `SavedMark` (dirty test by length and hash), and `language_for(path)` (extension to language name).
- `coris_settings`: an `[editor]` table with `auto_save` and `confirm_close_unsaved`.
- `coris_workspace`: `Layout` gains the open tabs and the active one.
- `coris_ui`: an `Editors` entity (open documents, one `EditorState` each), center tabs for them, the path bar, the "Changed on disk" notice, the Save changes dialog next to the existing dialogs, auto save timers and quit handling. The sample file view and its hand-written highlighter in `chat.rs` are removed.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` (unchanged)

**Primary Dependencies**: No new crate. `gpui-kit`'s feature list grows from `tree-sitter` (JSON only) to the grammars below, because the default `tree-sitter` feature does not include Rust: `tree-sitter-rust`, `-toml`, `-markdown`, `-yaml`, `-bash`, `-python`, `-javascript`, `-typescript`, `-html`, `-css`, `-go`, `-c`, `-cpp` (R2). Hashing uses `std::hash` (`DefaultHasher`); atomic write uses `std::fs` and the existing `tempfile` only in tests.

**Storage**: The files themselves; open tabs inside the layout JSON already stored by `001` (contracts/core-api.md).

**Testing**: Unit tests in `coris_project` on temp directories (read, refuse, write, round-trip, disk checks); `coris_settings` and `coris_workspace` layout tests; `#[gpui_kit::test]` window tests for open, edit, dirty dot, save, close dialog, auto save and external change; manual walk in quickstart.md.

**Target Platform**: macOS and Linux desktop

**Project Type**: Desktop application, Cargo workspace; touches `crates/coris_project`, `crates/coris_settings`, `crates/coris_workspace`, `crates/coris_ui`, the root `Cargo.toml` and `docs/ARCHITECTURE.md`.

**Performance Goals**: SC-001 and SC-002 on 1 MiB. Dirty check is O(n) only when lengths match, so typing stays cheap (R4).

**Constraints**: No GPUI in core crates; no child process on open; file text never logged.

**Scale/Scope**: Tens of open tabs; files up to 5 MiB.

## Constitution Check

| Principle | Status |
|---|---|
| I. Core crates without GPUI | Pass: all file logic is in `coris_project`; `coris_ui` only renders and forwards. |
| II. Core logic tested | Pass: every function in contracts/core-api.md has a test task. |
| III. Untrusted repositories | Pass: opening a file reads that one file; no tree-sitter query or grammar comes from the repository. |
| IV. No credentials | Pass: file text is never logged; only paths and sizes. |
| V. Protocol types behind ours | Pass: no `notify`, `ignore` or editor type crosses a core API. |
| VI. Simplicity | Pass: no new crate or dependency; grammars are features of the existing dependency. A `Document` type in `coris_ui`, not a new crate. |

Re-checked after design: unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/018-editor/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   └── core-api.md
└── tasks.md             # /speckit-tasks
```

### Source Code

```text
crates/coris_project/src/doc.rs        # read_text, write_text, DiskVersion, check_disk, SavedMark, language_for
crates/coris_settings/src/lib.rs       # EditorSettings, AutoSave
crates/coris_workspace/src/lib.rs      # OpenTab, Layout.open_tabs, Layout.active_tab
crates/coris_ui/src/editor.rs          # Editors entity, OpenDoc, path bar, notice, auto save
crates/coris_ui/src/dialog.rs          # save_changes()
crates/coris_ui/src/chat.rs            # remove sample file view; render Editors for CenterTab::File
crates/coris_ui/src/files.rs           # double click / Enter emits FilesEvent::Open
crates/coris_ui/src/lib.rs             # CenterTab::File(DocId), wiring, quit hook, layout save/restore
Cargo.toml                             # gpui-kit grammar features
```

**Structure Decision**: the logic crate is `coris_project` (it already owns reading files and the watcher); no new crate.
