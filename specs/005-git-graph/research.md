# Research: Git Graph and commit actions

## R1. Walking history

- **Decision**: `GraphWalker` creates a `git2::Revwalk` with `TOPOLOGICAL | TIME`, pushes HEAD and every branch, remote branch and tag (or only the chosen branch for a filter), and collects the ids once into a `Vec<Oid>`. Pages read the commit objects for the next slice. The walker keeps the ids, a cursor, the lane state and the ref-label map, and reopens the repository per page (no handle kept, as `GitRepository` does).
- **Rationale**: topological order is required so a parent never precedes its child, which the lane assignment relies on. Ids are 20 bytes: 100,000 are 2 MB, and libgit2 sorts them in a fraction of a second; the total ("X of Y") is known at once. Reading commits per page keeps the first page fast.
- **Alternatives**: `git log --topo-order` through a process (needs parsing, runs repository config); re-walking per page from a cursor (quadratic); keeping a `Revwalk` in the walker (self-referential borrow of the repository).

## R2. Lane assignment

- **Decision**: a pure `LaneState` holds `lanes: Vec<Option<Slot>>`, a slot being the commit id the lane is waiting for and a color index. `push(commit, parents) -> Row` places the commit in the first lane waiting for it (all lanes waiting for it end here), else in the first free lane (a branch tip); its first parent takes the commit's lane, further parents take a lane already waiting for them or a free one; lanes waiting for nothing are freed. The row reports the dot's lane, the lanes passing through, the lanes joining the dot from above, and the lanes leaving it below, each with its color.
- **Rationale**: the usual git-graph algorithm: one pass, state of at most the number of open branches, resumable across pages, `O(parents)` per commit.
- **Colors**: a slot's color index is set when its lane is created: 0 for the chain that starts at HEAD's commit (drawn `primary`), then 1, 2, 3 in turn (`agent`, `success`, `purple`) for lanes created later, so a lane keeps its color down the page. Which lane is "an agent's" needs sessions (M6); until then colors only separate lanes.

## R3. Drawing the graph cell

- **Decision**: each row's 64-wide cell is a GPUI `canvas` that strokes, with `PathBuilder`, the segments of the row: vertical pieces at `x = 12 + 18·lane` (2 px, round joins), cubic curves between a dot and a lane that joins or leaves it, and the dot (radius 4.5, fill the lane color, 1 px `background` ring). Lanes beyond the cell width (4 lanes) are clipped.
- **Rationale**: matches the design's SVG (lanes at 12, 30, 48, 66; curves `C x y1 x2 y2`); a canvas per visible row only, in a `uniform_list`.
- **Alternatives**: one SVG element per row (no dynamic SVG path in GPUI without a file); one canvas for the whole list (breaks virtualization).

## R4. Ref labels, author kind

- **Decision**: while building the walker, every reference is read once into `HashMap<Oid, Vec<RefLabel>>`: local branches, remote branches (without `<remote>/HEAD`), tags (peeled to commits) and `HEAD`. A row's labels are sorted HEAD, branches, remotes, tags. `AuthorKind::You` when the commit's author email equals `user.email` of the repository's configuration (read with `git2`), else `Other`.
- **Rationale**: FR-012 wants session records for agents, which do not exist before M6; the user's git identity half is available now.

## R5. Commit operations

- **Decision**: `checkout_commit` runs `git switch --detach <id>`; `cherry_pick` runs `git cherry-pick <id>`; `revert_commit` runs `git revert --no-edit <id>`. When cherry-pick or revert exits non-zero and leaves an operation in progress (conflicts, empty commit), `coris_git` runs `git cherry-pick --abort` or `git revert --abort` and returns `GitError::Command` with git's output, so the repository is unchanged (spec US5 scenario 4). A checkout refused for local changes returns `WouldOverwrite` as `switch` does of `021`. Merge commits are cherry-picked and reverted with `-m 1`.
- **Rationale**: git's own commands, hooks and identity apply as for the other writes; aborting keeps the "unchanged repository" promise without a conflict UI (3-way merge is a later spec).
- **Alternatives**: leaving the conflict state for the Merge Changes group (needs the 3-way view to be usable).

## R6. The diff of a commit

- **Decision**: `commit_diffs(id)` uses `git2` `diff_tree_to_tree(first parent's tree or none, commit tree)` with 3 lines of context and rename detection, and converts each patch through the same function as `021`, with `FileDiff.side = DiffSide::Commit`, old text from the parent blob, new text from the commit blob. The pane shows every file as a group (`FileHeader` rows). Hunk actions are not offered for `DiffSide::Commit`.
- **Rationale**: one view, one conversion; the Clarification asks for the commit's changes against its first parent.
- **Limit**: a commit touching more than 300 files shows the first 300 and a note "and N more files", so the read stays fast.

## R7. Opening the tab and keeping it current

- **Decision**: `CenterTab::Graph` is one tab, not closable, drawn after Terminal (the design's order: Chat, Terminal, Git Graph). It opens from the tab, the git panel's graph button (that repository), "Review diff", the status bar's branch and the action `ShowGraph` (Ctrl+Shift+G). It reads again (new walker, same selection when the commit still exists) when the git panel's status of its repository changes (`StatusChanged`), so a commit, checkout or branch change appears within a second.
- **Rationale**: same event as the diff tabs of `021`.

## R8. Repository selector and branch filter

- **Decision**: the two toolbar chips open a menu under them listing the workspace's repositories, and "All branches" plus the local branches (from `branch_choices`); picking one rebuilds the walker. The menu uses the look of `workspace_menu.rs`. Anything beyond picking is out of scope (spec).

## R9. Status bar on this screen

- **Decision**: with the Graph tab active the status bar shows the selected repository's branch, ahead and behind, "N staged · M changed", the conflict count in `warning` when it is not zero, and on the right "X commits shown of Y"; the counts come from the git panel's status (`004`), the shown and total counts from the walker.
