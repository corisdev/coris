# Research: Multiple windows

Read on 2026-12-14 against `main` @ `5b9951e` and `gpui-pre` 0.3.16 (through `gpui-kit` 0.13).

## R1. What exists today

**Finding**: a second window can already be opened by accident of an earlier feature.
`Shell::open_recent(path, new_window: true)` (`palette.rs`, Ctrl+Enter in Recent) calls
`open_main_window(Boot::open(Some(path)))`. Each window then has its own `Shell` with its own
`SettingsStore`, `StateStore` (a second SQLite connection to `state.sqlite3`), `AgentSessions`
(its own agent processes), terminals, editors and file watcher. What is missing:

- no File › New Window action (`menu::NewWindow` is declared, unhandled, disabled);
- no check that a workspace is open in another window, so two windows can show and save the same
  workspace;
- `Shell::sync_menus` runs in every window's `render`, so the window drawn last sets the menu bar,
  not the focused one;
- Quit is a window action: `begin_quit` asks about the focused window only, then `cx.quit()`; the
  async branches (after a dialog) call `window.remove_window()` instead of quitting, so a quit that
  asked anything only closes the window;
- Close Window and Quit share `begin_quit` and the "Quit Coris?" titles;
- start-up opens one window (`Boot::open` → `reopen_last`);
- with no window on macOS (allowed by GPUI, R2) no menu item works: every handler is on a `Shell`.

**Decision**: keep one `Shell` per window as it is (R3) and add what is missing above.

## R2. GPUI support

**Finding** (`gpui-pre` 0.3.16, `src/app.rs`):

- `QuitMode::Default` (the default): `Explicit` on macOS, `LastWindowClosed` elsewhere. This is
  exactly the clarified behavior (spec Clarifications 2026-12-14): nothing to set.
- `App::on_reopen` (Dock icon clicked while running, macOS), `App::windows()`,
  `App::window_stack()` (front to back, `None` where unsupported), `App::active_window()`,
  `App::on_window_closed`, `Window::activate_window`, `Window::is_window_active`,
  `Context::observe_window_activation`.
- Global action listeners (`App::on_action`) run when no window handles the action, including
  when there is no window; menu items dispatch to the active window first.
- `TestAppContext` opens several windows; window tests can drive two.

**Decision**: no new dependency, no `unsafe`, no platform code.

## R3. One `Shell` per window, one agent process set per window

**Decision**: each window keeps its own `Shell` and `AgentSessions`. Sessions, permission requests,
notifications, status lines and terminals are per window with no routing code (FR-002, FR-011).
The plan-usage quota, which is the agent's and not the window's (spec Edge Cases), is kept in one
app-wide cache (R7).

**Rationale**: `AgentSessions` owns processes, sessions, selection, saving and events; making it
app-wide would mean filtering every list, event and save by window in a 7 000-line module. The
cost of per-window ownership is one adapter process per agent per window that uses it, and the
idle stop (`027` US5.10) frees them.

**Alternatives**: one app-wide `AgentSessions` with per-window views (one process per agent;
rejected for now: large refactor, risk to `027` to `034`; can come later without a spec change,
since the spec leaves process sharing to the plan).

## R4. One state database connection for all windows

**Decision**: open `StateStore` once in `run` and share it as `Rc<StateStore>` through a GPUI
global, `AppState` (with `agents_dir` and the start-up notices). `Boot` takes it instead of
opening its own. `Shell.state` becomes `Rc<StateStore>` (its methods take `&self` already).

**Rationale**: one connection avoids `SQLITE_BUSY` between windows and lets tests share an
in-memory store between two windows. The recent list, trust, layouts and sessions are then read
fresh by every window (FR-009).

## R5. Which window shows a workspace (FR-004)

**Decision**: a GPUI global `Windows` in `coris_ui` (new module `windows.rs`) lists the open
windows in opening order: `(WindowHandle<Root>, WeakEntity<Shell>)`, added by
`open_main_window`, removed by `on_window_closed`. `Windows::showing(key, cx)` returns the window
whose `Shell` shows that `WorkspaceKey`. Every route that opens a workspace checks it first:

- `Shell::open_path_or_notify` (Open Folder, Open Workspace, Open Recent, welcome rows, clone),
  before the unsaved-files question: if another window shows it, `activate_window` there and
  return; if this window shows it, do nothing (as today's reopen of the same workspace);
- `open_recent(.., new_window: true)` and the app-level open handlers (R8).

The identity is `Workspace::key()` (folder or workspace file), as the spec says (FR-004).

**Alternatives**: walking `cx.windows()` and downcasting `Root` to `Shell` each time (works, but
`Root`'s view is type-erased; the list is shorter and also gives the order for R6).

## R6. Windows to reopen at start (FR-008, FR-012, FR-014)

**Decision**: a new table `open_window (position INTEGER PRIMARY KEY, key TEXT NOT NULL, path TEXT
NOT NULL, focused INTEGER NOT NULL)` in `state.sqlite3` (schema version 4; the table is created by
the existing `CREATE TABLE IF NOT EXISTS` schema, so older databases migrate by opening).
`StateStore::save_open_windows(&[OpenWindow])` replaces the rows; `open_windows()` reads them.

It is written at two moments only, both with the workspaces of the windows still open, in opening
order, welcome windows left out:

1. when Quit is confirmed (R9), before the windows close;
2. when the last window is about to close (Close Window or its close button), with that one window.

Quitting with no window open (macOS) writes nothing, so the list of step 2 stays. Closing a window
that is not the last writes nothing either: Quit or the last close will write the windows left, so
a window closed earlier does not come back (US4.5).

`startup::reopen_windows(settings, state) -> Vec<(Workspace, bool)>` replaces `reopen_last`: with
"Reopen last workspace" it returns the saved windows that still open (the focused flag kept),
dropping ones that do not; if the table is empty (a database from before this feature) it falls
back to the most recent workspace, as today. With "Welcome", or nothing left, it returns nothing and
one welcome window opens. A path on the command line opens one window, as today.

**Rationale**: kept in user state, not settings or a workspace file (FR-014, constitution III); the
two write points match the spec's "open when the last window was closed or Coris quit, whichever
came first".

## R7. Agent quota shared by windows

**Decision**: move `AgentSessions.quota` (`BTreeMap<agent id, (Vec<QuotaPool>, u64)>`) into a GPUI
global `AgentQuota`; each window's `AgentSessions` writes it when its process reports quota, and
the usage popover and status bar read it. Refresh asks the window's own process if it runs;
otherwise, as today, nothing starts.

**Rationale**: the spec's edge case (the same usage in every window) with the smallest change.

## R8. Actions with no window, and the menu bar

**Decision**:

- App-level handlers (`cx.on_action` in `menus::init`) for New Window, Open Folder…, Open
  Workspace from File…, Open Recent entries, Settings pages and Quit. With a window active, the
  window's own handlers run as today (New Window has none, so it always reaches the app-level
  one). With none, Open Folder / Open Workspace show the system dialog from `App`
  (`App::prompt_for_paths`) and open the result in a new window; Settings opens a welcome window,
  then its Settings tab.
- `App::on_reopen` (Dock icon): if no window is open, open a welcome window.
- The menu bar follows the focused window. Enabled state already does: GPUI asks
  `is_action_available` of the active window, then of the global listeners, so with no window only
  the actions with an app-level handler above are enabled, with no extra code (FR-012, US5). About
  and Check for Updates need a window (their dialog and Settings page) and are disabled with none. What `MenuState` carries per window (checks, recent list, folder names)
  must follow too: `sync_menus` only runs when `window.is_window_active()`, and also from
  `observe_window_activation` when a window becomes active. The "last sent" cache moves from
  `Shell.menus_sent` to an app global, so switching windows resends; `on_window_closed` with no
  window left resends with an empty `MenuState` (no folders, the recent list from `AppState`).

## R9. Close Window and Quit

**Decision**: split the window's checks from the decision to close.

- `Shell::confirm_close(window, cx, then: Done)`: this window's unsaved files (`resolve_unsaved`),
  then running sessions, then busy terminals, each dialog titled "Close window?" when closing,
  "Quit Coris?" when quitting; `then` runs when everything is confirmed. Close Window, the close
  button (`on_window_should_close`) and the macOS last-window case use it with "Close window?",
  then `stop_agents`, `save_layout`, (if last: R6 step 2) and `remove_window`.
- Quit (app-level, R8): walks the windows front to back; for each with unsaved files, activates
  it and runs its unsaved-files question; Cancel stops the walk. Then counts live sessions and
  busy terminals over all windows and, if any, shows one "Quit Coris?" dialog in the active window
  ("N agent sessions are running and will be stopped." / terminals, as the two existing texts,
  both lines when both apply). On confirm: R6 step 1, every window `stop_agents` + `save_layout`,
  `cx.quit()`.
- The dialog functions get the title as a parameter: `quit_with_agents` / `quit_with_terminals`
  become `running_agents(title, count, ..)` / `running_terminals(title, count, ..)`; `027`'s
  `open_with_agents` stays as is.

This also fixes R1's bug that a quit that asked anything closed only one window.

**Alternatives**: one combined dialog per window during Quit (rejected by the spec, US4.2).

## R10. Other windows see shared changes (FR-009)

**Finding**: user settings and the keymap are files watched by each window's watcher; a write by
one window reaches the others' watchers (as an edit in another editor would). The recent list,
layouts and sessions are read from the shared `StateStore` when used. Trust is read at
`sync_git` and when a session's policy is built.

**Decision**: on `observe_window_activation` (already used to reload git status), also re-read
trust for the window's folders and call `sync_git` only if a folder's trust changed. No
broadcast between windows.

**Alternatives**: an app-wide event on trust changes (more wiring for a change that only matters
when the user looks at the other window).

## R11. New window placement

**Decision**: the new window has the default size; its origin is the active window's origin plus
`theme::NEW_WINDOW_OFFSET` (24, 24), clamped to the display; with no active window, centred as
today. Reopened windows at start are centred then offset by position the same way. No position is
saved (spec Assumptions).

## R12. Tests

- `coris_workspace`: `open_window` round trip, replace on save, order and focused flag, an old
  database gains the table (migration test as for version 3).
- `coris_ui` `startup`: `reopen_windows` with saved windows, a missing one dropped, empty table
  falls back to the most recent, "Welcome" opens nothing.
- Window tests (two windows on one shared in-memory `StateStore`): New Window opens a welcome
  window; opening A in window 2 while window 1 shows A activates window 1 and leaves window 2
  unchanged (every route of US3.1 that has a window test helper: open folder, recent, Ctrl+Enter);
  sessions of window 1 are not listed or saved by window 2; Close Window with a live session in
  window 2 asks "Close window?" and window 1's session keeps running; Quit with unsaved files in
  two windows asks in each, then once for the total; Cancel keeps both; menus follow the active
  window (checked items and the Open Recent submenu of the active window are sent); the quota of
  one window shows in the other.
- Manual (quickstart): Dock reopen and the no-window menu bar on macOS; Linux quits on the last
  close.
