# Feature Specification: Settings, Appearance page

**Feature Branch**: `feat/016-settings-appearance`

**Created**: 2026-12-11

**Status**: US0 (themes and the quick picker) and US1 (the page with THEME, CODE COLORS and PREVIEW) built 2026-12-23; US2 and the rest of US3 (fonts, density, layout) not built

**Input**: The Appearance page of Settings: the One Dark Pro themes, how code is coloured, interface and code font with size, ligatures, density, chat column width, reduce motion, and a preview that follows the settings. Depends on `007-settings` (the Settings tab and navigation); applies to the whole window built in `003-main-shell`.

**Design reference**: `corisdev/coris-design` @ `f1d61ac` (page redrawn in `32e1083`, icon bar in `33fe398`)

**Screens**: `screens/SettingsAppearance.dc.html`, `screens/SettingsAppearanceStates.dc.html`; README, "Other themes" and "Code colors"

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Clarifications

### Session 2026-12-23

- Q: Which themes? → A: all 18 palettes of the One Dark Pro extension for VS Code (version 3.20.7), chosen by the user as a colour theme in VS Code, with its `vivid`, `bold` and `italic` switches. The design was redrawn for them the same day.
- Q: Does each theme have its own full palette? → A: yes for surfaces, borders, text, links, buttons, tints and the terminal. The colours of code are the same in every theme, as in the extension; only the switches change them. Brackets are orange, purple and cyan by depth in every theme, as the design says. Comments alone follow the theme, to stay readable on its background. The accents that carry a meaning (agent, added, modified, deleted) are the same everywhere.
- Q: What is the default? → A: "One Dark Pro Mix" with all three switches on: what Coris draws today and what `018` FR-027 asks for.
- Q: What of a colour a theme does not define? → A: it is derived by the rules of the design's README, "Other themes". The same goes for a value that would not work in Coris: a border or selected row of the colour around it, or text too faint to read.
- Q: What does the foundation hold without the page? → A: the settings, the change without a restart, and the quick picker (US0).

## What is built

THEME, CODE COLORS and PREVIEW work on the real settings, so the sample-data step first planned is skipped for them. FONTS and LAYOUT (User Story 2 and scenarios 3 to 6 of User Story 3) are not shown yet: their menus are not drawn, and a control that does nothing would mislead. The editor, terminal and chat font sizes are on the General page (`007`).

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

**Independent Test**: Press − and + on both fonts, toggle ligatures and switch density; the preview's text, code and row heights follow.

**Acceptance Scenarios**:

1. **Given** FONTS, **When** it renders, **Then** a card with 44-high rows holds "Interface font" ("Menus, lists, chat text") and "Code font" ("Editor, terminal, diffs, paths"), each with a dropdown chip naming the font ("Inter ▾", "JetBrains Mono ▾") and a size control: "−", the size in the code font 34 wide between `border-strong` dividers, and "+", in one `border-strong` outline with a radius of 6.
2. **Given** a size control, **When** the user presses − or +, **Then** the size changes by 1 and stays between 11 and 18; the preview's interface text or code follows, and the file path in the preview's edit header is one size below the code size.
3. **Given** "Ligatures in code" ("Draw -> and != as single glyphs"), **When** the user toggles it, **Then** the preview's code draws or stops drawing ligatures.
4. **Given** LAYOUT, **When** the user picks "Comfortable" or "Compact" for Density, **Then** the hint reads "Rows 26 px, tabs 36 px" or "Rows 22 px, tabs 30 px", and the preview's tab bar and edit header take the tab height (36 or 30).
5. **Given** LAYOUT, **When** it renders, **Then** "Chat column width" ("Maximum width of messages in the center") shows a dropdown chip ("760 px ▾") and "Reduce motion" ("Follows the system setting unless changed here") a dropdown chip ("System ▾").

---

### User Story 3 - Appearance applies to the whole window (Priority: P2)

The choices are saved for the user and every part of the window follows them at once.

**Why this priority**: Scenarios 1 and 2 are built; the others need User Story 2.

**Independent Test**: Pick Compact and code size 15; the sessions list, file tree and tabs shrink to 22 and 30, the editor and terminal use 15, and `~/.config/coris/settings.json` holds the values; restart and they remain.

**Acceptance Scenarios**:

1. **Given** any change on this page, **When** it is made, **Then** it is saved at once to the user layer, the status bar reads "Saved to ~/.config/coris/settings.json", and the whole window updates without a restart.
2. **Given** a theme, **When** it applies, **Then** every surface, border and text in the window comes from it.
3. **Given** Density, **When** it applies, **Then** list rows use 26 or 22 and tab bars 36 or 30 everywhere.
4. **Given** the interface and code fonts and sizes, **When** they apply, **Then** menus, lists and chat use the interface font and size, and the editor, terminal, diffs and paths use the code font and size.
5. **Given** a chat column width, **When** it applies, **Then** chat messages in the center are no wider than it.
6. **Given** Reduce motion, **When** it is "System", **Then** Coris follows the system's reduce motion setting; when set otherwise, it follows that.

### Edge Cases

- A chosen font that is not installed: the window uses the fallback fonts of `theme.rs` and the chip still names the chosen font.
- A size already at 11 or 18: − or + does nothing.
- A settings file with a size out of range: it is clamped to 11–18 when read.
- A workspace or folder layer that sets appearance values by hand: they are ignored; appearance belongs to the user only.

## Requirements *(mandatory)*

### Functional Requirements

**Themes and the quick picker** (US0)

- **FR-008**: `appearance.theme` (one of the 18 names), `appearance.vivid`, `appearance.bold` and `appearance.italic` MUST be read from the user layer only and apply without a restart.
- **FR-009**: Every color drawn, those kept by open editors, diffs and terminals included, MUST be the theme's. Text, secondary text and links MUST read at 4.5:1 or better on the background and on panels, and the label of a filled button at 4.5:1; where the extension's own value does not, or leaves a border or a selected row unseen, Coris uses a near one.
- **FR-010**: Moving through the picker MUST NOT write; only a choice does.

**The page**

- **FR-001**: Appearance MUST open from the Settings navigation and show THEME, CODE COLORS, FONTS, LAYOUT and PREVIEW as in `SettingsAppearance.dc.html`, with only the User scope. FONTS and LAYOUT follow with User Story 2.
- **FR-002**: One theme MUST be selected at a time over the cards and chips together; the preview MUST follow the theme, the three switches, both font sizes, ligatures and density.
- **FR-003**: Font sizes MUST stay between 11 and 18.
- **FR-004**: The font, chat width and reduce motion chips render; their menus are not drawn and open nothing in this feature (see Waiting for design); until then the sections that hold them are not shown.
- **FR-005**: Colors, sizes and fonts MUST come from `crates/coris_ui/src/theme.rs` and the theme in use; a swatch draws its theme's own colours, from `themes.rs`.

**Saving and applying**

- **FR-006**: Appearance settings MUST be read and written only in the user layer.
- **FR-007**: Every color, row height, tab height and font in the window MUST come from the resolved appearance settings, so that a change applies everywhere without a restart.

### Key Entities

- **Theme**: its VS Code name and a full set of colours, defined or derived.
- **Appearance settings**: theme, vivid, bold, italic, interface font and size, code font and size, ligatures, density, chat column width, reduce motion.
- **Density**: Comfortable (rows 26, tabs 36) or Compact (rows 22, tabs 30).

## Waiting for design

| Element | Where | Spec once drawn |
|---|---|---|
| Font menus (which fonts are offered) | FONTS | this spec |
| Chat column width menu (which widths) | LAYOUT | this spec |
| Reduce motion menu (which choices) | LAYOUT | this spec |

## Out of scope

Light themes and themes other than the 18 (Clarifications); changing single colors of a theme; installing or importing themes; per-workspace appearance; what motion Coris has to reduce (each animation's own spec); the other Settings pages.

## Deviations from the design

| Where | Design | Built | Why |
|---|---|---|---|
| Default | One Dark Pro, Vivid and Bold off; its card reads "Default", Mix "Darker icon bar" | One Dark Pro Mix, all three on; Mix reads "Default", One Dark Pro "Lighter icon bar" | The user asked for the colours of their VS Code (`018` FR-027). |
| FONTS and LAYOUT | Drawn | Not shown; the heading's line does not name them | Their menus are not drawn (What is built). |
| Values that hide something | "If the theme defines the key, use it" | Derived when a border, a selected row or text would not show | FR-009. In Ocean a border is the background's own colour. |
| Keys not used | - | Retro's green titles and outlines and cyan ignored files, Gnome's blue selected row, the hover of Ayu and Just Black | Here those keys also colour every title, outline or row. |
| Bracket colours with Vivid | Follow the switch | The same with Vivid on or off | As in the extension. |
| Quick picker | Not drawn | A list as VS Code's, in the look of the branch picker | US0 |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: At 1440×900 the theme swatches are 48 high, font rows 44, and the preview 380 wide, matching `SettingsAppearance.dc.html` within 1 px.
- **SC-003**: Window tests show the preview following each theme, size, ligature and density change, and sizes stopping at 11 and 18.
- **SC-004**: A change applies to the whole window within one frame of being made, and survives a restart.

## Assumptions

- The design's initial values are the defaults, but for the theme and code colors (Deviations): Inter 13, JetBrains Mono 13, ligatures on, Comfortable, 760 px, Reduce motion System; they match `theme.rs` today.
- The interface font size changes text only; row and tab heights come from Density.
- The preview's messages, code, file and branch names are sample data.
