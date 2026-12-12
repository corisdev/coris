---

description: "Task list for the workspace, Files tab and layered settings (M1)"
---

# Tasks: Workspace, Files tab and layered settings

**Input**: Design documents from `specs/001-app-shell/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/core-api.md,
contracts/storage.md, contracts/ui-files.md, quickstart.md

**Tests**: Requested. Constitution II requires a test for every core behavior, and SC-006 lists
the core tests. Core tests are unit tests next to the code in each core crate, on temporary
directories (`tempfile`); window tests sit in `crates/coris_ui/src/files.rs` and
`crates/coris_ui/src/title_bar.rs`, next to the existing ones in `lib.rs`.

**Organization**: One phase per user story, in the spec's order. Signatures are in
[contracts/core-api.md](./contracts/core-api.md), file formats and the SQLite schema in
[contracts/storage.md](./contracts/storage.md), element ids and texts in
[contracts/ui-files.md](./contracts/ui-files.md), types and rules in [data-model.md](./data-model.md),
decisions in [research.md](./research.md) (R1–R14).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1 to US4 from spec.md

## Starting state

`coris_project`, `coris_workspace` and `coris_settings` hold types only (`Entry`, `FileSystem`,
`Workspace`, `WorkspaceFile`, `Settings` with `lsp`). The Files tab in
`crates/coris_ui/src/right_sidebar.rs` and the workspace chip in `crates/coris_ui/src/title_bar.rs`
draw `sample::FOLDERS`. `crates/coris/src/main.rs` calls `coris_ui::run()`. Work happens on
`feat/001-app-shell`, based on `main` (CONTRIBUTING.md, Branches).

---

## Phase 1: Setup

**Purpose**: Dependencies and module files

- [X] T001 On `feat/001-app-shell`, run `git config core.hooksPath .githooks` once so commit subjects are checked, and confirm `cargo test --workspace` passes before any change
- [X] T002 Add `coris_project = { path = "crates/coris_project" }` and `coris_workspace = { path = "crates/coris_workspace" }` to `[workspace.dependencies]` in `Cargo.toml`; give `serde_json` the `preserve_order` feature there (research R7). Each third-party crate (`ignore`, `notify`, `rusqlite`, `toml_edit`, `futures`) is added to `[workspace.dependencies]` by the task that first uses it (constitution VI)
- [X] T003 [P] Declare empty modules `layers` and `write` in `crates/coris_settings/src/lib.rs`; `read`, `ignore_rules`, `tree` and `watch` in `crates/coris_project/src/lib.rs`; `file`, `paths` and `state` in `crates/coris_workspace/src/lib.rs`; `cargo build --workspace` passes

---

## Phase 2: Foundational (settings layers, listing, tree, workspace model)

**Purpose**: The core pieces every story reads: resolved settings (Files needs `files.hide_ignored`), directory listing with ignore state, the tree model, and the workspace model

**⚠️ CRITICAL**: All user story phases depend on this phase

### Settings

- [X] T004 In `crates/coris_settings/Cargo.toml`, move `toml` from dev to normal dependencies and add `serde_json`; in `crates/coris_settings/src/lib.rs`, add `files.hide_ignored` and `startup.open` to `Settings` with the defaults of data-model.md `Settings` (`FilesSettings.hide_ignored` = `true`, `StartupSettings.open` = `Last`, serialized `"last"` / `"welcome"`), and `pub const USER_ONLY: &[&str] = &["startup"]`; update the module comment (layers now loaded here). Unit tests: an empty file gives both defaults; `open = "welcome"` parses; an unknown value fails to parse
- [X] T005 Write unit tests in `crates/coris_settings/src/layers.rs` for the merge (research R6): a key only in user applies; user, workspace and project all set → project wins for that project and workspace wins for another (User Story 4, scenarios 1 and 2); nested tables merge per key, not per table; a `startup.open` set in the workspace or project layer is ignored (scenario 5); missing files give defaults. They fail before T006
- [X] T006 Implement `Layer`, `LayerError` and `SettingsStore::{new, set_workspace, add_project, remove_project, resolve, errors, watched_files}` in `crates/coris_settings/src/layers.rs` per contracts/core-api.md and data-model.md `Layer.table` (last valid content), `Layer.error`; folder layer file is `<root>/.coris/settings.toml`; T005 passes

### Listing and ignore rules

- [X] T007 Add `ignore = "0.4"` to `[workspace.dependencies]` in `Cargo.toml` and to `crates/coris_project/Cargo.toml`, with `tempfile` as a dev dependency; in `crates/coris_project/src/lib.rs`, remove the `FileSystem` trait and its test (research R14), replace `Entry` with data-model.md `Entry` (`Entry.name`, `Entry.kind`, `Entry.target`, `Entry.ignored`), replace `FsEvent` with `DirChanged` / `Error`, and add `ProjectError::Watch`; update the module comment
- [X] T008 [P] Write unit tests in `crates/coris_project/src/ignore_rules.rs` on temporary directories: a root `.gitignore` with `target/` ignores `target` (dir) but not a file named `target`; a nested `.gitignore` applies only below its directory; a deeper `!keep.log` whitelists over a parent `*.log`; `.git/info/exclude` applies; rules apply in a folder that is not a git repository; `invalidate` picks up an edited `.gitignore`. They fail before T009
- [X] T009 Implement `IgnoreRules::{new, is_ignored, invalidate}` in `crates/coris_project/src/ignore_rules.rs` (research R3: lazy `Gitignore` per directory, `.git/info/exclude`, global excludes via `GitignoreBuilder::build_global`, deepest opinion wins); T008 passes
- [X] T010 [P] Write unit tests in `crates/coris_project/src/read.rs`: order of data-model.md `Entry` (directories and symlinks to directories first, case-insensitive names, ties by exact name, `B` / `a` / `b` cases); `.git` never listed; a symlink reports `Entry.target` as `File` or `Directory`, and `None` when broken; `Entry.ignored` set from the rules; an unreadable directory (`chmod 000`, skipped when running as root) returns `ProjectError::Io`; an `#[ignore]` timing test lists a directory of 10,000 files in under 500 ms in release (`cargo test --release -- --ignored`, SC-002). They fail before T011
- [X] T011 Implement `read_dir(root, dir, rules)` in `crates/coris_project/src/read.rs` (research R2, R4: reads only `dir`, follows a symlink only to read its target's kind, starts no process); `dir` outside `root` returns `ProjectError::OutsideProject`; T010 passes

### Tree model

- [X] T012 [P] Write unit tests in `crates/coris_project/src/tree.rs`: a new tree has the root expanded and `Unread` (data-model.md `DirState`); `expand` returns true only for `Unread` directories and moves them to `Loading`; `rows` is depth-first with `TreeRow.depth` 1 for root children; `collapse` hides children but keeps them loaded; `rows(true)` leaves out `TreeRow.ignored` entries, `rows(false)` keeps them flagged; a failed read gives one `RowKind::Message("Cannot read")` row; re-reading with `set_children` keeps the expansion and subtree of entries matched by name and drops gone entries from `FileTree.expanded` (data-model.md `FileTree` merge rule); a symlink whose canonical target is an ancestor gets `RowKind::Dir { cycle: true }` and does not expand (research R4); `changed(abs_dir)` returns the relative path only for an expanded directory. They fail before T013
- [X] T013 Implement `FileTree`, `DirState`, `TreeRow` and `RowKind` in `crates/coris_project/src/tree.rs` per contracts/core-api.md and data-model.md (`FileTree.dirs`, `FileTree.expanded`, `FileTree.canonical`); re-export from `crates/coris_project/src/lib.rs`; T012 passes

### Workspace model

- [X] T014 In `crates/coris_workspace/Cargo.toml`, add `toml`, `serde_json` and `tempfile` (dev); in `crates/coris_workspace/src/lib.rs`, extend `Workspace` and `Project` to data-model.md (`Workspace.file`, `Workspace.name`, `Workspace.projects`, `Workspace.settings` as `toml::Table`, converted from and to the JSON `settings` value of the workspace file with a helper that tests round-trip for strings, numbers, booleans, arrays and nested tables; `Project.id`, `Project.root`, `Project.name`, `Project.available`), add `WorkspaceKey` (data-model.md `WorkspaceKey`: `file:` or `folder:` prefix plus canonical path), implement `user_data_dir` and `user_config_dir` in `crates/coris_workspace/src/paths.rs` per research R9 with unit tests for `XDG_DATA_HOME`, `XDG_CONFIG_HOME` and `HOME`, extend `WorkspaceError` per contracts/core-api.md, and implement `Workspace::single`, `add_folder` (canonical comparison, `DuplicateFolder`, `NotAFolder`, nested folders allowed), `remove_folder` (touches no file) and `key`. Unit tests for each, including a nested folder and the name rule of data-model.md `Workspace.name`

**Checkpoint**: Core model ready; `cargo test --workspace` passes

---

## Phase 3: User Story 1 - Open a folder and browse it in Files (Priority: P1) 🎯 MVP

**Goal**: `coris <folder>` shows the folder in Files; directories expand and collapse; ignored entries follow "Hide ignored files"; changes on disk show within 1 s; git letters and the LSP chip show real state

**Independent Test**: Run `coris <folder>` on a folder with nested directories and a `.gitignore`; Files matches the folder on disk (quickstart.md steps 1–5)

### Watcher

- [X] T015 [US1] Add `notify = "9"` to `[workspace.dependencies]` in `Cargo.toml` and to `crates/coris_project/Cargo.toml`; write tests in `crates/coris_project/src/watch.rs` with a 2 s timeout: creating, renaming and deleting a file in a watched directory each report `DirChanged(dir)` within 1 s (SC-003); a burst of 1,000 creates reports the directory a few times, not 1,000 (100 ms coalescing); a change in an unwatched subdirectory reports nothing; `unwatch_dir` stops reports; watching the same directory twice (two nested workspace roots) reports it once per event, and one `unwatch_dir` leaves the other watch active (reference count, spec edge case on nested folders). They fail before T016
- [X] T016 [US1] Implement `Watcher::{new, watch_dir, unwatch_dir}` in `crates/coris_project/src/watch.rs` (research R5: `RecommendedWatcher`, non-recursive, symlinks not followed, events mapped to the containing directory, coalescing thread, `FsEvent::Error` when events are lost); T015 passes

### Command line and shell

- [X] T017 [US1] In `crates/coris/src/main.rs`, read the first argument with `std::env::args_os` and call `coris_ui::run(path: Option<PathBuf>)`; in `crates/coris_ui/src/lib.rs`, change `run` to take it and `Shell::new` to build a `Workspace` from it: a directory → `Workspace::single`, anything else → an empty workspace for now (workspace files and startup reopening come in T030); add `coris_project`, `coris_workspace`, `coris_settings` to `crates/coris_ui/Cargo.toml` (research R11)
- [X] T018 [US1] In `crates/coris_ui/src/lib.rs`, give `Shell` a `SettingsStore` (user file from `coris_workspace::user_config_dir`, T014), one `add_project` per workspace folder, and a `Watcher` whose callback forwards `FsEvent`s into a `futures` unbounded channel (add `futures = "0.3"` to `[workspace.dependencies]` and `crates/coris_ui/Cargo.toml`) read by a task spawned on the window

### Files panel

- [X] T019 [US1] Create `crates/coris_ui/src/files.rs` with a `FilesPanel` entity holding one `FileTree` and `IgnoreRules` per available project, the selection, and `hide_ignored` per project from `SettingsStore::resolve`; at creation it reads each root's top level on `cx.background_spawn` and applies results with `FileTree::set_children` (research R2); in `crates/coris_ui/src/right_sidebar.rs`, the Files tab renders the panel instead of `files()` and `sample::FOLDERS` (the `files-view` id stays)
- [X] T020 [US1] Render the panel in `crates/coris_ui/src/files.rs` as one `uniform_list` (`files-list`) over root rows, `FileTree::rows` and the add-folder row, with the ids, insets, weights and colors of contracts/ui-files.md (root row, directory row with ▾/▸, file row, ignored row in `MUTED`, cycle arrow in `SUBTLE`, "Cannot read", selected row on `SELECTED`, `files-add-folder` with no effect yet); reuse `row()`, `chip()` and `dot()` from the existing sidebar code, moving them to `crates/coris_ui/src/widgets.rs` if both files need them
- [X] T021 [US1] In `crates/coris_ui/src/files.rs`, clicking a root or directory row calls `FileTree::toggle`; when it returns true, read the directory in the background and `watch_dir` it; collapsing calls `unwatch_dir` for it and every expanded directory below it; clicking a file row selects it (User Story 1, scenarios 2 and 5)
- [X] T022 [US1] In `crates/coris_ui/src/files.rs`, handle `FsEvent::DirChanged`: for a directory `FileTree::changed` names, re-read it in the background and `set_children`; when the changed directory holds a `.gitignore` that changed, call `IgnoreRules::invalidate` first; on `FsEvent::Error`, re-read every expanded directory (User Story 1, scenario 4; research R5)
- [X] T023 [US1] In `crates/coris_ui/src/files.rs`, for each project inside a git repository (`coris_git::GitRepository::open`), read `status` in the background at open and after a `DirChanged` inside the project or its `.git` directory (watch `<repo>/.git` with `watch_dir`), map each status path from the repository root to the project root (drop the `repo root → project root` prefix and keep only files under the project, since a project may be a subfolder of a larger repository; unit-test the mapping as a pure function in `crates/coris_ui/src/files.rs`), and draw each changed file's letter and color as `003-main-shell` does (`coris_git::status_letter`; the color mapping already in `right_sidebar.rs` / `git_panel.rs`); no letter outside a repository (User Story 1, scenario 6; research R13)
- [X] T024 [US1] In `crates/coris_ui/src/files.rs`, draw each root row's LSP chip from `SettingsStore::resolve(Some(root)).lsp.enabled` ("LSP on" with `SUCCESS` dot, "LSP off" with `SUBTLE` dot); the chip does nothing on click (User Story 1, scenario 7)
- [X] T025 [US1] Window tests in `crates/coris_ui/src/files.rs` on a temporary folder (`src/routes/orders.rs`, `src/main.rs`, `Cargo.toml`, `.gitignore` with `target/`, `target/app`): rows in the order of scenario 1; clicking `files-row-<name>-src` expands and collapses (scenario 2); `target` absent with the default and present with `hide_ignored = false` in `<folder>/.coris/settings.toml` (scenario 3); clicking a file selects it (scenario 5); a file created on disk appears after the watcher event (scenario 4, waiting with the executor's timers); a symlink cycle row does not expand; with a fake `git` script first on `PATH` that writes a marker file, opening a git repository folder that holds `.coris/settings.toml` (`lsp.enabled = true`) and a `.git/hooks/post-checkout` script writing a marker shows its tree and status letters while no marker appears (FR-008, SC-005)
- [X] T026 [US1] Make the existing window tests in `crates/coris_ui/src/lib.rs` open the shell with an explicit empty workspace and keep the region-size and tab tests passing; `right_tabs_switch_the_right_sidebar` still finds `files-view`

**Checkpoint**: Milestone M1's "done when" holds: a folder opens and its tree can be browsed

---

## Phase 4: User Story 2 - Work with several folders in one workspace (Priority: P2)

**Goal**: Add and remove folders, save to and open from `.coris-workspace`, a recent list for `009-welcome`

**Independent Test**: Add two folders, save the workspace to a file, quit, run `coris <file>`; both folders are back in the same order (quickstart.md steps 6–7)

- [X] T027 [P] [US2] Write unit tests in `crates/coris_workspace/src/file.rs`: `open_file` resolves relative folder paths against the file's directory (also after moving the file with its folders, spec edge case); a missing folder gives `Project.available = false` and the others load (scenario 4); `save_as` writes folders in order, relative when under the file's directory and absolute otherwise, `name` only when it differs from the folder name (data-model.md `WorkspaceFile`); round trip keeps order, names and the `settings` table; unknown top-level keys survive a save; a JSON error gives `WorkspaceError::Parse` with line and column. They fail before T028
- [X] T028 [US2] Implement `Workspace::open_file` and `Workspace::save_as` in `crates/coris_workspace/src/file.rs` (temporary file and rename, contracts/storage.md workspace file); T027 passes
- [X] T029 [P] [US2] Add `rusqlite = { version = "0.44", features = ["bundled"] }` to `[workspace.dependencies]` in `Cargo.toml` and to `crates/coris_workspace/Cargo.toml`; write unit tests in `crates/coris_workspace/src/state.rs` on a temporary directory: the schema of contracts/storage.md is created with `user_version = 1`; `touch_recent` moves an entry to the top and keeps at most 20, newest first (data-model.md `RecentWorkspace`, `RecentWorkspace.opened_at`); `forget_recent` removes it; a database with a higher `user_version` opens read-only; `in_memory` works. They fail before T030
- [X] T030 [US2] Implement `StateStore::{open, in_memory, touch_recent, recent, forget_recent}` in `crates/coris_workspace/src/state.rs` (research R9); T029 passes. In `crates/coris_ui/src/lib.rs`, open the store from `user_data_dir()` (falling back to `in_memory` and keeping the reason for the `banner-state` banner that T042 draws), open a `.coris-workspace` argument with `open_file`, call `SettingsStore::set_workspace` with its table, and `touch_recent` on every open (scenario 7); with no argument and `startup.open = "last"`, open the first entry of `recent` (an entry that can no longer be opened is forgotten and the next is tried, then the empty workspace) (research R11, quickstart step 8); `startup.open = "welcome"` opens the empty workspace until `009-welcome` Part B
- [X] T031 [US2] In `crates/coris_ui/src/files.rs`, draw an unavailable project as the missing-root row of contracts/ui-files.md ("Folder not found", no arrow, no chip) (scenario 4)
- [X] T032 [US2] In `crates/coris_ui/src/title_bar.rs`, replace `sample::WORKSPACE_NAME` and `sample::FOLDERS` with the workspace's name and folder count (`workspace-chip`, "1 folder" / "N folders", "No folder open" when empty; contracts/ui-files.md); `sample::FOLDERS` stays only for `sessions.rs`
- [X] T033 [US2] In `crates/coris_ui/src/title_bar.rs`, make `workspace-chip` open `workspace-menu` with `gpui-component`'s `DropdownMenu`, styled per `Menus.dc.html`, with the items and ids of contracts/ui-files.md; `menu-remove-<name>` per folder, disabled with one folder (spec Clarifications, research R11)
- [X] T034 [US2] In `crates/coris_ui/src/lib.rs`, implement the workspace actions: add folder (`files-add-folder` and `menu-add-folder`: `cx.prompt_for_paths` for one directory, `Workspace::add_folder`, `SettingsStore::add_project`, a new `FileTree` in the panel; on `DuplicateFolder` a toast "<folder> is already in this workspace" via `push_notification`) (scenarios 1 and 6); remove folder (`Workspace::remove_folder`, `SettingsStore::remove_project`, unwatch its directories) (scenario 2); save as (`cx.prompt_for_new_path`, `.coris-workspace` added when missing, `save_as`, `touch_recent`) (scenario 3); open folder and open workspace file (replace the workspace, rebuild the panel and settings) (scenario 5)
- [X] T035 [US2] Window tests in `crates/coris_ui/src/title_bar.rs` and `crates/coris_ui/src/files.rs`, calling the actions with paths directly instead of the system pickers: two folders give two roots in order and the chip reads "workspace · 2 folders ▾"; adding the same folder again leaves two roots; removing one leaves one root and its folder on disk; a workspace file listing a missing folder shows "Folder not found"; opening another folder or workspace file from the menu saves the current layout and replaces the roots (scenario 5); with no argument, a store whose `recent` holds a workspace reopens it, and one holding a deleted folder falls through to the empty workspace

**Checkpoint**: Multi-folder workspaces open, save and reopen; `StateStore::recent` is ready for `009-welcome` Part B

---

## Phase 5: User Story 3 - The window comes back as it was left (Priority: P3)

**Goal**: Active right tab, expanded entries and selection restored per workspace

**Independent Test**: Expand two directories, select a file, switch to Changes, quit, reopen the workspace; the same state shows (quickstart.md step 7)

- [X] T036 [P] [US3] Define `Layout` in `crates/coris_workspace/src/lib.rs` per data-model.md (`Layout.right_tab`, `Layout.expanded`, `Layout.selected`), keeping unknown JSON fields on rewrite (`#[serde(flatten)]` into a map); write unit tests in `crates/coris_workspace/src/state.rs` for `save_layout` / `load_layout` round trip, unknown fields kept, and `None` for an unknown key. They fail before T037
- [X] T037 [US3] Implement `StateStore::{save_layout, load_layout}` in `crates/coris_workspace/src/state.rs`; T036 passes
- [X] T038 [US3] In `crates/coris_ui/src/lib.rs` and `crates/coris_ui/src/files.rs`, save the layout when the workspace is replaced and when the window closes (`on_window_should_close` / app quit), keyed by `Workspace::key` (a single folder is keyed by its path, scenario 3); on open, apply `right_tab`, expand the saved directories in order (reading each in the background), and select the saved entry; entries that no longer exist are dropped silently (scenario 2)
- [X] T039 [US3] Window test in `crates/coris_ui/src/files.rs`: expand `src` and `src/routes`, select `orders.rs`, switch to Changes, save the layout to an in-memory `StateStore`, rebuild the shell on the same store; the same rows, selection and tab show; delete `src/routes` on disk and rebuild; the rest is restored

**Checkpoint**: Layout persists; `Layout` is ready for `011-split-view` to add its fields

---

## Phase 6: User Story 4 - Settings apply in layers (Priority: P3)

**Goal**: Settings reload on change, keep the last valid values with a banner, and accept single-key writes; trusted folders are stored

**Independent Test**: Set `lsp.enabled = false` in the user file and `true` in one folder's `.coris/settings.toml`; that folder's chip reads "LSP on", every other folder's "LSP off" (quickstart.md step 4)

- [X] T040 [P] [US4] Write unit tests in `crates/coris_settings/src/layers.rs` for `reload`: a changed file updates `resolve` and returns true; a file with a TOML syntax error keeps the previous table and records `LayerError` with path, line and column (data-model.md `Layer.error`); fixing the file clears the error; a workspace file with a JSON error does the same. They fail before T041
- [X] T041 [US4] Implement `SettingsStore::reload` in `crates/coris_settings/src/layers.rs` (research R6: line and column from `toml::de::Error::span` and `serde_json::Error::{line, column}`); T040 passes
- [X] T042 [US4] Create `crates/coris_ui/src/banner.rs`: a window banner under the title bar per `Notifications.dc.html` (unless `013-dialogs` has landed with one; then use it), with the ids and texts of contracts/ui-files.md (`banner-settings`, `banner-state`) (research R12)
- [X] T043 [US4] In `crates/coris_ui/src/lib.rs`, `watch_dir` the parent directory of each path in `SettingsStore::watched_files` (user config dir, each `<folder>/.coris`, the workspace file's directory); on `DirChanged` there, `reload` the files in it; when it returns true, push the new `hide_ignored` and LSP state to `FilesPanel`; show or clear `banner-settings` from `SettingsStore::errors` (User Story 4, scenarios 3 and 4)
- [X] T044 [P] [US4] Write unit tests in `crates/coris_settings/src/write.rs`: writing `files.hide_ignored` to a TOML file with comments and other keys changes only that key and keeps the comments (FR-012); a missing user file and its directory are created; writing to the workspace layer edits only `settings.<key>` in the JSON file and keeps key order; writing `startup.open` to a workspace or project scope fails with `SettingsError::UserOnly`; the written value is what `resolve` then returns. They fail before T045
- [X] T045 [US4] Add `toml_edit = "0.25"` to `[workspace.dependencies]` in `Cargo.toml` and to `crates/coris_settings/Cargo.toml`; implement `SettingsStore::write` and `SettingsError` in `crates/coris_settings/src/write.rs` (research R7: `toml_edit`, `serde_json` with `preserve_order`, temporary file and rename, own-write echo ignored by comparing content on reload); T044 passes
- [X] T046 [P] [US4] Write unit tests in `crates/coris_workspace/src/state.rs` for trust: `set_trusted(folder, true)` makes `is_trusted` true for the folder and a path under it and false for a sibling; `set_trusted(folder, false)` removes it; paths are compared canonically; `trusted_folders` lists them. They fail before T047
- [X] T047 [US4] Implement `StateStore::{is_trusted, set_trusted, trusted_folders}` in `crates/coris_workspace/src/state.rs` (research R10, FR-013); T046 passes
- [X] T048 [US4] Window test in `crates/coris_ui/src/files.rs`: with a temporary user settings file (`lsp.enabled = false`) and a folder file (`lsp.enabled = true`), that root's chip reads "LSP on" and another root's "LSP off"; writing invalid TOML to the folder file and delivering the event shows `banner-settings` and the chip stays "LSP on"

**Checkpoint**: All four stories work; Settings pages (`007`, `014`–`017` Part B) and `004-git-panel` T054 can build on `SettingsStore::write` and `StateStore` trust

---

## Phase 7: Polish & cross-cutting concerns

- [X] T049 [P] Update `docs/ARCHITECTURE.md`: dependency table marks `notify` 9, `ignore` 0.4 and `rusqlite` 0.44 (bundled) in use, adds `toml_edit` (settings writes) and `futures` (UI channel); the Workspace section adds that trusted folders are kept in the state database, never in a settings layer (research R10)
- [X] T050 [P] Update `specs/004-git-panel/tasks.md` T051, T052 and T054: the workspace folders, the `coris_project` watcher and `StateStore` trust now exist (name the APIs of contracts/core-api.md); they stay open for that feature
- [X] T051 [P] In `crates/coris_ui/src/sample.rs`, drop `API_TREE`, `WEB_TREE`, `TreeRow` and the tree fields of `Folder` if no code uses them after T019, and update the module comment (the file tree is real since M1)
- [X] T052 (zero child processes checked with `pgrep` on a running app; the visual comparison with `Main.dc.html` is left to the user) Run the manual walk of `specs/001-app-shell/quickstart.md` at 1440×900, including the SC-001 and SC-002 spot checks and the `pgrep` check of SC-005 (SC-005 is also covered by the test in T025); compare the Files tab and the chip with `Main.dc.html`; add any difference to the spec's Deviations table in `specs/001-app-shell/spec.md`
- [X] T053 Run `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` from the root `Cargo.toml`
- [X] T054 Set `**Status**` in `specs/001-app-shell/spec.md` to `Implemented` and mark M1 **done** in the milestone table of `docs/ARCHITECTURE.md`

---

## Dependencies & execution order

### Phase dependencies

- **Setup (Phase 1)**: none
- **Foundational (Phase 2)**: after Setup; blocks every story
- **US1 (Phase 3)**: after Phase 2; the MVP
- **US2 (Phase 4)**: after Phase 2; its UI tasks (T031–T035) after T019–T021 of US1, since they extend `FilesPanel` and the shell
- **US3 (Phase 5)**: after US1 (needs `FilesPanel` state); its core tasks T036–T037 can start after T030
- **US4 (Phase 6)**: core tasks T040–T041 and T044–T047 after Phase 2 only; T043 and T048 after US1
- **Polish (Phase 7)**: after the stories it describes

### Within each story

Tests are written first and fail, then the implementation makes them pass (constitution II). Core
tasks before the UI tasks that call them.

### Parallel opportunities

- T003 runs alongside T002.
- In Phase 2, the settings track (T004–T006), the listing track (T007–T011, then T012–T013) and the workspace model (T014) touch different crates and can run in parallel.
- Core test-and-implement pairs of later stories are independent of UI work: T027–T028, T029–T030 (core part), T036–T037, T040–T041, T044–T045, T046–T047.
- T049, T050, T051 in Polish.

## Parallel example: after Phase 2

```text
Track A (UI, US1):     T015 → T016 → T017 → T018 → T019 → T020 → T021 → T022 → T023 → T024 → T025 → T026
Track B (core, US2):   T027 → T028 ; T029 → T030 (core part)
Track C (core, US4):   T040 → T041 ; T044 → T045 ; T046 → T047
```

## Implementation strategy

1. **MVP**: Phases 1–3. `coris <folder>` browses a real folder; this meets M1's "done when". Merge-ready on its own.
2. **Increment 2**: Phase 4, multi-folder workspaces and the recent list (unblocks `009-welcome` Part B).
3. **Increment 3**: Phases 5 and 6 in either order (unblocks `011-split-view` restore, Settings Part B, `004-git-panel` T051/T052/T054).
4. **Finish**: Phase 7.
