# Quickstart: validating 058

Prerequisites: a Linux desktop with an X11 and a Wayland session, a Mac with
macOS 14 or later (Apple silicon, no developer tools, if possible), git.
Contracts: `contracts/`; rules: `data-model.md`.

1. **Gates**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
2. **Core**: `cargo test -p coris_workspace command::` covers the arguments, `route`
   and link-state tables, the channel over a real socket (answer, hold, end of
   either side, wrong protocol, oversized line, a 10 s limit shortened by the
   test), the lock with two owners, and install and uninstall in a temporary home.
3. **Windows**: `cargo test -p coris_ui commanding::` covers each step of `route`, the
   request of an agent, `--wait` (close, save and close, quit, command gone), and
   a request during the quit questions.
4. **Mac first** (research R14): run its three checks before building on them.
5. **Open** (US1): with a packaged build and Coris closed, `coris .`; close the
   terminal: Coris stays. Repeat with the folder open, with another folder open,
   with the welcome screen, with `coris /nowhere`.
6. **At the same moment** (SC-003): 100 times, on Linux in a data folder of its own:
   `coris a & coris b & wait`; one `coris --app` process, two windows; quit.
7. **Install** (US2, US4): on the Mac, install, cancel the password once, uninstall,
   then with a second copy, with the copy deleted, with a plain file in the place,
   from the disk image. On Linux, with and without `~/.local/bin` in `PATH`. After
   each, only the link differs.
8. **After the script** (`056`): `coris .` works; Settings shows "Installed by the
   installer" and no Uninstall. After an update, `coris --version` is the new one.
9. **Options** (US5): every line of `coris --help`, against `data-model.md`.
10. **Git** (US6, SC-004): `git config core.editor "coris --wait"`; `git commit`,
    `git rebase -i`, one ended by Ctrl C, one while Coris is killed.
11. **Own terminals** (US7): with nothing installed and two windows, `coris README.md`
    in the one behind; `coris --version` with another copy on `PATH`; an agent runs
    `coris README.md` while the user types in the composer.
12. **Front** (SC-002): 100 runs on X11 and macOS with a window behind the
    terminal. On Wayland: the window comes forward or is marked, never nothing.
