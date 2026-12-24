# Feature Specification: Git panel in the Changes tab

**Feature Branch**: `feat/004-git-panel`

**Created**: 2026-12-11

**Status**: Implemented (the visual walk is still to do, T057)

**Input**: The Changes tab of the right sidebar: one collapsible block per repository (commit message, Commit button, Merge Changes / Staged Changes / Changes groups, list or tree view, stage and unstage per file), and below it a panel with Branches / Remotes / Stashes / Tags tabs and a Refresh button, each listing by folder. Depends on `003-main-shell`.

**Design reference**: `shoaldev/shoal-design` @ `fc62caf`

**Screens**: `screens/Main.dc.html` (Changes tab), `screens/SourceControl.dc.html` (right sidebar), `screens/Dialogs.dc.html` (discard confirmation and error dialogs)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Two parts

This feature is delivered in two parts that can ship separately.

- **Part A, interface with sample data**: everything in User Stories 1 to 4, driven by placeholder repositories, files and refs from `crates/coris_ui/src/sample.rs`. Stage and unstage move sample files between groups, Discard (after its destructive dialog) removes a sample change, and a sample repository set to fail opens the error dialog; nothing touches a real repository.
- **Part B, real data**: the same views fed by `coris_git` (milestone M4 in `docs/ARCHITECTURE.md`): status, stage, unstage, commit, refs, sync. "Ask the agent to write the message" needs `coris_agent` (M6). Refreshing on file changes needs the watcher in `coris_project` (M1). Asking before the first write in an untrusted folder needs the trusted folders of `015-settings-permissions` (saved through `coris_settings`, M1). Part B is User Story 5.

## Clarifications

### Session 2026-12-11

- Q: With nothing staged, what does Commit do? → A: Nothing: the button is disabled until at least one file is staged, and Ctrl+Enter does nothing.
- Q: Is "Discard changes" immediate or confirmed? → A: Confirmed: a dialog names the file and says the change cannot be undone; discarding happens only on confirm. Since design `c6021cd` the dialog is the destructive level of `Dialogs.dc.html`.
- Q: What does Sync do? → A: Pull, then push the current branch to its upstream.

### Session 2026-12-12

- Q: When a file in Staged Changes or Merge Changes is selected, does "Discard changes" show, and what does it discard? → A: It does not show: Discard is offered only on rows in Changes (modified or untracked); a selected row in Staged Changes or Merge Changes shows only Open file.
- Q: What does Sync do when the current branch has no upstream, or HEAD is detached? → A: Sync is disabled, with a tooltip giving the reason ("No upstream branch" or "Not on a branch"); when there is nothing to pull or push, Sync runs and ends without a message.
- Q: The first time the user stages, commits, discards or syncs in a newly opened repository, does Coris ask before git runs code the repository supplies (hooks, `core.fsmonitor`, filters in `.git/config`)? → A: Yes, when the folder is not trusted: a warning dialog asks first, and "Trust and continue" saves the folder as trusted in the trusted folders of `015-settings-permissions`, kept in the user's data (never in a file inside the folder), so it is asked once per folder.
- Q: Do Discard (with its destructive dialog) and the error dialog belong to Part A, on sample data, or to Part B? → A: Part A: both run on the sample repository, which can be made to fail so the error dialog can be tested; User Story 5 keeps their behavior on real repositories.
- Q: Which actions does a change row show? (asked by the user after design `fc62caf`) → A: At rest only the status letter. While the pointer is on the row, all of its actions show: Open file, Discard changes (rows in Changes only) and the row's `+`, `−` or `↗`.
- Q: What does a single click on a change row do? → A: It opens the compare (diff) view of that file, from `005-git-graph`. Until that view exists the click only selects the row; wire it up when `005` builds the diff pane.
- Q: Is the single click on a change row still select-only? → A: No: `021-source-control-review` wires it. A click on a row in Changes or Staged Changes opens the diff tab of that file (Merge Changes rows only select); View Changes and View Staged Changes open the group's diff; the header's branch button opens the branch picker.
- Q: Should the spec mention fetch, when there is no Fetch button or operation? → A: No: fetch is removed; Sync's pull already brings remote changes in, and a Fetch action waits for the More menu's design.

### Session 2026-12-13

- Q: Should Sync always merge, even when the user's git configuration asks pull to rebase? (asked by the user after Sync left an empty merge commit on `main` where `pull.rebase = true` and `merge.ff = false`) → A: No: Sync pulls the way `git pull` does in a terminal and VS Code's Sync with `git.rebaseWhenSync`: it rebases when `branch.<name>.rebase` or `pull.rebase` asks for it, and merges otherwise, as before. If a rebase stops on conflicts, the push does not run, the conflicted files appear under Merge Changes and the rebase stays in progress, to be continued or aborted as in `025-interactive-rebase`. Not built yet (tasks T059, T060).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See changes per repository (Priority: P1)

A developer opens the Changes tab and sees one block per repository in the workspace, each with its current branch and its changed files sorted into Merge Changes, Staged Changes and Changes.

**Why this priority**: Reviewing what an agent changed, repository by repository, is the reason the tab exists.

**Independent Test**: With the sample data, open the Changes tab; the blocks, groups, counts and status letters match `Main.dc.html`.

**Acceptance Scenarios**:

1. **Given** a workspace with several repositories, **When** the Source Control view renders, **Then** it has a 35-high title row "Source Control" with View as List, View as Tree, Refresh and "Views and More Actions" (…), then a collapsible "Changes" section header (22 high), then one block per repository.
1. **Given** a repository, **When** its header renders, **Then** the row is 24 high and shows a chevron, a repository icon and the folder name in `foreground-bright` weight 600 on the left; on the right the current branch (branch icon, code font 11.5, `muted`, with a trailing `*` when the repository has changes, staged or not), Synchronize (sync icon, followed by the counts to pull and push, "0↓ 1↑"), Commit (✓), View Git Graph and More Actions (…).
2. **Given** a repository header, **When** the user clicks the chevron or the name, **Then** the block collapses to its header, with a count badge of its changed files after the name, and clicking again expands it.
3. **Given** an expanded block, **When** it renders, **Then** it shows the commit message field, the Commit button, then the groups Merge Changes (only when there are conflicts), Staged Changes and Changes, each with a count badge on the right.
4. **Given** a changed file row (22 high), **When** it renders, **Then** it shows the file name colored by status (added, untracked and renamed in `success`, modified in `warning`, deleted in `danger`, conflicted shown with `!`; the design draws only added, untracked, modified and conflicted) and its status letter right-aligned.
5. **Given** a repository with no changes, **When** its header renders, **Then** it shows the branch and the header actions like any other repository, starts closed, and can still be opened: open, it shows the commit field and button and no groups, as in VS Code.
6. **Given** the Source Control button of the right sidebar's icon bar, **When** it renders, **Then** it carries a badge with the total number of changed files across repositories.
7. **Given** the "Changes" section header, **When** the user clicks it, **Then** the repository blocks hide, and clicking again shows them.

---

### User Story 2 - Stage and unstage files (Priority: P1)

The developer picks which files go into the next commit by staging and unstaging them one by one, or all at once.

**Why this priority**: Without staging there is no way to shape a commit.

**Independent Test**: With the sample data, press `+` on a file in Changes; it moves to Staged Changes and both counts update. Press `−` to move it back.

**Acceptance Scenarios**:

1. **Given** a file in Changes, **When** the user presses its `+` (label "Stage <file>"), **Then** the file moves to Staged Changes and both group counts update.
2. **Given** a file in Staged Changes, **When** the user presses its `−` (label "Unstage <file>"), **Then** it moves back to Changes.
3. **Given** a group header, **When** it renders, **Then** it shows its chevron, title and count badge; **When** the pointer is on it, **Then** its actions show, as in VS Code (Code Review is left out): on Changes, Stash All Changes, View Changes, Discard All Changes and Stage All Changes (`+`); on Staged Changes, Stash Staged, View Staged Changes and Unstage All Changes (`−`); Merge Changes has none.
8. **Given** the Changes group, **When** the user presses Stage All Changes, **Then** every file in Changes moves to Staged Changes; Unstage All Changes on Staged Changes moves every staged file back.
9. **Given** the Changes group, **When** the user presses Discard All Changes, **Then** the destructive dialog opens titled "Discard changes in N files?" with the file names and "Discard N files"; on confirm every change of the group is discarded (new files are deleted), on Cancel nothing changes.
10. **Given** a repository without conflicts, **When** the user presses Stash All Changes, **Then** all its changes, untracked files included, go into a new stash (`stash@{0}` in the Stashes tab); Stash Staged stashes only the staged changes and keeps the rest. With a conflict git refuses and the error dialog opens.
11. **Given** View Changes or View Staged Changes, **When** it renders, **Then** it is faded with "not available yet": it opens the multi-file diff of `005-git-graph`, to be wired there.
12. **Given** a directory row in tree view, **When** it renders, **Then** it shows the open folder icon of its last segment and a dot in the letters' column, as VS Code marks a folder holding changes.
4. **Given** a file row, **When** it renders, **Then** it shows only its status letter after the name; **When** the pointer is on it, **Then** "Open file", "Discard changes" (rows in Changes only) and its `+`, `−` or `↗` show before the letter. A row in Staged Changes or Merge Changes has no Discard.
7. **Given** a file row, **When** the user clicks it once, **Then** it is selected (`selected` background) and the compare view of `005-git-graph` opens for that file. Until `005` builds the diff pane the click only selects (see Clarifications).
5. **Given** a file in Merge Changes, **When** it renders, **Then** its action is `↗` (label "Resolve <file>") instead of `+`, and pressing it opens the 3-way merge view of `005-git-graph`.
6. **Given** a selected row in Changes, **When** the user presses "Discard changes", **Then** the destructive dialog described in User Story 5, scenario 4 opens; Cancel leaves the file, "Discard 1 file" removes it from Changes.

---

### User Story 3 - Commit staged changes (Priority: P1)

The developer types a message and commits what is staged in one repository.

**Why this priority**: Committing completes the review loop; M4 is done when a full commit happens without leaving the app.

**Independent Test**: With the sample data, the Commit button label follows the staged count and the conflict state.

**Acceptance Scenarios**:

1. **Given** an expanded block, **When** it renders, **Then** the commit message field is 28 high at one line (it grows to 8 lines as the message does; Enter breaks the line, Ctrl+Enter commits, `057` FR-002) on `sunken` with a `border-strong` outline, and its placeholder reads `Message (Ctrl+Enter to commit on "<branch>")`.
2. **Given** staged files and no conflicts, **When** the Commit button renders, **Then** it is 26 high on `primary` and reads "Commit N staged"; with nothing staged it reads "Commit" and is disabled.
3. **Given** a repository with conflicts, **When** the Commit button renders, **Then** it reads "Resolve conflicts first" and does not commit.
4. **Given** a message and staged files, **When** the user presses Commit, the Commit (✓) action of the repository header, or Ctrl+Enter in the field, **Then** the staged files are committed on the current branch, the field is cleared, and the staged group empties.
5. **Given** nothing staged, **When** the user presses Commit or Ctrl+Enter, **Then** nothing happens: the button is disabled.
6. **Given** the agent-colored button at the end of the message field (label "Ask the agent to write the message"), **When** it renders, **Then** it uses the `agent` color. Its effect is part of Part B (FR-014). *(Superseded by `031-agent-drafts` User Story 1: the sparkle drafts the message in a hidden read-only session of the agent for drafts.)*
7. **Given** staged files and an empty message (or only spaces), **When** the user presses Commit or Ctrl+Enter, **Then** nothing is committed and the message field gets focus.

---

### User Story 4 - Switch between list and tree, and browse refs (Priority: P2)

The developer views changes as a flat list or grouped by directory, and looks up branches, remotes, stashes and tags of every repository in the panel below.

**Why this priority**: Useful for orientation, but staging and committing work without it.

**Independent Test**: With the sample data, toggle list and tree; then select each of the four ref tabs and collapse a repository in the ref list.

**Acceptance Scenarios**:

1. **Given** tree view, **When** the changes render, **Then** files are grouped under directory rows ("src / routes") indented 34, with files under them indented 50; files at the root are indented 34.
2. **Given** list view, **When** the changes render, **Then** each file is indented 34 and followed by its directory as a hint in `muted`.
3. **Given** the "View as List" and "View as Tree" buttons of the title row, **When** one is active, **Then** its icon uses `primary` and the other `muted`.
4. **Given** the Repositories section (296 high, below the changes, with a `border` divider), **When** it renders, **Then** it starts with a collapsible "Repositories" section header (22 high), then a 30-high row with four 30×30 icon tabs (Branches, Remotes, Stashes, Tags), the active tab's title in upper case, and a Refresh button on the right; clicking the section header folds the section to its header.
5. **Given** a ref tab, **When** the user selects it, **Then** the icon turns `foreground-bright` with a 2 px `primary` underline, and the list shows that kind of ref grouped by repository, each repository row with its item count.
6. **Given** a repository row in the ref list, **When** the user clicks it, **Then** its items collapse or expand.
7. **Given** a repository with no refs of the active kind, **When** it is expanded, **Then** it shows "No branches", "No remotes", "No stashes" or "No tags" in `subtle`.
8. **Given** a branch item, **When** it renders, **Then** the current branch has a `success` check mark, `foreground-bright` text and the `selected` background; each item shows its detail (upstream, ahead count, age) in `muted`.

---

### User Story 5 - The panel shows the real repositories (Priority: P2)

The developer works in a real workspace and the panel reflects the repositories on disk: status, staging and commits go to git, refs come from git, and the panel follows changes made by agents or other tools.

**Why this priority**: Part B. It turns the panel from a demonstration into the tool M4 calls for.

**Independent Test**: Open a workspace with two git folders, edit a file from outside Coris, stage it, commit; `git log` shows the commit and the panel shows a clean tree.

**Acceptance Scenarios**:

1. **Given** a workspace folder that is a git repository, **When** the Changes tab opens, **Then** its block lists the files `git status` reports, in the same groups.
2. **Given** a file changed on disk, **When** the change is saved, **Then** the block updates without the user pressing anything.
3. **Given** the ref panel, **When** the user presses Refresh, **Then** the refs of the active tab are read again for every repository; the other kinds are read again when their tab is selected.
4. **Given** "Discard changes" on a file, **When** the user presses it, **Then** the destructive dialog of `Dialogs.dc.html` opens: title "Discard changes in 1 file?" (Discard acts on one file), the file name in the code font and "… go back to the last commit. This can't be undone.", Cancel as the default (focused, Enter and Escape cancel) and a `danger` button that names what is lost ("Discard 1 file"); on confirm the file's unstaged changes are discarded (an untracked file is deleted), on cancel nothing changes
5. **Given** the Sync button in a repository header, **When** the user presses it, **Then** the current branch is pulled from its upstream (rebased when the user's git configuration sets `branch.<name>.rebase` or `pull.rebase`, merged otherwise) and then pushed to it; if the pull stops on conflicts, the push does not run and the conflicted files appear under Merge Changes (a stopped rebase stays in progress); when there is nothing to pull or push, Sync ends without a message
6. **Given** a commit, pull or push that fails, **When** git reports the error, **Then** the error dialog of `Dialogs.dc.html` opens: what failed and what to do next as the title and text, git's output in a collapsible "Details" block with Copy (the dialog widens from 440 to 520 when it is open), Close, and a next step when there is one (for a rejected push, "Pull and retry"); the commit message and staging stay as they were.
7. **Given** a folder that is not trusted (`015-settings-permissions`, Trusted folders), **When** the user presses Stage, Unstage, Stage all, Discard, Commit or Sync for the first time, **Then** the warning dialog of `Dialogs.dc.html` opens before git runs, saying that the repository can run its own hooks and commands; Cancel is the default and nothing runs; "Trust and continue" marks the folder Trusted and the action goes on; later writes in that folder do not ask.

### Edge Cases

- A workspace folder that is not a git repository has no block; `docs/ARCHITECTURE.md` gives one section per repository.
- Long file names and branch names are cut with an ellipsis and never wrap.
- A repository with hundreds of changed files: the list scrolls; the ref panel keeps its height.
- A detached HEAD: the header shows the short commit id where the branch name would be, and Sync is disabled with the tooltip "Not on a branch".
- A branch with no upstream: Sync is disabled with the tooltip "No upstream branch".
- A file both staged and modified again: it appears in both groups.
- A git hook that rejects a commit (or another write): the error dialog shows the hook's output under Details, and the message and staging are kept.
- A folder marked Restricted again in Settings: the next write asks again.
- Reading status and refs never asks and never runs code from the repository, trusted or not.
- A slow hook: the block shows it is working and its actions wait; the rest of the window keeps responding.

## Requirements *(mandatory)*

### Functional Requirements

**Part A, interface with sample data**

- **FR-001**: The Changes tab MUST show one collapsible block per repository, in workspace folder order.
- **FR-002**: Each block MUST show the commit field, the Commit button and the groups Merge Changes (only with conflicts), Staged Changes and Changes, each with a count.
- **FR-003**: The user MUST be able to stage and unstage each file, and stage all files of a repository.
- **FR-004**: The Commit button label MUST follow User Story 3, scenarios 2 and 3, and the button MUST be disabled when nothing is staged or a conflict remains.
- **FR-005**: The user MUST be able to switch the change list between list and tree view; the choice applies to all repositories.
- **FR-006**: The ref panel MUST offer Branches, Remotes, Stashes and Tags, each grouped by repository with collapsible repository rows and an empty-state line.
- **FR-007**: Colors, sizes and fonts MUST come from `crates/coris_ui/src/theme.rs`; sample content MUST come from `crates/coris_ui/src/sample.rs`, as in `003-main-shell`.
- **FR-008**: "Views and More Actions" (…) of the title row, "More commit actions" (▾), the branch in the header ("Checkout branch") and "View Git Graph" render; their menus and targets are not designed or not built yet and have no effect in this feature. "Views and More Actions" and "View Git Graph" are drawn faded with "not available yet" in their tooltips.
- **FR-022**: "More Actions" (…) of a repository header MUST open a menu at the pointer for that repository (user feedback 2026-12-17; not designed, styled as the Explorer's menu): Pull, Push, Fetch | Checkout to… | Stage All Changes, Unstage All Changes, Discard All Changes… | Stash…. Pull is `Repository::pull` (the pull of Sync, without its push) and needs an upstream; Push pushes the current branch and publishes one with no upstream; Checkout to… and Stash… open the branch picker and the stash prompt; the others act as the group headers' buttons. An entry that cannot act on the repository's status, and every entry while a call runs, is dimmed. A click outside closes the menu.
- **FR-020**: Refresh in the title row MUST read the status and the refs of every repository again.
- **FR-021**: The Changes and Staged Changes group headers MUST offer, while hovered, Stash All Changes / Stash Staged, Discard All Changes (confirmed with the destructive dialog), Stage All Changes / Unstage All Changes through `coris_git` (`unstage_all`, `discard_all`, `stash`), and View Changes / View Staged Changes drawn faded until `005-git-graph`.
- **FR-016**: "Discard changes" MUST be offered only on rows in Changes and MUST ask for confirmation with the destructive dialog of `Dialogs.dc.html` (`013-dialogs`) before changing the file.
- **FR-018**: Failed repository operations, sample or real, MUST be reported with the error dialog of `Dialogs.dc.html` (`013-dialogs`), with git's output under Details.

**Part B, real data** (depends on `coris_git`, M4; `coris_project` watcher, M1; `coris_agent`, M6 for the message button; the trusted folders of `015-settings-permissions` for FR-019)

- **FR-009**: Status, stage, unstage, stage all and commit MUST act on the repository through `coris_git`.
- **FR-010**: The panel MUST update within 1 second of a change on disk in a repository's working tree or index.
- **FR-011**: Branches, remotes, stashes and tags MUST be read from each repository, and again on Refresh.
- **FR-012**: Git failures MUST be shown to the user and MUST NOT lose the commit message or the staging state.
- **FR-013**: Pull and push MUST use the user's own git credential helper and SSH agent; Coris stores no credentials (constitution IV).
- **FR-014**: "Ask the agent to write the message" MUST fill the field with a message proposed by the session's agent for the staged changes, which the user can edit before committing. The session is the selected one, and only when it works in that repository's folder; otherwise a notice asks the user to select one and nothing is sent. The request is an ordinary chat turn the user sees, carrying the staged diff cut at about 16,000 bytes. The button is disabled while nothing is staged. *(Superseded by `031-agent-drafts` User Story 1, design `8ccec54` `AgentFlow.dc.html` card 5: the draft runs as a hidden read-only session of the agent chosen in Settings › Agents › "Agent for drafts", not as a turn in the selected session.)*
- **FR-015**: Removed (2026-12-13). The agent dot on branches lived in the Repositories section, which `024-graph-stashes-tags` removed from the panel.
- **FR-017**: Sync MUST pull and then push the current branch, and MUST NOT push when the pull fails or leaves conflicts. The pull MUST rebase when the user's git configuration sets `branch.<name>.rebase` or `pull.rebase` to rebase, and merge otherwise. Sync MUST be disabled, with a tooltip giving the reason, when HEAD is detached or the current branch has no upstream. While Sync runs, its icon MUST spin and its label and tooltip MUST read "Synchronizing Changes…"; a second click does nothing until it ends (not drawn in the design; added after user feedback).
- **FR-008a**: "Open file" on a change row MUST open the file in the editor (added after user feedback; a click on the row itself still opens its diff, `021` FR-001).
- **FR-019**: In a folder that is not trusted, the first Stage, Unstage, Stage all, Discard, Commit or Sync MUST open the warning dialog before git runs; only "Trust and continue" lets it run, and it MUST save the folder as trusted in the user's data, never in a file inside the folder (constitution III).

### Key Entities

- **Repository block**: one git repository of the workspace: folder name, current branch and whether it has an upstream, dirty flag, expanded flag, commit message draft.
- **Changed file**: path, status (added, modified, deleted, renamed, untracked, conflicted), group (merge, staged, unstaged).
- **Ref**: a branch, remote, stash or tag of one repository, with a detail line; a branch may be current and may belong to an agent.

## Out of scope

Hunk staging and the diff view (`005-git-graph`), the 3-way merge view (`005-git-graph`), the contents of the More and More commit actions menus, creating or deleting branches and tags from the ref panel, checking out a branch from the ref panel, amending commits, commit signing.

## Deviations from the design

Filled in during implementation from the code and the window tests; the visual walk at 1440×900
(T057) is still to do and may add rows.

| Where | Design | Built | Why |
|---|---|---|---|
| `web` header, Sync | enabled | disabled, tooltip "No upstream branch" | the sample's `agent/cart-test` has no upstream (as its ref line "12 min ago" says); FR-017 disables Sync then |
| Tree view, order | `Cargo.lock` after the `src / …` directories | root files first, then directories | data-model.md `Row` rule; one order for every group |
| Renamed file color | not drawn | `SUCCESS` | contracts/ui-git-panel.md, Colors |
| Commit button, disabled | not drawn | same colors at `DISABLED_OPACITY` 0.5 | the design draws only the enabled button |
| Icons | Lucide-style SVG paths | VS Code's codicons (`assets/icons/codicons`, CC BY 4.0): `repo`, `git-branch`, `sync`, `check`, `type-hierarchy-sub` for the graph, `go-to-file`, `discard`, `add`, `remove`, `archive` for stashes, … | the user asked for the VS Code icons; see `assets/icons/README.md` |
| Change rows | name only | a file icon of the Material Icon Theme before the name | the user asked for Material file icons in the sidebar, as in the Explorer |
| Stage all | not drawn (was in the repository header before `fc62caf`) | `+` "Stage All Changes" on the Changes group header, as in VS Code | the header lost the action in `fc62caf`; staging everything is FR-003 |
| Header branch, protected | a lock before `main` in `infra` | the branch icon | `coris_git` has no notion of a protected branch |
| Synchronize counts | always "0↓ 1↑" | shown while the Branches tab is listed, from the current branch's ahead and behind; the icon alone otherwise | the counts come from the branch list (`RefEntry.detail`), which is read per tab |
| Change list | — | plain rows in a scrolling column, not `uniform_list` (research R4) | rows have mixed heights per block (header 26, commit area, rows 22); a workspace's change count stays in the hundreds |
| Dialogs | static boxes | the library's dialog: overlay, entrance motion, its focus ring; Details closed until opened (width 440, 520 open) | `Dialogs.dc.html` says Details is collapsible and the width grows when open |
| Discard dialog | "Discard changes in 3 files?" | one file at a time ("Discard changes in 1 file?") | Discard is per row (FR-016) |
| Tree view, directory rows | a folder icon, its name and a dot | also Discard Changes and Stage Changes (Changes), Unstage Changes (Staged Changes) while the pointer is on the row, for every file below it; Discard asks first, naming those files | user request 2026-12-14, as in VS Code |
| Trust dialog (FR-019) | the warning level shows a "Trust this folder" check box and a neutral confirm | no check box: "Trust and continue" always trusts the folder; Cancel is the default | the clarification of 2026-12-12 asks once per folder, so the choice is the button itself |
| Refresh on disk changes (FR-010) | — | the status is read again when a watched directory of the repository changes (the folder's root, its expanded directories, `.git`) and when the window comes to the front; a change in a directory that is not expanded in Files shows on the next focus or Refresh | the watcher is non-recursive (`coris_project::Watcher`, research of `001-app-shell`) |
| Branch agent dot | `agent` dot on branches an agent created | none | FR-015 was removed with the Repositories section (`024`) |
| Repositories shown | — | one block per repository among the workspace's folders; two folders in one repository give one block, named after the first | FR-001; a folder that is not a repository has no block |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: At 1440×900 with the sample data, the Source Control view matches `Main.dc.html` in row heights (35 for the title row, 22 for section headers, 24 for repository headers, 22 for groups and files), the commit field (28) and button (26), and the Repositories section (296, tab row 30), within 1 px.
- **SC-003**: Window tests show that staging, unstaging, list and tree view, ref tabs and collapsing work with the sample data.
- **SC-004** (Part B): A user stages two files and commits them in under 30 seconds without leaving the app.
- **SC-005** (Part B): A change made on disk appears in the panel within 1 second.

## Assumptions

- The list or tree choice is one setting for the whole tab, as the design keeps one `view` state.
- Expanded and collapsed blocks are remembered for the session only; persisting them is out of scope.
- Sample repository names, branch names and file names in the design are illustrative.
