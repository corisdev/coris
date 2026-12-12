---

description: "Task list for the Git operations of the Git Graph"
---

# Tasks: Git operations of the Git Graph

**Input**: Design documents from `specs/023-graph-git-operations/`

**Prerequisites**: plan.md, spec.md, research.md (R1–R7), data-model.md, contracts/core-api.md, contracts/ui.md, quickstart.md

**Tests**: Requested, because constitution II requires a test for every core behavior.
- Pure helpers get unit tests next to their code.
- Writes get integration tests in `crates/coris_git/tests/operations.rs`. These use temporary repositories and the helpers of `crates/coris_git/tests/common/mod.rs`.
- Window tests sit in `crates/coris_ui/src/graph_view.rs` and use `GitRepository` over temporary repositories, as the `005` tests there do.

**Organization**: There is one phase per user story: US1 (tag, merge, reset, P1) and US2 (fetch and find, P2).
- Signatures are in [contracts/core-api.md](./contracts/core-api.md).
- Element ids, texts and sizes are in [contracts/ui.md](./contracts/ui.md).
- Types and rules are in [data-model.md](./data-model.md).
- Decisions are in [research.md](./research.md).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1, US2 from spec.md

## Starting state

The work starts from `feat/005-git-graph` (`055a731`).
- In `crates/coris_ui/src/graph_view.rs`, `graph_commit_menu` draws `graph-menu-tag`, `graph-menu-merge`, `graph-menu-rebase` and `graph-menu-reset` faded, with `action: None`.
- The toolbar (`graph_toolbar`) ends with the legend and `graph-refresh`, and has no Find or Fetch button.
- In the git panel (`crates/coris_ui/src/git_panel.rs`), `CommitOp` is `Copy` and has `Checkout`, `CherryPick` and `Revert`.
- `dialog.rs` has `Level::{Warning, Destructive, Error}`.
- `pick_or_revert` in `crates/coris_git/src/repo.rs` aborts whenever the state file exists after a failure.

---

## Phase 1: Setup

- [X] T001 Create `crates/coris_git/tests/operations.rs` with `mod common;` and a `require_git()` guard as in `crates/coris_git/tests/graph.rs` (plan.md Source Code)
- [X] T002 [P] Add the theme token `GRAPH_FIND_HEIGHT` (32) to `crates/coris_ui/src/theme.rs` (contracts/ui.md Toolbar). Register any of `Search`, `Cloud`, `Info` and `LoaderCircle` that is not yet bundled in `icon_assets!(ExtraIcons, …)` in `crates/coris_ui/src/assets.rs`; the dialog badge and the toolbar buttons use them.

---

## Phase 2: Foundational (blocks every story)

- [X] T003 Add the core types to `crates/coris_git/src/lib.rs` and re-export them:
  - data-model.md `ResetMode` (`Soft`, `Mixed`, `Hard`, `Default` = `Mixed`);
  - data-model.md `GitError` additions `InvalidTagName(String)`, `AlreadyMerged` and `MergeConflict(String)`, whose messages are the texts of contracts/ui.md `merge`.
- [X] T004 Add `create_tag`, `merge_commit`, `reset` and `fetch` to `coris_git::Repository` in `crates/coris_git/src/lib.rs`, per contracts/core-api.md. Then:
  - stub them in `GitRepository` (`crates/coris_git/src/repo.rs`) with `Err(GitError::Unsupported)` until their tasks;
  - make them answer `Unsupported` in `crates/coris_ui/src/sample_repo.rs`;
  - check that `cargo test --workspace` still passes.
- [X] T005 Guard the abort in `pick_or_revert` in `crates/coris_git/src/repo.rs`. Record whether `CHERRY_PICK_HEAD` or `REVERT_HEAD` exists before running git, and abort only when it was absent before and exists after (research R2, contracts/core-api.md Change to `005`). Add an integration test in `crates/coris_git/tests/operations.rs`: a cherry-pick left in progress by the `git` program is not aborted by a second `cherry_pick` call.
- [X] T006 In `crates/coris_ui/src/git_panel.rs`:
  - make `CommitOp` `Clone` instead of `Copy` (data-model.md `CommitOp`);
  - add `Level::Info` to `crates/coris_ui/src/dialog.rs`, using the info badge (`IconName::Info`, `PRIMARY` tint on its soft background) in `frame` (research R6);
  - check that the workspace builds.

**Checkpoint**: the workspace builds with the new types and trait methods, and both stories can start.

---

## Phase 3: User Story 1 - Tag, merge and reset from a commit (Priority: P1) 🎯 MVP

**Goal**: Add Tag…, Merge into current branch… and Reset current branch to this Commit… work from the commit menu. Each opens a dialog, passes the trust check, and leaves the repository unchanged on failure.

**Independent Test**: Run quickstart.md section 3, items 1 to 4.

### Tests for User Story 1

- [X] T007 [P] [US1] Unit tests in `crates/coris_git/src/branch.rs` for `is_valid_tag_name` (contracts/core-api.md Tests):
  - it accepts `v1.0.0` and `release/2026-12`;
  - it refuses an empty name, `-x`, `a b`, `a..b` and `x.lock`, each with an `InvalidTagName` text.
- [X] T008 [P] [US1] Unit tests in `crates/coris_git/src/lib.rs` for data-model.md `RepoStatus::discarded_by_hard_reset`:
  - a staged file, an unstaged file and a conflicted file each count;
  - a file both staged and modified counts once;
  - untracked files do not count.
- [X] T009 [P] [US1] Integration tests in `crates/coris_git/tests/operations.rs` (contracts/core-api.md Tests, Tag, Merge, Reset; SC-003):
  - **Tag**:
    - a lightweight tag points at the commit;
    - an annotated tag carries its message, including one that starts with `-`;
    - an existing name gives `Command` containing "already exists";
    - an invalid name gives `InvalidTagName` and creates nothing.
  - **Merge**:
    - a clean merge makes a commit with the parents old HEAD and `id`;
    - when a fast-forward is possible, a merge commit is still made;
    - a conflict returns `MergeConflict` and leaves HEAD, the index, the files and the absence of `MERGE_HEAD` unchanged;
    - HEAD or an ancestor gives `AlreadyMerged`;
    - an unrelated local change survives both a clean merge and an aborted one;
    - a merge already in progress is not aborted.
  - **Reset**:
    - Soft keeps the index;
    - Mixed unstages and keeps the files;
    - Hard restores tracked files and keeps untracked ones;
    - the branch tip equals `id` in each mode.

### Implementation for User Story 1

- [X] T010 [US1] Implement `is_valid_tag_name` in `crates/coris_git/src/branch.rs` per data-model.md `is_valid_tag_name`, using `git2::Reference::is_valid_name("refs/tags/<name>")` (research R1).
- [X] T011 [US1] Implement `RepoStatus::discarded_by_hard_reset` in `crates/coris_git/src/lib.rs` per data-model.md `RepoStatus::discarded_by_hard_reset`.
- [X] T012 [US1] Implement `GitRepository::create_tag` in `crates/coris_git/src/repo.rs` per contracts/core-api.md and research R1:
  - check `is_valid_tag_name` first;
  - without a message run `git tag <name> <id>`;
  - with a non-empty trimmed message run `git tag -a -F - <name> <id>`, with the message on stdin through `run_git`.
- [X] T013 [US1] Implement `GitRepository::merge_commit` in `crates/coris_git/src/repo.rs` per contracts/core-api.md and research R2:
  - with `git2`, check that HEAD exists and that `id` is neither HEAD nor an ancestor of it (`graph_descendant_of`); otherwise return `AlreadyMerged`;
  - record whether `MERGE_HEAD` exists, then run `git merge --no-ff --no-edit <id>`;
  - on failure, run `git merge --abort` only when `MERGE_HEAD` is new and return `MergeConflict(output)`; other failures return `Command(output)`.
- [X] T014 [US1] Implement `GitRepository::reset` in `crates/coris_git/src/repo.rs`: `git reset -q --soft|--mixed|--hard <id>` from data-model.md `ResetMode` (research R3).
- [X] T015 [US1] In `crates/coris_ui/src/git_panel.rs`:
  - add data-model.md `CommitOp` variants `Tag { name, message }`, `Merge` and `Reset(ResetMode)`, and the `Op`s `AddTag { id, name, message }`, `Merge(id)` and `Reset(id, mode)`;
  - map the new variants in `run_commit_op` and `Op::apply`;
  - make the new `Op`s count in `writes()` (trust check) and `reloads_refs()`;
  - add `failure` titles "Couldn’t add the tag", "Couldn’t merge the commit" and "Couldn’t reset the branch";
  - for `MergeConflict`, set the message to "The merge stopped on conflicts and was undone. Nothing changed.";
  - for `AlreadyMerged`, set the message to "<branch> already contains this commit. Nothing was merged." (contracts/ui.md `merge`).
- [X] T016 [P] [US1] Add `dialog::add_tag` to `crates/coris_ui/src/dialog.rs` per contracts/ui.md `add_tag`:
  - info level, with the title "Add tag at <short id>";
  - `dialog-tag-name`, focused, using a `gpui_kit::component::input::InputState` created by the caller;
  - `dialog-tag-error` showing `is_valid_tag_name` once the name is not empty;
  - `dialog-tag-message`, a 3-line input;
  - "Add Tag" as the default button, disabled while the name is invalid; Enter in the name field confirms;
  - the callback receives `(name, Option<message>)`.
- [X] T017 [US1] Add `dialog::merge` to `crates/coris_ui/src/dialog.rs` per contracts/ui.md `merge`:
  - info level, with the title "Merge <short id> into <branch>?" ("HEAD" when detached);
  - the summary in the code font, then the line about the merge commit;
  - "Merge" as the default button.
- [X] T018 [US1] Add `dialog::reset` to `crates/coris_ui/src/dialog.rs` per contracts/ui.md `reset`:
  - warning level, with the title "Reset <branch> to <short id>?";
  - radios `dialog-reset-soft`, `dialog-reset-mixed` and `dialog-reset-hard` from `gpui_kit::component::radio`, with Mixed selected first and Hard's label in `DANGER`;
  - "Reset" turns `DANGER` while Hard is selected, and Cancel is the default;
  - the callback receives the data-model.md `ResetMode`.
- [X] T019 [US1] Wire the three menu entries in `graph_commit_menu` in `crates/coris_ui/src/graph_view.rs`. Each gets an action that closes the menu and opens its dialog through new `Shell` methods `graph_tag`, `graph_merge` and `graph_reset`:
  - those methods read the head label from the shown block's status, and the short id and summary from `Graph.rows`;
  - on confirm, they call `GitPanel::run_commit_op` with the matching `CommitOp`;
  - for Hard, `graph_reset` reads `repo.status()` on the background executor and counts with `discarded_by_hard_reset()` from that read, never from `block.status`. With N > 0 it opens `dialog::destructive` ("Discard local changes to N file(s)?", "This can’t be undone. Untracked files are kept.", "Reset and discard"). When the read fails, it opens the failure dialog and does not reset (FR-003);
  - `graph-menu-rebase` stays faded;
  - while the shown block is `busy`, the write entries (Tag, Checkout, Cherry Pick, Revert, Merge, Reset) are faded and do nothing (contracts/ui.md Commit menu).
- [X] T020 [US1] Window tests in `crates/coris_ui/src/graph_view.rs` (contracts/ui.md Window tests 1 to 3 and 6):
  - Add Tag: an invalid name shows `dialog-tag-error`; a valid name creates the tag, and its chip appears on the row after the reload;
  - Merge from the menu adds a merge commit at the top; a conflicting merge opens the error dialog and leaves HEAD unchanged;
  - Reset Hard with one modified file asks the second confirmation naming 1 file, and Cancel changes nothing; Reset Mixed runs without a second dialog;
  - Reset Hard while the block's cached status is `None` (cleared in the test) still asks the second confirmation with the right count;
  - while the block is busy, the write entries of the menu are faded;
  - in an untrusted source, Tag, Merge and Reset open the trust dialog first.

**Checkpoint**: User Story 1 works on its own, and quickstart.md section 3 passes.

---

## Phase 4: User Story 2 - Fetch and Find (Priority: P2)

**Goal**: The toolbar's Fetch button fetches the remotes without blocking the window and rebuilds the graph after. Find marks and steps through the loaded rows that match.

**Independent Test**: Run quickstart.md section 4, items 1 to 4.

### Tests for User Story 2

- [X] T021 [P] [US2] Unit tests in `crates/coris_git/src/lib.rs` for data-model.md `CommitInfo::matches` (contracts/core-api.md Tests):
  - a substring of the summary matches in another case;
  - a word of the body, the author name, the author email and a 7-character id prefix each match;
  - a hash substring that is not a prefix does not match;
  - an empty or blank query does not match.
- [X] T022 [P] [US2] Integration tests in `crates/coris_git/tests/operations.rs` (contracts/core-api.md Tests, Fetch), using `common`'s `with_origin` and `other_clone`:
  - a commit pushed by another clone appears under `refs/remotes/origin`;
  - with `prune`, a branch deleted on the origin disappears;
  - an unreachable remote URL gives `Command`.

### Implementation for User Story 2

- [X] T023 [US2] Implement `CommitInfo::matches` in `crates/coris_git/src/lib.rs` per data-model.md `CommitInfo::matches`.
- [X] T024 [P] [US2] Implement `GitRepository::fetch` in `crates/coris_git/src/repo.rs`: `git fetch --all`, plus `--prune` when `prune` is true (research R4).
- [X] T025 [US2] Add Fetch to the git panel in `crates/coris_ui/src/git_panel.rs`:
  - `Op::Fetch`, which applies `repo.fetch(false)` and counts in `writes()` and `reloads_refs()`;
  - `pub(crate) fn run_fetch(repo)`;
  - the flag data-model.md `RepoBlock.fetching`, set when `Op::Fetch` starts in `run` and cleared in `finish`;
  - the `failure` title "Fetch failed".

  `finish` already emits `StatusChanged`, which reloads the graph (FR-004).
- [X] T026 [US2] Add the Fetch button to `graph_toolbar` in `crates/coris_ui/src/graph_view.rs` per contracts/ui.md Toolbar:
  - `graph-find` (magnifier) and `graph-fetch` (cloud, tooltip "Fetch from remotes") go before `graph-refresh`;
  - `graph-fetch` calls `run_fetch` for the shown repository;
  - while the block's `fetching` flag is true, the button shows a loader icon, uses the tooltip "Fetching…" and does nothing.
- [X] T027 [US2] Add Find state to the `Graph` entity in `crates/coris_ui/src/graph_view.rs`: data-model.md `Graph.find` with `Find.query`, `Find.matches` and `Find.current`.
  - `open_find(window)` creates the input and focuses it; `close_find()` clears it.
  - `matches` is recomputed with `CommitInfo::matches` on each `InputEvent::Change` and after each page loads, keeping `current` on the same commit when possible (data-model.md `Find.current`).
  - `find_step(forward)` wraps and scrolls the list to reveal the current row without changing `selected`.
- [X] T028 [US2] Render the find bar in `crates/coris_ui/src/graph_view.rs` per contracts/ui.md Toolbar:
  - `graph-find-bar` is `GRAPH_FIND_HEIGHT` high and sits between the toolbar and `graph-header`;
  - it holds `graph-find-input`, `graph-find-count` ("N of M", "N of M+" while the walk is not done, or "No results"), `graph-find-prev`, `graph-find-next` and `graph-find-close`;
  - matching rows get the `MATCH_HIGHLIGHT` background, and the current match also gets a 2 px `PRIMARY` bar at its left edge;
  - keys: Enter and Shift+Enter step through the matches; Escape closes the bar and gives focus back to the table;
  - add the action `FindInGraph` to `actions!(graph, …)` and bind `cmd-f` (macOS) or `ctrl-f` (Linux) in `init`, in the graph's key context (the same `cfg` split as `crates/coris_ui/src/searching.rs`), so it is listed by `017-settings-keymap`; `graph-find` dispatches the same action (research R7).
- [X] T029 [US2] Window tests in `crates/coris_ui/src/graph_view.rs` (contracts/ui.md Window tests 4 to 6; SC-004):
  - **Fetch**: in a clone whose origin has a new commit, pressing `graph-fetch` shows the progress state, the table still scrolls and selects while it runs, then the remote chip moves to the new commit;
  - **Fetch failure**: with a bad URL, the error dialog "Fetch failed" opens;
  - **Find**: typing marks the matching rows and sets the count; Enter moves the current match; Escape removes the bar and the marks, and the selection is unchanged;
  - **Trust**: in an untrusted source, Fetch opens the trust dialog first.

**Checkpoint**: Both stories work, and quickstart.md section 4 passes.

---

## Phase 5: Polish & Cross-Cutting Concerns

- [X] T030 [P] Add the Deviations table of plan.md (dialogs, Find, Fetch progress, Merge `--no-ff`, Keymap, Prune) to `specs/023-graph-git-operations/spec.md`.
- [X] T031 [P] Update the "Commit graph" section in `docs/ARCHITECTURE.md`:
  - the context menu is built: tag, merge (aborted on conflict) and reset;
  - the toolbar has Fetch and Find, over the loaded rows;
  - drop "the context menu is not designed yet".
- [X] T032 Run the gates `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`, and fix what they report (SC-001).
- [X] T033 Walk through `specs/023-graph-git-operations/quickstart.md` sections 2 to 5 at 1440×900, including the trust check. Check the find bar height and the dialog sizes (SC-002), and record any difference from contracts/ui.md in the Deviations table of `spec.md`.

---

## Dependencies & Execution Order

- **Setup (T001–T002)**: no dependencies.
- **Foundational (T003–T006)**: T003 comes before T004. T005 needs T001. T006 is independent of T003–T005. All four block both stories.
- **US1 (T007–T020)**:
  - tests T007–T009 come first;
  - T010 and T011 make T007 and T008 pass, and T010 also comes before T012;
  - T012–T014 make T009 pass;
  - T015 needs T003; T016–T018 need T006;
  - T019 needs T015–T018; T020 needs T019.
- **US2 (T021–T029)**:
  - it can start after Phase 2, independent of US1, except that T026 and T028 edit the same file as T019 (`graph_view.rs`), so they run after it when one person does both;
  - T023 makes T021 pass, and T024 makes T022 pass;
  - T025 needs T024; T026 needs T025;
  - T027 needs T023; T028 needs T027; T029 needs T026 and T028.
- **Polish (T030–T033)**: after the stories it covers.

### Within each story

The tests are written first and fail, then the core, then the panel `Op`s, then the dialogs and view, then the window tests.

## Parallel Examples

**User Story 1**: start these together.
- Tests: T007 (`branch.rs`), T008 (`lib.rs`), T009 (`tests/operations.rs`).
- Dialogs: T016 → T017 → T018 run one after another, all in `dialog.rs`; together they can run in parallel with T012–T014 (`repo.rs`).

**User Story 2**: start these together.
- Tests: T021 (`lib.rs`) and T022 (`tests/operations.rs`).
- Core: T023 (`lib.rs`, after T021) and T024 (`repo.rs`) in parallel.

## Implementation Strategy

### MVP first (User Story 1)

1. Phase 1 and Phase 2.
2. Phase 3: tag, merge and reset with their dialogs.
3. Stop and validate with quickstart.md section 3 and the gates.

### Incremental delivery

1. Setup and Foundational: the trait methods are in place and the guard on cherry-pick and revert is fixed.
2. US1: the commit menu has no faded entries except Rebase (`025`).
3. US2: Fetch and Find in the toolbar.
4. Polish: Deviations, `ARCHITECTURE.md`, gates and the visual walk.
