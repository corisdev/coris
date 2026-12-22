# Implementation Plan: The coris command

**Branch**: `feat/058-coris-command` | **Date**: 2026-12-21 | **Spec**: [spec.md](./spec.md)

## Summary

The app's own program becomes the `coris` command: unless it is started as the
app, it reads its arguments, hands an open request to the running Coris over a
Unix socket in the user data folder, and exits. When none runs, it starts the
app free of the terminal and does the same. A lock file held for the life of the
app keeps it to one Coris per data folder, also with commands at the same moment.
Coris decides the window with a pure routing function in `coris_workspace` and
runs its steps through the actions the windows already have. `--wait` is the
same connection left open. Coris makes and removes its link itself, on macOS
through the system's password dialog when needed, and computes the link's state
from the files each time. `056`'s link and script stay as they are.

## Technical Context

**Language/Version**: Rust (pinned in `rust-toolchain.toml`: 1.100.1; `File::try_lock` is stable)

**Primary Dependencies**: existing only: std (`UnixListener`, `File::try_lock`, `CommandExt`), `serde`/`serde_json`, `futures` (in `coris_ui`), `rusqlite`. System tools on macOS: `/usr/bin/open`, `/usr/bin/osascript`

**Storage**: `<data>/run/{lock,coris.sock}`; table `command_link_notice` in `state.sqlite3` (schema version 9)

**Testing**: `cargo test`: tables for arguments, routing and link states; the channel and lock over real sockets and files in temporary folders; GPUI window tests for every step, `--wait` and the General row; `quickstart.md` by hand on macOS, X11 and Wayland

**Target Platform**: macOS arm64/x86_64, Linux x86_64. The socket, lock and link code is `cfg(unix)`; elsewhere the program starts the app as today

**Project Type**: desktop app

**Performance Goals**: window in front within 1 s with Coris running (SC-002); the command loads no UI code before it exits

**Constraints**: no `unsafe`; no credentials (the password stays in the system's dialog); only the user's own programs reach the socket; no file changed but the one link; the main thread never waits for the socket, a dialog program or the login shell

**Scale/Scope**: 5 new modules in `coris_workspace` (~900 lines with tests), 1 in `coris_ui`, `main.rs` rewritten, small changes in about 12 UI files

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle | Status |
|---|---|
| I. Core crates do not depend on GPUI | Pass: arguments, routing, channel, lock and link are in `coris_workspace::command`; `coris_ui::commanding` runs the steps and shows the results. |
| II. Core logic is tested | Pass: every table of `data-model.md` is a table test; channel and lock run over real sockets; window tests for steps, focus and `--wait`. |
| III. Repository code is untrusted | Pass: a request opens paths and nothing else (`contracts/channel.md`); trust, sessions and questions stay with the user. An agent's `coris` is an ordinary command under its permission rules. |
| IV. No credentials | Pass: `osascript` shows the system's dialog; Coris passes a path and gets an exit code. |
| V. Protocols behind our types | Pass: the JSON on the socket is made only in `command::channel`; the UI sees `OpenRequest` and answers. |
| VI. Simplicity | Pass: no new crate, program, dependency or trait; a hand-written parser for seven options; no shell integration scripts. |
| Platforms | Pass: `std::path` and `cfg(unix)`; Windows keeps starting as today. `unsafe` not needed (research R2, R3). |

Post-design re-check: unchanged, all pass. No Complexity Tracking entries.

## Project Structure

### Documentation (this feature)

```text
specs/058-coris-command/
├── spec.md
├── plan.md              # This file
├── research.md          # R1–R14
├── data-model.md        # request, routing table, link states
├── contracts/
│   ├── cli.md           # usage, texts, exit codes
│   ├── channel.md       # the socket
│   ├── command-link.md  # install and uninstall
│   └── ui.md            # palette, menu, Settings, bar, notifications
├── quickstart.md
├── checklists/requirements.md
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/coris/src/main.rs                 # command or app (R1)
crates/coris_workspace/src/
├── command.rs                           # new: OpenRequest, Target, Origin; run the command
├── command/args.rs                      # new: parse, help, path:line:column
├── command/channel.rs                   # new: lock, socket, both ends, starting the app
├── command/route.rs                     # new: WindowInfo, Step, route
├── command/link.rs                      # new: LinkState, install, uninstall
├── menu.rs                              # Install Command Line Tool…
├── paths.rs                             # debug builds' data folder
├── state.rs                             # schema 9, command_link_notice
└── lib.rs
crates/coris_ui/src/
├── commanding.rs                        # new: requests, steps, Waiting
├── command_link.rs                      # new: installing, the notice of a gone copy
├── lib.rs                               # run: start for a command, the request task
├── windows.rs                           # activation order, quit being asked, answers at quit
├── startup.rs                           # several folders in one Boot
├── editor.rs, editing.rs                # line and column, closed event, waiting bar
├── terminals.rs, agent_sessions.rs      # PATH, CORIS_EXE, CORIS_WINDOW, CORIS_AGENT
├── general_view.rs                      # COMMAND LINE section
├── menus.rs, palette.rs, dialog.rs      # actions, commands, two dialogs
docs/ARCHITECTURE.md                     # Windows: the command and its channel; data folder
README.md                                # coris ., installing it on macOS, git's editor
```

**Structure Decision**: a module of `coris_workspace`, beside `updates`, which
already owns the program's start arguments and install kind; the command needs
workspaces, state and paths, all there. No crate of its own: nothing else would
use it (constitution VI).

## Order of work

1. `args`, `route`, `link`: pure, tested first.
2. `channel` and `main.rs`: `coris .` from start to end (US1). The Mac checks of
   research R14 belong here, before the rest is built on them.
3. Files, several folders and options (US5).
4. Install, Settings, broken link (US2–US4).
5. `--wait` (US6), then Coris's own terminals (US7).
6. ARCHITECTURE, README, full quickstart.

US1 alone is useful to every user of the install script and can be released.
