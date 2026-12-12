# Research: Interactive rebase

Every write below runs the `git` program through `GitRepository::run_git` (`GIT_TERMINAL_PROMPT=0`), and only after the git panel's trust check (`004` FR-019), as `005`, `023` and `024` do. Reads use `git2` and run nothing. Local git for the tests: 2.56; the lowest git this feature needs is 2.26 (`--empty`).

## R1. Which commits a rebase replays

- **Decision**: `rebase_plan(onto)` walks with `git2`: push HEAD, hide `onto`, sort `TOPOLOGICAL | REVERSE`, skip merge commits. This is the list `git rebase -i <onto>` itself would write, oldest first. Each entry carries the id, short id, summary, full message, author time and `published` (R6). The plan also keeps HEAD's id (R7), the base's summary and labels, how many merges were skipped, and the head's name and upstream.
  - `onto == HEAD`, or a descendant of HEAD: the list is empty and the menu entry is disabled for HEAD itself. The screen shows "Nothing to rebase" for a descendant.
  - A merge in the range: git without `--rebase-merges` drops it and replays the commits of both sides in line. The plan counts these merges, and the screen says so (out of scope: `--rebase-merges`).
  - Unborn HEAD: `GitError::Command("fatal: HEAD has no commit to rebase")`. Detached HEAD is allowed, as in git, and the header shows the short id.
- **Rationale**: one walk gives what the screen shows and what the todo names. Building the list ourselves, rather than reading git's generated todo, means nothing runs until Start.
- **Alternatives**: start `git rebase -i` and read its todo (starts the rebase, runs `pre-rebase` before the user decides); `git rev-list` (a process for a read `git2` already does).

## R2. Running the rebase without an editor (FR-004)

- **Decision**: Start writes the todo to `<gitdir>/coris-rebase/todo` and runs

  ```text
  git rebase -i --empty=drop <onto>
    GIT_SEQUENCE_EDITOR = cp '<gitdir>/coris-rebase/todo'
    GIT_EDITOR          = :
  ```

  git calls the sequence editor with its own todo path, `cp` overwrites it with ours, and the rebase runs our list. `GIT_EDITOR=:` is git's "no editor" value (`launch_editor` skips `:`), so `--continue` after a conflict or an `edit` keeps the message as it is and never opens an editor. Both variables are set in the environment, which wins over `sequence.editor` and `core.editor`. `run_git` gains an `envs` argument for this (other callers pass none).

  The todo uses only `pick`, `edit`, `fixup`, `drop` and `exec`:
  - `pick`, `edit`, `drop` are written as chosen.
  - `reword X` becomes `pick X` followed by `exec <git> commit --amend --only --allow-empty -q -F '<gitdir>/coris-rebase/msg-<n>'`.
  - A `squash` group (a kept commit followed by `squash`/`fixup` rows, drops between them ignored) becomes `pick` (or `edit`) of the first, `fixup` of each member, then the same `exec` with the group's message when the group has a `squash` or its first row is `reword` (R3). A group of only `fixup`s keeps the first commit's message, as git does.

  Paths and the git program are single-quoted for git's shell (`'` written as `'\''`). The todo starts with a comment naming Coris, so a todo left by a crash says where it came from.
- **Rationale**: git never asks for a message, so FR-004 holds for every stop and continue. `exec` and `fixup` are plain todo commands git has supported for years, and the amend is a normal `git commit`, so `commit-msg` and `post-rewrite` hooks run as the user expects (the trust check covers them). The user never sees the `exec` lines: they are how Coris applies the screen's messages, not user-facing `exec` (out of scope).
- **Shell**: git runs the sequence editor and `exec` lines through its own `sh`, on every platform it supports (Git for Windows ships one). Coris itself still spawns no shell; it hands git a command, as `GIT_EDITOR` users do. Noted for Principle III and the platform rule in the Constitution Check.
- **Alternatives**:
  - `reword`/`squash` with `GIT_EDITOR` set to a copy command: one editor value for several messages; git does not tell the editor which commit it is.
  - Using Coris's own binary as the editor (`coris --write-todo`): a second entry point into the app, and tests run without that binary.
  - Replaying with `git2` cherry-picks in memory: other tools (a terminal `git status`, `git rebase --continue`) would not know a rebase is in progress, and conflicts would need our own state.
  - Writing `.git/rebase-merge/git-rebase-todo` ourselves: git's internal layout, and it still needs git to start.

## R3. The messages the screen asks for

- **Decision**: a `reword` row, and a group that has a `squash`, need a message. The screen shows one multi-line field under the last row of the group (under the row itself for `reword` alone), labelled "Message", filled with:
  - `reword`: the commit's full message.
  - a group with `squash`: the messages of the first row and of each `squash` member, in list order, joined by a blank line; `fixup` members add nothing (design note "messages combined" / "message discarded").
  
  The user's edit is kept on the group's first row (`TodoEntry.message`), so it survives changing a member's action. Reorder or a change that breaks the group resets it to the default. An empty message disables Start ("Write a message for …").
- **Rationale**: FR-004 needs the message before Start, and the design has no place for it: this is the smallest addition that keeps each message next to the rows it belongs to.
- **Alternatives**: a dialog per reword at Start (several dialogs in a row, and Cancel halfway is unclear); keeping git's default combined text without letting the user edit it (FR-004 says the message comes from the screen).

## R4. Stops, progress and continue

- **Decision**: after Start or Continue, `<gitdir>/rebase-merge` decides the outcome: gone means `RebaseOutcome::Done`; present means `Stopped(RebaseProgress)`. `RebaseProgress` is read from that folder by `coris_git` and is also part of `RepoStatus` (`rebase: Option<RebaseProgress>`), so a rebase left by a crash or by a terminal shows up after a restart:
  - `onto` and `head-name` (the branch, or detached), `orig-head`.
  - `step`/`total`: commit lines (`pick`, `edit`, `fixup`, … but not `exec`) in `done`, and in `done` plus `git-rebase-todo`.
  - The stopped commit: `stopped-sha`, else the last commit line of `done`, with its summary.
  - `reason`: `Conflict` when the index has conflicts; `Edit` when the last done line is `edit`; `Message` when the last done line is our `exec` (the amend failed: a `commit-msg` hook refused, the output is kept); `Other` otherwise (for example untracked files in the way), with git's output when we have it.
  
  `continue_rebase()` runs `git rebase --continue` with `GIT_EDITOR=:`. With conflicts left, git refuses and nothing changes; the screen disables Continue while the status lists conflicted files. Staged changes at an `edit` stop are folded into the stopped commit, as git does.
  `git rebase` exits 0 at an `edit` stop and non-zero at a conflict; the folder check covers both.
- **Rationale**: the `rebase-merge` files are git's documented progress state (`git status` reads them); keeping that reading in `coris_git` follows Principle V. `git2::Repository::state()` tells that a rebase is in progress but not why it stopped.
- **Alternatives**: `git2::Rebase::open` (libgit2 does not run interactive todos with `exec`, and its view of a git-started rebase is partial); parsing `git status` output (a process for each status read).

## R5. Abort restores the branch exactly (FR-001)

- **Decision**: `abort_rebase()` runs `git rebase --abort`: HEAD, the branch ref and the index go back to `orig-head`, and the branch is checked out again. Start refuses on a dirty tree (R8), so there are no local changes for abort to lose; untracked files are left alone by both. The test reads, before Start and after Abort, HEAD's name, the branch tip, `git status --porcelain` and every ref under `refs/`, and expects them equal after stops at a conflict, at an `edit`, and after a failed message.
  `<gitdir>/coris-rebase/` is removed after Done and Abort, and emptied at each Start.
  Abort before Start is the screen's Abort: nothing ran, the tab closes.
- **Rationale**: git's abort is the reference behavior; the test makes "exactly" concrete.
- **Alternatives**: `git reset --hard ORIG_HEAD` (misses the branch re-attach and the other refs `--update-refs` may move).

## R6. Telling that a commit is already published (FR-002)

- **Decision**: in `rebase_plan`, one more `git2` walk pushes every `refs/remotes/*` tip and hides `onto`; a planned commit the walk reaches is `published`. The plan keeps the remote branches whose tips reach any planned commit, the head's upstream and its ahead count. The screen's notice:
  - upstream among them: "`<branch>` is pushed (↑N not yet). After this rebase it needs a force push with lease." (the design's text; "(↑N not yet)" only when N > 0).
  - only other remote branches: "N of these commits are on `<remote branch>`. Rewriting them means a force push with lease there."
  
  Coris does not push. The notice is information; Start stays enabled.
- **Rationale**: one walk bounded by `onto` costs at most the plan's size plus the remote side's new commits.
- **Alternatives**: `graph_descendant_of` per commit and per remote branch (quadratic); only checking the upstream (misses a commit pushed to another branch, which FR-002 covers).

## R7. A stale plan

- **Decision**: the plan stores HEAD's id. `start_rebase` checks HEAD still points there and that the todo names exactly the plan's commits, each once; otherwise `GitError::HeadMoved` and nothing runs. The screen then reloads the plan and says "The branch moved; the list was read again."
- **Rationale**: an agent can commit while the screen is open; replaying an old list would silently drop its commit.
- **Alternatives**: trust the list (drops work); re-read at Start and silently merge (the user did not see the new rows).

## R8. Local changes

- **Decision**: Start is disabled while the status has staged, unstaged or conflicted changes ("Commit or stash your changes first"); untracked files are fine. git refuses a dirty tree too, and that refusal comes back as `Command(output)` with nothing changed.
- **Rationale**: no `--autostash`: an autostash conflict at the end would be a second, unrelated stop, and FR-001 is simpler to keep without one.
- **Alternatives**: `--autostash` (see above); stashing from the screen (Stash already lives in the Changes tab).

## R9. Drag to reorder and the keyboard (FR-003)

- **Decision**:
  - Drag: GPUI's `on_drag` on the grip `⋮⋮` with a `DraggedRebaseRow { index }` payload and a ghost of the row; each row has `drag_over` (a 2 px primary line above or below by pointer half) and `on_drop` calling `RebaseTodo::move_to`. The base row takes no drop.
  - Keys, in context `InteractiveRebase`: `up`/`down` select; `alt-up`/`alt-down` move the selected row; `p` `r` `e` `s` `f` `d` set its action; `ctrl-enter` Start (as Commit uses `ctrl-enter` in `004`); `escape` Abort (before Start: close). Letters do nothing while a message field has focus, since the input handles them first.
  - The legend's `/ search` is left out (see the deviations).
- **Rationale**: drag and drop is built into GPUI's `div`, so no dependency is added. The keys are the legend's.
- **Alternatives**: up/down buttons per row (not in the design).

## R10. Where the screen lives

- **Decision**: a new center tab `CenterTab::Rebase`, labelled "Interactive Rebase" with the list icon, after Git Graph, as the design draws it. One rebase screen at a time; it belongs to one repository (`RepoId`). The rules (cycling, moving, validation, groups, default messages, counts) are in `coris_git::RebaseTodo` with unit tests; the view in a new `coris_ui::rebase_view` module holds the todo, the selection and the stage (preparing, running, stopped).
  - The commit menu entry opens it (and, when that repository already has a rebase in progress, opens it in its stopped state).
  - The status bar shows "Rebase in preparation · nothing changed yet" while preparing, "Rebasing…" while running (progress is only read at a stop), and "Rebase stopped at `<short id>` · N/M" while stopped; clicking it opens the tab.
  - Done closes the tab, shows the Git Graph and reloads it.
- **Rationale**: `graph_view.rs` is already near 3,000 lines; a second screen with its own keys and state is a module of its own. Keeping the rules in `coris_git` follows Principle I.
- **Alternatives**: a modal dialog (the design draws a tab); putting the rules in the view (untestable without a window, against Principle I).
