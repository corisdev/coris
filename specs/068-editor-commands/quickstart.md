# Quickstart: Editor commands of the menus (068)

```sh
cargo test -p coris_project edit
cargo test -p coris_git changed_rows
cargo test -p coris_workspace palette
cargo test -p coris_ui edit_commands
cargo test -p coris_ui line_changes
```

What each command does and when it is enabled: [contracts/commands.md](./contracts/commands.md).

| Scenario | Covered by |
|---|---|
| US1.1–1.3 Go to Line: text shown, `42:7`, past the end, `0`, Escape | `palette` units, window test |
| US1.4, 1.5 changes at rows 10 and 200, wrapping, a removal, a removal at the end; CRLF at the commit | `changed_rows` units, window test in a real repository |
| US1.6 a diff tab in front moves as its toolbar | window test |
| US1.7 last edit in another file, in a closed one; not after an agent's write or a reload | window test |
| US1.8 Back after each jump | window test |
| US2.1–2.6, US2.8 every command, one and several cursors | `edit` units |
| US2.7, SC-005 command, Undo once, same bytes and selections; Redo; typing before and after stays its own step | window test over LF, CRLF, no final newline, "é", emoji |
| US3.1–3.3, SC-006 three changed files saved, one changed on disk skipped before its notice shows, one read-only on disk fails | window test |
| US3.4–3.6 Save As…: new name and language, old file untouched, target open elsewhere, cancel, failure | window test |
| US3.7–3.10 Revert and Undo, Auto Save in both modes, New File's folder, Open File… outside the folders | window test |
| US4 occurrences from a word and from a selection, wrapping, typing in all, one Undo, Escape | `edit` units, window test |
| US5 brackets in strings, expand and shrink, whitespace setting kept | `edit` units, window test |
| Edge cases: read-only, picture, rendered Markdown, chat in front, find bar focused | window test on the enabled state and the keys |
| SC-002 every item of the list acts in some state | window test over the menu table |
| SC-003 each `edit` function and `changed_rows` on 10,000 lines | timed by hand with `--release`; no timing assert in CI |

## By hand

1. `cargo run -p coris -- <a git folder>`. Open a Rust file, change lines 10 and 200, press Alt F3
   (⌥ F3) twice, then once more: line 10, line 200, line 10.
2. Ctrl G, `120`, Enter. Go › Back returns.
3. Select three lines, Ctrl / twice, Alt ↓, Undo three times: the text and the selection are as at the
   start.
4. Change three files; in a terminal, `echo x >> <one of them>`; File › Save All. Two are saved and
   the message names the third.
5. File › Save As… to `copy.py`: the tab is `copy.py`, colored as Python, and the old file is
   unchanged.
6. View › Render Whitespace: dots and arrows show; restart, still on.
7. On macOS, check the keys shown in the system menu bar.

Then the full gates (SC-001): `cargo fmt --all --check`,
`cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
