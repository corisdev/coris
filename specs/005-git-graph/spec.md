# Feature Specification: Git Graph, diff and 3-way merge

**Feature Branch**: `feat/005-git-graph`

**Created**: 2026-12-11

**Status**: Implemented (scope narrowed 2026-12-12: graph and action bar; see Clarifications). The visual walk against the design (T033) is still to do.

**Input**: The Git Graph tab of the center column: commit graph, action bar for the selected commit, file diff in Unified and Split modes, and 3-way conflict resolution. Depends on `003-main-shell` and `004-git-panel` (the right sidebar of this screen is the git panel).

**Design reference**: `shoaldev/shoal-design` @ `dae88b2` (synced 2026-12-13: its screens changed since `26e4c8c` only in the shared chrome — sessions sidebar `ec65498`/`4ec2942`/`f8046e5`, command center `de6c5d2`, Tasks and Timeline icons `51bedab`, menu labels `b0b3d17` — owned by `027`, `003`, `008`, `033`, `034`, `035`) Synced to `dae88b2` on 2026-12-14: `2a56330`, `10401d7` and `dae88b2` change only the shared chrome (no logo or menu labels in the title bar, the running and needs-you counts in the Sessions header, the language server item in the status bar), owned by `003`, `035`, `027` and `019`.

**Screens**: `screens/SourceControl.dc.html`; `screens/Dialogs.dc.html` (confirm and error dialogs); `screens/SettingsKeymap.dc.html` ("Open Git Graph")

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Two parts

- **Part A, interface with sample data**: User Stories 1 to 4 with placeholder commits, lanes, hunks and one conflicted file from `crates/coris_ui/src/sample.rs`. Switching modes, resolving the sample conflict and marking it resolved work on sample state only.
- **Part B, real data**: User Story 5. The graph needs commit walking and lane assignment in `coris_git` (M5 in `docs/ARCHITECTURE.md`); diffs, hunk staging, conflict state and the commit actions need `coris_git` (M4); "Comment to agent" and "Ask agent to resolve" need `coris_agent` (M6); syntax colors in diffs come with the editor (M2).

## Clarifications

### Session 2026-12-12

- Q: What does milestone M5 build from this spec? → A: User Stories 1 and 2 and the graph part of User Story 5: lane layout as a pure function in `coris_git`, the Git Graph tab, commit selection, the action bar (Checkout, Cherry-pick, Revert, Branch) and paged history. User Story 4 (3-way merge, the Base button and "Ask agent to resolve") moves to its own spec, as User Story 3 moved to `021-source-control-review`; its scenarios stay here as the design reference.
- Q: How is the new branch's name entered for Branch? → A: In the branch picker of `021-source-control-review`, opened at its name step; the branch starts at the selected commit.
- Q: What does the diff pane show for a selected commit? → A: That commit's changes against its first parent, read-only, reusing the Unified and Split views of `021`.

### Session 2026-12-12, design update (shoal-design `aa5acdf`, `859b019`)

- Q: What changed in `SourceControl.dc.html`? → A: The center follows the Git Graph extension. Toolbar row (38) with "Repo:" and "Branches:" chips; columns GRAPH (64), DESCRIPTION, DATE (84), AUTHOR (110), COMMIT (64) with 28-high rows; no fixed action bar and no diff pane. A click opens the commit's details row in place (178 high, lanes going on at the left: Commit, Parents, Author, Date, message, changed files), a second click closes it. A click on a file opens its comparison with the parent in its own center tab. A right-click opens the commit menu (Add Tag, Create Branch, Checkout, Cherry Pick, Revert, Merge, Rebase, Reset, Copy Commit Hash, Copy Commit Subject). The old scenarios of User Story 1 (columns, 30-high rows, toolbar in the tab bar) and User Story 2 (action bar) are superseded by this.
- Q: What of that design is built, and where does the rest go? → A: Built in this spec: the toolbar with Repo, Branches and Show Remote Branches, Refresh, the columns, the details row with Committer, message body, the author's UTC offset and the file tree or list, files opening in a tab, the commit menu for Create Branch, Checkout, Cherry Pick, Revert and the two Copy entries. The file tree is laid out as VS Code lays out a change list (folders before files, chains of single folders joined as "a / b", folding by path), in the details row and in the Changes tab of `004-git-panel`. Moved to their own specs: Add Tag, Merge, Reset, Fetch and Find (`023-graph-git-operations`); Stashes and Tags lists, stash rows, the dropdown filter box and the removal of the Repositories panel (`024-graph-stashes-tags`); interactive rebase (`025-interactive-rebase`); the settings gear and the Git settings page (`026-settings-git`). Not specified anywhere yet: "Start code review" in the details strip (needs `coris_agent`, M6).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Read the history as a graph (Priority: P1)

A developer opens the Git Graph tab and sees the commits of one repository as rows with lanes, ref labels, author, age and short id, so they can tell agent work from their own at a glance.

**Why this priority**: The graph is what the screen is for, and M5 is defined by it.

**Independent Test**: With the sample data, open the Git Graph tab at 1440×900 and compare columns, row heights and colors with `SourceControl.dc.html`.

**Acceptance Scenarios**:

1. **Given** the center tab bar, **When** the user selects Git Graph (from the tab bar, the "Review diff" link in the chat, the branch name in the status bar, or "Open Git Graph", Ctrl Shift G in the default keymap), **Then** the tab is active and the center shows the graph above the diff pane.
2. **Given** the graph, **When** it renders, **Then** a 26-high header row reads GRAPH (64), DESCRIPTION (remaining width), AUTHOR (110), DATE (76), COMMIT (64) in upper case, weight 600, `muted`.
3. **Given** a commit row, **When** it renders, **Then** it is 30 high, with a 64-wide graph cell of lanes 18 apart and a commit dot of radius 4.5, then ref chips, the message (cut with an ellipsis), the author, the age in `muted` and the short id in the code font.
4. **Given** lanes, **When** they render, **Then** the main branch lane uses `primary`, an agent branch lane uses `agent`, and further lanes use `success` and `purple`.
5. **Given** ref chips, **When** they render, **Then** a branch chip takes its lane's color, HEAD uses `foreground-bright`, and a tag uses `warning`.
6. **Given** a commit, **When** the row renders, **Then** the author shows the commit's author name; the user's own commits (by git identity) show "You" in `foreground`. Coris does not tell agent commits apart (user, 2026-12-13).
7. **Given** the toolbar at the right of the tab bar, **When** it renders, **Then** it shows a repository selector, a branch filter ("All branches"), with no Agent / You legend (removed with agent attribution, user 2026-12-13).
8. **Given** the status bar on this screen, **When** it renders, **Then** it shows the branch, ahead and behind counts (no file counts since `067`), the conflict count in `warning` when there is one, and on the right "X commits shown of Y".

---

### User Story 2 - Act on a commit (Priority: P2)

The developer selects a commit and checks it out, cherry-picks it, reverts it or starts a branch from it.

**Why this priority**: Common operations, but reading history and diffs comes first.

**Independent Test**: With the sample data, select a row; the action bar shows that commit.

**Acceptance Scenarios**:

1. **Given** the graph, **When** the user selects a row, **Then** it gets the `selected` background and the 44-high action bar below the graph shows its message (`foreground-bright`, weight 600), "short id · author · age", and the buttons Checkout, Cherry-pick, Revert, Branch.
2. **Given** a selected commit, **When** the user presses Checkout, Cherry-pick or Revert, **Then** that git operation runs on the selected commit (Part B; in Part A the buttons render without effect).
3. **Given** a session that is working in this folder, **When** the user presses Checkout, **Then** the confirm dialog of `Dialogs.dc.html` asks "Switch to <branch> while an agent is running?", names the session and its branch and says switching pauses it, with Cancel, "Pause and switch" (default) and a "Don't ask again" check box.
4. **Given** a selected commit, **When** the user presses Branch, **Then** the branch picker of `021-source-control-review` opens at its name step; Enter creates the branch at that commit and switches to it, with the same name check and error field as there.
5. **Given** a selected commit, **When** the diff pane renders, **Then** it shows that commit's changes against its first parent (the empty tree for a root commit), read-only, in the Unified and Split views of `021-source-control-review`, without hunk actions.

---

### User Story 3 - Review a file's changes in Unified or Split mode (Priority: P1)

> **Moved**: the diff view, the hunk actions and the click on a change row are specified in [`021-source-control-review`](../021-source-control-review/spec.md) (M4). When the graph is built, its diff pane shows the same view for the selected commit; the scenarios below stay as the design reference.

The developer reads the changes to a file either as one interleaved column or as two columns side by side, and stages or discards a hunk, or comments on it to the agent.

**Why this priority**: Reviewing an agent's diff is the core supervision task of the product.

**Independent Test**: With the sample data, switch between Unified and Split; the lines and colors match the design.

**Acceptance Scenarios**:

1. **Given** the diff pane, **When** it renders, **Then** its 36-high header shows the file path in the code font, what is compared, the Unified and Split chips, and the hunk actions Stage hunk, Discard hunk and Comment to agent (the last with `approval-border` and `agent` text).
2. **Given** the Unified and Split chips, **When** one is active, **Then** it has a `primary` outline and `foreground-bright` text; the other has `border-strong` and `foreground`.
3. **Given** Unified mode, **When** the diff renders, **Then** each hunk starts with a header line on `elevated`, lines are in the code font at 13 with a line height of 21, line numbers 34 wide in `line-number`, added lines on `added-background` with `+` in `success`, removed lines on `removed-background` with `-` in `danger`.
4. **Given** Split mode, **When** the diff renders, **Then** the old side and the new side are two equal columns divided by `border`, each with a 28-high header (the old side's commit; the new side's name and its added and removed counts), and a line present on one side only is faced by an empty row on `panel`.
5. **Given** a hunk, **When** the user presses Stage hunk or Discard hunk, **Then** only that hunk is staged or discarded (Part B).
6. **Given** a hunk, **When** the user presses Comment to agent, **Then** the user can write a comment that is sent to the session that made the change (Part B, M6).
7. **Given** a change row in the Source Control view (`004-git-panel`), **When** the user clicks it once, **Then** the diff pane opens on that file (working tree against the index for Changes, index against HEAD for Staged Changes). `004` leaves this to be wired here: today the click only selects the row. View Changes and View Staged Changes on the group headers of `004` open the same pane over every file of their group (VS Code's multi-file diff) and are also wired here.

---

### User Story 4 - Resolve a conflict in three panes (Priority: P1)

*Superseded by `032-merge-editor` (design `5d2c747`, `85de048`: the merge pane in `SourceControl.dc.html` predates `MergeEditor.dc.html` and is to be read as replaced by it). Kept for the record; build conflict resolution from `032`.*

The developer opens a conflicted file from Merge Changes, takes the incoming side, the current side or both, checks the result and marks the file resolved.

**Why this priority**: Parallel agents on separate branches make merges routine; an unresolved conflict blocks every commit (`004-git-panel`, User Story 3, scenario 3).

**Independent Test**: With the sample data, press Resolve on the conflicted file in the git panel, then Mark resolved; the file moves to Staged Changes, the conflict count clears and the pane returns to Unified.

**Acceptance Scenarios**:

1. **Given** a file in Merge Changes, **When** the user presses its Resolve action, **Then** the diff pane switches to the 3-way view, the header names the merge ("Merging <incoming> into <current>") and shows a `warning` chip "3-way merge · N conflict", and the hunk actions are hidden.
2. **Given** the 3-way view, **When** it renders, **Then** Incoming (label in `primary`, with branch and short id, "Accept incoming") and Current (label in `success`, with branch and short id, "Accept current") sit side by side above Result.
3. **Given** the Result pane, **When** it renders, **Then** its 28-high header shows "Result", the file path, the conflict status ("Both sides accepted, 0 conflicts left" when none remain), and the buttons Base, Ask agent to resolve (`approval-border`, `agent` text) and Mark resolved (`primary`).
4. **Given** the user presses Accept incoming or Accept current, **When** the result updates, **Then** the accepted side's lines appear in Result, tinted as in their source pane.
5. **Given** the user presses Mark resolved, **When** it completes, **Then** the file leaves Merge Changes, is staged, the conflict count in the status bar clears, and the pane returns to Unified mode.
6. **Given** the Base button, **When** the user presses it, **Then** [NEEDS CLARIFICATION: what does Base do: show the common ancestor in place of Result, add a fourth pane, or reset Result to the base version? Decided in the 3-way merge spec.]

---

### User Story 5 - The screen shows the real repository (Priority: P2)

Part B. The graph, diffs and conflicts come from the repository selected in the toolbar, and stay fast on large histories.

**Why this priority**: Turns the screen into the M5 deliverable.

**Independent Test**: Open a repository with 100,000 commits; scroll from top to bottom; select a commit; resolve a real merge conflict.

**Acceptance Scenarios**:

1. **Given** a repository, **When** the graph opens, **Then** commits are shown in topological order with lanes from `coris_git`, and history loads in pages as the user scrolls.
2. **Given** the repository selector, **When** the user picks another repository of the workspace, **Then** the graph, diff pane and status bar show that repository.
3. **Given** the branch filter, **When** the user ticks one or more branches, **Then** only commits reachable from any of them are shown; a tick keeps the list open, unticking the last one or "Show All" draws every branch (amended by `057` FR-001).
4. **Given** an operation that fails (for example checkout with conflicting local changes), **When** git refuses, **Then** the error dialog of `Dialogs.dc.html` says what failed and what to do next, with git's output under Details, and the repository is unchanged.
5. **Given** "Ask agent to resolve", **When** the user presses it, **Then** the conflict is handed to an agent session and the proposed result appears in Result for the user to accept or edit before Mark resolved.

### Edge Cases

- A repository with no commits: the graph shows an empty state instead of rows.
- Commits with long messages or many refs: chips stay on one line and the message is cut with an ellipsis.
- Binary files: the diff pane says the file is binary instead of showing lines.
- A file with several conflicts: the chip counts them, and Mark resolved stays available; the status line in Result tells how many remain.
- Very long lines in Split mode: each side clips; no wrapping.

## Requirements *(mandatory)*

### Functional Requirements

**Part A, interface with sample data**

- **FR-001**: The Git Graph tab MUST show the column header, commit rows, action bar and diff pane with the sizes of User Stories 1 to 3.
- **FR-002**: Selecting a commit row MUST mark it and update the action bar.
- **FR-003**: The Unified and Split chips MUST switch the diff pane between the two modes.
- **FR-004**: Resolve on a Merge Changes file MUST open the 3-way view; Mark resolved MUST stage the file and return to Unified, and the git panel (`004-git-panel`) and status bar MUST reflect it.
- **FR-005**: Colors, sizes and fonts MUST come from `crates/coris_ui/src/theme.rs`. The design's tint for incoming lines in the 3-way view has no token yet; the plan adds one rather than writing the color in a view.
- **FR-006**: Sample commits, lanes, hunks and the conflict MUST come from `crates/coris_ui/src/sample.rs`.

**Part B, real data** (depends on `coris_git`: graph layout and paging, M5; diff, hunks, conflicts and commit operations, M4. `coris_agent`, M6. Editor highlighting, M2)

- **FR-007**: Lane assignment MUST be a pure function in `coris_git` with unit tests, as `docs/ARCHITECTURE.md` describes.
- **FR-008**: The graph MUST draw only visible rows and load history in pages.
- **FR-009**: Checkout, cherry-pick, revert and branch MUST run on the selected commit and report failures with the error dialog of `013-dialogs` without changing the repository; Checkout MUST confirm first while a session works in the folder.
- **FR-010**: Stage hunk and Discard hunk MUST act on one hunk only.
- **FR-011**: The 3-way view MUST be fed from the index's conflict stages; Mark resolved MUST write the result and stage it.
- **FR-012**: Removed (user, 2026-12-13): Coris does not decide whether a commit is an agent's; commits show their author, and "You" for the user's git identity.

### Key Entities

- **Commit row**: short id, message, author kind (agent or user) and name, age, refs, lane, lines to draw in its graph cell.
- **Ref label**: branch, remote branch, HEAD or tag, with a color.
- **Diff**: one file's hunks, each with old and new line ranges and lines marked context, added or removed.
- **Conflict**: one file with incoming, current, base and result versions and the number of unresolved regions.

## Out of scope

The right sidebar (`004-git-panel`), contents of the repository and branch filter menus beyond picking an item, interactive rebase, editing commit messages, the graph's context menu (`docs/ARCHITECTURE.md` mentions one; it is not designed), comparing two arbitrary commits, word-level diff highlighting.

## Deviations from the design

| Where | Design | Built | Why |
|---|---|---|---|
| Lane colors | Agent commits in the agent color, yours in the primary color | Lanes take colors by order (HEAD's chain 0, new lanes cycle agent, success, purple) | Coris does not attribute commits to agents (FR-012 removed). |
| Checkout while an agent runs | A confirmation that names the running agent | Checkout asks only the trust check and, with local changes, shows git's refusal | There is no agent session to ask about before M6. |
| Agent legend chip | Counts agent commits | Not drawn | Coris does not attribute commits to agents (FR-012 removed). |
| Menus of the toolbar | Not drawn | Chips `graph-repo` and `graph-filter` open a menu at the top right of the tab, not under the chip | The design has no selector yet; the tab bar has no room under the chips. |
| Status bar | Branch, ahead and behind of the shown repository | The same, from the git panel's refs; ahead and behind show only when the branch has an upstream | `coris_git` status carries no counts; the refs panel does. |
| Diff pane of a commit (superseded) | Header "<short id> compared with its parent"; Split headers "Parent" and "Commit" | As designed; no hunk actions | A commit is read-only. |
| Commit with more than 300 files | Not in the design | The first 300 files and a last row "and N more files" | Keeps the read bounded (research R6). |
| Selection | Not in the design | Up and Down move it while the list has focus | Keyboard use. |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: At 1440×900 with the sample data, header row 26, commit rows 30, graph cell 64, action bar 44, diff header 36 and pane headers 28 match `SourceControl.dc.html` within 1 px.
- **SC-003**: Window tests show mode switching, row selection and the resolve flow of User Story 4 with the sample data.
- **SC-004** (Part B): Scrolling a 100,000-commit history keeps up with the pointer, and the first page appears in under 1 second.
- **SC-005** (Part B): A user resolves a two-sided conflict and commits without leaving the app.

## Assumptions

- The diff pane shows one file at a time; which file is shown follows the selection in the git panel (the design's selected `models.rs`).
- "You" means commits whose author matches the user's git identity.
- Unified is the default mode; the choice is kept for the session.
- Sample commit messages, branch names and authors in the design are illustrative.
