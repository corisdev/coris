# Research: Workspace autosave

What the code does today (read at `409f65b`):

- `Workspace::save_as` (`coris_workspace/src/file.rs`) is the only writer of a workspace file's `folders`. `Shell::add_folder` / `remove_folder` (`coris_ui/src/workspace_actions.rs`) change `self.workspace` only.
- `coris_settings::write` edits the `settings` key of the workspace file in place when Settings › General writes at the Workspace scope; `Workspace.settings` in the window is the copy read at open and is not refreshed afterwards.
- `Workspace::key()` is `file:<path>` with a file, `folder:<root>` for one folder alone, else `None`. Every state row of a workspace is keyed by it: `layout`, `agent_session`, `palette_recent`, `recent`, `open_window`. With `None`, `save_layout`, `flush_sessions` (drops the dirty marks), `touch_recent`, `Windows::identity` all do nothing.
- Every open of a path goes through `startup::open_path` (start-up arguments, recent list, reopened windows, Open…, window handoff).
- Close: `close_requested` (window button) closes at once when nothing is left to ask, else `close_window` → `confirm_close` (unsaved files, then running agents / busy terminals) → `finish_close` (stop agents, save layout, last-window placement, `open_window` rows when it is the last window) → `remove_window`. Quit uses `windows::quit_flow`, its own questions, and never `confirm_close`.
- `dialog::save_changes` is the three-choice dialog of the design (Don't save left, Cancel, Save default).

## R1 — Rewriting a saved file when folders change

- **Decision**: `Workspace::write_folders(&self)` reads the file on disk as a JSON object, replaces only its `folders` key (same relative/absolute rule as `save_as`), keeps every other key as found, and writes atomically (temp file beside it, then rename; the temp file is removed on failure). A missing file is written again from memory. A read-only file is an error, since a rename would replace it, and a link to the file is followed. A file that does not parse is an error and is left alone (FR-016), as `coris_settings::write` does. `save_as` and `write_folders` share the folder list and the atomic write.
- **Rationale**: `settings` on disk may be newer than `Workspace.settings`, because the Settings view writes the file directly. Changing only `folders` loses neither that nor hand edits.
- **Alternatives considered**: calling `save_as` on the same path: overwrites workspace settings changed since the window opened. Replacing an unparsable file: destroys a person's file over a typo.

## R2 — Where the Untitled file lives, and how a window knows it is Untitled

- **Decision**: Untitled files live in `<user data>/workspaces/`, named `<unix millis>.coris-workspace` (a counter suffix `-1`, `-2`… if the name exists). `Workspace` gains `pub untitled: bool`. `Workspace::make_untitled(&mut self, dir)` creates the folder, writes the file (folders always absolute, since they are not under it), sets `file` and `untitled`. `Workspace::mark_untitled(&mut self, dir)` sets `untitled` when `file`'s parent is `dir`; `startup::open_path` calls it after `open_file`, with the directory the window was given (`Boot`), so tests use a temp dir. `name()` returns "Untitled" when `untitled`.
- **Rationale**: the location is the mark (spec Key Entities); no new field in the file and no table. Passing the directory keeps core tests off the real user data directory. Millisecond names need no new dependency (constitution VI).
- **Alternatives considered**: a `"untitled": true` key in the file — survives a copy of the file to another place, where it would be wrong. A UUID name — needs `uuid`, used nowhere else.

## R3 — Becoming Untitled

- **Decision**: in `Shell::add_folder`: with a file, `write_folders`. Without one and with two or more folders after the add: save the layout and flush the sessions under the old key (the folder's, taken before the add), `make_untitled`, copy the state rows to the new key (R5), point the settings store's workspace layer at the new file, then `sync_files`, which already announces the window. `remove_folder` calls `write_folders`. An error shows a toast and keeps the folders as set.
- `Workspace::is_unsaved()` is `untitled`, or no file and two or more folders. The second case is a failed `make_untitled`: it is tried again on the next folder change, and the close question still applies (SC-003).
- **Alternatives considered**: writing the file only at close or Quit: a crash would still lose the workspace.

## R4 — Untitled stays out of the recent list

- **Decision**: `startup::touch_recent` returns early for an Untitled workspace (it is called by `adopt`, `save_workspace_as` and opening). The folder that was opened alone keeps its own recent entry.
- **Rationale**: spec clarification Q2, FR-005. One guard covers every caller.

## R5 — Copying and forgetting a workspace's state

- **Decision**: two `StateStore` methods, each one transaction over `layout`, `agent_session` and `palette_recent`:
  - `copy_workspace(old, new)`: copies the rows of `old` to `new`, replacing rows already there.
  - `forget_workspace(key)`: deletes the rows of `key`, and its `recent` row.
  Becoming Untitled copies. Save As from Untitled copies, then forgets the Untitled key. Don't save forgets.
- **Rationale**: sessions are saved only when dirty, so a key change without a copy would lose the others at the next start (SC-002). Becoming Untitled must not *move* rows: Don't save would then delete chats that belonged to the folder long before the second one was added.
- **Cost accepted**: until the Untitled workspace is settled, opening the first folder alone in another window shows its sessions as they were at the copy.
- **Not changed**: Save As from one folder opened alone. The window's sessions reach the new key when it closes or quits (`stop_agents` saves them all).

## R6 — The question when an Untitled workspace goes away

- **Decision**: one shell method, `resolve_untitled(then)`, runs `then` at once unless `is_unsaved()`; otherwise it shows `dialog::save_changes`, title "Save workspace configuration as a file?", body "Its layout and new agent activity are lost if you don't save. The folders themselves are not touched."
  - **Save**: the Save As picker with a continuation; `then` runs once the file is written. A cancelled picker or a failed write changes nothing.
  - **Don't save**: `then` runs, and afterwards the Untitled file is deleted and its key forgotten. The order matters: closing and replacing both save the layout and sessions under the old key first.
- It is the last question in two chains: `confirm_close` (`close_requested` must not close at once while `is_unsaved()`), and opening another workspace in the same window (`open_path_or_notify` → `confirm_agents_then_open`), which replaces the workspace without closing the window.
- `quit_flow` does not use either chain and is not changed (FR-006).

## R7 — Save As from Untitled

- **Decision**: `save_as` takes `settings` and unknown keys from the current file on disk when it parses, else from memory, so settings written by the Settings view reach the new file (FR-013). On success from Untitled: `untitled = false`, copy then forget the state (R5), delete the old file; the rest of `save_workspace_as` is as today. Choosing the Untitled file's own path deletes nothing and stays Untitled.

## R8 — Tests

- `coris_workspace` unit tests (tempdirs): `write_folders` keeps `settings` and unknown keys from disk, relative/absolute paths, atomic write leaves no temp file, error on read-only folder; `make_untitled` names, absolute folders, `mark_untitled`, `name()`; `save_as` picks settings from disk; `StateStore::copy_workspace` / `forget_workspace` on every table; a file that does not parse is left alone.
- `coris_ui` GPUI window tests: add folder rewrites a saved file; single folder + add → Untitled title, file exists, not in recents, sessions/layout under the new key; remove folder from Untitled keeps it Untitled; close an Untitled window → dialog, each of the three choices; close with an unsaved file asks the file first; Quit asks no workspace question; opening another folder in the same window asks too; Don't save keeps the first folder's own sessions; Save As from Untitled carries the state and deletes the file; start-up with the Welcome setting, without `open_window` rows, and with a path; Settings › General Workspace scope enabled for Untitled.

## R9 — Reopening at start

- **Decision**: a start without a path opens the windows it opens today, plus every file of `<user data>/workspaces/` not among them, with the start-up setting ignored for these. One that does not parse is skipped with a notice and kept. An Untitled workspace with no folders is reopened too, unlike other empty workspaces (FR-010).
- **Rationale**: Save As and Don't save delete the file, so any file still there is a workspace nobody settled. The `open_window` rows alone are not enough: they are written only at Quit or when the last window closes, so a crash loses them; the "Welcome" setting ignores them; and a start with a path overwrites them at its Quit. As Untitled workspaces are not in the recent list, each of those would leave one unreachable.
