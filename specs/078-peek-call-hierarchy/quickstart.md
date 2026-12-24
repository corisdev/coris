# Quickstart: checking peek and callers (078)

## Tests

```sh
cargo test -p coris_lsp --lib calls              # the tree: levels, "again", steps, 1,000 rows, summary
cargo test -p coris_lsp --features test-support --test registry   # requests, cancelling, lent files, nothing started
cargo test -p coris_lsp --test boundary          # no protocol types outside
cargo test -p coris_git line_now
cargo test -p coris_project references
cargo test -p coris_workspace menu               # both menus and the diff's
cargo test -p coris_ui --lib peek                # window tests of US1 and US2
cargo test -p coris_ui --lib references          # window tests of US3
cargo test -p coris_ui --lib code_actions        # window tests of US4
```

With a real server, and in a release build:

```sh
rustup component add rust-analyzer               # or CORIS_RUST_ANALYZER=<path>
cargo test -p coris_lsp --test real_calls -- --ignored
cargo test --release -p coris_ui --lib peek::tests::five_mebibytes -- --ignored --nocapture
```

| Criterion | Where |
|---|---|
| SC-002 nothing moved after a peek | Window tests in a file, a unified and a split diff: scroll, cursor and selection before and after, also with the line at the bottom of the view and with wrapped lines |
| SC-003 100 ms | `five_mebibytes`, from the answer to the drawn panel |
| SC-004 direct calls only | `real_calls`: a small crate with calls in two modules, an import, a comment, a method through a trait, and a function that calls itself |
| SC-005 two keys | Window test: Alt F12, Escape |
| FR-002 | Window test: text, undo, line numbers and places visited are the same; in a split diff both sides of each row stay level |
| FR-006 | `registry`: `$/cancelRequest` is sent when the tree is dropped; no request for a row that was not opened |
| FR-008 | Window test: the message box holds the text of "Send to agent", nothing is sent |
| FR-009 | `registry`: a lent file of a language without a running server starts none, also after the next `ensure` |
| FR-011 | The window tests above, with several definitions and a peek inside the panel |

Measured on 2026-12-24, on macOS (Apple silicon):

- `real_calls` with rust-analyzer 2026-12-14: the callers of six functions are their direct calls and no more, among them
  a method called through `dyn` and a function that calls itself (SC-004).
- `five_mebibytes`, median of five: 11 ms in a file, 10 ms in a diff, on plain text (SC-003). With Rust code the parser
  for the colors needs about 300 ms more for 5 MiB. The app runs it beside the window, so the panel does not wait for it
  and the colors come after the text.

Then the gates of `CLAUDE.md`.

## By hand

In a trusted Rust folder with its server on:

1. Put the cursor on a function of another file, press Alt F12: its code is under the line. Escape: all is as before.
2. Peek on the last visible line: the line and the whole panel are in view.
3. In the panel, peek at a name, then Back. Enter opens the file; Go Back returns.
4. Change the file above the line while the panel is open, then delete the line: the panel moves, then closes.
5. Open an unstaged change. Click a name, press Alt F12, in both forms. Right-click a removed line: the items are off and
   say why. The same in the diff of a commit.
6. In the review of an agent's session, peek at a changed line. Edit that line in the file without saving: a note.
7. Peek References from the Go menu: the uses by file; ↓ shows the next. "Open in References" moves them. Narrow the pane
   below 480: the list goes under the code.
8. Shift Alt H inside a function's body: its callers. Open two levels; a function that calls itself says "again". F4 goes
   through the rows. Turn the list. A caller in a changed file has its letter.
9. In a TOML file with taplo: Shift Alt H says "taplo cannot list callers".
10. Ctrl . on an error without a fix: AGENT is there, the message box is filled, nothing is sent.
11. Turn the folder's servers off and repeat 1 and 8: a note, and no server starts.
12. Compare with the board: `cargo run -p coris_ui --features visual-test --example shot -- <folder> peek.png peek`, and
    `calls`.
