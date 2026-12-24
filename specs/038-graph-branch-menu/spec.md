# Feature Specification: Graph branch menu and Drop Commit

**Feature Branch**: `feat/038-graph-branch-menu` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-15

**Status**: Implemented

**Input**: User feedback, one list: the Git Graph's commit menu has no Drop Commit, and a branch chip has no menu of its own (Checkout Branch, Rename Branch, Delete Branch, Merge into current branch, Rebase current branch on Branch, Push Branch, then Copy Branch Name to Clipboard).

**Design reference**: `shoaldev/shoal-design` @ `a4072bc`. The design does not draw a branch menu or Drop Commit; the Deviations section lists them. The menu reuses the commit menu's frame, items and rules (`023`, `024`).

## Clarifications

### Session 2026-12-15

- Q: How is a commit dropped? → A: `git rebase --onto <id>^ <id>` through the git CLI, after a confirmation. Only a commit with one parent that the current branch contains, with no merge commit between it and HEAD. A conflict aborts the rebase and reports it; nothing changes.
- Q: Where does the branch menu open? → A: a right-click on a branch chip (local or remote) of a row. A right-click anywhere else on the row still opens the commit menu.
- Q: A remote chip (`origin/x`)? → A: its menu shows only the entries that apply: Checkout Branch, Delete Remote Branch, Merge, Rebase, Pull, Create Archive, Select in Branches Dropdown and Copy Branch Name (extended 2026-12-23).
- Q: Delete Branch of a branch that is not merged? → A: `git branch -d` first; when git refuses because it is not fully merged, a second destructive dialog offers Force Delete (`-D`). It never deletes the remote branch; that is the remote chip's Delete Remote Branch.
- Q: Push Branch without an upstream? → A: `git push -u origin <branch>`. With an upstream, the branch is pushed to it.
- Q: Rebase current branch on Branch? → A: the Interactive Rebase tab onto the branch's tip, as "Rebase current branch on this Commit…" (`025`).

### Session 2026-12-23

- Q: Which menu does the current branch get? → A: the local menu on its local chip, with the entries that cannot apply faded, and the remote menu on its remote chip (`origin/x`).
- Q: Delete Remote Branch? → A: `git push --delete` after a confirmation; the local branch is kept.
- Q: Pull into current branch? → A: `git pull <remote> <branch>` after a confirmation, merging or rebasing as Pull does. Conflicts stay in the working tree to resolve, as Pull leaves them. Faded when HEAD is detached.
- Q: Create Archive? → A: a save dialog beside the repository, named `<branch>.zip`; `git archive` picks the format from the extension.
- Q: Select in Branches Dropdown? → A: the same as a tick in the toolbar's Branches list. It reads "Unselect" when the branch is ticked; with "Show All" no branch is ticked. A ticked branch that no longer exists leaves the list.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Drop a commit (Priority: P1)

- **Given** a commit of the current branch with one parent, **When** the user picks Drop Commit… and confirms, **Then** the commit is gone from the branch, the commits after it are replayed on its parent, and the graph reloads.
- **Given** a merge commit, a root commit, a stash row or a commit the branch does not contain, **Then** Drop Commit is drawn faded or refused with a message; nothing changes.
- **Given** a drop that conflicts, **Then** the rebase is aborted, the branch, index and working tree are as before, and the error dialog says so.

### User Story 2 - The branch menu (Priority: P1)

- **Given** a local branch chip, **When** the user right-clicks it, **Then** a menu floats at the pointer with Checkout Branch, Rename Branch…, Delete Branch…, a rule, Merge into current branch…, Rebase current branch on Branch…, Push Branch, a rule, Create Archive, Select in Branches Dropdown, a rule, Copy Branch Name to Clipboard.
- **Given** a remote branch chip, **When** the user right-clicks it, **Then** the menu has Checkout Branch, Delete Remote Branch…, a rule, Merge into current branch…, Rebase current branch on Branch…, Pull into current branch…, a rule, Create Archive, Select in Branches Dropdown, a rule, Copy Branch Name to Clipboard.
- Checkout Branch switches to it (the switch-refused choices of `012` apply); a remote branch switches to its local branch, made with `--track` when missing. It is faded for the current branch.
- Rename Branch opens a dialog with the name filled in; an invalid name shows its error and disables Rename.
- Delete Branch asks first; it is faded for the current branch. An unmerged branch asks again for Force Delete.
- Merge into current branch asks first and merges the branch with a merge commit ("Merge branch '<name>'"); faded for the current branch.
- Rebase current branch on Branch opens the Interactive Rebase tab; faded for the current branch and for a branch at HEAD's commit.
- Push Branch pushes it at once (as Sync does) to its upstream, or to `origin` with `-u` when it has none. A rejected push opens the error dialog titled "Push was rejected".
- Copy Branch Name puts the name on the clipboard.
- While the repository is busy, the writes are faded. In a folder that is not trusted, every write asks for trust first.

## Deviations from the design

- The commit menu gains Drop Commit… after Revert….
- Branch chips have their own right-click menu; the design has none.

## Requirements

- **FR-001** `coris_git` gains `rename_branch`, `delete_branch`, `push_branch`, `merge_branch`, `drop_commit`, `delete_remote_branch`, `pull_branch` and `archive` (writes through the `git` CLI, checks through `git2`), with integration tests in `tests/branch_menu.rs`. `GitError::NotFullyMerged` carries the refusal of `git branch -d`.
- **FR-002** After any failure the branch, index and working tree are what they were, except a pull that stops on conflicts.
- **FR-003** The menus have GPUI window tests in `graph_view.rs`.
