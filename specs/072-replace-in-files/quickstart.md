# Quickstart: checking Replace in Files (072)

## Tests

```sh
cargo test -p coris_project search
cargo test -p coris_project results
cargo test -p coris_project replace
cargo test -p coris_workspace local_history
cargo test -p coris_ui replac
cargo test --release -p coris_project -p coris_ui --lib -- --ignored --nocapture thousand_files large_replacement   # SC-004
```

| Criterion | Where |
|---|---|
| SC-002 bytes kept, Undo exact | `coris_project::replace`: LF, CRLF, mixed, byte order mark, no final newline, beyond ASCII |
| SC-003 changed lines | `coris_project::replace`, and a window test that edits a file after the search |
| SC-004 time, and the UI thread free | the ignored tests above; results in research R3 |
| SC-005 preview equals disk | `coris_project::replace`, every option of User Story 4 |

## By hand

Use a scratch folder, never a real project:

```sh
d=$(mktemp -d) && cd "$d" && git init -q
for i in 1 2 3 4 5; do printf 'let colour = 1;\r\nColour COLOUR\n' > "f$i.txt"; done
```

1. Press Replace in Files, search "colour", type "color", turn on Preserve Case. Each row shows the old
   text struck through and the new one: "color", "Color", "COLOR".
2. Type in `f1.txt` and leave it unsaved; open `f2.txt`. Dismiss `f5.txt`.
3. Replace All: the dialog counts 4 files. Confirm. The message says one file was left unsaved; `f1.txt`
   on disk is as before; `f5.txt` too. `git diff --no-index` or `xxd` shows both line endings kept.
4. In `f2.txt`, Undo takes the replacement back in one step; Redo it and save.
5. Press Undo in the message, or run "Undo Last Change in Files". All files are as at the start.
6. Replace one match with its button and with its key: the next match is selected and shown.
7. In a large folder, start a replacement of thousands of matches: the window stays usable, the count
   shows after a second, Cancel stops it, and Undo covers what was done. Type in an open file meanwhile:
   no key lags. Open a file not reached yet and type in it: its edits stay unsaved.
8. Press all four keys on macOS and on Linux, the digit one too; in a terminal on Linux, Ctrl Shift H
   goes to the program.
9. Compare with the design:

```sh
cargo run -p coris_ui --features visual-test --example shot -- <folder> /tmp/search.png replace=colour:color
```

### Done so far (2026-12-23)

- Step 9, on macOS.
- Steps 1 to 7 are covered by window tests, but for the feel of typing during a large replacement.
- **Not checked by hand**: steps 1 to 8 in the running app, on macOS and on Linux; the digit key on
  other keyboard layouts.
