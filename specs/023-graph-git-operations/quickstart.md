# Quickstart: Git operations of the Git Graph

This guide checks [spec.md](./spec.md) by hand and through the test gates. The calls and dialogs it exercises are in [core-api.md](./contracts/core-api.md) and [ui.md](./contracts/ui.md).

## 1. Gates

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p coris_git --test operations      # tag, merge, reset, fetch on temporary repositories
```

## 2. A scratch repository with a remote

```sh
dir=$(mktemp -d) && cd "$dir"
git init -q --bare origin.git
git clone -q origin.git g && cd g
echo a > a.txt && git add . && git commit -qm base && git push -q origin HEAD:main
git switch -qc topic && echo t > t.txt && git add . && git commit -qm "topic work"
git switch -qc clash main && echo x > a.txt && git commit -qam "clash on a"
git switch -q main && echo y > a.txt && git commit -qam "main changes a"
```

Open the repository with `cargo run -p coris -- "$dir/g"`, then open the Git Graph with Ctrl+Shift+G.

## 3. Tag, merge, reset (US1)

1. Right-click "topic work" and pick Add Tag…. Type `bad name`: the error shows under the field and Add Tag stays disabled. Type `v0.1`, then add the message "first", then press Enter. A `v0.1` chip shows on the row, and `git cat-file -t v0.1` prints `tag`.
2. Right-click "topic work" and pick Merge into current branch…, then Merge. A merge commit "Merge commit '…'" is at the top with two parent lanes.
3. Right-click "clash on a" and pick Merge into current branch…, then Merge. The error dialog reads "The merge stopped on conflicts and was undone". Check with `git status`: it is clean, and there is no `.git/MERGE_HEAD`.
4. Run `echo z >> a.txt`, then right-click "base" and pick Reset current branch to this Commit…. The dialog shows Soft, Mixed (selected) and Hard, with Hard in red. Pick Hard and press Reset: a second dialog asks "Discard local changes to 1 file?". Press Cancel: nothing changed. Repeat with Mixed: `main` moves to "base", and `a.txt` still holds the local edit.

## 4. Fetch and Find (US2)

1. In a second clone, `git clone -q "$dir/origin.git" "$dir/h"`, commit and push a change to `main`.
2. Press Fetch in the graph's toolbar. A loader icon shows while it runs, and the window stays usable. Then `origin/main` moves to the new commit.
3. Set the origin's URL to a path that does not exist and press Fetch: the error dialog "Fetch failed" opens, with git's output under Details.
4. Press Cmd/Ctrl+F and type `topic`: the matching rows are marked and the count reads "1 of N". Enter moves through the matches, and Escape closes the field and clears the marks.

## 5. Trust

Remove the folder from the trusted folders in Settings → Permissions, reopen it, and run any of the four operations. The trust dialog opens first, and Cancel runs nothing.
