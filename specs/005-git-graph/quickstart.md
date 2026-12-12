# Quickstart: Git Graph and commit actions

Validation guide for [spec.md](./spec.md). Contracts: [core-api.md](./contracts/core-api.md), [ui.md](./contracts/ui.md).

## 1. Gates

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p coris_git --test graph -- --ignored   # 100,000 commits, first page under 1 s
```

## 2. A scratch repository

```sh
dir=$(mktemp -d) && cd "$dir" && git init -q -b main g && cd g
for i in 1 2 3; do echo $i > f.txt; git add .; git commit -qm "c$i"; done
git switch -qc topic; echo t > t.txt; git add .; git commit -qm "topic work"
git switch -q main; echo m > m.txt; git add .; git commit -qm "main work"
git merge -q --no-edit topic; git tag v1.0.0
```

Open it: `cargo run -p coris -- "$dir/g"`, window 1440×900, trust the folder when asked.

## 3. Read the graph (US1)

1. Press Ctrl+Shift+G: the Git Graph tab opens with the 26-high header and rows with lanes, a fork and a merge, the `main` and `HEAD` chips, the `v1.0.0` tag, "You" as author.
2. Open `branch filter`, pick `topic`: only its history shows; "All branches" restores it.
3. Status bar: branch, "N staged · M changed", "X commits shown of Y".

## 4. Act (US2)

1. Select "topic work": the action bar shows its message, short id, author, age; the diff pane shows `t.txt` added.
2. Branch: type `fix/x`, Enter: the branch exists at that commit and is checked out.
3. Checkout on "c2": HEAD is detached there. Cherry-pick "topic work" onto it: a new commit appears at the top. Revert it: an inverse commit appears.
4. Cherry-pick a commit that conflicts: the error dialog shows git's output and `git status` is clean.

## 5. Large history (US5)

`git fast-import` a 100,000-commit repository (see the ignored test) and open it: the first rows appear in under a second and scrolling keeps up.

## 6. Design check

At 1440×900 compare header 26, rows 30, graph cell 64, action bar 44, diff header 36 with `SourceControl.dc.html` (SC-002); list differences in the spec's Deviations table.
