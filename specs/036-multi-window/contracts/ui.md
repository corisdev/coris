# UI contract: Multiple windows

## Actions

| Action | Binding | Handled by | With no window (macOS) |
|---|---|---|---|
| `menu::NewWindow` | Ctrl Shift N; ⇧⌘N on macOS | app-level | opens a welcome window |
| `menu::OpenFolder`, `menu::OpenWorkspace` | as today | the window; app-level when none | system dialog, then a new window with the choice |
| `menu::OpenRecentEntry` | as today | the window; app-level when none | a new window with that workspace |
| Settings pages (`menu::OpenSettingsPage`, Coris › Settings…) | as today | the window; app-level when none | a welcome window, then its Settings tab |
| `menu::CloseWindow` | ⇧⌘W / Ctrl Shift W (as today) | the window | disabled |
| `menu::About`, `menu::CheckForUpdates` | as today | the window | disabled (they need a window) |
| `menu::Quit` | ⌘Q (as today) | app-level only | quits, no question |
| Dock icon (`App::on_reopen`) | — | app-level | opens a welcome window when none is open |
| Recent quick pick, Ctrl+Enter / Ctrl-click (⌘ on macOS) | as `008` | the window | — |

Every other menu item is the window's (unchanged) and is disabled when no window is active.
New Window's binding is added to the default keymap and shown in the menu (`035` FR-003).

## Opening a workspace (every route)

1. Compute the workspace's `WorkspaceKey`.
2. If a window shows it: that window comes to the front; the asking window is unchanged (no
   question asked). If it is the asking window: nothing happens.
3. Otherwise: as today (unsaved files, then running sessions "Open <workspace>?", then open), in
   this window or, for Ctrl+Enter / no window, in a new one.

## Dialogs

Reuse the `013` destructive dialog; titles and texts:

| Moment | Title | Body | Confirm |
|---|---|---|---|
| Close Window, running sessions | Close window? | 1 agent session is running and will be stopped. / N agent sessions are running and will be stopped. | Close |
| Close Window, busy terminals | Close window? | 1 terminal has a running program. / N terminals have a running program. | Close |
| Quit, any window has running sessions or busy terminals | Quit Coris? | the sessions line and/or the terminals line, totals over all windows | Quit |
| Open a workspace in this window with running sessions | Open <workspace>? | as `027` (unchanged) | Open |

Unsaved files: the `018` dialog, unchanged, asked in each window in turn during Quit (that window
brought to the front first).

## Window

- New window: default size; origin = active window's origin + (24, 24), kept on its display;
  centred when no window is active.
- Title: "Coris" (unchanged).

## Test ids

No new element ids. Window tests use the existing `dialog-confirm`, `welcome-*` and
`files-root-*` ids, and inspect `Windows` and the shared `StateStore`.
