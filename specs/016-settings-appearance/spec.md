# Feature Specification: Settings, Appearance page

**Feature Branch**: `feat/016-settings-appearance`

**Created**: 2026-12-11

**Status**: Draft

**Input**: The Appearance page of Settings: three One Dark Pro variants, interface and code font with size, ligatures, density, chat column width, reduce motion, and a preview that follows the settings. Depends on `007-settings` (the Settings tab and navigation); applies to the whole window built in `003-main-shell`.

**Design reference**: `corisdev/coris-design` @ `c6021cd`

**Screens**: `screens/SettingsAppearance.dc.html`

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Two parts

- **Part A, interface with sample data**: User Stories 1 and 2. The theme cards, font sizes, ligatures and density change sample state as the design's `this.state` does (`theme`, `ui`, `code`, `lig`, `dens`), and the preview on the right follows them; the rest of the window does not change and nothing is written.
- **Part B, real data**: User Story 3. Saving to the user layer needs `coris_settings` (M1 in `docs/ARCHITECTURE.md`); applying a theme, fonts and density to the whole window is the "themes" work of M7, in `coris_ui`.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Pick a theme and see it (Priority: P1)

A developer compares the three variants and picks one, seeing the result before leaving the page.

**Why this priority**: The theme is the most visible appearance choice.

**Independent Test**: With the sample data, select each card; the selection mark and the preview's surfaces and name follow as in `SettingsAppearance.dc.html`.

**Acceptance Scenarios**:

1. **Given** the Settings tab, **When** the user selects Appearance in the navigation, **Then** the content area shows "Editing" with only the User chip (selected, `primary` outline) and "These settings belong to you and apply in every workspace.", the heading "Appearance" with "Theme, fonts and density. Changes apply immediately; the preview on the right uses your settings.", a left column and a preview column 380 wide, 24 apart.
2. **Given** THEME, **When** it renders, **Then** three cards 12 apart share the width, each on `panel` with a radius of 8: an 84-high swatch on the variant's background with a sidebar strip on its panel color and short bars in the syntax colors, then a footer with a 14 round mark, the name in `foreground-bright` at 13 and a description in `muted` ("One Dark Pro" · "Default", "Darker" · "Deeper surfaces", "Flat" · "No panel tint").
3. **Given** a card, **When** the user selects it, **Then** its outline and round mark turn `primary` with a 7 `primary` dot inside, and the others return to `border-strong` with no dot.
4. **Given** the selected theme, **When** the preview renders, **Then** its background and its tab bar take the variant's background and panel colors, and its status line names the theme in full ("One Dark Pro", "One Dark Pro Darker", "One Dark Pro Flat").
5. **Given** the Darker and Flat variants, **When** they apply, **Then** Darker uses deeper background and panel colors, and Flat uses the background color for panels too; [NEEDS CLARIFICATION: the design defines only the background and panel colors of Darker (and Flat's panel); do all other tokens (sunken, elevated, selected, borders, text, syntax) stay those of One Dark Pro, or does each variant need its own full palette?]

---

### User Story 2 - Fonts, density and layout (Priority: P1)

The developer sizes text, turns ligatures on or off and chooses how dense lists and tabs are.

**Why this priority**: Readability settings, used by most developers once.

**Independent Test**: With the sample data, press − and + on both fonts, toggle ligatures and switch density; the preview's text, code and row heights follow.

**Acceptance Scenarios**:

1. **Given** FONTS, **When** it renders, **Then** a card with 44-high rows holds "Interface font" ("Menus, lists, chat text") and "Code font" ("Editor, terminal, diffs, paths"), each with a dropdown chip naming the font ("Inter ▾", "JetBrains Mono ▾") and a size control: "−", the size in the code font 34 wide between `border-strong` dividers, and "+", in one `border-strong` outline with a radius of 6.
2. **Given** a size control, **When** the user presses − or +, **Then** the size changes by 1 and stays between 11 and 18; the preview's interface text or code follows, and the file path in the preview's edit header is one size below the code size.
3. **Given** "Ligatures in code" ("Draw -> and != as single glyphs"), **When** the user toggles it, **Then** the preview's code draws or stops drawing ligatures.
4. **Given** LAYOUT, **When** the user picks "Comfortable" or "Compact" for Density, **Then** the hint reads "Rows 26 px, tabs 36 px" or "Rows 22 px, tabs 30 px", and the preview's tab bar and edit header take the tab height (36 or 30).
5. **Given** LAYOUT, **When** it renders, **Then** "Chat column width" ("Maximum width of messages in the center") shows a dropdown chip ("760 px ▾") and "Reduce motion" ("Follows the system setting unless changed here") a dropdown chip ("System ▾").
6. **Given** the preview, **When** it renders, **Then** it is a card with a `border-strong` outline and a radius of 8 showing a Chat tab with an `agent` dot and a `primary` top line, a file tab in `muted`, a user message on `elevated` aligned right, an agent message, an edit card with a `success` check, "Edit", a file path and code on `sunken`, and a status line with a branch and the theme's name.

---

### User Story 3 - Appearance applies to the whole window (Priority: P2)

Part B. The choices are saved for the user and every part of the window follows them at once.

**Why this priority**: Needs the themes work of M7.

**Independent Test**: Pick Compact and code size 15; the sessions list, file tree and tabs shrink to 22 and 30, the editor and terminal use 15, and `~/.config/coris/settings.toml` holds the values; restart and they remain.

**Acceptance Scenarios**:

1. **Given** any change on this page, **When** it is made, **Then** it is saved at once to the user layer, the status bar reads "Saved to ~/.config/coris/settings.toml", and the whole window updates without a restart.
2. **Given** a theme, **When** it applies, **Then** every surface, border, text and syntax color in the window comes from that variant.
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

**Part A, interface with sample data**

- **FR-001**: Appearance MUST open from the Settings navigation and show THEME, FONTS, LAYOUT and PREVIEW as in `SettingsAppearance.dc.html`, with only the User scope.
- **FR-002**: One theme card MUST be selected at a time; the preview MUST follow the theme, both font sizes, ligatures and density.
- **FR-003**: Font sizes MUST stay between 11 and 18.
- **FR-004**: The font, chat width and reduce motion chips render; their menus are not drawn and open nothing in this feature (see Waiting for design).
- **FR-005**: Colors, sizes and fonts MUST come from `crates/coris_ui/src/theme.rs`; sample content from `crates/coris_ui/src/sample.rs`. The Darker variant's background and panel colors are added there as part of a variant, not as new names for the existing tokens.

**Part B, real data** (depends on `coris_settings`, M1; themes, M7)

- **FR-006**: Appearance settings MUST be read and written only in the user layer.
- **FR-007**: Every color, row height, tab height and font in the window MUST come from the resolved appearance settings, so that a change applies everywhere without a restart.

### Key Entities

- **Theme variant**: name, description, a full set of color tokens.
- **Appearance settings**: theme, interface font and size, code font and size, ligatures, density, chat column width, reduce motion.
- **Density**: Comfortable (rows 26, tabs 36) or Compact (rows 22, tabs 30).

## Waiting for design

| Element | Where | Spec once drawn |
|---|---|---|
| Font menus (which fonts are offered) | FONTS | this spec |
| Chat column width menu (which widths) | LAYOUT | this spec |
| Reduce motion menu (which choices) | LAYOUT | this spec |

## Out of scope

Light themes and themes other than the three variants; installing or importing themes; per-workspace appearance; what motion Coris has to reduce (each animation's own spec); the other Settings pages.

## Deviations from the design

To be filled in during implementation.

| Where | Design | Built | Why |
|---|---|---|---|

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: At 1440×900 the theme swatches are 84 high, font rows 44, and the preview 380 wide, matching `SettingsAppearance.dc.html` within 1 px.
- **SC-003**: Window tests show the preview following each theme, size, ligature and density change, and sizes stopping at 11 and 18.
- **SC-004** (Part B): A change applies to the whole window within one frame of being made, and survives a restart.

## Assumptions

- The design's initial values are the defaults: One Dark Pro, Inter 13, JetBrains Mono 13, ligatures on, Comfortable, 760 px, Reduce motion System; they match `theme.rs` today.
- The interface font size changes text only; row and tab heights come from Density.
- The preview's messages, code, file and branch names are sample data.
