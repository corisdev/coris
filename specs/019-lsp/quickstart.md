# Quickstart: checking Language Servers (019)

## Automated

```sh
cargo test -p coris_lsp          # plan (trust, on/off), framing, documents and encodings, shift_ranges,
                                 # symbol_chain, problems, install (fake release, bad checksum),
                                 # registry against the fake server
cargo test -p coris_workspace    # download helpers moved
cargo test -p coris_settings     # new lsp keys, lsp.auto_download user only
cargo test -p coris_ui           # window tests: status bar menu, warning dialog, PROBLEMS panel,
                                 # F8, definition list, references, Settings page, palette symbols,
                                 # Send to agent
```

`coris_lsp`'s tests start `coris-fake-lsp` (a `[[bin]]` of the crate, as `coris_agent` has
`coris-fake-agent`) that answers from a script, so no real server is needed in CI.

Then the gates of `CLAUDE.md` (fmt, clippy `-D warnings`, `cargo test --workspace`).

## By hand (macOS or Linux)

Prerequisites: a Rust project (Coris itself works), network for the download check.

1. **Nothing runs by default** — open the folder; `pgrep -f rust-analyzer` finds no child of
   Coris. (SC-001)
2. **Untrusted opt-in from the repository** — in an untrusted copy, write
   `.coris/settings.json` with `{ "lsp": { "enabled": true, "folders": { "<its path>": { "enabled": true } } } }`
   and reopen: still no process (neither key counts, also in the user's settings);
   the status bar menu shows the folder as "Not trusted"; Start → "Trust and turn on" trusts it
   (Settings › Permissions lists it) and starts the server. (SC-012, FR-026)
3. **Turn on** — status bar item › Start for the folder › confirm the warning. With rust-analyzer
   not on `PATH` (`PATH=/usr/bin:/bin`), "Downloading rust-analyzer…" then "Starting…", then the
   lightning icon and "1". The program is under `<data>/lsp/rust-analyzer/<version>/`. (US1, US7,
   SC-009)
4. **Diagnostics** — add `let x: u32 = "a";` and save: underline, tint, gutter mark, end-of-line
   message, counts; F8 jumps there; type above it and it stays on its text; fix it and it goes.
   (US2)
5. **PROBLEMS** — press the counts; rows sorted, click opens; "Send to agent" fills the composer.
   (US3)
6. **Hover, definition, references** — rest on a call (popover), Cmd/Ctrl-click a type (other
   file), Go Back, Shift F12 (Search tab "References to …"), F12 into `std` (read only). (US4, US5)
7. **Path bar and palette** — cursor in a method: path bar ends with "Type › method"; `@` in the
   palette lists the file's symbols; Cmd/Ctrl T finds a type in another file. (US6, US10)
8. **Completion** — type `self.` in a method: menu, docs beside, keep typing (filters at once),
   Enter inserts, one undo removes. (US8)
9. **Settings** — Settings › Language servers: switch a second folder, Turn off taplo, see the JSON
   preview, restart Coris: both folders are off; turned on, taplo stays off. (US9, SC-013)
10. **Stopping** — Stop in the menu or quit Coris: no server process after 2 s. (SC-002)
11. **Visual** — `cargo run -p coris_ui --features visual-test --example shot -- <folder> out.png`
    and compare with `Main.dc.html` and `Settings.dc.html` @ `7c0beff`. (SC-008)
