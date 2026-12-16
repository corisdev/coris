# Feature Specification: Interactive rebase

**Feature Branch**: `feat/025-interactive-rebase`

**Created**: 2026-12-12

**Status**: Implemented

**Input**: The new screen `InteractiveRebase.dc.html`, opened from "Rebase current branch on this Commit…" in the Git Graph commit menu. Depends on `005-git-graph` and `023-graph-git-operations`.

**Design reference**: `corisdev/coris-design` @ `dae88b2` (synced 2026-12-13: its screens changed since `26e4c8c` only in the shared chrome — sessions sidebar `ec65498`/`4ec2942`/`f8046e5`, command center `de6c5d2`, Tasks and Timeline icons `51bedab`, menu labels `b0b3d17` — owned by `027`, `003`, `008`, `033`, `034`, `035`) Synced to `dae88b2` on 2026-12-14: `2a56330`, `10401d7` and `dae88b2` change only the shared chrome (no logo or menu labels in the title bar, the running and needs-you counts in the Sessions header, the language server item in the status bar), owned by `003`, `035`, `027` and `019`.

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

**Screens**: `screens/InteractiveRebase.dc.html`, `screens/SourceControl.dc.html` (the menu entry)

## Scope

- `coris_git`: the commits that a rebase onto a given commit would replay, oldest first; running a rebase from a todo list of `pick`, `reword`, `edit`, `squash`, `fixup` and `drop` with the new order and messages, without opening an editor; abort; continue after an `edit` or a conflict.
- `coris_ui`: the screen of the design: a list of the commits to replay, newest first as the Git Graph draws them, each with an action, drag to reorder, the base commit as the last row, a notice that a force push will be needed when the branch is already published, a keyboard legend, Start Rebase and Abort.

## User Scenarios & Testing

### User Story 1 - Reorder, squash and drop (Priority: P1)

1. **Given** the menu entry on a commit, **When** the user picks it, **Then** the screen lists the commits between that commit and HEAD, newest first, all set to `pick`, with the base commit as the last row, under the oldest.
2. **Given** the list, **When** the user changes an action or drags a row, **Then** the list reflects it and Start Rebase stays enabled only while the oldest row (the one above the base) is not `squash` or `fixup`: a melding row melds into the row below it.
3. **Given** Start Rebase, **When** the rebase runs cleanly, **Then** the screen closes and the graph shows the new history.
4. **Given** a conflict or an `edit`, **When** the rebase stops, **Then** the user sees which commit stopped, can resolve in the Changes tab, and continue or abort.

## Requirements

- **FR-001**: Abort MUST restore the branch exactly as it was before Start Rebase.
- **FR-002**: The screen MUST warn when a commit to replay is already on a remote branch.
- **FR-003**: Keyboard use MUST cover moving a row, changing its action and Start/Abort, as the legend says.
- **FR-004**: No editor is spawned: messages for `reword` and `squash` come from the screen.

## Deviations from the design

| Where | Design | Built | Why |
|---|---|---|---|
| Messages | No message field; reword note "stops to edit the message" | A Message field under a reword row or a squash group; the note reads "uses the message below" | FR-004: no editor, the message comes from the screen (research R3). |
| Legend | "`/` search" | Left out | Not in the spec's scope; the list is a few rows. |
| "Oldest first ▾" chip | A dropdown | A static label "Newest first" | User feedback 2026-12-17: oldest first over a base drawn last read as a log, so squash on the top row was refused. The rows are drawn newest first, down to the base; `coris_git` keeps git's todo order, and squash and fixup read "melds into the commit below". Up and Down, Alt Up and Down and the drop line of a drag follow the screen. |
| Stopped state | Not drawn | Header line with the stop and its reason, Continue and Abort in the footer | US1.4 needs it; the design shows only preparation. |
| Merges in range | Not drawn | A notice that merges are flattened | `--rebase-merges` is out of scope; git drops merges (research R1). |
| Start | Always shown enabled | Disabled with a reason for local changes, nothing to rebase, a melding first row, all dropped, or an empty message | git would refuse or fail halfway; refusing earlier changes nothing. |
| Start and the first row | Acceptance 2: "the first row" | "The first row that is not `drop`" (`TodoProblem::NoCommitAbove`) | git skips drop lines, so a squash after a dropped first row melds into nothing. |
| `exec` | Out of scope | Coris writes `exec git commit --amend -F <file>` lines itself; they never show on the screen | Applies the screen's messages without an editor (research R2, FR-004). |

## Out of scope

Editing a message in the middle of a conflict, `exec` and `break` lines, rebasing merges (`--rebase-merges`).
