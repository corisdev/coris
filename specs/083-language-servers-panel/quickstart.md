# Quickstart: Language servers panel and scrollbars (083)

```sh
cargo test -p coris_lsp urgency
cargo test -p coris_workspace collapsed
cargo test -p coris_ui lsp_
cargo test -p coris_ui scrollbars
cargo test -p coris_ui palette
cargo test -p coris_ui branch_picker
cargo test -p coris_ui theme_picker
```

Behaviour: [contracts/ui.md](./contracts/ui.md). File format: [data-model.md](./data-model.md).

| Scenario | Covered by |
|---|---|
| US1.1, 1.2, 1.11 place, width, closing, focus given back, one dropdown at a time | window tests |
| US1.3–1.6, 1.10 rows, dot, long state, buttons on hover and highlight, install rows | `urgency` units, window tests |
| US1.7–1.9 stays open or closes, trust question, offer, footer during a search | window tests |
| US2.1, 2.4–2.6 none when it fits, drag, content change, field and footer in place | window tests on the four lists |
| US2.2, 2.3 the mode for each system and setting | `scrollbars` units; by hand |
| US3 empty at opening, mark, no match, keys, highlight in view | window tests |
| US4 fold, Collapse All during a search, file written at once and otherwise unchanged, reopened, single folder writes nothing | `collapsed` units, window tests |
| Edge cases: read-only and broken file, same names, small window, folder removed while open | window tests |

## Compare with the design

```sh
cargo run -p coris_ui --features visual-test --example shot -- <folder> panel.png lsp-panel=<file>
```

Next to `Main.dc.html` with the panel open, at 1440×900 (SC-006).

## By hand

1. A workspace of several folders with servers on. Open the panel, restart a server with two presses
   (SC-001); the row goes yellow, then green, and the panel stays.
2. Collapse `infra`, read the `.coris-workspace` file, quit, start: still collapsed.
3. Save As into another folder: the list still names the same folder.
4. macOS: open the quick pick in a large project. No scrollbar; scroll: it shows and fades. Drag it.
   Repeat with System Settings › Appearance › Show scroll bars: Always; it is the same.
5. GNOME: the same with `gsettings set org.gnome.desktop.interface overlay-scrolling true`, then
   `false`, restarting Coris each time: hidden until needed, then permanent.
6. KDE or another desktop: permanent.
7. In a workspace of 30 folders, reach one folder's Stop by keyboard (SC-002), and with 50 folders
   of 4 servers type and scroll in a release build (SC-005).

Then the full gates: `cargo fmt --all --check`,
`cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
