# Quickstart: checking Codicons everywhere

## Automated

```sh
cargo test -p coris_ui icons          # every Codicon loads; component paths give codicon bytes
cargo test -p coris_ui no_lucide      # no IconName left in coris_ui and coris sources
cargo clippy --workspace --all-targets -- -D warnings
```

Expected: all pass; `grep -rn IconName crates/coris_ui/src crates/coris/src` prints only the
explanatory comment.

## Against the design

Take the shots and put each next to the screen named (open the design canvas at `3f880c2`):

```sh
cargo run -p coris_ui --features visual-test --example shot -- . /tmp/files.png files
cargo run -p coris_ui --features visual-test --example shot -- . /tmp/search.png search=icon
cargo run -p coris_ui --features visual-test --example shot -- . /tmp/changes.png changes
```

- Title bar, sessions sidebar, center tabs, composer (Commands button, mode menu: `shield`,
  `code`, `checklist`), status bar (`symbol-event`), right sidebar → `Main.dc.html`.
- Search view → `Search.dc.html`; Source Control → `SourceControl.dc.html`.

By hand in `cargo run`:

1. Open a confirmation dialog (discard changes): the × and the warning are codicons (`Dialogs.dc.html`).
2. Settings › Appearance: select chevrons; Settings › Git: Fetch is `repo-fetch`, Prune `clear-all`.
3. Start a chat turn: the spinner is the turning `loading`; Stop shows `debug-stop`.
4. Editor find (Ctrl F): case, regex, replace, previous / next, close are codicons.
5. A notification (finish a session in the background): `pass` / `info` / `warning` / `error`.
6. Edit a file without saving: the tab's dirty dot is `circle-filled`.
