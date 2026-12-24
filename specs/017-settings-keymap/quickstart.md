# Quickstart: Settings, Keymap page

## Automated checks

```sh
cargo test -p coris_settings keymap
cargo test -p coris_ui keymap
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The window tests cover SC-003 and SC-004 (research R12).

## Visual check (SC-002)

```sh
cargo run -p coris_ui --features visual-test --example shot -- <folder> /tmp/keymap.png keymap
```

Compare the result with `../shoal-design/coris/screens/SettingsKeymap.dc.html` at 1440×900. The header should be 30 high, groups 26, rows 31, key caps 20 and the search field 300×28. The `keymap` shot mode loads a `keymap.json` that gives one changed row, one conflict and one row being recorded, as the design does.

## By hand

1. `cargo run -p coris`, press Ctrl , (⌘ ,) and choose Keymap. Expect the groups GENERAL, SESSIONS AND AGENTS, FILES AND SEARCH, GIT, EDITOR and TERMINAL, with "New session" showing "+ Add" and "Not set".
2. Type `split`: only "Split right" remains. Clear the field, focus it and press Ctrl K: only "Open command palette" remains.
3. Press the keys of "Show all commands", then press Ctrl B. "▲ Also “Toggle sessions sidebar”" appears on both rows, and Conflicts · 2 counts them. The status bar reads "Saved to ~/.config/coris/keymap.json", and the file holds one entry.
4. Press Reset on that row. Its keys go back to Ctrl Shift P and the file holds `[]`.
5. Record a binding for New session and press it: the New session dialog opens, with no restart.
6. Press "Open keymap.json" and add `{ "keys": "ctrl-alt-x", "action": "nope::Nope" }`, then save. The page shows "Skipped entry 2: unknown action nope::Nope" and the other entries still apply.
7. Press Ctrl B, then Ctrl Alt B: the sessions sidebar hides, then the right sidebar hides. Press them again and the sidebars come back. Press Ctrl P: the palette opens with files only.
8. On Linux, in a terminal tab, press Ctrl B and Ctrl P: the shell receives them (for example `tmux`, or readline's back-char).
