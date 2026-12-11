# Coris

Coris is an agent development environment (ADE): a Rust-native desktop app for
running and supervising AI coding agents (Claude Code, Codex and others), with
a file explorer, code editor, source control and commit graph alongside.

Built on [GPUI](https://github.com/zed-industries/gpui) through
[GPUI Kit](https://github.com/longbridge/gpui-kit).

**Status:** scaffold. The app opens an empty window; features arrive by
milestone, see [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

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

## License

Apache-2.0
