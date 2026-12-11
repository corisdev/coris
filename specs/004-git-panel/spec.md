# Feature Specification: Git panel in the Changes tab

**Feature Branch**: `004-git-panel`

**Created**: 2026-12-11

**Status**: Draft

**Input**: The Changes tab of the right sidebar: one collapsible block per repository (commit message, Commit button, Merge Changes / Staged Changes / Changes groups, list or tree view, stage and unstage per file), and below it a panel with Branches / Remotes / Stashes / Tags tabs and a Refresh button, each listing by folder. Depends on `003-main-shell`.

**Design reference**: `corisdev/coris-design` @ `b04f7ee`

**Screens**: `screens/Main.dc.html` (Changes tab), `screens/SourceControl.dc.html` (right sidebar)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Two parts

This feature is delivered in two parts that can ship separately.

- **Part A, interface with sample data**: everything in User Stories 1 to 4, driven by placeholder repositories, files and refs from `crates/coris_ui/src/sample.rs`. Stage and unstage move sample files between groups; nothing touches a real repository.
- **Part B, real data**: the same views fed by `coris_git` (milestone M4 in `docs/ARCHITECTURE.md`): status, stage, unstage, commit, refs, sync. "Ask the agent to write the message" needs `coris_agent` (M6). Refreshing on file changes needs the watcher in `coris_project` (M1). Part B is User Story 5.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See changes per repository (Priority: P1)

A developer opens the Changes tab and sees one block per repository in the workspace, each with its current branch and its changed files sorted into Merge Changes, Staged Changes and Changes.

**Why this priority**: Reviewing what an agent changed, repository by repository, is the reason the tab exists.

**Independent Test**: With the sample data, open the Changes tab; the blocks, groups, counts and status letters match `Main.dc.html`.

**Acceptance Scenarios**:

1. **Given** a workspace with several repositories, **When** the Changes tab renders, **Then** each repository has a header row 26 high showing a collapse arrow, a repository icon, the folder name in `foreground-bright` weight 600, and the current branch in the code font in `muted`, with a trailing `*` when the working tree has changes.
2. **Given** a repository header, **When** the user clicks the arrow or the name, **Then** the block collapses to its header, and clicking again expands it.
3. **Given** an expanded block, **When** it renders, **Then** it shows the commit message field, the Commit button, then the groups Merge Changes (only when there are conflicts), Staged Changes and Changes, each with a count badge on the right.
4. **Given** a changed file row (22 high), **When** it renders, **Then** it shows the file name colored by status (added and untracked in `success`, modified in `warning`, conflicted shown with `!`) and its status letter right-aligned.
5. **Given** a repository with no changes, **When** its header renders, **Then** it shows "No changes" in place of the toolbar and has no expanded content.
6. **Given** the Changes tab label, **When** it renders, **Then** it carries a chip with the total number of changed files across repositories.

---

### User Story 2 - Stage and unstage files (Priority: P1)

The developer picks which files go into the next commit by staging and unstaging them one by one, or all at once.

**Why this priority**: Without staging there is no way to shape a commit.

**Independent Test**: With the sample data, press `+` on a file in Changes; it moves to Staged Changes and both counts update. Press `−` to move it back.

**Acceptance Scenarios**:

1. **Given** a file in Changes, **When** the user presses its `+` (label "Stage <file>"), **Then** the file moves to Staged Changes and both group counts update.
2. **Given** a file in Staged Changes, **When** the user presses its `−` (label "Unstage <file>"), **Then** it moves back to Changes.
3. **Given** a repository block, **When** the user presses "Stage all" in its header, **Then** every file in Changes moves to Staged Changes.
4. **Given** the selected file row, **When** it renders, **Then** it has the `selected` background and shows "Open file" and "Discard changes" buttons before the stage button.
5. **Given** a file in Merge Changes, **When** it renders, **Then** its action is `↗` (label "Resolve <file>") instead of `+`, and pressing it opens the 3-way merge view of `005-git-graph`.

---

### User Story 3 - Commit staged changes (Priority: P1)

The developer types a message and commits what is staged in one repository.

**Why this priority**: Committing completes the review loop; M4 is done when a full commit happens without leaving the app.

**Independent Test**: With the sample data, the Commit button label follows the staged count and the conflict state.

**Acceptance Scenarios**:

1. **Given** an expanded block, **When** it renders, **Then** the commit message field is 28 high on `sunken` with a `border-strong` outline, and its placeholder reads `Message (Ctrl+Enter to commit on "<branch>")`.
2. **Given** staged files and no conflicts, **When** the Commit button renders, **Then** it is 26 high on `primary` and reads "Commit N staged"; with nothing staged it reads "Commit".
3. **Given** a repository with conflicts, **When** the Commit button renders, **Then** it reads "Resolve conflicts first" and does not commit.
4. **Given** a message and staged files, **When** the user presses Commit or Ctrl+Enter in the field, **Then** the staged files are committed on the current branch, the field is cleared, and the staged group empties.
5. **Given** a commit attempt with nothing staged, **When** the user presses Commit, **Then** [NEEDS CLARIFICATION: with nothing staged, does Commit do nothing, commit all changes, or ask first? The design only shows the label "Commit".]
6. **Given** the agent-colored button at the end of the message field (label "Ask the agent to write the message"), **When** it renders, **Then** it uses the `agent` color. Its effect is part of Part B.

---

### User Story 4 - Switch between list and tree, and browse refs (Priority: P2)

The developer views changes as a flat list or grouped by directory, and looks up branches, remotes, stashes and tags of every repository in the panel below.

**Why this priority**: Useful for orientation, but staging and committing work without it.

**Independent Test**: With the sample data, toggle list and tree; then select each of the four ref tabs and collapse a repository in the ref list.

**Acceptance Scenarios**:

1. **Given** tree view, **When** the changes render, **Then** files are grouped under directory rows ("src / routes") indented 34, with files under them indented 50; files at the root are indented 34.
2. **Given** list view, **When** the changes render, **Then** each file is indented 34 and followed by its directory as a hint in `muted`.
3. **Given** the "View as list" and "View as tree" buttons, **When** one is active, **Then** its icon uses `primary` and the other `muted`.
4. **Given** the ref panel (312 high, below the changes, with a `border` divider), **When** it renders, **Then** its 32-high header has four icon tabs (Branches, Remotes, Stashes, Tags), the active tab's title in upper case, and a Refresh button on the right.
5. **Given** a ref tab, **When** the user selects it, **Then** the icon turns `foreground-bright` with a 2 px `primary` underline, and the list shows that kind of ref grouped by repository, each repository row with its item count.
6. **Given** a repository row in the ref list, **When** the user clicks it, **Then** its items collapse or expand.
7. **Given** a repository with no refs of the active kind, **When** it is expanded, **Then** it shows "No branches", "No remotes", "No stashes" or "No tags" in `subtle`.
8. **Given** a branch item, **When** it renders, **Then** the current branch has a `success` check mark, `foreground-bright` text and the `selected` background; branches created by an agent have an `agent` dot; each item shows its detail (upstream, ahead count, age) in `muted`.

---

### User Story 5 - The panel shows the real repositories (Priority: P2)

The developer works in a real workspace and the panel reflects the repositories on disk: status, staging and commits go to git, refs come from git, and the panel follows changes made by agents or other tools.

**Why this priority**: Part B. It turns the panel from a demonstration into the tool M4 calls for.

**Independent Test**: Open a workspace with two git folders, edit a file from outside Coris, stage it, commit; `git log` shows the commit and the panel shows a clean tree.

**Acceptance Scenarios**:

1. **Given** a workspace folder that is a git repository, **When** the Changes tab opens, **Then** its block lists the files `git status` reports, in the same groups.
2. **Given** a file changed on disk, **When** the change is saved, **Then** the block updates without the user pressing anything.
3. **Given** the ref panel, **When** the user presses Refresh, **Then** branches, remotes, stashes and tags are read again for every repository.
4. **Given** "Discard changes" on a file, **When** the user presses it, **Then** [NEEDS CLARIFICATION: is discarding immediate, or confirmed first? The design shows no confirmation, and the change cannot be undone.]
5. **Given** the Sync button in a repository header, **When** the user presses it, **Then** [NEEDS CLARIFICATION: what does Sync do: fetch only, pull then push, or something else? `docs/ARCHITECTURE.md` lists fetch, pull and push as separate operations.]
6. **Given** a commit, push or fetch that fails, **When** git reports the error, **Then** the panel shows the error message in the repository's block and keeps the message and staging as they were.

### Edge Cases

- A workspace folder that is not a git repository has no block; `docs/ARCHITECTURE.md` gives one section per repository.
- Long file names and branch names are cut with an ellipsis and never wrap.
- A repository with hundreds of changed files: the list scrolls; the ref panel keeps its height.
- A detached HEAD: the header shows the short commit id where the branch name would be.
- A file both staged and modified again: it appears in both groups.

## Requirements *(mandatory)*

### Functional Requirements

**Part A, interface with sample data**

- **FR-001**: The Changes tab MUST show one collapsible block per repository, in workspace folder order.
- **FR-002**: Each block MUST show the commit field, the Commit button and the groups Merge Changes (only with conflicts), Staged Changes and Changes, each with a count.
- **FR-003**: The user MUST be able to stage and unstage each file, and stage all files of a repository.
- **FR-004**: The Commit button label MUST follow User Story 3, scenarios 2 and 3.
- **FR-005**: The user MUST be able to switch the change list between list and tree view; the choice applies to all repositories.
- **FR-006**: The ref panel MUST offer Branches, Remotes, Stashes and Tags, each grouped by repository with collapsible repository rows and an empty-state line.
- **FR-007**: Colors, sizes and fonts MUST come from `crates/coris_ui/src/theme.rs`; sample content MUST come from `crates/coris_ui/src/sample.rs`, as in `003-main-shell`.
- **FR-008**: The "More", "More commit actions" (▾) and "Open file" buttons render; their menus and targets are not designed and have no effect in this feature.

**Part B, real data** (depends on `coris_git`, M4; `coris_project` watcher, M1; `coris_agent`, M6 for the message button)

- **FR-009**: Status, stage, unstage, stage all and commit MUST act on the repository through `coris_git`.
- **FR-010**: The panel MUST update within 1 second of a change on disk in a repository's working tree or index.
- **FR-011**: Branches, remotes, stashes and tags MUST be read from each repository, and again on Refresh.
- **FR-012**: Git failures MUST be shown to the user and MUST NOT lose the commit message or the staging state.
- **FR-013**: Fetch, pull and push MUST use the user's own git credential helper and SSH agent; Coris stores no credentials (constitution IV).
- **FR-014**: "Ask the agent to write the message" MUST fill the field with a message proposed by the session's agent for the staged changes, which the user can edit before committing.
- **FR-015**: Which branches were created by an agent MUST be known from Coris's own session records, not guessed from the branch name.

### Key Entities

- **Repository block**: one git repository of the workspace: folder name, current branch, dirty flag, expanded flag, commit message draft.
- **Changed file**: path, status (added, modified, deleted, untracked, conflicted), group (merge, staged, unstaged).
- **Ref**: a branch, remote, stash or tag of one repository, with a detail line; a branch may be current and may belong to an agent.

## Out of scope

Hunk staging and the diff view (`005-git-graph`), the 3-way merge view (`005-git-graph`), the contents of the More and More commit actions menus, creating or deleting branches and tags from the ref panel, checking out a branch from the ref panel, amending commits, commit signing.

## Deviations from the design

To be filled in during implementation.

| Where | Design | Built | Why |
|---|---|---|---|

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: At 1440×900 with the sample data, the Changes tab matches `Main.dc.html` in row heights (26 for repository headers, 22 for groups and files), the commit field (28) and button (26), and the ref panel (312, header 32), within 1 px.
- **SC-003**: Window tests show that staging, unstaging, list and tree view, ref tabs and collapsing work with the sample data.
- **SC-004** (Part B): A user stages two files and commits them in under 30 seconds without leaving the app.
- **SC-005** (Part B): A change made on disk appears in the panel within 1 second.

## Assumptions

- The list or tree choice is one setting for the whole tab, as the design keeps one `view` state.
- Expanded and collapsed blocks are remembered for the session only; persisting them is out of scope.
- Sample repository names, branch names and file names in the design are illustrative.
