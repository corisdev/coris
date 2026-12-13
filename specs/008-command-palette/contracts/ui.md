# UI contract: Command palette

## Actions and keys

| Action | macOS | Linux | Context | Notes |
|---|---|---|---|---|
| `palette::TogglePalette` | `cmd-k` | `ctrl-k` | none | Opens the palette, or closes it when open. On Linux, `ctrl-k` is `NoAction` in `Terminal` (added to `terminals::KEYS_FOR_PROGRAMS`). |
| `palette::OpenCommands` | `cmd-shift-p` | `ctrl-shift-p` | none | Opens the palette with `>` typed, or switches an open palette's query to `>`. On Linux, `NoAction` in `Terminal`. |

Inside the palette, `on_key_down` handles keys: `up` and `down` move the highlight through all groups as one list, without wrapping; `enter` chooses; `escape` closes.

## Element ids (for window tests)

| Id | Element |
|---|---|
| `command-field` | Title bar field; a click opens the palette |
| `palette-backdrop` | Dimmed full-window layer; a click closes |
| `palette` | The 640-wide panel |
| `palette-input` | The query input (focused on open) |
| `palette-esc` | The "Esc" chip |
| `palette-heading-{sessions,files,symbols,commands}` | Group headings, only for non-empty groups |
| `palette-list` | The scrolling result list |
| `palette-row-{n}` | Result rows in display order, starting at 0, labelled with the name; the highlighted row has the `selected` background |
| `palette-kind-{n}`, `palette-detail-{n}` | The kind column and the detail of row `n`, labelled with their text |
| `palette-empty` | The "Nothing matches" line (no results for a non-empty query) |
| `palette-footer` | Footer reading "↑↓ move", "Enter open", "> commands only", "@ symbols only" |

## Shell methods (`coris_ui::palette`)

- `toggle_palette(&mut self, window, cx)` opens (saving focus, starting the file walk) or closes.
- `open_palette_commands(&mut self, window, cx)` opens with `>` typed, or sets an open palette's query to `>`.
- `close_palette(&mut self, window, cx)` drops the palette and restores focus (Escape, backdrop, Ctrl K).
- `choose_palette_item(&mut self, key: ItemKey, window, cx)` closes, gives focus to the shell, records the recent, then selects the session, opens the file, opens the symbol's file at its line, or runs the command's `Shell` method; the item takes the focus it needs.
- `palette_overlay(&self, cx) -> Option<AnyElement>` is rendered last in `Shell::render`, above the branch picker.

## Core API used by the view

From `coris_workspace::palette`: `Query::parse`, `rank`, `recent_order`, `binding_label`, `ItemKey` and its `to_text`/`from_text`. From `StateStore`: `touch_palette_recent`, `palette_recents`. From `coris_project::files`: `list_files`. See [data-model.md](../data-model.md).

## Visual contract (SC-002, at 1440×900)

- **Panel**: 640 wide, top edge 96 from the window top, centered. `panel` background, 1 px `border-strong` outline, radius 10. The backdrop is black at 50%.
- **Input row**: 48 high, 14 horizontal padding, 1 px `border` below. Input text at 15 in `foreground-bright`, with a mono "Esc" chip on the right.
- **Heading**: 11, weight 600, letter-spacing 0.06em, `muted`, padding 10/14/4.
- **Row**: 34 high, gap 10, padding 0/14.
  - Kind column 64 wide, at 11, `muted`.
  - Name in `foreground-bright`.
  - Detail right-aligned, mono at 12, `muted`.
  - The highlighted row has the `selected` background.
- **List**: at most 420 high, then scrolls; the highlighted row stays in view.
- **Footer**: at 12, `muted`, gap 16, padding 8/14, 1 px `border` above.
