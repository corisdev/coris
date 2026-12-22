# Contract: which codicon each icon becomes

The rule is spec FR-002; the decisions behind the less obvious rows are research R4. When a row
and the design screen disagree, the screen wins and this table is corrected.

## App sites (`coris_ui`), by former Lucide name

| Lucide | Codicon | Sites, and exceptions |
|---|---|---|
| `X`, `Close` | `close` | every remove / close / dismiss |
| `Check` | `check` | |
| `CheckCheck` | `check-all` | |
| `Plus` | `add` | |
| `ChevronDown`, `ChevronRight`, `ChevronLeft`, `ChevronUp` | `chevron-down`, `chevron-right`, `chevron-left`, `chevron-up` | |
| `ChevronsUpDown` | `unfold` | diff “N hidden lines” |
| `ChevronsDownUp` | `fold` | diff “Hide N lines” |
| `ArrowUp`, `ArrowLeft`, `ArrowRight` | `arrow-up`, `arrow-left`, `arrow-right` | Send is `arrow-up` |
| `ArrowUpRight` | `link-external` | |
| `CornerDownLeft` | `newline` | |
| `LoaderCircle` | `loading` | always through `widgets::spinning` |
| `RefreshCw` | `refresh` | |
| `RotateCw` | `debug-restart` | MCP Restart / Reconnect |
| `RotateCcwClock` | `history` | |
| `Clock` | `watch` | |
| `Square` | `debug-stop` | Stop in composer, subagents, tasks; **`vm`** for the Docker row of Add server (`palette.rs`) |
| `Play` | `play` | Run in terminal (Tasks) |
| `Info` | `info` | |
| `TriangleAlert` | `warning` | |
| `CircleX` | `error` | |
| `OctagonAlert` | `warning` | destructive dialogs (Dialogs board) |
| `CircleCheck` | `check` | only in a toast test; the “done” toast keeps `check` (Notifications board) |
| `CircleQuestionMark` | `question` | |
| `Circle` | `circle-large` | timeline entry |
| `CircleDashed` | `circle-large` | subagent pending |
| `Dot` | `circle-filled` | dirty editor tab |
| `Search` | `search` | |
| `ListFilter` | `filter` | |
| `ListTree` | `list-tree` | |
| `List` | `list-flat` | tree/list toggle and the Interactive Rebase tab |
| `CopyMinus` | `collapse-all` | |
| `Copy` | `copy` | |
| `File`, `FileText` | `file` | |
| `Folder` | `folder` | |
| `Frame` | `root-folder` | workspace row of the quick pick |
| `Terminal`, `SquareTerminal` | `terminal` | |
| `Code` | `code` | Accept edits mode; **`package`** for the npm and pip rows of Add server |
| `ClipboardList` | `checklist` | Plan mode |
| `Hand` | `shield` | Ask mode |
| `Shield` | `shield` | |
| `Bot` | `robot` | |
| `Wrench` | `tools` | |
| `Sparkles` | `sparkle` | |
| `Pencil` | `edit` | |
| `Settings` | `settings-gear` | |
| `MessageSquare` | `comment` | |
| `MessagesSquare` | `comment-discussion` | |
| `Lock` | `lock` | |
| `Globe` | `globe` | |
| `Server` | `server` | MCP chip in New session |
| `Plug` | `plug` | |
| `Pin` | `pin` | |
| `Trash` | `trash` | |
| `Scissors` | `clear-all` | Prune deleted remote branches |
| `CloudDownload` | `cloud` | Git Graph fetch; **`repo-fetch`** for Fetch in Settings › Git |
| `GitBranch`, `GitMerge`, `GitCommitHorizontal` | `git-branch`, `git-merge`, `git-commit` | |
| `Gauge` | `dashboard` | |
| `Zap` | `symbol-event` | language servers in the status bar |
| `Ellipsis` | `ellipsis` | |
| `SquareSlash` | `Codicon::Commands` (the design's own drawing, research R6) | Commands button |

## Component paths (answered by `Assets::load`)

| Path the kit asks for | Codicon |
|---|---|
| `icons/close.svg` (`Close`) | `close` |
| `icons/check.svg` | `check` |
| `icons/loader.svg` | `loading` |
| `icons/plus.svg` | `add` |
| `icons/minus.svg` | `remove` |
| `icons/asterisk.svg` | `regex` |
| `icons/case-sensitive.svg` | `case-sensitive` |
| `icons/chevron-down.svg`, `icons/chevron-left.svg`, `icons/chevron-right.svg` | `chevron-down`, `chevron-left`, `chevron-right` |
| `icons/copy.svg` | `copy` |
| `icons/eye.svg`, `icons/eye-off.svg` | `eye`, `eye-closed` |
| `icons/file.svg` | `file` |
| `icons/replace.svg` | `replace` |

The exact path strings come from `IconName::path()` of `gpui-kit` 0.13.0 and are taken from it in
code, not typed by hand.

## Not changed

Material file and folder icons (`icons/material/`), the Coris mark, agent logos, the Git Graph's
lanes and dots, status dots drawn as shapes.
