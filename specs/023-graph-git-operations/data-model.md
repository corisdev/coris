# Data model: Git operations of the Git Graph

## Core (`coris_git`)

### `ResetMode`

`Soft | Mixed | Hard`. Each is passed to `git reset` as `--soft`, `--mixed` or `--hard`. The default is `Mixed`.

| Mode | HEAD | Index | Working tree |
|---|---|---|---|
| `Soft` | moves | kept | kept |
| `Mixed` | moves | reset to the commit | kept |
| `Hard` | moves | reset to the commit | tracked files reset; untracked kept |

### `GitError` additions

| Variant | When |
|---|---|
| `InvalidTagName(String)` | `is_valid_tag_name` refuses the name. The text is shown under the dialog's field: "Enter a tag name", "“x y” isn’t a valid tag name". |
| `AlreadyMerged` | `merge_commit` of a commit that is HEAD or an ancestor of HEAD. Nothing runs. |
| `MergeConflict(String)` | `merge_commit` stopped on conflicts and was aborted. The repository is unchanged, and the text is git's output. |

Other failures are `Command(output)` as before. A merge conflict is aborted first and returned as `MergeConflict` (research R2).

### `RepoStatus::discarded_by_hard_reset(&self) -> usize`

The number of distinct paths in `changes` whose kind is not `Untracked`, whether staged, unstaged or conflicted. A file with both a staged and an unstaged change counts once.

### `CommitInfo::matches(&self, query: &str) -> bool`

- An empty query (after trimming) returns false.
- Otherwise the result is true when the lowercased query is a substring of the lowercased `summary`, `body`, `author` or `author_email`, or a prefix of `id`.

### `is_valid_tag_name(name: &str) -> Result<(), GitError>`

The name must not be empty, must not start with `-`, and `refs/tags/<name>` must be a valid reference name.

## UI (`coris_ui`)

### `CommitOp` (git panel)

It gains `Tag { name, message }`, `Merge` and `Reset(ResetMode)`, and becomes `Clone` instead of `Copy`. Each maps to a new `Op`: `AddTag { id, name, message }`, `Merge(id)`, `Reset(id, mode)`. `Op::Fetch` is started by `GitPanel::run_fetch(repo)`. All four count as writes, so they get the trust check, and all four reload refs.

### `RepoBlock.fetching: bool`

True from the start of `Op::Fetch` until its `finish`. The graph's toolbar reads it.

### `Graph.find: Option<Find>`

| Field | Type | Rule |
|---|---|---|
| `query` | `Entity<InputState>` | the field above the table |
| `matches` | `Vec<usize>` | indices into `Graph.rows`, ascending, recomputed on query change and page load |
| `current` | `Option<usize>` | index into `matches`; kept on the same commit when matches are recomputed, else the first match at or after the old row |

`None` means the field is closed and no row is marked.

## State transitions

- **Reset dialog**: the dialog opens with Mixed selected. Picking a mode changes the selection, and Reset either runs the reset or, when the mode is Hard and the count is above 0, opens the destructive confirmation. Confirming that runs the reset.
- **Fetch button**: it starts idle. A press sets `fetching` (and the trust dialog may come first). When the op finishes it goes back to idle, then either rebuilds the walker or opens the error dialog.
- **Find**: the field starts closed. The Find button or Cmd/Ctrl+F opens it with focus in the field. Typing recomputes `matches`. Enter and Shift+Enter move `current`. Escape closes the field and gives focus back to the table.
