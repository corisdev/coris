# Quickstart: Settings screen

## Prerequisites

- Branch `feat/007-settings`, toolchain from `rust-toolchain.toml`.
- For the agents table: the fake agent in the user settings, as the window tests write it (see `contracts/ui.md`).

## Automated checks

```sh
cargo test -p coris_settings      # JSONC read, key-only write, errors with position, last_written
cargo test -p coris_workspace     # workspace file round trip with a settings object
cargo test -p coris_ui settings   # Settings window tests
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Expected: all pass (SC-001, SC-003).

## By hand

1. Write `~/.config/coris/settings.json`:

   ```jsonc
   {
     // keep this comment
     "files": { "hide_ignored": false, },
   }
   ```

   Start Coris on a folder: ignored files show (the comment and trailing comma read).
2. Break the file (remove a `}`): the window reports the error with its line and column, keeps the last values, and the file is not rewritten.
3. Press ⌘ , (macOS) or Ctrl , (Linux), or the gear in the title bar: the Settings tab opens, the right sidebar hides, the status bar reads "Settings".
4. Pick General, Permissions, Appearance, Keymap: each shows its heading and "Not available yet"; Agents returns to the table.
5. The table lists the built-in agents and any in `agents`; installed ones read "Found". Hover a long chat command: the tooltip shows all of it.
6. Leave a `settings.toml` in `~/.config/coris`: nothing in it applies and nothing is said.
7. No process starts when Settings opens (Activity Monitor / `ps`).

## Visual

```sh
cargo run -p coris_ui --features visual-test --example shot -- <folder> /tmp/settings.png settings
```

Compare with `../shoal-design/coris/screens/Settings.dc.html` at 1440×900: navigation 180 wide, agent rows 44 (SC-002). The `settings` view argument is added to the `shot` example by this feature.
