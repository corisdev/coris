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
