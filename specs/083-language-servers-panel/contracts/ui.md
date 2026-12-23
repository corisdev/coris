# Contract: interface (083)

## Panel

Sizes from `Main.dc.html` @ `f1d61ac`; frame, field, footer and key cap as the quick pick's.

| Part | Values |
|---|---|
| Frame | 600 wide, 4 from the window's top, centred; `panel` background, `border-strong`, radius 8 |
| Field | 28 high, placeholder "Search language servers by folder name"; fold button 22 beside it |
| List | at most 560 high, 6 below the last row; less in a small window (8 margin at the bottom) |
| Folder row | 28 high, 6 in, 2 above; chevron slot 16; name 600 weight; language and summary 12; dot 7; button 20 high |
| Server row | 26 high, 32 indent; dot 7; name; state 12, ends in "…"; buttons 22, 2 apart, icon 15 |
| Empty | "No matching folders" |
| Footer | Restart All Servers, Stop All Servers, Language Server Settings…, then `Esc`; buttons 22 high, text 11.5 |

Roles: the panel a dialog "Language servers", the list a tree, rows tree items; folder rows expose
expanded or collapsed. Icon buttons have their tooltip as name.

## Keys

| Key | In the field | On a folder row | On a server or install row | On a button |
|---|---|---|---|---|
| ↓ / ↑ | first row / – | next / previous row; ↑ on the first goes to the field | same | from its row |
| → / ← | caret | expand / collapse | – | – |
| Enter | – | fold or expand | – | press |
| Space | types | types | types | press |
| Tab / Shift Tab | fold button, then footer | its Stop / Start, then footer / field | its buttons, then footer / field | next / previous |
| Escape | closes | closes | closes | closes |
| Other text | filters | filters | filters | filters |

Tab wraps from the last footer button to the field. Shift Tab from the footer goes back to the row
Tab came from.

## What closes the panel

| Action | Panel |
|---|---|
| Escape, press outside, status bar item | closes, focus given back |
| Opening the quick pick, branch picker or theme picker | closes |
| View Logs, Language Server Settings…, Install, Settings on an install row | closes, then acts |
| Start of a folder that is not trusted; an action that shows an install offer | closes, then asks |
| Any other Stop, Start, Restart; Restart All, Stop All; folding | stays |

## Scrollbar of the top dropdowns

On `quick-pick-list`, `branch-picker-list`, `theme-picker-list` and `lsp-panel-list`. Track 12 wide. Modes: research R7.

## Test ids

| Old | New |
|---|---|
| `lsp-menu`, `lsp-menu-backdrop`, `lsp-menu-folders` | `lsp-panel`, `lsp-panel-dismiss`, `lsp-panel-list` |
| `lsp-submenu`, `lsp-submenu-state` | gone; `lsp-server-state-<folder>-<server>` holds the long state |
| `lsp-view-logs`, `lsp-restart`, `lsp-stop` | `lsp-logs-…`, `lsp-restart-…`, `lsp-stop-…`, each with `<folder>-<server>` |
| – | `lsp-folder-dot-<folder>`, labelled with the urgency |

Other ids keep their names. The `shot` view `lsp-menu=<file>` becomes `lsp-panel=<file>`.
