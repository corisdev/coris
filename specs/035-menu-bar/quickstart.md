# Quickstart: check the application menu bar

## Automated

```sh
cargo test -p coris_workspace menu
cargo test -p coris_ui menus
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Expected: the table matches `contracts/menus.md` (order, separators, owners, palette titles, macOS
layout); every action name builds; availability follows the **When** column; a palette command runs
the same action as its menu item.

## By hand on macOS

1. `cargo run -p coris -- <a git folder>`.
2. The system menu bar reads Coris, File, Edit, Selection, View, Go, Session, Git, Terminal, Help.
   The title bar has no menu labels.
3. Coris › Settings… opens Settings; Coris › Quit Coris asks first when a session or terminal runs.
4. File › Save is disabled with no file open; open a file: Save is enabled and shows ⌘S. File has no
   Exit and no Preferences ›; Help has no About Coris.
5. File › Open Recent lists recent folders; New Session (⌘N) opens the draft; with a file focused and
   an agent hunk, ⌘⌥N rejects the hunk and ⌘N still opens a new session.
6. View › Word Wrap shows a check while wrapping is on; toggling it from the palette updates the
   check the next time the menu opens.
7. Session › Stop Turn is enabled only while the selected session's turn runs and has no key.
8. Every Git item but Open Git Graph and Git Settings… is disabled; none of the disabled items
   disappear.
9. ⇧⌘P, type "git pull": "Git: Pull" is listed and disabled.
10. Help › Report Issue opens the issue page in the browser with no query string.

## By hand on Linux

1. The title bar has no menu labels and no ☰.
2. Ctrl Shift P, ">file: open folder": "File: Open Folder" opens the folder dialog.
3. Ctrl N opens a new session draft, also from an editor; in a focused terminal Ctrl N reaches the
   program.
