---

description: "Task list for the git panel in the Changes tab"
---

# Tasks: Git panel in the Changes tab

**Input**: Design documents from `specs/004-git-panel/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/repository.md,
contracts/ui-git-panel.md, quickstart.md

**Tests**: Requested. Constitution II requires a test for every core behavior; the spec asks for
window tests (SC-003) and real-repository checks (User Story 5). Core tests are unit tests in
`crates/coris_git/src/rules.rs` and integration tests in `crates/coris_git/tests/repository.rs`;
window tests sit in `crates/coris_ui/src/git_panel.rs` next to the existing ones in `lib.rs`.

**Organization**: One phase per user story, in the spec's order. Element ids, sizes and colors are
in [contracts/ui-git-panel.md](./contracts/ui-git-panel.md); the trait and its behavior in
[contracts/repository.md](./contracts/repository.md); types and defaults in
[data-model.md](./data-model.md).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1 to US5 from spec.md

## Starting state

`crates/coris_git` holds types and a `Repository` trait with no implementation;
`crates/coris_ui/src/right_sidebar.rs` draws a flat list from `sample::CHANGES`. Work happens on
`feat/004-git-panel`, based on `main` (CONTRIBUTING.md, Branches). Part B wiring into the window is blocked on `001-app-shell` (M1) and
the agent features on M6 (plan.md, delivery steps); those tasks are in Phase 8 and stay open.

---

## Phase 1: Setup

**Purpose**: Branch, dependencies and module files

- [X] T001 On `feat/004-git-panel` (based on `main`, holding `specs/004-git-panel/`), run `git config core.hooksPath .githooks` once so commit subjects are checked, and confirm `cargo test --workspace` passes from the root `Cargo.toml` before any change
- [X] T002 Add `coris_git = { path = "crates/coris_git" }` to `[workspace.dependencies]` in `Cargo.toml`; `git2` and `tempfile` come in T038, with their first use (constitution VI), so Part A can merge alone
- [X] T003 [P] Add `coris_git.workspace = true` to `[dependencies]` in `crates/coris_ui/Cargo.toml`
- [X] T004 [P] Update the dependency table in `docs/ARCHITECTURE.md`: the Git row reads "`git2` 0.21 for reads; the `git` CLI for writes (stage, commit, discard; hooks run as in a terminal) and for fetch, pull, push" (its status and the `tempfile` row come in T038); update the module comment of `crates/coris_git/src/lib.rs` to the same split
- [X] T005 Create empty modules `rules`, `status`, `refs`, `repo` declared in `crates/coris_git/src/lib.rs`, and `git_panel`, `git_refs`, `sample_repo` declared in `crates/coris_ui/src/lib.rs`; `cargo build --workspace` passes

---

## Phase 2: Foundational (core types, trait, rules, sample repository)

**Purpose**: The trait and pure rules every story uses, and the sample implementation the panel
runs on in Part A

**⚠️ CRITICAL**: All user story phases depend on this phase

- [X] T006 In `crates/coris_git/src/lib.rs`, define `RepoStatus` (data-model.md `RepoStatus.head`, `RepoStatus.changes`, `dirty()`), `Head` (data-model.md `Head`), `Group`, `ChangeView`, `CommitAction`, `Row`, `RefKind`, `RefEntry` (data-model.md `RefEntry.kind`, `RefEntry.name`, `RefEntry.current`, `RefEntry.detail`) and `RefDetail`; extend `GitError` with the variants of data-model.md `GitError`; keep `FileChange` (data-model.md `FileChange.path`, `FileChange.kind`, `FileChange.staged`); no `git2` type in any public item (constitution V)
- [X] T007 In `crates/coris_git/src/lib.rs`, replace the `Repository` trait with the one in contracts/repository.md (`Send + Sync`, `&self` methods, `stage_all`, `discard`, `refs`, `sync`); remove `graph` and `GraphRow` from the trait's use (research R1) but keep the `GraphRow` type for `005-git-graph`; update the object-safety test
- [X] T008 [P] Write unit tests in `crates/coris_git/src/rules.rs` for `RepoStatus::dirty()` (false with no changes, true with only staged changes), `group` (data-model.md `Group` rule; `Conflicted` → `Merge` whatever `FileChange.staged` says), `commit_action` (every row of data-model.md `CommitAction`, in order), `status_letter` (data-model.md `FileChange` status letters) and `rows` for both views (data-model.md `Row`: Merge and Staged headers only when non-empty, list files at depth 0 with directory hint, tree directory rows "a / b" at depth 0 and nested files at depth 1, root files first at depth 0); the tests fail before T009
- [X] T009 Implement `group`, `commit_action`, `status_letter` and `rows` in `crates/coris_git/src/rules.rs` and re-export them from `crates/coris_git/src/lib.rs`; T008 passes
- [X] T010 [P] In `crates/coris_ui/src/sample.rs`, replace `Change` / `CHANGES` with plain data for three repositories: folder name, head, changes (path, kind, staged; the six files of the design, one of them conflicted), refs of the four kinds per repository (one repository with no stashes), the set of agent branches (at least one), one repository with no changes, and the initial expanded flags (data-model.md `RepoBlock.expanded`, Part A); colors stay out of `sample.rs` (they come from the status in the view)
- [X] T011 Implement `SampleRepository` in `crates/coris_ui/src/sample_repo.rs`: an in-memory `coris_git::Repository` seeded from one repository of `sample.rs`, behind a `Mutex`, that keeps every row of "Behavior every implementation keeps" in contracts/repository.md; `commit` returns a made-up `CommitId` and clears staged changes; `sync` returns `Ok(())`; a test-only switch makes every write return `GitError::Command` with sample output, so the error dialog can be tested (spec Clarifications 2026-12-12); a test-only constructor from a given `RepoStatus` lets window tests show a branch without upstream, a detached HEAD and a file both staged and modified again without adding them to `sample.rs`, which stays as the design draws it
- [X] T012 [P] In `crates/coris_ui/src/theme.rs`, add the constants research R8 marks new: `GIT_GROUP_INSET` 20, `GIT_NESTED_INSET` 50, `ICON_BUTTON_SIZE_SMALL` 22, `REF_PANEL_HEIGHT` 312, `REF_TAB_SIZE` 32, `REF_ITEM_INSET` 30, `REF_EMPTY_INSET` 49, and `DISABLED_OPACITY` for the Commit button's disabled look
- [X] T013 Create the `GitPanel` entity in `crates/coris_ui/src/git_panel.rs` with the fields of data-model.md `GitPanel` (`GitPanel.repos` in workspace folder order, `GitPanel.view` default `Tree`, `GitPanel.ref_kind` default `Branch`, `GitPanel.ref_expanded` default all, `GitPanel.selected`; `GitPanel.agent_branches` was removed with FR-015 in T053) and `RepoBlock` (data-model.md `RepoBlock.id` … `RepoBlock.error`); a `run(block, op)` helper that sets `RepoBlock.busy`, runs the repository call with `cx.background_spawn`, then stores the new status or `RepoBlock.error` (research R3)
- [X] T014 In `crates/coris_ui/src/lib.rs`, make `Shell` create one `GitPanel` over `SampleRepository` instances and pass it to `right_sidebar::render`; in `crates/coris_ui/src/right_sidebar.rs`, make the Changes tab render the entity inside `changes-view` and the tab chip count distinct changed paths across repositories (contracts/ui-git-panel.md, last paragraph)
- [X] T015 Provide the dialog levels the panel uses: if `013-dialogs` has landed, use its dialog module; otherwise create `crates/coris_ui/src/dialog.rs` with the destructive and error levels of research R5, following `013-dialogs`' contract (ids `dialog`, `dialog-cancel`, `dialog-confirm`, `dialog-details`), and declare it in `crates/coris_ui/src/lib.rs`

**Checkpoint**: `cargo test --workspace` passes; the Changes tab renders an empty `GitPanel`

---

## Phase 3: User Story 1 - See changes per repository (Priority: P1) 🎯 MVP

**Goal**: One collapsible block per repository with its groups, counts and status letters

**Independent Test**: With the sample data, open the Changes tab; blocks, groups, counts and
letters match `Main.dc.html` (spec User Story 1)

### Tests for User Story 1

- [X] T016 [P] [US1] Window test in `crates/coris_ui/src/git_panel.rs`: at 1440×900 the repository header `repo-<name>` is 26 high, group headers and file rows 22, `commit-field-<name>` 28, `commit-<name>` 26, the ref panel `git-refs` 312 and each `ref-tab-*` 32 (SC-002)
- [X] T017 [P] [US1] Window test in `crates/coris_ui/src/git_panel.rs`: clicking `repo-toggle-<name>` hides and shows that block's rows; a repository with no changes shows "No changes" and no toggle content (spec User Story 1, scenarios 2 and 5); with the sample repository set to fail, pressing `stage-<name>-<path>` opens the error dialog with `dialog-details`, and after Close the rows and the draft are as before (FR-012, FR-018); built from a status with no upstream, `sync-<name>` is disabled with the tooltip "No upstream branch", and from a detached HEAD with "Not on a branch" (FR-017)

### Implementation for User Story 1

- [X] T018 [US1] Render the repository header in `crates/coris_ui/src/git_panel.rs`: arrow, repository icon, name, branch from data-model.md `RepoStatus.head` (`Head::Detached` shows the short id) with `*` when `dirty()`, then the toolbar (View as list, View as tree on the first block only as in the design, Sync disabled with its tooltip when data-model.md `Head` is `Detached` or has no upstream, Stage all, More) or "No changes"; ids and colors per contracts/ui-git-panel.md
- [X] T019 [US1] Render the expanded block body in `crates/coris_ui/src/git_panel.rs` from `coris_git::rows(...)`: group headers with count badges ("Merge Changes" in `WARNING`), file rows colored by kind with the status letter right-aligned, indented from `Row` depth (0 → `CHANGE_ROW_INSET`, 1 → `GIT_NESTED_INSET`), in a `uniform_list` (research R4)
- [X] T020 [US1] Render file row selection in `crates/coris_ui/src/git_panel.rs`: clicking a row sets data-model.md `GitPanel.selected`, gives it the `SELECTED` background, and shows Open file (no effect) before the action button, plus Discard changes for a row in Changes only (spec Clarifications 2026-12-12)
- [X] T021 [US1] Open the error dialog of T015 (research R5) with data-model.md `RepoBlock.error` when a git call fails: summary as title and text, git's output under Details with Copy, Close, and "Pull and retry" for a rejected push; keep the rows, draft and staging as they were (FR-012, FR-018); while data-model.md `RepoBlock.busy` is set, the block's action buttons wait and the rest of the window responds

**Checkpoint**: User Story 1 works on its own with the sample data

---

## Phase 4: User Story 2 - Stage and unstage files (Priority: P1)

**Goal**: Move files between Changes and Staged Changes, one by one or all at once

**Independent Test**: Press `+` on a file under Changes; it moves to Staged Changes and both
counts update; `−` moves it back (spec User Story 2)

### Tests for User Story 2

- [X] T022 [P] [US2] Window test in `crates/coris_ui/src/git_panel.rs`: clicking `stage-<name>-<path>` moves the row to the staged group and updates both badges; `unstage-…` moves it back; `stage-all-<name>` empties Changes and leaves Merge Changes as it was; built with the test-only constructor of T011 from a file both staged and modified again, the file shows in both groups and the Changes tab chip counts it once; clicking `resolve-<name>-<path>` emits `OpenMerge` with that repository and path

### Implementation for User Story 2

- [X] T023 [US2] Wire `+`, `−` and Stage all in `crates/coris_ui/src/git_panel.rs` to `Repository::stage`, `unstage`, `stage_all` through `run` (T013); labels "Stage <file>" and "Unstage <file>"; a second action on the same file waits while data-model.md `RepoBlock.busy` is set
- [X] T024 [US2] Wire `↗` "Resolve <file>" in `crates/coris_ui/src/git_panel.rs` to emit `OpenMerge { repo, path }` as a GPUI event of `GitPanel`; nothing subscribes until `005-git-graph` (contracts/ui-git-panel.md)
- [X] T025 [US2] Implement Discard changes in `crates/coris_ui/src/git_panel.rs` with the dialog module of T015: open the destructive dialog of research R5 (title "Discard changes in 1 file?", Cancel focused and default, `DANGER` button "Discard 1 file"); only that button calls `Repository::discard` (FR-016)
- [X] T026 [P] [US2] Window test in `crates/coris_ui/src/git_panel.rs`: `discard-<name>-<path>` opens the dialog with `dialog-cancel` focused; Enter and `dialog-cancel` leave the file in its group; `dialog-confirm` removes it; a selected row in Staged Changes or Merge Changes shows no `discard-…` button (spec User Story 2, scenario 4)

**Checkpoint**: User Stories 1 and 2 work with the sample data

---

## Phase 5: User Story 3 - Commit staged changes (Priority: P1)

**Goal**: Type a message and commit what is staged in one repository

**Independent Test**: The Commit button label and enabled state follow the staged count and the
conflict state; committing clears the field and the staged group (spec User Story 3)

### Tests for User Story 3

- [X] T027 [P] [US3] Window test in `crates/coris_ui/src/git_panel.rs`: with staged files the button reads "Commit N staged"; after unstaging all it reads "Commit" and clicking it changes nothing; with a conflicted file it reads "Resolve conflicts first" and is disabled
- [X] T028 [P] [US3] Window test in `crates/coris_ui/src/git_panel.rs`: typing a message and pressing `commit-<name>` empties the staged group and the field; Ctrl+Enter in `commit-field-<name>` does the same; with staged files and an empty message, pressing `commit-<name>` commits nothing and focuses the field (spec User Story 3, scenario 7)

### Implementation for User Story 3

- [X] T029 [US3] Render the commit field in `crates/coris_ui/src/git_panel.rs` as an `InputState` stored in data-model.md `RepoBlock.draft`, created on first expand, 28 high on `SUNKEN` with a `BORDER_STRONG` outline and the placeholder `Message (Ctrl+Enter to commit on "<branch>")`, followed by the agent-colored "Ask the agent to write the message" button (no effect, research R7)
- [X] T030 [US3] Render the Commit button in `crates/coris_ui/src/git_panel.rs` from `coris_git::commit_action` (data-model.md `CommitAction`): label, disabled look with `DISABLED_OPACITY` from T012, and the 26-wide "More commit actions" part with no effect (FR-004, FR-008)
- [X] T031 [US3] Add a `Commit` action bound to `ctrl-enter` in the `GitPanel` key context in `crates/coris_ui/src/git_panel.rs`; button and key call `Repository::commit` with the trimmed draft only when `CommitAction::Commit`; an empty message focuses the field instead (data-model.md `CommitAction`, last paragraph); on success clear the draft, on error keep draft and staging (FR-012)

**Checkpoint**: The MVP (User Stories 1 to 3) works with the sample data

---

## Phase 6: User Story 4 - List or tree, and refs (Priority: P2)

**Goal**: Switch the change view, and browse branches, remotes, stashes and tags per repository

**Independent Test**: Toggle list and tree; select each ref tab; collapse a repository in the ref
list (spec User Story 4)

### Tests for User Story 4

- [X] T032 [P] [US4] Window test in `crates/coris_ui/src/git_panel.rs`: `view-list` shows files at inset 34 with their directory hint; `view-tree` shows directory rows; the active icon is `PRIMARY`
- [X] T033 [P] [US4] Window test in `crates/coris_ui/src/git_refs.rs`: each `ref-tab-*` changes the heading and the items; `ref-repo-<name>` collapses its items; a repository without stashes shows "No stashes"

### Implementation for User Story 4

- [X] T034 [US4] Wire `view-list` / `view-tree` in `crates/coris_ui/src/git_panel.rs` to data-model.md `GitPanel.view` for all blocks
- [X] T035 [US4] Render the ref panel in `crates/coris_ui/src/git_refs.rs`: 32-high header with four icon tabs (data-model.md `GitPanel.ref_kind`), the upper-case title, Refresh; the list grouped by repository with counts and collapsible rows (data-model.md `GitPanel.ref_expanded`); empty lines "No branches" / "No remotes" / "No stashes" / "No tags" in `SUBTLE`
- [X] T036 [US4] Render ref items in `crates/coris_ui/src/git_refs.rs`: check mark, `SELECTED` row and bright name for data-model.md `RefEntry.current`; `AGENT` dot for names in data-model.md `GitPanel.agent_branches` (removed with FR-015 in T053); the detail line formatted from data-model.md `RefEntry.detail` with the branch rules the data model lists ("merged", "↑n · age", "upstream · age", "age"), remote hosts named as the data model lists (`github.com` → "GitHub")
- [X] T037 [US4] Load refs in `crates/coris_ui/src/git_panel.rs` with `Repository::refs(GitPanel.ref_kind)` for every block on tab change and on `refs-refresh`, through `run`

**Checkpoint**: All Part A stories work; quickstart.md step 2 passes

---

## Phase 7: User Story 5 - The panel shows the real repositories (Priority: P2), core

**Goal**: `GitRepository` implements the trait against real repositories (plan.md delivery step 2)

**Independent Test**: `cargo test -p coris_git --test repository` passes on temporary
repositories (quickstart.md step 1)

### Setup for User Story 5

- [X] T038 [US5] Add `git2 = { version = "0.21", default-features = false, features = ["vendored-libgit2"] }` and `tempfile` (current 3.x) to `[workspace.dependencies]` in `Cargo.toml`; `git2.workspace = true` to `[dependencies]` and `tempfile.workspace = true` to `[dev-dependencies]` in `crates/coris_git/Cargo.toml`; in `docs/ARCHITECTURE.md`, mark the Git row in use with the feature choice of research R2 and add a `tempfile` row as a development-only dependency of `coris_git` (research R2, R6; constitution VI)

### Tests for User Story 5

- [X] T039 [P] [US5] In `crates/coris_git/tests/repository.rs`, add a helper that creates a repository in a `tempfile::TempDir` with `git2`, sets user name and email locally, isolates config (`GIT_CONFIG_NOSYSTEM=1`, temporary `HOME`), and fails with a clear message when `git` is not on `PATH` (research R6)
- [X] T040 [P] [US5] Integration tests in `crates/coris_git/tests/repository.rs` for `status`: added, modified, deleted, untracked and renamed files map to data-model.md `FileChange.kind`; a file staged then modified again appears twice (data-model.md `RepoStatus.changes`); `Head::Branch` on a branch, on an unborn branch, and `Head::Detached` with a 7-character id (data-model.md `Head`)
- [X] T041 [P] [US5] Integration tests in `crates/coris_git/tests/repository.rs` for `stage` (also a deleted file), `unstage` (also with no commit yet), `stage_all` with modified, untracked and conflicted files (the first two staged, the conflicted one untouched), `discard` of a modified and of an untracked file, `commit` (message, only staged files, `GitError::NothingToCommit` when the index equals HEAD), a path outside the repository returning `Err`, `GitRepository::open` on a plain temporary directory returning `GitError::NotARepository`, and `stage_all` on a repository whose only change is conflicted leaving it in `Merge`, unresolved (contracts/repository.md behavior table)
- [X] T042 [P] [US5] Hook tests in `crates/coris_git/tests/repository.rs`: an executable `.git/hooks/pre-commit` that prints a line and exits 1 makes `commit` return `GitError::Command` containing that line, with index and HEAD unchanged; a `commit-msg` hook that appends a line is honored in the new commit's message (research R2, R6; data-model.md `GitError`)
- [X] T043 [P] [US5] Integration tests in `crates/coris_git/tests/repository.rs` for `refs` of each `RefKind`: current branch flagged (data-model.md `RefEntry.current`), upstream and ahead count, a branch whose tip is in the default branch's history flagged merged and the default branch itself not, the default branch found from `refs/remotes/<remote>/HEAD` and else `main` then `master`, a remote URL with `user:token@` returned without it (data-model.md `RefEntry.detail`), stash message, tags
- [X] T044 [P] [US5] Integration tests in `crates/coris_git/tests/repository.rs` for `sync` with a bare repository as `origin`: a local commit is pushed; a remote commit ahead is fast-forwarded; a diverging remote commit that does not conflict is merged and the merge is pushed; a diverging remote commit that conflicts returns `GitError::Conflict` and nothing is pushed; with `origin` pointing to a path that no longer exists, `sync` returns `GitError::Command` and the local branch is unchanged; with nothing to pull or push it returns `Ok(())`; on a branch without upstream and on a detached HEAD it returns `Err` and changes nothing; `status` reports the upstream in data-model.md `Head` (FR-017)
- [X] T045 [P] [US5] Ignored test `print_status_of_current_dir` in `crates/coris_git/tests/repository.rs` that prints the current directory's status grouped by `coris_git::rows` (quickstart.md step 3)

### Implementation for User Story 5

- [X] T046 [US5] Implement `GitRepository { root, git }` in `crates/coris_git/src/repo.rs` (`git` is the program writes run, default `"git"`) opening `git2::Repository` per call (research R3); `GitRepository::open(path)` returns `GitError::NotARepository` when the path is not inside a repository
- [X] T047 [US5] Implement `status` in `crates/coris_git/src/status.rs`: map `git2` status flags to `FileChange` entries, index side and working tree side separately, conflicts as `Conflicted` with `staged: false` (data-model.md `FileChange.kind`, `FileChange.staged`), and the head (data-model.md `Head`)
- [X] T048 [US5] Implement `stage`, `unstage`, `stage_all`, `discard` and `commit` in `crates/coris_git/src/repo.rs` with the `git` commands of research R2 (one `run_git(args, stdin)` helper that runs the program in `GitRepository.git`: no shell, `current_dir` = root, paths after `--`, `GIT_TERMINAL_PROMPT=0`); check "index differs from HEAD" with `git2` before committing (`GitError::NothingToCommit`); map a non-zero exit to `GitError::Command` with trimmed stderr and stdout, a missing executable to `GitError::GitMissing` (data-model.md `GitError`), with unit tests in `repo.rs` where `git` is a path that does not exist, and where `git` is a script that prints `$GIT_TERMINAL_PROMPT` and exits 1, so the error contains `0` (FR-013); behavior per contracts/repository.md
- [X] T049 [US5] Implement `refs` in `crates/coris_git/src/refs.rs`: local branches with upstream, ahead/behind and the merged flag of data-model.md `RefEntry.detail`, remotes with URL stripped of userinfo, stashes with message, tags, each with a time where known (data-model.md `RefEntry.detail`)
- [X] T050 [US5] Implement `sync` in `crates/coris_git/src/repo.rs` with `run_git` from T048: `git pull --no-rebase --no-edit` then `git push`; stop before push when pull fails or the index has conflicts (`GitError::Conflict`); errors carry trimmed stderr (`GitError::Command`) (research R2, FR-013, FR-017)

- [X] T059 [US5] Integration tests in `crates/coris_git/tests/repository.rs` for `sync` with a bare repository as `origin` and a diverging remote commit: with `pull.rebase = true` the local commit is replayed on top of the remote one, no merge commit is made and the result is pushed; with `branch.<name>.rebase = true` the same; with neither set it still merges and pushes; with `pull.rebase = true` and a conflicting remote commit it returns `GitError::Conflict`, nothing is pushed and a rebase is in progress (`continue_rebase` and `abort_rebase` of `025-interactive-rebase` work on it) (FR-017)
- [X] T060 [US5] Change `sync` in `crates/coris_git/src/repo.rs`: read `branch.<name>.rebase`, then `pull.rebase`, with `git2`; run `git pull --rebase --no-edit` when it asks for a rebase, `git pull --no-rebase --no-edit` otherwise, then `git push` as before; update the doc comment of `Repository::sync` and the "Known differences" of `specs/004-git-panel/quickstart.md`, which no longer applies (research R2, FR-017)

**Checkpoint**: T040 to T044 pass; the core of Part B is done (T059, T060 added and done 2026-12-13)

---

## Phase 8: User Story 5, wiring (blocked)

**Purpose**: Plan delivery step 3. Leave open until the named dependency exists.

- [X] T051 [US5] Unblocked on the workspace side by `001-app-shell` (`Workspace::projects`, `coris_workspace`; `FilesPanel` already reads status for its letters) and still blocked on T054 (no real repository is wired before the trust check exists, FR-019): in `crates/coris_ui/src/lib.rs`, create one `GitRepository` per workspace folder that is a repository, in folder order (data-model.md `GitPanel.repos`), expanded when it has changes (data-model.md `RepoBlock.expanded`, Part B), instead of `SampleRepository` (FR-001, FR-009, spec edge case on non-repositories)
- [X] T052 [US5] The `coris_project::Watcher` now exists (`001-app-shell`, shared by the shell; `FsEvent::DirChanged` for the project and its `.git` directory): in `crates/coris_ui/src/git_panel.rs`, reload a block's status within 1 second of a change in its working tree or `.git/index` (FR-010, SC-005)
- [X] T053 [US5] `coris_agent` exists (`027`). FR-015 was removed (the agent dot left with the Repositories section in `024`), so `GitPanel.agent_branches` is gone. `commit-ai-<name>` reads the staged diffs off the main thread (`coris_git::patch_text`), the shell sends `coris_agent::commit_message_prompt` to the selected session of that folder as a visible turn, and fills the draft from `coris_agent::commit_message_reply` when the turn ends (FR-014), in `crates/coris_ui/src/git_panel.rs` and `agent_sessions.rs`; window test `the_selected_session_writes_the_commit_message`
- [X] T054 [US5] Use `coris_workspace::StateStore::{is_trusted, set_trusted}` (`001-app-shell`, FR-013) as the trusted folders of `015-settings-permissions` Part B: add the warning level to the dialog module of T015 unless `013-dialogs` provides it; in `crates/coris_ui/src/git_panel.rs`, before Stage, Unstage, Stage all, Discard, Commit or Sync in a folder that is not trusted, open the warning dialog of T015 (Cancel default, "Trust and continue"); only the confirm saves the folder as trusted in the user's data and runs the action; status and refs never ask (FR-019, constitution III). Window test with a restricted sample folder: Cancel leaves status unchanged, confirm runs the action and a second action does not ask

---

## Phase 9: Polish & Cross-Cutting Concerns

- [X] T055 [P] Check `crates/coris_ui/src/git_panel.rs`, `git_refs.rs` and `sample_repo.rs` for color and size literals; every value comes from `crates/coris_ui/src/theme.rs` (FR-007)
- [X] T056 Run `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` from the root `Cargo.toml` (SC-001)
- [X] T057 Run the app and walk quickstart.md step 2 at 1440×900 against `../shoal-design/coris/screens/Main.dc.html`; list every visible difference, including the dialogs (against `Dialogs.dc.html`) and the disabled Commit look, in the "Deviations from the design" table of `specs/004-git-panel/spec.md` (SC-002)
  *Accepted as done by the user on 2026-12-25, without a recorded check*
- [X] T058 [P] Update `specs/003-main-shell/contracts/ui-shell.md` to point to `specs/004-git-panel/contracts/ui-git-panel.md` for the contents of `changes-view`

---

## Dependencies & Execution Order

### Phase dependencies

- Setup (Phase 1) → Foundational (Phase 2) → user stories.
- US1 (Phase 3) is needed by US2, US3 and US4, which draw inside its blocks.
- US2 and US3 can proceed in parallel after US1 (different parts of `git_panel.rs`; coordinate
  edits to the same file).
- US4 depends on US1 only.
- US5 core (Phase 7) depends only on Phase 2 (T006, T007, T009) and can run in parallel with
  Phases 3 to 6.
- Phase 8 waits on other features; T051 also waits on T054, so real repositories are never wired without the trust check. Polish runs after the phases that are done.

### Within each story

Tests first and failing, then implementation; `run` (T013) before any wired action.

## Parallel Examples

### Phase 2

```text
T008 rules tests  |  T010 sample data  |  T012 theme constants
```

### User Story 5 (with Phases 3 to 6 running elsewhere)

```text
T038 → T039 helper → T040, T041, T042, T043, T044, T045 in parallel → T046 → T047, T049 in parallel → T048 → T050
```

### Tests inside Part A stories

```text
T016, T017 (US1)  |  T022, T026 (US2)  |  T027, T028 (US3)  |  T032, T033 (US4)
```

## Implementation Strategy

### MVP

Phases 1 and 2, then User Story 1, 2 and 3 (all P1): the designed panel with stage, unstage,
discard and commit on sample data. Stop and check quickstart.md step 2.

### Incremental delivery

1. MVP as above.
2. User Story 4: list or tree, ref panel.
3. User Story 5 core: `GitRepository` with integration tests, in parallel with 1 and 2 if staffed.
4. Phase 8 when `001-app-shell`, the trusted folders of `015-settings-permissions` and M6 land.
