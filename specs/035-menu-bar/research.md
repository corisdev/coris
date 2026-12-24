# Research: Application menu bar

Decisions for `035-menu-bar` at design `dae88b2`. GPUI is `gpui-fast` 0.1.22 through `gpui-kit`
0.13 (`gpui_fast::platform::app_menu`, `gpui-fast-macos` `platform.rs` and `fast/menu.rs`).

## R1. The menu model lives in `coris_workspace::menu`

- **Decision**: A static table in a new module `coris_workspace::menu`: the nine menus, each item's
  label, kind (action, toggle, submenu, separator), the name of the GPUI action it runs as a string
  (`"editor::Save"`), and its owning spec. Pure functions over it: the palette title of an item
  (`palette_title`), the macOS layout (`for_platform`: the Coris menu first; Exit, Preferences ›,
  Check for Updates… and About Coris taken out of File and Help) and the list of palette commands.
- **Rationale**: FR-014 asks for a model testable without a window, and constitution I keeps logic
  out of `coris_ui`. `coris_workspace` already holds the palette's matching and the command
  history; the table names actions by string, as the keymap catalogue does (`017`), so the core crate
  needs no GPUI type. `coris_ui` builds each action with `cx.build_action(name, None)`.
- **Alternatives**: the table in `coris_ui` (rejected: untestable without GPUI and against
  constitution I); a new crate (rejected: constitution VI, one use).

## R2. One GPUI action per item; enabled means "has a handler"

- **Decision**: Every item runs one GPUI action. Items with an existing action reuse it
  (`editor::Save`, `palette::GoBack`, `split::SplitRight`, …). The others get a new action in
  `coris_ui::menus` (namespace `menu`, for example `menu::OpenFolder`), declared once with
  `actions!`. An item is enabled exactly when the action is available in the focused window
  (`Window::is_action_available`), that is when some element on the focus path has a handler for
  it. `Shell` registers a handler only while the item can act: `.when(has_editor, |el|
  el.on_action(...))`. Items whose owning feature is not built have no handler at all, so they are
  disabled in the menu and the palette (FR-008) and are enabled by that feature's change adding the
  handler (no change to the table).
- **Rationale**: on macOS GPUI asks `validateMenuItem:` for every item each time a menu opens, and
  answers with `cx.is_action_available(action)` (`init_app_menus`); the menus' `autoenablesItems`
  stays on, so the static `disabled` flag of `MenuItem::Action` is not what decides. Using the same
  rule for the palette gives one source of truth (FR-007, FR-009, FR-010).
- **Alternatives**: rebuilding the menus with `disabled` flags on every state change (rejected:
  ignored by macOS while auto-enabling is on, and expensive); one parameterised action
  `menu::Run { id }` (rejected: availability is per action type, so every item would share one
  enabled state, and the keymap could not bind items separately).

## R3. Shortcuts come from the keymap, not from the table

- **Decision**: The table holds no keys. macOS draws each item's key equivalent from
  `keymap.bindings_for_action(action)` (single-keystroke bindings only), and the palette shows
  `binding_label` of the same binding, so a rebinding in `017` changes both (FR-003). The defaults of
  the board are added as bindings by the feature that builds the item; an item that is not built
  shows no key. New default bindings in this feature: New Session ⌘N / Ctrl N (FR-004), Close
  Window ⇧⌘W / Ctrl Shift W, Quit ⌘Q (macOS), Command Palette ⇧⌘P / Ctrl Shift P (already the
  palette's), and the Coris menu's Settings ⌘, (already `settings::OpenSettings`).
- **Rationale**: one source for keys; no binding to an action that does nothing.
- **Alternatives**: copying the board's shortcuts into the table as labels (rejected: they would
  drift from the keymap and show keys that do nothing).

## R4. Reject agent hunk moves to ⌘⌥N / Ctrl Alt N

- **Decision**: `agent::RejectAgentHunk` is rebound from ⌘N / Ctrl Shift N to ⌘⌥N / Ctrl Alt N;
  `agent::NewSession` takes ⌘N / Ctrl N with no context, so it works everywhere (Clarifications
  2026-12-14). Ctrl Shift N stays unbound until New Window is built. A focused terminal on Linux
  keeps Ctrl N for its program (`terminals::KEYS_FOR_PROGRAMS`, as for Ctrl B).
- **Rationale**: the spec's own proposal; the hunk bar is rarely used compared with New Session.

## R5. Stop Turn has no key

- **Decision**: `agent::StopTurn` (new) cancels the selected session's running turn; it is
  available only while that turn runs, and has no default binding (Clarifications 2026-12-14,
  `027` T096).

## R6. Checked toggles and dynamic submenus rebuild the menus

- **Decision**: `set_menus` takes a snapshot. `coris_ui::menus` builds the GPUI menus from the table
  plus a `MenuState` value: which toggles are on (Word Wrap, File Blame, the two sidebars), the
  recent folders and workspaces (Open Recent ›, newest first, at most 10, then "More…"), the
  workspace folders (New Session in Folder ›), and the Settings pages (Preferences ›). `Shell`
  computes `MenuState` after each render-relevant change and calls `set_menus` only when it differs
  from the last one it sent.
- Submenus whose contents belong to a feature not built (Switch Editor, Switch Group, Mode, Model,
  Agent, New Terminal in Folder, Branch, Worktree, Stash, Tags) are sent as disabled submenus
  (`Menu::disabled(true)`) with no items until their owner fills them.
- **Rationale**: GPUI has no per-open callback for the app (its `on_will_open_app_menu` is used
  internally); comparing a small value avoids rebuilding the native menu on every frame.
- **Alternatives**: rebuilding on a timer (rejected: wasteful and late).

## R7. Text editing items use the input actions

- **Decision**: Undo, Redo, Cut, Copy, Paste and Select All run gpui-component's input actions
  (`Undo`, `Redo`, `Cut`, `Copy`, `Paste`, `SelectAll`), with the matching `OsAction`, so they act on
  whatever text field has focus (editor, composer, any input) and are disabled when none does.
  Find runs the editor's search (`Search`) when a file editor has focus.
- **Rationale**: those handlers already exist on the focused input; the macOS `OsAction` keeps the
  system's expectations (Services, the Edit menu of dialogs).

## R8. The Coris menu and window items on macOS

- **Decision**: `for_platform(Macos)` puts first a "Coris" menu: About Coris, separator, Settings…
  (`settings::OpenSettings`, ⌘,), Check for Updates…, separator, Services (`os_submenu`), separator,
  Quit Coris (⌘Q). Hide Coris and Hide Others are left out: GPUI offers no action for them. File loses Exit and Preferences ›; Help loses Check for Updates… and
  About Coris (FR-006). Quit and Close Window go through the existing quit and close confirmations
  (`begin_quit`, `on_window_should_close`).
- **Rationale**: the spec's FR-006 list; Services is what every macOS app has and costs one line.

## R9. Windows and Linux

- **Decision**: `set_menus` is called on every platform with the same model (`for_platform(Other)`
  keeps File › Exit, Preferences › and Help's last items). GPUI stores the menus there and draws
  none (`get_menus`), so nothing appears; every item stays a palette command and keeps its key.
- **Rationale**: spec User Story 1 at design `2a56330`; a platform that later draws window menus gets
  them without a change here.

## R10. Every item is a palette command, from the table

- **Decision**: The palette's command list gains one entry per action item of the table, titled
  `palette_title` ("Git: Pull (Rebase)", no trailing "…"), running the item's action with
  `window.dispatch_action`, enabled when `window.is_action_available(action)` was true at the moment
  the palette opened (the focus before the palette took it). New Session appears once, as
  "Session: New Session", and matches "File: New Session" as an alias. Existing hand-written commands
  for the same action are removed, so each action has one name (User Story 4, scenario 4); commands
  for actions with no menu item stay as they are ("Session: Go to Next Waiting Session",
  "Markdown: Toggle Preview").
- Submenus with fixed items list each item ("View: Split Right"); dynamic submenus are not commands,
  and their parent opens the matching picker where one exists ("File: Open Recent" opens the Recent
  mode; "Session: New Session in Folder" opens the draft's folder picker).
- **Rationale**: FR-010, one action per name across menu, palette and key.

## R11. Help links and About

- **Decision**: Documentation opens `https://github.com/shoaldev/coris#readme`, Release Notes
  `https://github.com/shoaldev/coris/releases/tag/v<version>` (the running version from
  `CARGO_PKG_VERSION`), Report Issue `https://github.com/shoaldev/coris/issues/new`, each through
  `cx.open_url` with no query string (FR-013: nothing about the user or the workspace). About Coris
  opens a `013-dialogs` information dialog: "Coris", the version, "Apache-2.0" (the licence of the
  workspace `Cargo.toml`), with OK.
- **Rationale**: the repository the update check already reads (`general_view::RELEASES_URL`).

## R12. Testing

- **Core** (`coris_workspace::menu`): the table against the board (`contracts/menus.md`): nine menus
  in order, every item and separator in order, the owner of each item; `palette_title`; the macOS
  layout; no two action items in the table share a palette title except New Session.
- **Window tests** (`coris_ui::menus`):
  - every action name of the table builds (`cx.build_action`);
  - `set_menus` receives the nine menus (the test platform keeps them; read back with
    `cx.get_menus()`), and the macOS layout when built for macOS;
  - availability: with no file open, `editor::Save` is not available and with one it is; Stop Turn
    only while a turn runs; Git items only with a repository; an unbuilt item never;
  - running a palette command dispatches the same action as the menu (Open Folder…, Split Right);
  - the title bar draws no menu (`003` T031 already checks the title bar's children).
