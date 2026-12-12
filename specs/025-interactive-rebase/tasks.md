---

description: "Task list for interactive rebase"
---

# Tasks: Interactive rebase

**Input**: Design documents from `specs/025-interactive-rebase/`

**Prerequisites**: plan.md, spec.md, research.md (R1–R10), data-model.md, contracts/core-api.md, contracts/ui.md, quickstart.md

**Tests**: Requested, because constitution II requires a test for every core behavior.
- Pure rules and parsing get unit tests in `crates/coris_git/src/rebase.rs`.
- Reads and writes get integration tests in a new `crates/coris_git/tests/rebase.rs`, on temporary repositories built with `Fixture` from `crates/coris_git/tests/common/mod.rs` (`with_origin`, `other_clone`, `commit_in`).
- Window tests sit in `crates/coris_ui/src/rebase_view.rs` and use `GitRepository` over temporary repositories, as the `023` and `024` tests in `graph_view.rs` do.

**Organization**: spec.md has one story, US1 (reorder, squash and drop, P1). It is split in two phases that can each be checked on their own: preparing the list (acceptance 1–2, FR-002, FR-003), then running, stopping, continuing and aborting it (acceptance 3–4, FR-001, FR-004).
- Signatures are in [contracts/core-api.md](./contracts/core-api.md).
- Element ids, texts and keys are in [contracts/ui.md](./contracts/ui.md).
- Types, fields and rules are in [data-model.md](./data-model.md).
- Decisions are in [research.md](./research.md).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1 from spec.md

## Starting state

The work starts from `main` at `8492284`.
- The commit menu in `crates/coris_ui/src/graph_view.rs` (`graph_commit_menu`) has the entry `graph-menu-rebase` "Rebase current branch on this Commit…" with no action (`None`).
- `CenterTab` in `crates/coris_ui/src/lib.rs` is `Chat | Terminal | Graph | File | Diff`. The tab strip and bodies are in `crates/coris_ui/src/chat.rs`, and tab ids come from `center_tab_id` in `crates/coris_ui/src/editor.rs`.
- `RepoStatus { head, changes }` is built in `crates/coris_git/src/status.rs` (`read`), `lib.rs`, `rules.rs`, `crates/coris_ui/src/git_panel.rs` and `crates/coris_ui/src/sample_repo.rs`.
- `GitRepository::run_git(args, stdin)` in `crates/coris_git/src/repo.rs` spawns git with no extra environment. It has about 28 callers.
- Commit writes go through `CommitOp` → `Op` in `crates/coris_ui/src/git_panel.rs` (`run_commit_op`), which does the trust check, the busy state and the status reload.
- The status bar (`crates/coris_ui/src/status_bar.rs`) takes `GraphStatus` from `graph_view.rs`.
- Nothing in `coris_ui` uses GPUI drag and drop yet.

---

## Phase 1: Setup

- [X] T001 Create `crates/coris_git/src/rebase.rs` with a module doc comment and an empty `#[cfg(test)] mod tests`, declare `mod rebase;` in `crates/coris_git/src/lib.rs`, and create `crates/coris_git/tests/rebase.rs` with `#![cfg(unix)]`, `mod common;` and the imports `crates/coris_git/tests/stash.rs` uses (plan.md Source Code).
- [X] T002 [P] Add the tokens of contracts/ui.md to `crates/coris_ui/src/theme.rs`:
  - the action colors pick `#abb2bf`, reword `#61afef`, edit `#e5c07b`, squash and fixup `#c678dd`, drop `#e06c75`;
  - the row height 38, the header padding 16/20/14, the footer height 48;
  - the notice background `#2d3b4d`, height 34, radius 6.

  Bundle the list icon and a grip icon in `icon_assets!(ExtraIcons, …)` in `crates/coris_ui/src/assets.rs` if `gpui_kit` does not already bundle them.

---

## Phase 2: Foundational (blocks the story)

- [X] T003 Add the core types to `crates/coris_git/src/rebase.rs` and re-export them from `crates/coris_git/src/lib.rs`:
  - data-model.md `RebaseAction`, with `ORDER`, `key`, `label`, `note`, `melds` and `kept`. The reword note is "uses the message below" (plan.md Deviations);
  - data-model.md `PlannedCommit` (`PlannedCommit.id`, `PlannedCommit.short_id`, `PlannedCommit.summary`, `PlannedCommit.message`, `PlannedCommit.time`, `PlannedCommit.published`);
  - data-model.md `RebasePlan` (`RebasePlan.head`, `RebasePlan.head_name`, `RebasePlan.onto`, `RebasePlan.onto_labels`, `RebasePlan.commits`, `RebasePlan.merges_skipped`, `RebasePlan.upstream`, `RebasePlan.ahead`, `RebasePlan.published_on`);
  - data-model.md `TodoEntry` (`TodoEntry.commit`, `TodoEntry.action`, `TodoEntry.message`), `RebaseTodo` with no methods yet, `Group` (`Group.head`, `Group.members`) and `TodoProblem`;
  - data-model.md `RebaseOutcome`, `RebaseProgress` (`RebaseProgress.onto`, `RebaseProgress.head_name`, `RebaseProgress.orig_head`, `RebaseProgress.step`, `RebaseProgress.total`, `RebaseProgress.stopped_at`, `RebaseProgress.reason`), `StoppedCommit` (`StoppedCommit.id`, `StoppedCommit.short_id`, `StoppedCommit.summary`) and `StopReason`.

  Also in `crates/coris_git/src/lib.rs`:
  - the `GitError` addition `HeadMoved`, with the message "the branch moved since the list was read";
  - data-model.md `RepoStatus.rebase` (`Option<RebaseProgress>`). Fill it with `None` everywhere `RepoStatus` is built: `status.rs`, `lib.rs`, `rules.rs`, `crates/coris_ui/src/git_panel.rs` and `crates/coris_ui/src/sample_repo.rs`.
- [X] T004 Add `rebase_plan`, `start_rebase`, `continue_rebase` and `abort_rebase` to `coris_git::Repository` in `crates/coris_git/src/lib.rs`, with the signatures and doc comments of contracts/core-api.md. Stub them with `Err(GitError::Unsupported)` in `GitRepository` (`crates/coris_git/src/repo.rs`) until their tasks, and answer `Unsupported` in `crates/coris_ui/src/sample_repo.rs`. Check that `cargo test --workspace` still passes.
- [X] T005 [P] Unit tests for `RebaseTodo` in `crates/coris_git/src/rebase.rs`, per contracts/core-api.md Tests and data-model.md `RebaseTodo`:
  - `new` is all `Pick` in plan order, and `reset` returns to it after changes;
  - `cycle` follows `RebaseAction::ORDER` and wraps; on the first kept row it goes from `Edit` to `Drop`; on a later row it reaches `Squash` and `Fixup`;
  - `move_to`, `move_up` and `move_down` keep `entries` a permutation, return the new index, and do nothing at the ends;
  - `groups` with drops between members (`pick A, squash B, drop C, fixup D` is one group of three);
  - `needs_message` and `default_message` for reword alone, squash (messages joined by a blank line), fixup only (none), and reword head with a squash member;
  - `set_message` survives a member's action change and is reset when the group is broken by a move or by the head turning into a melding action;
  - `commits_after` per group;
  - `problem` returns `NothingKept`, `NoCommitAbove`, `EmptyMessage` and `None` in the right cases.
- [X] T006 Implement the methods of data-model.md `RebaseTodo` in `crates/coris_git/src/rebase.rs` (`new`, `reset`, `set_action`, `cycle`, `move_to`, `move_up`, `move_down`, `groups` (filling data-model.md `Group.head` and `Group.members`, drops skipped), `needs_message`, `default_message`, `message`, `set_message`, `commits_after`, `problem`) and `entries()` for reading. This makes T005 pass.
- [X] T007 Unit tests in `crates/coris_git/src/rebase.rs` for the todo script and for progress parsing:
  - **Script**: each row of the contracts/core-api.md "Todo written" table becomes its listed lines. Message files are numbered by group. Paths with a space and with `'` are quoted for `sh` (`'` becomes `'\''`). The first line is a comment naming Coris.
  - **Progress**: sample `rebase-merge` folders written to a temp dir give `step`, `total` (exec lines not counted), `head_name` (`refs/heads/x` → `x`, `detached HEAD` → `None`), `onto`, `orig_head` and `stopped_at` (from `stopped-sha`, else the last commit line of `done`; data-model.md `StoppedCommit.id`, `StoppedCommit.short_id` and `StoppedCommit.summary` filled). `reason` is `Edit` for a last `edit` line, `Message` for a last Coris `exec` line, `Conflict` when the caller says the index has conflicts, and `Other` otherwise (research R4).
- [X] T008 Implement in `crates/coris_git/src/rebase.rs`:
  - `pub(crate) fn script(plan, todo, git, msg_dir) -> (String, Vec<(PathBuf, String)>)`, the todo text and the message files, per research R2;
  - `pub(crate) fn read_progress(rebase_dir, conflicts: bool) -> Option<RebaseProgress>`, per research R4, reading commit summaries through a closure so it needs no `git2` handle in tests. It fills data-model.md `StoppedCommit.id`, `StoppedCommit.short_id` (7 characters) and `StoppedCommit.summary` (first line).
  
  This makes T007 pass.
- [X] T009 [P] Integration tests for the reads in `crates/coris_git/tests/rebase.rs`, per contracts/core-api.md Tests:
  - **Plan**:
    - order oldest first;
    - a merge in the range is skipped and counted in `merges_skipped`;
    - `onto` = HEAD and a descendant of HEAD give no commits;
    - detached HEAD gives `head_name` `None`;
    - an unborn HEAD is an error;
    - `onto_labels` lists the branches and tags at the base.
  - **Published**: with `Fixture::with_origin`, pushed commits are `published`, `upstream` and `ahead` are set, and `published_on` names the upstream. A commit pushed only to another remote branch shows in `published_on` with no upstream. A local-only branch has nothing published.
  - **Status**: `status().rebase` is `None` normally. After `git rebase -i` is stopped by an `edit` started from the fixture (with `GIT_SEQUENCE_EDITOR` set by the test), it is `Some` with `reason` `Edit` and the right `step`/`total`.
- [X] T010 Implement `rebase_plan` in `crates/coris_git/src/repo.rs`, per research R1 and R6: the `git2` walk of `onto..HEAD` (topological, reversed, merges skipped), the walk of `refs/remotes/*` hiding `onto` for data-model.md `PlannedCommit.published` and `RebasePlan.published_on`, the upstream and its ahead count, and the labels at `onto`. Fill data-model.md `RepoStatus.rebase` in `crates/coris_git/src/status.rs` (`read`): when `<gitdir>/rebase-merge` exists, call `rebase::read_progress` with whether the index has conflicts. This makes T009 pass.

**Checkpoint**: the core can list what a rebase replays, mark what is published, and report a rebase in progress. Nothing writes yet.

---

## Phase 3: User Story 1, preparing the list (Priority: P1) 🎯 MVP

**Goal**: the menu entry opens the Interactive Rebase tab with the commits oldest first and the base last. The user can change actions, reorder by keyboard and by drag, write the messages reword and squash need, and see the published notice and what blocks Start (acceptance 1–2, FR-002, FR-003).

**Independent test**: quickstart.md section 3 steps 1–4, without pressing Start, and the window tests below. Nothing in the repository changes.

- [X] T011 [US1] Add `CenterTab::Rebase` to `crates/coris_ui/src/lib.rs`, with its id `center-tab-Rebase` in `center_tab_id` (`crates/coris_ui/src/editor.rs`). Add `mod rebase_view;` and a `rebase: Option<Entity<RebaseScreen>>` on `Shell`. In `crates/coris_ui/src/chat.rs`, draw the tab after Git Graph (list icon, label "Interactive Rebase") only while the screen exists, and render its body. Closing the tab while `Preparing` drops the screen (contracts/ui.md Tab strip).
- [X] T012 [US1] Create `crates/coris_ui/src/rebase_view.rs` with data-model.md `RebaseScreen` (`RebaseScreen.repo`, `RebaseScreen.plan`, `RebaseScreen.todo`, `RebaseScreen.selected`, `RebaseScreen.stage`, `RebaseScreen.message_inputs`, `RebaseScreen.error`) and `Stage`. Render the header, the rows, the base row and the footer of contracts/ui.md:
  - the action chip calls `RebaseTodo::cycle`;
  - the note comes from `RebaseAction::note`;
  - the age uses the graph's relative-time helper;
  - Reset calls `RebaseTodo::reset` and clears the message inputs.
- [X] T013 [US1] Add the notices of contracts/ui.md Notices to `crates/coris_ui/src/rebase_view.rs`:
  - `rebase-published`, with the texts of research R6 built from data-model.md `RebasePlan.upstream`, `RebasePlan.ahead`, `RebasePlan.head_name` and `RebasePlan.published_on`;
  - `rebase-merges` from `RebasePlan.merges_skipped`;
  - `rebase-empty` for no commits;
  - `rebase-problem` from `RebaseTodo::problem`;
  - local changes, read from the repository's status in the git panel (research R8).
  
  `rebase-start` is disabled whenever one of these blocks it.
- [X] T014 [US1] Add the message fields to `crates/coris_ui/src/rebase_view.rs`, per research R3. For each group where `needs_message` holds, show a multi-line `gpui_kit` input `rebase-message-<head>` under the group's last row, filled with `RebaseTodo::message`. Typing calls `set_message`. When the todo resets a message (move, broken group), the input text is replaced and the input is kept in `message_inputs` by the head's commit index.
- [X] T015 [US1] Add the keys of contracts/ui.md Keys in `crates/coris_ui/src/rebase_view.rs`:
  - actions and bindings in context `InteractiveRebase`, registered from an `init(cx)` called in `run` (`crates/coris_ui/src/lib.rs`) next to `graph_view::init`;
  - `up`/`down` select, `alt-up`/`alt-down` move (selection follows the row), `p r e s f d` set the action, `ctrl-enter` Start, `escape` Abort;
  - focus goes to the list when the tab opens.
- [X] T016 [US1] Add drag to reorder in `crates/coris_ui/src/rebase_view.rs`, per research R9:
  - `on_drag` on `rebase-grip-<i>` with a `DraggedRebaseRow { index }` and a ghost of the row;
  - `drag_over` on each row drawing a 2 px `PRIMARY` line above or below by pointer half;
  - `on_drop` calling `RebaseTodo::move_to` and selecting the moved row;
  - no drop on the base row.
- [X] T017 [US1] Wire the menu entry in `crates/coris_ui/src/graph_view.rs` (`graph_commit_menu`). `graph-menu-rebase` is disabled on HEAD's row and on stash rows. Otherwise it closes the menu, reads `rebase_plan(onto)` on the background executor, and opens or replaces the screen in `Preparing` with `CenterTab::Rebase` selected. A read error shows in the git panel's error banner. If the repository's status has `rebase: Some(_)`, it opens the screen in `Stopped` with no plan instead (data-model.md Screen state).
- [X] T018 [US1] Show the stage in `crates/coris_ui/src/status_bar.rs`, per contracts/ui.md Opening. The texts are "Rebase in preparation · nothing changed yet", "Rebasing…" and "Rebase stopped at `<short id>` · N/M", from the screen or from data-model.md `RepoStatus.rebase` of the shown repository. A click selects `CenterTab::Rebase`, creating the screen in `Stopped` when only the status has the rebase.
- [X] T019 [US1] Window tests in `crates/coris_ui/src/rebase_view.rs` over a `GitRepository` on a temporary repository with three commits on a pushed branch (contracts/ui.md Window tests, preparing):
  - the menu entry opens the tab with three `pick` rows and the base last, and is disabled on HEAD;
  - clicking the first row's action skips squash and fixup;
  - `s` on the first row shows `rebase-problem` and disables Start;
  - `alt-down` moves the selected row;
  - a simulated drag of a grip onto another row reorders. If the GPUI test context cannot simulate a drag (`simulate_mouse_down`/`move`/`up` do not reach `on_drop`), call the row's drop handler with a `DraggedRebaseRow` instead, and leave the real drag to quickstart.md section 3 step 4;
  - reword shows `rebase-message-<i>` filled with the message, and clearing it disables Start;
  - the published notice shows on the pushed branch and not on a local one;
  - a modified file disables Start;
  - the status bar reads "Rebase in preparation · nothing changed yet".

**Checkpoint**: the screen matches the design while preparing; Start is drawn but not wired.

---

## Phase 4: User Story 1, running, stopping and aborting (Priority: P1)

**Goal**: Start runs the list without any editor. A clean run closes the tab and shows the new history. A conflict or an `edit` stops with the commit and the reason shown, and the user can continue after resolving in the Changes tab, or abort back to exactly where they started (acceptance 3–4, FR-001, FR-004).

**Independent test**: quickstart.md section 3 step 5 and sections 4–5, and the tests below.

- [X] T020 [P] [US1] Integration tests for the writes in `crates/coris_git/tests/rebase.rs`, per contracts/core-api.md Tests. Each test sets `core.editor` and `sequence.editor` to `false` in the fixture, so any editor git opened would fail the test (FR-004).
  - **Start**:
    - reorder, drop and fixup;
    - squash with an edited message;
    - reword;
    - all in one run, checked with `git log --format=%s%n%b`.
  - **Stops**:
    - a conflict gives `Stopped` with `reason` `Conflict` and the conflicted file in `status()`;
    - an `edit`: staging a change and calling `continue_rebase` folds it into that commit;
    - a `commit-msg` hook that exits 1 on a reword gives `Message` with the hook's output.
  - **Continue** with conflicts left is refused, and `status().rebase` is unchanged.
  - **Abort** after each kind of stop leaves HEAD's name, the branch tip, `git for-each-ref` and `git status --porcelain` equal to their values before Start (FR-001). `<gitdir>/coris-rebase` is gone.
  - **Guards**:
    - a commit made between `rebase_plan` and `start_rebase` gives `HeadMoved` and changes nothing;
    - a modified tracked file makes Start fail with `Command` and change nothing;
    - a todo that is not a permutation of the plan gives `HeadMoved`.
- [X] T021 [US1] Add `run_git_env(args, stdin, envs: &[(&str, &OsStr)])` in `crates/coris_git/src/repo.rs`, and make `run_git` call it with no envs, so the other callers stay unchanged.
- [X] T022 [US1] Implement `start_rebase` in `crates/coris_git/src/repo.rs`, per contracts/core-api.md Writes and research R2, R5, R7:
  - check HEAD against data-model.md `RebasePlan.head`, and that the todo is a permutation of `RebasePlan.commits`, else `HeadMoved`;
  - check `RebaseTodo::problem` and that no rebase is in progress;
  - empty `<gitdir>/coris-rebase/`, then write the script and the message files from `rebase::script`;
  - run `git rebase -i --empty=drop <onto>` with `GIT_SEQUENCE_EDITOR` and `GIT_EDITOR=:`;
  - return `Done` when `<gitdir>/rebase-merge` is gone (and remove `coris-rebase`), else `Stopped(read_progress(…))`. A failure that left no `rebase-merge` returns git's `Command(output)`.
- [X] T023 [US1] Implement `continue_rebase` and `abort_rebase` in `crates/coris_git/src/repo.rs`. `continue_rebase` runs `git rebase --continue` with `GIT_EDITOR=:` and returns the same outcome as Start; a refusal that leaves the same stop returns `Command(output)`. `abort_rebase` runs `git rebase --abort` and removes `coris-rebase`. Both return `Command` when no rebase is in progress. This makes T020 pass.
- [X] T024 [US1] Add `Op::{StartRebase { plan, todo }, ContinueRebase, AbortRebase}` to `crates/coris_ui/src/git_panel.rs`, run through the same trust check, busy state and status reload as the `CommitOp`s:
  - failure titles "Rebase did not start", "Rebase did not continue" and "Abort failed";
  - the `RebaseOutcome` is passed back to the screen by a `RebaseFinished { repo, result }` event that the git block emits before `StatusChanged` (built in place of an `on_outcome` callback: the screen subscribes once instead of carrying a closure on each `Op`); `Outcome.result` alone is not enough;
  - `HeadMoved` is handed to the screen to reload the plan.
- [X] T025 [US1] Wire the stages in `crates/coris_ui/src/rebase_view.rs`, per data-model.md Screen state transitions and contracts/ui.md:
  - Start and `ctrl-enter` → `Running`, with both buttons disabled;
  - `Done` → drop the screen, select `CenterTab::Graph`, reload the graph and reveal the new HEAD;
  - `Stopped(progress)` → `Stopped`, with the header's stop line, the reason texts of contracts/ui.md and a read-only list. The footer has `rebase-continue`, disabled while the status lists conflicted files, and `rebase-abort`;
  - Abort while `Preparing` closes the tab; while `Stopped` it runs `AbortRebase`, then closes and reloads the graph;
  - `HeadMoved` reloads `rebase_plan` and shows "The branch moved; the list was read again.";
  - a refused Start returns to `Preparing` with git's output in `error`.
  
  With no plan (opened on a rebase in progress), only the progress and the stop are shown.
- [X] T026 [US1] Window tests in `crates/coris_ui/src/rebase_view.rs` over temporary repositories (contracts/ui.md Window tests, running):
  - Start of a squash closes the tab, and the graph's HEAD row has the edited message;
  - an `edit` stop shows Continue enabled and the stop line;
  - a conflict stop shows Continue disabled until the file is staged resolved; Continue then finishes;
  - Abort restores HEAD and closes the tab;
  - an untrusted folder asks for trust before git runs;
  - after a stop, dropping the screen and clicking the status bar reopens it in `Stopped`;
  - the status bar texts while running and stopped.

**Checkpoint**: US1 is complete; quickstart.md sections 3–5 pass.

---

## Phase 5: Polish & Cross-Cutting Concerns

- [X] T027 [P] Add a "Deviations" section to `specs/025-interactive-rebase/spec.md` with the table of plan.md "Deviations to record in `spec.md`", plus any difference found in T030, and these two rows:
  - **Start and the first row**: spec acceptance 2 says "the first row"; built as "the first row that is not `drop`" (data-model.md `TodoProblem::NoCommitAbove`), because git skips drop lines and a squash after a dropped first row melds into nothing.
  - **`exec`**: out of scope for the user, but Coris writes `exec git commit --amend -F <file>` lines itself to apply the screen's messages without an editor (research R2, FR-004); they never show on the screen.
- [X] T028 [P] Update `docs/ARCHITECTURE.md` **Commit graph**: the commit menu opens an Interactive Rebase tab (pick, reword, edit, squash, fixup, drop, reorder by keyboard or drag), git runs it without an editor, a stop shows where and why with Continue and Abort, and a published branch is flagged for a force push with lease (`025`).
- [X] T029 Run the gates `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`, and fix what they report.
- [X] T030 Walk through `specs/025-interactive-rebase/quickstart.md` sections 2 to 5 at 1440×900. Compare the tab while preparing with `screens/InteractiveRebase.dc.html`, using `cargo run -p coris_ui --features visual-test --example shot`. Record any difference from contracts/ui.md in the Deviations table of `spec.md`.

---

## Dependencies & Execution Order

- **Setup (T001–T002)**: no dependencies.
- **Foundational (T003–T010)**:
  - T003 comes before T004;
  - T005 → T006 (todo rules), T007 → T008 (script and parsing), T009 → T010 (plan and status);
  - T008 needs T006 (groups), and T010 needs T008 (`read_progress`);
  - T009 needs T004, because the tests call `rebase_plan`.
- **Phase 3 (T011–T019)**: after Phase 2.
  - T011 → T012;
  - T013–T016 need T012 and touch the same file, so they run in order;
  - T017 needs T012;
  - T018 needs T011;
  - T019 comes last.
- **Phase 4 (T020–T026)**: the core part (T020–T023) needs only Phase 2, so it can run beside Phase 3.
  - T020 and T021 can go together; T021 → T022 → T023;
  - T024 needs T023;
  - T025 needs T024 and Phase 3;
  - T026 comes last.
- **Polish (T027–T030)**: after the phases they cover.

### Within each phase

The tests are written first and fail, then the core, then the panel `Op`s, then the view, then the window tests.

## Parallel Examples

**Foundational**: T005 and T007 are both in `rebase.rs`, so they run one after the other (T005 is `[P]` only against the other files). T009 (`tests/rebase.rs`) goes beside them, then T006/T008 (`rebase.rs`) beside T010 (`repo.rs`, `status.rs`) once T008 is done.

**Phase 3**: T011 (`lib.rs`, `chat.rs`, `editor.rs`), then the `rebase_view.rs` tasks in order. T017 (`graph_view.rs`) and T018 (`status_bar.rs`) can run beside T013–T016.

**Phase 4**: T020–T023 (`tests/rebase.rs`, `repo.rs`) beside all of Phase 3. T024 (`git_panel.rs`) beside T016–T018.

**Polish**: T027 and T028 together.

## Implementation Strategy

### MVP first (Phase 3)

1. Phase 1 and Phase 2.
2. Phase 3: the screen, read-only towards the repository.
3. Stop and validate with quickstart.md section 3 steps 1–4 and the gates.

### Incremental delivery

1. Setup and Foundational: the rules, the plan and the progress, all tested in the core.
2. Phase 3: the user prepares a rebase on the screen.
3. Phase 4: Start, stops, Continue and Abort.
4. Polish: Deviations, `ARCHITECTURE.md`, gates and the visual walk.
