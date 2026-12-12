# Data model: Stashes and tags in the Git Graph

## Core (`coris_git`)

### `RefDetail` additions

| Field | Type | Kinds | Meaning |
|---|---|---|---|
| `commit` | `Option<CommitId>` | Stash, Tag | The stash commit; the commit the tag peels to. |
| `base` | `Option<CommitId>` | Stash | The stash commit's first parent: the commit it was made on. |
| `untracked` | `bool` | Stash | The stash holds untracked files (a third parent). |
| `message` | `Option<String>` | Stash, Tag | Stash: git's reflog message. Tag: the annotation's first line, else the tagged commit's summary. |

The order is unchanged: stashes by index, tags newest first.

### `GraphOptions`

| Field | Type | Default |
|---|---|---|
| `filter` | `Option<String>` | `None` (Show All) |
| `remotes` | `bool` | as before |
| `stashes` | `bool` | `true` |
| `tags` | `bool` | `true` |

It replaces the `filter` and `remotes` arguments of `Repository::graph`.

### `StashMark`

`{ name: String /* stash@{n} */, untracked: bool }`, set on `GraphRow.stash` for a stash row and `None` for a commit.

### `GraphRow.stash: Option<StashMark>`

When it is set, `commit` is the stash commit with `parents == [base]`, `refs` is empty, and `color == STASH_COLOR`.

### `STASH_COLOR: u8 = 4`

The lane color of a stash row and its segment toward the base. Colors 0 to 3 keep their meaning.

### `StashRef`

`{ index: usize, id: CommitId }`. A write first checks that reflog entry `index` of `refs/stash` has `id`.

### `StashApplied`

`Clean | Conflicts`. `Conflicts` means git stopped with conflicted entries in the index, the stash is kept, and the conflicts are in the working tree.

### `GitError` additions

| Variant | When |
|---|---|
| `StashMoved` | The `StashRef` no longer names the same stash. Nothing ran. |

### `GraphWalker::position(&self, id: &CommitId) -> Option<usize>`

The row index `id` will have, or already has, in this walk.

## UI (`coris_ui`)

### `Graph` additions

| Field | Type | Rule |
|---|---|---|
| `stashes` | `Vec<RefEntry>` | read with the walker; feeds the Stashes chip and list |
| `tags` | `Vec<RefEntry>` | read with the walker; feeds the Tags chip and list |
| `branches` | `Vec<BranchChoice>` | was `Vec<String>`; from `branch_choices()`, remote ones kept only while `remotes` is on; rows get a description and an age |
| `merged` | `HashSet<String>` | local branches whose `RefDetail.merged` is true, from `refs(Branch)` |
| `show_stashes`, `show_tags` | `bool` | `true` until `026-settings-git` |
| `menu_filter` | `Option<Entity<InputState>>` | created when a list opens; `None` when closed |
| `pending_reveal` | `Option<CommitId>` | a reveal waiting for pages or for a reload to Show All |

`GraphMenu` gains `Stashes` and `Tags`.

### `ListRow`

`{ check: bool, icon: IconName, tint: u32, name: String, text: String, when: String, pick: action }`. The rows of the four lists are:

| List | name | text | when | tint |
|---|---|---|---|---|
| Repo | folder name | current branch | (empty) | foreground |
| Branches | "Show All", then branch names | "current" (`BranchChoice.current`), "remote" (`BranchChoice.remote`), "merged" (in `Graph.merged`) or empty | age of `BranchChoice.time` | foreground |
| Stashes | `stash@{n}` | stash message | age | muted (stash grey) |
| Tags | tag name | annotation or commit summary | age | tag yellow |

### `CommitOp` / `Op` additions (git panel)

`Op::ApplyStash(StashRef)`, `Op::PopStash(StashRef)`, `Op::DropStash(StashRef)` and `Op::StashBranch { stash: StashRef, name: String }`. All are writes, so they get the trust check, and all reload refs. A `StashApplied::Conflicts` result sets `Outcome.conflicts`.

### `GitPanel` removals

`ref_kind`, `ref_expanded`, `refs_open`, `set_ref_kind`, `reload_refs`, `toggle_ref_repo`, and the module `git_refs`. `RepoBlock.refs` always holds branches.

## State transitions

- **Toolbar list**: it starts closed. A chip click opens it with an empty, focused filter field. Typing narrows the rows, and the heading switches between "N" and "N of M". A row click, or Enter on the first row, closes the list and runs the pick. Escape, a click outside, or the chip again closes it.
- **Reveal**: when the row is loaded, it is selected and scrolled. When it is in the walk but not loaded, pages load until it is, then it is selected. When it is not in the walk and a filter is set, the filter goes to Show All, the graph reloads, and the reveal is retried once. Otherwise a warning notification shows.
- **Stash op**: an idle stash goes through the trust check and the busy state. A clean result reloads, and the row is gone after a Pop or a Drop. A conflict reloads, keeps the stash and shows a warning. `StashMoved` or a `Command` error opens the failure dialog, and nothing changes.
