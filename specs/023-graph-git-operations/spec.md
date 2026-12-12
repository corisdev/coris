# Feature Specification: Git operations of the Git Graph

**Feature Branch**: `feat/023-graph-git-operations`

**Created**: 2026-12-12

**Status**: Draft

**Input**: What `005-git-graph` drew but could not run: the commit menu entries Add Tag, Merge into current branch, Reset current branch to this Commit, and the toolbar buttons Fetch and Find. Depends on `005-git-graph` (the table, the details row and the commit menu) and `021-source-control-review` (the trust check, the confirm and error dialogs of the git panel).

**Design reference**: `corisdev/coris-design` @ `26e4c8c`

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

**Screens**: `screens/SourceControl.dc.html` (toolbar buttons Find and Fetch from remotes, the commit menu), `screens/Dialogs.dc.html` (confirm and error dialogs)

## Scope

- `coris_git`: create a tag (lightweight, or annotated with a message) on a commit; merge a commit into the current branch (a conflict is aborted and reported, as cherry-pick does); reset the current branch to a commit in `--soft`, `--mixed` and `--hard` modes; fetch from the remotes, with prune as an option.
- `coris_ui`: the three entries leave their faded state; each opens a dialog that names the commit and, for Reset, asks for the mode; Fetch shows progress in the toolbar; Find opens a field above the table that jumps between rows whose message, author or hash match.

## User Scenarios & Testing

### User Story 1 - Tag, merge and reset from a commit (Priority: P1)

**Acceptance Scenarios**:

1. **Given** the commit menu, **When** the user picks "Add Tag…", **Then** a dialog asks for a name and an optional message, and the tag chip appears on that row.
2. **Given** a commit that merges cleanly, **When** the user picks "Merge into current branch…" and confirms, **Then** a merge commit is created and the graph shows it at the top.
3. **Given** a merge that conflicts, **When** the user confirms, **Then** nothing changes in the repository and the error dialog says why.
4. **Given** "Reset current branch to this Commit…", **When** the dialog opens, **Then** it offers Soft, Mixed and Hard, Hard is marked destructive, and a Hard reset with local changes asks for a second confirmation.

### User Story 2 - Fetch and Find (Priority: P2)

1. **Given** the toolbar, **When** the user presses Fetch, **Then** the remotes are fetched, new commits appear after the graph reloads, and a failure opens the error dialog.
2. **Given** Find, **When** the user types, **Then** matching rows are marked, Enter moves to the next match and Escape closes the field.

## Requirements

- **FR-001**: Every write MUST run through the git program after the trust check of `004-git-panel`, never through hooks the user did not expect (same rule as `005` FR on commit operations).
- **FR-002**: A failed or conflicting operation MUST leave the repository as it was.
- **FR-003**: Hard reset MUST say how many local changes it throws away before it runs.
- **FR-004**: Fetch MUST NOT block the window; the walker is rebuilt when it ends.

## Out of scope

Interactive rebase (`025-interactive-rebase`), stashes and tag lists (`024-graph-stashes-tags`), push and pull.
