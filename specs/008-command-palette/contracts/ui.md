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

---

# Part C: quick pick and command center (design `de6c5d2`, `b0b3d17`)

This replaces the Part A rows above where they conflict: Ctrl K, the backdrop, headings, kind columns and the 640 panel are gone.

## Actions and keys

| Action | macOS | Linux | Context | Notes |
|---|---|---|---|---|
| `palette::GoToFile` | `cmd-p` | `ctrl-p` | none | Opens Files mode, or switches the open quick pick to it. |
| `palette::OpenCommands` | `cmd-shift-p` | `ctrl-shift-p` | none | Opens on `>`, or switches to it. |
| `palette::OpenRecent` | `ctrl-r` | `ctrl-r` | none | Opens Recent mode, or switches to it. `NoAction` in `Terminal` on both platforms. |
| `palette::GoToSymbolInEditor` | `cmd-shift-o` | `ctrl-shift-o` | none | Opens on `@`. On Linux, `NoAction` in `Terminal`. |
| `palette::GoBack` | `ctrl--` | `ctrl-alt--` | none | Goes to the previous live place (R17). On Linux, `NoAction` in `Terminal`. |
| `palette::GoForward` | `ctrl-shift--` | `ctrl-_` | none | Goes to the next live place. GPUI on Linux reports Ctrl Shift - as `ctrl-_`. On Linux, `NoAction` in `Terminal`. |
| `palette::TogglePalette` | — | — | none | Unbound by default; the box click runs it. |

`ctrl-k` / `cmd-k` is no longer bound. On Linux, `ctrl-k` leaves `KEYS_FOR_PROGRAMS`.

Inside the quick pick, `on_key_down` handles:

- `up` and `down`: move through mode rows and items, without wrapping;
- `enter`: choose;
- `secondary-enter` (Ctrl, or ⌘ on macOS) in Recent mode: open in a new window;
- `escape`: close;
- `backspace` on a lone prefix: falls through to the input, which empties it, and Files mode follows.

## Element ids (for window tests)

| Id | Element |
|---|---|
| `nav-back`, `nav-forward` | Command center buttons; their `disabled` state matches `can_back` and `can_forward` |
| `command-center` | The 420 box, labelled with the workspace name; a click opens Files mode |
| `quick-pick-dismiss` | Transparent full-window layer; a click closes |
| `quick-pick` | The 600-wide panel |
| `quick-pick-input` | The input (focused on open) |
| `quick-pick-mode-{n}` | Mode rows, starting at 0, labelled with their name |
| `quick-pick-row-{n}` | Item rows in display order after the mode rows, labelled with the name; the highlighted row has the `selected` background |
| `quick-pick-detail-{n}`, `quick-pick-tag-{n}` | The detail and tag of row `n` |
| `quick-pick-remove-{n}` | × on Recent row `n` |
| `quick-pick-empty` | "No matching results" |
| `quick-pick-footer-{files,commands,recent}` | Footer buttons; the active one is `foreground-bright` |

## Shell methods (`coris_ui::palette`)

- `open_quick_pick(mode: Mode, input: &str, window, cx)` opens or switches. It replaces `toggle_palette`, `open_palette_commands` and `open_palette_files`, which become one-line callers.
- `close_palette` is unchanged.
- `choose_palette_item` is unchanged, plus a `nav.visit` for files, symbols and sessions. For a command, it checks `available` first: on `Err(reason)` it warns and returns without closing.
- `search_text(text, window, cx)` closes, shows the Search view and calls `Search::set_query(text)`.
- `open_recent(path, new_window, window, cx)`. In this window it closes, runs `resolve_unsaved` on every dirty doc, then calls `startup::open_path`, `open_workspace`, `touch_recent` and `nav.clear()`. With `new_window` it calls `open_main_window(Boot::open(Some(path)))`.
- `forget_recent_workspace(key, cx)` calls `state.forget_recent` and refreshes the quick pick's list.
- `go_back(window, cx)` and `go_forward(window, cx)` show the place `nav` returns, without recording it.
- `record_place(place)` calls `set_line` with the active editor's `cursor_line`, then `visit`. It is called from `select_doc`, `open_match`, `choose_palette_item` and `select_session`.

## Visual contract (SC-002, at 1440×900; sizes in research R19)

- **Command center**: the buttons and the box centred in the title bar, with gap 2 and 4 before the box. The box is 420 × 26, radius 6, `sunken`, with a `border-strong` outline. It has a 13 search icon in `muted` and the name at 12 in `foreground`.
- **Quick pick**: 600 wide, 4 from the window top, centred. `panel` background, `border-strong` outline, radius 8, shadow 0 10 30 at 45% black, no dimming.
- **Input**: a 28-high box, radius 5, `sunken`, with a `primary` outline, inside 6/6/5 padding. Text at 13; the placeholder in `subtle`.
- **Placeholders**:
  - Files: "Search files and sessions by name".
  - Commands: "Type the name of a command".
  - Recent: "Select to open (hold Ctrl to open in a new window)", where "Ctrl" reads ⌘ on macOS.
- **Row**: 24 high, margin 0 6, padding 0 10, radius 4, gap 8.
  - A 16 icon slot, the name in `foreground-bright` at 13, the detail at 12 in `muted`, and the tag at 11.5 in `muted`.
  - Key caps on the right: 18 high, mono 10.5, `elevated`, with a `border-strong` outline and radius 4.
- **Separator** after the mode rows: 1 `border-strong`, margin 3 0.
- **List**: at most 640 high, then it scrolls.
- **Footer**: padding 5 8, gap 4, at 11.5 in `muted`, with a 1 `border` line above. It has the buttons "Ctrl P files", "Ctrl Shift P commands" and "Ctrl R recent folders and workspaces" as key caps plus a word, then the "Esc" cap on the right.
