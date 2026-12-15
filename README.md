<h1 align="center">Coris</h1>

<p align="center">
  <a href="https://github.com/corisdev/coris/actions/workflows/release.yml"><img src="https://github.com/corisdev/coris/actions/workflows/release.yml/badge.svg" alt="Release"></a>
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

**Status:** early alpha. The app opens the main window shell with placeholder
data; features arrive by milestone, see
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md). Builds for macOS and Linux are on
the [Releases](https://github.com/corisdev/coris/releases) page (see
[Install](#install)). Changes are listed in [CHANGELOG.md](CHANGELOG.md).

## Install

**[Download Coris](https://github.com/corisdev/coris/releases)**

### macOS

Download `coris-<version>-macos-<arch>.zip` (`aarch64` for Apple silicon,
`x86_64` for Intel), unzip it and move `Coris.app` to `/Applications`.

> [!IMPORTANT]
> **The app is not notarized.** It is signed ad hoc, without an Apple
> Developer ID, so macOS blocks the first launch with a message that it cannot
> check the app for malicious software.

To open it the first time, try to open `Coris.app` once, then go to
**System Settings → Privacy & Security**, click **Open Anyway** and confirm.
You only need to do this once; after that it opens normally.

Alternatively, from Terminal:

```sh
xattr -dr com.apple.quarantine /Applications/Coris.app
```

An update is a new download, so macOS asks again after each one.

### Linux

Download `coris-<version>-linux-x86_64.tar.gz`, unpack it and run `./coris`.

To list Coris in the launcher with its name and logo, copy three files from
the unpacked folder (`~/.local/bin` must be on your `PATH`):

```sh
install -Dm755 coris ~/.local/bin/coris
install -Dm644 dev.coris.Coris.desktop ~/.local/share/applications/dev.coris.Coris.desktop
install -Dm644 dev.coris.Coris.svg ~/.local/share/icons/hicolor/scalable/apps/dev.coris.Coris.svg
```

### From source

A build on your own machine is not quarantined; see [Build](#build).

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
