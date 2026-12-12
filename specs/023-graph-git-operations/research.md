# Research: Git operations of the Git Graph

Every write below runs the `git` program through `GitRepository::run_git` (no shell, `GIT_TERMINAL_PROMPT=0`, stdin closed unless a message is piped), and only after the git panel's trust check (`004` FR-019), as `005` research R5 does for checkout, cherry-pick and revert.

## R1. Add Tag

- **Decision**: `create_tag(id, name, message)` runs `git tag <name> <id>` for a lightweight tag, or `git tag -a -F - <name> <id>` with the message on stdin for an annotated one. The message is annotated when it is non-empty after trimming. The name is checked first by a pure `is_valid_tag_name`: it must not be empty, must not start with `-`, and `refs/tags/<name>` must be a valid reference name (`git2::Reference::is_valid_name`). The dialog runs this check as the user types and keeps Add disabled while the name fails. A name that already exists is refused by git (`fatal: tag '<name>' already exists`), and the error dialog shows that output.
- **Rationale**: the message goes through stdin, not `-m`, so a leading `-` or a newline stays text, as `commit` already does. `tag.gpgSign` and other user configuration apply as they would in a terminal. The pure check gives inline feedback without a round trip.
- **Alternatives**: `git2::Repository::tag` (skips signing and `reference-transaction` hooks the user configured, so it behaves differently from git); checking for an existing tag before closing the dialog (needs every tag name, and `024-graph-stashes-tags` brings the tag list).

## R2. Merge into current branch

- **Decision**: `merge_commit(id)` first checks with `git2` that HEAD has a commit and that `id` is neither HEAD nor an ancestor of it (`graph_descendant_of`). When either check fails it returns `GitError::AlreadyMerged`, and nothing runs. Otherwise it runs `git merge --no-ff --no-edit <id>`. When git exits non-zero and `MERGE_HEAD` exists, and `MERGE_HEAD` did not exist before the call, it runs `git merge --abort` and returns `GitError::MergeConflict` with git's output, which names the conflicting files (`CONFLICT (content): …`). Any other failure is `GitError::Command`. The UI tells the two apart by type, not by parsing text.
- **Rationale**: acceptance scenario 2 asks for a merge commit, so `--no-ff` always creates one, even when a fast-forward would be possible. `--no-edit` takes git's message (`Merge commit '<id>'`), so no editor is opened. git refuses up front when the index differs from HEAD or when a file the merge touches has local changes, and it changes nothing in those cases. `merge --abort` runs `reset --merge`, which keeps unrelated working-tree changes. Together these keep FR-002. The "was it there before" guard keeps an abort from wiping a merge the user had already started (git refuses `merge` then with "You have not concluded your merge").
- **Same guard for `005`**: `pick_or_revert` aborts whenever the state file exists after a failure. It gets the same "absent before the call" check, because otherwise a cherry-pick started in a terminal could be aborted by Coris (FR-002).
- **Alternatives**: a "fast-forward if possible" check box, as some graph tools have (not in the design; acceptance wants a merge commit); merging the branch name when the row has one branch label, which gives a nicer message (left for later: the menu acts on commits); leaving conflicts for Merge Changes (needs the 3-way view, which is a later spec).

## R3. Reset current branch to this Commit

- **Decision**: `reset(id, mode)` runs `git reset -q --soft|--mixed|--hard <id>`. `ResetMode` is a type of `coris_git` (`Soft`, `Mixed`, `Hard`), and Mixed is the default as in git. For FR-003 a pure `RepoStatus::discarded_by_hard_reset()` counts the distinct paths with a staged, unstaged or conflicted change that a hard reset loses. Untracked files are not counted, because `reset --hard` keeps them. When Hard is confirmed, the shell reads `status()` again on the background executor and counts from that read; the block's cached status is not used, since it can be missing or a moment old. If the read fails, the failure dialog "Could not read the repository" opens and nothing is reset. When the count is above zero, Hard asks a second, destructive confirmation: "Discard local changes to N files?".
- **Rationale**: one git command, which is atomic for the user: if it fails (for example on a lock file or a soft reset during a merge), the repository is unchanged. Keeping the count in the core makes FR-003 testable without a window.
- **Alternatives**: re-reading the status inside the dialog flow (an extra round trip for a value that is already current); counting untracked files (they survive, so counting them would overstate the loss).

## R4. Fetch

- **Decision**: `fetch(prune)` runs `git fetch --all`, with `--prune` added when `prune` is true. The toolbar's Fetch button passes `false`, so git's own `fetch.prune` and `remote.<name>.prune` decide; a settings switch belongs to `026-settings-git`. It is an `Op` of the git panel: it gets the trust check, runs on the background executor, sets the block's `fetching` flag (the button shows progress), opens the error dialog on failure, and ends with the status and refs read and `StatusChanged`, which rebuilds the graph's walker (FR-004).
- **Rationale**: fetch can run code the repository supplies (`core.sshCommand`, a credential helper in `.git/config`, the `reference-transaction` hook), so it is a write for the trust check. Credentials stay with the user's helper and SSH agent (constitution IV), and `GIT_TERMINAL_PROMPT=0` turns a missing credential into an error instead of a hang, as for Sync.
- **Alternatives**: fetching only the upstream's remote (the graph shows every remote); `git2` fetch (needs credential callbacks, which constitution IV rules out).

## R5. Find

- **Decision**: a pure `CommitInfo::matches(&self, query)` matches when the query, compared without regard to case, is a substring of the summary, the body, the author name or the author email, or a prefix of the full id. An empty query matches nothing. The view keeps the indices of matching rows among the rows loaded so far. It recomputes them when the query changes and when a page loads. Enter moves to the next match and Shift+Enter to the previous one, both wrapping. The current match is scrolled into view and marked, and the selection does not change. While the walk has more pages, the count reads "N of M+" so the user knows more history exists.
- **Rationale**: rows load 200 at a time and the walker keeps only ids (`005` R1). Searching unloaded history would mean reading every commit object, and on 100,000 commits that is seconds of work and memory for rows that may never be shown. Common graph tools also search what they have loaded. Keeping the selection stops the details row from opening and closing at each Enter.
- **Alternatives**: a core search over the whole walk (a background `git2` scan that could follow later if needed); filtering the table to the matches (breaks the lanes).

## R6. Dialogs

- **Decision**: three new functions in `dialog.rs` on the existing `frame`:
  - `add_tag` uses the info level, with a name `Input`, a message `Input` (several lines, optional), and Cancel and "Add Tag" buttons.
  - `merge` uses the info level and asks "Merge <short> into <branch>?", with the summary in the body and Cancel and "Merge" buttons.
  - `reset` uses the warning level, with three radios for Soft, Mixed and Hard, each with one line on what it keeps. Hard's label is in `danger` and Mixed is selected first. The buttons are Cancel and "Reset", and "Reset" turns `danger` while Hard is selected.
  
  `Level` gains `Info` (the info badge of `Dialogs.dc.html`, "Claude Code was updated"). Radios and inputs come from `gpui_kit::component` (`radio`, `input`).
- **Rationale**: `Dialogs.dc.html` has the alert levels but no form dialogs, so these are built from its frame and listed as Deviations.
- **Alternatives**: a picker such as the branch picker for the tag name (no message field there; the tag needs two fields).

## R7. Keys and focus

- **Decision**: Find opens from the toolbar's Find button and from the action `FindInGraph`, bound to Cmd+F (macOS) or Ctrl+F (Linux) in the graph's key context, as `ShowGraph` is bound; `searching.rs` uses the same platform split. Being an action, it is listed by `017-settings-keymap`. Escape closes the field, clears the marks and gives focus back to the table.
