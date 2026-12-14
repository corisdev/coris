# Feature Specification: Language Servers

**Feature Branch**: `feat/019-lsp` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-12

**Status**: Draft, on hold (parked on 2026-12-12; syntax highlighting needs no language server and already comes from `018-editor`)

**Input**: User description: "Lãy lập spec cho tính năng tích hợp LSP để view file - hãy học Zed" (write the spec for integrating language servers into the file view, learning from Zed). Milestone M2 of `docs/ARCHITECTURE.md`, part 3 of 3, after the editor (`018-editor`) and workspace search (`010-search`).

**Design reference**: `corisdev/coris-design` @ `dae88b2` (synced 2026-12-14 from `caee77e`: `2a56330` replaces the status bar's "rust-analyzer on for api" text with a language server item and its menu, User Story 1 scenarios 4, 5, 7 and 10–14)

**Screens**: `screens/Main.dc.html` (error line and inline message in the code, PROBLEMS panel, LSP chips on Files roots, status bar counts, the language server item and its menu, path bar symbol), `screens/Notifications.dc.html` and `screens/Search.dc.html` (the same item, static), `screens/Dialogs.dc.html` (the warning before turning on language servers for a folder that is not trusted), `screens/CommandPalette.dc.html` (the "Language servers: turn off for api" command)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

`018-editor` made the File tab a real editor but left out everything a language server provides: its Deviations table lists the error line, the inline diagnostics, the PROBLEMS panel and the symbol at the end of the path bar. `001-app-shell` shows each folder's "LSP on / LSP off" chip from settings but cannot switch it, and nothing runs. This feature starts language servers for the folders that opt in and uses them to help the developer read and move through code, the way Zed does: diagnostics in the text and in a list, hover, go to definition, find references, the symbol under the cursor, and completion. Like Zed, Coris fetches the servers it knows when a folder first needs them.

- `coris_lsp`: which servers exist for which files, starting and stopping them per folder as settings say, keeping them in step with open buffers and with files that change on disk, and turning their answers into Coris's own types (constitution V).
- `coris_settings`: the per-folder switch (`[lsp] enabled`, `[lsp.servers.<name>] enabled`) already exists; this feature writes it from the switches and adds per-server keys for a program path, for user-declared servers, and for turning automatic downloads off.
- `coris_ui`: diagnostics in the editor, the PROBLEMS panel, hover, navigation, the path bar symbol, and the real state behind the Files chip and the status bar entry.

What Coris takes from Zed (behaviour, not code):

| Zed | Here |
|---|---|
| Diagnostics drawn as a wavy underline by severity, a gutter mark, and the message on hover | User Story 2 |
| F8 / Shift F8 jump to the next / previous diagnostic | User Story 2 |
| Project diagnostics view, opened from the status bar counts | User Story 3 (the PROBLEMS panel of the design) |
| Hover popover after the mouse rests, rendered docs with highlighted code | User Story 4 |
| Go to definition with F12 and Cmd/Ctrl click, the word underlined while the modifier is held, a list when there are several targets | User Story 5 |
| Find all references (Shift F12) as one list of excerpts | User Story 5 |
| Go back / go forward through jumps (Ctrl - / Ctrl Shift -) | User Story 5 |
| Breadcrumbs ending with the symbol at the cursor | User Story 6 |
| Status bar language server status, progress messages ("indexing"), restart command; the language server menu (per server: logs, restart, stop) | User Story 1 |
| Servers fetched from their releases on first use and kept up to date; a program already installed by the user is preferred | User Story 7 |
| Custom language servers declared in settings | User Story 7 |
| Completion menu as you type, with docs beside it | User Story 8 |
| Servers keep running per project; buffers are synced as you type | FR-007 |

Not part of this feature:

| Left out | Where it goes |
|---|---|
| Rename, code actions and quick fixes, formatting, inlay hints, signature help | A later spec; apart from completion, this one is about reading code |
| Workspace symbol search in the palette (`@`) | `008-command-palette`, Part B, which takes symbols from this feature |
| The Language servers section of Settings (server list, Restart, Turn off per server, `settings.toml` preview) | `007-settings`, Part B, built on the same switch |
| The trusted folders page | `015-settings-permissions`; this feature only reads whether a folder is trusted |
| "Send to agent" on a problem, the green bar of agent-added lines | Agent sessions (M3, M6) |
| Fetching servers for user-declared languages, or for TypeScript, Terraform and the other servers the Settings screen lists | Later; this spec ships rust-analyzer and taplo, and any other server can be declared with its own program |

## Clarifications

### Session 2026-12-12

- Q: Where do server programs come from? → A: Coris downloads and updates them itself, as Zed does (User Story 7); a program the user installed is used first.
- Q: Is completion part of this spec? → A: Yes, at P2 (User Story 8); it is the M2 exit criterion in `docs/ARCHITECTURE.md`.
- Q: Which servers? → A: rust-analyzer (Rust) and taplo (TOML) are built in; users can declare any other server in settings, as Zed allows.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Turn language servers on for a folder (Priority: P1)

The developer trusts the `api` folder and wants rust-analyzer to help them read it. They press the "LSP off" chip on the `api` root in Files (or Start beside `api` in the status bar's language server menu, or "Turn on for api" in the PROBLEMS panel). The chip turns to "LSP on", the status bar shows "Starting rust-analyzer…" with a spinner, then a green lightning icon and "1".

**Why this priority**: A language server runs code from the folder (build scripts, proc macros), so nothing else in this feature may happen until the user opts in (constitution III). Every other story needs a running server.

**Independent Test**: Open a Rust folder with servers off; check that no server process exists. Press the chip, accept the warning, and see the server start, its progress, and the status bar item count it. Press it again; the process is gone.

**Acceptance Scenarios**:

1. **Given** a folder whose resolved settings turn language servers off (the default), **When** it is opened and files in it are opened, **Then** no server process is started for it.
2. **Given** the Files chip, the folder's Start / Stop button in the status bar's language server menu, the "Turn on for api" link in the PROBLEMS panel or the palette command "Language servers: turn on/off for <folder>", **When** the user uses any of them, **Then** that folder's master switch flips, `<folder>/.coris/settings.toml` is written with `[lsp] enabled = true|false` (other content of the file kept), and every place that shows the state follows.
3. **Given** a folder that is not trusted, **When** the user turns its servers on, **Then** the warning dialog of `Dialogs.dc.html` asks first; Cancel leaves everything off and writes nothing, confirming turns them on and does not by itself mark the folder trusted.
4. **Given** servers turned on, **When** a file of a language with a known server is open in that folder (or opens later), **Then** that server starts for the folder, at most one per folder and server, and the status bar's language server item (design `2a56330`) shows a lightning icon (14 px) and the number of running servers in the workspace: `success` when some run, `muted` grey when none run; its tooltip reads "N language servers running in <workspace>".
5. **Given** a starting server, **When** the status bar renders, **Then** a spinner and "Starting <server>…" (`muted`) stand before the icon, which turns `warning` yellow; once the server reports progress, its own message replaces the text (for example "rust-analyzer: indexing 34/120") until the work ends.
6. **Given** servers turned off, or `[lsp.servers.<name>] enabled = false` written by hand, **When** the setting changes on disk or from a switch, **Then** the affected servers stop within 2 seconds, their diagnostics disappear, and no restart of the app is needed.
7. **Given** a server program that cannot be found or fetched (User Story 7), or exits at start, **When** it fails, **Then** its row in the language server menu (scenario 11) has a `danger` dot and "Failed", its submenu shows the reason and Restart Server, and the status bar icon is `danger` until no server has failed; nothing is retried in a loop.
8. **Given** a running server that crashes, **When** it exits unexpectedly, **Then** it is restarted once automatically with the open buffers sent again; a second crash within 1 minute leaves it in the failed state of scenario 7.
9. **Given** the palette, **When** the user runs "Language servers: restart for <folder>", **Then** that folder's servers stop and start again and their diagnostics are rebuilt.

10. **Given** the status bar's language server item, **When** the user presses it, **Then** a menu (380 wide, `elevated` background, `border` outline, radius 8) opens above the status bar, right-aligned with the item, headed "LANGUAGE SERVERS · <workspace>"; a click outside or Escape closes it.
11. **Given** the menu, **When** it renders, **Then** each workspace folder has a 28-high row: its name (600 weight), its language in `muted`, then on the right "N of M running" (" · 1 starting" while one starts) or "Stopped", and a Stop / Start button (20 high, `border` outline, tooltip "Stop the language servers of <folder>"); under it, one 26-high row per server the folder would run, indented 22, with a 7 px status dot (`success` running, `warning` starting, grey stopped), the server name, "Starting…" or "Stopped" when not running, and a "›".
12. **Given** a folder's Stop / Start button, **When** pressed, **Then** it does what the folder's Files chip and its switch in Settings › Language servers do (scenario 2): the three always show the same state.
13. **Given** a server row, **When** pressed, **Then** a 210-wide submenu opens to its left: its state ("Running · 4 min", "Starting…", "Stopped", "Failed: <reason>"), a separator, View Logs (the server's stderr and protocol log in a read-only editor tab), Restart Server, and Stop Server (Start Server when stopped). Stopping one server lasts until it is started again or Coris restarts; it does not write settings. Starting a server of a stopped folder turns the folder on first (scenario 2, with scenario 3's warning when not trusted).
14. **Given** the end of the menu, **When** it renders, **Then** after a separator come Restart All Servers and Stop All Servers (every folder of the workspace, as scenario 9 and scenario 12 per folder), and after another separator "Language Server Settings…", which opens Settings at Language servers (`007-settings`).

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
5. **Given** diagnostics in the folder of the active file, **When** the status bar renders, **Then** it shows the error count after a `danger` dot and the warning count after a `warning` triangle; with servers off both read 0.
6. **Given** diagnostics that a server reports for files that are not open (for example after a build check), **When** they arrive, **Then** they count in the status bar and show in the PROBLEMS panel, and they appear in the text when that file is opened.

---

### User Story 3 - The PROBLEMS panel (Priority: P2)

The developer opens the PROBLEMS panel under the code and sees every problem in the folder, errors first, and clicks one to go to it.

**Why this priority**: Agents change many files; one list of what is broken is faster than opening each file. It builds on User Story 2.

**Independent Test**: With two files holding an error and a warning, open the panel from the status bar counts; both rows show; clicking each opens its file at the right line and column.

**Acceptance Scenarios**:

1. **Given** the status bar counts, **When** the user presses them, **Then** the PROBLEMS panel of `Main.dc.html` opens under the editor (or closes if it is open), with the heading "PROBLEMS · <count>".
2. **Given** problems, **When** the panel renders, **Then** each row shows the severity mark (`danger` dot or `warning` triangle), the message on one line, and "<file> <line>:<column> · <source>" in `muted` (the file is left out for the active file, as in the design); errors come before warnings, then by file and position.
3. **Given** a row, **When** the user clicks it or presses Enter on it, **Then** the file opens (or its tab is selected) with the cursor at the start of the diagnostic.
4. **Given** language servers off for the folder of the active file, **When** the panel renders, **Then** it reads "Language servers are off for <folder>, so there are no diagnostics." with the "Turn on for <folder>" link of User Story 1.
5. **Given** servers on and no problems, **When** the panel renders, **Then** it reads "No problems in <folder>."
6. **Given** a row's "Send to agent" button, **When** it renders, **Then** it is drawn as in the design and does nothing until agent sessions exist (Deviations).

---

### User Story 4 - Hover for types and docs (Priority: P2)

The developer rests the mouse on `payments::refund` and a popover shows its signature and doc comment, with code highlighted.

**Why this priority**: Reading unfamiliar or agent-written code is mostly asking "what is this?"; hover answers it without leaving the line.

**Independent Test**: With servers on, rest the mouse on a function call; the popover shows the signature within half a second; move away and it closes.

**Acceptance Scenarios**:

1. **Given** servers on, **When** the mouse rests on a word for 300 ms, **Then** a popover opens next to it with the server's answer: code blocks highlighted in the file's language, other text as formatted docs (headings, lists, links, inline code).
2. **Given** the cursor in the text, **When** the user presses the "Show hover" shortcut, **Then** the same popover opens at the cursor.
3. **Given** a word that has a diagnostic, **When** the popover opens, **Then** the full diagnostic messages come first, above the server's hover answer.
4. **Given** an open popover, **When** the mouse moves into it, **Then** it stays open and its text can be selected and copied; it closes when the mouse leaves both the word and the popover, on Esc, or on typing.
5. **Given** a server with no answer for that position, **When** the mouse rests there, **Then** no popover (and no empty box) appears.
6. **Given** a long answer, **When** it renders, **Then** the popover is at most half the window high and scrolls.

---

### User Story 5 - Go to definition and find references (Priority: P2)

The developer Cmd/Ctrl-clicks `RefundRequest` and lands on its definition in `models.rs`, presses Ctrl - to come back, then presses Shift F12 on `refund_order` to see every place that calls it.

**Why this priority**: Following code across files is the other half of reading it.

**Independent Test**: With servers on, F12 on a call jumps to the function in another file; Ctrl - returns to the call; Shift F12 on the function lists its call sites and each opens at its line.

**Acceptance Scenarios**:

1. **Given** the cursor on a symbol, **When** the user presses F12, **Then** the definition's file opens (or its tab is selected) with the cursor on the definition, scrolled into view.
2. **Given** the mouse over a symbol, **When** the user holds Cmd (macOS) or Ctrl (Linux), **Then** the symbol is underlined in `accent` as a link and the pointer changes; a click goes to its definition.
3. **Given** a symbol with several definitions, **When** the user goes to its definition, **Then** a list of the targets ("<file> <line>" and the line's text) opens at the cursor, and picking one goes there.
4. **Given** the cursor on a symbol, **When** the user presses Shift F12, **Then** a references list opens in the Search tab of the right sidebar in the result style of `010-search` (one group per file, one row per reference with the line's text and the name highlighted), titled "References to <name>"; clicking a row opens the file at that reference.
5. **Given** a jump made by scenarios 1 to 4, **When** the user presses Ctrl - (Go back) or Ctrl Shift - (Go forward), **Then** the cursor returns to the previous / next place, reopening its file if its tab was closed; Go back and Go forward work across files.
6. **Given** a definition outside the workspace folders (a dependency or the standard library), **When** the user goes to it, **Then** it opens in a read-only tab marked "read only" in the path bar; typing in it does nothing, and its folder's settings are not read.
7. **Given** no definition or no references, **When** the user asks, **Then** a short message says "No definition found for <name>" or "No references found for <name>" and nothing moves.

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
2. **Given** a download, **When** it runs, **Then** it happens only after the user turned servers on for some folder, the status bar shows "Downloading <server>…" with progress, the file comes from the server project's official releases for this platform and architecture, it is checked against the published checksum (or rejected when none matches), and it is stored under Coris's data folder, never inside the workspace.
3. **Given** a download that fails (offline, server unreachable, checksum mismatch, disk full), **When** it fails, **Then** the server enters the failed state of User Story 1 with the reason and a Retry action; nothing partly downloaded is ever run.
4. **Given** a downloaded server, **When** Coris starts it and its last update check is older than one day, **Then** Coris looks for a newer release in the background; a newer one is downloaded and verified while the current one keeps running, used from the next start (or Restart), and older copies are removed once the new one starts successfully.
5. **Given** the user setting that turns automatic downloads off, **When** a built-in server has no program in settings or on `PATH`, **Then** nothing is downloaded and the failure says "<server> is not installed" with the setting to change.
6. **Given** a user-declared server in settings (a name, a program with arguments, and the file extensions or file names it serves), **When** a folder with servers on opens a matching file, **Then** that server starts for the folder like a built-in one, and its diagnostics, hover, navigation, symbols and completion work in the same way; a declared server is never downloaded.
7. **Given** a declared server for extensions a built-in server also serves, **When** both are enabled, **Then** both run and their diagnostics are shown together; hover, definition and completion come from the declared server first.
8. **Given** a declared server or a program path in a folder's `.coris/settings.toml`, **When** the folder's servers are off, **Then** nothing is started, exactly as for built-in servers; the warning dialog of User Story 1 names the program that will run.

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
5. **Given** an open menu, **When** the user presses Enter or Tab, **Then** the selected item replaces the typed word, any extra edits the item brings (such as an import at the top of the file) are applied, and one undo removes all of it.
6. **Given** an item with placeholders (such as a function's arguments), **When** it is inserted, **Then** the first placeholder is selected, Tab moves to the next and Shift Tab to the previous, and Esc or typing elsewhere ends it.
7. **Given** an open menu, **When** the user presses Esc, moves the cursor away, or the editor loses focus, **Then** the menu closes and nothing is inserted.
8. **Given** a slow server, **When** the user keeps typing, **Then** typing is never held back by the menu, and a list that arrives for an older position is dropped.

### Edge Cases

- A file that belongs to two workspace folders (nested roots) is handled by the server of the innermost folder only, so its diagnostics are not doubled.
- A folder with no known server for its files: its chip still switches the setting, its row in the language server menu reads "No language server" with no server rows, and nothing starts.
- Two folders in one workspace that both turn servers on get two separate server processes, one per folder, as `docs/ARCHITECTURE.md` keys them.
- A file opened, edited and closed without saving: the server is told the file is closed and goes back to the disk text, so its diagnostics follow the disk again.
- A file that an agent or another tool changes on disk while it is open and clean: the reloaded text (`018-editor`, User Story 4) is sent to the server like an edit; files not open that change on disk are reported to the server as changed, created or deleted.
- An answer that arrives after the text it was asked about has changed (hover, definition, references) is dropped, not shown at a wrong place.
- A server that stops answering: requests the user is waiting for (hover, definition, references) give up after 10 seconds with "rust-analyzer did not answer"; the editor never blocks on a server.
- A refused file (binary, over 5 MiB, not UTF-8; `018-editor`, User Story 5) is never sent to a server; a definition inside one shows the refusal message instead of opening.
- Closing a workspace or removing a folder stops its servers; quitting Coris stops every server, and no server process outlives the app.
- Settings edited by hand to an invalid value: the switch reads the last valid value, as `001-app-shell` does for the chip.
- A server that sends messages for files outside its folder: they are ignored.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: A language server MUST start only for a folder whose resolved settings turn it on (`[lsp] enabled` and the server not disabled); the default is off, and opening a folder, a file, the palette or the PROBLEMS panel MUST NOT start one (constitution III).
- **FR-002**: The Files chip, the folder's button in the status bar's language server menu, the PROBLEMS panel link and a palette command MUST each switch a folder's language servers, writing only the `[lsp] enabled` key of `<folder>/.coris/settings.toml` and keeping the rest of the file.
- **FR-003**: Turning servers on for a folder that is not trusted MUST show the warning dialog first and MUST do nothing on Cancel.
- **FR-004**: Settings changes (from a switch or from the file on disk) MUST start or stop the affected servers within 2 seconds without restarting the app.
- **FR-005**: There MUST be at most one process per (folder, server); a file MUST be served by the server of the innermost folder that holds it.
- **FR-006**: Each server's state (off, starting with progress, running, failed with a reason) MUST be shown in the status bar's language server item and its menu, for every folder of the workspace (User Story 1, scenarios 4, 5, 10–14); a failed server MUST offer Restart, a crashed server MUST be restarted once automatically, and no server MUST be restarted more than once per minute without the user asking.
- **FR-007**: Open buffers MUST be kept in step with the server as the user types, saves, reloads and closes, and files that change on disk MUST be reported, so every answer reflects the text on screen.
- **FR-008**: Diagnostics MUST be drawn in the editor (underline by severity, error tint and bar, end-of-line message, gutter mark) and MUST move with edits until replaced.
- **FR-009**: F8 and Shift F8 MUST move to the next and previous diagnostic in the file.
- **FR-010**: The status bar MUST show error and warning counts for the folder of the active file; pressing them MUST toggle the PROBLEMS panel.
- **FR-011**: The PROBLEMS panel MUST list the folder's diagnostics, including those for files that are not open, sorted by severity then file and position, and MUST open a file at a problem on click or Enter.
- **FR-012**: Resting the mouse 300 ms on a symbol, or the "Show hover" shortcut, MUST show the server's hover answer with highlighted code and the diagnostics at that position; nothing MUST show when there is no answer.
- **FR-013**: F12 and Cmd/Ctrl click MUST go to a definition (a list when there are several), Shift F12 MUST list references in the Search tab, and Ctrl - / Ctrl Shift - MUST go back and forward through these jumps across files.
- **FR-014**: Files outside the workspace folders reached by navigation MUST open read only and MUST NOT have their settings read or any server started for them beyond the one that answered.
- **FR-015**: With servers on, the path bar MUST end with the chain of symbols that enclose the cursor; each part MUST move the cursor to that symbol when clicked.
- **FR-016**: Answers that arrive after their text has changed MUST be dropped; requests the user waits for MUST time out after 10 seconds with a message; the editor MUST stay responsive while a server is slow or busy.
- **FR-017**: Closing a workspace, removing a folder, or quitting MUST stop the servers involved; no server process MUST outlive Coris.
- **FR-018**: Language server protocol types MUST NOT appear in the public API of any crate other than `coris_lsp`, and server management MUST live in core crates with no GPUI dependency (constitution I, V).
- **FR-019**: File contents and server messages MUST NOT be sent anywhere outside the machine; server output kept for troubleshooting MUST stay local; a download or update check MUST send nothing about the user or the workspace beyond the request for the release (constitution IV).
- **FR-020**: Sizes, colours, spacing and labels MUST come from `corisdev/coris-design` @ `caee77e`; where the design has no value (hover popover, definition list, failure state), the existing popover, menu and banner styles of earlier features MUST be reused.
- **FR-021**: For a built-in server, Coris MUST use the program set in settings, else one on `PATH`, else its own downloaded copy, and MUST download one only when none exists, only after a folder turned servers on, and only when automatic downloads are not turned off.
- **FR-022**: A downloaded program MUST come from the server's official releases for the current platform, MUST match its published checksum before it is ever run, and MUST be stored under Coris's data folder; a failed or partial download MUST NOT be run.
- **FR-023**: Downloaded servers MUST be checked for updates at most once a day, updated in the background without stopping the running copy, and older copies MUST be removed after the new one starts.
- **FR-024**: Users MUST be able to declare a server in settings with a name, a program and arguments, and the files it serves; a declared server MUST follow the same per-folder switch, trust warning and lifecycle as built-in servers and MUST NOT be downloaded.
- **FR-025**: With servers on, completion MUST open on the server's trigger characters, on word characters and on Ctrl Space, MUST filter locally as the user types, MUST show the selected item's docs, and MUST insert on Enter or Tab with the item's extra edits and placeholders, as one undo step.

### Key Entities

- **Server definition**: a server's name as used in settings (`rust-analyzer`), the file extensions and file names it serves, and how to start it; built in (with where its releases come from) or declared by the user.
- **Installed server**: a downloaded copy of a built-in server: its version, where it is stored, its checksum, and when updates were last checked.
- **Completion item**: label, kind, detail, documentation, the text to insert (with placeholders), and extra edits.
- **Server instance**: one definition running for one folder; its state (off, starting, running, failed), the latest progress message, the failure reason, and the open documents it knows.
- **Diagnostic**: file, range, severity (error, warning, information, hint), message, source and code; owned by the server instance that reported it.
- **Symbol**: name, kind (function, struct, method and the like), range, and its enclosing symbols; used for the path bar and later by the palette.
- **Location**: a file and a range; the result of a definition or reference request, and the unit of the jump history.
- **Jump history**: the ordered places the user jumped from and to, with a current position, per window.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: With servers off (the default), opening a folder and any number of its files starts no language server process, in 100% of test runs.
- **SC-002**: After the user turns a folder's servers off, or closes its workspace, or quits, no server process for it remains after 2 seconds.
- **SC-003**: Typing in a 1 MiB file with a running server adds no perceptible lag: Coris's own work per keystroke stays under 5 ms, as in `018-editor` SC-002.
- **SC-004**: Once a server has reported diagnostics, Coris shows them in the editor, the panel and the status bar within 100 ms.
- **SC-005**: A hover popover appears within 100 ms after the server answers, and never for a position the mouse has left.
- **SC-006**: In a Rust test folder, F12 lands on the correct definition and Shift F12 lists every reference for 100% of a fixed set of symbols covering functions, types, methods and modules across files.
- **SC-007**: A server that crashes, hangs or is missing never freezes the window; the user can keep editing and saving in every such test.
- **SC-008**: Compared with `Main.dc.html` @ `dae88b2` at 1440×900 with servers on, the error line, inline message, PROBLEMS panel, status bar counts, language server item and menu, and path bar symbol match in position, size and colour.
- **SC-009**: On a machine with no server installed, turning servers on for a Rust folder leads to a running server with no other step from the user, and later starts need no download, in every test run.
- **SC-010**: A downloaded file whose checksum does not match is never run, in 100% of test runs.
- **SC-011**: The completion menu appears within 100 ms after the server answers, and filtering it as the user types takes under 16 ms for 1,000 items.

## Assumptions

- The built-in servers are rust-analyzer for Rust and taplo for TOML, the two the design shows for `api`; every other server is declared by the user (User Story 7). Both publish release builds with checksums for macOS and Linux on x86-64 and arm64.
- Automatic downloads are on by default; the user setting that turns them off lives in the user layer only, so a folder cannot turn them on or off.
- Completion on word characters follows the server's own rules for when it has something to offer; Coris adds no completion source of its own (no words from the buffer, no snippets of its own).
- Servers are started with the folder as their working directory and the environment Coris itself was started with; Coris does not run the user's shell to load a per-folder environment.
- The "Show hover" shortcut is Cmd K Cmd I on macOS and Ctrl K Ctrl I on Linux (Zed's binding); all shortcuts here become rebindable with the keymap (`017-settings-keymap`).
- Trust comes from the trusted folder records `coris_workspace` already keeps; the page that edits them is `015-settings-permissions`.
- Diagnostics shown are those the server publishes; Coris does not run builds or linters itself.
- The 300 ms hover delay, 10 second request timeout, 2 second stop time and one-restart-per-minute rule are constants, not settings.
- Diagnostics are not saved between runs; they come back when the server starts again.

## Deviations

| Design | This spec | Why |
|---|---|---|
| "Send to agent" on a problem row | Drawn, does nothing | Agent sessions are M3/M6. |
| Green bar of agent-added lines and its legend | Not drawn | Needs agent edits (M6); not a language server feature. |
| Settings › Language servers section | Not built here | `007-settings`, Part B; it uses the same switch and server state. |
| Hover popover, definition list, references title, failure state, download progress, completion menu | Not in the design | Reuse earlier popover, menu, Search tab and banner styles (FR-020). |
