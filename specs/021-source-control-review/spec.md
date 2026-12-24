# Feature Specification: Diff view, hunk staging and branches

**Feature Branch**: `feat/021-source-control-review` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-12

**Status**: Implemented (the visual walk of quickstart steps 2 to 6 against the design is still to do, T037)

**Input**: The rest of milestone M4 in `docs/ARCHITECTURE.md` (source control: status, diff, hunk staging, commit, branches, sync). `004-git-panel` already shows the real repositories of the workspace with status, stage, unstage, discard, commit, sync and refs. This feature adds a diff view of a changed file opened from the Changes tab, staging, unstaging and discarding one hunk at a time, and switching to or creating a branch from the repository header. Done when a full commit, reviewed hunk by hunk on a new branch, is made without leaving the app.

**Design reference**: `shoaldev/shoal-design` @ `fc62caf`

**Screens**: `screens/SourceControl.dc.html` (the diff pane under the graph: 36 high header, Unified and Split chips, hunk actions, the Unified body and the two Split columns with their 28 high headers), `screens/Main.dc.html` (Changes tab, the repository header's branch button), `screens/Dialogs.dc.html` (destructive and error levels)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

Real data only: there is no sample-data part. Every view reads the repository through `coris_git`, and every write goes through the git program, after the trust check of `004-git-panel` (FR-019).

- `coris_git`: the diff of one file (working tree against the index, index against HEAD), split into hunks; applying or reversing one hunk on the index or the working tree; the list of local and remote branches for the picker; switching to a branch and creating one.
- `coris_ui`: a diff tab in the center column; the hunk actions; the branch picker opened from the repository header in the Changes tab.

Not part of this feature:

| Left out | Where it goes |
|---|---|
| The commit graph, its column header, rows and action bar (Checkout, Cherry-pick, Revert, Branch on a commit) | `005-git-graph`, M5 |
| The 3-way merge view and Resolve on Merge Changes rows | `005-git-graph` |
| Comment to agent, Ask agent to resolve | M6 (`coris_agent`) |
| Staging single lines, word-level highlighting inside a changed line | Later |
| Comparing two arbitrary commits or branches, the diff of a commit | `005-git-graph` |
| Deleting, renaming or merging branches; tags | Later |

`005-git-graph` User Story 3 (diff pane, hunk actions, a click on a change row) moves here; `005` keeps the graph and the 3-way view and is updated to point to this spec.

## Clarifications

### Session 2026-12-12

- Q: Where do the hunk actions sit? → A: On each hunk, as in VS Code: the hunk's header line (`@@ … @@`) shows Stage hunk (Unstage hunk on the Staged side) and Discard hunk (Changes side only) while the pointer is on the hunk. The pane header keeps only the file, what is compared and the Unified and Split chips.
- Q: What happens to local changes when switching branch? → A: As in VS Code: git switches and carries the changes over when it can; when git refuses because local changes would be overwritten, a dialog names the files and offers Cancel (default), "Stash & Switch" (stash the changes, then switch), "Migrate Changes" (stash, switch, then apply the stash on the new branch) and "Force Switch" (destructive: the local changes are lost).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Read a changed file as a diff (Priority: P1)

A developer supervising an agent clicks a changed file in the Changes tab and reads what changed, line by line, either as one interleaved column or as two columns side by side.

**Why this priority**: Reviewing what an agent changed is the core supervision task of the product; staging and committing without reading the diff is blind.

**Independent Test**: In a repository with a modified, a staged, an added and a deleted file, click each row in the Changes tab; the center shows the right comparison, and Unified and Split show the same lines.

**Acceptance Scenarios**:

1. **Given** a row in the Changes group, **When** the user clicks it once, **Then** a diff tab opens in the center column (or the existing diff tab of that file is shown) comparing the index with the working tree, and the row is selected.
2. **Given** a row in Staged Changes, **When** the user clicks it, **Then** the diff compares HEAD with the index.
3. **Given** an untracked or added file, **When** its diff opens, **Then** every line is shown as added; a deleted file shows every line as removed.
4. **Given** a diff tab, **When** it renders, **Then** its 36 high header shows the file path in the code font, what is compared ("Index compared with working tree", "HEAD compared with index") and the Unified and Split chips.
5. **Given** Unified mode, **When** the diff renders, **Then** each hunk starts with a header line (`@@ -a,b +c,d @@`) on `elevated`; lines are in the code font at 13 with a line height of 21, line numbers 34 wide in `line-number`; added lines are on `added-background` with `+` in `success`; removed lines on `removed-background` with `-` in `danger`; unchanged lines around each change are shown as context.
6. **Given** Split mode, **When** the diff renders, **Then** the old side and the new side are two equal columns divided by `border`, each with a 28 high header (the old side names its source, the new side names its source and its added and removed counts), and a line present on one side only faces an empty row on `panel`.
7. **Given** the chips, **When** one is active, **Then** it has a `primary` outline and `foreground-bright` text; the other has `border-strong` and `foreground`. The chosen mode applies to every diff tab and is kept for the session.
8. **Given** a file in a language the editor highlights (`018-editor`), **When** its diff renders, **Then** the code has the editor's syntax colors on top of the line tints.
9. **Given** an open diff tab, **When** the file or the index changes on disk (an agent writes it, a hunk is staged), **Then** the diff is read again within 1 second.
10. **Given** View Changes or View Staged Changes on a group header (drawn disabled by `004-git-panel`), **When** the user presses it, **Then** one tab shows the diffs of every file of that group, one after the other, each under a header naming the file.

---

### User Story 2 - Stage, unstage or discard one hunk (Priority: P1)

The developer keeps some of an agent's changes and not others: they stage the hunks they accept, unstage one staged by mistake, and throw away a hunk they reject.

**Why this priority**: Accepting part of a change is what makes the review actionable; without it the user must stage whole files or edit by hand.

**Independent Test**: A file with two separate hunks: stage the first; the file shows in both Staged Changes and Changes, the staged diff holds the first hunk and the working diff the second.

**Acceptance Scenarios**:

1. **Given** a diff of the Changes side, **When** the user stages a hunk, **Then** only that hunk goes into the index; the diff and the Changes tab update, and the file appears in Staged Changes (and stays in Changes if other hunks remain).
2. **Given** a diff of the Staged side, **When** the user unstages a hunk, **Then** only that hunk leaves the index; the working tree keeps the change.
3. **Given** a diff of the Changes side, **When** the user discards a hunk, **Then** the destructive dialog of `Dialogs.dc.html` asks first ("Discard this change in <file>?", "This can't be undone.", Cancel as the default, "Discard hunk"); only on confirm does the working tree lose that hunk.
4. **Given** a diff of the Staged side, **When** it renders, **Then** Discard is not offered (as in `004-git-panel`, Discard is for Changes only).
5. **Given** the last hunk of a file is staged or discarded, **When** the view updates, **Then** the diff shows that there are no changes left, and the row leaves its group.
6. **Given** the folder is not trusted, **When** the user first stages, unstages or discards a hunk, **Then** the warning dialog of `004-git-panel` FR-019 asks first.
7. **Given** a hunk action fails (for example the file changed on disk since the diff was read and the hunk no longer applies), **When** git refuses, **Then** the error dialog of `004-git-panel` names the action and keeps git's output under Details, nothing changes, and the diff is read again.
8. **Given** a hunk, **When** the pointer is on it, **Then** its header line shows its actions at the right: Stage hunk on the Changes side, Unstage hunk on the Staged side, and Discard hunk on the Changes side only; at rest the header line shows only the ranges. In Split mode the actions sit on the hunk's header in the new side's column.

---

### User Story 3 - Switch to a branch or create one (Priority: P1)

Before reviewing an agent's work, or before committing their own, the developer moves the repository to another branch, or starts a new branch from where they are, from the repository header in the Changes tab.

**Why this priority**: Agents work on their own branches; checking one out and starting a branch for a commit are daily operations and the last part of M4.

**Independent Test**: In a repository with branches `main` and `topic` and a remote branch `origin/feature`, switch to `topic`, then to `origin/feature` (a local `feature` tracking it is created), then create `fix/x`; the header shows each branch in turn and `git branch` agrees.

**Acceptance Scenarios**:

1. **Given** the repository header in the Changes tab, **When** the user presses its branch button (today disabled with "Checkout branch (not yet)"), **Then** a branch picker opens with a filter field, "Create new branch…", "Create new branch from…", the local branches (current one marked) and the remote branches, each with its last commit's age.
2. **Given** the picker, **When** the user types, **Then** the list keeps only the branches whose name contains the text, matched without regard to case, and Up, Down and Enter choose; Escape closes it.
3. **Given** a local branch is chosen, **When** git switches, **Then** the header, the Changes tab, the Branches list and the status bar show the new branch, and open editor tabs show the files as they are on that branch.
4. **Given** a remote branch `origin/x` is chosen and no local `x` exists, **When** git switches, **Then** a local branch `x` tracking `origin/x` is created and checked out; if a local `x` exists, it is checked out.
5. **Given** "Create new branch…", **When** the user enters a name and confirms, **Then** a branch of that name is created at HEAD and checked out; local changes stay as they are. "Create new branch from…" asks for the name, then for the branch it starts from.
6. **Given** a name that git refuses (already exists, invalid characters), **When** the user confirms, **Then** the field says why and nothing is created.
7. **Given** local changes that do not touch the files that differ between the branches, **When** the user switches, **Then** git switches and the changes come along unchanged.
8. **Given** local changes that the switch would overwrite, **When** git refuses, **Then** a confirm dialog of `Dialogs.dc.html` says "Your local changes would be overwritten by switching to <branch>", names the files, and offers Cancel (default; nothing changes), "Stash & Switch" (the changes are stashed with a message naming the branch they came from, then the switch runs), "Migrate Changes" (stash, switch, then apply the stash on the new branch; if applying conflicts, the files go to Merge Changes and the stash is kept) and "Force Switch" (the destructive level: a second confirmation, then the switch discards the local changes to those files).
9. **Given** the folder is not trusted, **When** the user first switches or creates a branch, **Then** the warning dialog of `004-git-panel` FR-019 asks first (a checkout runs the repository's hooks).
10. **Given** a detached HEAD, **When** the header renders, **Then** the branch button shows the short commit id and the picker works the same.

---

### Edge Cases

- A binary file: the diff says the file is binary instead of showing lines; hunk actions are not offered, whole-file stage and unstage in the Changes tab still work.
- A very large diff (thousands of lines): the view stays responsive and draws only the lines on screen.
- A file that is both staged and modified again: its Changes row opens the index-to-working-tree diff and its Staged row the HEAD-to-index diff, in separate tabs.
- A renamed file: the header shows "old → new"; its content diff is shown when the content changed too.
- A conflicted file (Merge Changes): a click opens nothing new here; the 3-way view belongs to `005-git-graph`.
- Changing line endings or only whitespace: the lines are shown as changed, as git reports them.
- A file deleted on disk while its diff tab is open: the diff shows every line as removed.
- A branch switch that git refuses (local changes that would be overwritten, a branch checked out in another worktree): the error dialog says why and the repository is unchanged.
- An empty repository (no commit yet): the picker offers only "Create new branch…"; staged diffs compare with an empty tree.
- Closing the diff tab never changes the repository.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: A single click on a row of Changes or Staged Changes MUST open (or show) a diff tab for that file and side, as User Story 1 describes; a second click on the same row MUST NOT open a second tab.
- **FR-002**: The diff MUST compare the index with the working tree for Changes and HEAD with the index for Staged Changes; untracked and added files MUST show all lines added, deleted files all lines removed.
- **FR-003**: The diff tab MUST offer Unified and Split modes with the sizes and colors of User Story 1; the mode applies to every diff tab for the session.
- **FR-004**: Diff lines MUST carry the editor's syntax colors for the languages the editor highlights.
- **FR-005**: An open diff MUST follow changes to its file and to the index within 1 second.
- **FR-006**: View Changes and View Staged Changes MUST open one tab over all the files of their group.
- **FR-007**: The user MUST be able to stage a hunk of the Changes side and unstage a hunk of the Staged side, affecting only that hunk, from actions on the hunk itself.
- **FR-008**: The user MUST be able to discard a hunk of the Changes side, only after the destructive dialog's confirm.
- **FR-009**: The repository header's branch button MUST open a branch picker with filtering, local and remote branches, "Create new branch…" and "Create new branch from…".
- **FR-010**: Choosing a branch MUST check it out; choosing a remote branch without a local counterpart MUST create a local tracking branch.
- **FR-011**: Creating a branch MUST create it at HEAD (or at the chosen start) and check it out, keeping local changes.
- **FR-012**: Every write of this feature (hunk stage, unstage, discard, switch, create) MUST pass the trust check of `004-git-panel` FR-019, run the git program with the user's own configuration, and report a failure with the error dialog of `004-git-panel` without changing the repository.
- **FR-013**: After every write, the Changes tab, the ref list, the open diff tabs and the status bar MUST show the new state.
- **FR-014**: Colors, sizes and fonts MUST come from the theme (`crates/coris_ui/src/theme.rs`).
- **FR-015**: Reading diffs and branch lists MUST NOT run anything from the repository (constitution III).
- **FR-016**: When a switch is refused because local changes would be overwritten, the user MUST be offered Cancel, Stash & Switch, Migrate Changes and Force Switch (User Story 3, scenario 8); Force Switch MUST ask a second time, at the destructive level.
- **FR-017** (`078`): A click in the code of a diff MUST set the place the lookup commands act on and underline the name there; a drag still selects text. A right-click MUST open a menu with Peek Definition, Peek References and Show Call Hierarchy, each off with its reason where the diff does not show the file as it is now or no server can answer.

### Key Entities

- **File diff**: one file of one repository, the side compared (working tree or index), its old and new paths, whether it is binary, and its hunks.
- **Hunk**: old and new line ranges and its lines, each marked context, added or removed, with its old and new line numbers.
- **Branch choice**: a local or remote branch with its name, whether it is current, its upstream and the age of its last commit.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: A user creates a branch, reviews a file with two hunks, stages one, discards the other and commits, without leaving the app, in under 1 minute.
- **SC-003**: The diff of a file with 5,000 changed lines appears in under 1 second and scrolls without visible stutter.
- **SC-004**: At 1440×900, the diff header (36), Split pane headers (28), line height (21) and line number column (34) match `SourceControl.dc.html` within 1 px.
- **SC-005**: After staging or discarding a hunk, the diff and the Changes tab show the result within 1 second.
- **SC-006**: Tests against temporary repositories show that staging, unstaging and discarding one hunk leaves the other hunks of the file untouched, and that switching and creating branches leave `git status` as git itself would.

## Assumptions

- The diff tab is a center tab like the editor's file tabs (`018-editor`), with its own label ("models.rs (Working Tree)", "models.rs (Index)", as in VS Code) and the same close behavior and tab context menu (`018` User Story 7, `057` FR-003); it holds no unsaved state, so closing it never asks.
- Diffs show 3 lines of context around each change, git's default.
- The branch picker is a popup with a filter field, drawn like the command palette of `008-command-palette` and anchored under the title bar; there is no design for it yet, and it goes into the Deviations table.
- "Create new branch…" asks for the name in the same popup's field; the new branch's name is not changed or prefixed by Coris.
- Remote branches come from the last fetch; this feature does not fetch (Sync's pull does, `004-git-panel`).
- Branches are switched with the git program (`git switch`), so hooks and the user's git configuration apply, as for the writes of `004-git-panel`.
- Hunk staging uses git's own patch machinery, so line endings, file modes and filters behave as with `git add -p`.
- The Changes tab's single click (today: select the row) now opens the diff, as `004-git-panel`'s Clarifications foresaw.

## Deviations

| Design | This spec | Why |
|---|---|---|
| The diff pane sits under the commit graph in the Git Graph tab | A diff tab of its own in the center column | The graph is M5 (`005-git-graph`); the diff is needed now, and VS Code opens a change in its own tab. When the graph lands, its pane shows the same view. |
| Header says "HEAD compared with working tree" | "Index compared with working tree" for Changes, "HEAD compared with index" for Staged Changes | The Changes group shows the working tree against the index; HEAD against the working tree would mix staged and unstaged changes. |
| Split's old header shows "HEAD a1f3c9e" | The old side says "HEAD" (Staged Changes) or "Index" (Changes), without the short id | The old side of a Changes diff is the index. `coris_git` has no call for HEAD's id yet; the label is the same otherwise. |
| Stage hunk and Discard hunk chips in the pane header | Actions on each hunk's header line, shown on hover | Clarification 2026-12-12: no "current hunk" to guess, as in VS Code. |
| Comment to agent chip | Not shown | M6. |
| No branch picker drawn | A popup like the command palette | The design has no picker yet. |
| Not in the design | Branch age as "3 days ago"; the picker's list scrolls after `PICKER_LIST_HEIGHT` (320) | The design has no picker yet. |
| Not in the design | Split is the default mode; a tab narrower than `DIFF_SPLIT_MIN_WIDTH` (900) shows Unified whatever the choice, its chip marking what shows | User request 2026-12-14; VS Code's `renderSideBySideInlineBreakpoint` is 900. |
| Lines one row high, cut at the edge | Long lines wrap when `editor.word_wrap` is on, number and sign on the first row | User request 2026-12-14: the diff follows the editor's setting. |
| Not in the design | The code of a line can be selected (drag, double click) and copied with Cmd/Ctrl C; a selection reaches only the lines in view | User request 2026-12-14. |
| Only the hunks, 3 lines of context each | The unchanged lines before, between and after the hunks fold into a row "N hidden lines" (↕), on both columns in Split; a click shows them with "Hide N lines" to fold them again, and they stay open when the diff is read again | User request 2026-12-14, as in VS Code. |
| Not in the design | Read only: the code shows the I-beam and can be selected, not edited | Editing the working tree side as in VS Code is deferred (2026-12-14) to a spec of its own: a two-editor diff for Changes files, reusing the merge editor's padding and overlay. |
