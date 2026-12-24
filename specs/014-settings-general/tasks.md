---

description: "Task list for the General page of Settings"
---

# Tasks: Settings, General page

**Input**: Design documents from `specs/014-settings-general/`

**Prerequisites**: plan.md, spec.md (clarified 2026-12-13, design `8ccec54`), research.md (R1–R12), data-model.md, contracts/ui.md, quickstart.md

**Tests**: Requested by constitution II and SC-003/SC-004.
- Core logic gets unit tests in each core crate.
- Interaction gets window tests in `crates/coris_ui/src/general_view.rs`. They use a temporary user folder and a saved workspace with two folders (R1, R12).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1–US4 from spec.md

---

## Phase 1: Setup

- [X] T001 Pin `notify-rust` and `semver` in `[workspace.dependencies]` in `Cargo.toml`, each with a one-line comment as for the existing entries.
  - Add `semver.workspace = true` to `crates/coris_workspace/Cargo.toml`.
  - Add `notify-rust.workspace = true` to `crates/coris_ui/Cargo.toml`.
  - Pin `notify-rust = "4.19"` with its default features: `z`, which talks to D-Bus through `zbus` in pure Rust on Linux and needs no system library, and `mac-notification-sys` on macOS. Do not enable `tokio`, `d` or `images`.
  - Both dependencies are used by T009 and T020 in this change (constitution VI).

---

## Phase 2: Foundational (core, blocks every story)

- [X] T002 [P] Schema, in `crates/coris_settings/src/lib.rs`.
  - Add the keys of data-model.md "Settings keys":
    - `StartupSettings.restore_sessions` (default `true`);
    - `SessionSettings.remove_after_merge` (default `true`);
    - `NotificationSettings { sound }` (default `false`);
    - `UpdateSettings { channel: UpdateChannel }`, where `UpdateChannel` is `Stable | Preview`, lower case, default `Stable`;
    - `Settings.notifications` and `Settings.updates`.
  - Extend `USER_ONLY` with `"notifications"` and `"updates"`.
  - Tests:
    - the defaults of all four keys from `{}`;
    - `updates.channel` parses `"preview"` and rejects an unknown value;
    - a workspace layer setting `notifications.sound` or `updates.channel` is ignored by `resolve`;
    - `write(Scope::Workspace, "updates.channel", …)` returns `UserOnly`.
- [X] T003 Values at a scope, in `crates/coris_settings/src/layers.rs`. Add `SettingsStore::resolve_at(scope)`, `origin(scope, key)` and `file(scope)`, following data-model.md "SettingsStore additions".
  - Implement `resolve` and `resolve_at` through one private helper, so the merge rule exists once.
  - Tests:
    - `resolve_at(User)` ignores workspace and project values;
    - `resolve_at(Workspace)` equals `resolve(None)`;
    - `resolve_at(Project(root))` equals `resolve(Some(root))`;
    - `origin` returns `None` for a default, `User`, `Workspace` and `Project` when each sets the key, and `User` for a user-only key even when a project sets it;
    - `file` returns `None` for an unsaved workspace and for an unknown project.
- [X] T004 Reset, in `crates/coris_settings/src/write.rs`. Add `SettingsStore::remove(scope, key)`, following data-model.md `SettingsStore.remove`:
  - a JSONC file is edited through the `jsonc-parser` CST, removing the property and keeping comments and other keys;
  - the workspace file is edited through `serde_json` under `settings`;
  - the same `UserOnly` and read-only checks as `write` apply, sharing the path lookup with `write` rather than copying it;
  - the layer is reloaded and `last_written` is set.

  Tests:
  - a key is removed from a user file with comments, and the comment and a sibling key stay;
  - a key is removed from the workspace file;
  - a missing key and a missing file are a no-op that returns the path;
  - a project file that does not parse is left unchanged with `Invalid`.
- [X] T005 [P] The merge test, in `crates/coris_git/src/lib.rs` and `crates/coris_git/src/repo.rs`. Add `Repository::is_merged(branch, into)` per data-model.md `Repository::is_merged`, through `git2` only (reads use `git2`). Add tests to `crates/coris_git/tests/repository.rs` for:
  - a branch merged into `main`;
  - a branch with an unmerged commit;
  - a fresh branch at `main`'s tip, which is not merged;
  - `into` given as `origin/main` after a clone;
  - a missing branch, which gives `Ok(false)`.
- [X] T006 [P] Rules for notices and the sweep, in `crates/coris_agent/src/lib.rs`.
  - Add `NoticeKind` and `notice_for(prev, next, on_screen, window_active)` per the table in data-model.md "Notifications".
  - Add `WorktreeCandidate` and `worktrees_to_check(sessions)` per data-model.md "Worktree sweep". The candidate's `folder` is `SessionInfo.folder`; its `project`, `worktree`, `branch` and `base` come from `SessionWorkdir::Worktree`.
  - Tests:
    - every row of the notice table;
    - `Running → Done` while active gives `None`;
    - `NeedsApproval → NeedsApproval` gives `None`;
    - candidates leave out folder sessions, live turns, `Starting` and a worktree directory that no longer exists.
- [X] T007 [P] Picking a release, in a new module `crates/coris_workspace/src/updates.rs`, exported from `lib.rs`. Add `Release { version: String, url: String }`, `UpdateError` and `newest(json, current, channel)` per data-model.md "Update check", with `semver` private to the module. Tests:
  - drafts are skipped;
  - Stable skips a newer pre-release, and Preview returns it;
  - `v1.2.0` and `1.2.0` tags are both read;
  - `0.1.0-alpha.2` is newer than `0.1.0-alpha.1`, and `0.1.0` is newer than both;
  - a tag that is not semver is skipped;
  - with nothing newer the result is `None`;
  - a reply that is not a JSON array gives `UpdateError::Parse`.

**Checkpoint**: `cargo test -p coris_settings -p coris_git -p coris_agent -p coris_workspace` passes.

---

## Phase 3: User Story 1, see and change how Coris starts and saves (P1) 🎯 MVP

**Goal**: The General page with the scope chips, the two columns, STARTUP and FILES. Each control writes at the selected scope, with the dot, "From …", Reset and locked user-only sections.

**Independent Test**: Open General and change each control in the left column at each scope. The hints, dots, labels, the file contents and the status bar follow (US1.1–12).

- [X] T008 [P] [US1] Add the `GENERAL_*` tokens of contracts/ui.md "Visual contract" in `crates/coris_ui/src/theme.rs`:
  - column gap 24, section gap 16;
  - row 44, row padding 12 / 14, row gap 10;
  - caption 11 with 0.06 em spacing and 8 below;
  - card radius 8;
  - dot 6, its margin −8;
  - From size 11.5;
  - Reset chip 20;
  - segment 24, padding 10;
  - switch 34×20, knob 16;
  - dropdown chip 26;
  - field 190×26;
  - scope chip 26;
  - locked opacity 0.45.
- [X] T009 [US1] New module `crates/coris_ui/src/general_view.rs`, declared in `lib.rs`.
  - Add `GeneralScope` (data-model.md "Page state": `User | Workspace | Folder(PathBuf)`) with its mapping to `coris_settings::Scope`.
  - Add `Shell` fields to `crates/coris_ui/src/lib.rs`: `general_scope`, and `general` for the page's inputs and update state.
  - Add `Shell::general_page`, built from:
    - the scope row;
    - the heading via `section_head`;
    - two flex columns of section cards per contracts/ui.md "Rows, keys and hints".
  - Add the row helpers `segmented`, `switch`, `dropdown_chip`, `field_row`, `caption` and `card`, sized by the T008 tokens. Make them private functions in this module, so 017's widgets stay untouched.
  - Route `SettingsSection::General` to `general_page` in `crates/coris_ui/src/settings_view.rs` and update the navigation test there to expect `general-page`.
- [X] T010 [US1] Scope behaviour, in `crates/coris_ui/src/general_view.rs`.
  - `select_general_scope(scope)`:
    - one chip per folder;
    - the Workspace chip is disabled, with its tooltip, when `settings.file(Scope::Workspace)` is `None` (R4);
    - the note text follows contracts/ui.md "Scope note";
    - the scope falls back to User when its folder leaves the workspace: in `Shell::remove_folder` (`crates/coris_ui/src/workspace_actions.rs`, next to `settings.remove_project`) and after `startup::adopt` replaces the workspace (`crates/coris_ui/src/startup.rs` caller in `workspace_actions.rs`), reset `general_scope` when it names a folder no longer in `workspace.projects`.
  - When the layer of the selected scope has an entry in `settings.errors()` (User: the user file; Workspace: the workspace file; a folder: its project file), show it above the columns as `general-error`, in `danger` at 12, as "<short path>:<line>: <message>" (spec Edge case, U1). A write to that file already fails with `SettingsError::Invalid` and shows the warning of T011, so the file is not overwritten.
  - Values come from `settings.resolve_at(scope)`.
  - Per layered row, `settings.origin(scope, key)` gives the dot and Reset, or "From User" / "From Workspace" (R3).
  - User-only sections (`startup`, `notifications`, `updates`) at a wider scope get the lock icon, "Change in User settings" (selects User), 0.45 opacity and no mouse events (R5).
- [X] T011 [US1] Writes, in `crates/coris_ui/src/general_view.rs`.
  - `write_general(key, value)` calls `settings.write(scope, …)`. Then it re-applies the settings to Files, the editor and search, through the same path as `reload_settings_in` in `crates/coris_ui/src/workspace_actions.rs`, by calling it or the shared apply helper it uses. On error it shows a warning notification (R6).
  - `reset_general(key)` does the same through `settings.remove`.
  - Wire the STARTUP and FILES rows:
    - `start` → data-model.md `startup.open`;
    - `restore` → data-model.md `startup.restore_sessions`;
    - `save` → data-model.md `editor.auto_save`;
    - `ignore` → data-model.md `files.hide_ignored`;
    - `confirm` → data-model.md `editor.confirm_close_unsaved`.
  - The Auto save Off hint reads ⌘ S on macOS and Ctrl S elsewhere.
- [X] T012 [US1] Status bar, in `crates/coris_ui/src/lib.rs`, where `keymap_written` and `settings.last_written()` are combined into the `settings` argument of `status_bar::render` (`crates/coris_ui/src/status_bar.rs` itself is unchanged). While `SettingsSection::General` is active, pass `settings.file(general_scope)` through `short_path` instead, or `None` when there is no file (US1.10).
- [X] T013 [US1] Window tests in `crates/coris_ui/src/general_view.rs`:
  - the page renders the five sections in two columns, with the heading and description;
  - each of `start`, `save`, `restore`, `ignore` and `confirm` changes its hint or On/Off label and writes its key to `<tmp>/user/settings.json`;
  - at a folder scope, turning off `ignore` writes `<folder>/.coris/settings.json`, shows `general-dot-ignore` and `general-reset-ignore`, and Files lists an ignored entry for that folder only;
  - Reset removes the key and shows `general-from-ignore` "From User";
  - a workspace value shows "From Workspace" at a folder scope;
  - at Workspace, `general-lock-startup` is present, and `general-change-in-user-startup` selects User;
  - with an unsaved workspace, the Workspace chip is disabled;
  - the scope note text at each scope;
  - the status bar names the scope's file;
  - a user file with a syntax error shows `general-error` with the file and line at User, and a switch press leaves the file's text unchanged and shows the warning.

**Checkpoint**: the left column works at every scope; MVP.

---

## Phase 4: User Story 2, defaults for new sessions (P1)

**Goal**: NEW SESSIONS: the Default agent menu, Run in, Worktree location, Branch prefix, and Remove worktree after merge.

**Independent Test**: Change each control. The hint follows, the key is written, and New session preselects the chosen agent and mode (US2.1–4).

- [X] T014 [US2] In `crates/coris_ui/src/general_view.rs`, wire:
  - `run` → data-model.md `sessions.run_in`;
  - `clean` → data-model.md `sessions.remove_after_merge`;
  - the two fields `location` → data-model.md `sessions.worktree_location` and `prefix` → data-model.md `sessions.branch_prefix`, as gpui-component `Input`s in the code font. Each writes on Enter and on blur, only when the text changed (R6). An empty prefix is allowed. The inputs are reloaded from `resolve_at` when the scope changes or the file changes on disk.
- [X] T015 [US2] The Default agent chip, in `crates/coris_ui/src/general_view.rs`. It opens a `PopupMenu` (`general-agent-menu`) with the registry's entries in order:
  - an entry whose `installed` is `Missing` is drawn in `subtle`;
  - the current entry is checked;
  - choosing an entry writes data-model.md `sessions.default_agent` = its id at the selected scope;
  - the chip shows the entry's name, or the raw id when it is not in the registry (R7).
- [X] T016 [US2] Window tests in `crates/coris_ui/src/general_view.rs`:
  - `run` hints and the key written;
  - typing in `prefix` and pressing Enter writes the new value, and blur writes too;
  - an empty prefix is written as `""`;
  - the menu lists the registry, with a missing agent dimmed;
  - choosing an agent writes the id, and New session then preselects it;
  - a folder-scope `run` value shows its dot and Reset;
  - `clean` toggles and writes.

**Checkpoint**: NEW SESSIONS complete; New session follows it.

---

## Phase 5: User Story 3, notifications, updates and privacy (P2)

**Goal**: NOTIFICATIONS with the inert chips and the sound switch; UPDATES AND PRIVACY with the channel and "Check now". No usage data or crash-report rows.

**Independent Test**: The two sections render. The sound and channel controls write their keys. "Check now" with a stubbed reply shows each of the three outcomes (US3.1–4).

- [X] T017 [US3] In `crates/coris_ui/src/general_view.rs`, add:
  - the `approval` and `finished` rows with inert "System notification ▾" chips;
  - `sound` → data-model.md `notifications.sound`;
  - `channel` → data-model.md `updates.channel`.

  There are no usage data, crash report or "Install updates automatically" rows (FR-008, Deviations).
- [X] T018 [US3] "Check now", in `crates/coris_ui/src/general_view.rs`.
  - Add `Shell.release_source`, a boxed `Fn() -> Result<String, String>` run on the background executor. Its default runs `curl -fsSL --max-time 10 -H "Accept: application/vnd.github+json" https://api.github.com/repos/shoaldev/coris/releases?per_page=30` through `std::process::Command`, and returns stdout, or stderr's first line as the error (R8).
  - `check_for_updates` sets `UpdateCheck::Checking`, then calls `coris_workspace::updates::newest(reply, env!("CARGO_PKG_VERSION"), channel)` and maps the result to `Available`, `UpToDate` or `Failed` (data-model.md "Update check", `UpdateCheck`).
  - The hint follows contracts/ui.md "Update hint". `general-release-link` calls `cx.open_url(url)`.
  - Nothing calls `check_for_updates` except the chip (FR-010).
- [X] T019 [US3] Window tests in `crates/coris_ui/src/general_view.rs`:
  - the hint reads "Coris <version>" before any check;
  - a stubbed reply with a newer release shows "Coris <v> is available" and the link;
  - a reply with nothing newer shows "Up to date";
  - a stub returning `Err("no network")` shows "Could not check: no network";
  - Preview counts a pre-release that Stable ignores;
  - the release source is not called when the page opens, nor when the scope changes or a setting is written (FR-010, SC-005);
  - `sound` and `channel` write their keys;
  - at a folder scope, both sections are locked.

**Checkpoint**: the whole page is drawn and every control writes.

---

## Phase 6: User Story 4, the settings take effect (P2)

**Goal**: The new behaviours: restore gating, system notifications and the merged-worktree sweep. The existing settings are confirmed to apply without a restart.

**Independent Test**: Quickstart §3 steps 1, 2, 6, 7 and 8.

- [X] T020 [US4] Notifications.
  - In `crates/coris_ui/src/general_view.rs`, add `Shell.notifier`, a boxed `Fn(Notice)`, where `Notice` holds the title, the body and the sound.
    - The default sends through `notify_rust::Notification` on the background executor and drops errors.
    - On macOS it calls `notify_rust::set_application("dev.shoal.Coris")` once, ignoring the error.
    - With sound on, it sets `sound_name("default")` on macOS and the `message-new-instant` sound hint on Linux (R9).
  - In `crates/coris_ui/src/lib.rs`, observe the sessions entity. Keep the last state seen per session and call `coris_agent::notice_for` with:
    - `on_screen` = the session is selected, the Chat tab is in front, and the window is active;
    - `window_active` from `observe_window_activation`.
  - Build the body as "<agent name> in <folder file name> needs approval / finished / failed". Never include the session title, prompts, code or output (US4.9).
- [X] T021 [US4] Restore sessions. In `crates/coris_ui/src/agent_sessions.rs`, `Shell::restore_sessions` returns early when data-model.md `startup.restore_sessions` is false, and the saved sessions stay in the state database (R11).
- [X] T022 [US4] The worktree sweep.
  - In `crates/coris_ui/src/general_view.rs`, add `Shell::sweep_merged_worktrees`:
    - a `sweeping` flag skips a run while one is active;
    - candidates come from `coris_agent::worktrees_to_check`, filtered to folders whose `resolve(Some(folder)).sessions.remove_after_merge` is on;
    - in the background, for each candidate, it removes the worktree with `remove_worktree` when `GitRepository::open(project)?.is_merged(branch, base)` is true. `remove_worktree` itself refuses a dirty worktree. The branch is kept;
    - the notice "Removed the worktree of <agent> in <folder>: <branch> was merged into <base>" goes to `self.notices`.
  - Call the sweep after `restore_sessions` at start, and from the existing `git_panel::StatusChanged` subscription, in `crates/coris_ui/src/lib.rs` (R10).
- [X] T023 [US4] Window tests in `crates/coris_ui/src/general_view.rs`. Use `agent_sessions::window_tests` helpers and the fake agent. The recording notifier gives:
  - "… needs approval" when a session that is not selected needs approval, and nothing when it is selected and the window is active;
  - "… finished" when a turn ends with the window inactive;
  - the body never contains the session title or the prompt;
  - the sound flag follows `notifications.sound`.

  Restore: with `startup.restore_sessions` false, reopening lists no sessions, and they come back once it is true.

  Sweep, using `repo` / `git` helpers:
  - a merged, clean, idle worktree is removed, its branch stays, and a notice names it;
  - a dirty worktree, a running session, an unmerged branch, and a folder with `remove_after_merge` false are each left alone.
- [X] T024 [US4] Window test in `crates/coris_ui/src/general_view.rs`: changing Auto save, Confirm and Hide ignored on the page takes effect without a restart. Check the editor's auto-save mode, the close question, and the Files listing (FR-007).

**Checkpoint**: every setting on the page has its effect.

---

## Phase 7: Polish & cross-cutting

- [X] T025 [P] Add a `general` shot mode to `crates/coris_ui/src/visual.rs` and `crates/coris_ui/examples/shot.rs`, opening Settings › General with a folder scope selected. Compare with `SettingsGeneral.dc.html` at 1440×900 and fix the sizes against SC-002.
- [X] T026 [P] Update `docs/ARCHITECTURE.md`:
  - the dependencies table: `notify-rust` (`coris_ui`), `semver` (`coris_workspace`), and the `curl` CLI for the update check;
  - the `coris_workspace` row: updates;
  - the settings section: `resolve_at`, `origin`, `remove` and the new user-only keys;
  - the agent section: notifications and the merged-worktree sweep;
  - mark 014 done in the milestones.
- [X] T027 Spec bookkeeping in `specs/014-settings-general/spec.md`: set Status to Implemented, complete "Deviations from the design" with anything changed while building, and tick `checklists/requirements.md` items still valid.
- [X] T028 Run the gates: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`. Fix every failure.


---

## Phase 8: User Story 5, system notifications per event (P2)

- [X] T029 [US5] `NotificationSettings.needs_you`, `finished`, `failed` as `NotifyWhen` (Always / Background / Never, default Background) with `NotifyWhen::allows` in `crates/coris_settings/src/lib.rs`; `coris_agent::notice_for` keeps only which transition is an event; unit tests (FR-012)
- [X] T030 [US5] In `crates/coris_ui/src/general_view.rs` the rows "Agent needs you", "Agent finished a turn", "Agent failed" with dropdown chips writing `notifications.*`; the notice "<agent> needs your approval" / "finished a turn" / "failed" over the session title and one line of the request (FR-014); "Allow once" and "Open" on Linux, answered through `Shell::notice_action`, which answers only a pending request (FR-013); window tests for the rows, the content, Never, Allow once and Open

---

## Dependencies & Execution Order

- **Setup (T001)**: none.
- **Foundational**:
  - T002 comes before T003 and T004 (same crate; T003 and T004 touch different files but use T002's types).
  - T005, T006 and T007 are independent of each other and of T002–T004.
- **US1 (T008–T013)** needs T002–T004. T008 and T009 can start together; T010–T012 follow T009, and T013 comes last.
- **US2 (T014–T016)** needs T009–T011. It is independent of US3.
- **US3 (T017–T019)** needs T009–T011 and T007. It is independent of US2.
- **US4 (T020–T024)** needs:
  - T006 for T020;
  - T002 for T021;
  - T005 and T006 for T022.

  T020, T021 and T022 touch different areas and can be done in any order. T023 and T024 come last.
- **Polish** comes after all stories.

## Parallel Examples

```text
Foundational:  T002 (coris_settings) | T005 (coris_git) | T006 (coris_agent) | T007 (coris_workspace)
US1:           T008 (theme.rs) | T009 (general_view.rs skeleton)
Polish:        T025 (visual) | T026 (ARCHITECTURE.md)
```

## Implementation Strategy

1. Do T001–T007 and check the checkpoint.
2. **MVP**: US1, through T013. The page, the scope model and writing at a scope are the core of the feature.
3. Then US2 and US3. Each adds rows to the same page and can ship alone.
4. Then US4: notifications, the sweep and restore gating.
5. Finish with polish and the gates.
