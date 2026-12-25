# Research: fonts, density and layout (016, User Stories 2 and 3)

Read in the code at `bf18693`, the design at `8ae08a9`, and `gpui-pre` 0.3.16, `gpui-base` and
`gpui-component` 0.13.0. R1 to R7 are the decisions of the themes and the page, in [plan.md](./plan.md).

## R8. Text sizes: a function beside `color`

**Decision.** `theme::text(token)` gives a text size of the interface and `theme::code(token)` one of code:
the token plus how far the chosen size is from 13. `text_size(size(theme::…))` becomes
`text_size(text(theme::…))`, or `code(…)` where the text is in the code font. Fixed line heights of
text grow with it through `theme::line(height, token)`, or `theme::code_line` for code.

**Why.** The spec wants hints, chips and headings to keep their distance from 13, so it is an addition, not
a factor. About 570 places name a token, most of them `TEXT_…`, a few by the part they are for; the change is mechanical and at 13 it changes no pixel, so
every existing window test checks it.

**Alternatives.** Making `size` itself shift the text tokens, as `color` maps values: 11, 12 and 13 are also
icon sizes and paddings. Scaling the window's rem: sizes here are in pixels, and paddings would grow too.

The values are in a thread-local, for the reasons in R2.

The text inside a Mermaid diagram stays at 13: it is part of a picture that is scaled to its place. It does use the
chosen fonts, and is drawn again when they change.

## R9. Heights: a type for what has two

**Decision.** `Dense(f32, f32)` in `theme.rs`, comfortable and compact. The constants of the spec's table
change from `f32` to `Dense`, and `theme::height(token)` gives the one in use, never less than 26/18 of
the larger font size: 26 at 18, and 22 still holds 15, as the independent test of User Story 3 asks. Fixed boxes of one line that are the same in both densities (chips, menu rows,
tree rows, status bar, buttons) go through `theme::room(height, token)`: the height, or the text shown plus 8.
A box the design gives less than 8 to spare (a badge, a key cap) keeps the room it has, or it would grow at 13.

Seen at 18 while building: boxes of two lines cut both, and the Commit column of the Git Graph wrapped its id. So
`theme::room_for_two(height)` adds what two lines grow by, and `theme::column(width)` widens in proportion. Neither
does anything at 13 or below.

**Why.** A constant of another type makes the compiler list every use. 18 + 8 = 26 is the design's own
example, and at 13 no height changes. The larger font counts because rows mix names and paths.

**Alternatives.** `min_h` alone: GPUI's line is 1.618 of the text, so rows would already grow at 14.

**Which part follows** is in [data-model.md](./data-model.md). Found while mapping: `CARD_ROW_HEIGHT` (32, the rows
of a tool card) is used nowhere; a tool call is drawn as a timeline row. It gets its pair, and changes nothing.

## R10. What keeps a measured height

`uniform_list` measures at each draw. `ListState` keeps what it measured: chats and side chats, plan tabs, the
Git Graph, diffs. **Decision.** `Shell::recolor`, already told of each change, calls `remeasure()` on them when
a font, a size, ligatures, density or chat width changed: each can wrap text elsewhere. Not on a change of theme or of
the three switches for code: the picker previews at each key. `remeasure` keeps the reading position.

## R11. Who wins: General or Appearance

**Decision.** `SettingsStore::merge_layers` fills `editor.font_size` and `terminal.font_size` with the code size,
and `chat.font_size` with the interface size plus 1, where the merged table has none. Every reader keeps reading
the same three fields. General asks `origin`, which is `None` in that case, and shows "From Appearance".

**Why.** One rule in the core crate, tested without a window. At the defaults it gives 13, 13 and 14, as today.

General shows a dot and "Reset" only at workspace and folder scope today. The three rows also get them at User
scope when the user layer has the key; without that, scenario 8 cannot be done from the page.

`FontSize` (8 to 32) becomes `PixelSize<8, 32>`, and the sizes here are `PixelSize<11, 18>`: the second use of
the same clamping and rounding.

## R12. Which font is used

**Decision.** `appearance` keeps the name as chosen; "System UI" and "System monospace" are names Coris gives a
meaning. `coris_settings` decides from the name and the installed families: chosen, else the default, else
the system's. `widgets::Fonts` becomes the result of that, set by `apply_theme`. A name it could not use is not kept
there: the page asks `FontUse::in_use` for it.

Coris ships no font. **On the computer this was written on, Inter is not installed**, so the default itself is
missing. So a font that is not set stays `None`, apart from one set to "Inter": without one, the chip names the font in
use and warns of nothing (spec, Clarifications, 2026-12-25).

## R13. The installed families, and those of one width

**Decision.** `all_font_names()` gives the families; names that start with "." are left out. A family is for
code when `i`, `M` and `0` have the same advance; one without these letters, or that cannot be loaded, is not. The work runs on a
background thread when the Appearance page opens, and the result is kept until the page opens again.

The names alone are needed earlier, to know which font is in use. They are read once at start, as `Fonts::install` does
today, and kept; `apply_theme` never reads them. When the page finds a new list, the fonts in use are worked out again.

**Why.** GPUI has no "fixed pitch" flag to ask. Measured here, debug build, 198 families: 98 ms for the
names, 247 ms for the widths (28 pass), 17 ms for the slowest. Too long for a frame, short enough that the
list is ready before a second click. If it is not, the list shows when it is.

Webdings passes: its symbols are of one width. It is left as is; a list of exceptions would never be complete.

**Alternatives.** Adding `font-kit` or `fontdb` as a direct dependency for its monospace flag: a dependency
for a check of six lines, and fonts often set the flag wrongly.

## R14. Ligatures

**Decision.** Off means `FontFeatures::disable_ligatures()` (`calt` 0) on the code hosts: the file editor and the
merge editor, diffs, result tabs and peek, code blocks and inline code in Markdown, the preview. The terminal
keeps them off always, as built: its cells are a grid.

**Why not on the window**: the feature is inherited, and Inter uses `calt` as well.

The choice is read through `theme::ligatures()`, from the same thread-local as the sizes, as code is drawn in places
that have no `cx`.

## R15. The menu

**Decision.** One entity in a new file, `select_menu.rs`, used by the four chips: rows with a tick, a name and a
note, the highlight, jump by typing, and the list with a search field. It reports a choice; the page writes
it. Which rows it has comes from `coris_settings` (fonts) or is fixed (width, motion).

- The chip's bounds are kept when it is painted. The menu is `anchored` and `attach`ed to them, right edges
  aligned, 4 below the chip, or 4 above it when there is no room. `SwitchAnchor` flips around one point, so it would
  cover the chip.
- It is drawn over the window, as the theme picker is, and not in the left column, which scrolls and clips. Under it
  a backdrop takes clicks, so a click beside the menu only closes it. A scroll closes it and still scrolls.
- Typing goes to the first name that starts with all the letters typed, or with the last one when none does. So it
  needs no time after which the letters are forgotten.
- The menus of General (agent, notifications) stay as they are. They have no keys yet; moving them here is a
  change of its own.

## R16. Reduce motion

**Decision.** `gpui_kit::base::set_reduce_motion_preference` with System, Reduce or Allow. `gpui-base` reads macOS
and follows the desktop portal on Linux; its transitions, the toasts and dialogs of the component library and
the turning icons already obey the flag. No dependency and no `unsafe` of ours.

- **macOS is read once**: `apply_system_reduce_motion` is called again when a window becomes active.
- **From On to System with no reading**, the flag would stay on, and the spec says off. So Allow is set
  first, then System.
- **"Currently on"**: the reading has no getter. Setting Allow then System, and Reduce then System, gives the same
  flag twice when it is known, and two different ones when it is not. Then the choice is put back. All in one
  update, so nothing is drawn between.
- **Progress bar**: ours stops on its first frame, which is outside the bar. With the flag on it is drawn full
  width at 40%.
- **Scrolling**: no list of Coris animates to a place today; there is nothing to change.

## R17. Chat column width

**Decision.** `appearance.chat_width` is 640, 760, 960 or `"full"`; anything else is 960, as an unknown theme is the
default. `theme::chat_width()` gives the length for `max_w`. It is used by messages, the message box (also of a new
session), its queue and notices, and the cards above it.

- **Not followed**: the Markdown preview of a file and the plan tab, which are documents, keep 960.
- **Estimates of wrapped lines** (`COLUMNS` in `chat.rs` and `plan_card.rs`) become functions of width and text size;
  a plan that was read is read again when they change. Full width counts as 960: the real width is not known there.
- **Diagrams** are rasterised for 960 on a thread that does not see the setting, and are never drawn wider.
