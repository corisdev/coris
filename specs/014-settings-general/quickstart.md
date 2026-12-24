# Quickstart: Settings, General page

These checks prove the feature works. Details are in [data-model.md](./data-model.md) and [contracts/ui.md](./contracts/ui.md).

## 1. Gates

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Scoped while iterating:

```sh
cargo test -p coris_settings        # new keys, resolve_at, origin, remove, file
cargo test -p coris_workspace updates
cargo test -p coris_agent notice_for worktrees_to_check
cargo test -p coris_git is_merged
cargo test -p coris_ui general       # window tests of the page, notifications, sweep
```

## 2. Visual

```sh
cargo run -p coris_ui --features visual-test --example shot -- <folder> /tmp/general.png general
```

Compare with `../shoal-design/coris/screens/SettingsGeneral.dc.html` at 1440×900. The check covers:

- two columns;
- rows 44 high, switches 34×20, segments 24 high and fields 190×26 (SC-002);
- with a folder scope selected in the shot: a dot, "From User", Reset, and locked user-only sections.

## 3. By hand

1. **Startup**: open Settings › General and choose "Welcome". Restart Coris: the Welcome screen appears, and `~/.config/coris/settings.json` holds `"startup": { "open": "welcome" }`.
2. **Folder override**:
   - Select a folder chip and turn off "Hide ignored files". The row shows a dot and Reset, and Files shows ignored entries for that folder only. `<folder>/.coris/settings.json` holds the key, and the status bar names that file.
   - Press Reset. The key is gone from the file, and the row reads "From User".
3. **Locked sections**: at Workspace or a folder, STARTUP, NOTIFICATIONS and UPDATES are dimmed and locked. "Change in User settings" returns to User.
4. **Default agent**: press the chip. The registry's agents are listed, and uninstalled ones are dimmed. Choose one, then open New session: it is preselected.
5. **Updates**:
   - Press "Check now". The hint shows "Coris <v> is available" with a link, or "Up to date".
   - Turn off the network and press it again. It reads "Could not check: …".
   - Coris made no request before the button was pressed: watch with Little Snitch or `nettop` on macOS, or `ss -tp` on Linux.
6. **Notifications**:
   - Start a session that asks for a permission, then select another session. A system notification reads "<agent> in <folder> needs approval".
   - Send Coris to the background while a turn runs. "… finished" appears when it ends.
   - Turn on "Play a sound" and repeat: the notification plays the default sound.
7. **Merged worktree**:
   - Merge a finished session's branch into its base and press refresh in Changes. The worktree folder is removed, the branch remains, and a notice names the session.
   - A worktree with uncommitted changes, or a running session, is left alone.
8. **Restore sessions**: turn it off and reopen the workspace. The sidebar lists no restored sessions. Turn it back on and reopen: they return, paused.
