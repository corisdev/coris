# Quickstart: validating 055

## Automated

```sh
cargo test -p coris_project search      # PathFilter, folder_include, seed, walk pruning
cargo test -p coris_ui search           # fields, toggles, invalid pattern, seeding
cargo test -p coris_ui files            # Find in Folder… on subfolders and roots
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Expected: all pass; the cases of `contracts/search-filter.md` each have a test.

## By hand

1. `cargo run -p coris` and open this repository.
2. Files tab → right-click `crates/coris_ui` → "Find in Folder…". The Search tab opens with details shown and "files to include" = `./crates/coris_ui`. Type `SearchPanel`: only files under `crates/coris_ui` are listed.
3. Add `*.md` to "files to include" (`./crates/coris_ui, *.md`): Markdown files elsewhere appear too.
4. Type `tests` in "files to exclude": test folders disappear. Type `src/[a`: the summary shows the error in red and nothing runs.
5. Turn off "Use Exclude Settings and Ignore Files", search for a word in `target/`: matches under `target/` appear, and "· ignored files skipped" is gone.
6. Turn on "Search only in Open Editors" with two files open: only those two are listed.
7. Add a second folder to the workspace; Find in Folder on its root gives `./<name>`, and only that folder is searched.
8. In an open file, select `parse` on one line and press Cmd Shift F (Ctrl Shift F on Linux): the field reads `parse` and results are listed. Put the cursor inside a word with no selection: that word is used. Select across two lines: the field keeps its text.
9. Visual: `cargo run -p coris_ui --features visual-test --example shot -- . /tmp/search.png search=foo` — the include and exclude fields are no longer faded; no "All folders ▾".
10. Performance (SC-004), release build (`cargo run --release -p coris`): generate a folder of 100,000 small files (`mkdir -p /tmp/big/src /tmp/big/target && for i in $(seq 1 100000); do echo "line $i" > /tmp/big/src/f$i.txt; done`, then copy a few thousand into `target/`), open it, put `target` in "files to exclude" and search `line 5`: first results within 1 s. Then Find in Folder on `src`, and compare with the whole-folder search: the narrowed one finishes sooner. Record both times in tasks.md T021.
