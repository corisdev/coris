# Quickstart: checking fonts, density and layout (016)

Rows, ids and keys are in [contracts/ui.md](./contracts/ui.md), values in [data-model.md](./data-model.md).

## Tests

These do not depend on each other:

```sh
cargo test -p coris_settings
cargo test -p coris_ui --lib appearance
cargo test -p coris_ui --lib select_menu
cargo test -p coris_ui --lib theme
cargo test -p coris_ui --lib general_view
```

| Requirement | Where |
|---|---|
| FR-003, FR-006, edge cases | `coris_settings`: clamping, unknown values, a folder that sets them, the names of each menu |
| US3.8 | `coris_settings`: General's sizes set in each layer and in none. `general_view`: "From Appearance", Reset at User scope |
| FR-002, SC-003 | `appearance_view`: the preview after each control; − at 11, + at 18 |
| US2.6 to 2.10 | `select_menu`: keys, search, two Escapes, focus back on the chip, above the chip in a low window |
| US3.3 | Window tests: heights in both densities; at 18 px a 22 px row is 26 |
| US3.4 | Window tests: a menu, a chat message, a diff, a path; a scrolled chat keeps its place |
| SC-004 | Window test: both windows in the first frame after a change; a new window reads the file |
| US3.5 | Window test: message and message box at 640 and Full width in a window of 1,600 |
| US3.7 | `widgets`: the bar with the flag on and off. On, then System with no reading, is off |

No text size left out:

```sh
grep -rnE 'text_size\(size\(theme::' crates/coris_ui/src        # nothing
```

## By hand

1. Settings › Appearance. − and + on both fonts: menus, lists and chat follow the first, the editor, terminal, diffs and
   paths the second. Look for cut text at 18 in every view of the right sidebar, the status bar and the dialogs.
2. Code font › Choose a font…: type "mono", Enter. Open it again: the font stands under the others. Escape twice.
3. With no `interface_font` in the file, on a computer without Inter: the chip reads "System UI", with no icon. Write `"code_font": "Berkeley Mono"` in `settings.json`: the icon, the tooltip, the row "Not installed".
4. Ligatures off: `->` in a file, a diff and a chat's code. The terminal does not change.
5. Compact, with a long chat scrolled up and the Git Graph open: both keep their place.
6. macOS: turn Reduce motion on in System Settings, return to Coris: "Currently on", and a running turn's ring is still; a toast,
   a dialog and a panel appear and go without moving, the text cursor still blinks.
   Linux with GNOME or KDE: the same without leaving the window. Without a portal: no note.
7. Two windows: a change in one is seen in the other at once. Restart: all of it is still there.
8. Set Editor font size on General, change the code size: the editor stays. Reset: it follows.

## Compared with the design

```sh
for v in fonts code-font list missing compact; do
  cargo run -q -p coris_ui --features visual-test --example shot -- . /tmp/016-$v.png appearance=$v
done
```

SC-002: font rows 44, preview 380, within 1 px.

## Gates

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```
