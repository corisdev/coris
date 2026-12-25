# Implementation Plan: Settings, Appearance page

**Branch**: `feat/016-settings-appearance` | **Date**: 2026-12-23 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/016-settings-appearance/spec.md`

This plan covers User Stories 0 and 1: the themes, their settings, the quick picker and the page with
THEME, CODE COLORS and PREVIEW. FONTS and LAYOUT (US2) are not planned yet; their menus are drawn since 2026-12-25.

## Summary

`coris_settings` gets a user-only section `appearance`. `coris_ui` keeps the names of its colours
(`theme.rs`); their values become those of the default theme, and `theme::color` looks up what a name
is in the theme in use (`themes.rs`). So no view changes. Everything drawn from `color` follows at the
next frame; what keeps a colour (terminals, syntax colours of diffs, marks of a search, ticks of the
merge editor) is told by one method of the shell.

## Technical Context

**Primary Dependencies**: nothing new. The palettes are data taken from Binaryify/OneDark-Pro (MIT,
`assets/themes/LICENSE`).

**Storage**: `appearance` in `~/.config/coris/settings.json`.

**Testing**: unit tests in `coris_settings::appearance` and `coris_ui::themes` (contrast, surfaces told
apart, the default theme equal to the tokens); GPUI window tests in `theme_picker.rs`,
`appearance_view.rs` and `diff_view.rs`; `crates/coris_terminal/tests/pty.rs` for a new palette. By eye:
`shot -- <folder> <out.png> "<view>@<theme>"`.

**Performance Goals**: a binary search over about 30 pairs per colour asked for; the default theme skips
it.

## Constitution Check

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | The setting and the names are in `coris_settings`; colours are drawing, in `coris_ui`. |
| II. Core logic is tested | yes | See Testing. |
| III. Untrusted until the user says | yes | A folder or workspace cannot choose a theme (`USER_ONLY`). |
| IV. No credentials | yes | None involved. |
| V. Protocol types stay inside | yes | `coris_terminal` takes its own `Palette`. |
| VI. Simplicity | yes | No new crate, trait or dependency; themes are a table in the source, not files to load. |

## Decisions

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
  the picker, the commands, the page and a hand edit of the file cannot disagree.
