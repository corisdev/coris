# Quickstart: Split view

## Automated

```sh
cargo test -p coris_workspace layout
cargo test -p coris_ui split
```

Then the full gates (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`).

## By hand (`cargo run -p coris -- <git folder>`)

1. Start two chat sessions (New session, Claude Code and Codex, each on its own worktree). Press **Split right** or `Ctrl \`: two equal panes with headers; the right sidebar is hidden; the right pane shows the other session.
2. Send a message in each pane; both stream at once (SC-004). A permission card appears in its own pane and the decision affects that session only.
3. Click the left pane, then choose a session in the sidebar: it opens in the left pane.
4. **Show sidebar**: the sidebar returns, the panes narrow equally. **Close split**: one pane, sidebar as before, both sessions still running.
5. Split again, quit and reopen the folder: the split and both sessions are back.
6. Start a terminal session (Run as Terminal) and put it in a pane: its terminal shows in the pane.
7. Visual check against `Split.dc.html` at 1440×900.
