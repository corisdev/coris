# Tasks: Settings, Appearance page

**Input**: [spec.md](./spec.md), [plan.md](./plan.md)

## Phase 1: Themes and the quick picker (US0)

- [x] T001 `appearance` settings with their tests in `crates/coris_settings/src/appearance.rs`; user only
- [x] T002 The 18 palettes, the mapping of tokens and their tests in `crates/coris_ui/src/themes.rs`; the license in `assets/themes/LICENSE`
- [x] T003 `theme::color` and `terminal_palette` from the theme in use in `crates/coris_ui/src/theme.rs`
- [x] T004 `Terminal::set_palette` in `crates/coris_terminal`, with a test in `tests/pty.rs`
- [x] T005 The highlight theme from the theme and the three switches in `crates/coris_ui/src/syntax.rs`
- [x] T006 `apply_theme` for every window and `Shell::recolor` for what keeps a colour: terminals, editors, diffs, merge editor
- [x] T007 The picker, its keys and commands, with window tests, in `crates/coris_ui/src/theme_picker.rs`, `palette.rs`, `keymap_view.rs`
- [x] T008 `@<theme>` and `theme-picker` in `crates/coris_ui/src/visual.rs`; themes looked at by eye
- [x] T009 `docs/ARCHITECTURE.md`, `018` FR-027

## Phase 2: The page (US1)

- [x] T010 Themes hold what the extension defines, the rest derived as in the design, in `crates/coris_ui/src/themes.rs`; one set of bracket colours in `syntax.rs`
- [x] T011 The icon bar's own colour in `crates/coris_ui/src/right_sidebar.rs`
- [x] T012 The page, with window tests, in `crates/coris_ui/src/appearance_view.rs`; the switch shared with `general_view.rs`
- [x] T013 `appearance` in `crates/coris_ui/src/visual.rs`; compared with the design by eye

## Phase 3: Fonts and layout (US2, US3 scenarios 3 to 8)

The menus are drawn (spec, Clarifications, 2026-12-25). Tasks are written with the plan of this phase.
