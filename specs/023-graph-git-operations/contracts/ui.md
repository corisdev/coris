# Contract: UI of the Git Graph operations

This contract adds to [`005` ui.md](../../005-git-graph/contracts/ui.md). Sizes and colors are theme tokens. Element ids are stable for window tests. Dialog ids follow `013-dialogs`: `dialog`, `dialog-cancel` and `dialog-confirm`.

## Commit menu

`graph-menu-tag`, `graph-menu-merge` and `graph-menu-reset` lose their faded state and open the dialogs below. `graph-menu-rebase` stays faded (`025-interactive-rebase`). Every write goes through the git panel's `run`, which brings the trust check, the busy state, the error dialog and the reload after it. While the shown block is `busy` (a fetch or another write is running), the menu's write entries (Tag, Checkout, Cherry Pick, Revert, Merge, Reset) are drawn faded and do nothing.

| Entry | Dialog | Confirm runs | After |
|---|---|---|---|
| Add Tag… | `add_tag` | `Op::AddTag { id, name, message }` | the tag chip (`warning`) shows on the row after the graph reloads |
| Merge into current branch… | `merge` | `Op::Merge(id)` | a merge commit at the top of the graph |
| Reset current branch to this Commit… | `reset` | `Op::Reset(id, mode)` | the HEAD and branch chips move to the row |

### `add_tag`

This dialog uses the info level and the title "Add tag at <short id>". It has:

- the field `dialog-tag-name`, focused, with the placeholder "Tag name";
- under that field, `dialog-tag-error`, which shows the result of `is_valid_tag_name` once the field is not empty;
- the field `dialog-tag-message`, three lines, with the placeholder "Message (optional): an annotated tag when filled".

The buttons are `dialog-cancel` and `dialog-confirm` "Add Tag". "Add Tag" is the default and is disabled while the name is invalid. Enter in the name field confirms. Escape cancels.

### `merge`

This dialog uses the info level and asks "Merge <short id> into <branch>?". When HEAD is detached, `<branch>` is "HEAD". The body shows the commit's summary in the code font, then "A merge commit is created even when a fast-forward is possible." The buttons are `dialog-cancel` and `dialog-confirm` "Merge", and "Merge" is the default.

When the merge fails, the error dialog opens with the title "Couldn’t merge the commit":

- for `MergeConflict`, the message reads "The merge stopped on conflicts and was undone. Nothing changed.", with git's `CONFLICT …` lines under Details;
- for `AlreadyMerged`, the message reads "<branch> already contains this commit. Nothing was merged."

### `reset`

This dialog uses the warning level and asks "Reset <branch> to <short id>?". The radios are:

- `dialog-reset-soft`: "Soft: keep all changes, staged";
- `dialog-reset-mixed`: "Mixed: keep changes, unstaged". It is selected first;
- `dialog-reset-hard`: "Hard: discard all changes to tracked files". Its label is in `danger`.

The buttons are `dialog-cancel` and `dialog-confirm` "Reset". "Reset" is `danger` while Hard is selected, and Cancel is the default.

When Hard is chosen, a fresh `status()` is read in the background, and N is `discarded_by_hard_reset()` of that read. When N > 0 a second dialog opens. When the read fails, the error dialog opens and nothing is reset. It is `dialog::destructive`, titled "Discard local changes to N file(s)?", with the consequence "This can’t be undone. Untracked files are kept." and the confirm "Reset and discard". With N = 0, the reset runs at once. A failed reset opens the error dialog titled "Couldn’t reset the branch".

## Toolbar

The toolbar ends with the Find button `graph-find`, then the Fetch button `graph-fetch` ("Fetch from remotes"), then `graph-refresh`. These are the design's icon buttons: a magnifier and a cloud.

- **Fetch**:
  - a press runs `Op::Fetch` for the shown repository, after the trust check;
  - while the block's `fetching` flag is true, the cloud icon is replaced by a loader icon, the tooltip reads "Fetching…", and the button does nothing;
  - the window and the table stay usable;
  - when the fetch ends, `StatusChanged` rebuilds the walker, so the new remote commits show;
  - a failure opens the error dialog titled "Fetch failed".
- **Find** (and the action `FindInGraph`: Cmd+F on macOS, Ctrl+F on Linux, while the tab has focus) opens `graph-find-bar`. The bar is 32 high and sits between the toolbar and the header, with a bottom border. It holds:
  - `graph-find-input`, focused, with the placeholder "Find by message, author or hash";
  - `graph-find-count`, which shows "N of M", or "N of M+" while more history can load, or "No results";
  - `graph-find-prev` and `graph-find-next`;
  - `graph-find-close`.
- **Matching rows** have the `match-highlight` background. The current match also has a 2 px `primary` bar at its left edge and is scrolled into view.
- **Keys in the find field**: Enter goes to the next match and Shift+Enter to the previous one, both wrapping. Escape closes the bar, clears the marks and gives focus back to the table. The selection and the details row do not change.

## Window tests (`graph_view.rs`, `#[gpui_kit::test]`, real temporary repositories)

1. Add Tag in a trusted repository: the dialog opens, an invalid name shows the error, a valid name creates the tag, and its chip shows on the row.
2. Merge from the menu creates a merge commit at the top. A conflicting merge opens the error dialog and leaves HEAD unchanged.
3. Reset Hard with one modified file asks the second confirmation naming 1 file, and Cancel there changes nothing; it still does so when the block's cached status is `None`. Reset Mixed runs without a second dialog. While the block is busy, the write entries are faded.
4. Fetch from a repository with an origin that has a new commit: the button shows progress, then the remote branch chip moves.
5. Find: typing marks the matching rows, Enter moves to the next, the count updates, and Escape clears the marks.
6. In an untrusted folder, each of the four operations opens the trust dialog first.
