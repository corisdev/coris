# Feature Specification: Stashes and tags in the Git Graph

**Feature Branch**: `feat/024-graph-stashes-tags`

**Created**: 2026-12-12

**Status**: Implemented

**Input**: The design moved stashes and tags into the Git Graph and removed the Repositories panel (Branches, Remotes, Stashes, Tags) from the Source Control view. Depends on `005-git-graph`.

**Design reference**: `corisdev/coris-design` @ `dae88b2` (synced 2026-12-13: its screens changed since `26e4c8c` only in the shared chrome — sessions sidebar `ec65498`/`4ec2942`/`f8046e5`, command center `de6c5d2`, Tasks and Timeline icons `51bedab`, menu labels `b0b3d17` — owned by `027`, `003`, `008`, `033`, `034`, `035`) Synced to `dae88b2` on 2026-12-14: `2a56330`, `10401d7` and `dae88b2` change only the shared chrome (no logo or menu labels in the title bar, the running and needs-you counts in the Sessions header, the language server item in the status bar), owned by `003`, `035`, `027` and `019`.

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
- **FR-003**: Removing the Repositories section MUST NOT remove what it did: switching branches stays in the branch picker, and remote branches show in the graph's Branches list while Show Remote Branches is on; remote management (URLs, add, delete) moves to Settings → Git (`026-settings-git`) and is not shown in between.

## Deviations from the design

| Where | Design | Built | Why |
|---|---|---|---|
| Tags hint | "right-click a tag to delete or push it" | "Click a tag to jump to its commit. Right-click a commit to add a tag." | Pushing tags is out of scope, and deleting a tag is not in this spec. |
| Repo list | The age column shows the language (Rust, TypeScript) | Empty | Coris detects no project language; the design's values are sample data. |
| Stash details | "Stash · untracked files not included." | "included" or "not included"; the files list only tracked changes | Untracked files sit in the stash's third commit (research R8). |
| Apply and Pop | Labels end in "…" | They run at once; only Drop asks | Same as Checkout… in `005`; the spec asks a confirmation for Drop only. |
| Stash placement | `stash@{0}` at the top | Right above its base | It is the top when the stash was made on HEAD; otherwise it stays next to its base (research R2). |
| Commit and stash menus | The full id (`menuHash`) heads the menu | No id line; the menu starts with its first entry | Asked by the user (2026-12-12), and the commit menu was fixed in `afbc994`; the id is in the details row and in Copy … Hash. |
| Branches hint | "Tick the branches to draw. “Show All” draws…" | Starts at "“Show All” draws…" | The filter picks one branch (`005`); there are no ticks. |
| Remotes | Removed with the Repositories section | Remote branches in the Branches list; remote management not shown until `026-settings-git` | FR-003 moves it to Settings → Git. |

## Out of scope

Creating stashes from the Changes tab (already in `004-git-panel`), pushing tags.
