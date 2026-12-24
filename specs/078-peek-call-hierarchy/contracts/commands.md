# Contract: commands and texts

## Commands

| Name | Action | Linux | macOS | Go menu | Right-click in a file |
|---|---|---|---|---|---|
| Peek Definition | `menu::PeekDefinition` | Alt F12 | ⌥ F12 | After Go to Definition | Peek ›, last in Go to |
| Peek References | `menu::PeekReferences` | none | none | After Find All References | Peek › |
| Show Call Hierarchy | `menu::ShowCallHierarchy` | Shift Alt H | ⇧ ⌥ H | After Peek References | Last in Find |

All three are in the palette and in Settings › Keymap under the same names (`084` FR-009). In a diff, the right-click menu
has them in this order, without a submenu.

In a file, the right-click menu hides what the server does not offer (`084` FR-004). "Peek ›" hides when both of its items
are hidden.

## Keys in the panel

| Key | Does |
|---|---|
| Escape | Closes it. Also from the file or diff while the panel is open and nothing else there takes Escape |
| Enter | Opens the file at the place shown; in the code, at the cursor |
| ↑ ↓ | In the list: the place before or after. In the code: move the cursor |
| Tab, Shift Tab | Between the code, the list and the buttons |
| Alt F12 | In the code: peeks at the name at the cursor |

## Texts

| When | Text | Where |
|---|---|---|
| Older version, removed line, line changed since | Only the file as it is now can be looked up | Under the item in the diff's menu; note |
| The folder is off, or the file is in no folder of the workspace | Language servers are off for `<folder>` | The same |
| No server is defined for this kind of file | No language server for this file | The same |
| Its server starts, is stopped, turned off by itself in Settings, not installed or failed | `<server>` is not ready | The same |
| The server has no call hierarchy | `<server>` cannot list callers, with the first ready server | The same |
| The server has no definitions, or no references | The language server does not offer this | The same |
| No definition, no references | No definition found for `<name>`; No references found for `<name>` | The message of `019` |
| No name was clicked in a diff that shows the file as it is now | Click a name in the code first | Note |
| No function at the cursor | No function here | Note |
| No callers; no calls | No callers found in `<folder>`; No calls found in `<folder>` | References tab; under a row, for its own level |
| More than 1,000 | and more | Last row of the level |
| Panel title, one definition | `<file>`, then `<directory> · definition of <name>` | Panel |
| Panel title, references | References to `<name>`, then `<n> in <m> files` | Panel |
| Panel, to screen readers | Definition of `<name>`, `<file>`, line `<n>` | Role: region |
| Buttons | Back; Open File; Open in References; Close | Panel |
| Turning button | Show What It Calls; Show Callers | Title row of the References tab |
| Quick Fix, last group | AGENT / Ask the agent to fix this | Menu |

When several reasons hold, the first in this order shows: not the file as it is now; no server is ready; the server does
not offer it.

In the Go menu and the palette the three commands are on while a file or any diff is in front, also one of an older
version. They show these reasons as notes, in files too. F12 and Shift F12 keep the messages of `019`.

"Note" is the short text at the cursor that goes with the next key (`note_at_cursor`); in a diff it stands under the place
last clicked, or at the top of the view when there is none.
