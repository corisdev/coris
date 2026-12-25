# Data model: fonts, density and layout (016)

## `appearance` in the user's `settings.json`

User only, as the theme (`USER_ONLY`). Values in other layers are ignored.

| Key | Values | Default | Read by hand |
|---|---|---|---|
| `interface_font` | a family name, or `System UI` | not set: Inter, else System UI | kept as written, installed or not |
| `interface_font_size` | 11 to 18 | 13 | clamped, a fraction rounded |
| `code_font` | a family name, or `System monospace` | not set: JetBrains Mono, else System monospace | as above |
| `code_font_size` | 11 to 18 | 13 | clamped, a fraction rounded |
| `ligatures` | `true`, `false` | `true` | |
| `density` | `comfortable`, `compact` | `comfortable` | anything else is the default |
| `chat_width` | `640`, `760`, `960`, `"full"` | `960` | anything else is 960 |
| `reduce_motion` | `system`, `on`, `off` | `system` | anything else is the default |

A value that is not one of a list never costs the user the rest of the file, as with an unknown theme.

Both fonts are `Option<String>`: only a name in the file can be "Not installed".

`AppearanceSettings` holds names now, so it is `Clone` and no longer `Copy`.

## `coris_settings`

| Type | Holds | Rules |
|---|---|---|
| `PixelSize<MIN, MAX>` | a size in pixels | clamps and rounds; `FontSize` is `PixelSize<8, 32>`, `AppearanceSize` is `PixelSize<11, 18>` |
| `Density`, `ChatWidth`, `ReduceMotion` | the choices above | |
| `FontUse` | `Interface` or `Code` | gives the default, the system's name and the suggested names |
| `FontRow` | `name`, `note: None / Default / NotInstalled`, `chosen` | a row of a font menu; `NotInstalled` cannot be picked |

Sizes of General, where no layer sets them: editor and terminal = code size; chat = interface size + 1.

Rows of the short menu, in order: the default, the other suggested names, the system's name, then the chosen
font when it is none of these. Names that are not installed are left out, but for one
the file names. The system's name is always there. With no font set, the row of the font in use is ticked.

## `coris_ui`, in memory

| State | Where | Life |
|---|---|---|
| sizes, density, chat width, ligatures in use | `Metrics`, in the thread-local beside the theme (`themes.rs`) | set by `apply_theme` |
| fonts in use | `widgets::Fonts`, a global | set by `apply_theme` |
| a font that is not installed | not kept: `FontUse::in_use` tells it where it is shown | |
| names of the installed families | a global | read at start, as today; again in the background when the page opens |
| those of one width | the same global | worked out in the background when the page opens |
| the open menu | `Shell`, at most one | until a choice, Escape, a click outside, a scroll, another menu, or leaving the page |

The menu: `Short` → "Choose a font…" → `List` → Escape → `Short` → Escape → closed, focus on the chip.

## Heights

`Dense` pairs, comfortable and compact:

| Token | Pair | Also takes it |
|---|---|---|
| `TAB_BAR_HEIGHT` | 36, 30 | title of the sessions sidebar; the drop zones under a tab bar |
| `DIFF_HEADER_HEIGHT` | 36, 30 | headers of a review and of comments |
| `SIDE_CHAT_HEADER_HEIGHT` | 36, 30 | it stands in line with the tab bar |
| `ROW_HEIGHT` | 26, 22 | groups of the sessions sidebar, Compare attempts |
| `PROBLEMS_`, `TIMELINE_`, `QUEUE_`, `AGENTS_ROW_HEIGHT` | 26, 22 | |
| `CARD_ROW_HEIGHT` | 32, 26 | not drawn today |
| `GRAPH_ROW_HEIGHT` | 28, 24 | |
| `TERMINAL_TAB_BAR_HEIGHT`, `PANE_HEADER_HEIGHT` | 30, 26 | |
| `SIDEBAR_TITLE_HEIGHT` | 35, 30 | |
| `SIDEBAR_ICON_BAR_HEIGHT` | 36, 30 | where toasts stop above it |

The same in both: everything else. A box of two lines (a row of Settings, a recent folder of the welcome screen)
grows with both through `theme::room_for_two`, and the Date, Author and Commit columns of the Git Graph through
`theme::column`. Close to the table but not in it: rows of the Quick Fix menu, the Context popover
and the language servers panel (menus); `SUBAGENT_PANE_HEADER` (34), `MERGE_PANE_HEADER_HEIGHT` and
`SPLIT_HEADER_HEIGHT` (28).
