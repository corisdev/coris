# Feature Specification: Language servers panel and scrollbars in the top dropdowns

**Feature Branch**: `feat/083-language-servers-panel` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-23

**Status**: Draft

**Input**: User description: "Menu LSP ở bottom bar đã được chuyển vào có design mới, hãy update. Ngoài ra các Dropdown ở Command Center cần hiện scroll nếu dài - với macOS giữ hành vi chỉ hiện khi cuộn, các OS khác dùng đúng OS" (the bottom bar's language server menu has a new design, update it; also, the Command Center's dropdowns must show a scrollbar when they are long: on macOS only while scrolling, on other systems as the system does)

**Design reference**: `shoaldev/shoal-design` @ `f1d61ac`

**Screens**: `screens/Main.dc.html` (the status bar item and the panel; `Tasks` and `Timeline` repeat it), `screens/CommandPalette.dc.html` (the quick pick, whose place and look the panel takes)

**Builds on**: `019-lsp` (the status bar item, switches, trust, server states), `053-lsp-install-prompt` (rows for languages that are not installed), `008-command-palette` (the quick pick), `060-workspace-autosave` (the workspace file)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

The language server menu above the status bar becomes a panel at the top centre of the window. This spec replaces User Story 1, scenarios 10, 11 and 13 to 16 of `019-lsp`, and the submenu of its scenario 7. What starting, stopping, restarting and trusting do stays as `019` says.

In this spec, **top dropdowns** are the lists that open at the top centre, at the Command Center: the quick pick in every mode and step, the branch picker, the theme picker (`016`) and the new language servers panel.

| Left out | Where it goes |
|---|---|
| The status bar item itself (icon, count, spinner, progress text) | Unchanged, `019` User Story 1, scenarios 4 and 5 |
| Settings › Language servers | Unchanged, `019` User Story 9 |
| Scrollbars of other lists (sidebars, Settings, composer popovers, context menus) | Not asked for |
| The References tab, designed the same day | Its own change to `019` and `078` |

## Clarifications

### Session 2026-12-24

- Q: Do folders start expanded? → A: No, collapsed. The workspace file keeps the expanded ones, as `lsp.expanded_folders`; `lsp.collapsed_folders` of an earlier version has no effect.
- Q: In which order are the folders? → A: Those whose servers are on come first, then the others, each part in the workspace's order.
- Q: Does a folder move when it is turned on or off in the open panel? → A: No, only when the panel opens again: no row moves under the pointer, and scroll position and highlight stay (decided while building, to be reviewed).

### Session 2026-12-23 (decided by the author of the spec, to be reviewed)

- Q: A Mac whose system setting shows scroll bars "Always"? → A: The top dropdowns still show theirs only while scrolling, as the request says for macOS.
- Q: Is the branch picker one of the Command Center's dropdowns? → A: Yes; it opens in the same place and is the same kind of list.
- Q: The theme picker of `016`, merged while this was being built? → A: The same; it gets the scrollbar and takes part in one dropdown at a time.
- Q: The arrow keys are needed both in the search text and on the rows? → A: ↑ and ↓ move between the search field and the rows. ← and → fold only while a folder row is highlighted; in the field they move the caret.
- Q: Does the panel close after an action? → A: It stays open for Stop, Start and Restart, so that their effect shows. It closes when the action leads elsewhere: View Logs, Language Server Settings…, Install, or a question such as the trust warning.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See and control language servers in a panel (Priority: P1)

The developer presses the language server item in the status bar. A panel opens at the top centre, where the quick pick opens, with every folder and its servers. They point at `eslint`, press Restart Server on its row, and watch its state change.

**Why this priority**: It is the new design; the other stories about the panel need it.

**Independent Test**: With two folders whose servers run, open the panel, stop and start one server and one folder, and open a log, using only the panel.

**Acceptance Scenarios**:

1. **Given** the status bar's language server item, **When** it is pressed, **Then** a panel 600 wide opens centred, 4 from the top of the window like the quick pick, with the quick pick's background, outline, radius and shadow. No menu opens above the status bar, and the window behind is not dimmed.
2. **Given** the open panel, **When** the user presses Escape, clicks outside it or presses the status bar item, **Then** it closes and the focus returns to where it was.
3. **Given** the panel, **When** it renders, **Then** each available workspace folder has a 28-high row: a chevron, its name (600 weight), its language in `muted`, and at the right a 7 px status dot, its summary ("3 of 4 running · 1 starting", "Stopped", "Not trusted" or "No language server") and a Stop / Start button.
3a. **Given** folders whose servers are on and others, **When** the panel opens, **Then** those that are on come first, each part in the workspace's order. A folder turned on or off keeps its place until the panel opens again.
4. **Given** a folder with servers in different states, **When** its row renders, **Then** its dot shows the most urgent one: red when any failed, else yellow when any is starting or not installed, else green when any runs, else grey.
5. **Given** an expanded folder, **When** it renders, **Then** each of its servers has a 26-high row under it: a status dot, the name, and beside the name its state in `muted`: "Running · 4 min", "Starting…", "Stopped", "Not installed", "Failed: <reason>", or "Idle · starts once the folder is read". A long state ends in an ellipsis.
6. **Given** a server row under the pointer or with the focus, **When** it renders, **Then** three icon buttons with tooltips show at its right: View Logs, Restart Server, and Stop Server (Start Server when it is not running or starting). Other rows show none, and no submenu exists.
7. **Given** any of those buttons or a folder's Stop / Start, **When** pressed, **Then** it does what `019` says, trust warning included, and the row follows the new state while the panel stays open. Pressing a button never folds the folder.
8. **Given** View Logs, Language Server Settings…, Install, or an action that must ask or notify first, **When** pressed, **Then** the panel closes and the log, page, offer or question shows.
9. **Given** the footer, **When** it renders, **Then** it has Restart All Servers, Stop All Servers and Language Server Settings… in a row, and an Esc key cap at the right. The first two act on every folder of the workspace, also while a search hides some.
10. **Given** a folder with files of a known language whose server is not installed, **When** it is expanded, **Then** the row of `053` FR-011 is under it, with its text and Install or Settings.
11. **Given** the panel, the quick pick, the branch picker or the theme picker, **When** one opens while another is open, **Then** the earlier one closes; two are never shown together.

---

### User Story 2 - A scrollbar in long top dropdowns (Priority: P1)

The developer opens the quick pick in a large project. The list goes on past its bottom edge, and a scrollbar shows where they are, in the way their system shows scrollbars.

**Why this priority**: Today nothing tells that a list goes on. It is independent of the panel's redesign and was asked for beside it.

**Independent Test**: Open the quick pick with more results than fit, on macOS and on Linux with each system setting, scroll, and compare with the scenarios.

**Acceptance Scenarios**:

1. **Given** a top dropdown whose content fits, **When** it is open, **Then** it shows no scrollbar and leaves no empty strip for one.
2. **Given** macOS and a list longer than its box, **When** it opens, **Then** no scrollbar shows; **When** the list scrolls, by trackpad, wheel or because the highlight moved past the edge, **Then** the scrollbar appears and fades out after the scrolling stops.
3. **Given** another system and a list longer than its box, **When** it is open, **Then** the scrollbar follows that system's setting: hidden until needed where the system hides scrollbars, otherwise as that system shows permanent ones.
4. **Given** a visible scrollbar, **When** the user drags it, **Then** the list follows; the dropdown stays open, no row is chosen and the search field keeps the focus.
5. **Given** a scrolled list, **When** typing changes its content, **Then** the scrollbar's size and position match the new list, and it goes away when the list fits.
6. **Given** any top dropdown, **When** its list scrolls, **Then** the search field and the footer stay in place, and the scrollbar covers neither text nor buttons in a way that prevents reading or pressing them.

---

### User Story 3 - Find a folder in the panel (Priority: P2)

In a workspace of twenty folders the developer opens the panel, types "pay", and sees only `payments` and `payroll`, with "pay" marked in each.

**Why this priority**: The search exists today; this moves it to the new design and adds the mark and the keyboard.

**Independent Test**: Open the panel with several folders and reach one folder's Stop button by keyboard only.

**Acceptance Scenarios**:

1. **Given** the panel, **When** it opens, **Then** the search field is empty and has the focus, with the placeholder "Search language servers by folder name".
2. **Given** typed text, **When** it is part of a folder's name, ignoring case and spaces around it, **Then** that folder stays, with the matching part marked; other folders are hidden. With no match the list reads "No matching folders".
3. **Given** a search, **When** the panel closes and opens again, **Then** the field is empty. The text is never saved.
4. **Given** the field, **When** the user presses ↓ and ↑, **Then** the highlight moves through the visible folder and server rows and back to the field, and the highlighted row is scrolled into view.
5. **Given** a highlighted row, **When** the user presses Tab, **Then** its buttons are marked in order, then the footer's, and Enter or Space presses the marked one. Shift Tab goes back. The caret stays in the search field, so typing a letter goes on filtering.

---

### User Story 4 - Folders stay as they were left (Priority: P2)

The folders start collapsed. The developer looks at the servers of `api` every day. They expand it once; next week, after restarting Coris, it is still expanded.

**Why this priority**: Folding exists today but is forgotten when the window closes.

**Independent Test**: Expand a folder in a saved workspace, quit, start again and open the panel; the folder is expanded and the workspace file names it.

**Acceptance Scenarios**:

1. **Given** a folder row, **When** the user clicks it or presses Enter on it, **Then** it collapses or expands; → expands and ← collapses the highlighted folder. A folder with no rows under it has no chevron and does not fold.
2. **Given** a collapsed folder, **When** it renders, **Then** only its server rows are hidden: its dot, summary and Stop / Start stay. A search does not expand it.
3. **Given** the button beside the search field, **When** any folder is expanded, **Then** it is Collapse All; when all are collapsed, it is Expand All. It acts on all folders of the workspace, also those hidden by a search.
4. **Given** a workspace with a file (saved or Untitled), **When** a folder is collapsed or expanded, **Then** the file's `settings` hold it at once, as `"lsp": { "expanded_folders": ["api"] }`, each folder written as its path in `folders`; the rest of the file is unchanged.
5. **Given** a workspace file, **When** it is opened, **Then** the listed folders start expanded; all others, new ones too, start collapsed.
6. **Given** a single folder with no workspace file, **When** its window opens, **Then** the folder starts collapsed; expanding it lasts until the window closes and writes nothing.

### Edge Cases

- `expanded_folders` in the user's settings or in a folder's own settings has no effect.
- An entry for a folder that is not in the workspace has no effect and is dropped the next time the list is saved. A value of the wrong type counts as an empty list.
- The workspace file cannot be written or is not valid JSON: the folder still folds in this window, the file is left as it is, and an error names the file and the reason (`060` FR-002, FR-016).
- Two folders with the same name are told apart by path: folding one does not fold the other.
- A window too small for the panel: it stays inside the window with a margin, the list shrinks and scrolls, and the search field and footer stay visible.
- A folder is added, removed or becomes unavailable while the panel is open: the rows follow. A highlight on a row that disappears moves to the nearest row or to the field.
- A server changes state while the panel is open: only its row, the folder's dot and summary change; the scroll position, highlight and search stay.
- No folder open: the panel shows no rows; Restart All, Stop All and Collapse All are disabled.
- The system's scrollbar setting changes while Coris runs: the new one applies at the latest after a restart.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The status bar's language server item MUST open and close a panel at the top centre with the place, width and look of the quick pick. The menu above the status bar and its submenu MUST be removed.
- **FR-002**: The panel MUST show each available folder with its language, most urgent state, summary and Stop / Start, and under an expanded folder its servers with their state and the rows of `053` FR-011.
- **FR-003**: View Logs, Restart Server and Stop / Start Server MUST be buttons on the server's row, shown for the row under the pointer or with the focus, and MUST act as in `019`.
- **FR-004**: The panel MUST follow server states while open, and MUST close only as in User Story 1, scenarios 2, 8 and 11.
- **FR-005**: The panel MUST filter folders by name as in User Story 3, mark the match, and never save the search.
- **FR-006**: Everything in the panel MUST be reachable by keyboard, every icon button MUST have a tooltip and an accessible name, and folder rows MUST expose whether they are expanded.
- **FR-007**: Folders MUST collapse and expand one by one and all together, as in User Story 4.
- **FR-008**: Expanded folders MUST be saved at once in the workspace file's settings under `lsp.expanded_folders`, keeping every other key, and MUST be read only from there. No file inside a folder and no user setting may be written.
- **FR-009**: `lsp.expanded_folders` MUST only affect what the panel shows. Reading it from an untrusted workspace file MUST NOT start, stop or trust anything.
- **FR-010**: Every top dropdown MUST show a scrollbar when its list is longer than its box, and none when it fits.
- **FR-011**: On macOS that scrollbar MUST show only while the list scrolls and shortly after, or while it is dragged. On other systems it MUST follow the system's setting.
- **FR-012**: The scrollbar MUST be draggable without closing the dropdown, choosing a row or taking the focus from the search field.
- **FR-013**: Sizes, colours, spacing and labels of the panel MUST come from `shoaldev/shoal-design` @ `f1d61ac`: the list at most 560 high, folder rows 28, server rows 26, icon buttons 22.
- **FR-014**: The most urgent state of a folder and the reading and saving of expanded folders MUST live in core crates with unit tests. Window tests MUST cover opening and closing, search, keyboard, folding, row buttons and the scrollbars.
- **FR-015**: The same change MUST update `019-lsp` (User Story 1, scenarios 7, 10, 11 and 13 to 16, the design reference and the deviation about the menu's search) and, for the new settings key, `docs/ARCHITECTURE.md`.

### Key Entities

- **Expanded folders**: the workspace folders whose servers the panel shows; a list of folder paths in the settings of the workspace file. It belongs to the workspace, so Save As carries it along, and people sharing the file share it. Save As into another folder rewrites its relative paths, as it does those of `folders`.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: From the main window, restarting one server takes at most two presses when its folder is expanded: the status bar item and the row's button (three today).
- **SC-002**: In a workspace of 30 folders, a user reaches a named folder's Stop / Start with the keyboard only in under 5 seconds.
- **SC-003**: Expanded folders are the same after quitting and starting again in 100% of runs with a workspace file, and the rest of that file is unchanged.
- **SC-004**: For every top dropdown on macOS and Linux, a list longer than its box shows a scrollbar as in User Story 2, and a list that fits shows none.
- **SC-005**: With 50 folders of 4 servers each, opening the panel, typing and scrolling have no visible delay (under 100 ms to show the result).
- **SC-006**: Beside `Main.dc.html` @ `f1d61ac` at 1440×900, the panel matches in position, size, colour and labels, apart from the Deviations.

## Assumptions

- Closing the panel keeps no scroll position or highlight.
- On Linux, the system's setting is GNOME's overlay scrolling. Other desktops have no common setting; there the scrollbar is permanent.
- The visible look of the scrollbar (thickness, colour) is the one Coris already uses in the chat and the Git Graph; the design draws none.
- The sizes, rows and keys of the quick pick, the branch picker and the theme picker do not change.
- Windows is not a supported platform yet; "other systems" is checked on Linux.

## Deviations from the design

| Design | This spec | Why |
|---|---|---|
| Folders drawn expanded, in one order | Collapsed at first, those that are on on top | Asked for by the user (Clarifications 2026-12-24). |
| Folder states: running, starting, stopped, failed | Also "Not trusted", "No language server", "Not installed", "Idle" and the install rows | They exist in `019` and `053`; the sample data has none. |
| Rows reached with Tab only | ↑ and ↓ as well | The same as in the quick pick, whose look the panel takes. |
| No scrollbar drawn | As in User Story 2 | Asked for by the user. |
| Icon buttons turn brighter under the pointer | Only their background changes | As every icon button in Coris. |
| Buttons reached with Tab have the browser's outline | The marked button has a `primary` outline | The focus stays in the search field, so the panel draws the mark itself. |
