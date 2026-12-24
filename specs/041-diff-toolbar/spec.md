# Feature Specification: Diff toolbar and merge editor polish

**Feature Branch**: `feat/041-diff-toolbar` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-16

**Status**: Implemented

**Input**: User feedback: a diff (Changes or compare) tab needs the title toolbar VS Code shows with Claude Code and GitLens (add to the chat, open file, previous and next change, collapse unchanged regions, previous revision, the commit of a line, next revision, More Actions) and VS Code's More Actions menu. The merge editor hides its Collapse toggle from the toolbar; its colors and the Commit button follow VS Code.

**Design reference**: `shoaldev/shoal-design` @ `c1a87b0`. The design has no diff toolbar; the Deviations section lists the changes.

## Clarifications

### Session 2026-12-16

- Q: Which diff toolbar buttons? → A: all of them: sparkle, Open File, Previous/Next Change, Collapse Unchanged Regions, Previous Revision, line commit, Next Revision, More Actions.
- Q: The More Actions menu? → A: as VS Code's, in its order. Rows of features Coris does not have show disabled with "Not available yet" (File Annotations items, Show Moved Code Blocks, Open Accessible Diff Viewer, Show Opened Editors, Enable Preview Editors, Lock Group).
- Q: The merge editor's Collapse toggle? → A: off the toolbar; "Collapse Unchanged Regions" in its More Actions menu, checked while on.
- Q: The sparkle? → A: VS Code's Claude Code button: the diff's files are attached to the selected session's composer and the Chat tab shows. Disabled with no session.
- Q: "Selected ranges"? → A: the diff has no text selection; the current change is: the one Previous/Next Change landed on, or the one a click on its line chose, marked at its lines' left edge.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - The diff toolbar (Priority: P1)

- **Given** a diff tab, **Then** the tab row shows, at its right: the sparkle, Open File, Previous Change, Next Change, Collapse Unchanged Regions, a separator, Open Changes with Previous Revision, Show the Commit of the Line, Open Changes with Next Revision, More Actions. The split controls are in More Actions.
- Next Change moves to the next hunk across the tab's files and scrolls to it; Previous Change goes back; both wrap.
- Collapse Unchanged Regions starts on (gaps folded); off, every unchanged line shows, also after the diff is read again.
- Previous Revision opens the file's diff in the newest commit at or before HEAD that changed it (working tree and index diffs), or the one before the commit shown (a commit's file). Next Revision, on a commit's file, opens the oldest later commit on HEAD's first-parent line that changed it. With none, a notification says so. Both are disabled where they cannot apply (compare, group diffs; Next on working tree and index).
- The line commit reveals in the Git Graph the commit that last changed the first line of the current change (HEAD's text for working tree and index diffs, the commit's text for a commit's file).
- Open File opens the file of the current change (the first file without one).

### User Story 2 - More Actions (Priority: P1)

- Show Leading/Trailing Whitespace Differences (checked by default): off, every diff tab is read again with changes of whitespace amount and line-end whitespace left out (`git diff -b`), and hunk Stage/Unstage/Discard hide, as those hunks are not Git's.
- File Annotations › opens its items (disabled); Split Editor Right splits the tab; Diff View › has Unified and Split (checked as chosen, for every tab) and Collapse Unchanged Regions. The Unified and Split chips leave the diff header.
- Every row has the same columns (check mark, label, keys or ›), so the labels of checked, plain, disabled and submenu rows line up; the menu is as wide as its longest row. Submenus open on the menu's left.
- Stage Changes / Unstage Changes act on the tab's file (working tree / index diffs); Stage (or Unstage) Selected Ranges and Revert Selected Ranges act on the current change, Revert asking first.
- Close All and Close Saved act on the tab's group; Configure Editors opens Settings.

### User Story 3 - Merge editor and Commit button colors (Priority: P2)

- The merge editor paints VS Code's dark `mergeEditor.*` defaults: change background `#9bb955` at 20 %, the Result's unhandled conflict `#ffea00` at 28 %, unhandled borders `#ffa600` (half strength away from focus), handled borders grey.
- The Changes tab's Commit / Sync Changes / Publish Branch button has `button.background` `#404754` and white text, `#4d5565` on hover.

## Deviations from the design

- Diff tabs get a title toolbar and More Actions menu, as VS Code's; their split controls and the Unified/Split chips move into that menu.
- The merge editor's Collapse toggle leaves the toolbar for More Actions; merge colors and the Commit button follow VS Code (One Dark Pro).

## Requirements

- **FR-001** `FileDiff::ignoring_whitespace` (core), with a test of re-indented and trailing-space lines.
- **FR-002** `Repository::head_commit`, `first_parent`, `next_change` (core), with a test walking a file's revisions.
- **FR-003** Window tests: toolbar navigation and collapse; More Actions whitespace, Diff View, disabled rows, Stage Selected Ranges and Stage Changes; revisions and the line commit; the sparkle with and without a session.
