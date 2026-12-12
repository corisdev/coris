# Quickstart: Interactive rebase

This guide checks [spec.md](./spec.md) by hand and through the test gates. The calls and the screen it exercises are in [core-api.md](./contracts/core-api.md) and [ui.md](./contracts/ui.md).

## 1. Gates

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p coris_git rebase                 # RebaseTodo, todo script, progress parsing
cargo test -p coris_git --test rebase          # plan, start, stops, continue, abort, HeadMoved
cargo test -p coris_ui rebase                  # window tests of the screen
```

## 2. A scratch repository

```sh
dir=$(mktemp -d) && cd "$dir"
git init -q --bare origin.git && git clone -q origin.git g 2>/dev/null && cd g
echo base > a.txt && git add . && git commit -qm "Merge base" && git push -q origin HEAD:main
git switch -qc agent/refund
echo model > model.rs   && git add . && git commit -qm "Add RefundRequest model"
echo tests > tests.rs   && git add . && git commit -qm "Cover partial refunds with tests"
git push -qu origin agent/refund
echo handler > h.rs     && git add . && git commit -qm "Add refund handler and payments module"
git config core.editor false && git config sequence.editor false   # any editor git opened would fail (FR-004)
```

Open it with `cargo run -p coris -- "$dir/g"`, press Ctrl+Shift+G, trust the folder when asked.

## 3. Reorder, squash and drop (US1)

1. Right-click "Merge base" → **Rebase current branch on this Commit…**. Expect the Interactive Rebase tab: three rows oldest first, all `pick`, "Merge base" last with "base, not changed", and the notice "agent/refund is pushed (↑1 not yet). After this rebase it needs a force push with lease." (FR-002). Status bar: "Rebase in preparation · nothing changed yet".
2. Click the first row's action until it reads `drop`: it skips `squash` and `fixup`. Press `p` to restore it.
3. Select row 3, press `alt-↑` twice: it is now first. Press `s`: the problem line shows and Start is disabled. Press `p`.
4. Drag row 3's grip above row 2. Set row 2 to `squash`: a Message field appears filled with both messages; edit it. Set row 3 to `drop`. Header: "1 commit after the rebase".
5. Press Ctrl+Enter. Expect the tab to close, the graph to show one commit on `agent/refund` above "Merge base" with the edited message, and no editor to have opened (`git log -1 --format=%B`).

## 4. Stop, continue and abort (US1.4, FR-001)

```sh
git reset -q --hard origin/agent/refund && git commit -q --allow-empty -m "extra"
before=$(git rev-parse HEAD; git for-each-ref; git status --porcelain)
```

1. Rebase on "Merge base", set "Add RefundRequest model" to `edit`, Start. Expect "Stopped at … · 1/3 · Stopped to amend." with Continue and Abort.
2. Abort. Expect the tab to close and `[ "$before" = "$(git rev-parse HEAD; git for-each-ref; git status --porcelain)" ]`.
3. Make a conflict: on `main`, commit a change to `model.rs`; rebase `agent/refund` onto it. Expect "Conflicts in 1 file", Continue disabled. Resolve in the Changes tab, stage, Continue: the rebase finishes.
4. With a `commit-msg` hook that exits 1, reword a row and Start (trust the folder first). Expect the `Message` stop; Abort restores the branch.

## 5. Guards

- Edit `a.txt` without committing: Start is disabled with "Commit or stash your changes first."
- Open the screen, commit from a terminal, then Start: "The branch moved; the list was read again." and the new commit is listed.
- Right-click HEAD's row: the entry is disabled.
- Quit Coris while stopped at an `edit`, reopen: the status bar reads "Rebase stopped at …"; clicking it opens the tab in its stopped state.

## 6. Compare with the design

Run the `shot` example at 1440×900 on the scratch repository with the tab open and compare with `screens/InteractiveRebase.dc.html`; differences belong in the spec's Deviations table.
