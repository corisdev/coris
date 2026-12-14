# UI contract: Welcome screen

Element ids used by window tests and the visual check. `<n>` is the row's index from 0; `<id>` an
agent id.

## Screen

| Id | What |
|---|---|
| `welcome` | the column (max 720, padding 40 × 24, gap 28) |
| `welcome-lockup` | Coris mark 52 + "coris" (code font 34/600, `foreground-bright`) |
| `welcome-title` | "Open a workspace" (26/600) and the line under it (14, `muted`) |
| `welcome-open-folder` | 36 high, `primary` |
| `welcome-open-workspace` | "Open workspace file", 36 high |
| `welcome-clone` | "Clone repository", 36 high; disabled while a clone runs |
| `welcome-recent` | RECENT label + card; absent when there are no recents |
| `welcome-recent-<n>` | 52-high row: name (`foreground-bright` 500), `~` path · folders (code font, `muted`) |
| `welcome-recent-<n>-running` | chip: `agent` dot + "N agents running"; only when N > 0 |
| `welcome-agents` | AGENTS ON THIS COMPUTER label + card |
| `welcome-agent-<id>` | 40-high row: name (110), command (code font, `muted`), "Found" (`success`) / "Not found" (`muted`) |
| `welcome-agent-<id>-guide` | "Install guide" (`primary`); only when not found and a guide exists |
| `welcome-agents-note` | "Each agent signs in through its own CLI. Coris stores no API keys." (12, `muted`) |
| `welcome-guide` | the guide page: `welcome-guide-back` ("← Back") and `welcome-guide-text` (the Markdown) |

## Title bar and status bar (welcome condition)

| Id | What |
|---|---|
| `command-center` | text "No workspace open" in `muted`; no nav buttons, no sidebar toggles |
| `status-welcome` | in `status-bar`: "Ready" only; "Cloning <name>…" while a clone runs |

## Palette clone prompt

| Id / text | What |
|---|---|
| placeholder | "Repository URL" |
| `palette-clone-url` | row "Clone from URL <text>" while `repo_name_from_url(text)` is `Some` |
| `palette-clone-hint` | muted line "Type a repository URL" otherwise |
| Enter | closes the palette, opens the folder dialog with prompt "Clone here" |
| Escape | closes the palette; the footer's mode buttons leave the prompt |

## Actions and menus

| While the welcome condition holds | Registered |
|---|---|
| Open Folder…, Open Workspace from File…, Open Recent entries, palette (all modes), Open Settings, About, Quit | yes |
| New Session, terminals, Split, Find in Workspace, Show Graph, file/diff/merge actions | no (items disabled) |
| Help › Welcome | no (left disabled, research R10) |

## Messages

| When | Shown |
|---|---|
| Recent path missing | warning notification from `open_path` (existing text) |
| Destination exists | failure dialog: "<dest> already exists and is not empty" |
| `git clone` fails | failure dialog "Could not clone <name>" with git's message |
| `git` missing | failure dialog with `GitError::GitMissing`'s text |
