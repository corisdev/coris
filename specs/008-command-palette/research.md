# Research: Command palette

## R1. Part A and Part B together

- **Decision**: Build both parts in one pass. Sessions (`027`), files and the editor (`018`), Settings (`007`), Git Graph (`005`) and New session (`006`) already exist, so the palette lists real sessions, files and commands from the start. Symbols have no source yet: `coris_lsp` is a 59-line stub with no client. The palette takes a list of symbol items from the shell; in the app that list stays empty until `019-lsp` gives it running servers' `workspace/symbol` results (Clarification Q2). Window tests fill it from `sample.rs` to cover the SYMBOLS group, `@` and opening a symbol at its line.
- **Rationale**: `sample.rs` is already test-only (`#[cfg(test)]`). Building a sample stage first would mean writing throwaway code for data the app already has.
- **Alternatives**: Part A on sample data, then Part B. Rejected because the real sources already exist. A tree-sitter symbol index. Rejected by Clarification Q2.

## R2. Where the logic lives

- **Decision**:
  - `coris_workspace::palette` (new module): parsing the query (`>`, `@`), fuzzy matching and scoring, ranking and capping each group, the recent list and its storage in `StateStore`, and the text of a key binding.
  - `coris_project::files` (new module): listing a folder's files without blocking, skipping what the explorer skips.
  - `coris_ui::palette` (new module): the overlay, its keys and focus, the command catalog (GPUI actions), turning sessions, files and symbols into items, and the `Shell` methods that open, close and choose.
- **Rationale**: Constitution I and II. Matching, ranking and recents are plain logic tested without a window. `coris_workspace` already owns the state database where recents go, and depends on nothing from the other core crates, because items reach it as plain strings. Commands are GPUI actions, so the catalog cannot leave `coris_ui`.
- **Alternatives**: A new `coris_palette` crate. Rejected because there is no second user (Principle VI). Matching in `coris_project`. Rejected because sessions and commands are not project data, and the recents are workspace state.

## R3. Matching and ranking

- **Decision**: An in-house subsequence matcher, ignoring case (spec Assumptions), with no new dependency. Every query character must appear in order. To score a candidate:
  - find the leftmost complete match, then scan backward from its end to get the shortest window;
  - give points per matched character;
  - add bonuses for consecutive characters and for word starts (the start of the text, after `/ _ - . space`, or a lower-to-upper case change);
  - subtract a penalty for each gap.

  File candidates are the path relative to their folder. Matches inside the file name get a further bonus, so `refund` ranks `tests/refund.rs` above `src/refunds_old/mod.rs`. Ties go to the shorter text, then alphabetical order. Sessions match on their title and commands on their name. Each group keeps its 50 best (`GROUP_LIMIT`).
- **Rationale**: US3.1 asks for in-order, non-contiguous matching with the best first. The scorer is about 80 lines, and it ranks 100,000 paths in well under the 200 ms budget (SC-004) on a background thread. `coris_agent::matching_commands` (prefix, then contains) is too strict for paths.
- **Measured** (`ranking_100_000_paths_fits_the_keystroke_budget`, release build, Apple Silicon): `rank` over 100,000 paths takes 12–39 ms depending on the query.
- **Alternatives**: `nucleo-matcher` or `fuzzy-matcher`. Rejected as a new dependency for something this small. GPUI's `fuzzy` crate. Rejected because core crates cannot depend on GPUI.

## R4. Searching without blocking

- **Decision**:
  - **File index.** Opening the palette starts a background walk of each available folder (`coris_project::files::list_files`). The walk streams batches of relative paths into a per-folder `Arc<Vec<PathBuf>>` index held by the palette. The previous index, kept in `Shell` from the last open, is used until the new walk finishes, so the second open shows files at once.
  - **Ranking.** Each keystroke and each new batch starts a ranking task on the background executor over `Arc` snapshots of all sources. A generation counter drops results from stale tasks, and the shown results stay until fresh ones arrive.
  - **Highlight.** The highlight is held as the item's key (`ItemKey`), not as a row index. When results change, it stays on the same key if that key is still listed, otherwise it moves to the first row (FR-006).
- **Rationale**: Typing never waits on the file system or the scorer (US3.6). Sessions and commands are few, but running them through the same task keeps one code path.
- **Alternatives**: Keeping the index live from watcher events. Rejected because the watcher only covers expanded directories, so the index would go stale or the watching would have to be widened. A walk on open is simple and correct.

## R5. Which files are listed

- **Decision**: Use the same walk settings as the Search tab (`coris_project::search`): `.git` is never entered, links are not followed, hidden files are listed, and ignored files are skipped when that folder's "Hide ignored files" is on. The shell passes each folder's flag as it does for search (`Shell::sync_search`). Only files are listed, not directories.
- **Rationale**: FR-007 says "as the explorer does", and the explorer's rule is that per-folder flag.

## R6. Recently opened items

- **Decision**:
  - **Storage.** Recents go in the state database, in a new table `palette_recent (workspace_key, key, opened_at)`, which moves the schema to version 3. `key` is the item's `ItemKey` written as text, for example `session:<id>`, `file:<folder path>\0<relative path>`, `command:<id>` and `symbol:<path>\0<line>\0<name>`.
  - **Recording.** Choosing an item records it: an existing entry moves to the top, and only the newest 10 are kept (`PALETTE_RECENT_LIMIT`).
  - **Empty query.** The palette shows recents whose key still resolves to a current item, grouped and ordered as usual, newest first within each group. A bare `>` is the exception: it lists every available command in table order, which is what Ctrl Shift P opens to (US2.2). A bare `@` shows recent symbols.
  - **No saved workspace.** A workspace without a key keeps its recents in memory for the window's life.
- **Rationale**: Clarification Q1. The state database already holds per-workspace state (layout, sessions), and constitution III keeps app state out of the repository. A key that no longer resolves (a deleted session, a removed file or folder, a command that cannot run now) is dropped from the display but stays stored until it falls off the end. That costs nothing and needs no clean-up pass.
- **Alternatives**: Keeping recents in the layout JSON. Rejected because it mixes concerns and is rewritten on every layout save. Memory only. Rejected because recents would be lost on every restart.

## R7. Commands and their bindings

- **Decision**: `coris_ui::palette` holds the command table. Each entry has a stable id, an area label, a name, the action to dispatch and an availability check. All entries use actions that already exist; none gets a new key in this feature:

  | Area | Name | Action | Available when |
  |---|---|---|---|
  | Agent | New session | `Shell::open_new_session` | always |
  | App | Open settings | `settings::OpenSettings` | always |
  | App | Open folder… | `Shell::open_folder_dialog` | always |
  | Git | Show Git Graph | `graph::ShowGraph` | a folder is a git repository |
  | Search | Find in workspace | `search::FindInWorkspace` | a folder is open |
  | Terminal | New terminal | `terminals::NewTerminal` | a folder is open |
  | View | Split right | `split::SplitRight` | the Chat tab can split (`011`) |

  An entry's binding is looked up in the window keymap with `bindings_for_action_in_context` for the `Shell` context, so it shows the key actually bound now (FR-008, spec Assumptions). `palette::binding_label` formats it in the design's style: `cmd`/`ctrl` → `Ctrl`, `alt` → `Alt`, `shift` → `Shift`, the key upper-case, joined by spaces (`cmd-,` → `Ctrl ,`), which matches what the title bar already shows. A command whose check fails is not listed (spec Edge Cases).
- **Rationale**: Without the keymap of `017-settings-keymap`, the window keymap is the source of truth for "the commands the keymap binds". `New session` has no key because `cmd-n` is already "Reject hunk" in the shell context (`027`). Settling that conflict belongs to `017`, so the row shows no binding (recorded as a deviation).
- **Alternatives**: Listing every registered action. Rejected because it would show internal actions (`CommandUp`, `Copy`) that make no sense to run from the palette.

## R8. Opening, closing and focus

- **Decision**:
  - **Ctrl K.** `palette::TogglePalette` is bound to `cmd-k` on macOS and `ctrl-k` on Linux, with no key context, like Open settings, so it works from the editor and the composer.
  - **Ctrl Shift P.** `palette::OpenCommands` is bound to `cmd-shift-p` on macOS and `ctrl-shift-p` on Linux, also with no context (Clarification, as in VS Code). It opens the palette with `>` typed and the cursor after it. If the palette is already open, it replaces the query with `>` instead of closing. Neither key is bound anywhere else in Coris or gpui-component.
  - **Terminal on Linux.** `ctrl-k` and `ctrl-shift-p` join `terminals::KEYS_FOR_PROGRAMS` (`NoAction` in the `Terminal` context, `020` R13). A focused terminal keeps both keys for its program, for example the shell's kill-line; the title bar field still opens the palette from there.
  - **Opening.** The title bar's command field opens the palette on click. Opening saves `window.focused(cx)` and focuses the input.
  - **Closing.** Escape, a click on the backdrop, or Ctrl K again (not Ctrl Shift P) closes it and gives focus back to the saved handle (US1.6).
  - **Choosing.** Choosing an item closes the palette and gives focus to the shell, because the place focus was may not be shown after the item opens (Settings replaces the editor). It records the recent, then acts: it selects the session and shows the Chat tab, opens the file in the editor, opens the symbol's file at its line, or runs the command's `Shell` method directly. Running the method, rather than dispatching the action, does not depend on where focus is; the action is kept only to read its key binding.
  - **Shell focus.** At start nothing has focus, and a key dispatched with no focus never reaches the shell's action handlers. The shell therefore gets its own `FocusHandle`, held by an empty child (not the shell's own div, which would take focus on every click) and focused when the window opens. It is also where focus returns when the palette opened with nothing focused. As a side effect, Ctrl , now also works before anything was clicked.
- **Rationale**: This follows `branch_picker`, the existing overlay with a filter field, which handles up, down, Enter and Escape in `on_key_down`.

## R9. Layout and theme

- **Decision**: New `theme.rs` tokens taken from `CommandPalette.dc.html`:
  - `PALETTE_WIDTH` 640, `PALETTE_TOP` 96, `PALETTE_INPUT_HEIGHT` 48, `PALETTE_ROW_HEIGHT` 34, `PALETTE_KIND_WIDTH` 64;
  - `BACKDROP` black at `BACKDROP_ALPHA` 0.5 (FR-005);
  - `PALETTE_LIST_MAX_HEIGHT` 420, where the list scrolls and the highlighted row is kept in view with `ScrollHandle::scroll_to_item`.

  Existing tokens cover the rest: `RADIUS_POPOVER` 10, `TEXT_INPUT` 15, `TEXT_XS` 11, `TEXT_SM` 12, `PANEL`, `BORDER_STRONG`, `BORDER`, `SELECTED`, `MUTED` and `FOREGROUND_BRIGHT`.
  - Heading padding is 10/14/4 with letter-spacing 0.06em.
  - The footer has 16 gaps, 8/14 padding and a top `border` line.
  - Row details use the mono font at 12.
- **Rationale**: The design gives no list height. 420 fits 8 to 10 rows with headings and stays inside the 720 minimum window height. The design's screen is unchanged at `ec65498`, so the spec's reference `c6021cd` still holds.

## R10. Tests

- **Decision**:
  - **`coris_workspace` unit tests** (`palette`):
    - query parsing (plain, `>`, `@`, leading spaces after the prefix);
    - subsequence matching ignoring case, and non-matches;
    - ranking: word starts, file-name bonus, shorter first;
    - per-group cap and group order;
    - binding labels;
    - recents: touch, move to top, limit of 10, per workspace, a schema 2 database upgrading to 3.
  - **`coris_project` test** (`files`): `list_files` lists nested files, skips `.git`, skips ignored files only when asked, and stops on cancel.
  - **`coris_ui` window tests**, with a temporary folder, the fake agent and `sample.rs` symbols:
    - Ctrl K and a click on the field open the palette with the input focused;
    - Ctrl Shift P opens it reading `>` with all available commands listed, and when the palette is already open it switches the query to `>`;
    - Escape and a click on the backdrop close it and focus returns;
    - typing filters, and groups show in order with empty ones hidden;
    - `>` and `@` restrict the groups;
    - up and down cross groups, and Enter opens a file, selects a session, or runs Open settings;
    - with an empty query, recents show newest first;
    - "nothing matches" shows for no results;
    - a batch arriving late keeps the highlight on its item;
    - on Linux, `ctrl-k` and `ctrl-shift-p` do nothing in a focused terminal (the `020` R13 check).
- **Rationale**: Covers SC-003 and constitution II.

## R11. Deviations from the design

To be recorded in the spec's table during implementation:

- `payments.rs · contains refund` is not shown, because FILES does not match contents (Clarification Q3).
- `Language servers: turn off for api` is not listed, because language servers come in `019-lsp`.
- `Refresh graph` reads `Show Git Graph`, because that is the action that exists.
- `New session` shows no `Ctrl N`, because the key is taken (R7).
- The SYMBOLS group is empty in the app until `019-lsp` (Clarification Q2).

---

# Part C: quick pick and command center (design `de6c5d2`, `b0b3d17`)

Planned on 2026-12-13 for User Stories 4 to 6 and FR-010 to FR-015. R1 to R11 describe what is built and stay valid except where a decision below replaces them.

## R12. What this increment builds, and what other specs own

- **Decision**: This increment turns the built palette into the quick pick. It covers:
  - the command center (Back, Forward, the 420 box) in `title_bar.rs`;
  - the three modes and the five prefixes;
  - the per-window back/forward history;
  - the commands renamed to "Category: Name", plus the commands of the new actions;
  - the Recent mode over the existing `recent` table;
  - the key changes (Ctrl K off; Ctrl P, Ctrl R, Ctrl Shift O, Back and Forward on).

  It does not build:
  - the menu labels or the menus (`035-menu-bar`);
  - registering every menu item as a command (FR-012). That needs the menus. This increment gives each command a category, a name and an availability with a reason, so `035` only adds table entries;
  - "Go to Symbol in Workspace…" (Ctrl T): `019-lsp` and the Go menu;
  - removing the workspace chip. `001` Clarifications (2026-12-13) remove it only when `035` gives its items a home, so the chip and the box both show the name until then (deviation);
  - Ctrl N for New Session (`017` FR-008a, `030`).
- **Rationale**: `003` US5.4 and `035` both name this spec as the owner of the command center's behavior. FR-012 cannot be tested without menus.
- **Alternatives**: Building the menu labels here. Rejected because that is `035`'s whole first story.

## R13. Modes and prefixes

- **Decision**:
  - The palette has a **mode**: Files, Commands or Recent.
  - In Files mode the first character of the input picks the scope:
    - `>` gives Commands, so typing `>` switches mode, as in the design's script;
    - `%` gives Text;
    - `#` gives Sessions;
    - `@` gives Symbols (the active editor's);
    - `?` gives Help;
    - anything else gives Files (sessions and files together).
  - Recent mode has no prefixes: the whole input filters.
  - `coris_workspace::palette::Query::parse` gets the new prefixes. `Scope` becomes `Files`, `Commands`, `Sessions`, `Symbols`, `Text` and `Help`. `All` goes, because nothing searches every group any more.
  - Per scope:
    - **Text** (`%`): shows one row, "Search for '<text>' in files". Enter hands the text to the Search view (`010-search`): `Shell::find_in_workspace` plus `Search::set_query`, which exists for the visual test; its `#[cfg(feature = "visual-test")]` is removed.
    - **Help** (`?`): lists the mode rows again, each with its prefix. Choosing a row sets that prefix (US4.5).
    - **Symbols** (`@`): keeps only the symbols whose path is the active editor tab's file. The source stays `Shell.palette_symbols`, empty in the app until `019-lsp` (Clarification Q2) and filled by tests.
  - **Backspace on the prefix**: Backspace on a lone prefix (`>`, `%`, `#`, `@`, `?`) clears it and returns to Files mode (US5.3). It is the ordinary edit, since an empty input is Files mode.
  - **Placeholders**: the design's text, except that Files reads "Search files and sessions by name". The design's "(append : to go to line or @ to go to symbol)" promises `:line` and a file-then-symbol query, which the spec does not ask for (deviation).
- **Rationale**: Prefix parsing is plain logic and stays in the core with unit tests (constitution I, II). Workspace symbols move to Ctrl T in `019` (Clarifications 2026-12-13), so `@` narrows to the editor.
- **Alternatives**: Keeping `Scope::All` for Ctrl T. Rejected because Ctrl T is `019`'s, and it can add the scope it needs then.

## R14. One list instead of groups

- **Decision**:
  - **No headings.** The quick pick shows one list in every mode (design).
  - **Files scope with text.** Sessions and files are ranked as before (R3, `GROUP_LIMIT` each) and then merged by score, highest first. Ties go to sessions, then to the R3 tie rules. `rank` returns this merged order for `Scope::Files`; the other scopes have one group, so their order is unchanged.
  - **Files scope, empty input.**
    - First come the seven mode rows (US4.3), with a separator under them.
    - Then come the recent sessions and files, newest first, mixed. `recent_order` no longer groups them.
    - The first recent row carries the tag "recently opened".
  - **Commands scope, empty input.**
    - First come the recently used commands that are still in the table, newest first.
    - Then the rest, in table order.
    - The first row carries "recently used" when it is a recent one.
    - Recents keep using `palette_recent` (R6). `PALETTE_RECENT_LIMIT` stays 10 and the schema stays 3.
  - **Sessions scope** (`#`): all open sessions when the input is empty, then filtered.
  - **Rows.**
    - Session rows read the title, then "session · <folder> · <agent>".
    - File rows read the file name, then "<folder> · <parent path>". With one folder the parent path is shown alone; a file at the folder root shows the folder name only (design: "Cargo.toml · api").
    - Mode rows read the name, the prefix in mono, and key caps on the right.
  - **Highlight.** Up and Down move through mode rows and items as one list. The highlight is kept by key (R4); a mode row's key is its prefix.
- **Rationale**: This follows the design's script. Merging needs no new scorer.
- **Alternatives**: Interleaving by recency while the user types. Rejected because the best match should come first (US3.1).

## R15. Commands: "Category: Name", availability with a reason

- **Decision**:
  - `PaletteCommand` gets `category` in place of `area`. Its name is the part after the colon, and the row shows "Category: Name". The matcher scores the full text, so "pull" and "git pull" both match.
  - `available` becomes `fn(&Shell, &App) -> Result<(), &'static str>`.
  - Every command is listed. Choosing an unavailable one keeps the quick pick open and shows a warning: "<Category: Name> is not available: <reason>" (US5.2).
  - This replaces R7's "not listed" and the spec's edge case "it is not listed". The spec should be corrected to match US5.2 (see the plan's notes).
  - Ids stay stable, so stored recents still resolve. The table becomes:

  | Id | Row | Action (binding shown) | Unavailable when |
  |---|---|---|---|
  | `agent.new_session` | Agent: New Session | `NewSession` | — |
  | `app.open_settings` | Preferences: Open Settings | `OpenSettings` | — |
  | `app.open_folder` | File: Open Folder… | — | — |
  | `file.open_workspace` | File: Open Workspace from File… | — | — |
  | `file.open_recent` | File: Open Recent… | `OpenRecent` | — |
  | `workspace.add_folder` | Workspaces: Add Folder to Workspace… | — | no workspace open |
  | `git.show_graph` | Git Graph: Show Graph | `ShowGraph` | no folder is a git repository |
  | `search.find_in_workspace` | Search: Find in Files | `FindInWorkspace` | no folder open |
  | `terminal.new_terminal` | Terminal: New Terminal | `NewTerminal` | no folder open |
  | `view.split_right` | View: Split Right | `SplitRight` | already split |
  | `go.file` | Go: Go to File… | `GoToFile` | — |
  | `go.session` | Go: Go to Session… | — | — |
  | `go.symbol_in_editor` | Go: Go to Symbol in Editor… | `GoToSymbolInEditor` | no editor tab active |
  | `go.back` | Go: Back | `GoBack` | nothing behind |
  | `go.forward` | Go: Forward | `GoForward` | nothing ahead |

  - The design's other rows (Git: Pull (Rebase), Session: Clear Conversation, …) belong to their own specs or to `035` (sample data, `DESIGN-SYNC.md`).
  - "Workspaces: Remove Folder from Workspace…" needs a folder picker, and `035` adds it with the File menu. Until then the Explorer's root-row menu removes a folder (`001`).
  - Bindings are read as in R7. Key caps split the label on spaces: "Ctrl Shift P" gives three caps.
- **Rationale**: US5.1 asks for "Category: Name". US5.2 says a disabled command says why, which needs it to be listed.
- **Alternatives**: Hiding unavailable commands, as VS Code does. Rejected because of US5.2.

## R16. Recent mode

- **Decision**:
  - **Source.** `StateStore::recent(RECENT_LIMIT)`, the list the workspace chip and the startup already use (20 entries). The workspace open in this window is left out.
  - **Rows.**
    - A row is a workspace when its stored key is a `file:` key, else a folder. `coris_workspace::state::RecentWorkspace` gets `is_workspace_file()`.
    - The name is followed by " (Workspace)" for a workspace.
    - The path is the parent directory, with the home directory shown as `~` by the existing `settings_view::short_path`.
    - The icon is the workspace or folder glyph. The first row carries "folders & workspaces".
  - **Filtering.** The scorer runs on "name path".
  - **Removing.** × on the pointed row (and on the highlighted row) calls `forget_recent`. The row leaves the list, the highlight moves to the next row, and nothing on disk is touched (FR-013).
  - **Opening in this window.** Enter or a click resolves the unsaved tabs first (`resolve_unsaved` over all dirty docs, as closing does), then `startup::open_path` and `Shell::open_workspace`, then `touch_recent`. A path that no longer opens shows a warning and stays listed, so the user can remove it.
  - **Opening in a new window.** Ctrl+Enter (⌘↩ on macOS) or a Ctrl/⌘ click calls `open_main_window(Boot::open(Some(path)))`, which `run` already uses. This window is left as it is.
  - **Trust.** Opening runs nothing in the folder (FR-014). `open_workspace` already only reads the folder and its settings, and trust stays in SQLite (constitution III).
- **Rationale**: FR-013 asks for a per-user list outside the settings layers. The state database already holds exactly this list.

## R17. Back and forward history

- **Decision**: The spec's open question is answered here with its recommended option: a history of places per window, where a jump of more than 10 lines in one file counts as a new place. **It needs the user's confirmation before tasks.**
  - **Core.** A new module `coris_workspace::nav` holds `Place` (`File { path, line }` or `Session(String)`) and `History`, with `visit`, `back`, `forward`, `can_back`, `can_forward` and `NAV_LIMIT` (50).
  - **`visit(place)`.**
    - When the current place is the same file within `NAV_JUMP_LINES` (10) lines, `visit` only updates the line.
    - Otherwise it drops every place ahead, pushes the place, and trims the oldest beyond the limit.
  - **`set_line(line)`.** Updates the current File place's line without pushing, so Back returns to where the caret was.
  - **Recording.**
    - `Shell` calls `set_line` with the editor's `cursor_line` before each visit.
    - It calls `visit` when an editor tab becomes active (`select_doc`), when a file opens at a line (search match, symbol, palette), and when a session's Chat tab is shown (`select_session`).
    - Caret moves by typing or clicking inside a file are not recorded. Only jumps the app makes are. This is simpler than VS Code, which also records far clicks.
  - **Going back or forward.**
    - The shell moves the history position and shows the place: it reopens a closed file and sets its line, or selects the session.
    - A place whose target is gone (a deleted file, a closed session) is skipped. If nothing remains in that direction, nothing happens.
    - Showing a place does not record a visit.
  - **Lifetime.** In memory, per `Shell`. It is not persisted and is cleared when the workspace changes.
  - **Buttons.** Back is dimmed when `!can_back` and Forward when `!can_forward` (US4.1; the design shows only Forward dimmed, as its sample has nothing ahead). Each button has a tooltip naming its key.
- **Rationale**: The history is plain logic with clear rules, so it goes in the core with unit tests. The only GPUI work is recording and showing places.
- **Alternatives**: Recording every caret move through editor events. Rejected for now: `Editors` emits no caret events, and the spec's rule is met for the app's own jumps.

## R18. Keys

- **Decision**:

  | Action | macOS | Linux | Opens |
  |---|---|---|---|
  | `palette::GoToFile` | `cmd-p` | `ctrl-p` | Files mode (now with mode rows) |
  | `palette::OpenCommands` | `cmd-shift-p` | `ctrl-shift-p` | Commands mode on `>` |
  | `palette::OpenRecent` (new) | `ctrl-r` | `ctrl-r` | Recent mode (design: ⌃R on macOS) |
  | `palette::GoToSymbolInEditor` (new) | `cmd-shift-o` | `ctrl-shift-o` | Files mode on `@` |
  | `palette::GoBack` (new) | `ctrl--` | `ctrl-alt--` | — |
  | `palette::GoForward` (new) | `ctrl-shift--` | `ctrl-_` (Ctrl Shift -) | — |
  | `palette::TogglePalette` | none | none | Kept for the box click and for user keymaps that name it; unbound by default (FR-010) |

  - **While open.** Each opening key switches the open quick pick to its mode, as Ctrl Shift P does now (R8).
  - **Closing.** Escape or a click outside closes. The design has no backdrop, so a transparent full-window layer catches the click (US4.2).
  - **Back and Forward on macOS.** They use VS Code's macOS keys (⌃- and ⌃⇧-) instead of ⌥← and ⌥→. On macOS, ⌥← and ⌥→ move by word in the editor, the composer and every input; binding them with no context would take that away. The button tooltips and the mode rows show the real binding (R7), so the UI stays truthful. This is a deviation from the design's label. On Linux they are VS Code's Linux keys too, Ctrl Alt - and Ctrl Shift - (changed from the design's Alt ← / Alt → by the user, 2026-12-21); GPUI on Linux reports Ctrl Shift - as `ctrl-_`, so that is the binding.
  - **Terminal.**
    - On Linux, `ctrl-r`, `ctrl-shift-o`, `ctrl-alt--` and `ctrl-_` (readline's undo) join `KEYS_FOR_PROGRAMS`. `ctrl-k` leaves the list, because nothing binds it any more.
    - On macOS, `ctrl-r` is a plain Ctrl key that shells use (reverse search). It gets the same `NoAction` in the `Terminal` context, through a short macOS list beside `KEYS_FOR_PROGRAMS`.
  - **Keymap page** (`keymap_view.rs`):
    - The entries gain Open recent, Go to symbol in editor, Go back and Go forward.
    - "Open command palette" (`TogglePalette`) reads "Not set".
    - This delivers `017` FR-008a except Ctrl N.
- **Rationale**: FR-010 and US4 to US6. Keeping `TogglePalette` avoids breaking a user's `keymap.json` that names it.
- **Alternatives**: `alt-left` on macOS as the design writes. Rejected because of the conflict above.

## R19. Layout and theme

- **Decision**: These come from `CommandPalette.dc.html` and `Main.dc.html` at `de6c5d2`. The tokens of R9 that only the old overlay used (`PALETTE_TOP`, `PALETTE_INPUT_HEIGHT`, `PALETTE_ROW_HEIGHT`, `PALETTE_KIND_WIDTH`, `BACKDROP`, `BACKDROP_ALPHA`) are removed, after checking nothing else uses them.
  - **Command center.**
    - Back and Forward are 26 × 26 icon buttons, radius `RADIUS_ICON_BUTTON` (5), with a 16 icon in `muted`. A disabled one is `subtle` at 0.6 opacity. Gap 2.
    - The box is `COMMAND_FIELD_WIDTH` (420) × `FIELD_HEIGHT` (26), 4 left of the buttons, radius 6, `sunken`, with a `border-strong` outline.
    - It holds a search icon (13, `muted`) and the name at 12 in `foreground`, centred and cut with an ellipsis.
    - The spec says the outline is `border` and the name `muted`, but the design's values are `#3e4452` (`border-strong`) and `#abb2bf` (`foreground`). The design decides colors (`DESIGN-SYNC.md`), so the spec's US4.1 wording should be corrected.
    - Name: "<name> (Workspace)" for a saved workspace file, the folder name for a single folder, and "No workspace open" with no folder (FR-015).
  - **Quick pick.**
    - `QUICK_PICK_WIDTH` 600, top `QUICK_PICK_TOP` 4, centred on the window. Background `panel`, `border-strong` outline, radius `RADIUS_CARD` (8).
    - A shadow 0 10 30 black at `QUICK_PICK_SHADOW_ALPHA` 0.45.
  - **Input.**
    - Padding 6/6/5. The box is `QUICK_PICK_INPUT_HEIGHT` 28 high, padding 0 8, radius 5, `sunken`, with a `primary` outline.
    - Text at 13; the placeholder in `subtle`.
    - In Commands mode a mono `>` sits before the input. The input keeps the `>` as its first character so Backspace can remove it; the prefix is drawn by the input itself.
  - **Rows.**
    - `QUICK_PICK_ROW_HEIGHT` 24, margin 0 6, padding 0 10, radius 4, gap 8, at 13 in `foreground`. The name is in `foreground-bright`.
    - The detail is at 12 in `muted`, cut with an ellipsis.
    - The tag is at 11.5 (`TEXT_BRANCH`) in `muted`. A 16-wide icon slot holds the session dot or the file, folder or workspace icon.
    - The highlighted row has a `selected` background; the pointed row has `elevated`.
  - **Key caps.** 18 high, min 14 wide, padding 0 4, radius 4, `elevated` with a `border-strong` outline, mono at 10.5. They are a new `widgets::key_cap`; `composer::keycap` and `keymap_view::key_caps` have other sizes, so they are left alone.
  - **Separator.** 1 `border-strong`, margin 3 0.
  - **List.** At most `QUICK_PICK_LIST_MAX_HEIGHT` 640 high; it scrolls with the highlighted row kept in view (R9). 640 is below the 720 window minimum minus the top and input.
  - **"No matching results".** At 13 in `muted`, padding 6 14.
  - **Footer.**
    - Padding 5 8, gap 4, at 11.5 in `muted`, with a 1 `border` line above.
    - Three 22-high buttons, radius 4, `elevated` on hover. The current mode's button reads `foreground-bright`. A click switches mode.
    - "Esc" is a key cap on the right.
- **Rationale**: SC-002's 1 px rule now applies to the new screen. A SC-002 update with the new sizes is proposed with the spec fixes.

## R20. Tests for Part C

- **Decision**:
  - **`coris_workspace::palette` unit tests.**
    - Parsing `%`, `#`, `?` and `@` in Files mode, and no prefix in Recent mode.
    - The merged Files order: scores across kinds, and ties going to sessions.
    - The empty-input orders: Files recents mixed newest first; Commands recents first, then table order.
  - **`coris_workspace::nav` unit tests.**
    - Visit, back and forward, and a visit dropping the places ahead.
    - The 10-line rule (exactly 10 updates the line, 11 pushes), and that a session always pushes.
    - The 50 limit; `set_line`; and that back and forward at the ends return `None`.
  - **`coris_workspace::state` test.** `is_workspace_file` for `file:` and `folder:` keys.
  - **`coris_ui` window tests** (the existing `palette` test module, rewritten where the old overlay is gone):
    - The command center shows the workspace name and "No workspace open"; Back and Forward are dimmed at start.
    - A click on the box and Ctrl P open Files mode with the input focused, the mode rows and recents. Typing hides the mode rows; Enter opens a file.
    - Picking a mode row sets its prefix. `#` lists sessions only. `@` lists only the active file's sample symbols. `%` plus Enter fills the Search view's query.
    - Ctrl Shift P opens on `>` with a recent command first and tagged. Backspace on `>` returns to Files mode. Choosing an unavailable command shows the warning and keeps the quick pick open.
    - Ctrl R lists the recent folders (seeded in the in-memory store) without the open one. × removes one. Enter opens another in this window.
    - Back and Forward after opening two files more than 10 lines apart, or after selecting a session. Alt ← and Alt → on Linux, ⌃- on macOS, by the key constants.
    - Ctrl K opens nothing, and Escape or a click outside closes with focus restored.
    - On Linux, `ctrl-r` and `alt-left` do nothing in a focused terminal; on macOS, `ctrl-r` does nothing there.
    - Opening in a new window is not window-tested; its call is one line and `open_main_window` is already covered by start-up.
- **Rationale**: SC-003 and constitution II.
