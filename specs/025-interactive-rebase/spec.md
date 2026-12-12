# Feature Specification: Interactive rebase

**Feature Branch**: `feat/025-interactive-rebase`

**Created**: 2026-12-12

**Status**: Draft

**Input**: The new screen `InteractiveRebase.dc.html`, opened from "Rebase current branch on this Commit…" in the Git Graph commit menu. Depends on `005-git-graph` and `023-graph-git-operations`.

**Design reference**: `corisdev/coris-design` @ `26e4c8c`

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

**Screens**: `screens/InteractiveRebase.dc.html`, `screens/SourceControl.dc.html` (the menu entry)

## Scope

- `coris_git`: the commits that a rebase onto a given commit would replay, oldest first; running a rebase from a todo list of `pick`, `reword`, `edit`, `squash`, `fixup` and `drop` with the new order and messages, without opening an editor; abort; continue after an `edit` or a conflict.
- `coris_ui`: the screen of the design: a list of the commits to replay, oldest first, each with an action, drag to reorder, the base commit as the last row, a notice that a force push will be needed when the branch is already published, a keyboard legend, Start Rebase and Abort.

## User Scenarios & Testing

### User Story 1 - Reorder, squash and drop (Priority: P1)

1. **Given** the menu entry on a commit, **When** the user picks it, **Then** the screen lists the commits between that commit and HEAD, oldest first, all set to `pick`, with the base commit as the last row.
2. **Given** the list, **When** the user changes an action or drags a row, **Then** the list reflects it and Start Rebase stays enabled only while the first row is not `squash` or `fixup`.
3. **Given** Start Rebase, **When** the rebase runs cleanly, **Then** the screen closes and the graph shows the new history.
4. **Given** a conflict or an `edit`, **When** the rebase stops, **Then** the user sees which commit stopped, can resolve in the Changes tab, and continue or abort.

## Requirements

- **FR-001**: Abort MUST restore the branch exactly as it was before Start Rebase.
- **FR-002**: The screen MUST warn when a commit to replay is already on a remote branch.
- **FR-003**: Keyboard use MUST cover moving a row, changing its action and Start/Abort, as the legend says.
- **FR-004**: No editor is spawned: messages for `reword` and `squash` come from the screen.

## Out of scope

Editing a message in the middle of a conflict, `exec` and `break` lines, rebasing merges (`--rebase-merges`).
