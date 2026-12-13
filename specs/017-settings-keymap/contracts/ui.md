# UI contract: Settings, Keymap page

## Actions and default keys

| Action (GPUI name) | Label | macOS | Linux | Context |
|---|---|---|---|---|
| `shell::ToggleSessionsSidebar` | Toggle sessions sidebar | `cmd-b` | `ctrl-b` | none |
| `shell::ToggleRightSidebar` | Toggle right sidebar | `cmd-alt-b` | `ctrl-alt-b` | none |
| `palette::GoToFile` | Go to file | `cmd-p` | `ctrl-p` | none |
| `agent::NewSession` | New session | — | — | — |

The other catalogue actions keep the keys their modules bind today (research R10). On Linux, `ctrl-b`, `ctrl-alt-b` and `ctrl-p` are added to `terminals::KEYS_FOR_PROGRAMS`.

## When labels

The When column shows a phrase for each context, in the code font, `muted`:

| Context | Label |
|---|---|
| none or `Shell` | empty |
| `Terminal` | terminal focused |
| `GitPanel` | changes focused |
| `GitGraph` | git graph focused |
| `InteractiveRebase` | rebase focused |
| `Composer > Input` | composer focused |
| anything else | the context text |

## Element ids

All ids use `test_support()`.

| Id | Element |
|---|---|
| `keymap-page` | the page |
| `keymap-search` | search field (300×28) |
| `keymap-filter-all`, `keymap-filter-changed`, `keymap-filter-conflicts` | segments; `aria_label` = visible text ("Changed · 2") |
| `keymap-base` | base keymap chip "VS Code ▾" |
| `keymap-open-file` | "Open keymap.json" |
| `keymap-skipped-{n}` | skipped-entry line n (1-based) |
| `keymap-table` | the card |
| `keymap-header` | header row (30) |
| `keymap-group-{general,sessions,files,git,editor,terminal}` | group rows (26) |
| `keymap-row-{action}` | action row (31 including its line); `{action}` is the GPUI name with `::` written `-` |
| `keymap-keys-{action}` | binding cell, pressed to record |
| `keymap-add-{action}` | "+ Add" chip |
| `keymap-recording` | recording box (24 high) |
| `keymap-conflict-{action}` | "▲ Also "<label>"" |
| `keymap-source-{action}` | Source cell; `aria_label` Default, User, Not set or Recording |
| `keymap-reset-{action}` | "Reset" chip |
| `keymap-footer` | footer line; `aria_label` = text |

## Shell methods (`keymap_view.rs`)

- `keymap_page(&self, cx) -> AnyElement`: the page; `settings_body` calls it for `SettingsSection::Keymap`.
- `apply_keymap(&mut self, cx)`: reads `keymap.json`, applies it to GPUI (research R4), and stores the rows' inputs and the skipped entries.
- `start_recording(action, cx)`, `stop_recording(cx)`, `record_keystroke(&Keystroke, window, cx)`.
- `set_keymap_binding(action, keys, cx)` and `reset_keymap_binding(action, cx)`: these write the file, apply it and set `written`.
- `toggle_sessions_sidebar(cx)`, `toggle_right_sidebar(cx)`.

## Visual contract

Values come from `SettingsKeymap.dc.html`. Every value is a token in `theme.rs` (FR-007).

| Part | Value |
|---|---|
| scope line | "Editing" `muted` 12, chip "User" 26 high with a `primary` border, then the description |
| toolbar | gap 12; search 300×28, radius 6, `sunken`, border `border`, placeholder `subtle`, icon 14; segments 24 high, padding 10, font 12, `border-strong` outline radius 6, active `selected` + `foreground-bright`, inactive transparent + `muted` |
| base chip | "Base keymap" `muted` 12, chip 26 high, font 12, `foreground-bright` |
| button | 28 high, padding 12, radius 6, 12 weight 500, `elevated`, `border-strong` |
| card | `panel`, `border-strong` 1, radius 8 |
| header | 30 high, padding 14, gap 12, font 12 `muted`, line `border`; columns 270 / rest / 190 / 70 / 52 |
| group row | 26 high, `background`, font 11 weight 600, `muted`, line `border` |
| action row | 30 + 1 line, label `foreground-bright` with ellipsis; recording row `elevated` |
| key cap | ≥20×20, padding 6, radius 4, `elevated`, border `border-strong` with a 2 px bottom, code font 11, `foreground-bright`; caps 4 apart; "then" `muted` 11 between steps |
| recording box | 24 high, padding 10, gap 8, radius 6, `sunken`, border `primary`; 7 px `danger` dot; "Press keys…" then "Esc to cancel" `muted` |
| conflict | 10 after the keys, `warning` 12, "▲ Also “<label>”" |
| Source | Default `muted`, User `primary`, Not set `subtle`, Recording `muted`; font 12 |
| Reset, + Add | chip (20 high, padding 7, radius 4, font 11) |
| footer | `muted` 12 |
