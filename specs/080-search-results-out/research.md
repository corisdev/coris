# Research: Search results to the agent, and in a tab (080)

Read in the code at `9f00e0c`, and in `gpui-base` / `gpui-component` 0.13.0.

## R1. One copy of a list, from three sources

**Decision.** `coris_project::listing::Listing` is a plain copy of results: what was asked, the folders,
and files with `LineMatch` lines, in the order of the list. `ResultList::listing(row)` and
`ReferenceList::listing()` make it; for the tree of calls, `coris_ui` turns the calls into `Place`s
(`lsp_places` does that today) and goes through `ReferenceList`. Everything that leaves the list works on
it: the message, Copy, the tab.

- Tree order comes from the order F4 uses (`all_matches`), so folding does not matter (FR-004).
- Dismissed rows are already gone from both lists (US2.3).
- Two references on one line become one line with two marks and a count of 2, so counts agree (SC-003).
- **Calls**: the first level, every place of each call. "Callers of refund" would be false for deeper
  levels. The count is of places, which can be more than the number of callers the tab shows.
- A tree of calls gets "Send to agent" only. It has no links today, and the spec asks for a tab of
  results, not of a tree.

**Alternatives.** A trait over the three lists: more code, and the tab needs a copy anyway. Sharing
`ResultList` with the tab: its folding, selection and ids are of no use there.

## R2. The text

**Decision.** `Listing::message` gives: the first line; the worktree line if any; a blank line; a fenced
block with each path and its lines as `12: text`; then "… and 240 more in 31 files" when cut. It ends with
a line break.

- **First line**: `Results for “refund” (match case, whole word, regular expression, in api, files *.rs,
  not target, open editors only, ignored files too): 11 in 4 files`, naming only what is in use. Curly
  quotes as in the design. "in api" is an include item that names a whole folder of the workspace
  (`./api`); other items are "files …". The query and both fields are cut at 240 bytes each, so there is
  always room for results.
- **Cut at 10,000**: "the first 10,000", without the number of files, as drawn. The number is what the
  list holds, so it is lower after Dismiss.
- **Limit**: 16 KB (16,384 bytes) for the whole text, fences and last line included. A path is written
  only with at least one of its lines. Left out are matches, not lines; a file cut in the middle counts
  among the files left out.
- **Lines** are trimmed as the list trims them, and already cut at 240 bytes by the search. Lines of
  references are cut the same way, by the search's own function.
- **The line break at the end** matters: the caret is there, and words typed right after the closing
  fence would keep the block open.
- **Copy** gives the same text without the limit and the worktree line. The spec limits only what goes to
  the agent and names Copy All as the way to get the whole text.

## R3. Quoting

**Decision.** A fence one backtick longer than the longest run in the block, at least three. For a single
match, the line after the mention is a code span built by the same rule.

**Why.** The design marks the block with a bar, which in Markdown is a quote or a code block. In a quote,
`#`, `*` and `<` of code would still be formatting. `coris_agent` fences task output the same way, but its
function is private and neither crate depends on the other; eight lines are cheaper than a dependency.

A plain line can also open the "@" menu: `trigger_at` looks at the word before the caret, and a line
ending in `@Component` would trigger it. The closing backtick prevents that.
`lists::to_markdown`, applied on sending, rewrites only "• " at the start of a line. Our lines start
with a number, but a path may start so; the test covers one.

## R4. Into the message box

**Decision.** `Shell::add_to_composer` (`033`, `077`) keeps its name and spacing rule, a blank line after
what was typed, but inserts at the end instead of calling `set_value`. The New session box goes through the
same function on its own input. `sending_results.rs` picks the box: the session of the Chat tab, else New
session.

**Why.** `set_value` clears the inline tokens, so a mention already in the box turns into plain text, and
in a multi-line box puts the caret at the start. That breaks US2.4 (a match, then a list) and "the cursor
after what was typed". `insert` keeps both and can be undone.

- New session opens on the results' folder when all are in one, else on its usual folder.
- **Paths**: a file of the session's folder, or of the folder New session is on, has its path in that
  folder; any other its full path. Copy has no reader: with several folders in the list, each path starts
  with its folder's name.
- **Worktree line**, for a session with its own worktree: "From api on main, not from this worktree; lines
  may differ", from the branches the Changes view already knows. Without a branch, "From api, not …".
  Several folders are joined with "and". No line when the results are of that worktree itself, which can
  be a folder of the workspace.
- **A single match** uses `mention_in_chat`, which PROBLEMS uses.

## R5. One way to search

**Decision.** What `SearchPanel::run` works out before the walk moves to `coris_project::search`: a
`Request` (query, two fields, two toggles) and its `plan` for the folders, which gives the error or the
matcher and the filter per folder, and `Plan::run`, which walks them under one limit. In `coris_ui`, one
function starts a plan in the background and hands over batches every 50 ms; the panel and the tab use it.

**Why.** FR-008 asks for the same rules in the tab. They are in the view today, against constitution I;
a copy would drift. `Request` is also what the first line describes.

**Alternative.** A `SearchPanel` inside the tab: it brings Replace, folding and its own title row.

## R6. The tab

**Decision.** A new `CenterTab::Results(ResultsTabId)`, one entity per tab, drawn with the virtual list of
`gpui-kit`, whose rows have known heights (26 for a file, 21 for a line, 6 between files, as drawn). Code
is `SelectableText` in document order, as in the diff view, so text can be selected over rows.

**Why not a read-only editor.** It would bring Find, Copy and selection. But its line numbers are its own,
1, 2, 3; numbers in the text, as VS Code does, would be copied and found; and file icons and counts could
not be drawn.

- **Why not `uniform_list`**: one height for all rows. It is the way back if the virtual list disappoints.
- **Find** is a row in the tab over `Matcher`, going through the rows of the tab. The find bars of files
  and terminals each work on their own kind of text.
- **Colours**: plain, with matches marked. Colouring needs each whole file parsed; for lines alone it is
  wrong inside strings and comments that began above.
- **Toggles that are not drawn** (open editors only, ignore files) are taken over from the view and named
  in the counts. A tab opened empty has the defaults.
- **References in a tab** ("Open in editor" of `019`): the heading stands in place of the fields. Refresh
  asks the language server again, with a task of the tab, so that a question for the References tab does
  not cancel it; without a server the tab keeps its text and a message says why.
- Tabs close when another workspace takes the window. When folders change they keep their text; Refresh
  searches the folders there are then.

## R7. Context lines

**Decision.** Turning Context Lines on reads each file of the list once, in the background, with the
search's limits, and keeps 2 lines before and after each match, cut at 240 bytes. Rows are joined where
they meet or touch; "⋯" stands between others. `LineMatch::mark` tells whether the match's line still
reads as it did: if not, it gets no context. Off by default. A Refresh with it on reads them again.

**Alternative.** Collecting context during every search: more memory and time for something rarely shown.

## R8. Going to a line and back

**Decision.** `nav::Place` gets `Results(usize)`, as `078` added `Diff(usize)`. The place is recorded when
the tab is shown, and is live while the tab is open. The tab keeps its selected row and scroll position.
Opening a line goes through `open_match`, which finds the nearest match when the file changed (US3.7).

F4 keeps going through the list of the view or the References tab.

## R9. The row menu

**Decision.** A `PopupMenu` as in the Tests view (`077`): right click selects the row and opens it; Shift
F10 opens it on the selected row. Only in the Search view: the References tab has no replacement or tree
to act on, and the spec's story names folders, files and matches of a search. Dismiss is there, as `072`
is built.

Open on a file goes to its first match. While the search runs, "Send to Agent" and Copy are disabled, as
the links are.
