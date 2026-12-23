# Contract: commands and texts (075)

## Actions

| Action | Label | Linux | macOS | Enabled when |
|---|---|---|---|---|
| `editor::QuickFix` | Quick Fix… | Ctrl . | ⌘ . | `offers.code_action` |
| `editor::Refactor` | Refactor… | – | – | `offers.code_action` |
| `editor::RenameSymbol` | Rename Symbol | F2 | F2 | `offers.rename` |
| `menu::FormatDocument` | Format Document | Alt Shift F | ⌥ ⇧ F | `offers.format` |
| `menu::FormatSelection` | Format Selection | – | – | `offers.format_selection` and a selection |
| `editor::ParameterHints` | Parameter Hints | Ctrl Shift Space | ⇧ ⌘ Space | `offers.signature` |
| `menu::SaveWithoutFormatting` | Save without Formatting | – | – | Save is |

- The palette and the Keymap page name them without the ellipsis, as they do every command.
- All act in a file editor that has the focus and is not read only. All are in the Keymap page and the
  palette.
- `Ctrl .` / `⌘ .` replaces the component's `ToggleCodeActions`. F2 in the Explorer still renames a file.
- The editor's context menu has them in the Change group, in the order of `084` FR-002.
- Refactor… opens the Quick Fix menu with the REFACTOR group only (`084` FR-002, FR-014). With none, the note says
  "No refactorings here".
- In `coris_workspace::menu` the owner of the two Format items and of Save without Formatting becomes
  `075-lsp-code-edits`.

## Keys while something is open

| Open | Enter | Tab | Shift Tab | ↑ ↓ | Escape |
|---|---|---|---|---|---|
| Quick Fix menu | picks | – | – | moves | closes |
| Rename field | renames | – | – | – | closes |
| Completion list | accepts | accepts | – | moves | closes |
| Parameter popover | editor | editor | editor | other signature | closes |
| Placeholders | editor | next | the one before | editor | ends them |

With several open, the first in this table takes the key. Escape closes one at a time.

## Texts

| When | First line | Second line |
|---|---|---|
| Nothing on offer | No quick fixes here | – (note at the cursor) |
| Cannot be renamed | This cannot be renamed | – (note at the cursor) |
| Renamed | Renamed to `new_name` | 9 places in 4 files · orders.rs left unsaved |
| Quick fix over several files | Changed 4 files | orders.rs left unsaved |
| Rename refused | Nothing was renamed | payments.rs is read-only |
| Fix refused | Nothing was changed | The fix would edit `<path>`, outside this workspace |
| Creates or moves files | Nothing was renamed / changed | Coris cannot rename files as part of a change yet |
| Out of date | The file changed; try again | Nothing was changed |
| Line 1 of a closed file with a byte order mark | Nothing was renamed / changed | `<path>` starts with a byte order mark: open it and try again |
| Put back failed | Nothing was renamed / changed, except in a.rs | a.rs could not be put back: `<reason>` |
| Foreign command | Nothing was changed | This fix needs something only another editor has |
| No answer in 10 s | Nothing was changed | rust-analyzer did not answer |
| Format on save failed | Saved without formatting | rust-analyzer did not answer |
| Import not ready | Inserted without its import | rust-analyzer did not answer in time |
| Import overlaps the item | Inserted without its import | Its edits overlap the inserted text |
| One of several servers late | last line of the menu: typescript did not answer in time | – |

Renamed and Changed have Undo and the key `files-change`. One file reads "1 file". Undo speaks as `072`
does. Formatting that changes nothing says nothing.

Rename field, below it: "Enter to rename · Esc to cancel", or the server's reason.

Status bar after one second: "Renaming…", "Formatting…", "Looking for fixes…" or "Applying the fix…", with
Cancel.

## Places

| Place | What |
|---|---|
| Text | Light bulb in the indentation of the line, or of the one above or below, else after the line number; id `quick-fix-bulb`; nothing else moves |
| Quick Fix menu | Headings QUICK FIX, REFACTOR, MORE ACTIONS; an empty group is left out |
| Hover of a problem | "`<message>` · `<source>`", then "Quick Fix…" with its key |
| PROBLEMS row | "Quick Fix…" beside "Send to agent", under the mouse or selected |
| Settings › General › Files | "Format on save", under Auto save: "By the language server; not when auto save writes the file" |

A problem has a fix only when the server said so. The hover and the PROBLEMS row ask when they are shown,
for that problem only. For a file that is not open the row does not ask: it shows "Quick Fix…", which opens
the file and then asks.

Cancel, while a save waits for its format, writes the file as it is.

## Setting

`editor.format_on_save`: `true` or `false`, default `false`; in the user's and in a project's settings.

## Screen readers

| Part | Role and name |
|---|---|
| Light bulb | button, "Quick Fix" |
| Menu | menu, "Quick Fix"; a disabled entry is named "`<title>`, not available: `<reason>`" |
| Rename field | text field, "New name for `<name>`"; the reason is its description |
| Notes, waiting text | status |
| Completion list | list, "Completions"; a row is named "`<label>`, `<kind>`" |
| Parameter popover | status: the signature, then "parameter 2 of 3: `<name>`" |
