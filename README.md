<h1 align="center">Coris</h1>

<p align="center">
  <a href="https://github.com/shoaldev/coris/actions/workflows/release.yml"><img src="https://github.com/shoaldev/coris/actions/workflows/release.yml/badge.svg" alt="Release"></a>
  <img src="https://img.shields.io/badge/rust-1.100.1-orange?logo=rust" alt="Rust 1.100.1">
  <img src="https://img.shields.io/badge/os-macOS%20%7C%20Linux-blue" alt="macOS and Linux">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-green" alt="License: Apache-2.0"></a>
</p>

Coris is an agent development environment (ADE): a Rust-native desktop app for
running and supervising AI coding agents (Claude Code, Codex and others), with
a file explorer, code editor, source control and commit graph alongside.

Built on [GPUI](https://github.com/zed-industries/gpui) through
[GPUI Kit](https://github.com/longbridge/gpui-kit).

<p align="center">
  <img src="assets/brand/coris-social-preview.png" alt="Coris: run agents in parallel, review what they changed, merge it.">
</p>

**Status:** early alpha. Coris works with Claude Code and Codex on macOS and
Linux; expect bugs and changes between versions. Builds are on the
[Releases](https://github.com/shoaldev/coris/releases) page (see
[Install](#install)), changes are listed in [CHANGELOG.md](CHANGELOG.md).

## Features

- **Agents side by side.** Run several sessions at once, each in your folder
  or in its own git worktree, and see which ones need you. Give the same task
  to more than one agent, compare the results and keep one.
- **You decide what runs.** The mode and rules you set for each folder say
  what an agent may do alone; for the rest it asks, and you allow or deny.
- **Plan review.** Read the agent's plan, comment on it and approve it before
  it changes anything.
- **Review what changed.** Keep or reject the agent's changes by hunk, file or
  turn, and comment on lines to send them back. Peek at definitions and
  references inside a diff, and see who calls a changed function.
- **Background tasks.** See what an agent leaves running, read its output and
  stop it.
- **Checkpoints.** In a git repository, go back to the code as it was before a
  message, or fork a session from there. With an agent that supports it, the
  conversation goes back too.
- **Git built in.** Stage by hunk, commit, resolve conflicts, and work from a
  commit graph with interactive rebase, stashes and tags. An agent can draft
  the commit message or pull request.
- **Editor and terminal.** Tabs, splits, previews of images and Markdown, and
  file links in the terminal that open in the editor.
- **Language servers.** Off until you turn them on for a folder: completion,
  problems, quick fixes, rename and format, or ask the agent for a fix.
- **Search and replace.** Across folders, with a preview and undo. Keep the
  results in a tab or send them to the agent.
- **Tests by the code.** Run one test from its line, see the result there and
  hand failures to the agent.
- **Diagrams.** Mermaid drawn in messages, plans and Markdown previews; open one
  in its own tab to zoom, save or copy it.
- **Tasks.** Run what your project already defines (Cargo, npm scripts,
  justfile, Makefile and more) and send a failed run's output to the agent.
- **Timeline.** See a file's commits, agent edits and your own saves in one
  list, compare them and restore an earlier version.
- **MCP servers.** Add them in Settings, sign in from the chat and choose which
  tools an agent gets. Secrets stay in the system keychain.
- **Your look.** 18 colour themes, your fonts and sizes, compact or comfortable
  rows, and the width of the chat.
- **Your own agents and logins.** Add any agent that speaks the
  [Agent Client Protocol](https://agentclientprotocol.com). Each agent signs in
  with its own CLI; Coris stores no API keys for them.

<p align="center">
  <img src="assets/readme/main-window.png" alt="The main window: sessions on the left, a chat with a permission request in the middle, files on the right.">
</p>

<p align="center"><sub>The design of the main window, with sample data. Details differ in the app.</sub></p>

### Planned

Specified next, not in the app yet; details and order may change:

- **Tests after a turn.** If you turn it on for a folder, its tests run after
  each turn of the agent.
- **Pull request follow-up.** See a session's pull request, and bring its failed
  checks and reviews back to the chat.

## Install

**[Download Coris](https://github.com/shoaldev/coris/releases)**

One command installs or updates Coris on Linux x86_64 and macOS:

```sh
curl -fsSL https://shoaldev.github.io/coris/install.sh | sh
```

Until 0.1.0 is out only pre-releases exist, so choose the Preview channel:

```sh
curl -fsSL https://shoaldev.github.io/coris/install.sh | CORIS_CHANNEL=preview sh
```

The script downloads the newest release from GitHub, checks it against the
release's `SHA256SUMS.txt` and changes nothing if it does not match. It
needs `curl` or `wget`, asks for no password and edits no shell file; if
`~/.local/bin` is not on your `PATH` it prints the line to add.
[Read it first](assets/site/install.sh) if you like.

### Linux

Coris runs on Ubuntu 24.04 and later, Debian 13 and later, Fedora 40 and
later, and other x86_64 distributions with glibc 2.39 or newer and the
`libxcb`, `libxkbcommon`, `libxkbcommon-x11` and Vulkan libraries (installed
on any desktop).

The script writes only in your home folder:

- `~/.local/coris.app`, the program, replaced as a whole by each update;
- `~/.local/bin/coris`, a link to it;
- `~/.local/share/applications/dev.shoal.Coris.desktop`, the launcher entry
  with the Coris logo.

To remove Coris:

```sh
rm -rf ~/.local/coris.app ~/.local/bin/coris ~/.local/share/applications/dev.shoal.Coris.desktop
```

> [!NOTE]
> **Coming from an AppImage, `.deb` or `.rpm`.** Releases after
> 0.1.0-alpha.15 no longer ship them, and the apt/dnf repository is gone, so
> those installs stop finding new versions. Remove the old install, then run
> the command above:
>
> ```sh
> # .deb and the apt source
> sudo apt remove coris && sudo rm -f /etc/apt/sources.list.d/coris.sources
> # .rpm and the dnf source
> sudo dnf remove coris && sudo rm -f /etc/yum.repos.d/coris.repo
> ```
>
> An AppImage is just the file: delete it.

### macOS

The script puts `Coris.app` for your Mac (Apple silicon or Intel) in
`/Applications` and links `~/.local/bin/coris` to it. A download by the
script is not quarantined, so macOS opens it without the "Open Anyway"
step. To remove it: `rm -rf /Applications/Coris.app ~/.local/bin/coris`.

Or download `coris-<version>-macos-<arch>.zip` (`aarch64` for Apple silicon,
`x86_64` for Intel), unzip it and move `Coris.app` to `/Applications`.

> [!IMPORTANT]
> **The app is not notarized.** It is signed with Coris's own certificate,
> not an Apple Developer ID, so macOS blocks the first launch of a
> downloaded zip with a message that it cannot check the app for malicious
> software.

To open it the first time, try to open `Coris.app` once, then go to
**System Settings → Privacy & Security**, click **Open Anyway** and confirm.
You only need to do this once; after that it opens normally.

Alternatively, from Terminal:

```sh
xattr -dr com.apple.quarantine /Applications/Coris.app
```

Coris updates itself when `Coris.app` is in a folder it can write to (such as
`/Applications`): no new download, and no "Open Anyway" again. The first
version signed with the Coris certificate may ask once more for the folders
and permissions you had given; later updates keep them. If macOS refuses to
let Coris replace itself, allow Coris in **System Settings → Privacy &
Security → App Management** and restart it.

### From source

A build on your own machine is not quarantined; see [Build](#build). It never
checks for updates on its own.

### Updates

Coris looks for a new release 10 seconds after it opens and every 6 hours,
downloads it in the background and checks its signature before offering it.
**Restart to update** installs it at once; otherwise it is installed when you
quit. Turn this off with **Settings → General → Install updates
automatically**; **Check now** still works. Versions up to 0.1.0-alpha.6
have no updater: install one with it by hand once.

A Linux install by the script and a macOS app in a folder Coris can write to
update themselves; any other copy (a folder Coris cannot write to, a build
from source, a distribution's package) only tells you a new version is out.

### Command line

`coris` opens folders and files in the running Coris, or starts it:

```sh
coris .                  # this folder
coris api web            # two folders in one workspace
coris src/main.rs:42     # a file at a line
coris --help             # the options
```

The install script puts `coris` on your `PATH`. If you downloaded the macOS
app, open the command palette and run **Shell Command: Install 'coris' command
in PATH**; it is also in the Coris menu and in **Settings → General**. In
Coris's own terminals it works without installing, unless your shell's start
files replace `PATH`.

To write commit messages in Coris:

```sh
git config --global core.editor "coris --wait"
```

**Uninstall** in the same places removes the link Coris made. The install
script's link is removed with `rm ~/.local/bin/coris`.

### Worktree setup and Run

A folder can tell Coris how to prepare each new worktree an agent session
gets, and how to run the project, in `.coris/worktree.toml` in its main
checkout:

```toml
[setup]
copy = [".env", "web/.env.local"]          # ignored files, copied from the folder
run = ["pnpm install --frozen-lockfile"]   # run in order in the new worktree

[run]
api = "cargo run -p api -- --port $PORT"   # Run in the session header
web = "pnpm --dir web dev --port $PORT"
```

Copied paths must stay inside the folder. Setup finishes before the agent
gets its first message. Each `[run]` command runs in a **Run** terminal tab
with `PORT` set to a port of its own for that worktree. Commands from this
file run only in a folder you trust, and only after you approve them; Coris
asks again whenever they change. Coris never writes this file.

## Build

Requires Rust 1.100.1, installed through [rustup](https://rustup.rs):

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

The exact version is pinned in `rust-toolchain.toml`; rustup downloads it on
the first `cargo` command, so there is nothing else to install.

On Linux (Debian/Ubuntu), also install the system libraries:

```sh
sudo apt-get install -y libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev \
  libvulkan-dev libasound2-dev libx11-xcb-dev libxcb1-dev libfontconfig-dev \
  libssl-dev cmake clang
```

Then:

```sh
cargo run             # start the app
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

## Development

Work is spec-driven with [Spec Kit](https://github.com/github/spec-kit).
Project rules are in `.specify/memory/constitution.md`; each milestone has a
spec under `specs/`. With Claude Code, the `/speckit-*` skills in
`.claude/skills` drive the specify, plan, tasks and implement steps.

Commit messages follow Conventional Commits; branches, versioning and the
release steps are described in [CONTRIBUTING.md](CONTRIBUTING.md).

## License

Apache-2.0
