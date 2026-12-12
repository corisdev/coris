# Quickstart: Editor

## Gates

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Manual walk (1440×900, `cargo run -p coris -- <demo folder>`)

Demo folder: a few `.rs` and `.md` files, `big.log` over 5 MiB, `logo.png`, a CRLF file.

1. Double-click `main.rs`: a tab opens after Terminal; line numbers, path bar and colours show (US1).
2. Type: dot on the tab. Cmd/Ctrl S: dot gone; `git diff` in the folder shows only your edit.
3. Open three files, switch: each keeps cursor and undo (US2). Change one, close it: Save changes dialog; try all three buttons.
4. Settings: Auto save "After delay": type, wait 1 s, the dot goes. "On focus change": switch tab, it saves.
5. From a shell `echo x >> main.rs`: a clean buffer updates; with an unsaved edit, the notice appears (US4). `rm main.rs`: "Deleted on disk"; save recreates it.
6. Double-click `big.log`, `logo.png`: a message, no tab (US5).
7. Quit with two tabs open, restart: both return, same active one (US6).
8. While it runs: `pgrep -P <pid>` shows no child process (SC-005).
9. Compare the tab strip, path bar and code area with `Main.dc.html` @ `caee77e` (SC-006).
