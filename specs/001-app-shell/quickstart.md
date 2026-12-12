# Quickstart: verifying 001-app-shell

## Prerequisites

- The pinned toolchain (`rust-toolchain.toml`); no system SQLite or libgit2 needed (both bundled).
- A scratch folder to play with:

```sh
mkdir -p /tmp/coris-demo/{src/routes,target/debug,docs} && cd /tmp/coris-demo
git init -q && printf 'target/\n' > .gitignore
touch src/main.rs src/routes/orders.rs Cargo.toml target/debug/app
```

## Automated checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Expected: core tests in `coris_project`, `coris_workspace` and `coris_settings` cover listing and
order, ignore rules, symlinks and cycles, unreadable directories, the watcher (1 s), the workspace
file round trip with relative paths, the recent list, layout save and restore, trust, layer
merging, user-only keys, parse errors and single-key writes (SC-006). Window tests in `coris_ui`
cover expanding, collapsing, selecting, hide ignored on and off, the add-folder flow with a
duplicate, and the workspace chip text.

## Manual walk

1. `cargo run -- /tmp/coris-demo`: Files shows root `coris-demo` with `src`, `.gitignore`,
   `Cargo.toml`; no `target` (User Story 1, scenarios 1 and 3). The chip reads
   `coris-demo workspace · 1 folder ▾`.
2. Expand `src`, then `routes`; collapse `src` (scenario 2).
3. In a terminal: `touch /tmp/coris-demo/src/new.rs`, then `mv` it, then `rm` it; Files follows
   each within 1 s (scenario 4, SC-003).
4. Add `[files]\nhide_ignored = false` to `/tmp/coris-demo/.coris/settings.toml`; `target`
   appears in `muted` without restart (User Story 4, scenario 3). Break the file's syntax; a banner
   names the line and the tree keeps its last state (scenario 4).
5. `git -C /tmp/coris-demo add -A && git -C /tmp/coris-demo commit -qm init`, then append a line
   to `src/main.rs`: its row shows `M` in the modified color (User Story 1, scenario 6).
6. Chip menu › Add folder to workspace… pick another folder; two roots. Pick the same folder again;
   a toast refuses it (User Story 2, scenarios 1 and 6).
7. Chip menu › Save workspace as… `/tmp/demo.coris-workspace`; quit; `cargo run --
   /tmp/demo.coris-workspace`: same folders in order, same expanded directories and tab (User
   Story 2 scenario 3, User Story 3).
8. Quit and run `cargo run` with no argument: the last workspace reopens (`startup.open = "last"`).
9. While Coris runs, check that no child process was started by opening:
   `pgrep -P $(pgrep -n coris)` prints nothing (SC-005).

## Performance spot checks

- SC-001: `cargo run --release -- <a checkout with ~100,000 files>`; top level shows in under 2 s.
- SC-002: expand a directory created with `seq 10000 | xargs -I{} touch big/f{}`; rows show in
  under 500 ms and scroll smoothly.
