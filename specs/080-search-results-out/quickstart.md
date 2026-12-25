# Quickstart: checking search results to the agent, and in a tab (080)

Texts, keys and ids are in [contracts/ui.md](./contracts/ui.md).

## Tests

```sh
cargo test -p coris_project listing
cargo test -p coris_project search
cargo test -p coris_project results
cargo test -p coris_project references
cargo test -p coris_lsp calls
cargo test -p coris_workspace nav
cargo test -p coris_ui results
cargo test --release -p coris_ui --lib -- --ignored --nocapture ten_thousand_results   # SC-005
```

| Requirement | Where |
|---|---|
| FR-003, SC-003 | `listing`: sent and left out add up, for lists under, at and over 16 KB, and one with a 20 KB query |
| FR-004 | `results`: as a list and as a tree, with folded rows, after Dismiss |
| FR-005 | `listing`: lines and file names with backticks, `@name`, `/command`, a fence |
| FR-001, FR-002, SC-004 | Window tests: the message box after the click, no entry in the session, no attachment, no mention for a list |
| US2.4 | Window test: a match, then the list; the mention is still a mention |
| FR-006, FR-008 | Window tests: a tab keeps its list through another search of the view; Refresh; closing stops the search |
| US3.2 | Window test: Enter on a line, then Go Back |
| US3.3 | `listing`: matches that touch, the start and end of a file, a file that changed |

## By hand

In a scratch folder with a git repository, and an agent installed:

1. Search a word with about ten results. Type "Rename these" in the message box, press "Send to agent":
   the Chat tab shows, the text comes after yours, the caret is under it, nothing is sent.
2. Right-click a file, then a match, and pick "Send to Agent" each time. Then Shift F10 on a selected row.
3. Close every session and send again: New session opens with the text.
4. Start a session in its own worktree and send: the second line names the folder and its branch.
5. Find All References and Show Call Hierarchy on a function, and send each.
6. Search "e" in a large folder. The links are faded until the search ends; then the text ends with
   "… and N more in M files".
7. "Open in editor", then search something else: the tab stays. Context Lines, Enter on a line, Go Back,
   find a word, select over several rows and copy, Refresh after changing a file.
8. Scroll a tab of 10,000 matches with Context Lines on, in a release build.
9. Compare with the design:

```sh
cargo run -p coris_ui --features visual-test --example shot -- <folder> /tmp/results.png results=refund
```

## Gates

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Results, 2026-12-25

- Gates: format, Clippy and all tests pass (macOS).
- `ten_thousand_results`, release build: the tab opens in 5 ms with 10,000 matches in 500 files; Context
  Lines takes 15 ms (60,499 rows); a frame while scrolling takes 2.6 ms. These are times of the test
  window, which draws nothing on a screen. The virtual list stays (R6).
- Step 9: `results=refund` compared with card 3. Only the syntax colours differ (spec, Deviations).
- **Not done by hand**: steps 1 to 8, in the running app with a real agent and language server. Window
  tests cover steps 1 to 5 and 7 with stand-ins for both; of step 6 the faded links and the cut text are
  tested apart.
- Not run on Linux.
