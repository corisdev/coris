# Feature Specification: Settings, Keymap page

**Feature Branch**: `feat/017-settings-keymap`

**Created**: 2026-12-11

**Status**: Implemented (Parts A and B together, research R1; the visual walk at 1440×900 matched with the `keymap` shot)

**Input**: The Keymap page of Settings: bindings grouped by area with When and Source columns, search by name or by keys, filters for changed bindings and conflicts, recording a new binding, a conflict warning, reset, the base keymap and the `keymap.json` file. Depends on `007-settings` (the Settings tab and navigation); the bindings it lists are used by `008-command-palette`, `010-search`, `011-split-view`, `012-main-window-controls` and others.

**Design reference**: `corisdev/coris-design` @ `c6021cd`; `screens/SettingsKeymap.dc.html` changes only the shared chrome at `ec65498`, and again only the chrome up to `b0b3d17` (menu labels, command center)

**Design sync pending**: `b0b3d17` changes the default bindings, not the page (FR-008a, not built yet)

**Screens**: `screens/SettingsKeymap.dc.html`

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Two parts

- **Part A, interface with sample data**: User Stories 1 and 2. The table, its groups and rows, the filter control (`filter` in the design's `this.state`), the recording row, the conflict warning and the footer, on the sample bindings of `crates/coris_ui/src/sample.rs`. Recording, Reset and "+ Add" change the sample list; nothing is written and no real binding changes.
- **Part B, real data**: User Story 3. The keymap itself, its base keymaps and `~/.config/coris/keymap.json`, is the "keymap" work of M7 in `docs/ARCHITECTURE.md`; reading and writing the file sits with the other user settings of `coris_settings` (M1); the actions and their contexts come from `coris_ui`. Opening `keymap.json` in a tab needs the editor (M2).

## Clarifications

### Session 2026-12-13

- Q: Should the user's keymap file be `keymap.toml`, as drawn, or `keymap.json`, the format of `settings.json`? → A: `~/.config/coris/keymap.json`; the button reads "Open keymap.json" (a deviation from the design).
- Q: Which base keymaps does Coris ship besides "VS Code"? → A: none; "VS Code" is the only base keymap, and its chip opens no menu until the design draws one.
- Q: When two bindings on the same keys are equally specific, which runs? → A: a User binding wins over a Default one; between two User bindings the later one in `keymap.json` wins; the pair still counts as a conflict.
- Q: Should the Default bindings be what Coris binds today or the design's list (FR-008), including actions that do not exist? → A: what Coris binds today, plus three small new actions from the design: Toggle sessions sidebar (Ctrl B), Toggle right sidebar (Ctrl Alt B) and Go to file (Ctrl P, the palette with files); approve and deny stay on the mouse and New session gets no keys (⌘N is Reject hunk, `027`); the differences are listed under Deviations.
- Q: Which actions does the table list? → A: every command a user can run, Save, Close tab, the terminal's and F4 included, in the design's four groups plus EDITOR and TERMINAL; navigation keys inside menus and popups (the composer's up, down, enter, tab, escape) are not listed and cannot be changed.

### Session 2026-12-13 (design `de6c5d2` and `b0b3d17`: quick pick and menu bar)

- Q: Does Ctrl K keep opening the palette? → A: No. The design frees Ctrl K as the first step of chords (Ctrl K Ctrl W close all, Ctrl K U close saved, Ctrl K Shift Enter pin); the palette opens with Ctrl P, Ctrl Shift P and Ctrl R (`008-command-palette`, User Stories 4 to 6). FR-008a.
- Q: Which key does New Session take? → A: Ctrl N, as the File and Session menus show (`035-menu-bar`). In the review of an agent's changes Ctrl N is Reject on the focused change (`030-agent-review`); the review's context is more specific, so it wins there, and the pair is not a conflict.
- Every other key the menu bar names comes with the spec of its action, not with this page: Ctrl L clear conversation (`028-chat-details`), Ctrl Shift ; side chat (`029-side-chat`), Ctrl Y / Ctrl N keep and reject, Ctrl Enter send and follow (`030-agent-review`), Ctrl Alt - / Ctrl Shift - back and forward (`008-command-palette`), the tab chords (`018-editor`).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Find an action and its keys (Priority: P1)

A developer looks up which keys run an action, or which action a key combination runs.

**Why this priority**: Reading the keymap is needed before changing it, and is useful alone.

**Independent Test**: With the sample data, open Keymap, search by name and by keys, and use the filters; the table matches `SettingsKeymap.dc.html`.

**Acceptance Scenarios**:

1. **Given** the Settings tab, **When** the user selects Keymap in the navigation, **Then** the content area shows "Editing" with only the User chip and "These settings belong to you and apply in every workspace.", the heading "Keymap" with "Click a binding to record a new one. Keys are shown for Linux; on macOS Ctrl is ⌘ and Alt is ⌥.", a toolbar, the table and a footer line.
2. **Given** the toolbar, **When** it renders, **Then** it has a search field 300 wide and 28 high on `sunken` with a `border` outline and a radius of 6 ("Search actions or press keys" in `subtle` with a search icon), an All / Changed · N / Conflicts · N segmented control, and on the right "Base keymap" in `muted` with a dropdown chip ("VS Code ▾") and an "Open keymap.json" button.
3. **Given** the table, **When** it renders, **Then** it is a card on `panel` with a `border-strong` outline and a radius of 8: a 30-high header at 12 in `muted` with Action (270), Keybinding (the rest), When (190), Source (70) and an unnamed column (52); group rows 26 high on `background` with the group in capitals at 11, weight 600, `muted`; and action rows 30 high plus a `border` line.
4. **Given** an action row, **When** it renders, **Then** the action's name is in `foreground-bright`, cut with an ellipsis; each key is a key cap 20 high (at least 20 wide, radius 4, `elevated`, `border-strong` outline with a 2 px bottom edge, code font at 11, `foreground-bright`), 4 apart; a chord shows "then" in `muted` at 11 between its parts; the When context is in the code font in `muted`; the Source reads "Default" in `muted`, "User" in `primary` or "Not set" in `subtle`.
5. **Given** the groups, **When** the table renders, **Then** actions are grouped as GENERAL, SESSIONS AND AGENTS, FILES AND SEARCH, GIT, EDITOR and TERMINAL; navigation keys inside menus and popups are not listed.
6. **Given** text in the search field, **When** the user types, **Then** only actions whose name contains the text remain; **When** the user presses a key combination in the field, **Then** only actions bound to those keys remain.
7. **Given** the filter, **When** the user picks Changed, **Then** only bindings that differ from the base keymap remain; Conflicts keeps only conflicting bindings; All shows every action. The counts in the labels follow the keymap.
8. **Given** the footer, **When** it renders, **Then** it reads "<N> actions · <N> changed from the base keymap · <N> conflict(s). A conflict is two actions on the same keys in overlapping contexts; the more specific "When" wins." in `muted` at 12.

---

### User Story 2 - Record, add and reset a binding (Priority: P1)

The developer changes the keys of an action, sees at once if they clash with another, and can go back to the default.

**Why this priority**: Changing bindings is the purpose of the page.

**Independent Test**: With the sample data, record a binding that clashes, see the warning, reset it; add keys to an action that has none.

**Acceptance Scenarios**:

1. **Given** an action row, **When** the user presses its binding, **Then** the row turns `elevated` and the binding is replaced by a recording box 24 high on `sunken` with a `primary` outline and a radius of 6, holding a 7 `danger` dot, "Press keys…" and "Esc to cancel" in `muted`; Source reads "Recording".
2. **Given** a recording row, **When** the user presses a key combination, or a two-step chord, **Then** it becomes the action's binding and Source reads "User"; **When** the user presses Escape, **Then** recording stops and the binding is unchanged.
3. **Given** an action with no binding, **When** its row renders, **Then** the binding column shows a "+ Add" chip in `muted` and Source reads "Not set"; pressing "+ Add" starts recording.
4. **Given** a binding whose keys are also bound to another action in an overlapping context, **When** the row renders, **Then** "▲ Also "<other action>"" follows the keys, 10 apart, in `warning` at 12, and the binding counts in Conflicts.
5. **Given** a binding the user changed, **When** its row renders, **Then** a "Reset" chip sits in the last column; pressing it restores the base keymap's binding and Source reads "Default".

---

### User Story 3 - The keymap is real (Priority: P2)

Part B. The table lists Coris's actual actions and bindings, changes are saved to `keymap.json`, and the window obeys them at once.

**Why this priority**: Needs the keymap work of M7.

**Independent Test**: Record Ctrl Shift P for "Open command palette"; `~/.config/coris/keymap.json` holds it, the status bar names that file, and Ctrl Shift P opens the palette without a restart; Reset removes it from the file.

**Acceptance Scenarios**:

1. **Given** the table, **When** it renders, **Then** it lists every command a user can run (not the navigation keys of menus and popups), with its binding, context and source resolved from the base keymap and `keymap.json`.
2. **Given** a recorded, added or reset binding, **When** it changes, **Then** only the user's differences from the base keymap are written to `~/.config/coris/keymap.json`, the status bar reads "Saved to ~/.config/coris/keymap.json", and the binding works at once.
3. **Given** the base keymap chip, **When** it renders, **Then** it reads "VS Code", the only base keymap Coris ships, and pressing it opens nothing (the menu waits for the design).
4. **Given** "Open keymap.json", **When** pressed, **Then** the file opens in an editor tab, and changes saved there show in the table.
5. **Given** two bindings on the same keys whose contexts overlap, **When** the keys are pressed, **Then** the binding with the more specific When context runs; when both are equally specific, a User binding wins over a Default one, and between two User bindings the later one in `keymap.json` wins. Either way the pair is listed under Conflicts.
6. **Given** a `keymap.json` that names an unknown action or unreadable keys, **When** it is read, **Then** that entry is skipped, the others apply, and the page shows which entry was skipped.

### Edge Cases

- A key combination the system reserves (it never reaches the window): recording never receives it, and the recording box stays open until another combination or Escape.
- A chord whose first step is also a binding (Ctrl K opens the palette while "Ctrl K then S" stages a file where the changes have focus): in the chord's context the first step waits for the second; elsewhere Ctrl K runs at once.
- Recording the keys an action already has: nothing changes.
- Search by keys on macOS: Ctrl in the table is matched by ⌘, as the page's note says.
- An empty search result: the table shows its groups with no rows and the footer counts still describe the whole keymap.

## Requirements *(mandatory)*

### Functional Requirements

**Part A, interface with sample data**

- **FR-001**: Keymap MUST open from the Settings navigation and show the toolbar, table, groups and footer of `SettingsKeymap.dc.html`, with only the User scope.
- **FR-002**: Search MUST filter by action name as text and by keys when a key combination is pressed; the filter MUST show All, Changed or Conflicts.
- **FR-003**: Recording MUST capture one combination or a two-step chord, and Escape MUST cancel it.
- **FR-004**: Conflicts MUST be marked on the row with the other action's name; changed bindings MUST offer Reset.
- **FR-005**: Keys MUST be shown with Linux names (Ctrl, Alt) on Linux and with ⌘ and ⌥ on macOS.
- **FR-006**: The base keymap chip renders "VS Code", the only base keymap; its menu is not drawn and opens nothing in this feature (see Waiting for design).
- **FR-007**: Colors, sizes and fonts MUST come from `crates/coris_ui/src/theme.rs`; sample content from `crates/coris_ui/src/sample.rs`.

**Part B, real data** (depends on the keymap, M7; `coris_settings`, M1; the editor, M2, for opening the file)

- **FR-008**: The default bindings MUST be the ones Coris binds today (among them Ctrl K open command palette, Ctrl Shift P show all commands, Ctrl , open settings, Ctrl \ split right, Ctrl Shift F find in workspace, Ctrl Shift G show Git Graph, Ctrl Enter commit staged changes with the commit message focused), plus three new actions: Toggle sessions sidebar on Ctrl B, Toggle right sidebar on Ctrl Alt B and Go to file on Ctrl P (the command palette, listing files). New session, approve and deny have no default keys. On Linux each new Ctrl binding also reaches programs in the terminal, as `020-terminal` requires.
- **FR-008a**: (design `b0b3d17`, not built) The defaults MUST drop Ctrl K for the palette and add Ctrl R (Open Recent; ⌃R on macOS, as the design writes it), Ctrl Alt - / Ctrl Shift - on Linux and ⌃- / ⌃⇧- on macOS (Go Back / Go Forward, as in VS Code; ⌥← and ⌥→ move by word on macOS, `008-command-palette` research R18) and Ctrl N (New Session).
- **FR-009**: `keymap.json` MUST hold only the user's differences from the base keymap, and changes MUST apply without a restart.
- **FR-010**: The keymap MUST be user only; no workspace or folder layer changes bindings.
- **FR-011**: Of two bindings on the same keys, the one with the more specific When context MUST run; when equally specific, User beats Default and a later User entry beats an earlier one. Both stay marked as a conflict.

### Key Entities

- **Action**: name, group (one of the six), the contexts it runs in; only commands a user runs, not menu navigation.
- **Binding**: keys (one combination or a two-step chord), When context, source (Default, User, Not set).
- **Base keymap**: a named full set of default bindings; only "VS Code" exists.
- **Conflict**: two bindings on the same keys in overlapping contexts.

## Waiting for design

| Element | Where | Spec once drawn |
|---|---|---|
| Base keymap menu | toolbar | this spec |
| How a skipped `keymap.json` entry is shown | page | this spec |

## Out of scope

Recording chords of more than two steps; macros or bindings that run several actions; per-workspace keymaps; the other Settings pages.

## Deviations from the design

Filled in from the code, the window tests and the `keymap` shot.

| Where | Design | Built | Why |
|---|---|---|---|
| Groups | GENERAL, SESSIONS AND AGENTS, FILES AND SEARCH, GIT | also EDITOR and TERMINAL | Save, Close tab and the terminal's commands are bound today and fit none of the four (clarification 2026-12-13) |
| Default bindings | Ctrl N new session; Ctrl Enter / Ctrl Backspace approve and deny a request | no keys for these | ⌘N is Reject hunk (`027`); approve and deny stay on the mouse (clarification 2026-12-13) |
| Part A sample data | sample bindings in `sample.rs` | the real keymap; tests write a `keymap.json` for the changed and conflicting states | both parts were built together (research R1) |
| When column | phrases such as "session running" | a phrase per key context ("composer focused", "terminal focused", …), empty for the window-wide context | When comes from the real binding's context (contracts/ui.md) |
| Skipped entries | not drawn | one `muted` line per entry under the toolbar, "Skipped entry N: <reason>" | US3.6; the design waits on it (Waiting for design) |
| Key caps on macOS | Ctrl, Alt | ⌘ ⌥ ⌃ ⇧, in GPUI's modifier order | FR-005 |
| Command names | sentence case | title case, with the names of the menu bar and the palette | one name for each command (`084`) |
| Group headings | letter-spacing 0.06em | none | GPUI has no letter-spacing (as in `008`) |
| Status bar | "Saved to ~/.config/boron/keymap.toml" | "Saved to ~/.config/coris/keymap.json" | the old name in the design; the JSON file of Q1 |
| Toolbar, file button and status line | `keymap.toml` | `keymap.json` | settings files are JSON (`007` clarification); one parser and one error report |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: At 1440×900 the header is 30 high, groups 26, rows 31 with their line, key caps 20 and the search field 300×28, matching `SettingsKeymap.dc.html` within 1 px.
- **SC-003**: Window tests show search by name, search by keys, each filter, recording with Escape, a conflict warning and Reset on the sample data.
- **SC-004** (Part B): A recorded binding works within one second without a restart, and Reset leaves no entry for it in `keymap.json`.

## Assumptions

- "Stop agent" on Ctrl B, "Stage file" on "Ctrl K then S", "Switch agent in composer" being recorded, and the counts in the filter labels and footer are sample data that show the states; only the bindings marked "Default" are requirements (FR-008).
- The design's footer says "16 actions" for the sample; the real count is whatever Coris offers.
- A key combination with Ctrl or Alt pressed in the search field searches by keys; plain typing searches by name.
- Changes save at once, as on the other Settings pages.
