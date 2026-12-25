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

Phases 1 and 2 are built. The rest is the plan of 2026-12-25; reasons are R8 to R17 in [research.md](./research.md), values
and heights in [data-model.md](./data-model.md), ids, keys and texts in [contracts/ui.md](./contracts/ui.md).

**Format**: `[P]` can be done beside the other `[P]` tasks next to it (other files, nothing unfinished needed). Core behavior comes
with its test in the same task; UI tests are window tests. Every task ends with the crate's own tests and Clippy green.

## Phase 3: Setup

- [X] T014 Branch `feat/016-fonts-layout` is made (2026-12-25), and `084` is already in `main` (`43be100`). Before T022, rebase on the newest `main` and see whether an open branch touches `crates/coris_ui/src/`; if one does, settle with the user who goes first

## Phase 4: Foundational (blocks US2 and US3)

**Goal**: the settings exist, and views ask for sizes, heights and fonts that can change. At the defaults nothing moves by a pixel.

**Settings** (`coris_settings`)

- [X] T015 `PixelSize<MIN, MAX>` in `crates/coris_settings/src/lib.rs`, with `FontSize` and `AppearanceSize` as its two uses (`data-model.md`, `PixelSize`); the existing tests of `FontSize` pass unchanged, and new ones clamp and round the second range
- [X] T016 The eight keys in `crates/coris_settings/src/appearance.rs`, as defined in `data-model.md` for `AppearanceSettings.interface_font`, `AppearanceSettings.interface_font_size`, `AppearanceSettings.code_font`, `AppearanceSettings.code_font_size`, `AppearanceSettings.ligatures`, `AppearanceSettings.density`, `AppearanceSettings.chat_width` and `AppearanceSettings.reduce_motion`; the type is no longer `Copy`, so its uses in `crates/coris_ui/src/{editing,theme_picker,appearance_view,syntax,visual}.rs` follow. Tests: defaults; values by hand, where an unknown `density`, `chat_width` or `reduce_motion` is the default and the other settings still apply; a folder and a workspace that set them are ignored
- [X] T017 `FontUse`, `FontRow` and the rules for them in `crates/coris_settings/src/appearance.rs` (`data-model.md`, `FontRow.name`, `FontRow.note`, `FontRow.chosen`): the short menu's rows, the search over installed families, and the font in use (R12). Tests: the order; a font from the full list; one that is not installed, with and without the default font installed; none set on a computer without Inter gives "System UI", ticked, with no "Not installed"
- [X] T018 Fill `editor.font_size`, `terminal.font_size` and `chat.font_size` where no layer sets them, in `merge_layers` of `crates/coris_settings/src/layers.rs` (R11). Tests: 13, 13 and 14 at the defaults; each layer that sets one wins; a layer dropped for a wrong type; `origin` stays `None`

**Drawing** (`coris_ui`)

- [X] T019 Sizes, density and chat width in use, in the thread-local of `crates/coris_ui/src/themes.rs`; `text`, `code`, `line`, `room`, `Dense`, `height` and `chat_width` in `crates/coris_ui/src/theme.rs` (R8, R9, R17). Unit tests: every token unchanged at 13; a 12 px hint is 13 at 14; a 22 px row is 26 at 18, for either font
- [X] T020 `Fonts` in `crates/coris_ui/src/widgets.rs` made from the settings and the installed families: the two fonts in use (R12); the ligature features for code are `theme::ligatures()`, beside the sizes (R14); the names of the families are read once at start and kept, so `apply_theme` never reads them (R13); `Fonts::install` and its callers in `lib.rs` and `visual.rs` follow
- [X] T021 `apply_theme` in `crates/coris_ui/src/lib.rs` puts all of it in use, the component library's `font_size` and `mono_font_size` too; `Shell::recolor` in `crates/coris_ui/src/theme_picker.rs` calls `remeasure()` on chats, side chats, plan tabs, the Git Graph and diffs when a font in use, a size, ligatures, density or chat width changed (R10). Window tests: rows are measured again after a change of size and of font alone; a scrolled chat keeps its place; a theme preview measures nothing again
- [X] T022 As one change, for a commit of its own (ask the user before committing): every `text_size(size(theme::…))`, whatever the token is called (`TEXT_…`, but also `GENERAL_FROM_SIZE`, `SETTINGS_HEADING_SIZE`, `PLAN_TITLE_TEXT` and others), becomes `text(…)`, or `code(…)` where the text is in the code font, also where a parent sets that font, in every file of `crates/coris_ui/src/`; existing tests pass unchanged, and the `grep` of `quickstart.md` finds nothing
- [X] T023 Fixed line heights of text go through `theme::line`, boxes of one line (chips, buttons, menu and tree rows, status bar) through `theme::room`, boxes of two through `theme::room_for_two`, and the Git Graph's text columns through `theme::column`, in `crates/coris_ui/src/`; window test with both sizes at 18: a chip, a menu row, a tree row and a row of Settings hold their text
- [X] T024 The heights of the table in `data-model.md` become `Dense` pairs in `crates/coris_ui/src/theme.rs`; every use the compiler lists asks `theme::height`, sums such as the toast offset in `lib.rs` and the drop zones in `split.rs` and `groups_view.rs` too. Window tests of both densities: tab bar, sessions group, Git Graph row, terminal tabs, the right sidebar's title and icon bar; a tree row stays 22
- [X] T025 [P] Code size and ligatures in `crates/coris_ui/src/{diff_view,results_tab,task_output}.rs`, code size with rows in proportion as in the terminal; window test: a diff's row and its hit testing at code size 18
- [X] T026 [P] Ligatures in the file editor, the merge editor and peek, in `crates/coris_ui/src/{editor,merge_view,peek}.rs`; window test: the feature reaches the editor's text style, and the terminal has it off in both cases
- [X] T027 [P] Code in messages: code blocks at the code size, inline code at 0.9 of it, both with the ligature setting, in `markdown_inline_code` of `crates/coris_ui/src/widgets.rs` and `markdown_style` of `crates/coris_ui/src/chat.rs`

**Checkpoint**: all existing tests pass; writing any of these keys but `chat_width` and `reduce_motion` in `settings.json` changes the window without a restart.

## Phase 5: User Story 2 - Fonts, density and layout (P1)

**Goal**: FONTS and LAYOUT on the page, with their menus and a preview that follows.

**Independent test**: press − and + on both fonts, toggle ligatures, switch density, choose a font from each menu; the chip and the preview follow, and `settings.json` holds the values.

- [X] T028 [US2] The stepper and the segmented control of `crates/coris_ui/src/general_view.rs` made usable by the Appearance page: id, range and what is written are given by the caller; General's tests pass unchanged
- [X] T029 [US2] FONTS and LAYOUT without their four chips, and the line under the heading, in `crates/coris_ui/src/appearance_view.rs` (scenarios 1 to 4). Window tests: rows 44 high, each control writes its key, − at 11 and + at 18 do nothing, both hints of Density
- [X] T030 [US2] The preview follows sizes, fonts, ligatures and density, the path one below the code size, in `crates/coris_ui/src/appearance_view.rs`. Window tests: its text, code, tab bar and edit header after each control (SC-003)
- [X] T031 [US2] The select menu in the new `crates/coris_ui/src/select_menu.rs`: rows with tick, name and note, a row that cannot be picked, place, keys, jump by typing, closing by a click outside, a scroll or another menu (R15, `contracts/ui.md`, Menu). Window tests: each key; Escape gives the focus back to the chip; above the chip when there is no room below; one menu at a time
- [X] T032 [US2] The chips of Chat column width and Reduce motion with their menus in `crates/coris_ui/src/appearance_view.rs` (scenarios 5, 9, 10); `system_motion` in `crates/coris_ui/src/widgets.rs` for "Currently on" and "Currently off" (R16). Tests: a choice is written and closes the menu; no note without a reading; asking leaves the setting as it was
- [X] T033 [US2] The chips of both fonts with the short menu in `crates/coris_ui/src/appearance_view.rs` (scenarios 6, 7), each name in its own font; the `warning` icon and tooltip only for a font the file names. Window tests: a chosen font that is missing; none chosen and Inter missing
- [X] T034 [US2] The names of the installed families read again, and those of one width worked out, on a background thread when the page opens; a font installed meanwhile comes in use; in `crates/coris_ui/src/widgets.rs` (R13). Tests: names that start with "." are left out; the check of `i`, `M` and `0`, one letter missing included
- [X] T035 [US2] "Choose a font…": the list with its search field in `crates/coris_ui/src/select_menu.rs` (scenario 8), filled when T034's result arrives if it opens before. Window tests: opens on the chosen font; search, Enter for the first match, "No matching fonts"; the first Escape goes back, the second closes; the chosen font then stands in the short menu

**Checkpoint**: User Story 2 passes its independent test. Chat width and Reduce motion are saved but do nothing yet, so do not release here.

## Phase 6: User Story 3 - Appearance applies to the whole window (P2)

**Goal**: the last two choices apply, and General's sizes fit in. Scenarios 1 and 2 are built; 3 and 4 come with Phase 4.

**Independent test**: pick Compact and code size 15; lists and tabs shrink to 22 and 30, the editor and terminal use 15, `settings.json` holds the values, and they remain after a restart.

- [X] T036 [P] [US3] Chat width in `crates/coris_ui/src/{chat,composer,new_session,worktree_run}.rs`; the estimates of wrapped lines in `chat.rs` and `plan_card.rs` become functions of width and text size, and a plan is read again when they change (R17). Window test in a window of 1,600: message and message box at 640 and Full width; the plan tab and a Markdown preview keep 960
- [X] T037 [P] [US3] General in `crates/coris_ui/src/general_view.rs`: "From Appearance", and the dot and Reset at User scope for the three sizes (R11). Window tests of scenario 8: a set size stays when Appearance changes; Reset makes it follow
- [X] T038 [US3] Reduce motion: the choice put in use in `apply_theme`, Allow before System, and the system asked again when a window becomes active, in `crates/coris_ui/src/lib.rs`; the still bar in `progress_bar` of `crates/coris_ui/src/widgets.rs` and its caller in `git_panel.rs` (R16). Tests: On, Off, System; On then System with no reading is off; the bar full width at 40% and moving otherwise; a toast and a dialog are at rest in their first frame
- [X] T039 [US3] Window tests over the whole of it in `crates/coris_ui/src/appearance_view.rs`: the independent test above, with the file read again in a new window; two windows follow one change, in the first frame drawn after it (SC-004); a hand edit of the file applies

**Checkpoint**: all scenarios of User Stories 2 and 3 hold.

## Phase 7: Polish

- [X] T040 The `shot` views of `contracts/ui.md` in `crates/coris_ui/src/visual.rs`, and their names in `crates/coris_ui/examples/shot.rs`
- [X] T041 Compare with the design at `8ae08a9` (SC-002) and walk through "By hand" of `specs/016-settings-appearance/quickstart.md`: cut text with both sizes at 11 and at 18, macOS and Linux; write the results at the end of that file, with what could not be checked
- [X] T042 [P] `docs/ARCHITECTURE.md`: "Colour themes" becomes "Appearance", with the rule that views ask `text`, `code`, `height` and `room`, and who wins over General
- [X] T043 [P] `specs/037-workspace-polish/spec.md`: the three size rows follow Appearance until they are set, and the chat width is a setting
- [X] T044 `specs/016-settings-appearance/spec.md`: Status, What is built, FR-001, and the row "FONTS and LAYOUT" of Deviations
- [X] T045 The three gates over the workspace: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`; result noted in `specs/016-settings-appearance/quickstart.md`

## Dependencies

```text
T014 → T015 → T016 → T017, T018
T016 → T019; T017 → T020; T019, T020 → T021 → T022 → T023 → T024 → T025, T026, T027
Phase 4 → T028 → T029 → T030
Phase 4 → T031 → T032; T031 → T033; T033, T034 → T035
Phase 4 → T036, T037, T038;  Phase 5 and T036 to T038 → T039 → Phase 7
```

- US3 needs Phase 4, not the page: T036 to T038 can be tested by writing the settings.
- T022 to T024 touch nearly every view: nothing else in `coris_ui` runs beside them.

**In parallel**: T025, T026, T027 · T036 beside T037 (T038 after them: it shares `lib.rs` with other work) · T042 beside T043.

## Implementation strategy

1. **Phase 4 can be merged alone**, and soon: it changes nothing a user sees at the defaults, and it is the part that collides with other branches.
2. **Smallest useful step**: Phases 4 and 5 up to T030, with sizes, ligatures and density on the page. The chips are not shown before their menus exist.
3. **Release** after Phase 6: only then does every control on the page do something.
