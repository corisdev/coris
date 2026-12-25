---

description: "Task list for Workspace autosave"
---

# Tasks: Workspace autosave

**Input**: Design documents from `specs/060-workspace-autosave/`

**Prerequisites**: plan.md, spec.md, research.md (R1–R9), data-model.md, contracts/workspace-api.md, quickstart.md

**Tests**: Requested (constitution II, FR-011). Core tests sit next to the code in `crates/coris_workspace/src/`; window tests in the `tests` modules of the `crates/coris_ui/src/` files named below. Write each test task first and see it fail.

**Organization**: One phase per user story. US4 comes before US3, although both are P2, because US3's Save choice uses US4's Save As.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)

---

## Phase 1: Setup

None: no new crate, dependency, module or database table (plan.md, Structure Decision).

---

## Phase 2: Foundational (shared file writer)

**Purpose**: `save_as` and `write_folders` write the same way (research.md R1).

- [X] T001 In `crates/coris_workspace/src/file.rs`, split two private functions out of `Workspace::save_as`: the folder list (relative under the file's directory, else absolute; `name` only when it differs) and the atomic write (temp file beside the target, rename, temp file removed on failure). No behavior change for a successful save; the existing `file.rs` tests pass unmodified

**Checkpoint**: `cargo test -p coris_workspace` passes.

---

## Phase 3: User Story 1 - A saved workspace keeps its folders (Priority: P1) 🎯 MVP

**Goal**: Adding or removing a folder rewrites the workspace file at once and changes nothing else in it.

**Independent Test**: Open a workspace file, add a folder, read the file: the folder is listed. Remove it: it is gone. `settings` and unknown keys are unchanged.

- [X] T002 [US1] Core tests in `crates/coris_workspace/src/file.rs` for every `write_folders()` row of contracts/workspace-api.md
- [X] T003 [US1] Implement `Workspace::write_folders(&self)` in `crates/coris_workspace/src/file.rs` per research.md R1; make T002 pass
- [X] T004 [US1] Window tests in `crates/coris_ui/src/workspace_actions.rs`: adding and removing a folder changes the file at once, in order; a workspace setting written through `settings.write(Scope::Workspace, …)` after opening survives a folder add; an unparsable file (FR-016) and a failed write each show an error toast and keep the folder in the window; a duplicate folder writes nothing
- [X] T005 [US1] Call `write_folders` from `Shell::add_folder` and `Shell::remove_folder` in `crates/coris_ui/src/workspace_actions.rs`, with `Toast::error` on failure; make T004 pass

**Checkpoint**: US1 scenarios 1–4 pass. This phase can ship alone.

---

## Phase 4: User Story 2 - An unsaved multi-folder workspace survives Quit (Priority: P1)

**Goal**: A second folder makes the window an Untitled workspace that Coris keeps and reopens.

**Independent Test**: Open one folder, add a second, open a file, quit, start: both folders and the open file are back, titled "Untitled (Workspace)".

**⚠️ Do not ship without Phases 5 and 6**: until then nothing removes an Untitled file.

### Core

- [X] T006 [P] [US2] Tests, then implementation, in `crates/coris_workspace/src/lib.rs`: `untitled` (data-model.md `Workspace.untitled`), `make_untitled(dir)`, `mark_untitled(dir)`, `is_unsaved()` and `name()`, per their rows in contracts/workspace-api.md and research.md R2–R3
- [X] T007 [P] [US2] Tests, then implementation, of `StateStore::copy_workspace(old, new)` in `crates/coris_workspace/src/state.rs` per contracts/workspace-api.md and research.md R5

### Opening and start-up

- [X] T008 [US2] Carry the Untitled directory (`user_data_dir()/workspaces`) in `AppState` (`crates/coris_ui/src/windows.rs`), `Boot` (`crates/coris_ui/src/startup.rs`) and `Shell` (`crates/coris_ui/src/lib.rs`); `Boot::for_test` and `for_test_sharing` use a folder under their `user_dir`, so no test touches the real one. `startup::open_path` takes the directory and calls `mark_untitled`; update its callers in `startup.rs`, `windows.rs`, `workspace_actions.rs` and `visual.rs`
- [X] T009 [US2] Tests, then implementation, in `crates/coris_ui/src/startup.rs`: `touch_recent` writes no row for an Untitled workspace (research.md R4)
- [X] T010 [US2] Start-up tests in `crates/coris_ui/src/startup.rs` (research.md R9): Untitled files are reopened from `open_window` rows without a duplicate, with no rows (crash), and with the Welcome setting; one with no folders is reopened; an unparsable one gives a notice and stays on disk; a start with a path opens only the path and leaves the files
- [X] T011 [US2] Implement R9 in `Boot::open_all` and `reopen_windows` in `crates/coris_ui/src/startup.rs`; make T010 pass

### Becoming Untitled

- [X] T012 [US2] Window tests in `crates/coris_ui/src/workspace_actions.rs`: a second folder creates the file, and the title bar and Explorer read "Untitled (Workspace)"; layout, sessions (including ones not dirty) and palette history are under the new key while the first folder's rows are unchanged; it is not in the recent list; it stays Untitled at one folder and at none (FR-010), with the file updated each time; a failed `make_untitled` shows a toast, keeps the folders, and is retried on the next folder change
- [X] T013 [US2] Implement research.md R3 in `Shell::add_folder` and `Shell::remove_folder` in `crates/coris_ui/src/workspace_actions.rs`: take the old key and save layout and sessions before the add; then `make_untitled`, `copy_workspace`, `settings.set_workspace`, and only then `sync_files`; make T012 pass
- [X] T014 [P] [US2] Window test in `crates/coris_ui/src/general_view.rs`: the Workspace scope is available for an Untitled workspace and writes into its file (FR-013)
- [X] T015 [P] [US2] Window test in `crates/coris_ui/src/windows.rs`: Quit with two Untitled windows asks no workspace question and saves both in `open_window` (FR-006)

**Checkpoint**: US2 scenarios 1–5 pass.

---

## Phase 5: User Story 4 - Save As turns an Untitled workspace into a file (Priority: P2)

**Goal**: Save As carries the workspace's settings and state to the chosen file and leaves no Untitled copy.

**Independent Test**: Untitled workspace with an open file, Save As, quit, start: the saved name, the same open file, and no file left in the Untitled directory.

- [X] T016 [P] [US4] Tests, then implementation, of `StateStore::forget_workspace(key)` in `crates/coris_workspace/src/state.rs` per contracts/workspace-api.md
- [X] T017 [P] [US4] Tests, then implementation, in `Workspace::save_as` in `crates/coris_workspace/src/file.rs` (research.md R7): `settings` and unknown keys come from the current file on disk when it parses, else from memory; `untitled` becomes false unless the chosen path is the current file
- [X] T018 [US4] Window tests in `crates/coris_ui/src/workspace_actions.rs`: Save As from Untitled changes the title, carries layout, sessions and workspace settings, adds the recent entry, and removes the old file and its rows; a failed write keeps the Untitled file and its state; choosing its own path deletes nothing; Save As from a saved file leaves the original untouched
- [X] T019 [US4] Implement research.md R7 in `Shell::save_workspace_as` in `crates/coris_ui/src/workspace_actions.rs`, returning whether the file was written; flush the sessions under the old key before `copy_workspace`; delete the old file last; make T018 pass

**Checkpoint**: US4 scenarios 1–2 pass.

---

## Phase 6: User Story 3 - Closing an Untitled workspace asks first (Priority: P2)

**Goal**: An Untitled workspace never goes away without Save / Don't save / Cancel, except at Quit, which keeps it.

**Independent Test**: Close an Untitled window and try each answer; do the same by opening another folder in its window.

- [X] T020 [US3] Window tests in `crates/coris_ui/src/windows.rs` (beside the other close and quit tests) for closing, by the menu and by the window button: the dialog's title and text; Cancel and Escape change nothing; Save writes the file, then closes; a cancelled picker or a failed write keeps the window; Don't save closes and removes the file and its rows, also after pending session saves have run; the unsaved-file and running-agent questions come first; a saved workspace and a single folder are not asked
- [X] T021 [US3] Window tests in `crates/coris_ui/src/workspace_actions.rs`: opening another folder in an Untitled window asks the same question (FR-014), for each answer; after Don't save, the folder first opened alone still has its own layout and sessions (FR-008)
- [X] T022 [US3] Give `Shell::save_as_dialog` in `crates/coris_ui/src/workspace_actions.rs` an optional continuation, run only after `save_workspace_as` succeeds
- [X] T023 [US3] Implement `Shell::resolve_untitled(then)` in `crates/coris_ui/src/editing.rs` per research.md R6, with `dialog::save_changes`; end `confirm_close` with it and make `close_requested` ask while `is_unsaved()`; Don't save runs `then` before deleting the file and forgetting the key; make T020 pass
- [X] T024 [US3] End the replace chain (`open_path_or_notify` → `confirm_agents_then_open`) with `resolve_untitled` in `crates/coris_ui/src/workspace_actions.rs`; make T021 pass

**Checkpoint**: US3 scenarios 1–6 pass; US1, US2 and US4 still pass.

---

## Phase 7: Polish & Cross-Cutting

- [X] T025 [P] Update the Workspace section of `docs/ARCHITECTURE.md` (FR-012): the rewrite on folder changes, Untitled files and where they live, copying and forgetting state, start-up
- [X] T026 Run the quality gates and fix what they report: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`
- [X] T027 Walk through `specs/060-workspace-autosave/quickstart.md` in the running app with a scratch `HOME`, compare the dialog with `../shoal-design/coris/screens/Dialogs.dc.html`, and record the result here. Done so far (2026-12-22): the title, the Explorer header and the dialog rendered off screen with `shot`. Still to do: the steps by hand in the running app
  *Accepted as done by the user on 2026-12-25, without a recorded check*

---

## Dependencies

```text
T001 → US1 (T002–T005) → US2 (T006–T015) → US4 (T016–T019) → US3 (T020–T024) → T025–T027
```

- US1 depends only on T001 and ships alone. US2 uses its `write_folders`.
- US4 needs Untitled workspaces (US2); US3 needs US2 and US4's Save As.
- Within US2: T006 → T008 → T009, T010 → T011; T006, T007, T008 → T012 → T013 → T014, T015.
- US2, US4 and US3 ship together.

## Parallel opportunities

- US2: T006 (`lib.rs`) with T007 (`state.rs`); T014 (`general_view.rs`) with T015 (`windows.rs`) after T013.
- US4: T016 (`state.rs`) with T017 (`file.rs`).
- T025 (docs) at any time after T024.
- Most window work is in `workspace_actions.rs` and `startup.rs`, so the stories themselves run in sequence.

## Implementation strategy

1. **MVP**: Phases 2 and 3. They fix the loss of folder changes in saved workspaces and can be merged alone.
2. **Second increment**: Phases 4, 5 and 6 together, one commit per story.
3. Phase 7 closes the feature. If the MVP is merged first, run T026 for it as well.
