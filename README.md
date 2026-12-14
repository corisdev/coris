# Coris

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

**macOS.** Download `coris-<version>-macos-<arch>.zip` (`aarch64` for Apple
silicon, `x86_64` for Intel), unzip it and move `Coris.app` to `/Applications`.
The app is signed ad hoc but not notarized, so macOS blocks the first launch.
Either:

- open it once, then choose **System Settings → Privacy & Security → Open
  Anyway** and confirm; or
- remove the quarantine flag: `xattr -dr com.apple.quarantine /Applications/Coris.app`.

**Linux.** Download `coris-<version>-linux-x86_64.tar.gz`, unpack it and run
`./coris`.

**From source.** A build on your own machine is not quarantined; see
[Build](#build).

## Build

Requires [rustup](https://rustup.rs); the Rust version is pinned in
`rust-toolchain.toml` and installed automatically.

On Linux (Debian/Ubuntu), install the system libraries first:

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
