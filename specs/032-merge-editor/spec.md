# Feature Specification: Merge editor

**Feature Branch**: `feat/032-merge-editor`

**Created**: 2026-12-13

**Status**: Implemented (the walk of `quickstart.md` in the app, T025, is still to do)

**Input**: The merge editor of `MergeEditor.dc.html`, after the VS Code merge editor: a center tab "Merging: <file> !" that opens on a conflicted file and shows Incoming (left) and Current (right) over the Result. Each conflict is resolved with Accept Incoming / Accept Current (Remove once accepted), Accept Combination when both sides only add lines, or Ignore; the Result names each decision and can be reset to base; "Complete Merge" writes the Result and stages the file. A toolbar adds conflict navigation, collapse of unchanged regions, revision navigation, file annotations, layouts and resolution by the session's agent. It replaces the 3-way view that `005-git-graph` User Story 4 split off into its own spec, and the simpler merge pane drawn inside `SourceControl` (opened by "Resolve"), which the design now marks as superseded. Depends on `004-git-panel` (Merge Changes and its Resolve action), `018-editor` (text view, tabs, Save changes) and `013-dialogs`.

**Design reference**: `corisdev/coris-design` @ `dae88b2` Synced to `dae88b2` on 2026-12-14: `2a56330`, `10401d7` and `dae88b2` change only the shared chrome (no logo or menu labels in the title bar, the running and needs-you counts in the Sessions header, the language server item in the status bar), owned by `003`, `035`, `027` and `019`.

**Screens**: `screens/MergeEditor.dc.html`; `screens/SourceControl.dc.html` (the "Resolve" entry point; its simple merge pane is superseded)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Clarifications

### Session 2026-12-14

- Q: A merge saved with conflicts but not completed is opened again: does the Result start from the saved file or from the index's three versions with no decisions? → A: From the saved file. Conflicts whose markers are still in the file are unhandled; conflicts whose markers are gone count as handled and are labelled "Manually Edited"; work done before the save, in Coris or in a terminal, is kept.
- Q: "Resolve with the session's agent": which session, and what is sent? → A: The session whose worktree or folder holds the file, the most recently active one when several do; none, and the button is disabled. Coris forks that session read only, as the side chat of `029` does (same mode rule: no fork, or no mode that reads or asks, and the button is disabled), and sends each unhandled conflict with its base, current and incoming text and a few lines around it. The agent answers with the resolved text of each conflict; Coris puts it into the Result as "Manually Edited". The fork is closed and deleted afterwards; the session itself gains nothing.

## Relation to other specs

| Spec | Relation |
|---|---|
| `005-git-graph` | User Story 4 (3-way merge with Accept incoming / Accept current, Base, Ask agent to resolve, Mark resolved) was split off to "its own spec"; this is that spec. Its scenarios and its 28-high Result header with Mark resolved are superseded by this design; its open question on "Base" is answered here by per-conflict "Reset to base", the header reset and "Compare … with base" (FR-007, FR-016). FR-004 and FR-011 of `005` are carried by FR-001 and FR-012 here. |
| `SourceControl.dc.html` merge pane | The simpler merge pane drawn in `SourceControl` and opened by "Resolve" predates `MergeEditor` and is superseded (design changelog, 2026-12-12 "Merge editor"). It is not built. |
| `004-git-panel` | User Story 2 scenario 5: the `↗` "Resolve <file>" action on a Merge Changes row opens this tab. The Commit button stays "Resolve conflicts first" until no file is in Merge Changes; Complete Merge moves one file to Staged Changes. |
| `021-source-control-review` | "A conflicted file: a click opens nothing new here; the 3-way view belongs to `005-git-graph`." From this spec, a click on a Merge Changes row opens the merge editor as Resolve does. |
| `023-graph-git-operations` | Merge and cherry-pick from the graph abort on conflict and leave nothing to resolve; unchanged. Conflicts reach this editor from Sync (`004`, FR-017), "Migrate Changes" (`021`), a stopped rebase (`025`) or a merge run in the terminal. |
| `025-interactive-rebase` | Scenario 4 ("can resolve in the Changes tab, and continue or abort"): the files are resolved here; Continue and Abort stay in `025`. |
| `018-editor` | The panes reuse the editor's text view (highlighting, selection, line numbers, Undo). "Open file" opens the working file in a normal file tab. Tab close follows "Confirm before closing unsaved tabs". Auto save does not apply to this tab. |
| `027-agent-sessions` | "Resolve with the session's agent" (User Story 5) sends the conflict to an agent session; every tool call still goes through permission requests (constitution III). |
| `EditorDetails.dc.html` (design, 2026-12-13) | The borders between the panes are the same 6 px drag handles as the panel borders; "Toggle File Blame" is the blame gutter of card 4. |

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Resolve a conflicted file in three panes (Priority: P1)

The developer presses Resolve on a file in Merge Changes. A tab "Merging: mod.rs !" opens with Incoming on the left, Current on the right and the Result below. For each conflict they accept one side, both, or neither, read the Result, and press Complete Merge; the file is written and staged.

**Why this priority**: Parallel agents on separate branches make conflicts routine, and an unresolved conflict blocks every commit (`004-git-panel`, User Story 3). Without this the user has to leave Coris to finish a merge.

**Independent Test**: In a test repository where `main` and `agent/refund` both edit `src/routes/mod.rs`, run `git merge main`, press Resolve, accept Incoming on the first conflict and Current on the others, press Complete Merge; the file's content matches the choices, `git diff --name-only --diff-filter=U` no longer lists it, and it appears under Staged Changes.

**Acceptance Scenarios**:

1. **Given** a file in Merge Changes, **When** the user presses its Resolve action or clicks its row, **Then** a center tab opens with the merge icon, the name "Merging: mod.rs" in `danger` followed by a bold `!`, and a close button; if a merge tab for that file is already open, it is selected instead.
2. **Given** the merge tab, **When** it renders, **Then** under the 36-high tab row a 24-high bar shows the path as breadcrumbs (`src › routes › mod.rs`) and on the right what is being merged ("Merging main into agent/refund"); below it Incoming and Current sit side by side over Result, each with a 28-high header.
3. **Given** the pane headers, **When** they render, **Then** Incoming shows "Incoming", the commit's short id and its branch (`e92b0aa · main`), and Current shows "Current" with its short id and branch (`a1f3c9e · agent/refund`); Result shows "Result", the file path, the remaining count and a "Reset to base" button.
4. **Given** the panes, **When** they render, **Then** each shows its own version of the file in the editor's monospaced text with syntax colors and its own line numbers on 20-high lines; each conflict is boxed with a 1 px border, in `warning` while it has no decision (full strength on the focused conflict, 45% otherwise) and neutral once handled; a small `warning` tick on the right edge of every pane marks where each conflict sits.
5. **Given** an unhandled conflict, **When** it renders, **Then** an 18-high row of text actions (11.5 px) sits above it in Incoming ("Accept Incoming | Ignore") and in Current ("Accept Current | Ignore"), and the Result shows the base text of that region under a `warning` label "No Changes Accepted".
6. **Given** an unhandled conflict, **When** the user presses Accept Incoming, **Then** the Result region becomes the incoming lines tinted `success`, its label reads "Incoming Accepted" in `success`, the action reads "Remove Incoming", and the box turns neutral; Accept Current does the same for Current ("Current Accepted", "Remove Current").
7. **Given** a conflict where Incoming is accepted and both sides only add lines, **When** the user presses Accept Current, **Then** both are kept, incoming first, and the label reads "Incoming and Current Accepted" (current first: "Current and Incoming Accepted"); where the sides do more than add lines, Accept Current replaces the incoming lines instead.
8. **Given** a conflict accepted from one side only, **When** the user presses Remove on that side, **Then** the conflict returns to "No Changes Accepted"; when both sides are accepted, Remove takes out only that side's lines.
9. **Given** a conflict, **When** the user presses Ignore, **Then** the base text is kept, the label reads "Ignored · base kept" and the conflict counts as handled.
10. **Given** a handled conflict, **When** the user presses "Reset to base" in its Result label row, **Then** it returns to "No Changes Accepted" with the base text.
11. **Given** the Result header, **When** conflicts remain, **Then** it reads "3 Conflicts Remaining" ("1 Conflict Remaining" for one) in `muted`; with none left it reads "All conflicts handled" in `success`. Its "Reset to base" button returns every conflict to no decision and clears the unsaved dot.
12. **Given** any change to a decision or to the Result text, **When** the tab renders, **Then** a dot after the `!` marks it unsaved.
13. **Given** the user types in the Result, **When** the edit falls inside a conflict, **Then** that conflict counts as handled with the label "Manually Edited"; Undo and Redo in the Result step back and forth through decisions and typing alike.
14. **Given** every conflict handled, **When** the tab renders, **Then** "Complete Merge" floats 16 from the right and 14 from the bottom of the Result (28 high, radius 6, check icon) in `primary`; pressing it writes the Result to the file, stages it, closes the tab, and the file moves from Merge Changes to Staged Changes.
15. **Given** conflicts still unhandled, **When** the user presses the neutral "Complete Merge", **Then** a 440-wide dialog asks "Complete the merge of mod.rs with unhandled conflicts?" with "N conflicts have no decision yet. The base text is kept there and the file is staged as resolved.", and Cancel and "Complete with Conflicts"; the latter completes as in scenario 14 with the base text in the unhandled regions.
16. **Given** the status bar while a file is in conflict, **When** it renders, **Then** it shows the conflict count in `warning` ("1 conflict") and on the right "Merging main into agent/refund · mod.rs".

---

### User Story 2 - Close or save without completing (Priority: P1)

The developer stops halfway: they close the tab, or save to come back later, without staging the file.

**Why this priority**: Losing half a resolution, or staging a file by accident, breaks trust in the tool; both must be safe from the first release.

**Independent Test**: Make one decision, close the tab, pick Cancel (nothing changes), close again and pick "Save with Conflicts"; the file is written with conflict markers for the unhandled conflicts and is still in Merge Changes.

**Acceptance Scenarios**:

1. **Given** an unsaved merge tab and "Confirm before closing unsaved tabs" on, **When** the user closes it (close button, Cmd/Ctrl W, Close All, the tab menu), **Then** a dialog asks "Do you want to save the changes you made to mod.rs?" with "The file contains unhandled conflicts. Your changes will be lost if you don't save them." ("Your changes will be lost if you don't save them." when none remain), "Don't Save" alone on the left, Cancel, and "Save with Conflicts" ("Save" when none remain) as the default.
2. **Given** that dialog, **When** the user picks Don't Save, **Then** the tab closes and the file on disk is unchanged; Cancel or Esc keeps the tab as it was.
3. **Given** that dialog, **When** the user picks "Save with Conflicts" or presses Cmd/Ctrl S in the tab, **Then** the Result is written to the file with every unhandled conflict written as standard conflict markers (`<<<<<<<`, `=======`, `>>>>>>>` labelled with the two branches), the file is not staged and stays in Merge Changes; with no conflicts left, "Save" writes the Result without markers and still does not stage.
4. **Given** an unchanged merge tab, **When** the user closes it, **Then** it closes without asking.
5. **Given** a saved but not completed merge, **When** the user opens it again, **Then** the Result starts from the saved file: conflicts whose markers are still there are unhandled (base text, "No Changes Accepted"), the others are labelled "Manually Edited" with the saved text, and the tab is not marked unsaved.

---

### User Story 3 - Move around a long file (Priority: P2)

The developer jumps from conflict to conflict and hides the unchanged code between them.

**Why this priority**: Real conflicts sit in long files; the P1 flow works without this, but slowly.

**Independent Test**: Open a 2,000-line file with three conflicts, press Next conflict three times and turn on "Toggle Collapse Unchanged Regions"; each press scrolls all panes to the next conflict, and the unchanged runs fold into "N hidden lines" rows in all three panes.

**Acceptance Scenarios**:

1. **Given** the toolbar at the right of the tab row (26-square buttons, separators 16 high), **When** it renders, **Then** it holds, in order: Resolve with the session's agent (in the agent color), Open file | Previous conflict, Next conflict | Open changes with the previous revision, Show the commit of this line, Open changes with the next revision | Toggle Collapse Unchanged Regions, File annotations, More actions.
2. **Given** the merge tab, **When** the user presses Next conflict or Previous conflict, **Then** the next or previous conflict becomes the focused one (full `warning` border when unhandled) and all three panes scroll to it; at the last conflict Next wraps to the first.
3. **Given** the three panes, **When** the user scrolls any of them, **Then** the other two scroll with it so that the same conflict stays level in each.
4. **Given** "Toggle Collapse Unchanged Regions" off, **When** the user presses it, **Then** the button shows pressed (`primary` on a raised background) and every run of lines more than 3 lines away from any conflict or change folds into a 20-high row "N hidden lines" with a map icon, in all three panes at the same place; line numbers after the row keep counting as if the lines were shown.
5. **Given** a "N hidden lines" row, **When** the user clicks it, **Then** the lines are shown again (and the toggle turns off); pressing the toggle again folds them back.
6. **Given** "Open file", **When** pressed, **Then** the working file opens in a normal file tab of `018-editor`, next to the merge tab.
7. **Given** the borders between Incoming and Current and between them and the Result, **When** the user drags one, **Then** it moves as a 6 px drag handle, as the panel borders of `EditorDetails.dc.html`; double-click returns to equal sizes.

---

### User Story 4 - Accept a whole side and compare with base (Priority: P2)

The developer knows one side is right for the whole file, or wants to see what one side changed against the common ancestor.

**Why this priority**: Saves many clicks in the common "take theirs" case and answers "what did this side actually change"; not required to complete a merge.

**Independent Test**: Press "Accept all changes from Incoming" on a file with three conflicts, one of them already Current Accepted; the other two become Incoming Accepted. Press "Compare Incoming with base"; a diff tab shows base against incoming.

**Acceptance Scenarios**:

1. **Given** the Incoming header, **When** the user presses "Accept all changes from Incoming", **Then** every conflict becomes "Incoming Accepted" except those where only Current was accepted, which keep their decision; "Accept all changes from Current" does the same the other way.
2. **Given** a pane header, **When** the user presses "Compare Incoming with base" (or "Compare Current with base"), **Then** a diff tab opens comparing the base version with that side, as the commit comparison of `005-git-graph` does.
3. **Given** the More actions menu, **When** the user picks "Show Non-Conflicting Changes", **Then** the changes git merged without conflict are tinted in Incoming, Current and Result so the user can review them too; the entry shows a check while on.

---

### User Story 5 - Resolve with the session's agent (Priority: P3)

The file belongs to an agent's session; the developer asks that agent to resolve the conflicts and reviews what it proposes before completing.

**Why this priority**: Valuable when many agents run in parallel, but the user can always resolve by hand; it depends on `027-agent-sessions`.

**Independent Test**: With the fake agent of `027`, press "Resolve with the session's agent" and let the fake answer; its proposal appears in the Result for review and nothing is staged until the user presses Complete Merge.

**Acceptance Scenarios**:

1. **Given** a merge tab in a folder that has an agent session, **When** the user presses "Resolve with the session's agent", **Then** Coris forks the session whose worktree or folder holds the file (the most recently active one when several do) read only, as the side chat of `029`, and sends it each unhandled conflict with its base, current and incoming text and three lines around it; the button shows a spinner until the answer arrives, and the fork is closed and deleted afterwards.
2. **Given** the agent proposes a result, **When** it arrives, **Then** each conflict it changed is labelled "Manually Edited" in the Result, the unsaved dot shows, and nothing is written or staged until the user saves or completes.
3. **Given** a folder with no agent session, or a session whose agent cannot fork or has no mode that reads or asks, **When** the toolbar renders, **Then** the button is disabled with a tooltip saying why.
4. **Given** the agent's answer misses a conflict or cannot be read, **When** it arrives, **Then** the conflicts it answered are filled, the others keep their state, and a notice says how many were left.

---

### User Story 6 - Layouts, revisions and annotations (Priority: P3)

The developer changes how the panes are laid out, shows the base, and looks at the history of the lines in conflict.

**Why this priority**: Helps with hard conflicts; none of it is needed to resolve one.

**Independent Test**: Pick Column Layout and Show Base Center; four panes show in the expected order. Press "Show the commit of this line" on a conflict line; the commit opens in the Git Graph.

**Acceptance Scenarios**:

1. **Given** the More actions menu, **When** it opens, **Then** it lists "Split Editor Right" (Ctrl \\), "Mixed Layout" and "Column Layout" (the current one checked), "Show Base Top" and "Show Base Center", "Show Non-Conflicting Changes", then "Close All" (Ctrl K W) and "Close Saved" (Ctrl K U).
2. **Given** Mixed Layout (default), **When** it renders, **Then** Incoming and Current sit over Result as in User Story 1; Column Layout puts Incoming, Result and Current side by side in three columns.
3. **Given** Show Base Top, **When** on, **Then** a read-only Base pane is added above Incoming and Current; Show Base Center puts it between them; picking the checked entry again hides it.
4. **Given** "Split Editor Right", "Close All" or "Close Saved", **When** picked, **Then** they act as the tab commands of `011-split-view` and `EditorDetails.dc.html`, the merge tab being closed through User Story 2 when it has changes.
5. **Given** the caret on a line, **When** the user presses "Show the commit of this line", **Then** the commit that last changed that line on the focused side is selected and expanded in the Git Graph; "Open changes with the previous revision" and "… next revision" open a diff tab of that side's file against the commit before or after it.
6. **Given** the File annotations menu, **When** it opens, **Then** it lists "Toggle File Blame", "Toggle File Heatmap", "Toggle File Changes" and, after a separator, "Open File Annotation Settings"; Toggle File Blame adds the blame gutter to the Incoming and Current panes.

---

### Edge Cases

- **Add/add conflict** (no base): the base is empty; each conflict offers Accept Combination since both sides only add lines.
- **Conflicts that cannot be shown as text** (binary file, delete/modify, rename/rename, a file that is not UTF-8 as in `018`): Resolve does not open the tab; a message names the kind of conflict and says it must be resolved outside the merge editor (for example in the terminal).
- **Resolved or aborted elsewhere**: if the file leaves the conflicted state while the tab is open (the user ran `git add` or `git merge --abort` in the terminal), the tab says "This file is no longer in conflict", Complete Merge and the accept actions are disabled, and closing does not ask unless the Result was changed.
- **File changed on disk** while the tab is open: the tab keeps its Result and warns on save that the file changed, as `018` does.
- **Completing one file of several**: only that file is staged; the Commit button stays "Resolve conflicts first" until Merge Changes is empty.
- **During a rebase or a stash apply**: Incoming is the commit being replayed or the stash, Current is HEAD; the right side of the path bar names the operation ("Rebasing a1f3c9e onto main", "Applying stash@{0}").
- **Staging fails** (hook, lock file): the file stays written, the tab stays open and the error dialog of `013-dialogs` shows git's output.
- **No conflicts left in the file but still unmerged in the index** (both sides made the same change): the tab opens with "All conflicts handled" and Complete Merge primary.
- **Line endings**: the Result keeps the line endings of the Current version.

## Requirements *(mandatory)*

### Functional Requirements

**P1: three-pane resolution and completion**

- **FR-001**: Resolve on a Merge Changes row, and a click on that row, MUST open the merge tab for the file, or select it when already open; one merge tab per file.
- **FR-002**: The base, current and incoming versions MUST be read from the index's conflict stages (1, 2 and 3) through `git2`; conflict regions MUST be computed from those three versions in a core crate, not in a view.
- **FR-003**: Each conflict MUST carry one decision: none, Incoming, Current, Incoming then Current, Current then Incoming, Ignored (base kept), or Manually Edited; the Result text MUST follow from the decisions and the clean merge of the rest.
- **FR-004**: The accept actions MUST behave as User Story 1 scenarios 6 to 10; Accept Combination (Incoming First / Current First) MUST be offered only on a conflict whose base region is empty (both sides only add lines) and that has no decision.
- **FR-005**: The Result MUST be editable with the editor's text view; an edit inside a conflict MUST set it to Manually Edited, and Undo/Redo MUST cover decisions and typing.
- **FR-006**: The Result header MUST count the conflicts with no decision as in User Story 1 scenario 11.
- **FR-007**: "Reset to base" on a conflict MUST clear its decision; the header's "Reset to base" MUST clear all of them and return the Result to its opening state.
- **FR-008**: Complete Merge MUST be `primary` when every conflict is handled and MUST ask first otherwise (User Story 1 scenarios 14 and 15).
- **FR-009**: Completing MUST write the Result to the working file and then stage it with the `git` CLI (`git add -- <path>`), so hooks and configuration behave as in a terminal; it MUST NOT commit, continue a rebase or touch any other file.
- **FR-010**: Closing a changed merge tab MUST ask as User Story 2; "Save with Conflicts" MUST write markers for unhandled conflicts and MUST NOT stage. Auto save MUST NOT write the merge tab.
- **FR-011**: Opening the tab MUST NOT run anything from the repository (no hooks, no merge drivers); only Complete Merge runs `git add`, which may run the user's own configured hooks as a terminal would.
- **FR-012**: The git panel, the status bar and the Commit button MUST reflect a completed file at once, as after any stage.
- **FR-013**: Sizes, labels and colors MUST follow `MergeEditor.dc.html` as quoted in User Story 1, from `crates/coris_ui/src/theme.rs`; tints the theme lacks (unhandled conflict fill, accepted-line fill) get tokens rather than colors written in a view.

**P2: navigation, collapse, whole-side actions**

- **FR-014**: Previous/Next conflict MUST move the focus and scroll all panes, wrapping at the ends; the panes MUST scroll in step, conflicts aligned.
- **FR-015**: Collapse Unchanged Regions MUST fold runs of lines more than 3 lines from any conflict or change into "N hidden lines" rows at the same place in all panes, keep line numbers counting, and unfold on click.
- **FR-016**: The pane headers MUST offer "Accept all changes from <side>" (User Story 4 scenario 1) and "Compare <side> with base", which opens a diff tab of base against that side.
- **FR-017**: "Show Non-Conflicting Changes" MUST tint the changes git merged cleanly in all panes while on.
- **FR-018**: The borders between panes MUST be 6 px drag handles; double-click MUST restore equal sizes.

**P3: agent, layouts, revisions, annotations**

- **FR-019**: "Resolve with the session's agent" MUST put the agent's proposal into the Result for review, MUST NOT write, stage or complete by itself, and the agent's tool calls MUST go through permission requests as in `027` (never auto-approved).
- **FR-020**: Mixed and Column layouts and Show Base Top/Center MUST be offered as User Story 6; the Base pane is read-only.
- **FR-021**: "Show the commit of this line" and previous/next revision MUST read history through `git2` and open the Git Graph or a diff tab.
- **FR-022**: Toggle File Blame MUST add the blame gutter of `EditorDetails.dc.html`; Toggle File Heatmap, Toggle File Changes and Open File Annotation Settings are shown disabled with the reason "Not available yet" (see Deviations).

### Key Entities

- **Merge file**: a path in conflict, the operation that produced it (merge, rebase, stash apply, cherry-pick from the terminal), the names and short ids of Current and Incoming, and its base, current and incoming texts.
- **Conflict**: a region with its base, current and incoming lines, whether both sides only add lines, its decision, and whether it is focused.
- **Result**: the text built from the decisions and the clean merge, plus manual edits; unsaved or saved; remaining count.
- **Merge tab view state**: layout, base position, collapse on/off, non-conflicting changes on/off, pane sizes. Not saved across restarts.

## Out of scope

- Delete/modify, rename and binary conflicts (Edge Cases: a message, not the tab).
- Committing, continuing or aborting a merge or rebase (`004`, `025`).
- Restoring decisions across a restart of Coris.
- File heatmap, file changes annotations and annotation settings (FR-022).
- `merge.conflictStyle = diff3/zdiff3` markers on Save with Conflicts; standard two-sided markers only.
- Custom merge drivers and `.gitattributes` merge rules.
- The menu bar entries of `b0b3d17` for the merge editor (covered by the menu bar spec, if any).

## Deviations from the design

| Where | Design | Spec | Why |
|---|---|---|---|
| `SourceControl` merge pane | A simpler 3-way pane opened by "Resolve" | Not built; Resolve opens the merge tab | The design changelog marks it superseded by `MergeEditor` |
| Result labels | Six labels, none for typing | Adds "Manually Edited" | The Result is editable (FR-005); a typed conflict must count as handled and say why |
| File annotations menu | Blame, Heatmap, Changes, Settings all active | Only Toggle File Blame works; the others disabled with a reason | Blame is designed (`EditorDetails`); heatmap, changes and annotation settings have no design or spec of their own |
| `005-git-graph` User Story 4 | Mark resolved, Base and Ask agent to resolve buttons in the Result header | Complete Merge (floating), Reset to base, toolbar agent button | Superseded by `MergeEditor` |
| Complete dialog | Two buttons (Cancel, Complete with Conflicts) | Same, Cancel the default | Completing with unhandled conflicts stages base text; it should not be the Enter default |
| Pane borders | Not drawn as handles in `MergeEditor` | 6 px drag handles | Design changelog 2026-12-13 "Editor details": the same handles apply to the merge panes |
| Action and label rows | 18 high | One code line high (20) | They are the editor's own blank rows, so every pane keeps the same rows |
| Stash apply | "Applying stash@{0}" | "Applying the stash onto <current>" | After `git stash apply` git records no stash entry for the conflict, so its index is not known |
| "N hidden lines" | A 20-high row of its own | Drawn after the last line shown before the fold | The editor's fold keeps its first line; a separate row would break the shared rows |
| Column Layout | Borders as in Mixed | Equal columns, borders not draggable | Only Mixed Layout's two borders are designed as handles |
| Open changes with the next revision | Active | Disabled, saying the side is its branch's newest commit | Each side is the tip of its branch: no later revision exists |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A user resolves a two-sided conflict in a real repository and commits without leaving Coris (the open `005` SC-005).
- **SC-002**: Core tests cover conflict region computation, each decision transition of User Story 1 scenarios 6 to 10, Accept Combination availability, Result building, conflict markers on Save with Conflicts, and Complete Merge staging through the `git` CLI in a temporary repository.
- **SC-003**: GPUI window tests show opening from Resolve, accepting, Remove, Ignore, Reset to base, the remaining count, Complete Merge (both states), and each answer of the close dialog.
- **SC-004**: Opening a 5,000-line file with 20 conflicts shows the tab in under 300 ms; scrolling keeps the three panes in step without visible lag.
- **SC-005**: No path writes or stages the file except Save, Save with Conflicts and Complete Merge; an agent proposal changes only the unsaved Result.

## Assumptions

- Incoming is index stage 3 (`MERGE_HEAD`, the commit being replayed, or the stash) and Current is stage 2 (HEAD), in every operation, as in VS Code.
- The 3-line context kept around conflicts by Collapse Unchanged Regions follows VS Code; the design's "2 hidden lines" is sample data.
- Writing the working file is a file save, not a git write; staging goes through the `git` CLI per the `coris_git` rule in `CLAUDE.md`.
- The close dialog obeys "Confirm before closing unsaved tabs" as file tabs do (`018`, User Story 2).
- Branch names, hashes and file contents in the screen (`mod.rs`, `e92b0aa`, `main`, `agent/refund`) are illustrative.
