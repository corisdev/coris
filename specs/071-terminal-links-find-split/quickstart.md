# Quickstart: Terminal links, find and split (071)

```sh
cargo test -p coris_terminal
cargo test -p coris_workspace menu
cargo test -p coris_ui terminal
cargo test -p coris_ui split
```

What each command does and when it is enabled: [contracts/commands.md](./contracts/commands.md).

| Scenario | Covered by |
|---|---|
| US1.3, 1.9 the forms, what surrounds them, wrapped rows, wide characters before a link | `links`, `text` units |
| US1.4–1.6, 1.8 order of places, `a/` and `b/`, `~/`, missing names, folders, marked links, symbolic links | `links` units in a temporary folder |
| SC-002 recorded output of cargo, rustc, tsc, eslint, pytest, go, gcc, grep -n, git diff: each cell gives the listed link or none | `tests/links/` |
| SC-006, FR-002 `ftp:`, `javascript:`, `vscode:`, devices, pipes, control and turning characters | `links` units, window test |
| US1.1, 1.2, 1.7, FR-005 underline with the key only, file at its line, address, with and without a program that reads the mouse; no byte sent, no selection | window tests |
| FR-004 no look-up without the key, nor while output runs past a still pointer | window test |
| US1.10 the menu with and without a link; Copy Link | window test |
| Links: text changes under the pointer, file deleted before the click, file outside the workspace | window tests |
| US2.2–2.4, 2.7 matches, wrapping around, options, invalid pattern, wrapped text, over 10,000 | `find` units |
| US2.5 the match, its number and the first row while output arrives; history empty, partly full, full | `find` units |
| US2.1, 2.6, 2.8, FR-008 opening with a selection, Escape, typing, paste and Tab in the bar; Find in an editor as before | window tests |
| US3.1, 3.5, 3.8 shares, focus after a close from either side, limits | `groups` units, window tests |
| US3.2–3.4, 3.6, 3.7 focus, divider, chips, splitting a task's terminal, a session's group | window tests |
| US4.1–4.7, FR-011 each item, and its enabled state in every situation of the contract | window tests |
| FR-013 `at_prompt` for a shell, a running program, `exec`, a task, an ended shell; removed control characters; a start-up file that starts another program | `tests/pty.rs`, `input` units, window test |

## By hand

Run `cargo run -p coris -- <a Rust project>` and open the Terminal tab. Use Ctrl for ⌘ on Linux.

1. Break a test and run `cargo test`. Hold ⌘ over the file and line of the failure: underline, hand,
   tooltip. Click: the editor shows that line in the middle (SC-005).
2. `cd` into a crate, run `cargo build` with an error, and open its link.
3. Run `printf '\e]8;;https://example.com\e\\click\e]8;;\e\\\n'`: the tooltip shows the address.
   With `ftp://` instead, nothing is a link.
4. Start `claude`, ask it to name a file with a line. ⌘-click opens it; a plain click still goes to
   the program.
5. `seq 1 5000`, then the Find key, `1234`: "1 of 1". Escape: the prompt has the focus.
6. `while true; do date; sleep 0.1; done`, find `:`. The view stands still and the counter grows.
7. Find bar open, run `yes | head -c 100000000`: typing and tab changes stay quick; Ctrl C stops it
   within 200 ms (SC-004, `--release`).
8. Press Ctrl Shift 5 on a real keyboard, on macOS and on Linux: the split opens. Try Ctrl Shift
   and the backquote (New Terminal) as well (research R10).
9. In the split, drag the divider with `htop` running on one side; double-click it; close either
   side.
10. Select two lines in a file, Run Selected Text: both run. Start `claude` in the terminal and run
    it again: a new terminal opens.
11. In a folder that is not trusted, open an executable script, Run Active File: Coris asks. Cancel:
    nothing runs.
12. On macOS, read the Terminal menu in the system menu bar with and without a terminal.

Then the full gates (SC-001): `cargo fmt --all --check`,
`cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
