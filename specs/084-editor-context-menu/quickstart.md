# Quickstart: checking the editor's context menu

## Automatic

These do not depend on each other and can run at the same time:

```sh
cargo test -p coris_workspace menu
cargo test -p coris_project references
cargo test -p coris_lsp registry
cargo test -p coris_ui editor_menu
```

Then the gates: `cargo fmt --all --check`,
`cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.

What the window tests cover:

| Test | Story |
|---|---|
| Right-click outside the selection moves the cursor; inside keeps it | 1.2, 1.3 |
| Groups with a server that offers everything, with one that offers part, and with none | 1.1, 1.7, 3.6 |
| Cut and Change All Occurrences picked with the mouse and with Enter | 1.5 |
| A read-only file | 1.8 |
| The key shown, also after a change in `keymap.json` | 1.9 |
| Escape gives the focus back | Edge cases |
| Names of the four places | 2.1, 2.2, FR-021 |
| Type definition; one and several implementations; Find All with one | 3.1 to 3.4 |
| Asking again and F4 on implementations | 3.5 |
| Selection, file and Explain with text in the box, and with no session; nothing sent | 4.1 to 4.7 |

## By hand

1. `cargo run -p coris -- <a Rust folder>`, turn its language server on, and wait until it is ready.
2. Right-click a variable: compare the groups and order with FR-002; each command shows its key.
3. Go to Type Definition, then Go Back. On a trait's method: Go to Implementations, then Find All
   Implementations; F4 steps through the list.
4. Select a function, pick Add Selection to Chat, then Explain: the box holds both, nothing is sent.
5. Right-click in a `.txt` file outside a repository: no Go to, Find or Git group, no doubled line.
6. Make the window low: the menu stays inside it and scrolls.
7. Settings › Keymap: names in title case; search "find all ref".
8. Look at the menu beside a tab's context menu, in a dark and a light theme.

### Checked on 2026-12-23

- 2 (items and order), 3 (without F4): rust-analyzer 0.3.3162 on a small crate, driven through the
  window in a test that was not kept. Definition, type, two implementations and references were right.
- 8: screenshots in Dark Modern and Solarized. Every theme of `016` is dark, so none is light.
- 4 to 7, and F4: by the window tests only.
- Not checked: the packaged app by hand, and Linux.
