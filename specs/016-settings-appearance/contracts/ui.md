# Contract: FONTS, LAYOUT and their menus (016)

Layout, colours and labels: `SettingsAppearance.dc.html`, `Menus.dc.html` and part 4 of
`SettingsAppearanceStates.dc.html` @ `8ae08a9`. Here: ids, keys and texts.

## Rows

44 high, in a card. Ids start with `appearance-`.

| Row | Hint | Control | Writes |
|---|---|---|---|
| Interface font | Menus, lists, chat text | chip `ui-font`; `ui-size-decrease`, `ui-size`, `ui-size-increase` | `interface_font`, `interface_font_size` |
| Code font | Editor, terminal, diffs, paths | chip `code-font`; `code-size-…` | `code_font`, `code_font_size` |
| Ligatures in code | Draw -> and != as single glyphs | `ligatures`, with "On" or "Off" | `ligatures` |
| Density | Rows 26 px, tabs 36 px / Rows 22 px, tabs 30 px | `density-0` Comfortable, `density-1` Compact | `density` |
| Chat column width | Maximum width of messages in the center | chip `chat-width` | `chat_width` |
| Reduce motion | Follows the system setting unless changed here | chip `reduce-motion` | `reduce_motion` |

The line under the heading becomes "Theme, code colors, fonts and density. Changes apply immediately; the preview on
the right uses your settings."

Each control writes its key at once with `write_user_setting`. − at 11 and + at 18 are drawn in `subtle` and do nothing.

A font that is not installed: a `warning` icon before the name, and the tooltip "Berkeley Mono is not installed. Using
JetBrains Mono.", naming the font really in use. This is only for a font the settings file names. With none set, the chip names
the font in use, without an icon: "Inter", or "System UI" where Inter is not installed.

## Menu

`select-menu`, rows `select-row-<n>`, 240 wide, rows 28, at most 7 in the list. An open chip has a `primary` border.

| Menu | Rows (note) |
|---|---|
| Interface font | Inter (Default), System UI, line, Choose a font… |
| Code font | JetBrains Mono (Default), Fira Code, Cascadia Code, System monospace, line, Choose a font… |
| Chat column width | 640 px, 760 px, 960 px (Default), Full width |
| Reduce motion | System (Currently on / Currently off / no note), On, Off |

| Key | Short menu | List |
|---|---|---|
| ↑ ↓ | move, past the ends, over rows that cannot be picked | the same |
| Enter | choose | choose the highlighted one; after typing, the first match |
| Escape | close, focus on the chip | back to the short menu |
| letters | jump to the first name that starts so | search, any part of the name, any case |

On a focused chip, Enter, Space and ↓ open the menu. The list opens on the chosen font. Its field says "Search installed
fonts"; with no match, "No matching fonts".

## General

Editor, Terminal and Chat font size: the origin text is "From Appearance" when no layer sets the key. At User scope a set
key has the dot and "Reset" (`general-reset-editor-font`, …).

## `shot` views

`appearance=fonts` (scrolled to FONTS), `=ui-font`, `=code-font`, `=chat-width`, `=reduce-motion` (that menu open), `=list`
(the installed fonts for code), `=missing` (Berkeley Mono), `=compact` (Compact, code 15).
`files:compact` and `chat:compact` draw those views compact.
