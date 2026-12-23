# Contract: commands

Every item runs its action from the menu, the palette and its key, and is listed in Settings ›
Keymap, group Editor, but New File and Open File…, which are in Files and search. An item is
enabled while its handler is registered (research R3).

**Text**: a file tab in front that shows its text (not a picture, not rendered).
**Editable**: Text, and not read-only.
**File**: a file tab in front that has text, shown or rendered.

| Item | Action (`menu::`) | Enabled when | Linux | macOS |
|---|---|---|---|---|
| New File | `NewFile` | a workspace folder is available | | |
| Open File… | `OpenFile` | always | `ctrl-o` | `cmd-o` |
| Save As… | `SaveAs` | File | `ctrl-shift-s` | `cmd-shift-s` |
| Save All | `SaveAll` | any file is changed, whatever is in front | | |
| ✓ Auto Save | `ToggleAutoSave` | always; checked unless off | | |
| Revert File | `RevertFile` | a file tab, changed or "Changed on disk", not "Deleted on disk", not read-only | | |
| Toggle Line Comment | `ToggleLineComment` | Editable, a line or block form | `ctrl-/` | `cmd-/` |
| Toggle Block Comment | `ToggleBlockComment` | Editable, a block form | | |
| Expand Selection | `ExpandSelection` | Text | `alt-shift-right` | `ctrl-shift-cmd-right` |
| Shrink Selection | `ShrinkSelection` | Text | `alt-shift-left` | `ctrl-shift-cmd-left` |
| Copy Line Up | `CopyLineUp` | Editable | `ctrl-shift-alt-up` | `shift-alt-up` |
| Copy Line Down | `CopyLineDown` | Editable | `ctrl-shift-alt-down` | `shift-alt-down` |
| Move Line Up | `MoveLineUp` | Editable | `alt-up` | `alt-up` |
| Move Line Down | `MoveLineDown` | Editable | `alt-down` | `alt-down` |
| Duplicate Selection | `DuplicateSelection` | Editable | | |
| Add Cursor Above | `AddCursorAbove` | Text | `shift-alt-up` | `cmd-alt-up` |
| Add Cursor Below | `AddCursorBelow` | Text | `shift-alt-down` | `cmd-alt-down` |
| Add Cursors to Line Ends | `AddCursorsToLineEnds` | Text | | |
| Add Next Occurrence | `AddNextOccurrence` | Text | `ctrl-d` | `cmd-d` |
| Select All Occurrences | `SelectAllOccurrences` | Text | `ctrl-shift-l` | `cmd-shift-l` |
| ✓ Render Whitespace | `ToggleRenderWhitespace` | always; checked while on | | |
| Last Edit Location | `LastEditLocation` | there is one, and its file is open or on disk | | |
| Go to Line… | `GoToLine` | File | `ctrl-g` | `ctrl-g` |
| Go to Bracket | `GoToBracket` | Text | | |
| Next Change | `NextChange` | File with changed rows, or a diff tab with changes | `alt-f3` | `alt-f3` |
| Previous Change | `PreviousChange` | as Next Change | `shift-alt-f3` | `shift-alt-f3` |

Key contexts:

| Keys | Context |
|---|---|
| `ctrl-o` / `cmd-o`, `ctrl-shift-s` / `cmd-shift-s` | `Shell`, and `NoAction` in `Terminal` |
| all others | `FileEditor > Input && mode == editor`; the When column reads "file editor focused" |

In a Review tab `alt-up` and `alt-down` keep moving between the agent's changes: that tab has no
`FileEditor` context.

The palette and the in-window menu show the keys of the file editor wherever the focus is.

## Palette `:`

| Input | Shown | Enter |
|---|---|---|
| `:` | "Current line: 12 of 200. Type a line number to go to." | nothing |
| `:42`, `:42:7` | "Go to line 42.", "Go to line 42, column 7." | goes there and closes |
| `:0`, `:x` | as `:` | nothing |
| any, no File in front | "Open a file to go to a line." | nothing |

## Messages

| When | Text |
|---|---|
| Save All skipped files | "Not saved, changed or deleted on disk: a.rs, b.rs." |
| Save All or Save As… failed | the message of `WriteError`: "a.rs could not be saved: <reason>." |
| Save As… onto a tab with unsaved edits | "b.rs is open with unsaved changes. Save or close it first." |
