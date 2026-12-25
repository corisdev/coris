---

description: "Task list for the diff view, hunk staging and branches (rest of M4)"
---

# Tasks: Diff view, hunk staging and branches

**Input**: Design documents from `specs/021-source-control-review/`

**Prerequisites**: plan.md, spec.md, research.md (R1–R11), data-model.md, contracts/core-api.md, contracts/ui.md, quickstart.md

**Tests**: Requested. Constitution II requires a test for every core behavior. `coris_git` gets integration tests against temporary repositories in `crates/coris_git/tests/diff.rs` and `crates/coris_git/tests/branch.rs` (`tempfile`, the `git` program, as `crates/coris_git/tests/repository.rs` does); window tests sit next to the UI code and use `GitRepository` over temporary repositories (research R10), as `workspace_actions.rs`'s `the_changes_tab_shows_real_repositories_and_asks_before_the_first_write` does.

**Organization**: One phase per user story, in the spec's order. Signatures are in [contracts/core-api.md](./contracts/core-api.md), UI ids and sizes in [contracts/ui.md](./contracts/ui.md), types in [data-model.md](./data-model.md), decisions in [research.md](./research.md).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1 to US3 from spec.md

## Starting state

Branch `feat/021-source-control-review` from `main` (`b0cc399`, `004` Part B wired). `coris_git::Repository` (in `crates/coris_git/src/lib.rs`) has status, stage, unstage, stage_all, discard, unstage_all, discard_all, stash, commit, refs, sync; `GitRepository` (`crates/coris_git/src/repo.rs`) reads with `git2` and writes with `run_git(args, stdin)`. `SampleRepository` (`crates/coris_ui/src/sample_repo.rs`) is `#[cfg(test)]`. In `crates/coris_ui/src/git_panel.rs` a click on a change row only selects it; `view-changes-<repo>` and `view-staged-<repo>` are disabled actions (`NOT_YET`); the header's `branch-<repo>` shows the tooltip "Checkout branch (not yet)". `CenterTab` (`crates/coris_ui/src/lib.rs`) is `Chat | Terminal | File(DocId)`; the tab bar and body are drawn in `crates/coris_ui/src/chat.rs`.

---

## Phase 1: Setup

- [X] T001 Create the empty modules `crates/coris_git/src/diff.rs` and `crates/coris_git/src/branch.rs` (declared in `lib.rs`), `crates/coris_ui/src/diff_view.rs` and `crates/coris_ui/src/branch_picker.rs` (declared in `crates/coris_ui/src/lib.rs`), and the test files `crates/coris_git/tests/diff.rs` and `crates/coris_git/tests/branch.rs` with a shared temp-repository helper copied from `crates/coris_git/tests/repository.rs` (plan.md Source Code)
- [X] T002 [P] Add the theme tokens `DIFF_HEADER_HEIGHT` (36), `SPLIT_HEADER_HEIGHT` (28), `LINE_NUMBER_WIDTH` (34), `DIFF_HUNK_INSET` (52), `DIFF_CHIP_HEIGHT` (24) and `PICKER_WIDTH` (520) in `crates/coris_ui/src/theme.rs` (contracts/ui.md, FR-014)

---

## Phase 2: Foundational (blocks every story)

- [X] T003 Add `DiffSide`, `FileDiff`, `Hunk`, `DiffLine`, `LineKind`, `BranchChoice`, `SwitchOutcome` and the `GitError` variants `WouldOverwrite { files }`, `InvalidBranchName(String)`, `Unsupported` to `crates/coris_git/src/lib.rs`, with fields exactly as data-model.md `FileDiff.path`, `FileDiff.old_path`, `FileDiff.side`, `FileDiff.status`, `FileDiff.binary`, `FileDiff.hunks`, `FileDiff.old_text`, `FileDiff.new_text`, `FileDiff.added`, `FileDiff.removed`, `FileDiff.new_file`, `FileDiff.deleted_file`, `FileDiff.old_mode`, `FileDiff.new_mode`, `Hunk.index`, `Hunk.old_start`, `Hunk.old_lines`, `Hunk.new_start`, `Hunk.new_lines`, `Hunk.header`, `Hunk.lines`, `DiffLine.kind`, `DiffLine.old_no`, `DiffLine.new_no`, `DiffLine.text`, `DiffLine.no_newline`, `DiffLine.old_range`, `DiffLine.new_range`, `BranchChoice.name`, `BranchChoice.remote`, `BranchChoice.current`, `BranchChoice.upstream`, `BranchChoice.time`; `DiffSide::from_group` for `Group::Unstaged` and `Group::Staged` only (data-model.md `DiffSide`)
- [X] T004 Add the methods `diff`, `branch_choices`, `stage_hunk`, `unstage_hunk`, `discard_hunk`, `switch`, `create_branch`, `stash_and_switch`, `migrate_and_switch`, `force_switch` to `coris_git::Repository` in `crates/coris_git/src/lib.rs` per contracts/core-api.md; stub them in `GitRepository` (`crates/coris_git/src/repo.rs`, `Err(Unsupported)` until their tasks) and implement them in `crates/coris_ui/src/sample_repo.rs` as `Err(GitError::Unsupported)` (research R10); `cargo test --workspace` still passes

**Checkpoint**: the workspace builds with the new types; every story can start.

---

## Phase 3: User Story 1 - Read a changed file as a diff (Priority: P1) 🎯 MVP

**Goal**: A click on a change row opens a diff tab in Unified or Split mode with syntax colors, kept current.

**Independent Test**: quickstart.md step 3.

### Tests for User Story 1

- [X] T005 [P] [US1] Integration tests in `crates/coris_git/tests/diff.rs` (contracts/core-api.md, Tests, Diff): a modified file with two hunks (ranges, line numbers, `added`/`removed`, `old_text`/`new_text` and each line's `old_range`/`new_range` slice to its text), added (staged side), deleted, untracked (one hunk, `old_text = None`), renamed with edits (`old_path` set), binary (`binary`, no hunks), no newline at end (`no_newline`), CRLF, a path with no change (no hunks), Staged side in a repository without commits, a path outside the root refused; and that `diff` runs nothing from the repository: a `diff.external` and a `textconv` in `.git/config` pointing to a script that writes a marker file, marker absent afterwards (FR-015)

### Implementation for User Story 1

- [X] T006 [US1] Implement `GitRepository::diff` in `crates/coris_git/src/diff.rs` per research R1 and R2: `diff_index_to_workdir` (untracked included with content, recursive, pathspec = path, `disable_pathspec_match` off) for `DiffSide::Unstaged`, `diff_tree_to_index` from HEAD's tree (none when unborn) for `DiffSide::Staged`, 3 lines of context, `find_similar` for renames; convert each `git2::Patch` to `FileDiff` filling data-model.md `FileDiff.old_text`, `FileDiff.new_text` (index blob / HEAD blob / working file, `None` when absent or binary) and `DiffLine.old_range`, `DiffLine.new_range` (byte offsets of each line in those texts); no `git2` type in a public signature (constitution V)
- [X] T007 [US1] `CenterTab::Diff(DiffId)` in `crates/coris_ui/src/lib.rs`; `Diffs` entity and `DiffTab` in `crates/coris_ui/src/diff_view.rs` with data-model.md `DiffKey`, `DiffTab.id`, `DiffTab.key`, `DiffTab.repo`, `DiffTab.diffs`, `DiffTab.busy`, `DiffTab.error`, `Diffs.mode`: `open(key, repo)` returns the existing tab for a key or creates one and reads it on the background executor (research R8); `close(id)`; `editor::center_tab_id` covers `center-tab-diff-<id>`; the shell's `previous` tab logic of `editing.rs` treats a closed diff tab like a closed file tab
- [X] T008 [US1] In `crates/coris_ui/src/git_panel.rs`, emit `OpenDiff { repo: RepoId, key: DiffKey }` on a click on a row of Changes or Staged Changes (keep the selection; Merge rows only select, spec edge case); in `crates/coris_ui/src/lib.rs` subscribe and call `Diffs::open` with the block's `repo` and `root`, then `select_center(CenterTab::Diff(id))` (FR-001, contracts/ui.md Opening a diff)
- [X] T009 [US1] Draw diff tabs in the center tab bar after the file tabs in `crates/coris_ui/src/chat.rs`: label "<file> (Working Tree)" / "<file> (Index)" / "Changes" / "Staged Changes" (research R8), active style and close mark as `file_tab`; the body shows `diff_view::render` for `CenterTab::Diff`
- [X] T010 [US1] Flatten a `FileDiff` into data-model.md `DisplayRow` for Unified (`FileHeader` for group tabs, `HunkHeader`, `Unified`, `Binary`, `Empty`) in `crates/coris_ui/src/diff_view.rs` as a pure function with unit tests (two hunks, binary, empty, group of two files)
- [X] T011 [US1] Render the header and Unified body in `crates/coris_ui/src/diff_view.rs` per contracts/ui.md Diff tab: `diff-header` (36; path, "Index compared with working tree" / "HEAD compared with index", chips `diff-mode-unified` / `diff-mode-split`), `diff-lines` as a `uniform_list` of `LINE_HEIGHT_CODE` rows, line number column 34 in `LINE_NUMBER`, signs and tints from `SUCCESS`/`DANGER`/`ADDED_BACKGROUND`/`REMOVED_BACKGROUND`, hunk headers on `ELEVATED` with the 52 inset, `diff-binary` and `diff-empty` states (FR-003, FR-014)
- [X] T012 [US1] Split mode in `crates/coris_ui/src/diff_view.rs` per research R9: pair each block of removed and added lines side by side, pad the shorter side with empty rows on `PANEL`, two equal columns divided by `BORDER`, headers `diff-split-old` ("Index" or "HEAD <short id>") and `diff-split-new` ("Working tree" or "Index", `+N` in `SUCCESS`, `-M` in `DANGER`) of `SPLIT_HEADER_HEIGHT`; unit test of the pairing; the chips switch `Diffs.mode` for every tab (US1 scenarios 6 and 7)
- [X] T013 [US1] Syntax colors in `crates/coris_ui/src/diff_view.rs` per research R2: on the background executor, one `SyntaxHighlighter` per side over `FileDiff.old_text` / `FileDiff.new_text` with `coris_project::doc::language_for(path)` and `syntax::one_dark_pro()`, cut into per-line styles by `DiffLine.old_range` / `DiffLine.new_range`, stored in `DiffTab.styles`; lines render plain until the styles arrive (FR-004)
- [X] T014 [US1] Keep diffs current in `crates/coris_ui/src/diff_view.rs` and `crates/coris_ui/src/lib.rs`: when the git panel finishes a status read of a repository (add a `StatusChanged(RepoId)` event to `GitPanel::finish` in `crates/coris_ui/src/git_panel.rs`), every diff tab of that root reads again; a tab whose file has no change left shows `diff-empty` (FR-005, US2 scenario 5, research R8)
- [X] T015 [US1] Enable `view-changes-<repo>` and `view-staged-<repo>` in `crates/coris_ui/src/git_panel.rs` (no longer `NOT_YET`): they emit `OpenDiff` with `DiffKey::Group`, and `Diffs` reads one `FileDiff` per file of the group in status order (FR-006)
- [X] T016 [US1] Window tests in `crates/coris_ui/src/diff_view.rs` over a temporary repository (modified file with two hunks, untracked file): clicking `file-<repo>-changes-list.txt` opens `center-tab-diff-…` with two `hunk-<n>` rows; a second click does not open a second tab; the Staged row opens a separate tab; `diff-mode-split` shows `diff-split-old` and `diff-split-new` and the mode applies to another diff tab; header height 36, split header 28, row height 21; after writing the file and running the shell's `on_fs_event`, the tab shows the new line; View Changes opens one tab with a `diff-file-<path>` per file

**Checkpoint**: US1 works alone: a user reads any change as a diff.

---

## Phase 4: User Story 2 - Stage, unstage or discard one hunk (Priority: P1)

**Goal**: Hunk actions on each hunk header, safe and reported.

**Independent Test**: quickstart.md step 4.

### Tests for User Story 2

- [X] T017 [P] [US2] Integration tests in `crates/coris_git/tests/diff.rs` (contracts/core-api.md, Tests): `hunk_patch` of each hunk passes `git apply --cached --check`; stage hunk 1 of 2 → the staged diff has hunk 1 only, the unstaged diff hunk 2 only; unstage it → index equals HEAD; discard hunk 2 → the file has hunk 1's change only; a file without newline at end stages correctly; stage of an untracked file adds it; discard of an untracked file deletes it; a hunk read before the file changed again is refused and index and file are unchanged; a `Staged` diff passed to `stage_hunk` and an index out of range are refused without running git

### Implementation for User Story 2

- [X] T018 [US2] Implement `hunk_patch` in `crates/coris_git/src/diff.rs` per research R3 from data-model.md `FileDiff.path`, `FileDiff.old_path`, `FileDiff.new_file`, `FileDiff.deleted_file`, `FileDiff.old_mode`, `FileDiff.new_mode`, `Hunk.header`, `Hunk.lines`, `DiffLine.no_newline` (`\ No newline at end of file` after such a line)
- [X] T019 [US2] Implement `stage_hunk`, `unstage_hunk`, `discard_hunk` in `crates/coris_git/src/repo.rs` per contracts/core-api.md Writes: check the side and `Hunk.index` first, then `run_git` with the patch on stdin (`git apply --cached`, `--cached --reverse`, `--reverse`, each with `--whitespace=nowarn -`); untracked files use `git add --` and `004`'s `discard` (research R3)
- [X] T020 [US2] Hunk hover actions in `crates/coris_ui/src/diff_view.rs` per contracts/ui.md Diff tab and Hunk actions: on each `hunk-<n>` row a group hover showing `hunk-stage-<n>` (Unstaged side) or `hunk-unstage-<n>` (Staged side) and `hunk-discard-<n>` (Unstaged side only); in Split they sit in the new column (US2 scenarios 4 and 8)
- [X] T021 [US2] Run hunk calls through the git panel so they share its trust check, busy state, error dialog and reload: add `Op::StageHunk`, `Op::UnstageHunk`, `Op::DiscardHunk` carrying the `FileDiff` and hunk index to `crates/coris_ui/src/git_panel.rs` (`writes()` true), and a public `GitPanel::run_hunk(repo, op, window, cx)` called by the diff view; the failure title names the action ("Couldn't stage the hunk"), and the diff reads again after success or failure (FR-007, FR-012, FR-013, US2 scenarios 6 and 7)
- [X] T022 [US2] Discard hunk asks first in `crates/coris_ui/src/dialog.rs` and `crates/coris_ui/src/diff_view.rs`: the destructive level, title "Discard this change in <file>?", "This can't be undone.", Cancel default, confirm "Discard hunk"; only the confirm runs `Op::DiscardHunk` (FR-008, US2 scenario 3)
- [X] T023 [US2] Window tests in `crates/coris_ui/src/diff_view.rs` over a temporary repository with two hunks in one file: hovering `hunk-0` shows `hunk-stage-0` and `hunk-discard-0`; Stage hunk puts the file in both `file-<repo>-staged-…` and `file-<repo>-changes-…` and the open diff shows one hunk; the Staged tab offers `hunk-unstage-0` and no discard; Discard asks, Enter cancels, confirm discards; in an untrusted folder the first hunk action opens the trust dialog; staging the last hunk shows `diff-empty`

**Checkpoint**: US1 + US2: a user reviews and accepts a change hunk by hunk.

---

## Phase 5: User Story 3 - Switch to a branch or create one (Priority: P1)

**Goal**: The repository header's branch button opens a picker that switches and creates branches, with the four choices when git refuses.

**Independent Test**: quickstart.md step 5.

### Tests for User Story 3

- [X] T024 [P] [US3] Integration tests in `crates/coris_git/tests/branch.rs` (contracts/core-api.md, Tests) with a bare "remote" repository in the temp directory: `branch_choices` order (current first, local by time, remote by time) and `origin/HEAD` left out; switch local; switch remote creates a tracking branch (`git branch -vv`); switch remote with an existing local branch; switching to the current branch runs nothing; create at HEAD keeps local changes; create from a branch; `is_valid_branch_name` refuses `""`, `bad..name`, `a b`, `-x`, accepts `fix/x`; a refused switch returns `WouldOverwrite` listing the files (tracked and untracked collisions) and leaves the repository unchanged; stash & switch leaves one stash and a clean tree on the new branch; migrate brings the changes; migrate with conflicts returns `MigratedWithConflicts` and keeps the stash; force switch discards

### Implementation for User Story 3

- [X] T025 [P] [US3] Implement `branch_choices` in `crates/coris_git/src/branch.rs` with `git2` per research R7 and data-model.md `BranchChoice.name`, `BranchChoice.remote`, `BranchChoice.current`, `BranchChoice.upstream`, `BranchChoice.time` (order rule of data-model.md `BranchChoice`); `is_valid_branch_name` with `git2::Branch::name_is_valid` returning `InvalidBranchName(reason)` (research R6)
- [X] T026 [US3] Implement `switch` and `create_branch` in `crates/coris_git/src/repo.rs` per research R5 and contracts/core-api.md (local: `git switch <name>`; remote `r/x`: `git switch x` when local `x` exists, else `git switch --track r/x`; create: name check, then `git switch -c <name> [<start>]`); parse git's "would be overwritten" messages (tracked and untracked) into `GitError::WouldOverwrite { files }` in `crates/coris_git/src/branch.rs` with unit tests on captured git output
- [X] T027 [US3] Implement `stash_and_switch`, `migrate_and_switch`, `force_switch` in `crates/coris_git/src/repo.rs` per research R5 (stash message "Coris: changes from <old branch>", `--include-untracked`; migrate pops and returns `SwitchOutcome::MigratedWithConflicts` when the pop conflicts; force uses `--discard-changes`)
- [X] T028 [US3] `BranchPicker` in `crates/coris_ui/src/branch_picker.rs` per data-model.md `BranchPicker.repo`, `BranchPicker.query`, `BranchPicker.step`, `BranchPicker.choices`, `BranchPicker.highlighted`, `BranchPicker.error` and contracts/ui.md Branch button and picker: overlay `branch-picker` (520 wide, under the title bar, centered), field `branch-picker-input`, rows `branch-create`, `branch-create-from`, sections and `branch-row-<name>` of `MENU_ITEM_HEIGHT` with icon, name, age, current check; case-insensitive substring filter that keeps the create rows; Up/Down/Enter/Escape and click outside; steps `NewName`, `NewNameFrom`, `PickStart` with `branch-picker-error` from `is_valid_branch_name` and the existing-name check
- [X] T029 [US3] Enable `branch-<repo>` in `crates/coris_ui/src/git_panel.rs` (tooltip "Switch branch"; detached HEAD shows the short id): it emits `OpenBranchPicker(RepoId)`; the shell in `crates/coris_ui/src/lib.rs` loads `branch_choices` on the background executor and shows the picker (FR-009)
- [X] T030 [US3] Run switch and create through the git panel: `Op::Switch(BranchChoice)`, `Op::CreateBranch { name, start }`, `Op::StashAndSwitch`, `Op::MigrateAndSwitch`, `Op::ForceSwitch` in `crates/coris_ui/src/git_panel.rs` (`writes()` true, `reloads_refs()` true) so the trust check, busy state, error dialog and status/ref reload apply; the picker closes on success; a create error from git goes to `branch-picker-error` instead of the dialog (FR-010, FR-011, FR-012, FR-013, US3 scenarios 3 to 6 and 9)
- [X] T031 [US3] Switch refused dialog in `crates/coris_ui/src/dialog.rs` per contracts/ui.md Switch refused dialog: on `GitError::WouldOverwrite` open the confirm level with the file list (first 10, "and N more"), `dialog-cancel` (default), `dialog-stash`, `dialog-migrate`, `dialog-force`; Force opens the destructive level "Discard local changes to N files?" before `Op::ForceSwitch`; `MigratedWithConflicts` pushes the warning notification (FR-016, US3 scenario 8)
- [X] T032 [US3] Window tests in `crates/coris_ui/src/branch_picker.rs` over a temporary repository with `main`, `topic` and a remote: `branch-main` opens `branch-picker` with the create rows and `branch-row-topic`; typing `TOP` leaves `branch-row-topic`; Enter switches and the header label becomes `topic`; Create new branch… with `bad..name` shows `branch-picker-error`, with `fix/x` creates and switches; a colliding local change opens the switch dialog, Cancel leaves the branch, Stash & Switch switches and `git stash list` has one entry; the first switch in an untrusted folder asks for trust

**Checkpoint**: all three stories work; M4's "done when" (a full commit without leaving the app, on a new branch, reviewed hunk by hunk) can be walked.

---

## Phase 6: Polish & Cross-Cutting Concerns

- [X] T033 [P] Check `crates/coris_ui/src/diff_view.rs` and `crates/coris_ui/src/branch_picker.rs` for color and size literals; every value comes from `crates/coris_ui/src/theme.rs` (FR-014)
- [X] T034 [P] Update `docs/ARCHITECTURE.md`: M4 **done** (`004-git-panel`, `021-source-control-review`), and the Source control section names diff, hunk staging and branch switch/create
- [X] T035 [P] Add to `specs/004-git-panel/spec.md` Clarifications that the single click on a change row now opens the diff of `021` and that View Changes, View Staged Changes and the branch button are wired there
- [X] T036 Run `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` (SC-001)
- [X] T037 Walk quickstart.md steps 2 to 6 at 1440×900 against `../shoal-design/coris/screens/SourceControl.dc.html`; record every visible difference in the Deviations table of `specs/021-source-control-review/spec.md` and set its Status to Implemented (SC-002, SC-004)
  *Accepted as done by the user on 2026-12-25, without a recorded check*

---

## Dependencies & Execution Order

- Phase 1 → Phase 2 → stories. T003 before T004; T004 before every story.
- **US1** (T005–T016): T006 before T007; T007 before T008, T009; T010 before T011, T012; T013 and T014 after T011; T015 after T014.
- **US2** (T017–T023) needs US1's diff tab (T011) for the UI; its core (T017–T019) only needs Phase 2. T018 before T019; T021 before T022.
- **US3** (T024–T032) needs only Phase 2: it does not touch the diff view. T025 and T026 before T028–T030; T030 before T031.
- Polish after the stories it checks.

### Parallel opportunities

- T002 with T001.
- Core tests T005, T017, T024 can be written in parallel (different files).
- US3 can be built in parallel with US1/US2 (different modules: `branch.rs`, `branch_picker.rs` vs `diff.rs`, `diff_view.rs`), meeting only in `git_panel.rs` (`Op` variants) and `lib.rs` (wiring).
- T033, T034, T035 in parallel.

## Implementation Strategy

1. **MVP**: Phases 1–3 (US1): reading diffs from the Changes tab is useful on its own for reviewing agents.
2. **Increment**: US2 (hunk actions) on top of the diff tab.
3. **Increment**: US3 (branches), independent of the diff view.
4. Polish and the visual walk; then squash onto `main` as one commit for `021` when the user asks.
