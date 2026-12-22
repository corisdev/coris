# Research: The coris command

Checked on 2026-12-21 against this repository at `409f65b`, `gpui-pre` 0.3.16
(the version in `Cargo.lock`) and Zed's `crates/cli`, `crates/install_cli` and
`open_listener.rs` on its `main`. "Tested" means run on Linux for this plan;
nothing here was run on macOS, so what depends on it is listed in R14.

## R1. One program, two roles

- **Finding**: the link of `056` and the desktop entry (`Exec=… %F`) start the
  app's own program, which today becomes the window in the terminal that ran it.
  Zed ships a second program, `cli`, beside the app.
- **Decision**: keep one program. `coris` is the *command* unless it is told to
  be the *app*:

  | Started with | Role |
  |---|---|
  | `--update-helper`, `--after-update` | as today (`045`) |
  | `--app` or `--app-for-command` (hidden) | the app |
  | macOS: no argument, inside a bundle, and `argv[0]` is an absolute path (Finder, Dock, `open`) | the app |
  | anything else | the command |

  A command that finds no running Coris starts the app (R2) and then talks to it
  as to any other. A source build does not start another process: it becomes the
  app itself, so `cargo run` keeps its output and Ctrl C.
- **Rationale**: `056`'s link, script, release check and self-update stay valid
  as they are. The desktop entry works unchanged, also with Coris running.
- **Alternatives**: a second program (another file to sign, package, link and
  update, and links from `056` would start the wrong one); testing whether
  standard output is a terminal (false in an agent's shell and in scripts).

## R2. Starting the app free of the terminal

- **Finding** (tested): when a terminal closes, a child in the shell's process
  group dies and one in a group of its own survives.
  `std::os::unix::process::CommandExt::process_group(0)` does that without
  `unsafe` and without a dependency.
- **Decision**: a request with targets starts the app with `--app-for-command`;
  one without starts it with `--app`, an ordinary start, which reopens the last
  windows as Settings say (US1.7). A bare `coris` is also what the Linux launcher
  runs. The flag takes the place of `--app-for-command` below in that case.
  Linux: spawn the running executable with `--app-for-command`, a process group
  of its own, null input and output, and without `CORIS_EXE`, `CORIS_WINDOW` and
  `CORIS_AGENT` (R10). macOS:
  `/usr/bin/open -n -a <bundle> --args --app-for-command`, so macOS starts it as
  it does from Finder, with Coris, not the terminal, as the program its
  permissions belong to. `-n` because the running-or-not question is answered by
  the lock (R3), not by macOS.
- **Rationale**: standard library and a system tool only.
- **Alternatives**: `setsid` in the child (needs `nix`'s `process` feature; the
  group is enough); spawning the bundle's program directly on macOS (permission
  dialogs would name the terminal).

## R3. At most one Coris per data folder

- **Finding**: nothing prevents two today; both open the same SQLite file.
  `std::fs::File::try_lock` is stable in the pinned toolchain (tested: a second
  open file is refused, and the lock goes with its owner), so a crash leaves
  nothing to clean.
- **Decision**: `<user data folder>/run/` with mode 0700 holds `lock` and
  `coris.sock`. The app takes the lock before anything else, after
  `wait_for_swap`; it removes a leftover socket and binds its own. An app that
  does not get the lock tries for up to 5 s (the owner may be quitting), then
  asks the owner to come to the front and exits with success. One started for a
  command only exits: the command itself talks to the owner.
- **Two commands at once**: both may start an app; one gets the lock, the other
  exits, and both commands connect to the winner. No step depends on who is first.
- **Alternatives**: a process id file (stale after a crash, ids are reused);
  the socket alone (removing a stale one races).

### Debug builds get a data folder of their own

- **Finding**: with the lock, `cargo run` in a terminal of an installed Coris
  would hand its folder to that Coris and never start the build under test.
- **Decision**: a build with `debug_assertions` uses the data folder
  `coris-dev` (Linux) or `Coris Dev` (macOS). Settings stay shared.
- **Consequence**: a debug build starts with empty recents, trust and sessions,
  once. `cargo run --release` still shares the installed Coris's folder.
- **Alternatives**: an environment variable (must be remembered each time, and
  forgetting it hides the bug being tested).

## R4. The channel

- **Decision**: a Unix stream socket, one JSON object per line, in
  `coris_workspace::command`. Contract: `contracts/channel.md`. One connection
  is one command: it stays open until the answer, and with `--wait` until the
  tabs are closed. A closed connection tells each side the other is gone, which
  is all `--wait` needs (US6.5, US6.6).
- **Who may connect** (FR-008): the folder's mode, 0700, is set when it is
  created, before the socket exists, so there is no moment when another user
  could connect.
- **Non-UTF-8 paths**: `serde` writes `OsString` as bytes, so no path is lost.
- **Threads**: one accepts, one per connection reads. They hand each message to
  a callback; `coris_ui` gives one that sends into a `futures` channel, and a
  foreground task handles requests in order.
- **Finding** (tested): a socket path is limited (104 bytes on macOS, 108 on
  Linux). With a longer data folder Coris starts and works, a command says the
  folder's path is too long, and nothing falls back to a shared folder.
- **Alternatives**: D-Bus (Linux only, a dependency); `coris://` links (out of
  scope, no answer, any web page could send one); Zed's datagram plus an
  `ipc-channel` pair (a dependency and two transports for one conversation).

## R5. Limits and a Coris that is starting or quitting

- The app binds its socket before it opens a window. A command gives a start
  30 s to open the socket, and 10 s to answer once connected.
- The answer comes from the task on the main thread, not from the socket's
  thread, so a hung Coris is seen as one.
- `--app-for-command` opens no window at start: the first request decides
  (`036` FR-008, "one window"). If none comes within 10 s it goes on as a
  normal start. `--app` opens its windows at once, through `Boot::open_all`; the
  empty request that follows only brings the last active one to the front.
- While the quit questions are up, a request is answered with `held`, which
  stops the 10 s. Cancel: it is handled. Quit: the connection ends without an
  answer, and the command starts over, once. The quit flow (`windows::quit_flow`)
  has no "is running" state today; it gains one, cleared on every way out that
  does not quit, not only by Cancel: a window already has a dialog open
  (`quit_flow` returns), "Don't ask again" could not be saved
  (`quit_after_files`), the update helper did not start (`finish_quit`).
  Otherwise a held command would wait for ever. **As built**: the state is a guard
  owned by the open question, so every way out ends it without being listed.

## R6. Which window

- **Decision**: a pure function, `command::route(request, windows)`, in
  `coris_workspace`, returns the steps to take; `coris_ui::commanding` runs
  them. Rules: `data-model.md`, tested as a table.
- **Finding**: "last active" cannot be read from GPUI everywhere:
  `App::window_stack()` returns `None` on Wayland (`wayland/client.rs:1523`) and
  the code then falls back to opening order.
- **Decision**: `Windows` remembers the order in which its windows were
  activated, from the existing `observe_window_activation` of `Shell`, and
  `route` gets the windows in that order.

## R7. Bringing a window to the front

- **macOS**: `window.activate_window()` alone orders it inside Coris only;
  `cx.activate(true)` brings Coris over the terminal. Zed does the same for its
  command (`open_listener.rs:637`).
- **X11**: `activate_window()` sends `_NET_ACTIVE_WINDOW`; enough.
- **Wayland**: a program may take the focus only with a token from the program
  the user is in, and terminals give none. GPUI asks without one, and the desktop
  then marks the window as wanting attention (the comment in
  `wayland/window.rs`, `activate`). GPUI 0.3.16 offers no way to pass a token to
  a running app. **The spec is corrected**: on Wayland the desktop decides, and
  SC-002 is measured on macOS and X11.

## R8. Installing the link

- **Decision**: `coris_workspace::command::link` computes the state from an
  injected view of the files, like `updates::install::classify`, and performs the
  change. Contract: `contracts/command-link.md`.
- **Whose link is it**: from its place and target alone, as FR-014 asks.
  On macOS `/usr/local/bin/coris` is Coris's and `~/.local/bin/coris` the
  script's. On Linux both use `~/.local/bin/coris`; a target inside
  `~/.local/coris.app`, where only the script installs, is the script's.
  **Consequence**: a user of the script who deletes the link and presses Install
  gets the same link back, shown as "Installed by the installer". That is the
  truth about the copy, and the README says how to remove it.
- **Is the target a Coris**: by the shape of its path (`….app/Contents/MacOS/coris`,
  `coris.app/bin/coris`, `target/{debug,release}/coris`), which also works when
  the target is gone. Coris never runs a target to find out.
- **Without a password**: a link under a temporary name, then `rename`, so there
  is never a moment without a link.
- **With one (macOS)**: `/usr/bin/osascript` with `on run argv` and
  `quoted form of item 1 of argv`: the path is an argument, never pasted into the
  script. The script checks again that the place is empty or a link. Exit with
  `-128` is the user's Cancel. Zed pastes the path into the script; a folder with
  a `'` breaks that.
- **Alternatives**: remembering what Coris installed in SQLite (FR-014 forbids a
  remembered state, and it goes stale); `SMJobBless` (a signed helper, for one
  link).

## R9. The broken-link notice, once

- **Decision**: a table `command_link_notice` (schema version 9) with the target
  the user was told about. A link broken with another target shows again.
  This remembers the notice, not the state, so FR-014 holds.

## R10. Coris's own terminals and agents

- **Finding**: terminals run a login shell (`shell.rs`, `-l`). `/etc/profile` on
  Debian sets `PATH` anew and macOS's `path_helper` moves other folders behind
  `/usr/local/bin`, so a folder put first in `PATH` does not stay first. The
  spec's "before any other on `PATH`" cannot be kept by `PATH` alone.
- **Decision**: three variables, set for terminals and agents:
  - `PATH`: the folder of the running program in front, unless it is there
    already. This is what makes `coris` found with nothing installed.
  - `CORIS_EXE`: the running program. A command that is another program replaces
    itself (`exec`) by that one, so whichever `coris` the shell finds, the
    terminal's own Coris answers (US7.1). An older `coris` without this spec does
    not know the variable.
  - `CORIS_WINDOW`: `<process id>-<window>`; one of another process is ignored,
    as when a Coris is started from a Coris terminal. Agents also get
    `CORIS_AGENT=1`, so that their tabs open without the focus (US7.4).
    Terminals get it removed, and a command that starts the app does not pass
    the three variables on (R2): a Coris started from an agent's shell would
    otherwise give `CORIS_AGENT` to the user's own terminals.
- **As built**: for terminals `CORIS_AGENT` is set to nothing instead of removed,
  as the terminal can only add variables. A source build ignores `CORIS_EXE`, so
  that `cargo run` in a Coris terminal starts the build.
- **Rest**: a login file that sets `PATH` anew and no `coris` installed: not
  found. On Debian that is `/etc/profile`, for terminals only (agents
  have no login shell between). **The spec is corrected**: where the shell's own
  files replace `PATH`, the Install command is needed.
- **Security**: the variables carry no secret and give no right: whoever can set
  them already runs as the user.
- **Alternatives**: shell integration scripts for zsh, bash and fish, as VS Code
  has (three shells' start-up order to imitate; worth it when a second feature
  needs them).

## R11. `--wait`

- **Finding**: a tab ends in more places than `Editors::close` and `close_all`.
  Closing a window (`close_window`, `finish_close`, then `remove_window`) calls
  neither, and the tab of `-d` is a `DiffId`, closed by the diff view's own
  `close`.
- **Decision**: a GPUI global maps each waiting connection to its tabs, a file's
  (`DocId`) or a comparison's (`DiffId`), each with its window. `Editors` and the
  diff view emit an event for each closed tab, and the end of a window ends all
  of its tabs. Normal quit answers every waiting connection before `cx.quit()`.
- **As built**: no new event. `Editors` and the diff view already tell the shell
  of every change; it then drops the waited tabs that are no longer there.
- "Close and continue" saves, and closes only if the save worked.
- `--wait` without a file is a usage error: there is no tab to wait for.
- Git's files are known by name inside a git folder: `COMMIT_EDITMSG`,
  `MERGE_MSG`, `TAG_EDITMSG`, `git-rebase-todo`.

## R12. Comparing two files

- **Decision**: `DiffKey::Texts` of `034` already shows two texts in a tab.
  The files are read like the editor reads them (5 MiB, UTF-8); an unreadable one
  is a failure of the command.

## R13. Arguments

- **Decision**: a parser in `coris_workspace::command::args`, about seven options,
  tested as a table. No `clap`.
- `path:line[:column]`: the whole name first; the suffix only if no such file
  exists. The command makes paths absolute from its own folder and checks they
  exist, so that "no such file" needs no running Coris.
- **Rationale**: constitution VI; a dependency would replace a small function.

## R14. Not verified here, to check first

1. `cx.activate(true)` from another program's request on macOS 14 and later.
   If macOS refuses, the command runs `open -a <bundle>` after the answer: the
   program in front may hand over the front.
2. `open -n` twice at the same moment: the second app exits before its Dock icon
   is noticeable.
3. The `osascript` text: Cancel gives `-128`, and a non-administrator gets the
   system's own dialog for another account.
4. On Debian (not a Mac): that `/etc/profile` replaces `PATH` (R10). Ubuntu
   24.04 was tested and keeps it.

## R15. What was run, and what was not

Run on 2026-12-22 on Ubuntu 24.04, X11 (Xvfb with openbox), with an optimised
build outside its source tree:

| Quickstart | Result |
|---|---|
| 5, open | As specified: cold start, open folder, other folder, `nowhere` |
| 6, SC-003 | 100 of 100: one Coris, both folders open |
| 7, install on Linux | Install, not in `PATH`, another copy, copy gone, a plain file in the place |
| 9, options | `-n -r -a -d -w -v -h`, two folders, a file at a line, wrong usage |
| 10, git | `git commit`, `git rebase -i`, Ctrl C (130), Coris killed (1, "Coris closed unexpectedly") |
| 11, own terminal | A file and `-a` act on the terminal's window, with nothing installed |
| 12, SC-002 on X11 | 100 of 100 within 1 s, 0.04 s at most, run from a script with another Coris window in front |

Not run, and open until someone does:

- Everything on macOS: R14 1 to 3 (T018), the Install dialog and password, the
  disk image, SC-002 and SC-004 there.
- Wayland: whether the window comes forward or is only marked.
- Step 8, after the install script and after an update: needs a release tarball
  and containers. The states are covered by tests of `link`.
- Step 11 with a real agent, or with another copy on `PATH`: window tests only.
- R14 4, Debian.
