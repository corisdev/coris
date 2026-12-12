# Quickstart: Search in the workspace

## Gates

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test --release -p coris_project search -- --ignored   # SC-004
```

## Manual walk (1440×900, `cargo run -p coris -- <folder>`)

Folder: a few `.rs` files that use a word such as `refund`, a `.gitignore` with `target/`, and `target/out.rs` containing the word.

1. Click Search: the field has focus. Type `refund`: results grouped by folder and file, counts, "· ignored files skipped"; nothing from `target/`.
2. Toggle Aa, Whole word, Regex: the list changes each time. Type `ref(` with Regex on: the error shows, no results.
3. Pick a folder from "All folders ▾" with two folders open: only that one is listed.
4. Click a file row: its matches collapse; click again.
5. Click the second match: the file opens at it, every match highlighted, the line marked, "Match 2 of N" in the path bar, "Ln L, Col C" in the status bar.
6. Press F4 and Shift F4: the next and previous results open.
7. Cmd/Ctrl Shift F from the editor: the Search tab opens with the field focused.
8. Compare rows (26), path bar (28) and sidebar (320) with `Search.dc.html` @ `caee77e`.
