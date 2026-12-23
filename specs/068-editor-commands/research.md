# Research: Editor commands of the menus

Component facts were read in the source of `gpui-base` and `gpui-component` 0.13.0, the pinned
version. Those marked *(run)* were also checked with a throwaway window test on 2026-12-23.

## R1: Where the text rules live and what they return

**Decision**: a new module `coris_project::edit`. Each function takes the text and the selections
(byte ranges, the active one first) and returns `Option<Edit>`: one span to replace, its new text
and the selections afterwards. `None` means nothing to do. Functions that only select return
selections.

**Rationale**: `coris_project` already owns the editor's text and `language_for`. The shape is the
one `EditorState::selections` and `set_selections` use, so the UI converts nothing. The text has
LF only (`018` R3), so CRLF and the byte order mark need no care here.

**Alternatives**: a new crate (no second use); a list of small edits as the result (the component
cannot group them, R2).

## R2: One undo step that restores the selections

**Decision**: apply an `Edit` in one update of the state: `set_selected_range(span)`,
`replace(text)`, `set_selections(after)`. Per open file, keep the steps applied: marks of the text
before and after, the span, the caret the component leaves, and the selections before and after. On
`InputEvent::Change`, when the component's selection is exactly a step's span and the text is its
"before", set the selections before; when it is that step's caret and the text is its "after", set
the selections after (Redo).

An insertion alone (Copy Line, a comment at one cursor) has an empty span, and its Undo would leave
a caret, as deleting it by hand does. Such a span is widened by one neighbouring character, so that
Undo leaves a selection.

**Limit**: the component makes the key that replaces a selection an undo step of its own, with one
cursor as with many, and its undo stack is private. So typing a word over selected occurrences (US4)
takes two Undos, each of them everywhere; typing at plain cursors takes one.

**Rationale**:

- The component's transactions are private; only a batch over the *current selections* with the
  *same* text is grouped, which does not fit comments or moved lines.
- `replace` is public, records one atomic step that never joins the typing before or after it, opens
  no completion menu and sends one `Change` *(run)*.
- `replace_text_in_range(Some(range), …)`, used by `sync_twins`, is no substitute: it drops the other
  cursors first, and an insertion without a line break counts as typing and joins it.
- After Undo the component selects the replaced span, after Redo it leaves a caret at the end of the
  new text *(run)*. So the user's selections must be put back by us. `Change` arrives after the
  component has restored its own selection, so ours is the last one set *(run)*.
- The pair (selection, text) tells Undo from a user who deletes the comment by hand: that leaves a
  caret, not the span. The text is hashed only when the selection matches.

The steps go when the text is loaded anew (`set_value` clears the component's history too), and at
most 1,000 are kept, the component's own limit. A command does nothing while an input method is
composing, because `replace` would then act on the marked text. `replace` also ignores read-only,
so `Editors` checks it.

**Alternatives**: capturing the Undo action as the merge editor does (`032`): it would need our own
history for every edit; forking the component: no.

## R3: Enabling items and keys

**Decision**: handlers are registered on the shell's root while the item can act, as in `035` R2.
`file_view` gets the key context `FileEditor`, and the editing and moving keys bind with
`FileEditor > Input && mode == editor`. Save As… and Open File… bind in `Shell`, with `NoAction`
in `Terminal`, as Split Right does.

**Rationale**: menu, palette and key all ask GPUI whether the action has a handler, so FR-001 and
FR-002 need one place. The component gives a file's text `mode=editor`, and its find bar's fields do
not have it, so `Ctrl D` in the find bar does nothing. The binding made later wins at the same depth, so
`menu::AddCursorAbove` takes the key from `input::AddCursorAbove`; its handler dispatches that
action to the editor, whose behavior stays.

A rendered Markdown or SVG file has no text field, so these keys do nothing there; the menu and
palette do (FR-003, Edge Cases).

**Alternatives**: naming the component's `input::AddCursorAbove` in the menu table: any focused text
field would enable the item, against the first edge case.

## R4: Comment forms

**Decision**: `comment_forms(path)` returns the line and block forms. It looks at `.jsonc` first,
then at `language_for(path)`. Touched lines leave out the last one when the selection ends at its
column 0, as VS Code and `Editors::selected_lines` do. A line comment is removed with the one space
after it, if there is one.

**Rationale**: `language_for` returns `json` for both `.json` and `.jsonc`, so the language name is
not enough for the spec's rule.

## R5: Brackets outside strings and comments

**Decision**: `coris_ui::syntax` parses the text with the component's `SyntaxHighlighter`, walks
`tree()` and returns the byte ranges whose node kind contains "string" or "comment", but for code
inside an interpolation. `coris_project::edit` takes them as `&[Range<usize>]`. A language with no
grammar gives an empty list, so every bracket counts.

**Rationale**: the component has the same classification, but its provider is private. `tree()` is
public and usable without depending on `tree-sitter` *(run)*. Its cost, 57 ms for 10,000 lines in a
debug build, is paid when the command runs, not while typing. A bracket at the cursor matches only
one in the same kind of place: code with code, or inside the same string or comment.

**Alternatives**: a `tree-sitter` dependency (not needed); a hand-written scanner per language (wrong
for raw strings and templates).

## R6: Occurrences and expanding remember how they began

**Decision**: per open file, `Occurrences { needle, whole_word, selections }` and
`Expansion { steps }`. Each holds only while the editor's selections are those it set last; an edit
clears both. The occurrence found last becomes the active selection, so the view follows it.

**Rationale**: "began from a cursor" (US4.5) cannot be read from a selected word. Comparing
selections is what "until the text or the cursor changes otherwise" (US5.2) asks for.

## R7: Changes since the last commit

**Decision**: `coris_git::changed_rows(old, new)` returns the changed rows of `new` as ranges, from
a diff with no context lines; an empty range marks removed lines, at the row after them.
`next_change(rows, from, forward)` picks the next, wrapping. `coris_ui::line_changes` keeps the rows
of each open file and reads them in the background: when the file is shown, after a pause in typing,
and on `StatusChanged`. The command itself reads once more and jumps when the answer is there.

**Rationale**: this is blame's flow (`refresh_blame`), including the repository lookup and
`EDIT_DELAY`. Reading again at the command means an agent's write between two presses is seen (Edge
Cases); the kept rows only decide whether the item is enabled. Hunks of `diff_texts` have 3 lines of
context and join changes up to 6 lines apart, so they would skip some.

The text at the commit is raw: it must lose its byte order mark and CRLF as the buffer's text did,
or a CRLF file would be one big change. The part of `doc::read_text` that does it is made public. A
missing, binary or too large file at the commit has no changes, so the items are disabled.

Previous Change skips the change the cursor is inside, as VS Code does.

**Alternatives**: the agent's hunks (`012`): only the agent's, and gone once kept; `Repository::diff`:
compares files on disk, not the unsaved text.

## R8: Go to Line in the palette

**Decision**: `Scope::Line` for the prefix `:` in Files mode. `parse_line(text)` reads "42" or
"42:7". The panel shows one line of text and no results: "Current line: 12 of 200. Type a line
number to go to." or, with no file text in front, "Open a file to go to a line." The mode list (`?`)
gets a "Go to Line" row. Enter with a text that does not parse leaves the palette open.

**Rationale**: `@` works the same way. `close_palette` already gives the focus back and leaves the
cursor alone, which is what Escape needs.

## R9: Jumping, and which edits are the user's

**Decision**: `Editors::jump(id, line, column)` shows the text instead of the rendered view, sets the
cursor, focuses the editor and puts the line in the middle, using the code `show_match` has for it.
Every jump is `nav_sync`, `jump`, `record_place`, so Back works by `008`'s rules.

The shell keeps `last_edit: Option<(PathBuf, line, column)>` from `EditorsEvent::Edited`. `Editors`
marks the text it writes itself (`write_through`, `reload`, `sync_twins`); a change that leaves
exactly that text is not the user's and says so in the event. A rename and Save As… move the path.

**Rationale**: `Change` arrives after the update that made it, so a flag held during the call is
gone by then; the text is not.

## R10: Save All

**Decision**: `Editors::save_all` takes one tab per file, runs the existing disk `check` on it first,
skips it when it has a notice, else saves it as `save_reporting` does. It returns the names skipped and
the failures; the shell shows one message with both.

**Rationale**: the notice comes from a watcher and can be late. Checking at the time of saving is
what makes SC-006 hold in every run. "Keep mine" records the disk version, so such a file is saved.

## R11: Save As…

**Decision**: GPUI's `prompt_for_new_path`, as Save Workspace As… uses. Then, in order: the same file
is a plain Save; a target open in another tab with unsaved edits is refused with a message;
`write_text` with this tab's `TextFormat`; tabs of the target are closed; this tab takes the path,
key, language, disk version and saved mark, and stops being read-only. A tab of the same file in
another group keeps the old path and its text. Language server hooks are cleared, as they hold the
path.

**Rationale**: nothing changes in the tab until the write has succeeded (US3.6). The system dialog
already asks before replacing a file.

**Found on the way**: `Editors::retarget` (rename in the Explorer) changes neither the language nor
those hooks, so after a rename hover and completion still ask for the old path. Not fixed here.

## R12: The other file items

- **Revert File**: `Editors::reload`. A changed buffer goes through `replace_all`, one undo step.
  Enabled when the file is changed or has the notice "Changed on disk"; not with "Deleted on disk".
- **Auto Save, Render Whitespace**: written to the user's settings as `toggle_word_wrap` does. A
  workspace or folder value still wins, as for Word Wrap.
- **New File**: `FilesPanel::start_new_entry` gets the folder to use; the Explorer is shown first.
- **Open File…**: `cx.prompt_for_paths` for files, several allowed, then `open_file` for each: the
  path `coris <file>` takes, with the same refusals. The welcome screen has no tabs, so there the
  picks open as `coris <file>` does from a terminal, with a window for the file's folder.
- **Render Whitespace**: `set_show_whitespaces` on every buffer. The theme already has the faint
  color (`editor.invisible`). The marks are painted, so text, copy and search do not change.

## Timings (SC-003)

10,000 lines, 460 KB of Rust. The core functions alone, `--release`, best of five:

| Function | One cursor | Everything selected | 10,000 selections |
|---|---|---|---|
| `toggle_line_comment` | < 0.01 ms | 0.33 ms | 0.90 ms |
| `toggle_block_comment` | < 0.01 ms | < 0.01 ms | 0.98 ms |
| `move_lines` | < 0.01 ms | 0.01 ms | 0.17 ms |
| `copy_lines` | < 0.01 ms | 0.01 ms | 0.85 ms |
| `duplicate` | < 0.01 ms | 0.01 ms | 0.52 ms |
| `line_ends` | < 0.01 ms | 0.12 ms | 0.20 ms |

`occurrences` 0.10 ms, `matching_bracket` 0.28 ms, `expand` 0.30 ms for one selection,
`changed_rows` with 100 changes 2.7 ms (in the background).

From the action to the next frame in a window test, **debug** build: Go to Bracket and the first
Expand Selection 73 ms (parsing for strings and comments), the commands that change the text 13 to
14 ms, the others under 9 ms. `expand` reads the text once per selection, so Expand Selection with
thousands of cursors is slower than 100 ms.
