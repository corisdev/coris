# Research: Merge editor

Decisions taken while planning `032-merge-editor`. Each names what was chosen, why, and what was
set aside.

## R1. Where conflicts are computed

**Decision**: a new module `coris_git::merge` computes a three-way merge of the index's stages 1, 2
and 3 itself: two line diffs (base → current, base → incoming) made with `git2::Patch::from_buffers`
(the same xdiff Myers diff git uses), then walked together into chunks: unchanged, changed on one
side, changed alike on both, or in conflict. Overlapping or touching changes form one conflict, as in
git's `xdl_merge`; a conflict's lines common to both sides at its start and end are moved out of it
(git's "zealous" level), so the boxes match the markers git wrote.

**Why**: the panes show each version whole with every conflict at its own place, so a conflict needs
its line range in base, current and incoming, and "Show Non-Conflicting Changes" needs the clean
changes. `git2::merge_file` returns only the merged text with markers, not where a conflict sits in
each side. `git2` is already the read layer (constitution: reads through `git2`), and no new
dependency is needed.

**Alternatives**: `git2::merge_file` and parsing its markers (no positions in the sides); a diff crate
such as `similar` (a new dependency for what libgit2 already does, and a diff that differs from git's).

## R2. Reading the three versions

**Decision**: `Repository::merge_file(path) -> Result<MergeFile, GitError>` reads
`index.conflict_get(path)`: stage 1 (absent for add/add: empty base), 2 and 3 as blobs, and the
working file. It refuses with `GitError::Unmergeable(kind)` when a stage is missing on one side
(delete/modify), a blob is binary, or a text is not UTF-8; the UI shows the kind (Edge Cases). The
names come from the operation: `MERGE_HEAD` and `MERGE_MSG` (merge), `rebase-merge/stopped-sha` and
`onto` (rebase), `CHERRY_PICK_HEAD`, `REVERT_HEAD`, or "Stash" when none is present (stash apply);
Current is HEAD's branch or short id.

**Why**: FR-002; the operation names go in the path bar and the status bar. Nothing runs from the
repository (FR-011): only reads.

## R3. Decisions and the Result

**Decision**: `coris_git::merge::MergeDoc` holds the chunks, one `Decision` per conflict and the
Result as text plus, for each conflict, its byte range in the Result. Every action (accept, remove,
ignore, reset, accept all, manual edit) is a method that rebuilds the conflict's text and shifts the
ranges after it. A typed edit comes as `(byte range, new text)`: ranges before it shift, a conflict
that it touches grows to cover it and becomes `ManuallyEdited`; an edit outside every conflict only
shifts.

**Why**: the rules (US1 scenarios 6–10, FR-004, FR-007) are pure and tested without a window; the
view sends edits and applies what comes back.

## R4. Undo and Redo

**Decision**: `MergeDoc` keeps its own history: before each action or typed edit it pushes a
snapshot (Result text, ranges, decisions); typing within 1 s of the last typed edit joins the same
step. The merge tab captures Undo and Redo before the Result editor handles them and restores the
snapshot with `set_value`.

**Why**: FR-005 asks Undo to step through decisions and typing alike; the editor's own history knows
only text, so undoing an accept there would leave the decision behind (or "Ignored" and "No Changes
Accepted", which have the same text, would mix).

## R5. Reopening a saved merge (Clarifications)

**Decision**: the Result starts from the working file. `MergeDoc::open` renders the reference file
(every conflict unhandled, written as markers) and line-diffs it against the working file, with every
marker line reduced to its seven characters on both sides (labels differ between git and Coris, and
the optional `|||||||` base section is dropped from both). A conflict whose marker block no hunk
touches is unhandled and its markers are replaced by the base text; one that a hunk touches is
`ManuallyEdited` with the working file's text there. A working file equal to git's (the first open)
gives every conflict unhandled and an unchanged tab.

**Why**: work saved earlier, in Coris or in a terminal, is kept; the same path serves the first open.

## R6. The panes

**Decision**: every pane is a `gpui-component` `EditorState` (the editor's text view, `018`):
Incoming, Current and Base read only, Result editable. Conflict boxes and tints are
`LineDecoration`s, the warning ticks `OverviewRulerDecoration`s, the 18-high action row above a
conflict and the Result's label row are `Spacer`s (`Spacer::above`) with buttons drawn over them at
`row_bounds`, alignment padding between panes is a `SpacerProvider` that pads each conflict to the
longest side, and "Collapse Unchanged Regions" uses the editor's folds (`set_folded`) with a fold
placeholder "N hidden lines". Panes scroll in step through `scroll_y_f64`/`set_scroll_y_f64`:
the pane scrolled last sets the others after each frame.

**Why**: syntax colors, line numbers, selection and Undo come from the editor; the spacer and fold
features exist for exactly this. A custom row renderer (as the diff tab has) would need its own text
editing for the Result.

**Alternatives**: the component library's `diff` view (two-way, its conflict support resolves markers
in a single file; no three panes).

## R7. Saving and completing

**Decision**: Save and "Save with Conflicts" write `MergeDoc::file_text()` — the Result with every
unhandled conflict as markers `<<<<<<< <current name>`, `=======`, `>>>>>>> <incoming name>` — in
Current's line endings, without staging. Complete Merge writes the Result (base text where unhandled)
and calls `Repository::stage(path)` (`git add -A -- <path>`, the CLI, FR-009) on the background
executor; a failure opens the error dialog with git's output and leaves the tab open.

## R8. The tab

**Decision**: `CenterTab::Merge(MergeId)`; a `Merges` entity holds the open merge tabs (as `Diffs`
does for diff tabs), keyed by repository root and path. The tab joins the center tab bar of
`editor.rs`/`groups_view.rs`, the close flow of `editing.rs` (asked through a merge variant of the
save dialog, US2), Close All and Close Saved. Auto save never reaches it (it is not an `OpenDoc`).

## R9. Opening

**Decision**: the shell subscribes to the git panel's existing `OpenMerge` event (Resolve, and now a
click on a Merge Changes row) and opens or selects the merge tab. A refusal (R2) shows a notice
naming the kind of conflict. The git panel's refresh drives the "no longer in conflict" state: after
each status read the shell tells open merge tabs whether their path is still in Merge Changes.

## R10. Resolve with the session's agent (Clarifications)

**Decision**: `AgentSessions::resolve_with_agent(root, path, prompt)` picks the session whose
worktree or folder contains the file (most recently active first), forks it read only with
`AgentProcess::fork_side` (`029`: same `side_mode` rule), sends one prompt and collects the reply's
text when the turn ends; the fork is then closed and deleted (`close_side`). `coris_git::merge`
builds the prompt (each unhandled conflict numbered, with three lines around it and its base, current
and incoming text) and parses the reply: one fenced block per conflict, headed `conflict <n>`. The
fork never appears in the sessions list (it is kept as a side chat's is, `hidden_forks`).

**Why**: Clarifications; constitution III (read only, every request still asks); SC-005 (the
proposal only changes the unsaved Result).

## R11. History and annotations

**Decision**: "Show the commit of this line" runs `blame` (`coris_git::blame`, already used by the
blame gutter) on the focused side's commit and selects that commit in the Git Graph; previous and
next revision use the file's history (`git2` revwalk over the path) and open the existing commit file
diff tab (`DiffKey::CommitFile`). Toggle File Blame reuses `blame_view`'s gutter on the Incoming and
Current panes. "Compare <side> with base" opens a diff tab of two blobs (a new `DiffKey::Blobs`
carrying both texts' ids).

## R12. Tests

**Decision**: `coris_git::merge` unit tests for chunking (one-sided, same on both, conflicts,
add/add, adjacent changes), zealous trimming, every decision transition, Accept Combination
availability, typed edits, undo, markers and line endings, reopening; integration tests in a
temporary repository that run real `git merge` and compare Coris's conflicts with git's markers,
and Complete Merge staging. `coris_ui` window tests per SC-003.
