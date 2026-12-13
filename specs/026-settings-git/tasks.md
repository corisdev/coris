---

description: "Task list for the Git page of Settings"
---

# Tasks: Git settings page

**Input**: Design documents from `specs/026-settings-git/`

**Prerequisites**: plan.md, spec.md (design `26e4c8c`), research.md (R1–R13), data-model.md, contracts/ui.md, quickstart.md

**Tests**: Requested by constitution II.
- Core logic gets unit tests in `coris_settings` and temporary-repository tests in `coris_git` (R13).
- Interaction gets window tests in `crates/coris_ui/src/git_settings_view.rs` and `crates/coris_ui/src/graph_view.rs`.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: the spec has four scenarios and no priorities; they are grouped as
  - **US1** (P1): the Git page with its Graph rows, and the graph following them (scenarios 1, 2);
  - **US2** (P2): per-repository groups, locked at a wider scope, and User details (scenario 3);
  - **US3** (P3): Remotes;
  - **US4** (P4): the gear in the Git Graph toolbar (scenario 4).

---

## Phase 1: Setup

No new dependency, crate or tooling (plan, Technical Context). Nothing to set up.

---

## Phase 2: Foundational (core, blocks every story)

- [X] T001 [P] Schema, in `crates/coris_settings/src/lib.rs`.
  - Add `GraphBranches`, `GraphSettings`, `GitSettings` and `Settings.git`, per data-model.md "Settings keys" (`GraphSettings.branches`, `GraphSettings.show_stashes`, `GraphSettings.show_tags`, `GraphSettings.include_reflog_commits`, `GraphSettings.first_parent_only`; `GraphBranches` serialized snake_case). `USER_ONLY` is unchanged.
  - Tests: the five defaults from `{}`; `branches` parses `"current_and_main"` and `"current"`; an unknown `branches` value makes `resolve` drop that layer; a project layer's `git.graph.first_parent_only` wins over the user layer.
- [X] T002 [P] Graph walk options, in `crates/coris_git/src/lib.rs` and `crates/coris_git/src/graph.rs` (R3, R4).
  - Change `GraphOptions.filter` to `Vec<String>` and add `GraphOptions.reflog` and `GraphOptions.first_parent`, per data-model.md "Graph options" (defaults included).
  - In `GraphWalker::open`: an empty filter walks as `None` did; each filter name resolves as a local branch, else a remote branch, else `HEAD`; `reflog` (only with an empty filter) pushes each new id of `reflog("HEAD")`, skipping ids no longer present; `first_parent` calls `simplify_first_parent()`. In `next_page`, a non-stash row keeps only its first parent when `first_parent` is set.
  - Update the existing callers in `crates/coris_git` (tests included) and `crates/coris_ui/src/graph_view.rs` mechanically: `None` → `vec![]`, `Some(n)` → `vec![n]`; keep `GraphState.filter` an `Option<String>` until T008.
  - Tests in `crates/coris_git/tests/graph.rs`: two branch names give both histories and nothing else; `HEAD` when detached; `reflog` shows a reset-away commit and adds nothing with a filter; `first_parent` hides a merged branch's commits and every row has at most one parent.

**Checkpoint**: `cargo test -p coris_settings -p coris_git` passes; the app builds unchanged.

---

## Phase 3: User Story 1 — Git page and Graph settings (P1) 🎯 MVP

**Goal**: Settings lists Git between Permissions and Appearance; its Graph rows write `git.graph.*` at the selected scope with dot, origin and Reset; the Git Graph follows them.

**Independent test**: Open Settings → Git at a folder scope, turn First parent only on: the key is in `<folder>/.coris/settings.json` and the graph on screen reloads with first-parent history; Reset removes the key.

- [X] T003 [US1] Navigation, in `crates/coris_ui/src/settings_view.rs`: add `SettingsSection::Git` after `Permissions` with label "Git" and id `settings-nav-git`; `ALL` per data-model.md "Page state"; route Git to `git_page` (T005). Update the navigation test to the order General, Agents, Permissions, Git, Appearance, Keymap.
- [X] T004 [US1] Make the row widgets reusable, in `crates/coris_ui/src/general_view.rs`: `scope_row`, `general_section`, `general_row`, `switch_row`, `segmented`, `dropdown_chip`, `field`, `column`, `folder_name` become `pub(crate)` (R6). No behavior change; existing General tests still pass. If a widget hard-codes a General-only element id prefix, take the prefix as a parameter rather than copying the widget.
- [X] T005 [US1] The page, in a new `crates/coris_ui/src/git_settings_view.rs` (declare `mod git_settings_view` in `crates/coris_ui/src/lib.rs`).
  - `Shell::git_page(cx)`: header, scope chips (the shared `general_scope`), scope note, and the GRAPH section with rows `git-branches`, `git-stashes`, `git-tags`, `git-reflog`, `git-firstp` per contracts/ui.md "Page header" and "GRAPH".
  - Values come from `settings.resolve_at(scope).git.graph`; dot, origin label and Reset from `origin`/`write_general`/`reset_general`, exactly as General (FR-002).
  - Initial branches: chip opening a three-entry menu drawn like General's Default agent menu, current entry checked, writing `git.graph.branches` (data-model.md `GraphSettings.branches`). Keep the open flag in `GitPage.branches_menu` (data-model.md "Page state"; add the `GitPage` struct with only the fields this story needs and a `git_page: GitPage` field on `Shell`).
  - The per-repository groups and SAVED AS are added by T011–T013 and T017; leave their place in the two-column layout.
  - Status bar while Git is active, in `crates/coris_ui/src/status_bar.rs` (or where General's "Saved to" line is built): contracts/ui.md "Navigation and status bar".
- [X] T006 [US1] Graph options from settings, in `crates/coris_ui/src/graph_view.rs` (R3, R5).
  - `graph_open_repo` resolves the settings of the workspace folder holding the repository and sets `show_stashes`, `show_tags`, new `GraphState.reflog` and `GraphState.first_parent`, and the filter from `branches` per data-model.md "Graph options" (`GraphBranches` → filter mapping; the current branch from the repository's status, the default branch from `Repository::default_branch()`, read on the background executor with the walk).
  - Pass `reflog` and `first_parent` into `GraphOptions`.
  - Remove the "on until that page exists" comment on `show_stashes`/`show_tags`.
- [X] T007 [US1] Reload on settings change: add `Shell::graph_apply_settings(cx)` in `crates/coris_ui/src/graph_view.rs` that compares the four switch values of the shown repository's folder with `GraphState` and reloads like Refresh (selection kept) when one differs; call it from `apply_settings_change` in `crates/coris_ui/src/workspace_actions.rs`. `branches` is not re-applied here (R3).
- [X] T008 [US1] Multi-name filter in the toolbar, in `crates/coris_ui/src/graph_view.rs`: `GraphState.filter` becomes `Vec<String>`; the Branches label is "Show All", the single name, or the names joined by ", "; picking an entry sets `vec![name]`, "Show All" clears it; check marks follow membership; the jump-to-ref path that falls back to Show All clears the vector. Existing graph window tests keep passing.
- [X] T009 [US1] Window tests in `crates/coris_ui/src/git_settings_view.rs` (reuse `general_view::tests::open_two`/`open_page` helpers, made `pub(crate)` if needed):
  - each Graph row writes its key at the folder scope, shows the dot and Reset, and Reset removes the key from the file;
  - a workspace value reads "From Workspace" at a folder, a default reads "From User";
  - the Initial branches menu lists three entries and writes the choice;
  - with the graph open on the folder's repository, turning First parent only on reloads it without the merged branch's commits; Show tags off removes tag labels.
- [X] T010 [US1] Window test in `crates/coris_ui/src/graph_view.rs`: with `git.graph.branches = "current"` in the folder file, opening the graph shows only the current branch and the toolbar reads its name; `"current_and_main"` on a topic branch reads "topic, main".

**Checkpoint**: US1 complete and testable on its own; quickstart steps 1, 3, 4, 5.

---

## Phase 4: User Story 2 — Per-repository groups and User details (P2)

**Goal**: The four per-repository groups lock at User/Workspace; at a folder, User details read the repository's identity and write it through `git config`.

**Independent test**: At User scope the groups are dimmed with "Pick a folder to edit"; at a folder, typing a user email and Enter makes `git config --local user.email` print it; Remove brings back the global value with "· global".

- [X] T011 [P] [US2] Identity in the core, in a new `crates/coris_git/src/remote.rs` (declare it in `crates/coris_git/src/lib.rs`), with types in `lib.rs`:
  - `IdentityField`, `IdentityValue`, `Identity` per data-model.md "Repository identity" (`IdentityValue.value`, `IdentityValue.local`);
  - `Repository::identity` and `Repository::set_identity`, trait defaults `Err(GitError::Unsupported)`, implemented for `GitRepository` in `crates/coris_git/src/repo.rs` by delegating to `remote.rs`; reads through `git2`, writes through `run_git` (FR-001), unset exit 5 → `Ok`.
  - Tests in a new `crates/coris_git/tests/remote.rs` (temporary repositories via `tests/common`, `GIT_CONFIG_GLOBAL` at a temporary file, `GIT_CONFIG_NOSYSTEM=1`): global-only value reads `local: false`; a local value reads `local: true`; `set_identity(Some)` then `identity` agrees and `.git/config` holds it; `set_identity(None)` twice succeeds.
- [X] T012 [US2] Repository state and locks, in `crates/coris_ui/src/git_settings_view.rs` (R11).
  - Complete `GitPage` per data-model.md "Page state" (`GitPage.root`, `GitPage.repo`, `GitPage.name_field`, `GitPage.email_field`; `RepoState` variants) and `Shell::read_git_page` running `identity` (and later `remotes`) on the background executor for the `RepoBlock` whose root is `GitPage.root`; transitions per data-model.md "Transitions".
  - Read on page show, on scope change and after every write.
  - Locked captions, 0.45 cards and "Pick a folder to edit" (selects the first folder) at User/Workspace; "<folder> is not a Git repository." for a folder without a `RepoBlock`; "Reading…" on first read — contracts/ui.md "Locked and missing states".
  - Draw ISSUE LINKING and PULL REQUEST CREATION disabled with "Not available yet" and their tooltips — contracts/ui.md, R9.
- [X] T013 [US2] USER DETAILS rows `git-uname`, `git-uemail`, in `crates/coris_ui/src/git_settings_view.rs`: fields writing on Enter and blur when changed, blank = Remove, "Remove" chip when local, "· global" / "Not set" per contracts/ui.md "USER DETAILS"; `Shell::write_identity` runs `set_identity` in the background then re-reads; a failure is a warning notification.
- [X] T014 [US2] SAVED AS card in `crates/coris_ui/src/git_settings_view.rs`, per R12 and contracts/ui.md "SAVED AS": comment line with the scope's file (`~` for home, "unsaved workspace"), the resolved `git.graph` JSON in schema order, then the per-repository note or the `[user]` lines from `Identity` values with `local: true`. Keep the text builder a plain function with a unit test in the module.
- [X] T015 [US2] Window tests in `crates/coris_ui/src/git_settings_view.rs`: groups locked at User and Workspace and "Pick a folder to edit" selects the first folder; a non-repository folder shows the message; editing and removing the user email updates `.git/config` (through a real temporary repository) and the row's origin; Issue linking and PR groups ignore clicks.

**Checkpoint**: quickstart steps 6, 7, 9.

---

## Phase 5: User Story 3 — Remotes (P3)

**Goal**: List, fetch, prune, add, edit and delete remotes of the folder's repository, through the `git` CLI.

**Independent test**: Add a remote through the dialog, edit its push URL, delete it; `git remote -v` agrees after each. A URL with a password reads `•••`.

- [X] T016 [P] [US3] Remotes in the core, in `crates/coris_git/src/remote.rs`, types in `crates/coris_git/src/lib.rs`, `GitRepository` delegation in `crates/coris_git/src/repo.rs`:
  - `RemoteInfo`, `RemoteEdit`, `mask_url` per data-model.md "Remotes" (`RemoteInfo.push_url` `None` = same as fetch, `RemoteInfo.default`);
  - `remotes`, `add_remote`, `edit_remote`, `remove_remote`, `fetch_remote`, `prune_remote` with the commands of that table; each git step only when its value changed; trait defaults `Err(GitError::Unsupported)`.
  - Tests in `crates/coris_git/tests/remote.rs` (`mask_url` as a unit test in `remote.rs`): listing with and without a push URL and the `default` rule; add with a push URL; edit renames, changes the fetch URL, sets then clears the push URL; remove; `fetch_remote` and `prune_remote` against a local bare repository (a branch deleted on the server disappears after prune); `mask_url` for `https://u:p@h/x`, `https://u@h/x`, `git@h:x.git`.
- [X] T017 [US3] REMOTES card in `crates/coris_ui/src/git_settings_view.rs`, per contracts/ui.md "REMOTES": rows `git-remote-<name>` with name, notes (data-model.md "Notes"), masked fetch/push URLs, action buttons with tooltips; footer and `git-remote-add`. Fetch and Prune run through `Shell::remote_action` in the background with a spinner per `GitPage.busy` entry (data-model.md "Page state"), failure as a warning notification; after any remote write, re-read and reload the graph if it shows `GitPage.root`.
- [X] T018 [US3] Remote dialogs in `crates/coris_ui/src/dialog.rs`, following `AddTag`: Add remote and Edit remote with Name, Fetch URL, Push URL per contracts/ui.md "Dialogs"; the primary button is disabled while `RemoteEdit.name` or `RemoteEdit.fetch_url` is blank (data-model.md "Remotes" validation); git's refusal shown under the fields with the dialog kept open; blank push URL → `push_url: None`. Delete through the existing `Destructive` dialog with the contract's text.
- [X] T019 [US3] Window tests in `crates/coris_ui/src/git_settings_view.rs`: the table shows a masked URL, "default" and "read only"; add, edit (rename, push URL) and delete through the dialogs update the repository's remotes; a refused add keeps the dialog with git's message.

**Checkpoint**: quickstart step 8.

---

## Phase 6: User Story 4 — The gear in the Git Graph (P4)

**Goal**: The gear at the end of the graph toolbar opens Settings → Git at the repository's folder.

**Independent test**: In the graph, click `graph-settings`: Settings is in front at Git with that folder's chip selected.

- [X] T020 [US4] `Shell::open_git_settings(root: Option<PathBuf>)` in `crates/coris_ui/src/git_settings_view.rs` (contracts/ui.md "Shell methods"); the header link "Open Git Graph" opens the graph at `GitPage.root`.
- [X] T021 [US4] The `graph-settings` icon button after Refresh in `crates/coris_ui/src/graph_view.rs`, per contracts/ui.md "Git Graph toolbar", calling `open_git_settings(Some(folder_root))`.
- [X] T022 [US4] Window test in `crates/coris_ui/src/graph_view.rs`: clicking `graph-settings` opens Settings with `SettingsSection::Git` and `GeneralScope::Folder(root)`; "Open Git Graph" goes back to the graph on that repository.

**Checkpoint**: quickstart step 2.

---

## Phase 7: Polish & cross-cutting

- [X] T023 [P] Visual mode `git` in `crates/coris_ui/src/visual.rs` and `crates/coris_ui/examples/shot.rs`, at a folder scope; compare with `SettingsGit.dc.html` (quickstart §2) and fix sizes to within 1 px.
- [X] T024 [P] Update `docs/ARCHITECTURE.md`: the Git settings page and `git.graph` keys, identity and remote management in `coris_git` (reads `git2`, writes `git`), the graph reading its folder's settings.
- [X] T025 Run the gates (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`) and quickstart §3 by hand; tick this file.

---

## Dependencies

- **Phase 2** (T001, T002) blocks everything.
- **US1** needs T001, T002. T003 → T005; T004 → T005; T006 → T007; T008 after T006 (same file); T009 after T005–T007; T010 after T006, T008.
- **US2** needs T005 (page) and T012's `GitPage`; T011 is core and can start right after Phase 2.
- **US3** needs T012 (repository read) for T017; T016 can start right after Phase 2.
- **US4** needs T005; independent of US2 and US3.
- **Polish** after all stories.

```text
T001 ─┐
T002 ─┴─► US1 (T003…T010) ─► US2 (T012…T015) ─► US3 (T017…T019)
          │                   ▲                  ▲
          │      T011 ────────┘     T016 ────────┘
          └─► US4 (T020…T022)
```

## Parallel examples

- Phase 2: T001 (`coris_settings`) ∥ T002 (`coris_git`).
- During US1: T011 and T016 (`coris_git/src/remote.rs`, run one after the other or by one person, same file) ∥ the UI tasks of US1.
- US4 ∥ US2 once T005 is done (different files: `graph_view.rs` vs `git_settings_view.rs`, except T020 which touches the page; do T020 after T013 if run in parallel).
- Polish: T023 ∥ T024.

## Implementation strategy

1. **MVP**: Phase 2 + US1. The page exists, the Graph settings work and the graph follows them; per-repository groups are not yet drawn.
2. Add US2 (locks, user details, Saved as, disabled Issue/PR groups), then US3 (remotes), then US4 (gear). Each phase ends at a checkpoint that passes the scoped tests.
3. Finish with Polish and the full gates.
