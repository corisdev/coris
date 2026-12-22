# Quickstart: validating 060

## Automated

```sh
cargo test -p coris_workspace          # write_folders, make_untitled, save_as, copy/forget_workspace
cargo test -p coris_ui workspace       # add/remove rewrite, Untitled, close dialog, Save As
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Expected: all pass; each row of `contracts/workspace-api.md` has a test.

## By hand

1. **Saved file (US1)**: open a `.coris-workspace` file; File › Add Folder to Workspace… → pick a folder. `cat` the file at once: the folder is listed. Remove it from the Explorer: gone from the file. Add a workspace setting in Settings › General (Workspace scope), then add a folder: the setting is still in the file.
2. **Untitled (US2)**: open one folder; add a second. Title bar and Explorer read "Untitled (Workspace)"; `ls "<user data>/workspaces"` shows one file. Open a file and start an agent session; Quit (no workspace question). Start: same folders, open file and session. File › Open Recent: no Untitled entry.
3. **Stays Untitled**: remove a folder from it: still "Untitled (Workspace)", file updated.
4. **Close (US3)**: close the window → "Save workspace configuration as a file?". Cancel: window stays. Close again → Don't save: window closes, the file in `workspaces/` is gone. Repeat with an unsaved editor: the file question comes first. Open another folder in the same window instead of closing: the same question.
   Then check the chats: open a folder that has agent sessions, add a second folder, close, Don't save, open the first folder again: its sessions are still there.
5. **Save As (US4)**: build an Untitled workspace, File › Save Workspace As… → `team.coris-workspace`. Title "team (Workspace)"; the Untitled file is gone; Open Recent lists `team`; quit and start: tabs and sessions are back.
6. **Close → Save**: Untitled workspace, close → Save → pick a path: window closes, file written. Again with the picker cancelled: window stays.

7. **Start-up (FR-015)**: with an Untitled workspace open, `kill -9` this Coris and start again: it is back. Set Settings › General start-up to the welcome screen, quit, start: it is back. Quit, start with a folder path: only that folder; quit, start without one: it is back.
8. **Broken file (FR-016)**: break the JSON of an open workspace file by hand, add a folder: an error toast, and the file is unchanged.

Use a scratch `HOME` for steps 7 and 8, so your own Coris data is not involved.

`<user data>` is `~/Library/Application Support/Coris` on macOS and `$XDG_DATA_HOME/coris` (or `~/.local/share/coris`) on Linux (see `coris_workspace::user_data_dir`).
