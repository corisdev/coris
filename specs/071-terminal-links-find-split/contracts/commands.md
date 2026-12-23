# Contract: commands, keys and mouse

An item is enabled while its handler is registered (research R11). Every item runs the same action
from the menu, the palette and its key.

**Active terminal**: `TerminalList.active`, also while another tab is in front.
**Text**: a file tab in front that shows its text, as in `068`.

| Item | Action | Enabled when | Linux | macOS |
|---|---|---|---|---|
| Find | `input::Search`; the terminal's key runs `terminal::Find`, which does the same (R8) | the focus is in a terminal, its find bar or an editor | `ctrl-shift-f` | `cmd-f` |
| Split Terminal | `menu::SplitTerminal` | an active terminal, fewer than 4 in its group, 20 columns for each half, and the Chat tab's session split is not in front | `ctrl-shift-5` | `ctrl-shift-5` |
| New Terminal in Folder › | `menu::NewTerminalInFolder { index }` | a workspace is open | | |
| Run Selected Text | `menu::RunSelectedText` | Text | | |
| Run Active File | `menu::RunActiveFile` | a file tab whose file may be executed and whose path can be quoted | | |
| Clear | `menu::ClearTerminal` | an active terminal that is not in a full-screen program | | |
| Kill Terminal | `menu::KillTerminal` | an active terminal | | |

Not in a menu, listed in the palette and Keymap:

| Command | Action | Key context | Linux | macOS |
|---|---|---|---|---|
| Focus Previous Terminal | `terminals::FocusPreviousTerminal` | `TerminalSplit > Terminal` | `alt-left` | `cmd-alt-left` |
| Focus Next Terminal | `terminals::FocusNextTerminal` | `TerminalSplit > Terminal` | `alt-right` | `cmd-alt-right` |

- Find and Split Terminal are bound in `Terminal`. `ctrl-%` is bound with `ctrl-shift-5` (R10).
  `ctrl-shift-f` leaves `KEYS_FOR_PROGRAMS`; no other key a program gets changes.
- `terminal::Find` is bound in `TerminalFind > Input`, after Find in Files' own key in `Input`, which
  would open Search from the bar; then in `Terminal`, the binding Keymap shows (R8).
- Keymap: all of them in the Terminal group.
- Palette: "Terminal: New Terminal in Folder" lists "New Terminal in Folder: <folder>", one per
  folder.
- Palette: "Terminal: Focus Previous Terminal" and "Terminal: Focus Next Terminal" are commands of
  `COMMANDS`, available while the active terminal is in a split.
- `terminals::NewTerminal` and `terminal::Clear` keep their keys and behavior.

## What each does

- **Split Terminal** shows the Terminal tab. The new shell starts in `folder_of` the active one, else
  its start folder, and has the focus.
- **Run Selected Text** takes the active selection, else the line of the cursor. A blank one does
  nothing. It goes to the active terminal if `at_prompt`, else to a new one as New Terminal opens it.
  If the new one does not get to a prompt in five seconds, nothing is typed and a toast says so (R12).
  The Terminal tab shows and the terminal has the focus.
- **Run Active File**: trust, then save, then the quoted full path, sent as above.
- **Kill Terminal** is the close mark of the active chip, with its question.

## Find bar (key context `TerminalFind`)

| Key or button | Does |
|---|---|
| Enter, up arrow | `Step::Above` |
| Shift Enter, down arrow | `Step::Below` |
| Escape, close | closes; the terminal has the focus, the match stays selected |
| the Find key | selects the text of the field |
| Match Case, Match Whole Word, Use Regular Expression | toggles, with the labels of Search |

Test ids: `terminal-find`, `terminal-find-input`, `terminal-find-count`, `terminal-find-error`,
`terminal-find-prev`, `terminal-find-next`, `terminal-find-close`, `terminal-find-case`,
`terminal-find-word`, `terminal-find-regex`.

## Mouse on the grid

| Event | On an underlined link | Elsewhere |
|---|---|---|
| Move or key change with ⌘ or Ctrl | hand, underline, tooltip with `LinkTarget::label` | as today |
| Left press and release with ⌘ or Ctrl | opens; neither the program nor the selection sees it | as today |
| Right press, not taken by the program | menu starts with Open Link, Copy Link and a line | menu as today |

The right-click menu ends with Split Terminal, dimmed when it cannot act. Ids:
`terminal-menu-open-link`, `terminal-menu-copy-link`, `terminal-menu-split`.

## Terminal bar and panes

- A group's chips touch, share one border and have round corners only at its ends. The active chip
  keeps the `primary` border. A group of one looks as today.
- The divider is a `border` line with the component's resize handle; ids `terminal-divider-<n>`. A
  double click evens the group.
- Panes: `terminal-pane-<n>`, from the left.
