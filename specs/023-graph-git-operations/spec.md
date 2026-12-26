# Feature Specification: Git operations of the Git Graph

**Feature Branch**: `feat/023-graph-git-operations`

**Created**: 2026-12-12

**Status**: Implemented

**Input**: What `005-git-graph` drew but could not run: the commit menu entries Add Tag, Merge into current branch, Reset current branch to this Commit, and the toolbar buttons Fetch and Find. Depends on `005-git-graph` (the table, the details row and the commit menu) and `021-source-control-review` (the trust check, the confirm and error dialogs of the git panel).

**Design reference**: `shoaldev/shoal-design` @ `dae88b2` (synced 2026-12-13: its screens changed since `26e4c8c` only in the shared chrome — sessions sidebar `ec65498`/`4ec2942`/`f8046e5`, command center `de6c5d2`, Tasks and Timeline icons `51bedab`, menu labels `b0b3d17` — owned by `027`, `003`, `008`, `033`, `034`, `035`) Synced to `dae88b2` on 2026-12-14: `2a56330`, `10401d7` and `dae88b2` change only the shared chrome (no logo or menu labels in the title bar, the running and needs-you counts in the Sessions header, the language server item in the status bar), owned by `003`, `035`, `027` and `019`.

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
- **FR-002**: A failed or conflicting Add Tag, Merge or Reset MUST leave the branch, index and working tree as they were. A failed Fetch MUST NOT change the branch, index or working tree; remote-tracking refs that git updated before the failure may stay updated. (The merge of a pull request's base from "Open Merge Editor", `074` User Story 7, keeps its conflicts: they are what the user asked for.)
- **FR-003**: Hard reset MUST say how many local changes it throws away before it runs.
- **FR-004**: Fetch MUST NOT block the window; the walker is rebuilt when it ends.

## Edge Cases

- HEAD is detached: Merge and Reset act on HEAD, and their dialogs say "HEAD" instead of a branch name.
- The commit is HEAD or already merged: Merge changes nothing and says "<branch> already contains this commit".
- A merge, cherry-pick or revert is already in progress: git refuses, and Coris does not abort the user's operation.
- The repository has no remote: Fetch succeeds and does nothing.
- Fetch needs a credential that the helper or SSH agent does not give: the error dialog shows git's output. Coris never prompts for it (constitution IV).
- A write is asked for while the repository's block is busy (a fetch or another write is running): the commit menu's write entries are faded and do nothing.

## Success Criteria

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: At 1440×900, the find bar is 32 high, and the dialogs use the sizes and tokens of `Dialogs.dc.html` within 1 px.
- **SC-003**: Every conflicting or failed operation in `tests/operations.rs` leaves HEAD, the index and the working tree unchanged (FR-002).
- **SC-004**: While a Fetch is running, the graph still scrolls and selects rows.

## Deviations from the design

| Where | Design | Built | Why |
|---|---|---|---|
| Add Tag, Merge, Reset dialogs | Not drawn; `Dialogs.dc.html` has only alert levels | The alert frame: Add Tag and Merge at the info level (the badge of "Claude Code was updated"), Reset at the warning level; a name field and a message field for the tag, three radios for the reset | Same tokens as the designed dialogs. |
| Find | Only the button is drawn | A 32-high bar under the toolbar; it matches the loaded rows only, and the count reads "N of M+" while more history can load | The walk is paged; searching unloaded history would read every commit (research R5). |
| Fetch progress | Not drawn | The cloud icon turns into a loader icon (not animated) with the tooltip "Fetching…", and the button does nothing until the fetch ends | It is the smallest sign of progress that fits the icon button and keeps window tests free of a running animation. |
| Merge | Not drawn | Always `--no-ff`, with git's default message | Acceptance scenario 2 asks for a merge commit. |
| Keymap | `017` FR-008 lists the defaults | Adds the action "Find in Git Graph" (Cmd+F on macOS, Ctrl+F on Linux) in the graph's key context | The design draws a Find button with no key. |
| Prune | "with prune as an option" | `fetch(prune)` in `coris_git`; the button passes `false`, so git's `fetch.prune` config decides | `026-settings-git` owns the setting. |
| Commit menu while busy | Not drawn | The write entries are faded while the repository's block runs a git call | A write pressed then would otherwise do nothing without saying so. |

## Out of scope

Interactive rebase (`025-interactive-rebase`), stashes and tag lists (`024-graph-stashes-tags`), push and pull.
