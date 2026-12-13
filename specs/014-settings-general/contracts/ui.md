# UI contract: Settings, General page

## Rows, keys and hints

Every row writes its key at the selected scope (data-model.md). The hint follows the value.

| Row id | Control | Options → hint |
|---|---|---|
| `start` | segmented | Reopen last workspace → "Opens your last workspace"; Welcome → "Shows recent workspaces" |
| `restore` | switch | "Reopened sessions are paused until you resume them" |
| `save` | segmented | Off → "Saved when you press Ctrl S" (⌘ S on macOS); After delay → "Saved 1 s after you stop typing"; On focus change → "Saved when the tab loses focus" |
| `ignore` | switch | "Entries matched by .gitignore are left out of Files and Search" |
| `confirm` | switch | "Shows the Save changes dialog" |
| `approval` | chip "System notification ▾", inert | "When the session is not on screen" |
| `finished` | chip "System notification ▾", inert | "When Coris is in the background" |
| `sound` | switch | "With either notification" |
| `agent` | chip "<agent name> ▾", opens a menu | "Preselected in New session and in the composer" |
| `run` | segmented | New worktree → "On its own branch and directory"; The folder itself → "Directly in your working tree" |
| `location` | field 190×26 | "One directory per session" |
| `prefix` | field 190×26 | "Prefix for branches an agent creates" |
| `clean` | switch | "The branch is kept until you delete it" |
| `channel` | segmented Stable / Preview, then chip "Check now" | see Update hint |

The sections, in order:

- **Left column**:
  - STARTUP · USER ONLY: `start`, `restore`.
  - FILES: `save`, `ignore`, `confirm`.
  - NOTIFICATIONS · USER ONLY: `approval`, `finished`, `sound`.
- **Right column**:
  - NEW SESSIONS: `agent`, `run`, `location`, `prefix`, `clean`.
  - UPDATES AND PRIVACY · USER ONLY: `channel`.

**Update hint**: one of the following.

- "Coris <running version>" before any check.
- "Checking…" during a check.
- "Coris <v> is available", where `<v>` is a link (`primary`) that opens the release page.
- "Up to date".
- "Could not check: <reason>".

**Scope note**:

- At User: "Your defaults. A workspace or folder can override the settings that are not marked “user only”."
- At Workspace: "Showing what applies to this workspace. A dot marks a setting changed here."
- At a folder: "Showing what applies to <folder>. A dot marks a setting changed here."

**Status bar**, while General is active: "Settings" on the left, and on the right "Saved to <file of the selected scope>", with `~` for the home directory. An unsaved workspace has no file, so the right side is empty at Workspace.

## Element ids

All ids use `test_support()`.

| Id | Element |
|---|---|
| `general-page` | the page |
| `general-scope-user`, `general-scope-workspace`, `general-scope-folder-{n}` | scope chips, where n is the 0-based index of the folder; `aria_label` = the chip text |
| `general-scope-note` | the note; `aria_label` = its text |
| `general-error` | the selected scope's file error, above the columns, `danger` at 12; `aria_label` = "<short path>:<line>: <message>" (present only when that file does not parse) |
| `general-section-{startup,files,notifications,sessions,updates}` | section caption and card |
| `general-lock-{section}` | the lock icon (present only when locked) |
| `general-change-in-user-{section}` | "Change in User settings" |
| `general-row-{row}` | a row (44 high); `aria_label` = its hint |
| `general-dot-{row}` | the 6 px dot (present only when set at this scope) |
| `general-from-{row}` | "From User" / "From Workspace"; `aria_label` = the text |
| `general-reset-{row}` | the "Reset" chip |
| `general-{row}-{n}` | segment n of a segmented control; `aria_label` = the text, selected when chosen |
| `general-switch-{row}` | a switch; `aria_label` = "On" or "Off" |
| `general-agent-menu` | the Default agent menu; its items are `general-agent-{id}` |
| `general-check-now` | the "Check now" chip |
| `general-release-link` | the version link in the update hint |

## Shell methods (`general_view.rs`)

- `general_page(&mut self, window, cx) -> AnyElement`. `settings_body` calls it for `SettingsSection::General`.
- `select_general_scope(scope: GeneralScope, window, cx)`.
- `write_general(key: &str, value: serde_json::Value, window, cx)`: writes at the selected scope, re-applies the settings, and warns on error.
- `reset_general(key: &str, window, cx)`.
- `check_for_updates(cx)`. The source of the reply is `Shell.release_source`, which runs `curl` by default and can be replaced in tests.
- `send_notification(kind, info, cx)`, sending through `Shell.notifier`. That is `notify-rust` by default and a recording sink in tests.
- `sweep_merged_worktrees(window, cx)`.

## Visual contract

Colors and sizes come from `theme.rs`. New tokens are prefixed `GENERAL_`.

| Element | Size and style |
|---|---|
| Columns | two columns, flex 1 each, 24 apart; sections 16 apart |
| Scope row | "Editing" in `muted` at 12; chips 26 high, radius 6, 8 apart; note in `muted` at 12 below, 8 apart |
| Caption | 11, weight 600, letter spacing 0.06 em, `muted`, 8 above the card; lock 12 `subtle`; "Change in User settings" 12 `primary`, pushed right |
| Card | `panel`, 1 px `border-strong`, radius 8; at 0.45 opacity when locked |
| Row | 44 high, padding 0 12 0 14, gap 10, 1 px `border` line between rows; name `foreground-bright` 13; hint `muted` 12, one line with ellipsis |
| Dot | 6 px circle `primary`, 8 px left of the name (margin −8) |
| From label | 11.5 `subtle`, 6 after the name |
| Reset chip | 20 high, padding 0 7, radius 4, `surface` with a `border-strong` outline, 11, `foreground` |
| Segmented | one `border-strong` outline, radius 6; options 24 high, padding 0 10, 12; chosen `selected` + `foreground-bright`, others `muted`; 1 px divider |
| Switch | 34×20, radius 10, padding 2; knob 16 `foreground-bright`; on: `success`, knob right; off: `border-strong`, knob left; "On"/"Off" `muted` 12 before it |
| Dropdown chip | 26 high, padding 0 10, radius 6, `border-strong`, 12, "▾" after the text |
| Field | 190×26, code font 12, `sunken`, `border-strong`, radius 6, padding 0 8 |
| Menu | a panel like the composer's menus, 220 wide, rows 28 high; an agent that is not installed is drawn in `subtle`; the current agent is checked |
