# UI contract: the main window shell

What later features and the window tests may rely on. Values are `theme.rs` constants.

## Regions

| Region | Module | Element id | Size | Background |
|---|---|---|---|---|
| Title bar | `title_bar` | `title-bar` | height `TITLE_BAR_HEIGHT` 40 | `PANEL` |
| Sessions sidebar | `sessions` | `sessions` | width `LEFT_SIDEBAR_WIDTH` 264, fixed | `PANEL` |
| Center column | `chat` (+ `composer`) | `center` | width = window − 264 − 320 | `BACKGROUND` |
| Right sidebar | `right_sidebar` | `right-sidebar` | width `RIGHT_SIDEBAR_WIDTH` 320, fixed | `PANEL` |
| Status bar | `status_bar` | `status-bar` | height `STATUS_BAR_HEIGHT` 26 | `PANEL` |

Dividers between regions are 1 px `BORDER`. The window opens at `WINDOW_WIDTH` × `WINDOW_HEIGHT`
(1440 × 900), minimum `WINDOW_MIN_WIDTH` × `WINDOW_MIN_HEIGHT` (1180 × 720). Region sizes are exact
in a headless window (SC-002 allows 1 px).

## Tabs and content ids

| Tab element id | Shows content id |
|---|---|
| `center-tab-Chat` | `chat-view` |
| `center-tab-Terminal` | `terminal-view` |
| `center-tab-File` | `file-view` |
| `right-tab-Files` | `files-view` |
| `right-tab-Changes` | `changes-view` |
| `right-tab-Search` | `search-view` |

Exactly one content id of each group is present at a time. Tab ids are `format!("center-tab-{:?}")`
and `format!("right-tab-{:?}")` of the enum variant, so renaming a variant changes the id.

In-content links that select tabs: `tool-call-<index>` "Open" → `file-view`; `show-changes` →
`changes-view`; `send-to-agent` → `chat-view`. `new-session` renders and does nothing.

The contents of `changes-view` (the git panel) are specified in
`specs/004-git-panel/contracts/ui-git-panel.md`; the `right-tab-Changes` chip counts changed paths
across repositories, one per path.

## Layout rules

- Chat messages sit in a column of at most `CHAT_MAX_WIDTH` 760, centered in `center`.
- Composer: input with placeholder `Ask <agent>`; below it, left: attach, commands, agent selector,
  model selector; right: microphone, permission mode, send.
- Sessions are grouped by folder, in `sample::FOLDERS` order; the selected row uses `SELECTED`.
- Long titles and file names stay on one line and are truncated.

## Tokens

Colors: the 19 names of the design README table plus the tints (see `theme.rs`). Fonts:
`UI_FONT` / `MONO_FONT` with the fallbacks of research R2. Spacing, radii, type sizes and line
heights: `theme.rs` only (research R3).
