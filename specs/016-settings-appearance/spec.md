# Feature Specification: Settings, Appearance page

**Feature Branch**: `feat/016-settings-appearance`

**Created**: 2026-12-11

**Status**: US0 (themes and the quick picker) and US1 (the page with THEME, CODE COLORS and PREVIEW) built 2026-12-23; US2 and the rest of US3 (fonts, density, layout) not built

**Input**: The Appearance page of Settings: the One Dark Pro themes, how code is coloured, interface and code font with size, ligatures, density, chat column width, reduce motion, and a preview that follows the settings. Depends on `007-settings` (the Settings tab and navigation); applies to the whole window built in `003-main-shell`.

**Design reference**: `shoaldev/shoal-design` @ `8ae08a9` (page redrawn in `32e1083`, icon bar in `33fe398`, fonts and layout in `8ae08a9`)

**Screens**: `coris/screens/SettingsAppearance.dc.html`, `coris/screens/SettingsAppearanceStates.dc.html`, `coris/screens/Menus.dc.html`; README, "Other themes" and "Code colors"

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Clarifications

### Session 2026-12-23

- Q: Which themes? → A: all 18 palettes of the One Dark Pro extension for VS Code (version 3.20.7), chosen by the user as a colour theme in VS Code, with its `vivid`, `bold` and `italic` switches. The design was redrawn for them the same day.
- Q: Does each theme have its own full palette? → A: yes for surfaces, borders, text, links, buttons, tints and the terminal. The colours of code are the same in every theme, as in the extension; only the switches change them. Brackets are orange, purple and cyan by depth in every theme, as the design says. Comments alone follow the theme, to stay readable on its background. The accents that carry a meaning (agent, added, modified, deleted) are the same everywhere.
- Q: What is the default? → A: "One Dark Pro Mix" with all three switches on: what Coris draws today and what `018` FR-027 asks for.
- Q: What of a colour a theme does not define? → A: it is derived by the rules of the design's README, "Other themes". The same goes for a value that would not work in Coris: a border or selected row of the colour around it, or text too faint to read.
- Q: What does the foundation hold without the page? → A: the settings, the change without a restart, and the quick picker (US0).

### Session 2026-12-25

- Q: What do the font, chat width and reduce motion chips open? → A: the menus of `Menus.dc.html`, completed in `8ae08a9`.
- Q: What does "Choose a font…" open? → A: a list of the installed fonts in the menu itself, with a search field. Not the system's font picker, which Linux does not have.
- Q: What is the default chat width? → A: 960 px, as built (`037`); the choices are 640, 760, 960 and Full width.
- Q: How do the font sizes here go with those of the General page (`007`)? → A: `editor.font_size`, `terminal.font_size` and `chat.font_size` win where a layer sets them; where none does, they follow this page.
- Q: What if the default font itself is not installed? Coris ships no font. → A: with no font chosen there is no warning: the chip names the font in use, "System UI" or "System monospace". Only a font named in the settings file is marked "Not installed".

## What is built

THEME, CODE COLORS and PREVIEW work on the real settings, so the sample-data step first planned is skipped for them. FONTS and LAYOUT (User Story 2 and scenarios 3 to 8 of User Story 3) are not built yet. Their menus are drawn since 2026-12-25, so nothing in the design holds them back. The editor, terminal and chat font sizes are on the General page (`007`).

## User Scenarios & Testing *(mandatory)*

### User Story 0 - Choose a theme from anywhere (Priority: P1)

The user changes the colour theme as in VS Code: a list that shows each theme on the whole window while they move through it. Not in the design; it follows VS Code's picker and the look of the branch picker.

**Why this priority**: It gives every theme before the page is drawn, and stays the fast way after.

**Independent Test**: Press ⌘K ⌘T, move down, press Escape: the window is as before. Open it again, type "nord", press Enter: the window is Nord and `~/.config/coris/settings.json` says so; restart and it remains.

**Acceptance Scenarios**:

1. **Given** a window, **When** the user presses ⌘K ⌘T (Ctrl K Ctrl T on Linux) or runs "Preferences: Color Theme", **Then** a filter field and the 18 themes show, the saved one highlighted and ticked. In a focused terminal the first key clears the terminal, as before.
2. **Given** the picker, **When** the highlight moves by a key or by filtering, **Then** every window is drawn with that theme, its editors, diffs and terminals too, and nothing is saved.
3. **Given** a preview, **When** the user presses Enter or clicks a theme, **Then** it is saved as `appearance.theme` in the user's settings. **When** they press Escape, click outside or close the window, **Then** the saved theme is back.
4. **Given** the command palette, **When** the user runs "Preferences: Toggle Vivid Code Colors", "Toggle Bold Functions in Code" or "Toggle Italic Comments in Code", **Then** that switch flips in the user's settings and open code follows.
5. **Given** `settings.json` changed by hand, **When** it is saved, **Then** the windows follow without a restart; a change of another setting does not end a preview.
6. **Given** a theme name that is not one of the 18, **When** the file is read, **Then** the default theme is drawn and the other settings still apply.

---

### User Story 1 - Pick a theme and see it (Priority: P1)

A developer compares the themes and picks one, seeing the result at once on the whole window.

**Why this priority**: The theme is the most visible appearance choice.

**Independent Test**: Select cards and chips; the mark, the window and the preview follow as in `SettingsAppearance.dc.html`, and `settings.json` holds the choice.

**Acceptance Scenarios**:

1. **Given** the Settings tab, **When** the user selects Appearance in the navigation, **Then** the content area shows "Editing" with only the User chip and "These settings belong to you and apply in every workspace.", the heading "Appearance" with a line saying that changes apply immediately, a left column that scrolls and a preview column 380 wide, 24 apart.
2. **Given** THEME, **When** it renders, **Then** the five One Dark Pro themes are cards 8 apart that share the width and wrap below 96: a 48-high swatch in the theme's own colours (icon bar, sidebar, editor, short bars for text) over a footer with a short name in `foreground-bright` and a hint in `muted`. The 13 others are chips 22 high below, in the order of the design, each with a 24 × 16 swatch and its name.
3. **Given** a card or a chip, **When** the user selects it, **Then** it alone has a 2 px `primary` outline, the `selected` fill and a round check on its swatch; nothing moves. The theme is saved as `appearance.theme` and every window is drawn with it.
4. **Given** CODE COLORS, **When** the user flips "Vivid colors", "Bold" or "Italic", **Then** `appearance.vivid`, `bold` or `italic` is saved, "On" or "Off" follows, and open code and the preview change.
5. **Given** the preview, **When** it renders, **Then** it is a card with a Chat tab (`agent` dot, `primary` top line), a file tab in `muted`, a user message on `elevated` aligned right, an agent message, an edit card with code on `sunken` in the colours and size of the editor, and a status line with a branch and the theme's full name.

---

### User Story 2 - Fonts, density and layout (Priority: P1)

The developer sizes text, turns ligatures on or off and chooses how dense lists and tabs are.

**Why this priority**: Readability settings, used by most developers once.

**Independent Test**: Press − and + on both fonts, toggle ligatures and switch density; the preview's text, code and row heights follow. Choose another font from each menu; the chip and the preview follow.

**Acceptance Scenarios**:

1. **Given** FONTS, **When** it renders, **Then** a card with 44-high rows holds "Interface font" ("Menus, lists, chat text") and "Code font" ("Editor, terminal, diffs, paths"), each with a dropdown chip naming the font ("Inter ▾", "JetBrains Mono ▾") and a size control: "−", the size in the code font 34 wide between `border-strong` dividers, and "+", in one `border-strong` outline with a radius of 6.
2. **Given** a size control, **When** the user presses − or +, **Then** the size changes by 1 and stays between 11 and 18; the preview's interface text or code follows, and the file path in the preview's edit header is one size below the code size.
3. **Given** "Ligatures in code" ("Draw -> and != as single glyphs"), **When** the user toggles it, **Then** the preview's code draws or stops drawing ligatures.
4. **Given** LAYOUT, **When** the user picks "Comfortable" or "Compact" for Density, **Then** the hint reads "Rows 26 px, tabs 36 px" or "Rows 22 px, tabs 30 px", and the preview's tab bar and edit header take the tab height (36 or 30).
5. **Given** LAYOUT, **When** it renders, **Then** "Chat column width" ("Maximum width of messages in the center") shows a dropdown chip ("960 px ▾") and "Reduce motion" ("Follows the system setting unless changed here") a dropdown chip ("System ▾").
6. **Given** one of the four chips, **When** the user opens it, **Then** the select menu of `Menus.dc.html` shows with the current value ticked: below the chip, right edges aligned, above it when there is no room below. Arrow keys move, Enter chooses, Escape closes and returns focus to the chip, typing jumps to the first match. A choice applies at once and closes the menu; one menu is open at a time.
7. **Given** the Interface font menu, **When** it shows, **Then** it lists "Inter" ("Default") and "System UI"; the Code font menu lists "JetBrains Mono" ("Default"), "Fira Code", "Cascadia Code" and "System monospace". Fonts that are not installed are left out, each name is drawn in its own font, a font chosen from the full list stays under the others, and "Choose a font…" is last, after a line.
8. **Given** "Choose a font…", **When** the user picks it, **Then** the menu turns into the installed families by name, at most 7 rows before it scrolls, with "Search installed fonts" focused at the top. The code list holds only families whose letters all have one width. The search matches any part of a name; Enter takes the first match; "No matching fonts" shows when there is none. Escape returns to the short menu, a second Escape closes it.
9. **Given** the Chat column width menu, **When** it shows, **Then** it lists "640 px", "760 px", "960 px" ("Default") and "Full width".
10. **Given** the Reduce motion menu, **When** it shows, **Then** it lists "System", "On" and "Off", and "System" carries "Currently on" or "Currently off" as the system reports; with no note when the system does not report it.

---

### User Story 3 - Appearance applies to the whole window (Priority: P2)

The choices are saved for the user and every part of the window follows them at once.

**Why this priority**: Scenarios 1 and 2 are built; the others need User Story 2.

**Independent Test**: Pick Compact and code size 15; lists and tabs shrink to 22 and 30, the editor and terminal use 15, and `~/.config/coris/settings.json` holds the values; restart and they remain.

**Acceptance Scenarios**:

1. **Given** any change on this page, **When** it is made, **Then** it is saved at once to the user layer, the status bar reads "Saved to ~/.config/coris/settings.json", and the whole window updates without a restart.
2. **Given** a theme, **When** it applies, **Then** every surface, border and text in the window comes from it.
3. **Given** Density, **When** it applies, **Then** heights follow the table under Density (Key Entities) everywhere, and text sizes do not change. A row is never lower than its text needs.
4. **Given** the interface and code fonts and sizes, **When** they apply, **Then** menus, lists and chat use the interface font and size, and the editor, terminal, diffs and paths use the code font and size. Chat text is 1 px larger than the interface size and the message box 1 px larger again; hints, chips and headings keep their distance from 13.
5. **Given** a chat column width, **When** it applies, **Then** messages and the message box in the center are no wider than it; "Full width" keeps only the side padding.
6. **Given** Reduce motion, **When** it is "System", **Then** Coris follows the system's reduce motion setting; when set otherwise, it follows that. A system that does not report the setting counts as off.
7. **Given** reduced motion, **When** something would move, **Then** it stands still: a spinner is a still ring, a progress bar a still bar over the full width at 40%, scrolling jumps to its place, panels and toasts appear and go without sliding or fading. The text cursor, the terminal and text as it arrives from the agent do not change.
8. **Given** a font size set on the General page, **When** the size here changes, **Then** that text keeps its own size. **When** it is reset there, **Then** it follows this page, and its row shows that size with "From Appearance".

### Edge Cases

- A chosen font that is not installed: the setting is kept and the window uses the default font. The chip still names the chosen font, with a `warning` icon and the tooltip "Berkeley Mono is not installed. Using JetBrains Mono."; the menu shows it ticked, disabled, with "Not installed".
- No font is chosen and the default one is not installed: the window uses the system's font, the chip reads "System UI" (or "System monospace" for code) without a warning, and the menu shows that row ticked and leaves the default out.
- A font named in the settings is not installed, and the default one is not either: as for a chosen font that is not installed, and the tooltip names the system's font: "Berkeley Mono is not installed. Using System monospace."
- A size already at 11 or 18: − or + does nothing.
- A settings file with a size out of range: it is clamped to 11–18 when read. The sizes of the General page keep their own range, 8–32.
- A density, chat width or reduce motion that is not one of the choices: the default is used, and the other settings still apply.
- A workspace or folder layer that sets appearance values by hand: they are ignored; appearance belongs to the user only.

## Requirements *(mandatory)*

### Functional Requirements

**Themes and the quick picker** (US0)

- **FR-008**: `appearance.theme` (one of the 18 names), `appearance.vivid`, `appearance.bold` and `appearance.italic` MUST be read from the user layer only and apply without a restart.
- **FR-009**: Every color drawn, those kept by open editors, diffs and terminals included, MUST be the theme's. Text, secondary text and links MUST read at 4.5:1 or better on the background and on panels, and the label of a filled button at 4.5:1; where the extension's own value does not, or leaves a border or a selected row unseen, Coris uses a near one.
- **FR-010**: Moving through the picker MUST NOT write; only a choice does.

**The page**

- **FR-001**: Appearance MUST open from the Settings navigation and show THEME, CODE COLORS, FONTS, LAYOUT and PREVIEW as in `SettingsAppearance.dc.html`, with only the User scope. FONTS and LAYOUT follow with User Story 2; until then they are not shown.
- **FR-002**: One theme MUST be selected at a time over the cards and chips together; the preview MUST follow the theme, the three switches, both fonts and their sizes, ligatures and density.
- **FR-003**: Font sizes MUST stay between 11 and 18.
- **FR-004**: The font, chat width and reduce motion chips MUST open their menus as in `Menus.dc.html` (User Story 2, scenarios 6 to 10). Fonts MUST be chosen inside Coris, the same way on macOS and Linux.
- **FR-005**: Colors, sizes and fonts MUST come from `crates/coris_ui/src/theme.rs` and the theme in use; a swatch draws its theme's own colours, from `themes.rs`.

**Saving and applying**

- **FR-006**: Appearance settings MUST be read and written only in the user layer.
- **FR-007**: Every color, row height, tab height and font in the window MUST come from the resolved appearance settings, so that a change applies everywhere without a restart.

### Key Entities

- **Theme**: its VS Code name and a full set of colours, defined or derived.
- **Appearance settings**: theme, vivid, bold, italic, interface font and size, code font and size, ligatures, density, chat column width, reduce motion.
- **Density**: Comfortable or Compact, with these heights:

| Part | Comfortable | Compact |
|---|---|---|
| Tab bar; edit header of a change | 36 | 30 |
| Rows of lists: agents, problems, timeline, queue | 26 | 22 |
| Rows of a tool card | 32 | 26 |
| Git Graph rows | 28 | 24 |
| Terminal tabs; headers of the two panes of a split | 30 | 26 |
| Title of the right sidebar; its icon bar | 35; 36 | 30; 30 |
| Tree rows of the right sidebar | 22 | 22 |
| Title bar, status bar, menus, settings; headers of a subagent's pane, the merge editor and a side-by-side diff | as built | the same |

## Out of scope

Light themes and themes other than the 18 (Clarifications); changing single colors of a theme; installing or importing themes; per-workspace appearance; the other Settings pages, but for the font sizes of General (User Story 3, scenario 8).

## Deviations from the design

| Where | Design | Built | Why |
|---|---|---|---|
| Default | One Dark Pro, Vivid and Bold off; its card reads "Default", Mix "Darker icon bar" | One Dark Pro Mix, all three on; Mix reads "Default", One Dark Pro "Lighter icon bar" | The user asked for the colours of their VS Code (`018` FR-027). |
| FONTS and LAYOUT | Drawn | Not shown; the heading's line does not name them | Not built yet (What is built). |
| Values that hide something | "If the theme defines the key, use it" | Derived when a border, a selected row or text would not show | FR-009. In Ocean a border is the background's own colour. |
| Keys not used | - | Retro's green titles and outlines and cyan ignored files, Gnome's blue selected row, the hover of Ayu and Just Black | Here those keys also colour every title, outline or row. |
| Bracket colours with Vivid | Follow the switch | The same with Vivid on or off | As in the extension. |
| Quick picker | Not drawn | A list as VS Code's, in the look of the branch picker | US0 |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: At 1440×900 the theme swatches are 48 high, font rows 44, and the preview 380 wide, matching `SettingsAppearance.dc.html` within 1 px.
- **SC-003**: Window tests show the preview following each theme, font, size, ligature and density change, and sizes stopping at 11 and 18.
- **SC-004**: A change applies to the whole window within one frame of being made, and survives a restart.

## Assumptions

- The design's initial values are the defaults, but for the theme and code colors (Deviations): Inter 13, JetBrains Mono 13, ligatures on, Comfortable, 960 px, Reduce motion System; they match `theme.rs` today.
- The interface font size changes text only; row and tab heights come from Density, and grow only when the text would not fit.
- The preview's messages, code, file and branch names are sample data.
