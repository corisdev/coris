# Research: Settings, General page

Decisions for `014-settings-general`, clarified on 2026-12-13 and synced with design `8ccec54`. Each entry gives the decision, why, and what was rejected.

## R1. Part A and Part B are built together

- **Decision**: build User Stories 1–4 in one pass on the real settings store. No sample General state is added to `sample.rs`. Window tests use a temporary user folder and a workspace with two folders, whose files produce the inherited, overridden and locked states the design shows.
- **Rationale**: most of what Part B waited for already exists:
  - the layers, writing one key, and reloading on change (`007`);
  - `startup.open`, `files.hide_ignored`, `editor.auto_save`, `editor.confirm_close_unsaved` and the `sessions.*` defaults, each already read by the feature that owns it;
  - restoring sessions (`027`), worktrees (`027`), the registry (`007`).

  Sample data would be a second, throwaway model. This follows `017` R1.
- **Alternatives**: building Part A on sample data first. Rejected: the work would be done twice.

## R2. New settings in the schema

- **Decision**: `coris_settings::Settings` gains:

  | Key | Type | Default | Layering |
  |---|---|---|---|
  | `startup.restore_sessions` | bool | `true` | user only (`startup` is already in `USER_ONLY`) |
  | `notifications.sound` | bool | `false` | user only (`notifications` added to `USER_ONLY`) |
  | `sessions.remove_after_merge` | bool | `true` | layered |
  | `updates.channel` | `"stable"` \| `"preview"` | `"stable"` | user only (`updates` added to `USER_ONLY`) |

  The two notification chips get no key: they name the only channel there is, "System notification", and open nothing (Clarification Q3, FR-004).
- **Rationale**: the existing keys already cover the other rows. A key that no control can change would be configuration nobody asked for (simplicity).
- **Alternatives**:
  - `notifications.approval` / `notifications.finished` enums with a single value. Rejected for that reason.
  - Putting `sound` under `startup` or `sessions`. Rejected: the design's NOTIFICATIONS section is user only, and so is its own key.

## R3. Values at a scope, where they come from, and Reset

- **Decision**: three additions to `SettingsStore`.
  - `resolve_at(scope: Scope) -> Settings`:
    - `User` merges the user layer only;
    - `Workspace` merges user and workspace (the same as `resolve(None)`);
    - `Project(root)` merges all three (the same as `resolve(Some(root))`).
  - `origin(scope: Scope, key: &str) -> Option<SettingsScope>`: the most specific layer, at or below `scope`, whose table holds `key`. User-only keys are looked up in the user layer only. `None` means the default applies.
  - `remove(scope: Scope, key: &str) -> Result<PathBuf, SettingsError>`: deletes `key` from that layer's file, keeping the rest of the text, in the same way as `write`. For the workspace file it uses `serde_json`. Removing a missing key is a no-op that still returns the path.
  - `file(scope: Scope) -> Option<&Path>`: the layer's file. It is `None` for a workspace that has no file. The status bar uses it to say "Saved to <file>" for the selected scope (US1.10).

  The page shows:
  - a dot and "Reset" when `origin(scope, key) == scope` and the scope is not User;
  - "From User" when the origin is User or `None`;
  - "From Workspace" when the origin is Workspace and a folder is selected.
- **Rationale**: the rules belong with the layers, in a core crate (constitution I). They can be tested without a window. `resolve` stays as it is, so its callers are untouched. A default that nobody set reads "From User" because the user layer is where it would be changed, which is what the design shows.
- **Alternatives**:
  - Writing `null` for Reset. `without_nulls` already ignores it, but it would leave `"key": null` in the user's file. Rejected.
  - Computing the origin in the view. Rejected by constitution I.

## R4. The scope chips

- **Decision**: the Shell keeps `general_scope: GeneralScope`, which is `User`, `Workspace` or `Folder(PathBuf)`.
  - The chips are User, then Workspace, then one per folder of the open workspace.
  - When the workspace has no file, the Workspace chip is disabled. Its tooltip reads "Save the workspace to keep workspace settings", because `write` would fail with `NoWorkspaceFile`.
  - When a folder leaves the workspace while it is selected, the scope falls back to User.
  - The scope is shared by the whole General page and is not saved between runs.
- **Rationale**: these follow from the design's `scope` state and the existing `SettingsError`.
- **Alternatives**: hiding the Workspace chip for an unsaved workspace. Rejected: the chip row would jump when the workspace is saved.

## R5. User-only sections at a wider scope

- **Decision**: when the scope is Workspace or a folder, STARTUP, NOTIFICATIONS and UPDATES AND PRIVACY are locked:
  - their caption gets the 12 lock icon in `subtle` and, at the right, "Change in User settings" in `primary` at 12, which selects User (as in the design);
  - the card is drawn at 0.45 opacity and takes no mouse events;
  - the values shown are the user layer's.
- **Rationale**: this is the design at `8ccec54`. `write` already refuses user-only keys outside User (`SettingsError::UserOnly`), so the lock in the view and the rule in the core agree.
- **Alternatives**: none worth recording.

## R6. Writing controls and fields

- **Decision**:
  - Segmented controls and switches call `SettingsStore::write(scope, key, value)` on click.
  - "Worktree location" and "Branch prefix" are gpui-component `Input`s. They write on Enter and when they lose focus, and only when the text changed.
  - After every write, `Shell::apply_settings` re-applies the settings to the views that read them (Files, the editor, palette search), as a hand edit of the file already does.
  - A failed write shows the error as a warning notification and leaves the control at the value read back from the store.
- **Rationale**: SC-004 asks for the file within one second. Writing on every keystroke would rewrite the file many times while typing. Re-applying is the path `reload_settings_in` already uses, so a setting set here behaves exactly like one edited by hand (FR-007).
- **Alternatives**: debouncing typing by a timer. Rejected: the result is the same, with more code.

## R7. The Default agent menu

- **Decision**: the chip opens a menu anchored below it, drawn like the composer's and the workspace chip's menus (an absolute, deferred panel on `elevated`), not gpui-component's `PopupMenu`, which Coris uses nowhere else.
  - The menu lists the registry's entries in their order, built-in and user-added.
  - An entry whose `installed` is `Missing` is drawn in `subtle`, as in New session, but can still be chosen.
  - The chosen entry is checked.
  - Choosing an entry writes `sessions.default_agent = <id>` at the selected scope.
  - An id that is not in the registry is shown as it is written, matching the edge case "The default agent is not installed".
- **Rationale**: the decision is Clarification Q5. Agents can be installed after they are chosen, so New session already handles a missing default (`027`).
- **Alternatives**: allowing only installed agents. Rejected: a user setting up a new machine would have to install first.

## R8. Checking for updates

- **Decision**:
  - "Check now" runs `curl` in the background with `-fsSL --max-time 10`, the header `Accept: application/vnd.github+json`, and the URL `https://api.github.com/repos/corisdev/coris/releases?per_page=30`.
  - It sends nothing else: no query beyond the page size, no identifier, no settings (FR-010). The reply is parsed by a new module in `coris_workspace`, `updates.rs`:
    - `newest(releases_json, current, channel) -> Result<Option<Release>, UpdateError>`;
    - `Release { version, url }`.

    The rules:
    - drafts are skipped;
    - Stable skips pre-releases;
    - tags are read as `v<semver>` or `<semver>`;
    - a newer version than `CARGO_PKG_VERSION` is returned with its `html_url`.

    Versions are compared with the `semver` crate, which is pinned in `[workspace.dependencies]` and used only in `coris_workspace`.
  - The hint then reads:
    - "Coris <v> is available", with a link that opens `url` through `cx.open_url`;
    - or "Up to date";
    - or "Could not check: <reason>", where the reason is curl's message, "no network" or "the reply could not be read".
  - Before any check, the hint is "Coris <running version>".
  - The result is kept for the run only. Nothing checks by itself.
- **Rationale**:
  - The `git` CLI already reaches the network for Coris, and `curl` is present on macOS and on the Linux desktops Coris supports. Using it avoids an HTTP and TLS stack in the binary for a single request a user makes by hand.
  - Parsing and comparing are logic, so they live in a core crate and get tests (constitution I and II). `coris_workspace` already holds the app-level state that is not tied to a folder.
  - `semver` gets pre-release order right (`0.1.0-alpha.1` < `0.1.0-alpha.2` < `0.1.0`), which a hand-written comparison easily gets wrong.
- **Alternatives**:
  - `ureq` with `rustls`: it adds about 30 crates to the dependency tree. Rejected.
  - `reqwest`: it needs `tokio`. Rejected.
  - A hand-written version comparison. Rejected for the reason above.
  - Asking `gh`. Rejected: it is often not installed and it needs a login.

## R9. System notifications

- **Decision**:
  - **Dependency**: `notify-rust`, pinned in `[workspace.dependencies]` and used only in `coris_ui` (FR-011).
  - **When to notify** is decided in the core, in `coris_agent`, by `notice_for(prev: &SessionState, next: &SessionState, on_screen: bool, window_active: bool) -> Option<NoticeKind>`:
    - a session entering `NeedsApproval` while not on screen gives `Approval`;
    - a turn ending (a live turn back to `Idle`, or `Done`) or a session entering `Failed` while the window is not active gives `Finished` or `Failed`;
    - a session is on screen when it is the selected session, the Chat tab is in front, and the window is active.
  - **Where it runs**: the sessions entity emits `StateChanged { id, prev, next }` for every state change, and the Shell calls `notice_for` on it. An observer comparing snapshots was tried first and missed turns short enough to start and end between two notifications.
  - **The notification**:
    - the title is "Coris";
    - the body is "<agent name> in <folder name> needs approval", "… finished" or "… failed";
    - with "Play a sound" on, it uses the system's default sound (`sound_name("default")` on macOS, the `message-new-instant` sound hint on Linux).
    - It never includes the session title, the prompt, code or tool output, because a session's title can be the user's first prompt (US4.9, constitution IV).
  - **Sending**:
    - it happens on the background executor, and an error is dropped (FR-011);
    - on macOS, `set_application("dev.coris.Coris")` is called once and its error ignored, so an unbundled `cargo run` still works;
    - in tests, `Shell` sends to a recording sink instead of `notify-rust`, so window tests can check what would be shown.
- **Rationale**:
  - The rule is a pure function of states, so it is tested without a window.
  - Naming the agent and the folder tells the user enough to find the session, without leaking what they asked.
  - `notify-rust` covers macOS and the freedesktop notification spec with one API.
- **Alternatives**:
  - GPUI's in-window notification. Rejected: it is not seen when Coris is in the background.
  - `mac-notification-sys` plus `zbus` by hand. Rejected: two dependencies doing what one does.

## R10. Removing merged worktrees

- **Decision**:
  - **Core, in `coris_git`**: `Repository::is_merged(branch, into) -> Result<bool, GitError>`. It is true when both branches exist, the branch's tip differs from `into`'s tip, and `into`'s tip descends from the branch's tip. This is the same rule as `RefDetail::merged` in the ref list, so the page and the ref list agree. The read goes through `git2`.
  - **Core, in `coris_agent`**: `worktrees_to_check(sessions) -> Vec<(SessionId, project, worktree, branch, base)>` keeps the worktree sessions that are not `Starting`, `Running` or `NeedsApproval` and whose worktree directory still exists.
  - **UI**: `Shell::sweep_merged_worktrees` runs after sessions are restored at start, and on `git_panel::StatusChanged`, which follows a refresh and a fetch. For each folder whose resolved `sessions.remove_after_merge` is on, it takes the candidates of that folder and, in the background:
    - removes the worktree when `is_merged(branch, base)` is true and the worktree is clean, through the existing `remove_worktree`, which also refuses a dirty one;
    - keeps the branch.

    One notice then says "Removed the worktree of <agent> in <folder>: <branch> was merged into <base>". A run already in progress is not started again.
- **Rationale**:
  - The merge test reads only, so it goes through `git2`; the removal writes, so it stays on the `git` CLI (project rule).
  - Requiring different tips means a fresh session, whose branch is still at its base, is never taken for merged.
  - A fast-forward merge is caught once the base moves past it.
- **Alternatives**: a timer. Rejected, because the clarification names the events. Removing the branch too. Rejected by the spec: the branch is kept.

## R11. Restore sessions

- **Decision**: `Shell::restore_sessions` returns at once when `startup.restore_sessions` is off. Saved sessions stay in the state database, so turning the switch back on restores them at the next open.
  - Restored sessions are already paused: they are listed as Done and reconnect only when the user sends a message (`027`).
  - The switch acts at the next workspace open, which is when restoring happens (FR-007).
- **Rationale**: this is the smallest change that gives the setting its meaning, without deleting anything.
- **Alternatives**: deleting saved sessions when the switch is off. Rejected: the effect could not be undone.

## R12. Tests

- **`coris_settings`**:
  - the new keys and their defaults, and parsing `updates.channel`;
  - `USER_ONLY` covering `notifications` and `updates`;
  - `resolve_at` for each scope;
  - `origin`, including user-only keys and defaults;
  - `remove` from a JSONC file with comments, from the workspace file, and for a missing key;
  - `file` for each scope.
- **`coris_workspace::updates`**:
  - drafts skipped;
  - Stable against Preview;
  - `v` prefixed and plain tags;
  - pre-release order;
  - no newer release;
  - a reply that does not parse.
- **`coris_agent`**: `notice_for` across the state pairs, and `worktrees_to_check`.
- **`coris_git`**: `is_merged`, covering merged, not merged, a fresh branch at its base, and a missing branch.
- **`coris_ui` window tests**:
  - the page renders its sections and hints;
  - each segmented control and switch writes its key and its hint or label follows;
  - the scope chips, the note, the dot, "From User" / "From Workspace" and Reset;
  - the locked sections and "Change in User settings";
  - the Workspace chip disabled without a file;
  - fields write on Enter;
  - the Default agent menu writes the id;
  - "Check now" with a stubbed reply in each of its three outcomes;
  - notifications recorded by the test sink for approval off screen and for finished in the background, and none on screen;
  - the sweep removing a merged, clean, idle worktree and leaving a dirty or running one;
  - Restore sessions off skipping the restore;
  - the status bar naming the scope's file.
