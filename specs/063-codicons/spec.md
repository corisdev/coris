# Feature Specification: Codicons everywhere

**Feature Branch**: `feat/063-codicons` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-22

**Status**: Implemented (the by-hand steps of `quickstart.md` are still to be walked through)

**Input**: User description: switch every icon in the app to VS Code Codicons, per the design change “Icons: VS Code Codicons” (2026-12-21). Today the right sidebar draws Codicons and the rest of the window draws the Lucide icons that come with the component library; the design now uses Codicons on every screen.

**Design reference**: `shoaldev/shoal-design` @ `3f880c2`. Screens: every `screens/*.dc.html` with icons (Main, Tasks, Timeline, Dialogs, CommandPalette, Search, Settings*, NewSession, Notifications, MergeEditor, InteractiveRebase, AgentFlow, AskQuestion, ChatDetails, ContextUsage, McpServers, McpComposer, Checkpoints). Changelog entry “Icons: VS Code Codicons” (2026-12-21); README › Icons; the design repository's `CLAUDE.md`.

**Depends on**: nothing new. Touches every view that draws an icon.

## Clarifications

### Session 2026-12-22

- Q: Which icon replaces each Lucide icon? → A: the one the design screen draws at the same place. Where a place is not drawn, the codicon VS Code uses for the same action (README › Icons). The changelog gives the main pairs (FR-003).
- Q: Do the file and folder icons change? → A: No. They are the Material Icon Theme, as in VS Code's file tree; the design change is about interface icons only.
- Q: What about icons the component library draws by itself (a dialog's close button, a checkbox tick, a select's chevron, a notification's icon, a spinner)? → A: They change too. The rule is “every icon”, and a Lucide shape left inside a dialog would be the one place the two sets mix.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - One icon set in the whole window (Priority: P1)

The user moves from the right sidebar (already Codicons) to the title bar, the sessions sidebar, the chat, the composer, the editor tabs, the status bar and Settings, and every icon has the same style: VS Code's Codicons, 16 px on a 16 grid, in the colour of the text around it.

**Why this priority**: It is the whole change. Today two icon styles sit side by side, with different stroke weights and corner shapes.

**Independent Test**: Take the shot of the main window (Files, Search, Changes) and of the chat with a running turn; put them next to `Main.dc.html`: every icon has the shape the screen draws. A check over the interface code finds no Lucide icon in use.

**Acceptance Scenarios**:

1. **Given** the main window, **When** it renders, **Then** every interface icon (title bar, command center, sessions sidebar, center tabs, chat, composer and its menus, editor and diff toolbars, terminal tabs, status bar, right sidebar) is a Codicon with the shape the design screen draws at that place.
2. **Given** an icon, **When** it renders, **Then** it takes the colour of the text or button around it (normal, muted, hovered, disabled, accent), as the Codicons of the right sidebar do today.
3. **Given** an icon, **When** it renders, **Then** it keeps the size it has today (14 to 18 px, as the screen draws it); only its shape changes.
4. **Given** a busy state (a running turn, a tool call in progress, loading a list), **When** it renders, **Then** the spinner is the `loading` codicon turning, as in VS Code.
5. **Given** Settings, the command palette, New session, the dialogs, the merge editor, interactive rebase and the notifications, **When** they render, **Then** their icons follow the same rule.

---

### User Story 2 - Icons inside built-in controls (Priority: P2)

Dialogs, checkboxes, selects, inputs, notifications and menus that come with the component library draw Codicons too.

**Why this priority**: These are smaller and fewer, but a Lucide × on a dialog next to a Codicon toolbar is exactly the mix the design removes.

**Independent Test**: Open a confirmation dialog, a select (Settings › Appearance), a ticked checkbox and a notification: the close ×, the chevron, the tick and the notification's icon are Codicons (`close`, `chevron-down`, `check`, `info` / `warning` / `error`).

**Acceptance Scenarios**:

1. **Given** a dialog with a close button, **When** it renders, **Then** the button shows `close`.
2. **Given** a checkbox, a select, a clearable input or a menu with a submenu, **When** they render, **Then** the tick, the chevrons and the clear button are `check`, `chevron-down` / `chevron-right` and `close`.
3. **Given** a notification of kind info, warning, error or done, **When** it renders, **Then** its icon is `info`, `warning`, `error` or `check` (the Notifications board keeps `check` for done; Coris draws its own notifications, not the kit's).

---

### User Story 3 - The Commands button keeps its own icon (Priority: P3)

The composer's Commands button (the `/` menu) has no matching codicon; the design redraws its icon, a slash in a rounded square, on the 16 px grid with 1 px lines.

**Independent Test**: The composer's Commands button matches `Main.dc.html`'s drawing.

**Acceptance Scenarios**:

1. **Given** the composer, **When** it renders, **Then** the Commands button shows the design's slash-in-a-square icon, in the button's text colour, the same size as the composer's other icons.

---

### Edge Cases

- An icon the design does not draw anywhere (a state only the app has): it gets the codicon VS Code uses for the same action; the plan lists each such choice.
- An icon whose current Lucide name is used for two different meanings (for example a square as Stop and as an empty checkbox): each place gets the codicon of its meaning (`debug-stop` for Stop).
- Not icons and not changed: the Coris mark, agent logos, the lanes and dots of the Git Graph, the status dots (coloured circles drawn as shapes), and file and folder icons.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Every interface icon the window draws MUST be a Codicon, copied unchanged from the Codicons source (16 × 16 view box, filled with the current colour), except the Commands button (FR-005).
- **FR-002**: Each icon MUST be the codicon the design screen draws at the same place; where the design does not draw that place, the codicon VS Code uses for the same action.
- **FR-003**: At least these pairs MUST hold (design changelog): plus → `add`, × → `close`, pencil → `edit`, undo → `discard`, refresh → `refresh` (`sync` for Synchronize Changes), stop → `debug-stop`, run → `run-all`, bot → `robot`, sparkles → `sparkle`, settings → `settings-gear`, wrench → `tools`, external link → `link-external`, clock → `watch`, history → `history`, user → `account`, upload → `cloud-upload`, fetch → `repo-fetch`, warning / info / error / question → `warning` / `info` / `error` / `question`, spinner → `loading` (turning).
- **FR-004**: Icons drawn by the component library inside its controls (dialogs, checkboxes, selects, inputs, menus, notifications, spinners) MUST be Codicons too.
- **FR-005**: The Commands button MUST draw the design's own icon (slash in a rounded square, 16 px grid, 1 px lines), in the button's colour.
- **FR-006**: Icons MUST keep the size and colour rules they have today; only the shape changes.
- **FR-007**: No Lucide icon MUST remain in the interface code or among the icons bundled for it.
- **FR-008**: File and folder icons (Material Icon Theme), the Coris mark, agent logos and the Git Graph's lanes MUST NOT change.
- **FR-009**: The vendored codicons MUST keep their licence file (CC BY 4.0) and the icons README MUST say where each set comes from and that Codicons are now the only interface set.

### Key Entities

- **Interface icon**: a named codicon drawn in the text colour at a given size; the set the app ships is the codicons it uses, nothing more.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: A search of the interface code for Lucide icon names finds none.
- **SC-002**: Shots of the main window (Files, Search, Changes, chat with a running turn) put next to `Main.dc.html` show the same shape at every icon place the screen draws.
- **SC-003**: Window tests of a dialog, a checkbox, a select and a notification find only codicons drawn.
- **SC-004**: Release size grows by no more than the SVGs added (a few kilobytes); no icon font or other set is added.

## Assumptions

- The codicons are vendored as SVG files the same way as today's right sidebar icons, only the ones the app uses.
- The component library lets the app supply the icons its controls draw; if it does not for some control, the plan names it and how it is covered.
- Promo images and `brand/promo/` exports in the design are out of scope (they still show the previous icons in the design repository too).
