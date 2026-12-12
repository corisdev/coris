# Feature Specification: Stashes and tags in the Git Graph

**Feature Branch**: `feat/024-graph-stashes-tags`

**Created**: 2026-12-12

**Status**: Draft

**Input**: The design moved stashes and tags into the Git Graph and removed the Repositories panel (Branches, Remotes, Stashes, Tags) from the Source Control view. Depends on `005-git-graph`.

**Design reference**: `corisdev/coris-design` @ `26e4c8c`

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

**Screens**: `screens/SourceControl.dc.html` (toolbar lists Stashes and Tags, stash rows, tag chips, the dropdown filter box), `screens/Main.dc.html` (the Source Control view without the Repositories section)

## Scope

- `coris_git`: list stashes (name, message, the commit each was made on) and tags with their commits; apply, pop and drop a stash; create a branch from a stash. The walker can add a stash as a row that branches off its base commit, and label tags with a tag icon.
- `coris_ui`: the toolbar gains **Stashes** and **Tags** lists, each with a count; clicking an entry scrolls to and selects its commit. The four toolbar dropdowns (Repo, Branches, Stashes, Tags) open a list with a focused filter field on top: typing narrows rows by name and description, the heading shows "2 of 3" while filtering and "No matches" when empty. The Repositories section is removed from the Changes tab, so Changes uses the full height.

## User Scenarios & Testing

### User Story 1 - Find a stash or a tag (Priority: P1)

1. **Given** a repository with stashes and tags, **When** the toolbar renders, **Then** Stashes and Tags show their counts.
2. **Given** an open list, **When** the user types in its filter field, **Then** rows narrow by name and description and the heading reads "N of M", or "No matches".
3. **Given** a list entry, **When** the user clicks it, **Then** the graph shows and selects that commit.

### User Story 2 - Act on a stash (Priority: P2)

1. **Given** a stash row (hollow grey node, `stash@{0}` chip, branching off its base commit), **When** the user right-clicks it, **Then** the menu offers Apply, Pop, Drop, Create Branch from Stash, Copy name and Copy hash.
2. **Given** Drop, **When** the user confirms, **Then** the stash is gone and the row disappears after the reload.

## Requirements

- **FR-001**: Stash rows and tag chips MUST follow the settings "Show stashes" and "Show tags" (`026-settings-git`); until that page exists both are on.
- **FR-002**: Apply and Pop that conflict MUST leave the stash in place and report the conflict.
- **FR-003**: Removing the Repositories section MUST NOT remove what it did: switching branches stays in the branch picker, and remotes move to Settings → Git (`026-settings-git`).

## Out of scope

Creating stashes from the Changes tab (already in `004-git-panel`), pushing tags.
