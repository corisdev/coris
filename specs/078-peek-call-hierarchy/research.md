# Research: Peek and callers (078)

Read on 2026-12-24 in this repository and in the sources of `gpui-kit` 0.13 (`gpui-base`, `gpui-component`) and
`lsp-types` 0.97. Nothing was built or run for it.

## R1. The panel between lines of a file

**Decision**: `Spacer::below(line, rows)` through `EditorState::set_spacer_provider`, and the panel drawn over those rows.
**Why**: the component moves the lines below, keeps line numbers and the text as they are, and lets the caret step over
the blank rows. That is FR-002 without work of our own. A floating panel is the fallback only if T002 shows that
blank rows do not work.
`merge_view.rs` already draws boxes over such rows.

- The panel is placed where `row_bounds(line)` ends, in the frame in which the editor laid out its rows, as `test_marks`
  does with a `canvas` and `prepaint_as_root`. It is cut off at the editor's edges.
- It is a child of `file-view`, not of the element around the text: that one handles keys and the wheel for the file
  (`surround`, following, notes, places visited).
- Height: half of the view, rounded down to whole rows, with at least 6 lines of code.
- Opening keeps `scroll_offset()` and then scrolls so that the line and the whole panel are in view. When the user
  closes it, the rows go and the kept offset is set. When it closes by itself, the rows go and the first visible line
  stays where it is. Cursor and selection are never touched.
- The line is a byte range moved by `coris_lsp::diagnostics::shift_ranges` with each edit. When it becomes `None` the
  panel closes. It also closes when its line is folded away.

**Tried (T002)**: blank rows work, so there is no floating panel. Shown by the window tests in `peek.rs`: under the last
line, a wrapped line and a line below a fold; with the line scrolled out while the panel shows; the wheel over the panel;
a bracket typed in it; scroll, cursor and undo after it closes.

- The rows are laid out in the editor's `prepaint`, so a sibling `canvas` after it reads the frame's own positions. The
  rows above count in `scroll_y`, so a panel that closes by itself above the view takes its rows, and lines cut, off it.
- `set_cursor_position` and centering a line take the focus: the panel gives it back.
- Tab is bound by the window's root. The panel has its own actions for it, in the context `Peek`.

**Alternatives**: a floating panel hides the lines under it; text inserted into the buffer breaks undo and line numbers.

## R2. The panel in a diff

**Decision**: drawn under its row by the same path as comments (`diff_comments::under`), across the full width.
**Why**: a row of the list may have any height. In the split form both sides are one row, so lines stay matched. The
number of rows does not change, so the list only measures again: the peek joins the `signature` in `Layout`.

- The panel hangs from a file and a line number of the new side, and in a review also from the turn, not from a row
  index. When the diff is read again, `line_now` (R5) finds the line. If it went into a folded gap, that gap opens. If it
  was deleted, the panel closes.
- In a review, a change that is kept or rejected no longer shows its lines. A panel on one of them closes.
- The scroll place is kept as a `ListOffset` and set again when the user closes the panel, as in R1.

## R3. Asking about a file that is not open

`Registry::pick` answers only for open documents, and `Registry::open` may start a server through `ensure`. A diff's file
and a file shown in the panel are often not open in a tab.

**Decision**: `Registry::lend(path, text)` opens the document for the servers that run and starts none.

- It counts as one more view, so `close` ends it, and a tab on the same file does not disturb it.
- `ensure` passes over documents that are only lent. Otherwise a later call would start a server for them (FR-009).
- When a tab opens a lent file, its text is synced: today a second `open` ignores the text it is given.
- A file is lent when a command runs in it, not when a diff is shown, and is given back when the panel closes or the
  answer has come.
- Text: the open tab's, saved or not, else the file on disk, up to the limit of `019` (5 MiB). Lent files are read again
  when they change on disk.

**Alternatives**: opening a hidden tab changes tabs and places visited. Asking without `didOpen` is outside the protocol:
some servers answer for such files, others return an error.

## R4. What the panel holds

- **Places**: `Registry::definition` and `references`, turned into `Place` by the code that `lsp_show_locations` has now,
  taken out into a function for its three users.
- **List**: `ReferenceList`, which groups by file, selects and steps. A new `references::Peek` adds the question asked and
  those shown before it, for Back.
- **Code**: a read-only `EditorState` with the highlighting of the editor. The same one stays while the places are in one
  file, so 5 MiB are not read twice. The definition is selected and scrolled to; its row and name have the board's colours.
- **Focus**: in the list when there are several places, else in the code. Tab goes between them. In the code the arrows
  move a cursor, which scrolls it and is where the next peek asks (US1.6).
- Enter, a double click or the title opens the file through `open_location`, which records the place for Go Back.
  Escape closes. The panel's keys work in the context `Peek`.
- A file that is refused shows the text of `OpenError` where the code would be. One outside the folders says "read only"
  and is adopted by the server that answered (`Registry::adopt`).
- One peek per tab, kept by the `Shell` under `DocId` or `DiffId` and dropped with the tab.
- A late answer opens nothing if the tab, its text or the cursor has moved on, as in `019` FR-016.

## R5. A place in a diff, and in the file as it is now

**Finding**: a diff's code is `SelectableText` in a list. It has no caret, and the component does not tell which character
was clicked.

**Decision**: a click or right-click in the code finds the character by shaping the line again (`shape_text` with the
row's font, size and wrap width, then `closest_index_for_position`). `DiffTab` keeps the file, side, line and character, and in a review the turn.
The name there is underlined. A drag still selects text.
**Alternatives**: a column from the mouse position and the width of a character fails with tabs, wide characters and
wrapped lines. The editor component in place of the rows would be a rewrite of the diff view.

**Which diffs**: decided from memory by the tab's `DiffKey`, so that the menu can open at once: `File` and `Group` with
`Unstaged`, or with `Staged` when the status has no unstaged change of the file; and `Review`. Not by `FileDiff.side`:
comparisons and the Timeline are `Proposed` there too. Then, when the command runs, the line itself is checked.

**Decision**: `coris_git::line_now(then, now, line)` gives the line's number in the current text, or nothing if it was
changed or removed. It compares lines without `\r`, since the editor's text has none. This covers unsaved edits of an open
tab and files that a later turn of the agent changed. Peek, callers and following a panel (R2) use it.

## R6. Callers

- `textDocument/prepareCallHierarchy`, then `callHierarchy/incomingCalls` or `outgoingCalls` for each opened row. The
  client capability `callHierarchy` is added. `Offers.calls` says whether a server answers.
- **Cursor in a function, not on its name** (US3.1): when the first request gives nothing, the innermost function or
  method of `document_symbols` around the cursor is asked for by its name. Nothing there either: "No function here".
- Of several items the first is used. They come from macros and overloads, and the title has one name.
- A `Call` keeps the server's item as `Raw`, and the `ServerKey`, so its callers are asked of the same server. These
  requests need no open document.
- Dropping a request sends `$/cancelRequest` already (`server.rs`). The tree's requests are held with the tree, so a new
  list cancels them (FR-006).
- Lines of files that are not open are read from disk, which for 1,000 callers takes time. The future runs on the
  background executor, unlike those of `019`.
- 1,000 calls per level are kept; then a row reads "and more".

## R7. The tree

**Decision**: `coris_lsp::calls::CallTree`, without knowledge of requests: it says which row waits, and takes answers.
**Why**: "again", rows, F4 and the summary can be tested without a server.

- Two calls are the same function when file, name and place of the name are equal. A row is "again" when that function is
  above it or is the one asked about. This includes a function that calls itself.
- F4 goes through the rows shown, in their order, and opens none.
- Summary: "2 callers · 1 in a file not changed", counted over the first level. The second part shows only in a git
  repository, and only for callers.
- The Git letter comes from what the Explorer holds (`status_letter`), so nothing new is read.
- Files changing leaves the tree as it is. Refresh asks again from the function; opened rows close.

**Alternatives**: a tree in `coris_project`, generic over the server's data: a type parameter for one use.

## R8. In the References tab

- `ReferencesPanel` holds either a list or a tree. Both use the title row, the earlier questions and F4 stepping.
- `AskedKind` gets `Callers` and `Called`, so that Refresh and "Run an earlier search again" work without new code.
- The turning button is in the title row for trees only. It asks from the same function and does not look at the cursor.
- A click opens the place through `open_reference`, whose nearest-line rule is that of `010` (FR-007).

## R9. Commands and menus

- `menu::PeekDefinition`, `menu::PeekReferences`, `menu::ShowCallHierarchy`. Keys are bound in `FileEditor`, a new
  `DiffView` and `Peek`, not in the whole window: Shift Alt H types a letter in the chat on macOS.
- `diff_view` tracks the focus only for reviews today. All diffs will, so that the keys reach them.
- "Peek ›" is a submenu (`084` FR-002). `PopupMenu` supports one inside a scrolling menu, which `084` had left open.
  `editor_menu::Entry` gets children for it.
- Diffs have no right-click menu. The new one has the three commands only.
- Reasons are shown as the Quick Fix menu shows them, under the item's name.
- The board says Shift Alt F12 for Peek References. The spec decides: no key (`084`).

## R10. "Ask the agent to fix this"

- `can_fix` needs a server that offers code actions. It becomes: that, or a problem on the cursor's line. So the entry is
  also there for problems of tasks (`076`) and with servers off. A file open read only stays without the menu.
- The menu opens with the AGENT group when servers offer nothing or fail. Refactor… does not get the group.
- "No quick fixes here" stays for lines without a problem. The light bulb's code is not touched: it asks servers only.
- Text: `send_problem_to_agent` takes several problems. One gives exactly today's text. Several on a line give one mention
  of the line, then each message with its source, joined by "; ".
- "On the line" means that the problem's range touches the cursor's line.

## R11. Following changes

The panel's code follows the text of the file it shows: the open tab's state, else the disk. The folder of the file is
watched while it is shown. The place in it is moved with `shift_ranges`.

## R12. Trying it with a real server

SC-004 needs rust-analyzer. The one on this machine's `PATH` is rustup's stub without the component, so the test is
ignored by default and needs `rustup component add rust-analyzer`, or a path in `CORIS_RUST_ANALYZER`.
