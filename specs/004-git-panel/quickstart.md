# Quickstart: verify the git panel

## Prerequisites

- The pinned toolchain (`rust-toolchain.toml`).
- `git` on `PATH`: Coris uses it for every write, and the `coris_git` integration tests require it.
- The design checkout at `../shoal-design` for visual comparison.

## 1. Quality gates (SC-001)

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Expected: all pass. `cargo test -p coris_git` runs the rule unit tests and the integration tests on
temporary repositories (see `contracts/repository.md`, "Behavior every implementation keeps").
`cargo test -p coris_ui` runs the panel's window tests (SC-003).

## 2. Part A against the design (SC-002)

```sh
cargo run
```

1. Select the Changes tab. Compare with `../shoal-design/coris/screens/Main.dc.html` (Changes tab) at
   1440×900: header rows 26, group and file rows 22, commit field 28, button 26, ref panel 312
   with a 32 header (`contracts/ui-git-panel.md`).
2. Press `+` on a file under Changes: it moves to Staged Changes, both counts change, the button
   reads "Commit N staged".
3. Unstage everything: the button reads "Commit" and is disabled; Ctrl+Enter in the field does
   nothing.
4. Toggle list and tree; collapse and expand a block.
5. Select a file, press Discard changes: the destructive dialog of `Dialogs.dc.html` opens with Cancel
   focused; Enter or Cancel leaves the file; "Discard 1 file" removes it.
6. Switch the four ref tabs; collapse a repository in the ref list; a repository with no stashes
   reads "No stashes".

## 3. Part B core by hand (optional)

The real repository is not wired into the window until `001-app-shell` provides workspace folders
and the trust check of `015-settings-permissions` exists (`plan.md`, step 3; tasks T051, T054). The integration tests cover it; to try it by hand, run the ignored example
test that prints a status:

```sh
cargo test -p coris_git --test repository -- --ignored print_status_of_current_dir --nocapture
```

Expected: the current repository's branch and changes, grouped as the panel groups them.

## Known differences from the command line

None. Sync rebases when `branch.<name>.rebase` or `pull.rebase` asks for it and merges
otherwise, as `git pull` does in a terminal (FR-017). Stage, unstage, discard, commit and sync run the `git` CLI, so hooks, filters,
signing and credentials behave as in a terminal or VS Code (research R2). Until real repositories are wired into the
window (`plan.md`, step 3), the hook tests in `crates/coris_git/tests/repository.rs` cover this.
Afterwards, to check by hand: add a `.git/hooks/pre-commit` that prints a line and exits 1 in a
test repository; Commit in Coris fails with that line shown and the staged files stay staged.

- Sync runs `git pull --no-rebase --no-edit` then `git push` with the user's own git configuration; a pull that stops on
  conflicts does not push (FR-017).
