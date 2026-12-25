# Feature Specification: Language Servers

**Feature Branch**: `feat/019-lsp` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-12

**Status**: Draft (parked on 2026-12-12; resumed and brought up to date on 2026-12-17: settings are JSON, the Settings › Language servers page and the palette's symbols are part of this feature, trust as in `051-mcp-servers`, "Send to agent" works; amended on 2026-12-18: a folder's switches are kept in the user's settings, not in the folder)

**Input**: User description: "Lãy lập spec cho tính năng tích hợp LSP để view file - hãy học Zed" (write the spec for integrating language servers into the file view, learning from Zed). Milestone M2 of `docs/ARCHITECTURE.md`, part 3 of 3, after the editor (`018-editor`) and workspace search (`010-search`).

**Design reference**: `shoaldev/shoal-design` @ `7c0beff`; the References tab @ `fca210c`; and @ `f1d61ac` for the language servers panel, which replaced the menu of `2a56330` (`083`) (synced 2026-12-17 from `dae88b2`: the commits in between rename Boron to Coris and add agent, subagent and MCP boards; none changes the language server parts of the screens listed below. Earlier, `2a56330` replaced the status bar's "rust-analyzer on for api" text with a language server item and its menu, User Story 1 scenarios 4, 5, 7 and 10–14)

**Screens**: `screens/References.dc.html` (the References tab, User Story 5), `screens/Main.dc.html` (error line and inline message in the code, PROBLEMS panel, status bar counts, the language server item and its panel, path bar symbol), `screens/Notifications.dc.html` and `screens/Search.dc.html` (the same item, static), `screens/Dialogs.dc.html` (the warning before turning on language servers for a folder that is not trusted), `screens/CommandPalette.dc.html` (the "Language servers: turn off for api" command), `screens/Settings.dc.html` (the Language servers page: folder rows with switches, the server card, the saved-as preview; User Story 9)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

`018-editor` made the File tab a real editor but left out everything a language server provides: its Deviations table lists the error line, the inline diagnostics, the PROBLEMS panel and the symbol at the end of the path bar. `001-app-shell` showed each folder's "LSP on / LSP off" chip, which `037-workspace-polish` removed from Files so that the status bar manages language servers; nothing runs yet. This feature starts language servers for the folders that opt in and uses them to help the developer read and move through code, the way Zed does: diagnostics in the text and in a list, hover, go to definition, find references, the symbol under the cursor, and completion. Like Zed, Coris fetches the servers it knows when a folder first needs them.

- `coris_lsp`: which servers exist for which files, starting and stopping them per folder as settings say, keeping them in step with open buffers and with files that change on disk, and turning their answers into Coris's own types (constitution V).
- `coris_settings`: the switch of one server for one folder is in the user's settings, keyed by the folder's path (`lsp.folders.<path>.servers.<name>.enabled`); the folder's own switch is not saved (Clarifications 2026-12-24); this feature adds per-server keys for a program path, for user-declared servers, and for turning automatic downloads off.
- `coris_workspace`: only read here for whether a folder is trusted (FR-026); confirming the warning dialog marks the folder trusted through the records it already keeps.
- `coris_ui`: diagnostics in the editor, the PROBLEMS panel, hover, navigation, the path bar symbol, the real state behind the status bar entry and its panel, the Settings › Language servers page, and the palette's symbols.

What Coris takes from Zed (behaviour, not code):

| Zed | Here |
|---|---|
| Diagnostics drawn as a wavy underline by severity, a gutter mark, and the message on hover | User Story 2 |
| F8 / Shift F8 jump to the next / previous diagnostic | User Story 2 |
| Project diagnostics view, opened from the status bar counts | User Story 3 (the PROBLEMS panel of the design) |
| Hover popover after the mouse rests, rendered docs with highlighted code | User Story 4 |
| Go to definition with F12 and Cmd/Ctrl click, the word underlined while the modifier is held, a list view ("Definitions for X") when there are several targets | User Story 5 |
| Find all references (Shift F12) as one list of excerpts | User Story 5 |
| Go back / go forward through jumps (Ctrl - / Ctrl Shift -) | User Story 5, through the history of places `008-command-palette` already keeps |
| Outline and project symbols (Cmd Shift O, Cmd T) | User Story 10, in the palette of `008-command-palette` |
| Language server settings per project | User Story 9, Settings › Language servers |
| Trusted worktrees: no language server until the folder is trusted | User Story 1, scenarios 3 to 3b (FR-026) |
| Breadcrumbs ending with the symbol at the cursor | User Story 6 |
| Status bar language server status, progress messages ("indexing"), restart command; the language servers panel (per server: logs, restart, stop) | User Story 1 |
| Servers fetched from their releases on first use and kept up to date; a program already installed by the user is preferred | User Story 7 |
| Custom language servers declared in settings | User Story 7 |
| Completion menu as you type, with docs beside it | User Story 8 |
| Servers keep running per project; buffers are synced as you type | FR-007 |

Not part of this feature:

| Left out | Where it goes |
|---|---|
| Rename, code actions and quick fixes, formatting | Built by `075-lsp-code-edits` |
| Signature help | `075-lsp-code-edits`, User Story 5 (built) |
| Inlay hints | A later spec; apart from completion, this one is about reading code |
| Completion placeholders (snippets) and an item's extra edits (automatic imports) | `075-lsp-code-edits`, User Story 4 (built) |
| The trusted folders page | `015-settings-permissions`; this feature only reads whether a folder is trusted |
| The green bar of agent-added lines and its legend | Agent review; not a language server feature |
| Editing settings as text from the Settings page | Settings files are edited in the editor, as for every other page |
| Fetching servers for user-declared languages, or for TypeScript, Terraform and the other servers the Settings screen lists | Later; this spec ships rust-analyzer and taplo, and any other server can be declared with its own program |

## Clarifications

### Session 2026-12-24

- Q: Is a folder's switch kept? → A: No. Turning servers on lasts while the folder is open in that window; opened again (another workspace, taken out and put back, or a restart of Coris) the folder starts off and the user turns it on again. Nothing is written, no setting turns servers on, and an `enabled` that an earlier version wrote under `lsp.folders.<path>` has no effect. The trust given stays, so the warning does not come again. The Turn off / Turn on of one server in Settings › Language servers is still kept in the user's settings. This replaces the 2026-12-18 answer for the folder's switch, wherever this spec or `053` says it is kept.

### Session 2026-12-23

- Q: Where are references listed? → A: In a References tab of their own in the right sidebar, as in VS Code and design `fca210c`; before, they took the place of the list in Search.
- Q: Does the new list take the focus? → A: Yes, so that the arrows, Enter and Delete work at once, unless the user typed, moved the cursor or went elsewhere while the server answered.
- Q: Which list do F4 and Shift F4 go through? → A: The one used last, Search or References; the other when that one is empty.
- Q: Do "Open in editor" and "Send to agent" work? → A: Yes, since `080-search-results-out`: a list of places opens in a tab or goes to the message box, and the callers of the first level can be sent.

### Session 2026-12-12

- Q: Where do server programs come from? → A: Coris downloads and updates them itself, as Zed does (User Story 7); a program the user installed is used first.
- Q: Is completion part of this spec? → A: Yes, at P2 (User Story 8); it is the M2 exit criterion in `docs/ARCHITECTURE.md`.
- Q: Which servers? → A: rust-analyzer (Rust) and taplo (TOML) are built in; users can declare any other server in settings, as Zed allows.

### Session 2026-12-18

- Q: Where is a folder's switch written? → A: In the user's settings, under the folder's path, never in the folder's `.coris/settings.json`: turning servers on or off writes no file into the repository, and a repository's committed settings cannot turn its own servers on. This replaces the 2026-12-17 answer that wrote `lsp.enabled` into the folder's file (asked while specifying `053-lsp-install-prompt`). The per-server Turn off / Turn on of Settings › Language servers is kept the same way. Declared servers and program paths stay readable from every layer.
- Q: Does a folder that is on wait for a file before starting a server? → A: No. Its servers start as soon as it is on, for every language it has files of (the folder's scan), without waiting for a file to open. A server stopped from the menu stays stopped for this run. This replaces the start on the first matching file (decided while building `053`).
- Q: Does Coris still download a built-in server when a folder turns servers on? → A: No. FR-022's automatic download is replaced by `053` FR-004: nothing is downloaded until the user presses Install in the offer. FR-022's checks on what is downloaded still apply.

### Session 2026-12-17

- Q: Who builds Settings › Language servers? → A: This feature (User Story 9). `007-settings` had moved the section here while this spec pointed back to `007`, Part B, so neither built it.
- Q: The spec writes `[lsp] enabled` to `.coris/settings.toml`; the design shows TOML. → A: Coris's settings are JSON with comments (`docs/ARCHITECTURE.md`, Settings), as `051-mcp-servers` already records. The Settings page's preview shows JSON. The design decides labels, not the format. (Where the switch is written was changed on 2026-12-18, below.)
- Q: A cloned repository can commit `.coris/settings.json` with `lsp.enabled = true` or a declared server; does opening it start that server? → A: No (constitution III: opening a folder executes nothing). As in Zed (its trusted worktrees), a folder that is not trusted runs no language server at all, whatever any settings layer says. Turning servers on for it shows the warning dialog, whose confirm button trusts the folder (the trusted folder records of `015-settings-permissions`) and turns its servers on. There is no separate approval per program (decided 2026-12-17, after comparing with Zed).
- Q: Symbols in the palette? → A: This feature serves them. `008-command-palette` built the SYMBOLS group, `@` (symbols of the active editor) and "Go to Symbol in Workspace…" and waits for this feature to fill them (User Story 10).
- Q: Go back / go forward? → A: `008-command-palette` already keeps a per-window history of places with Go Back and Go Forward. Jumps made here are recorded in that history; this feature adds no history of its own.
- Q (from planning): what the editor component cannot do? → A: The component inserts completions as plain text (no placeholders, no extra edits) and shows hover after 150 ms; the spec follows it, and placeholders and extra edits move to the later spec with code actions. The Files chips were removed by `037-workspace-polish`; the status bar menu is the folder's switch. taplo publishes no checksums; Coris ships them for the version it downloads.
- Q: "Send to agent" on a problem? → A: Agent sessions exist now, so it works: it puts the problem into the composer of the session shown in the Chat tab, without sending (User Story 3, scenario 6).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Turn language servers on for a folder (Priority: P1)

The developer trusts the `api` folder and wants rust-analyzer to help them read it. They open the language servers panel and press Start beside `api` (or "Turn on for api" in the PROBLEMS panel, or its switch in Settings). The button turns to Stop, the status bar shows "Starting rust-analyzer…" with a spinner, then a green lightning icon and "1".

**Why this priority**: A language server runs code from the folder (build scripts, proc macros), so nothing else in this feature may happen until the user opts in (constitution III). Every other story needs a running server.

**Independent Test**: Open a Rust folder with servers off; check that no server process exists. Press Start for the folder in the language servers panel, accept the warning, and see the server start, its progress, and the status bar item count it. Press it again; the process is gone.

**Acceptance Scenarios**:

1. **Given** a folder whose resolved settings turn language servers off (the default), **When** it is opened and files in it are opened, **Then** no server process is started for it.
1a. **Given** a folder whose own `.coris/settings.json` (or the workspace file) sets a switch for language servers, **When** it is opened, trusted or not, **Then** that value has no effect: only the user, in the window, turns its servers on.
2. **Given** the folder's Start / Stop button in the language servers panel, the "Turn on for api" link in the PROBLEMS panel or the palette command "Language servers: turn on/off for <folder>", **When** the user uses any of them, **Then** that folder's switch flips, nothing is written, and every place that shows the state follows.
2a. **Given** a folder whose servers are on, **When** it is opened again (its workspace opened again, the folder taken out and added back, or Coris restarted), **Then** its servers are off and none starts until the user turns them on; a trusted folder does not ask again.
3. **Given** a folder that is not trusted, **When** the user turns its servers on, **Then** the warning dialog of `Dialogs.dc.html` asks first ("Turn on language servers for <folder>?", naming the programs that will run, "Only do this for folders you trust."); Cancel leaves everything off and writes nothing; "Trust and turn on" marks the folder trusted, as Settings › Permissions does, then turns its servers on.
3a. **Given** a folder that is not trusted, **When** it is opened and its files are opened, **Then** no server starts whatever the user settings, the workspace file or its own `.coris/settings.json` say; its row in the language servers panel and its switch in Settings read off with "Not trusted" in `muted`; Start or the switch shows the dialog of scenario 3 (which turns the folder on only if it is not already on).
3b. **Given** a folder whose servers run, **When** it stops being trusted (Settings › Permissions), **Then** its servers stop within 2 seconds and it reads as in scenario 3a.
4. **Given** servers turned on, **When** a file of a language with a known server is open in that folder (or opens later), **Then** that server starts for the folder, at most one per folder and server, and the status bar's language server item (design `2a56330`) shows a lightning icon (14 px) and the number of running servers in the workspace: `success` when some run, `muted` grey when none run; its tooltip reads "N language servers running in <workspace>".
5. **Given** a starting server, **When** the status bar renders, **Then** a spinner and "Starting <server>…" (`muted`) stand before the icon, which turns `warning` yellow; once the server reports progress, its own message replaces the text (for example "rust-analyzer: indexing 34/120") until the work ends.
6. **Given** servers turned off, or `lsp.servers.<name>.enabled` set to `false` by hand or from Settings › Language servers, **When** the setting changes on disk or from a switch, **Then** the affected servers stop within 2 seconds, their diagnostics disappear, and no restart of the app is needed.
7. **Given** a server program that cannot be found or fetched (User Story 7), or exits at start, **When** it fails, **Then** its row in the language servers panel (scenario 11) has a `danger` dot, "Failed: <reason>" and Restart Server, and the status bar icon is `danger` until no server has failed; nothing is retried in a loop.
8. **Given** a running server that crashes, **When** it exits unexpectedly, **Then** it is restarted once automatically with the open buffers sent again; a second crash within 1 minute leaves it in the failed state of scenario 7.
9. **Given** the palette, **When** the user runs "Language servers: restart for <folder>", **Then** that folder's servers stop and start again and their diagnostics are rebuilt.

10. **Given** the status bar's language server item, **When** the user presses it, **Then** the language servers panel opens at the top centre of the window, in the place and look of the quick pick (`083` User Story 1); Escape, a click outside or the item closes it.
11. **Given** the panel, **When** it renders, **Then** each workspace folder has a row with its name, its language, the dot of its most urgent server, "N of M running" (" · 1 starting" while one starts) or "Stopped", and a Stop / Start button (tooltip "Stop the language servers of <folder>"); under it, one row per server the folder would run, with a status dot, its name and its state (`083` User Story 1, scenarios 3 to 5).
12. **Given** a folder's Stop / Start button, **When** pressed, **Then** it does what the folder's switch in Settings › Language servers does (scenario 2): both always show the same state.
13. **Given** a server row, **When** the pointer or the keyboard is on it, **Then** it shows View Logs (the server's stderr and protocol log in a read-only editor tab), Restart Server, and Stop Server (Start Server when stopped). Stopping one server lasts until it is started again or Coris restarts; it does not write settings. Starting a server of a stopped folder turns the folder on first (scenario 2, with scenario 3's warning when not trusted).
14. **Given** the panel's footer, **When** it renders, **Then** it has Restart All Servers and Stop All Servers (every folder of the workspace, as scenario 9 and scenario 12 per folder), and "Language Server Settings…", which opens Settings at Language servers (User Story 9).
15. **Given** the panel, **When** it opens, **Then** its search field has the focus; typing keeps the folders whose name contains the text, ignoring case, with the match marked, or shows "No matching folders" (`083` User Story 3). Closing it clears the search and gives the focus back.
16. **Given** a folder with rows under it, **When** its row is pressed, **Then** the rows fold or unfold, as a chevron before its name shows; a button beside the search field does it for every folder (Collapse All while any is open, else Expand All). The workspace file keeps the collapsed folders (`083` User Story 4).

---

### User Story 2 - See problems in the file (Priority: P1)

With rust-analyzer on, the developer opens `orders.rs`. The line with a type error has the error tint and a red bar at its left edge, the wrong expression has a wavy red underline, and the end of the line reads "expected `Order`, found `Result<Order, PaymentError>`  rust-analyzer" as in the design. They press F8 to jump to it.

**Why this priority**: Diagnostics are the main reason to run a language server while reviewing what an agent wrote; they are also the M2 exit criterion.

**Independent Test**: In a folder with servers on, add a type error to a Rust file and save; the error appears in the text, the gutter and the status bar counts; fix it and it goes away.

**Acceptance Scenarios**:

1. **Given** a diagnostic for an open file, **When** the editor renders, **Then** its range has a wavy underline in the severity colour (`danger` for errors, `warning` for warnings, `accent` for information and hints), and the line of an error has the error tint and left bar of the design.
2. **Given** a line with diagnostics, **When** it renders, **Then** the most severe message is shown after the end of the line in the severity colour, followed by the source in `muted`, cut with "…" where it would overflow; the full text is in the hover (User Story 4).
3. **Given** the editor, **When** the user presses F8 / Shift F8, **Then** the cursor moves to the start of the next / previous diagnostic in the file, wrapping at the ends, and the line is scrolled into view.
4. **Given** the user edits a file that has diagnostics, **When** the text moves, **Then** each diagnostic stays on the text it was attached to until the server sends new ones; a diagnostic whose text was deleted is dropped.
5. **Given** diagnostics in the folder of the active file, **When** the status bar renders, **Then** it shows the error count after a `danger` dot and the warning count after a `warning` triangle; with servers off neither shows (`067`).
6. **Given** diagnostics that a server reports for files that are not open (for example after a build check), **When** they arrive, **Then** they count in the status bar and show in the PROBLEMS panel, and they appear in the text when that file is opened.

---

### User Story 3 - The PROBLEMS panel (Priority: P2)

The developer opens the PROBLEMS panel under the code and sees every problem in the folder, errors first, and clicks one to go to it.

**Why this priority**: Agents change many files; one list of what is broken is faster than opening each file. It builds on User Story 2.

**Independent Test**: With two files holding an error and a warning, open the panel from the status bar counts; both rows show; clicking each opens its file at the right line and column.

**Acceptance Scenarios**:

1. **Given** the status bar counts, **When** the user presses them, **Then** the PROBLEMS panel of `Main.dc.html` opens under the editor (or closes if it is open), with the heading "PROBLEMS · <count>".
2. **Given** problems, **When** the panel renders, **Then** they show under their files, as in VS Code: a file row has a twisty, the file's icon, name, folder in `muted` and the count of its problems; a problem row has the severity icon (Codicon `error`, `warning` or `info`), the message on one line, and "<source>(<code>) [Ln <line>, Col <column>]" in `muted`. Files with errors come first, then by path; in a file errors come before warnings, then by position. A click, Enter, ← or → on a file row collapses or expands it.
3. **Given** a row, **When** the user clicks it or presses Enter on it, **Then** the file opens (or its tab is selected) with the cursor at the start of the diagnostic.
4. **Given** language servers off for the folder of the active file, **When** the panel renders, **Then** it reads "Language servers are off for <folder>, so there are no diagnostics." with the "Turn on for <folder>" link of User Story 1. When tasks reported problems (`076`), their rows show first and the line reads "Language servers are off for <folder>."
5. **Given** servers on and no problems, **When** the panel renders, **Then** it reads "No problems in <folder>."
6. **Given** the "Send to agent" button of the row under the mouse or selected, **When** the user presses it, **Then** the Chat tab shows, and the composer of its session (the New session composer when there is none) receives a mention of the file at the problem's line followed by the message and its source, at the end of any text already typed; nothing is sent, and focus is in the composer.
7. **Given** the title bar, **When** the user presses the panel button between the two sidebar buttons, **Then** the PROBLEMS panel opens or closes; the button draws the Codicon `layout-panel` while it is open and `layout-panel-off` while it is not, as in VS Code.
8. **Given** the panel, **When** the user drags its top border, **Then** its height follows (default 240) and the center keeps at least 160; a double-click on the border puts the default back, and the height is saved per workspace.
9. **Given** a drag below 100, **When** the border gets there, **Then** the panel closes, and opens again at the height it had.
10. **Given** the filter field at the right of the heading, **When** the user types, **Then** only the problems it finds show, and the heading reads "PROBLEMS · <shown> of <all>". Items between commas are alternatives: a text is found in the message, source, code or path, whatever its case; one with a `*` is a glob of paths; one after `!` hides what it finds as either. Escape empties the field and Down goes to the list. The status bar counts do not change.
11. **Given** the filter button, **When** the user presses it, **Then** a menu switches Show Errors, Show Warnings, Show Infos (hints too) and Show Active File Only, and stays open. When nothing passes, the panel reads "No problems match the filter." with "Clear Filters".
12. **Given** the buttons after it, **When** the user presses them, **Then** Collapse All collapses every file (Expand All when all are), and View as List shows the problems without files, errors first, each with its file's name (View as Tree goes back). Clear Task Problems (`076`) is one of these buttons.
13. **Given** Maximize Panel Size, **When** the user presses it, **Then** the panel takes the place of the center until it is pressed again, the panel closes, or something opens in the center. Close Panel closes it. The filter, the collapsed files and the shape stay as they are for the window's life, also while the panel is closed.

---

### User Story 4 - Hover for types and docs (Priority: P2)

The developer rests the mouse on `payments::refund` and a popover shows its signature and doc comment, with code highlighted.

**Why this priority**: Reading unfamiliar or agent-written code is mostly asking "what is this?"; hover answers it without leaving the line.

**Independent Test**: With servers on, rest the mouse on a function call; the popover shows the signature within half a second; move away and it closes.

**Acceptance Scenarios**:

1. **Given** servers on, **When** the mouse rests on a word for 150 ms, **Then** a popover opens next to it with the server's answer: code blocks highlighted in the file's language, other text as formatted docs (headings, lists, links, inline code).
2. **Given** the cursor in the text, **When** the user presses the "Show hover" shortcut, **Then** the same popover opens at the cursor.
3. **Given** a word that has a diagnostic, **When** the popover opens, **Then** the full diagnostic messages come first, above the server's hover answer.
4. **Given** an open popover, **When** the mouse moves into it, **Then** it stays open and its text can be selected and copied; it closes when the mouse leaves both the word and the popover, on Esc, or on typing.
5. **Given** a server with no answer for that position, **When** the mouse rests there, **Then** no popover (and no empty box) appears.
6. **Given** a long answer, **When** it renders, **Then** the popover is at most half the window high and scrolls.

---

### User Story 5 - Go to definition and find references (Priority: P2)

The developer Cmd/Ctrl-clicks `RefundRequest` and lands on its definition in `models.rs`, goes back, then presses Shift F12 on `refund_order` to see every place that calls it.

**Why this priority**: Following code across files is the other half of reading it.

**Independent Test**: With servers on, F12 on a call jumps to the function in another file; Go Back returns to the call; Shift F12 on the function lists its call sites and each opens at its line.

**Acceptance Scenarios**:

1. **Given** the cursor on a symbol, **When** the user presses F12, **Then** the definition's file opens (or its tab is selected) with the cursor on the definition, scrolled into view.
2. **Given** the mouse over a symbol, **When** the user holds Cmd (macOS) or Ctrl (Linux), **Then** the symbol is underlined in `accent` as a link and the pointer changes; a click goes to its definition.
3. **Given** a symbol with several definitions, **When** the user goes to its definition, **Then** the targets are listed in the References tab as for references (scenario 4), and clicking one goes there (as Zed and Athas list them in a view, not a popup).
4. **Given** the cursor on a symbol, **When** the user presses Shift F12, **Then** the References tab of the right sidebar shows "4 results in 3 files for <name>" and the places by file: a file row has its name, "folder • path" and count, a row under it the line's text with the name highlighted. A click opens the file there as a search result opens (`010` US2-8 to US2-10), and the focus stays in the list; a double click keeps the tab open and goes to the editor.
5. **Given** a jump made by scenarios 1 to 4, a problem row, or a symbol (User Story 10), **When** it lands, **Then** the place left and the place reached are recorded in the window's history of places (`008-command-palette`), so Go Back and Go Forward, with their existing key bindings, return there, reopening a file whose tab was closed.
6. **Given** a definition outside the workspace folders (a dependency or the standard library), **When** the user goes to it, **Then** it opens in a read-only tab marked "read only" in the path bar; typing in it does nothing, and its folder's settings are not read.
7. **Given** no definition or no references, **When** the user asks, **Then** a short message says "No definition found for <name>" or "No references found for <name>" and nothing moves.
8. **Given** a window without a list yet, **When** the first list comes, **Then** the tab's icon appears after Search in the icon bar and stays until the window closes or shows another workspace; the list is not saved. Each new list replaces the one before, and Search keeps its own.
9. **Given** a place opened from the list, **When** its file shows, **Then** the path bar reads "Reference 1 of 4" ("Definition 1 of 2" for definitions), counted over the whole list; F4 and Shift F4 go to the next and previous one, wrapping at the ends.
10. **Given** the list, **When** the user presses the dismiss button of a row (shown under the pointer, and on the selected place) or Delete, **Then** the place, or the file with its places, leaves the list and the next row is selected. ↑ and ↓ move, ← and → fold and unfold a file, Enter opens a place and goes to the editor, and Collapse All folds every file.
11. **Given** the user presses Clear, or dismisses every row, **When** the tab shows, **Then** it reads "No results. Run an earlier search again:" over the earlier searches of this window, the last one first; Refresh, Clear and Collapse All are dimmed.
12. **Given** Refresh or an earlier search, **When** pressed, **Then** the server is asked again where the word stands now, nearest to where it stood; a file that was closed opens first in the preview tab. With no answer, scenario 7's message shows and the list stays.
13. **Given** callers asked for with Show Call Hierarchy, or "Open in References" of a peek (`078`), **When** they show, **Then** they take the place of the list in this tab: callers as a tree whose rows open level by level, with F4, Clear and the earlier searches as above.

---

### User Story 6 - The symbol at the cursor (Priority: P3)

The path bar ends with the function or type the cursor is in, as in the design ("api › src › routes › orders.rs › refund_order").

**Why this priority**: A small orientation aid the design already draws; cheap once servers run.

**Independent Test**: With servers on, move the cursor into a function; the path bar shows its name; move into a method of an `impl` and it shows "Type › method".

**Acceptance Scenarios**:

1. **Given** servers on and the cursor inside a symbol, **When** the path bar renders, **Then** after the file name and a "›" it shows the chain of enclosing symbols from the outermost, in `foreground-bright` for the innermost and `muted` for the rest.
2. **Given** the cursor outside every symbol, or servers off, **When** the path bar renders, **Then** it ends with the file name as in `018-editor`.
3. **Given** the user types, **When** the symbol chain changes, **Then** the path bar follows within 1 second of the last keystroke.
4. **Given** a symbol in the chain, **When** the user clicks it, **Then** the cursor moves to the start of that symbol.

---

### User Story 7 - Servers are fetched, kept current, or declared by the user (Priority: P1)

The developer turns servers on for `api` on a machine without rust-analyzer. The status bar reads "Downloading rust-analyzer…" with progress, then the server starts. A colleague who already has rust-analyzer installed gets theirs used instead. Another developer adds `gopls` to their user settings and gets diagnostics in Go files.

**Why this priority**: Without a server program nothing else works; most users should not have to install one by hand (as in Zed), and users of other languages should not wait for Coris to know their server.

**Independent Test**: On a machine with no rust-analyzer on `PATH`, turn servers on for a Rust folder; the program is downloaded once into Coris's data folder and starts; restart Coris and it starts without a download. Then declare a server for another language in settings and see it start for that language's files.

**Acceptance Scenarios**:

1. **Given** a built-in server (rust-analyzer, taplo) needed by a folder whose servers are on, **When** Coris looks for its program, **Then** it uses, in order: the path set for that server in settings, a program of that name on `PATH`, the copy Coris downloaded before; only when none exists does it download one.
2. **Given** a download, **When** it runs, **Then** it happens only after the user turned servers on for some folder, the status bar shows "Downloading <server>…" with progress, the file comes from the server project's official releases for this platform and architecture, it is checked against the checksum the release publishes (for a server whose releases publish none, such as taplo, the checksum Coris ships for that version) and rejected when it does not match, and it is stored under Coris's data folder, never inside the workspace.
3. **Given** a download that fails (offline, server unreachable, checksum mismatch, disk full), **When** it fails, **Then** the server enters the failed state of User Story 1 with the reason and a Retry action; nothing partly downloaded is ever run.
4. **Given** a downloaded server, **When** Coris starts it and its last update check is older than one day, **Then** Coris looks for a newer release in the background (for a server whose releases carry no published checksum, a newer version comes only with a Coris update, scenario 2); a newer one is downloaded and verified while the current one keeps running, used from the next start (or Restart), and older copies are removed once the new one starts successfully.
5. **Given** the user setting that turns automatic downloads off, **When** a built-in server has no program in settings or on `PATH`, **Then** nothing is downloaded and the failure says "<server> is not installed" with the setting to change.
6. **Given** a user-declared server in settings (a name, a program with arguments, and the file extensions or file names it serves), **When** a folder with servers on opens a matching file, **Then** that server starts for the folder like a built-in one, and its diagnostics, hover, navigation, symbols and completion work in the same way; a declared server is never downloaded.
7. **Given** a declared server for extensions a built-in server also serves, **When** both are enabled, **Then** both run and their diagnostics are shown together; hover, definition and completion come from the declared server first.
8. **Given** a declared server or a program path in a folder's `.coris/settings.json`, **When** the folder's servers are off, or the folder is not trusted, **Then** nothing is started, exactly as for built-in servers (User Story 1, scenarios 3 to 3b); the warning dialog names the program and arguments that will run.

---

### User Story 8 - Completion as you type (Priority: P2)

The developer types `order.` and a menu lists the fields and methods of `Order`; they type `ref`, the list narrows to `refund`, and Enter inserts it.

**Why this priority**: Completion is the M2 exit criterion in `docs/ARCHITECTURE.md`, and it saves the developer from looking names up while fixing what an agent left.

**Independent Test**: With servers on, type a variable name and "."; the menu shows its members within a second; Enter inserts the selected one, and one undo removes it.

**Acceptance Scenarios**:

1. **Given** servers on, **When** the user types a character the server names as a trigger (such as "." or "::") or a letter of a word, **Then** a completion menu opens under the cursor with the server's items, each showing a kind label, the name with the typed letters highlighted, and a short detail in `muted`.
2. **Given** the cursor in the text, **When** the user presses Ctrl Space, **Then** the menu opens at the cursor even without a trigger.
3. **Given** an open menu, **When** the user keeps typing, **Then** the items are filtered and ranked by how well they match without waiting for the server; when nothing matches, the menu closes.
4. **Given** an open menu, **When** the user moves with ↑ / ↓, **Then** the selected item's documentation is shown in a panel beside the menu, formatted as in User Story 4.
5. **Given** an open menu, **When** the user presses Enter or Tab, **Then** the selected item replaces the typed word as plain text, and one undo removes it. Items that would need placeholders or extra edits elsewhere in the file (such as an automatic import) are not offered in that form: servers are asked for plain-text items, and an item's extra edits are not applied (Not part of this feature).
7. **Given** an open menu, **When** the user presses Esc, moves the cursor away, or the editor loses focus, **Then** the menu closes and nothing is inserted.
8. **Given** a slow server, **When** the user keeps typing, **Then** typing is never held back by the menu, and a list that arrives for an older position is dropped.

---

### User Story 9 - Settings › Language servers (Priority: P3)

The developer opens Settings › Language servers, sees which folders run servers and which servers each would run, turns `web` on, and turns taplo off for `api` without opening a settings file.

**Why this priority**: The language servers panel, the PROBLEMS panel and the palette already switch a folder; this page adds the per-server switch that lasts and shows what is written. It needs User Story 1.

**Independent Test**: In a workspace of two folders, turn one on from the page; the language servers panel follows, and no file changed. Turn one of its servers off; the server stops and the preview shows the entry that was written.

**Acceptance Scenarios**:

1. **Given** Settings, **When** it renders, **Then** the navigation lists "Language servers" between "MCP servers" and "Permissions", as in `Settings.dc.html`; "Language Server Settings…" in the language servers panel opens this page.
2. **Given** the page, **When** it renders, **Then** it shows the title "Language servers" (16, weight 600, `foreground-bright`), the line "Off by default, because a language server runs code from the folder. Turn them on per folder." in `muted`, and a card (`border` outline, radius 8, background `#21252b`, rows divided by `#181a1f`) with one 44-high row per workspace folder: its name (500 weight, 60 wide), its main language in `muted` (90 wide), the servers it would run in mono 12 `muted` joined by " · " ("No language server" when none), "On" or "Off" in `muted` 12, and a 34 × 20 switch (`success` when on, `border` when off, a 16 px knob). The page has no scope chips: a server's switch is written in the user's settings, under its folder.
3. **Given** a folder's switch, **When** the user flips it, **Then** it does exactly what Start / Stop in the language servers panel does (User Story 1, scenarios 2 to 3b), including the warning for a folder that is not trusted.
4. **Given** folders that are on, **When** the page renders, **Then** under the folder card comes one card per folder that is on (margin 10), with one 40-high row per server: its name in mono `foreground-bright`, its state in 12 ("Running · <folder>" in `success`, "Starting… · <folder>" in `warning`, "Failed · <folder>" in `danger`, "Off for <folder>" in `muted`), then Restart and Turn off chips for a server that is running or failed, and a Turn on chip for one that is off.
5. **Given** Turn off or Turn on on a server row, **When** pressed, **Then** the server's switch is written in the user's settings under that folder (other content kept) and the server stops or starts within 2 seconds; unlike Stop Server in the language servers panel, this lasts across restarts. Restart does what Restart Server does in the panel.
6. **Given** the page, **When** it renders, **Then** at its end a preview (mono 12, `muted`, background `#1d1f23`, radius 6, padding 10 × 12) shows the server switches of one folder in the user's settings file as JSON, headed by a comment with that file's path: the folder last switched on this page, else the first folder. It follows every change; a folder with no switch saved shows no preview.
7. **Given** a user settings file that cannot be read or holds an invalid value for a folder's switches, **When** the page renders, **Then** the affected rows show the last valid value and the error in `danger` 12 under the name, and the servers' switches write nothing until the file is fixed, as the other Settings pages do.

---

### User Story 10 - Symbols in the palette (Priority: P3)

The developer types `@refund` in the palette to jump to `refund_order` in the open file, and presses Ctrl T to find `RefundRequest` anywhere in the workspace.

**Why this priority**: `008-command-palette` already draws the SYMBOLS group, `@` and "Go to Symbol in Workspace…" and leaves them empty until servers run; filling them is cheap once User Story 6 has symbols.

**Independent Test**: With servers on for a Rust folder, open a file, type `@` and a few letters; its functions and types are listed and Enter moves the cursor there. Run "Go to Symbol in Workspace…" and find a type defined in another file.

**Acceptance Scenarios**:

1. **Given** servers on for the folder of the active file, **When** the user types `@` and a query in the palette, **Then** the SYMBOLS group lists that file's symbols (kind, name, line) ranked by match, in the row style of `008-command-palette`; Enter moves the cursor to the symbol and records the jump (User Story 5, scenario 5).
2. **Given** "Go to Symbol in Workspace…", **When** the user types a query, **Then** symbols from every folder whose servers run are listed with their file and line; the list follows the query as the user types, and an answer for an older query is dropped.
3. **Given** a query without a prefix, **When** results render, **Then** the SYMBOLS group shows the matching symbols of the active file among the other groups.
4. **Given** no server running for the active file, or none in the workspace, **When** the user asks for symbols, **Then** the group is empty and the palette reads "Language servers are off for <folder>" in `muted` (for workspace symbols: "No language servers are running"); nothing starts.

### Edge Cases

- A file that belongs to two workspace folders (nested roots) is handled by the server of the innermost folder only, so its diagnostics are not doubled.
- A folder with no known server for its files: its switch still writes the setting, its row in the language servers panel reads "No language server" with no server rows, and nothing starts.
- Two folders in one workspace that both turn servers on get two separate server processes, one per folder, as `docs/ARCHITECTURE.md` keys them.
- A file opened, edited and closed without saving: the server is told the file is closed and goes back to the disk text, so its diagnostics follow the disk again.
- A file that an agent or another tool changes on disk while it is open and clean: the reloaded text (`018-editor`, User Story 4) is sent to the server like an edit; files not open that change on disk are reported to the server as changed, created or deleted.
- An answer that arrives after the text it was asked about has changed (hover, definition, references) is dropped, not shown at a wrong place.
- A server that stops answering: requests the user is waiting for (hover, definition, references) give up after 10 seconds with "rust-analyzer did not answer"; the editor never blocks on a server.
- A refused file (binary, over 5 MiB, not UTF-8; `018-editor`, User Story 5) is never sent to a server; a definition inside one shows the refusal message instead of opening.
- Closing a workspace or removing a folder stops its servers; quitting Coris stops every server, and no server process outlives the app.
- Settings edited by hand to an invalid value: the switch reads the last valid value, as the other Settings pages do.
- A server that sends messages for files outside its folder: they are ignored.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: A language server MUST start only for a folder that the user turned on since it was opened (and the server not disabled) and that is trusted (FR-026); a folder opened again starts off, and opening a folder, a file, the palette or the PROBLEMS panel MUST NOT start one (constitution III).
- **FR-002**: The folder's button in the language servers panel, the PROBLEMS panel link, a palette command and the folder's switch in Settings › Language servers MUST each switch a folder's language servers without writing it anywhere; Coris MUST NOT write a switch into any file inside a folder.
- **FR-003**: Turning servers on for a folder that is not trusted MUST show the warning dialog first, naming the programs that will run, and MUST do nothing on Cancel.
- **FR-004**: Settings changes (from a switch or from the file on disk) MUST start or stop the affected servers within 2 seconds without restarting the app.
- **FR-005**: There MUST be at most one process per (folder, server); a file MUST be served by the server of the innermost folder that holds it.
- **FR-006**: Each server's state (off, starting with progress, running, failed with a reason) MUST be shown in the status bar's language server item and its panel, for every folder of the workspace (User Story 1, scenarios 4, 5, 10–14); a failed server MUST offer Restart, a crashed server MUST be restarted once automatically, and no server MUST be restarted more than once per minute without the user asking.
- **FR-007**: Open buffers MUST be kept in step with the server as the user types, saves, reloads and closes, and files that change on disk MUST be reported, so every answer reflects the text on screen.
- **FR-008**: Diagnostics MUST be drawn in the editor (underline by severity, error tint and bar, end-of-line message, gutter mark) and MUST move with edits until replaced.
- **FR-009**: F8 and Shift F8 MUST move to the next and previous diagnostic in the file.
- **FR-010**: The status bar MUST show error and warning counts for the folder of the active file while its servers are on (`067`) or tasks reported problems in it (`076`); pressing them MUST toggle the PROBLEMS panel.
- **FR-011**: The PROBLEMS panel MUST list the folder's diagnostics, including those for files that are not open, under their files, those with errors first (US3.2), MUST filter them (US3.10, US3.11), and MUST open a file at a problem on click or Enter.
- **FR-012**: Resting the mouse 150 ms on a symbol, or the "Show hover" shortcut, MUST show the server's hover answer with highlighted code and the diagnostics at that position; nothing MUST show when there is no answer.
- **FR-013**: F12 and Cmd/Ctrl click MUST go to a definition (listed in the References tab when there are several), Shift F12 MUST list references in the References tab (scenarios 4 and 8 to 12), Go to Type Definition, Go to Implementations and Find All Implementations work the same way (`084`), and every such jump MUST be recorded in the window's existing history of places so Go Back and Go Forward return through it.
- **FR-014**: Files outside the workspace folders reached by navigation MUST open read only and MUST NOT have their settings read or any server started for them beyond the one that answered.
- **FR-015**: With servers on, the path bar MUST end with the chain of symbols that enclose the cursor; each part MUST move the cursor to that symbol when clicked.
- **FR-016**: Answers that arrive after their text has changed MUST be dropped; requests the user waits for MUST time out after 10 seconds with a message; the editor MUST stay responsive while a server is slow or busy.
- **FR-017**: Closing a workspace, removing a folder, or quitting MUST stop the servers involved; no server process MUST outlive Coris.
- **FR-018**: Language server protocol types MUST NOT appear in the public API of any crate other than `coris_lsp`, and server management MUST live in core crates with no GPUI dependency (constitution I, V).
- **FR-019**: File contents and server messages MUST NOT be sent anywhere outside the machine; server output kept for troubleshooting MUST stay local; a download or update check MUST send nothing about the user or the workspace beyond the request for the release (constitution IV).
- **FR-020**: Sizes, colours, spacing and labels MUST come from `shoaldev/shoal-design` @ `7c0beff`, and @ `f1d61ac` for the language servers panel (`083`); where the design has no value (hover popover, failure state), the existing popover, menu and banner styles of earlier features MUST be reused.
- **FR-021**: For a built-in server, Coris MUST use the program set in settings, else one on `PATH`, else its own downloaded copy, and MUST download one only when none exists, only after a folder turned servers on, and only when automatic downloads are not turned off.
- **FR-022**: A downloaded program MUST come from the server's official releases for the current platform, MUST match its published checksum (or the one Coris ships for a release that publishes none) before it is ever run, and MUST be stored under Coris's data folder; a failed or partial download MUST NOT be run.
- **FR-023**: Downloaded servers MUST be checked for updates at most once a day, updated in the background without stopping the running copy, and older copies MUST be removed after the new one starts.
- **FR-024**: Users MUST be able to declare a server in settings with a name, a program and arguments, and the files it serves; a declared server MUST follow the same per-folder switch, trust warning and lifecycle as built-in servers and MUST NOT be downloaded.
- **FR-025**: With servers on, completion MUST open on the server's trigger characters, on word characters and on Ctrl Space, MUST filter locally as the user types, MUST show the selected item's docs, and MUST insert the item on Enter or Tab, as one undo step. Its import and placeholders are `075-lsp-code-edits` FR-013, which replaces inserting it as plain text.
- **FR-026**: A folder that is not trusted MUST run no language server, whatever any settings layer says; turning its servers on MUST go through the warning dialog, whose confirmation marks the folder trusted in the existing trusted folder records (never in a settings file); losing trust MUST stop its servers within 2 seconds.
- **FR-027**: Settings › Language servers MUST list every workspace folder with its servers and switch, list the servers of each folder that is on with Restart and a lasting Turn off / Turn on (kept in the user's settings under the folder), and preview the JSON entry it writes.
- **FR-028**: The palette's SYMBOLS group, its `@` mode and "Go to Symbol in Workspace…" MUST be filled from running servers only, MUST never start one, and MUST drop answers for an older query.
- **FR-029**: "Send to agent" on a problem MUST put a mention of the file and line, the message and its source into the composer of the session shown in the Chat tab (or the New session composer, where the file is named by its path from the workspace folder; `084`), and MUST NOT send it.

### Key Entities

- **Server definition**: a server's name as used in settings (`rust-analyzer`), the file extensions and file names it serves, and how to start it; built in (with where its releases come from) or declared by the user.
- **Installed server**: a downloaded copy of a built-in server: its version, where it is stored, its checksum, and when updates were last checked.
- **Completion item**: label, kind, detail, documentation, and the text to insert with the range it replaces (`075-lsp-code-edits` adds placeholders and extra edits).
- **Server instance**: one definition running for one folder; its state (off, starting, running, failed), the latest progress message, the failure reason, and the open documents it knows.
- **Diagnostic**: file, range, severity (error, warning, information, hint), message, source and code; owned by the server instance that reported it.
- **Symbol**: name, kind (function, struct, method and the like), range, and its enclosing symbols; used for the path bar and later by the palette.
- **Location**: a file and a range; the result of a definition or reference request, recorded as a place in the window's existing history.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: With servers off (the default), opening a folder and any number of its files starts no language server process, in 100% of test runs.
- **SC-002**: After the user turns a folder's servers off, or closes its workspace, or quits, no server process for it remains after 2 seconds.
- **SC-003**: Typing in a 1 MiB file with a running server adds no perceptible lag: Coris's own work per keystroke stays under 5 ms, as in `018-editor` SC-002.
- **SC-004**: Once a server has reported diagnostics, Coris shows them in the editor, the panel and the status bar within 100 ms.
- **SC-005**: A hover popover appears within 100 ms after the server answers, and never for a position the mouse has left.
- **SC-006**: In a Rust test folder, F12 lands on the correct definition and Shift F12 lists every reference for 100% of a fixed set of symbols covering functions, types, methods and modules across files.
- **SC-007**: A server that crashes, hangs or is missing never freezes the window; the user can keep editing and saving in every such test.
- **SC-008**: Compared with `Main.dc.html` and `Settings.dc.html` @ `7c0beff` at 1440×900 with servers on, the error line, inline message, PROBLEMS panel, status bar counts, language server item, path bar symbol and the Language servers page match in position, size and colour. The language servers panel is compared in `083` SC-006.
- **SC-009**: On a machine with no server installed, turning servers on for a Rust folder leads to a running server with no other step from the user, and later starts need no download, in every test run.
- **SC-010**: A downloaded file whose checksum does not match is never run, in 100% of test runs.
- **SC-011**: The completion menu appears within 100 ms after the server answers, and filtering it as the user types takes under 16 ms for 1,000 items.
- **SC-012**: Opening a folder that is not trusted and whose committed settings turn servers on or declare a server starts no process, in 100% of test runs, until the user trusts it.
- **SC-013**: A user turns one server off for one folder from Settings in under 30 seconds without opening a file, and the change survives a restart of Coris.

## Assumptions

- The built-in servers are rust-analyzer for Rust and taplo for TOML, the two the design shows for `api`; every other server is declared by the user (User Story 7). Both publish release builds for macOS and Linux on x86-64 and arm64; rust-analyzer's carry a SHA-256 digest, taplo's (0.10.0) carry none, so Coris ships the digests of the taplo version it uses.
- Automatic downloads are on by default; the user setting that turns them off lives in the user layer only, so a folder cannot turn them on or off.
- Completion on word characters follows the server's own rules for when it has something to offer; Coris adds no completion source of its own (no words from the buffer, no snippets of its own).
- Servers are started with the folder as their working directory and the login environment Coris already reads for agents and MCP servers (so `PATH` holds `~/.cargo/bin` and the like when Coris is started from the Dock); Coris does not load a per-folder environment.
- The "Show hover" shortcut is Cmd K Cmd I on macOS and Ctrl K Ctrl I on Linux (Zed's binding); all shortcuts here become rebindable with the keymap (`017-settings-keymap`).
- Trust comes from the trusted folder records `coris_workspace` already keeps; the page that edits them is `015-settings-permissions`. Trust covers a folder and everything under it (a trusted parent trusts its workspace folders), as it already does for agents, git and tasks.
- A folder's "main language" in Settings and the menu is the language of the built-in or declared server that serves the most of its files that Coris has listed; with no server it is left empty.
- Settings files are JSON with comments in the three layers of `docs/ARCHITECTURE.md`; the per-server keys for a program path, declared servers and automatic downloads, and the key of a folder's server switches in the user's settings, are named in the plan.
- A folder's switches are keyed by its full path, as the trusted folder records are; a folder that is moved or renamed starts off again.
- Diagnostics shown are those the server publishes; Coris does not run builds or linters itself.
- The 150 ms hover delay (the editor's own), 10 second request timeout, 2 second stop time and one-restart-per-minute rule are constants, not settings.
- Diagnostics are not saved between runs; they come back when the server starts again.

## Deviations

| Design | This spec | Why |
|---|---|---|
| Green bar of agent-added lines and its legend | Drawn by `012-main-window-controls` (US2) | Not a language server feature; resolved there. |
| Settings: saved-as preview in TOML (`# api/.coris/settings.toml`, `[lsp]`) | The folder's JSON entry in the user's settings file | Settings are JSON (Clarifications 2026-12-17); a server's switch is kept in the user's settings (Clarifications 2026-12-18), the folder's is not saved (2026-12-24). |
| Warning dialog: a "Trust this folder" checkbox beside Cancel and Turn on | No checkbox; the buttons are Cancel and "Trust and turn on" | A folder that is not trusted runs no server (FR-026, as Zed), so turning on always trusts it; the wording follows "Trust and start" of `051-mcp-servers`. |
| "LSP on / LSP off" chips on Files roots | None; the language servers panel, the PROBLEMS panel, the palette and Settings switch a folder | `037-workspace-polish` removed the chips. |
| Settings: scope chips above the page | No scope chips | A server's switch is kept in the user's settings under its folder (Clarifications 2026-12-18); the folder's is not saved (2026-12-24). |
| Settings: folder name column 60 px wide | 220 px in every row; a longer name ends in an ellipsis | Real folder names (`api-catalogues-ucommp`) wrapped onto several lines at 60 px; one width keeps the language and server columns aligned. |
| Settings: one server card, for `api` | One card per folder that is on | The design shows one folder on; the rule generalises it. |
| Settings: TypeScript and Terraform servers for `web` and `infra` | Built-in rust-analyzer and taplo, others declared by the user | Clarifications 2026-12-12. |
| Error line: tint and a red bar at the left edge; end-of-line message in the severity colour | Tint and a severity mark in the gutter; the end-of-line message in the editor's hint colour | The editor component draws line backgrounds and gutter icons but no edge bar, and styles every inlay hint alike (research R2). |
| PROBLEMS panel as high as its rows, up to 200 | A height of its own, dragged from the top border, and a button in the title bar (US3.7–3.9) | A few rows of a long list were too little to work with; asked for on 2026-12-24. |
| PROBLEMS rows one after the other, with a dot or triangle and "Send to agent" on each | Under their files with VS Code's icons, a filter and buttons at the right; "Send to agent" on the row under the mouse or selected (US3.2, US3.10–3.13) | Many problems of a few files are read by file; asked for on 2026-12-24 with a picture of VS Code. |
| Hover popover, failure state, download progress, completion menu | Not in the design | Reuse earlier popover, menu, Search tab and banner styles (FR-020). |
