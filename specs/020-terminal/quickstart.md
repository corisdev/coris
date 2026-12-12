# Quickstart: Terminal

## Gates

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

`cargo test -p coris_terminal` spawns `/bin/sh` in a PTY (research R14); it needs no network and no agent CLI.

## Manual walk (1440×900, `cargo run -p coris -- <workspace with two folders>`)

Prerequisites: `claude` installed and logged in (`claude --version` works in Terminal.app); optionally `codex`, `vim`, `htop`.

1. Start Coris and list its children: `pgrep -P <coris pid>` prints nothing (SC-006, FR-012).
2. Open `main.rs` from the second folder, then select Terminal: a prompt appears in under half a second, `pwd` prints the second folder (US1-1, FR-017). Close the file tab, press "+": `pwd` prints the first folder.
3. `ls --color=auto` (or `ls -G`), `printf '\e[38;2;255;100;0mtrue\e[0m\n'`, `echo "Tiếng Việt 日本語 🙂|"`: colours show, the `|` sits right after the emoji's two cells (US1-4, US1-7). Type Vietnamese with Telex: composition shows at the cursor (US1-8).
4. `vim`, `:q`; `htop`, `q`: earlier output comes back (US1-5). Hide and show the right sidebar while `htop` runs: it redraws to fit (US1-6).
5. Run `claude` in a git folder: its interface renders; ask "read Cargo.toml and summarise it"; approve with arrows and Enter; paste three lines: they arrive as one paste. The chip says "claude", then "zsh" after Ctrl C twice (US2, SC-001).
6. "+" twice, `sleep 100` in one, switch chips, come back (US3-2). Close the `sleep` chip: "Close terminal? sleep is still running." Cancel, then Close. Close an idle chip: no question (US3-5). Close all: "No terminal", nothing starts (US3-6).
7. `seq 1 20000`, scroll up to line 10001 at most; select across lines, Cmd/Ctrl Shift C, paste into an editor tab (US4). With `htop` running, Shift drag selects instead of clicking (US4-3).
8. `yes` for ten seconds: switching tabs stays instant; Ctrl C stops it (SC-004).
9. `exit 3`: "Process exited with code 3", Enter closes it; `exit` closes the chip at once (US5).
10. Start Coris with `env -u SHELL cargo run -p coris -- <folder>` (as from the Dock without `$SHELL`): the terminal still runs your login shell (zsh on a default macOS), not `/bin/sh`; `echo $0` shows `/bin/zsh` (US6-1, FR-018). Then set `[terminal] shell = "/bin/bash"`, `args = ["--norc"]` in `~/.config/coris/settings.toml`, "+", `echo $0`: `/bin/bash`. Put the same table in `<folder>/.coris/settings.toml` with `/bin/false`: ignored (US6).
11. Run `sleep 100` in a terminal and quit: "Quit Coris? 1 terminal has a running program." Cancel keeps everything; Quit exits and `pgrep sleep` is empty.
12. Compare the terminal bar and body with `Main.dc.html` @ `fc62caf` (SC-007).
