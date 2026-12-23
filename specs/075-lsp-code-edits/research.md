# Research: Quick fixes, rename and format (075)

Each entry: the decision, why, and what else was weighed. The findings come from reading the code of
Coris and of `gpui-base` / `gpui-component` 0.13.0. Nothing here has been built yet; what still has to
be shown by running it is marked **To prove**.

## R0. What happens today

- `coris_lsp::Registry` sends one request to the first ready server that can answer it. Requests are
  futures; dropping one sends `$/cancelRequest`, and after 10 s it ends with "… did not answer".
- `initialize` declares no code actions, rename, formatting or signature help, and `snippetSupport:
  false`. `workspace/applyEdit` is always answered with `applied: false`.
- A `Diagnostic` is Coris's own type; the server's original is not kept.
- `072` is built: `Applied`, `UndoText`, `undo_file`, the record on the shell, the message with the key
  `files-change` and "Undo Last Change in Files".
- `menu::FormatDocument`, `FormatSelection` and `SaveWithoutFormatting` exist without handlers.
- Coris never sets the editor's tab size, so Tab gives 2 spaces in every file.

## R1. A server's change, in our own terms

**Decision.** `coris_lsp::change` turns a `WorkspaceEdit` into a `Change`: per file, the path, sorted
edits in bytes, and what the edits were made for. When a request is sent, the registry takes a
`Snapshot`: the version of every open document, and the time.

| The file | What is kept | Out of date when |
|---|---|---|
| open in the registry | its version at the request | the version differs now, or the server names another one |
| not open | the disk's modified time and size, as read for the conversion | it was modified at or after the request |

The whole change is refused when it creates, renames or deletes a file, holds edits that overlap, names
something that is not a `file:` address, or names a file that cannot be read. Both `changes` and
`documentChanges` are read. For a closed file a byte order mark is dropped before positions are
converted, and offsets are moved past it afterwards. rust-analyzer counts the mark as a character, other
servers do not, and nothing tells which: a closed file with a mark is refused when an edit is on its first
line. Its other lines are not affected. An open file has no mark in the text servers are given.

**Why.** Positions are UTF-16 and only mean something for one text. Converting in `coris_lsp` keeps
protocol types there (constitution V) and uses the `Document` it already has. A file not open has no
version, so its time is the only sign that an agent wrote it while the server worked (FR-002).

**Before a rename**, the server must know the disk as it is. Coris tells servers of changes only in the
directories it watches, so an agent's edit elsewhere may be unknown to them. In the background, the folder
is walked for files modified since the last such walk (`changed_since`, by the ignore rules of the search),
these are reported with `files_changed`, and then the rename is sent. A server reads its messages in order.
rust-analyzer drops requests while it takes such a report in ("content modified", -32801). Coris sends the
request again, up to 10 times within its 10 s, unless the user typed since or it runs a command.

**Alternative.** Hash every file of the folder at the request: far too slow.

## R2. Applying to all files or none

**Decision.** A new module, `coris_project::change`, takes files with byte edits and the disk version they
were made for. It knows nothing of servers. `coris_ui` maps one type to the other, since `coris_lsp` and
`coris_project` do not depend on each other.

1. **Check** every file. First its place, with `check_place`: in a workspace folder, not under `.git`, not
   through a link. This holds for tabs with unsaved edits too, whose text is not read from the disk. Then,
   for files that will be written, the reasons of `072` (missing, not a file, read-only, over 5 MiB, binary, not UTF-8), and the disk
   version. The first refusal ends it, with the file named.
2. **Prepare** every new text and its `Applied`, in memory.
3. **Write** the files without a tab, in the background, each by rename.
4. **Tabs**, in one turn of the UI thread: check every tab again (same version, not read-only, no input
   method composing), write those without unsaved edits, then change the text of all of them. Changing a
   tab's text cannot fail, so it comes last.
5. **If anything fails** in 3 or 4, the files already written are put back from their `Applied`. One that
   cannot be put back, or that something else changed meanwhile, is named in the message.

Tabs with unsaved edits are changed in the tab only. A change that touches only the file it was asked in,
from a quick fix or format, is just an edit of the tab and stays unsaved (FR-004). A rename always takes
the path above, also when it touches one file.

**Line endings.** An editor's text has `\n` only. For a tab that is also written, the edits are moved to
the raw text of the file, as in `072` R2, so mixed endings survive. A `\n` in new text becomes the file's
dominant ending.

**Why.** All tabs in one turn means the user cannot type between the last check and the change. The
number of files a rename touches in open tabs is small, so this turn stays short. Measured
with 20 open tabs of 2,000 lines, 5 edits each, written and changed: 91 ms in a debug build.

**What stays possible.** Another program can write a file between our check and the rename that replaces
it. `072` R3 has the same gap; no portable way closes it.

**Alternatives.** Going file by file as `072` does: the spec asks for all or none. Writing copies of all
files first: the prepared pieces already hold the way back.

## R3. Undo

**Decision.** The change fills the same record as `072`: `Shell.replacing.last`. Its runner, message key
and command do the rest. The record's disabled reason, "nothing was replaced in files", becomes "nothing
was changed in files".

**Texts.** `072` says "Put back 5 files" and "Left as they are, changed since: …". The design of this
feature says "Undone in 3 files" and "… changed since and was left as it is". One command must not speak
in two ways, so `072`'s texts stay. The spec's deviation table has a row for it.

**Local history** records the written files through `record_all`, from the background. As in `072`, the
change is not marked as the agent's (spec, Edge Cases).

## R4. Changes the server asks for itself

**Decision.** `workspace/applyEdit` is let through only while a `workspace/executeCommand` that the user
started is waiting on that same server. The reader thread then emits an event that holds the change and a
reply handle; the UI applies it by R2 and answers. Dropping the handle answers `applied: false`, so a
server never waits for ever. At all other times the answer is `applied: false` at once, as today.

A command runs only when the server lists it in `executeCommandProvider.commands`. Any other command is
meant for an editor's extension: "This fix needs something only another editor has".

**Why.** FR-001, FR-007 and SC-004. A lock on the server's side of the wrapper cannot be forgotten by a
view.

**Limit.** During such a command Coris cannot tell the change of that command from one the server sends on
its own. It is still held to every rule of R2.

## R5. What Coris tells servers

**Decision.** `initialize` gains:

- `codeAction`: literals with the known kinds, `disabledSupport`, `isPreferredSupport`, `dataSupport`,
  `resolveSupport` for `edit`;
- `rename` with `prepareSupport`; `formatting`; `rangeFormatting`;
- `signatureHelp` with label offsets and `activeParameterSupport`;
- `completionItem.snippetSupport: true`, `labelDetailsSupport`, `resolveSupport` for
  `additionalTextEdits`, `documentation` and `detail`;
- `workspace.applyEdit: true`; `workspaceEdit.documentChanges: true` with no `resourceOperations`, which is
  how FR-006 is told.

`snippetSupport` is turned on only with User Story 4. Until then servers would send placeholders that
Coris inserts as text.

## R6. Data the server wants back

**Decision.** A diagnostic, an action and a completion item carry an opaque `Raw` with private contents,
which only `coris_lsp` reads. `Diagnostic` gains one for the original diagnostic.

**Why.** Code actions must be asked with the original diagnostic, `data` included; resolving needs the
original item. A public `serde_json::Value` or LSP type would break constitution V.

## R7. Quick fixes: what is asked, and when

**Decision.**

- The menu asks every serving server and joins the answers in serving order; equal titles of one server
  are not merged. Each server has a request of its own. After the first answer with an entry the others get
  500 ms; then the menu opens and a muted last line names who is missing: "typescript did not answer in
  time". It does not change while open, as entries would move under the cursor. With no entry so far, the
  menu waits for all, up to 10 s.
- For a problem in a file that is not open, the PROBLEMS row shows "Quick Fix…" without asking. Pressing it
  opens the file, which tells the server its text, and then asks.
- `quickfix*` goes to Quick Fix, `refactor*` to Refactor, the rest, `source*` too, to More Actions. In
  Quick Fix preferred entries come first; otherwise the server's order stays.
- With only a cursor, on a problem's line but outside the problem, the nearest problem of the line is asked
  for as well, for quick fixes only. SC-007 counts on this.
- The light bulb asks after 300 ms of rest, only on a line with a problem, for `quickfix` only. Every edit
  or move drops the request. Only whether there is a fix is kept: the bulb's click asks again, for the whole
  menu, and the hover and the PROBLEMS row ask for their own problem.
- An entry without an edit is resolved when it is picked, not before.

**Why only with a problem.** User Story 1.1 says "a line with a problem that has a fix". rust-analyzer
offers a refactoring almost everywhere, so a bulb for those would be on nearly always.

## R8. The Quick Fix menu

**Decision.** `gpui-component`'s `PopupMenu`, as the editor's context menu uses it, opened below the
cursor. Its headings give the groups. An entry that is not possible now is an element of two lines, disabled,
with the reason below; element rows have a minimum height, not a fixed one. On opening, the first
entry is selected by sending `SelectDown` once, since there is no setter.

**Why not the editor component's own code action menu.** It is flat: no groups and no reasons. Its key,
`ToggleCodeActions` in the `Input` context, is taken over by Coris's action.

**Read in the component's source**: element rows have `min_h`, so two lines fit; disabled entries are
skipped; the first `SelectDown` selects the first entry that is enabled. No fallback is needed. The look is
compared with the `shot` example (T037).

## R9. The hover card

**Decision.** When the mouse rests on a problem, Coris shows its own popover: the message and source,
the server's hover text, and the row "Quick Fix…" with its key when there is a fix. Elsewhere the same card
shows the server's text alone, above the line when there is room. The component's popover for diagnostics
must not show too; the hover provider returns nothing and only tells the shell where the mouse rests.

**Why.** The component's hover draws markdown only, and its links open only web addresses, so it cannot
hold a button that opens a menu. Its text is also fixed at 0.875 of the interface's size, smaller than the
code; VS Code draws what opens over the text at the editor's size, and so does Coris (`theme::scaled`).

**Read in the component's source**: the popover is set on a mouse move, and `diagnostic_popover()` and
`clear_diagnostic_popover()` are public, so an observer of the editor's state clears it before it is drawn
and the underlines stay. The hover provider is called 150 ms after the mouse rests; at a problem it returns
nothing and tells the shell to show our card. No fallback is needed.

## R10. Rename

**Decision.** `prepareRename` when the server has it, else the word under the cursor. The field is a
Coris input laid over the name with `range_to_bounds`. Without prepare the field can open on a keyword; the
server's refusal then shows after Enter (spec, Edge Cases). Enter sends the rename; the field stays, disabled,
until the answer. A server's error keeps it open with the reason. If the text changes meanwhile, the
field closes with "The file changed; try again".

A symbol of the standard library or of a dependency gives an error or an empty answer from
`prepareRename`: "This cannot be renamed" at the cursor, and no field.

## R11. Formatting

**Decision.** The first server in serving order that can format is asked. The edits are applied as one step
by `apply_edit`, which moves the cursor with the text and keeps the scroll. If a server replaces the
whole file, `document::diff` first reduces that to what really changed; otherwise the cursor would jump.

**Format on save** (`editor.format_on_save`, default off) runs for Save, by key or menu, and Save All. It
does not run for auto save, Save As, or the Save buttons in the dialogs for closing and quitting, where
waiting for a server would hold up the close. The setting is read for the folder of each file, not for the
first folder. Each file waits 2 s at most. When it fails or the text changed, the file is saved as it is,
with "Saved without formatting" and the reason. With no server that can format, it is just saved.

**A save is never lost.** The waiting save belongs to the document, not to `Waiting` (R16), so another action
does not end it. Cancel in the status bar, closing the tab or window, and quitting end only the wait: the
file is written at once as it is.

**A second Save while the first waits** joins it. An edit in that time makes the answer out of date, and the
text as it then is gets saved.

## R12. Indentation

**Decision.** `coris_project::indent::detect(text)` reads the indentation of a file: tabs, or 2, 4 or 8
spaces; without a sign, 2 spaces as today. It is set on the editor when the file opens
(`InputState::set_tab_size`), kept by `Editors`, and sent with format requests.

**Why.** FR-010 asks for "the indentation the editor uses for that file", and that is 2 spaces everywhere
today. A server that follows the option, as TypeScript's does, would then reindent every project of 4
spaces. rust-analyzer ignores it, so Rust tests would never show the fault.

**This reaches past the feature**: Tab in the editor now follows the file, too. It is the smallest change
that makes FR-010 safe.

**Alternatives.** Sending a detected size without telling the editor: breaks the words of FR-010. A setting
for the size: more to build, and wrong for a workspace with several styles. `.editorconfig`: a later spec.

## R13. Completion with imports and placeholders

**Decision.** Coris draws its own completion list (`completion_menu.rs`). Focus stays in the editor, and the
keys are taken with `capture_action`, as `file_view` does already. The component's provider stays only as
the hook that says a trigger was typed; it returns no items.

- `coris_lsp::completion::filter` still filters.
- The selected item is resolved when it has been selected for a moment, for its docs and its import. On
  accepting an item not resolved yet, Coris waits up to 300 ms, then inserts it without the import and
  says so.
- The text, the extra edits and the placeholders go in as one `apply_edit`: one undo step. The scroll moves
  by the height of the lines added above, so the text at the cursor stays where it is.
- An extra edit that overlaps the main one, or changes the rest of its line, makes the item go in without
  extras, with the same message. FR-013 names the overlap and the late answer.
- "A moment" is 100 ms. An empty answer is not kept: a server that is still loading gives one, and the next
  letter asks again.

**Why.** The component's list is private: its selected item cannot be read, it inserts plain text, never
resolves, and does not take Tab. `019` guessed this ("inserts completions as plain text only").

**Alternatives.** Watching for the inserted text and patching it: two undo steps and a flash. A fork of the
component: a dependency to maintain for one list.

**Cost.** What `019` promises for completion must hold in the new list. Its window tests are moved to it
first, before anything new is added.

## R14. Placeholders

**Decision.** `coris_lsp::snippet` parses the LSP snippet syntax into plain text and stops: `$1`,
`${1:text}`, nested ones, choices (the first is used), `$0`, escapes. Variables become their default or
nothing. Lines after the first get the indentation of the line they go into. A snippet that does not parse
is inserted as plain text.

`Placeholders` holds the live places. The editor's `InputEditsEvent` feeds it every edit, and it says which
ranges to select. Places with the same number are typed in at once, with the editor's multiple
selections. It ends on Escape, on Tab past the last, on Undo of the insertion, or when a cursor leaves
every place. A completion with stops of its own, accepted inside a place, starts a new set, and the outer one
goes on after it. One without stops is just an edit inside the place: the set stays as it is (US4.4).

An item whose only stop is `$0`, such as `foo($0)`, puts the cursor there and starts no set.

**Keys.** One press goes to the first of these that is open: the completion list, the parameter popover
(↑ ↓ Escape), the placeholders (Tab, Shift Tab, Escape), the editor.

**Why in `coris_lsp`.** The syntax is the protocol's, and FR-017 wants it tested without a window. The
tracking takes plain ranges and text, no GPUI type.

## R15. Parameter hints

**Decision.** The provider hook that sees each typed text (R13) asks for signature help on the server's
trigger characters, and again after each edit or move while the popover is open; the last request wins. An
empty answer closes it. `coris_lsp::signature` converts label offsets from UTF-16 to byte ranges. The
popover sits above the line, or below when there is no room.

## R16. One waiting request, and its place in the status bar

**Decision.** The shell holds one `Waiting`: a label, when it began, and the task. A new action of the user
replaces it, and dropping the task cancels the request. A save that waits for its format is shown there too
when nothing else is, but is not replaced or dropped (R11). After 1 s the status bar shows the label and
Cancel. The light bulb, completion and parameter hints are not in it; the user did not ask to wait for them.
Once files are being written, Cancel is gone: the write ends, or is put back.

## R17. What is enabled

**Decision.** `Offers` gains `code_action`, `rename`, `format`, `format_selection` and `signature`. Menus,
context menu and palette read them, without a request. A tab that is read only offers none. Save without
Formatting is enabled when Save is.

## R18. The test server

**Decision.** `coris_lsp::testing::Script` gains replies picked by call, and requests the fake server sends
itself, before, during and after a command. SC-004 needs the last.

SC-002 and SC-006 need a real rust-analyzer. They are ignored tests, run by hand as in the
[quickstart](./quickstart.md), since CI has no server.
