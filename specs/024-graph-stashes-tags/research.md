# Research: Stashes and tags in the Git Graph

Every write below runs the `git` program through `GitRepository::run_git` (no shell, `GIT_TERMINAL_PROMPT=0`), and only after the git panel's trust check (`004` FR-019), as `005` and `023` do. Reads use `git2` and run nothing.

## R1. The stash and tag lists

- **Decision**: `refs(RefKind::Stash)` and `refs(RefKind::Tag)` stay the calls that list them; `RefDetail` gains what the graph needs:
  - `commit: Option<CommitId>`: the stash commit itself, or the commit a tag peels to.
  - `base: Option<CommitId>`: stashes only, the stash commit's first parent, the commit the stash was made on.
  - `untracked: bool`: stashes only, true when the stash commit has a third parent (`git stash -u`).
  - `message`: stashes keep git's reflog message (`WIP on main: 1a2b3c4 summary`, `On main: message`). Tags now fill it too: the first line of the annotation for an annotated tag, else the summary of the tagged commit. This is the row's description in the list, and what the filter matches besides the name.

  The graph reads both lists in the background task that opens the walker, so they reload with the graph (`StatusChanged` after any write, Refresh, Fetch) and are never older than the rows they point at.
- **Rationale**: the two kinds already exist for the Repositories panel this feature removes; extending `RefDetail` keeps one listing per kind. Reading them with the walker means one place decides when they are fresh.
- **Alternatives**: a new `stashes()` call returning a new type (a second listing of the same data); reading the lists in the git panel after each op (`reloads_refs`), as the panel did (the graph would then wait on the panel, and a Fetch that adds tags would need its own path).

## R2. Stash rows in the walk

- **Decision**: `Repository::graph` takes a `GraphOptions { filter, remotes, stashes, tags }` instead of two arguments. With `stashes` on, `GraphWalker::open` lists the stashes and:
  - With no branch filter, pushes each stash's base as a walk tip, so a stash made on a commit no branch reaches still shows with its base.
  - With a filter, keeps only stashes whose base is in the walk.
  - Inserts each stash's id in the walk's id list directly above its base. Several stashes on one base keep stash order (`stash@{0}` first). The stash commit is never pushed into the revwalk, so its index and untracked commits never become rows.
  - When a page reaches a stash id, the row's `CommitInfo` is the stash commit with `parents` cut to `[base]`, and `GraphRow.stash` is `Some(StashMark { name, untracked })`. Its lane comes from a new `LaneState::push_stash`, which opens a lane with color `STASH_COLOR` (4, grey) without moving the color rotation, and leaves toward the base.
  
  With `tags` off, tag labels are not added; tags still count as walk tips, so the set of rows does not change with the switch.
- **Rationale**: in topological order a child only has to come before its parent. Putting the stash just above its base meets that, and it puts a stash made on HEAD at the top, as the design draws it (`stash@{0}` above HEAD's row). Placing by time would need every commit's time before the first page. The stash's own commits (index, untracked) are git's storage, not history, and the design draws one row per stash.
- **Alternatives**: pushing `refs/stash` into the revwalk (it pulls in the index and untracked commits as rows); a separate overlay drawn on top of the table (the lanes would not know about it, and selection and Find would need a second path).

## R3. Apply, Pop, Drop, Create Branch from Stash

- **Decision**: a stash is named by `StashRef { index, id }`. Before any write, a `git2` read of the `refs/stash` reflog checks that entry `index` still has `id`. When it does not (a stash was pushed or dropped since the graph was read), the call returns `GitError::StashMoved` and nothing runs. Then:
  - Apply runs `git stash apply -q stash@{n}`.
  - Pop runs `git stash pop -q stash@{n}`.
  - Drop runs `git stash drop -q stash@{n}`.
  - Create Branch from Stash checks the name with `is_valid_branch_name`, then runs `git stash branch <name> stash@{n}`. That creates the branch at the base, switches to it, applies the stash with `--index` and drops the stash only when the apply was clean.

  Apply, pop and branch return `StashApplied::{Clean, Conflicts}`. When git exits non-zero and the index then has conflicted entries, the result is `Ok(Conflicts)`: git has kept the stash (pop and branch drop only on a clean apply) and the conflicts are in the working tree. Any other failure is `GitError::Command` with git's output. That includes "Your local changes would be overwritten", where git changed nothing.
- **Rationale**: FR-002. git already keeps the stash on a conflicting pop, so the core only has to tell a conflict from a refusal, by reading the index and not by parsing text. The conflicts stay in the working tree, as Migrate Changes leaves them (`004`), and the Merge Changes group of the Changes tab shows them. `stash@{n}` is the only name `pop` and `drop` accept, and it shifts when stashes are added or dropped. The reflog check turns a stale menu into an error instead of acting on the wrong stash.
- **Alternatives**: `git stash apply <sha>` (works for apply only; pop and drop refuse a bare commit); undoing the conflicted apply (`checkout -- .` would also throw away changes the user had before the apply); `git2::Repository::stash_apply` (skips the `post-checkout` hook and the user's config, so it would behave unlike git in a terminal).

## R4. The toolbar lists and their filter field

- **Decision**: the four chips (Repo, Branches, Stashes, Tags) open one shared list frame, as `SourceControl.dc.html` draws it from top to bottom:
  - a filter field (`.pf`: 26 high, primary border, a search icon, the placeholder "Filter repositories", "Filter branches", "Filter stashes" or "Filter tags"), focused when the list opens;
  - a heading, `REPOSITORIES · 3`, or `BRANCHES · 2 of 6` while filtering;
  - the rows, or "No matches";
  - a rule and a one-line hint.

  Each row is `ListRow { check, icon, tint, name, text, when }`. The pure `list_matches(name, text, query)` is true when the trimmed, lowercased query is empty or is a substring of `name + " " + text`, as in the design's script. The query clears each time a list opens. Escape closes the list and gives focus back to the table. Enter picks the first row shown. The Stashes and Tags chips show their icon, their name and the count (`Stashes 2`).
- **Rationale**: one frame for four lists keeps the sizes in one place. Matching on name and description is what the design's script does. Focusing the field makes typing filter at once, as the design's `autocomplete=off` field suggests.
- **Alternatives**: fuzzy matching (the design matches substrings); keeping the query between openings (the design clears it on each toggle).

## R5. Jumping to a commit from a list

- **Decision**: clicking a stash or tag row closes the list and calls `Graph::reveal(id)`.
  - If the row is loaded, it is selected and scrolled into view, and its details row opens, as a click on the row does.
  - If it is not loaded but the walk reaches it (`GraphWalker::position(id)`), the graph reads pages on the background executor up to that row, then selects it.
  - If the walk does not reach it and a branch filter is set, the filter goes back to Show All and the reveal is retried after the first page.
  - Otherwise a warning notification says the commit is not in the graph.

  A stash entry reveals the stash row, or its base commit when stash rows are off (FR-001).
- **Rationale**: the walk keeps every id (`005` R1), so the position is known without reading commits. Loading up to an old tag reads only commits the user asked to see, off the UI thread, with the existing loading state.
- **Alternatives**: refusing to jump past the loaded rows (tags are usually far down); switching the filter to the tag's branch (a tag has no single branch).

## R6. Removing the Repositories section

- **Decision**: delete `git_refs.rs` and its call in the Changes tab. `GitPanel` loses `ref_kind`, `ref_expanded`, `refs_open`, `set_ref_kind`, `reload_refs` and `toggle_ref_repo`. `RepoBlock.refs` always holds the branches (`refs(RefKind::Branch)`), read after the ops that already reload refs. Sync's ahead and behind counts (`sync_counts`) read them; the graph reads its own lists with the walker (R1). The Changes section takes the remaining height (`flex_1`), open or closed.
- **FR-003**: switching and creating branches stay in the branch picker (`004`). Remote branches show in the graph's Branches list while Show Remote Branches is on (`origin/main`, "remote"). Remote management (URLs, add, delete) is not shown until `026-settings-git` adds Settings → Git → Remotes.
- **Rationale**: the design removed the section (`Main.dc.html`), and nothing in it was the only way to do something: it only listed refs and offered Refresh.
- **Alternatives**: keeping a Remotes-only section until `026` (the design has no such section).

## R7. Settings "Show stashes" and "Show tags" (FR-001)

- **Decision**: `Graph` gets `show_stashes: bool` and `show_tags: bool`, both `true`, and passes them in `GraphOptions`. `026-settings-git` will set them from `[git.graph] show_stashes` and `show_tags`, and changing either reloads the walker. The Stashes and Tags lists stay in the toolbar whatever the settings say.
- **Rationale**: the switches change what the walker draws, so they go through the same options the walker already takes; no settings code is written before `026` exists.

## R8. The stash menu and the details row

- **Decision**: right-clicking a stash row opens the commit menu's frame with the stash entries of the design:
  - Apply Stash…, Pop Stash… and Drop Stash…, then a rule;
  - Create Branch from Stash…, then a rule;
  - Copy Stash Name to Clipboard and Copy Stash Hash to Clipboard.

  Apply and Pop run at once, as Checkout… does in `005`. Drop asks first, with `dialog::destructive`: "Drop stash@{0}?", the stash message in the body, and the buttons Cancel and "Drop". Create Branch from Stash opens the branch picker at its name step with the stash as target. The write entries fade while the block is busy, as in `023`. A conflicting apply shows the warning "Stash applied with conflicts. Resolve them in Merge Changes; the stash was kept.", like Migrate Changes.

  The details row of a stash lists its tracked changes against the base, from `commit_diffs` as for any commit, and under the message a muted line reads "Stash · untracked files included" or "Stash · untracked files not included".
- **Rationale**: these labels and order come from the design. Untracked files sit in the stash's third commit, and listing them would need a second diff source. The note tells the user they exist (deviation).
