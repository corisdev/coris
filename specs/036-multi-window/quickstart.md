# Quickstart: Multiple windows

Validation walk for `036`. Automated checks first, then a manual walk for what window tests cannot
reach (the Dock, the system menu bar, the platform's quit on the last close).

## Automated

```sh
cargo test -p coris_workspace open_window
cargo test -p coris_ui startup
cargo test -p coris_ui windows
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

Expected: the tests listed in research R12 pass.

## Manual (macOS, then Linux)

Prerequisites: two git folders `A` and `B`; an agent installed (Claude Code or the fake agent).
Settings › General › "When Coris starts" = "Reopen last workspace".

1. `cargo run -p coris -- A`. Start a session and send a message.
2. ⇧⌘N (File › New Window): a second window, offset, shows Welcome. Open `B` from it; the time
   from ⇧⌘N to `B` shown is under 5 s (SC-001). Each window
   lists only its own sessions; open a terminal in each (US1).
3. In window B, Ctrl R, hold ⌘ and press Enter on `A`: window A comes to the front, no third window
   (US3). In window B, File › Open Folder… → `A`: same.
4. Focus window B (no session selected): Session › Stop Turn is disabled; focus A during a turn: it
   is enabled. File › Open Recent lists the same entries in both (US5).
5. Agent usage popover in window B shows the quota reported in window A (Edge Cases).
6. Start a long turn in A, then close window A (⇧⌘W): "Close window? 1 agent session is running and
   will be stopped." Cancel keeps it; Close closes A only; B keeps working (US4.1).
7. Reopen `A` in a new window, leave a file unsaved in each window, ⌘Q: each window comes to the
   front for its unsaved question, then one "Quit Coris?" with the totals. Quit (US4.2).
8. `cargo run -p coris` (no path): A and B come back in two windows, the last focused in front
   (US4.3).
9. Close both windows (macOS): the menu bar stays; only New Window, Open Folder…, Open Workspace
   from File…, Open Recent, Settings… and Quit are enabled; About Coris and Check for Updates… are
   disabled. Click the Dock
   icon: a Welcome window. Close it, ⌘Q: quits without a question. Start again: the windows open
   when the last one closed come back (US4.6–4.7).
10. Linux: closing the last window quits Coris after the same questions.
11. Settings: switch "When Coris starts" to "Welcome" in one window; the other window's Settings
    shows the new value without a restart (FR-009).
