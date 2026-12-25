# Implementation Plan: Settings, Appearance page

**Branch**: `feat/016-fonts-layout` | **Date**: 2026-12-25 (themes and the page: 2026-12-23) | **Spec**: [spec.md](./spec.md)

**Design reference**: `shoaldev/shoal-design` @ `8ae08a9`, under `coris/screens/`: `SettingsAppearance.dc.html`,
`SettingsAppearanceStates.dc.html` (part 4), `Menus.dc.html`.

User Stories 0 and 1 are built; their decisions are at the end (R1 to R7). This plan is for User Story 2 and
scenarios 3 to 8 of User Story 3: fonts, density, chat width and reduced motion.

## Summary

- **Settings**: eight more keys in `appearance`. `coris_settings` clamps them, says which rows a font menu has, and
  fills the font sizes of General from them where no layer sets those.
- **Applying**: as the theme does. `apply_theme` puts sizes, density and fonts in use; views ask `theme::text`,
  `theme::code` and `theme::height` where they asked `size`. At the defaults nothing moves by a pixel.
- **The page**: two cards more, and one select menu for its four chips.
- **Motion**: `gpui-base` already reads and follows the system; Coris passes it the choice.

Reasons are in [research.md](./research.md) (R8 to R17), values and heights in [data-model.md](./data-model.md), ids,
keys and texts in [contracts/ui.md](./contracts/ui.md), checks in [quickstart.md](./quickstart.md).

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml`.

**Primary Dependencies**: nothing new. `gpui-kit` 0.13 lists fonts, gives letter widths and has the motion setting. The
palettes are data taken from Binaryify/OneDark-Pro (MIT, `assets/themes/LICENSE`).

**Storage**: `appearance` in `~/.config/coris/settings.json`.

**Testing**: unit tests in `coris_settings`; GPUI window tests for the page, the menu, and what follows it; by eye with
`shot`.

**Target Platform**: macOS and Linux. **Project Type**: desktop app.

**Performance Goals**: a change shows in the next frame (SC-004). Reading 198 families took 345 ms (R13), so it is
never done on the UI thread.

**Constraints**: the picker previews a theme at each key, so a theme alone must not measure lists again (R10).

**Scale/Scope**: about 570 text sizes and 15 heights in `coris_ui`; one new source file.

## Constitution Check

*Checked before research and again after the design: no violation.*

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Values, the rows of the font menus, which font is used and which size wins are in `coris_settings`. Measuring letters needs GPUI and is in `coris_ui`. |
| II. Core logic is tested | yes | Unit tests with each part; the menu, its focus and its keys have window tests. |
| III. Untrusted until the user says | yes | `appearance` is user only; a folder cannot set any of it. |
| IV. No credentials | yes | None involved. |
| V. Protocol types stay inside | yes | None involved. |
| VI. Simplicity | yes | No crate, trait or dependency. `PixelSize` and the menu each have two or more uses now. |

## Project Structure

### Documentation (this feature)

```text
specs/016-settings-appearance/
├── plan.md, research.md, data-model.md, quickstart.md
├── contracts/ui.md
└── tasks.md                                  # phases 3 to 7 are from this plan
```

### Source Code

```text
crates/coris_settings/src/appearance.rs       # the keys, PixelSize's second range, font rows, the font in use
crates/coris_settings/src/{lib,layers}.rs     # PixelSize; General's sizes filled in (R11)
crates/coris_ui/src/theme.rs                  # text, code, line, height, room, chat_width; Dense (R8, R9, R17)
crates/coris_ui/src/themes.rs                 # what is in use, beside the theme
crates/coris_ui/src/widgets.rs                # Fonts from the settings; installed families; the still bar
crates/coris_ui/src/select_menu.rs            # NEW: the menu (R15)
crates/coris_ui/src/appearance_view.rs        # FONTS, LAYOUT, the preview
crates/coris_ui/src/general_view.rs           # "From Appearance", Reset at User scope; stepper and segments shared
crates/coris_ui/src/{lib,editing,theme_picker}.rs         # applying, lists measured again, motion
crates/coris_ui/src/{chat,composer,new_session,worktree_run,plan_card}.rs   # chat width, code in messages
crates/coris_ui/src/{editor,merge_view,diff_view,results_tab,peek}.rs       # code size, ligatures
crates/coris_ui/src/*.rs                      # text sizes and heights, one mechanical change (R8, R9)
crates/coris_ui/src/visual.rs, examples/shot.rs
docs/ARCHITECTURE.md                          # "Colour themes" becomes "Appearance"
specs/037-workspace-polish/spec.md            # the three size rows and their defaults; the chat width
```

**Structure Decision**: the menu is a file of its own because the page has four of them. Everything else goes where its
neighbour already is.

## Order of work

Each step leaves the application working and the gates green.

1. **Settings**, with their tests: keys, font rows, the font in use, General's sizes.
2. **Text sizes**: `text`, `code`, `line`, `room` and the mechanical change, in a commit of its own. The existing tests must
   pass unchanged. Then `apply_theme` puts the sizes in use, and lists are measured again.
3. **Heights**: `Dense`, `height`.
4. **Fonts and ligatures** put in use.
5. **The page without menus**: sizes, ligatures, density, the preview. User Story 2 can be used from here.
6. **The menu**: width and motion first, then fonts, then the installed fonts.
7. **Chat width**, then **motion**.
8. **General**: "From Appearance" and Reset.
9. Documents, the comparison with the design, the check at 11 and 18.

Until step 6 the chips are not shown: one that opens nothing would mislead.

## Risks

| Risk | Handling |
|---|---|
| The mechanical change touches almost every view and collides with any other branch open at the time | Do step 2 soon after `main` moves, in one commit; it can be made again by the same replacement |
| Code font set on a parent, so a text inside is taken for interface text | 63 places name both together; the rest is read one by one, and looked at with the two sizes at 11 and 18 |
| Text cut in a fixed box at 18 px | `room` for boxes of one line; quickstart, step 1 |
| A chat loses its place when measured again | `remeasure` keeps it; a window test with a scrolled chat |
| `apply_theme` runs for each window and each preview | Sizes are compared first; only a change measures again |
| Tests run without the platform's motion setting | `gpui-base` never asks it under test; tests set the preference |

## Changes made to the spec

Agreed on 2026-12-25: Coris ships neither Inter nor JetBrains Mono, so the default font can be missing. With no font chosen
the chip names the font in use and warns of nothing; only a font the settings file names is marked "Not installed"
(Clarifications, Edge Cases).

After `/speckit-analyze`, on the same day: an unknown density, chat width or reduce motion is the default; which pane
headers follow Density; the preview follows the fonts as well (FR-002, SC-003).

## Decisions of User Stories 0 and 1 (built)

`coris_ui` keeps the names of its colours (`theme.rs`); their values are those of the default theme, and
`theme::color` looks up what a name is in the theme in use (`themes.rs`). So no view changes. What keeps a colour
(terminals, syntax colours of diffs, marks of a search, ticks of the merge editor) is told by one method of the shell.

- **R1, tokens as names**: about 1,460 places ask `color(theme::X)`. Turning the constants into fields of
  a theme object would touch them all; mapping the constant's value touches none. Two tokens with the
  same value share a meaning today, so they share a mapped one.
- **R2, one theme for the app, per thread**: GPUI draws on one thread, and `color` has no `cx`. A
  thread-local also keeps tests, each on its own thread, apart.
- **R3, tints**: a token that is an accent mixed into a surface is mixed again into the theme's surface,
  10% for rows as in the design; a neutral one moves by the difference of the two surfaces. Fills under a white label are darkened to 4.5:1.
- **R4, who applies**: a window applies the theme when its own `appearance` changed. Another setting
  changing on disk therefore leaves a preview alone.
- **R5, a table of what is defined**: `themes.rs` holds the keys the extension defines and derives the
  rest by the design's rules, with the design's own numbers as a test. A defined value that hides a
  border, a row or text is derived too, by one contrast check, not by a hand-picked colour.
- **R6, the icon bar**: `activity_bar()` is a function, not a token: in the default theme it equals
  `PANEL`, and equal values share a mapping (R1).
- **R7, the page has no state**: it draws `Shell::appearance` and writes through `write_user_setting`, so
  the picker, the commands, the page and a hand edit of the file cannot disagree. The open menu is the one exception.

## Complexity Tracking

Nothing to justify.
