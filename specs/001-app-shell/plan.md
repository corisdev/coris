# Implementation Plan: Workspace, Files tab and layered settings

**Branch**: `feat/001-app-shell` | **Date**: 2026-12-12 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/001-app-shell/spec.md`

**Design reference**: `corisdev/coris-design` @ `caee77e` (`screens/Main.dc.html` Files tab and
workspace chip, `screens/SettingsGeneral.dc.html` "Hide ignored files", `screens/Menus.dc.html`
for the look of the workspace menu, `screens/Notifications.dc.html` for the banner). Current with
the design repository's `origin/main`.

## Summary

Milestone M1: a folder opens and its tree can be browsed. The three stub core crates get their
real behavior, tested without a window, and the Files tab of `003-main-shell` switches from sample
data to them:

- `coris_project`: `read_dir` with ignore state (`ignore` 0.4), `FileTree` (lazy expansion,
  flattened rows, merge on re-read, symlink cycles) and a non-recursive `Watcher` over what is
  shown (`notify` 9, coalesced to 100 ms).
- `coris_workspace`: open, add, remove, save as for `.coris-workspace` files with relative paths;
  `StateStore` in SQLite (`rusqlite` 0.44, bundled) for recent workspaces, layouts and trusted
  folders.
- `coris_settings`: user, workspace and folder layers merged per key as TOML tables, user-only
  keys, reload on change keeping the last valid values, single-key writes with `toml_edit`.
- `coris_ui`: a `FilesPanel` entity drawing all folders in one `uniform_list`, git status letters
  read through `coris_git`, the workspace chip menu, a toast for duplicates and a window banner
  for settings errors; `crates/coris` passes `coris [path]` to the shell.

Other regions (sessions, chat, the Changes tab's repositories) keep their sample data; wiring the
git panel to the workspace stays task T051 of `004-git-panel`, now unblocked on the workspace
side.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` (unchanged)

**Primary Dependencies**: New, pinned in `[workspace.dependencies]` and added with their first use:
`ignore` 0.4 and `notify` 9 (`coris_project`), `rusqlite` 0.44 with `bundled` (`coris_workspace`),
`toml` 1 moved from dev to normal and `toml_edit` 0.25 (`coris_settings`,
`coris_workspace`), `serde_json` feature `preserve_order` (`coris_workspace`, `coris_settings`),
`futures` 0.3 for the watcher channel (`coris_ui`; already in the lock file through GPUI).
Existing: `gpui-kit` 0.13 (`uniform_list`, `DropdownMenu`, `push_notification`,
`prompt_for_paths`), `coris_git` (status reads), `tempfile` (tests).

**Storage**: Workspace files (JSON) and settings files (TOML) in the user's folders; SQLite
`state.sqlite3` in the user data directory (contracts/storage.md).

**Testing**: `cargo test --workspace`: unit tests in each core crate on temporary directories;
watcher tests with a 2 s timeout; window tests (`#[gpui_kit::test]`) for the Files tab and the
chip in `coris_ui`; manual walk in quickstart.md.

**Target Platform**: macOS and Linux desktop

**Project Type**: Desktop application, Cargo workspace; touches `crates/coris`,
`crates/coris_project`, `crates/coris_workspace`, `crates/coris_settings`, `crates/coris_ui`, the
root `Cargo.toml` and `docs/ARCHITECTURE.md`.

**Performance Goals**: SC-001 top level under 2 s on 100,000 files (only the top level is read,
R2); SC-002 10,000 entries under 500 ms and smooth scroll (`uniform_list`, R1); SC-003 changes
within 1 s (R5). Disk and SQLite work never runs on the UI thread except the state database's
small writes on quit.

**Constraints**: Core crates do not depend on GPUI (I); `notify`, `ignore`, `rusqlite` types stay
private (V); no process started by opening anything (III, SC-005); colors and sizes from
`theme.rs` only; no `unsafe`.

**Scale/Scope**: 3 core crates filled in (~1,500 lines with tests), 1 new view (`files.rs`),
changes to `title_bar.rs`, `right_sidebar.rs`, `lib.rs`, `crates/coris/src/main.rs`.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle | Check | Result |
|---|---|---|
| I. Core crates do not depend on GPUI | `coris_project`, `coris_workspace`, `coris_settings` gain `ignore`, `notify`, `rusqlite`, `toml`, `toml_edit` only. The watcher delivers through a plain callback, so no async runtime enters a core crate (R5). | Pass |
| II. Core logic is tested | Listing, order, ignore, symlinks, tree rows and merge, watcher, workspace file, state store, layers, user-only keys, writes: each has unit tests on temporary directories (SC-006). Files and chip interactions have window tests. | Pass |
| III. Repository code is untrusted | Opening reads directories, ignore files, the workspace file and `.coris/settings.toml`; nothing is executed, and git status is read through libgit2 (R13). Trust is kept in user data where neither a repository nor a copied dotfile can set it (R10). | Pass |
| IV. Holds no credentials | Nothing here touches credentials. | Pass |
| V. External protocols behind own types | Public APIs use `Entry`, `FsEvent`, `TreeRow`, `Workspace`, `Layout`, `Settings`; `toml` appears as Coris's own settings format (contracts/core-api.md). | Pass |
| VI. Simplicity | No new crate. The unused `FileSystem` trait is removed rather than given a fake second implementation (R14). No `dirs` or argument-parser crate (R9, R11). Each dependency arrives with its first use. | Pass |
| Quality gates | fmt, clippy `-D warnings`, test. | Required by tasks |
| Workflow | On `feat/001-app-shell` (CONTRIBUTING.md, Branches). `docs/ARCHITECTURE.md`: M1 row reworded to the design (done with the spec), dependency table marks `notify`, `ignore`, `rusqlite` in use and adds `toml_edit` and `futures`; the Workspace section says where trust is kept. | Pass |

Post-design re-check (after research, data model and contracts): no new crate or trait, no
external type in a public API except `toml` as Coris's own format, nothing executed on open. All
gates pass.

## Project Structure

### Documentation (this feature)

```text
specs/001-app-shell/
├── spec.md
├── plan.md              # This file
├── research.md          # Phase 0: R1–R14
├── data-model.md        # Phase 1
├── quickstart.md        # Phase 1
├── contracts/
│   ├── core-api.md      # coris_project, coris_workspace, coris_settings APIs
│   ├── storage.md       # workspace file, settings files, SQLite schema
│   └── ui-files.md      # element ids and effects of Files and the workspace chip
└── tasks.md             # Phase 2 (/speckit-tasks), not created here
```

### Source Code (repository root)

```text
Cargo.toml                        # [workspace.dependencies]: ignore, notify, rusqlite, toml_edit, futures, coris_project, coris_workspace
crates/coris/src/main.rs          # coris [path] → coris_ui::run(Some(path))
crates/coris_project/
├── Cargo.toml                    # ignore, notify; dev: tempfile
└── src/
    ├── lib.rs                    # Entry, EntryKind, ProjectError, re-exports
    ├── read.rs                   # read_dir: kinds, symlink targets, order
    ├── ignore_rules.rs           # IgnoreRules (R3)
    ├── tree.rs                   # FileTree, DirState, TreeRow (R1, R2, R4)
    └── watch.rs                  # Watcher, FsEvent (R5)
crates/coris_workspace/
├── Cargo.toml                    # coris_settings, rusqlite, toml, serde_json; dev: tempfile
└── src/
    ├── lib.rs                    # Workspace, Project, WorkspaceKey, errors
    ├── file.rs                   # WorkspaceFile read and save_as, relative paths
    ├── paths.rs                  # user_data_dir, user_config_dir (R9)
    └── state.rs                  # StateStore: recent, layout, trusted_folder (R9, R10)
crates/coris_settings/
├── Cargo.toml                    # toml, toml_edit, serde_json; dev: tempfile
└── src/
    ├── lib.rs                    # Settings schema (+ files, startup), USER_ONLY
    ├── layers.rs                 # Layer, merge, SettingsStore resolve and reload (R6)
    └── write.rs                  # single-key writes (R7)
crates/coris_ui/
├── Cargo.toml                    # + coris_project, coris_workspace, coris_settings, futures
└── src/
    ├── lib.rs                    # Shell owns the Workspace, SettingsStore, StateStore, Watcher; run(path)
    ├── files.rs                  # FilesPanel entity: rows, expand, select, git letters (new)
    ├── right_sidebar.rs          # Files tab renders FilesPanel
    ├── title_bar.rs              # workspace chip text and menu
    ├── banner.rs                 # window banner, unless 013-dialogs lands first (new)
    └── sample.rs                 # FOLDERS stays for sessions only
docs/ARCHITECTURE.md              # dependency table, trust location
```

**Structure Decision**: The Files tab becomes its own GPUI entity (`FilesPanel`) for the same reason
`GitPanel` did: it owns per-folder `FileTree`s, selection, pending reads and git letters, which the
`Shell` should not carry. The `Shell` owns the workspace-wide pieces (workspace, settings, state,
watcher) and passes events to the panel. Everything that can be decided without a window lives in
the core crates.

## Delivery order

1. `coris_settings` (no dependency on the others), then `coris_project`, then `coris_workspace`
   (uses settings for the workspace layer). Each lands with its tests.
2. `coris_ui`: `coris [path]` and FilesPanel for a single folder (User Story 1, the MVP and the
   milestone's "done when").
3. Workspace chip menu, add and remove, save as, recent (User Story 2).
4. Layout save and restore (User Story 3).
5. Settings reload, banner, LSP chip from resolved settings (User Story 4).

## Complexity Tracking

No constitution violations to justify.
