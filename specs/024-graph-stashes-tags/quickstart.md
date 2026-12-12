# Quickstart: Stashes and tags in the Git Graph

This guide checks [spec.md](./spec.md) by hand and through the test gates. The calls and views it exercises are in [core-api.md](./contracts/core-api.md) and [ui.md](./contracts/ui.md).

## 1. Gates

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p coris_git --test stash --test graph   # lists, stash rows, apply/pop/drop/branch
```

## 2. A scratch repository

```sh
dir=$(mktemp -d) && cd "$dir" && git init -q g && cd g
echo a > a.txt && git add . && git commit -qm base && git tag v0.1
for i in $(seq 1 400); do git commit -q --allow-empty -m "filler $i"; done
git tag -a v1.0 -m "Release one"
git switch -qc side HEAD~3 && git commit -q --allow-empty -m "side work" && git switch -q main
git commit -q --allow-empty -m "head of main"
echo b >> a.txt && git stash push -qm "spike on a"            # stash@{1} after the next one
echo u > new.txt && git stash push -qu -m "with untracked"     # stash@{0}
```

Open it with `cargo run -p coris -- "$dir/g"`, then press Ctrl+Shift+G.

## 3. Find a stash or a tag (US1)

1. The toolbar shows "Stashes 2" and "Tags 2".
2. Open Tags. The field has focus and the heading reads `TAGS · 2`. Type `rel`: one row is left, `v1.0` "Release one", and the heading reads `TAGS · 1 of 2`. Type `zzz`: "No matches". Escape closes the list. Open it again: the field is empty.
3. In Tags, click `v0.1`. It is beyond the first 200 rows, so the graph loads to it, then selects and scrolls to "base" with its details open.
4. Set Branches to `side`, then click `v1.0` in Tags. The filter goes back to Show All and `v1.0`'s commit is selected.
5. Do the same filter checks in Repo, Branches and Stashes: each has its own placeholder, "N of M" heading and hint.

## 4. Act on a stash (US2)

1. Two hollow grey rows sit at the top, `stash@{0}` and `stash@{1}`, right above HEAD's row (at the top, since the stashes are the newest), each on its own lane ending at HEAD's row. Select `stash@{0}`: the note reads "Stash · untracked files included". For `stash@{1}` it reads "not included".
2. Right-click any commit row: the menu starts with Add Tag…, with no commit id above it. Press Escape.
3. Right-click `stash@{1}`. The menu has no id line either, and shows Apply, Pop and Drop Stash…, then Create Branch from Stash…, then Copy Stash Name and Copy Stash Hash.
4. Copy Stash Name, and paste: `stash@{1}`.
5. Apply Stash… on `stash@{1}`: `a.txt` is changed in the Changes tab and the row stays. Then run `git checkout -- a.txt`.
6. Run `echo c >> a.txt && git commit -qam "change a"`, then Pop Stash… on `stash@{1}`. The warning "Stash applied with conflicts…" shows, the row is still there, and `a.txt` shows under Merge Changes. Check `git stash list`: it still has 2 entries. Then run `git reset -q && git checkout -- a.txt`.
7. Drop Stash… on `stash@{0}`: a dialog asks "Drop stash@{0}?". Cancel keeps it. Drop removes the row after the reload, and `git stash list` has 1 entry.
8. Create Branch from Stash… on the last stash, and name it `from-stash`. HEAD is now `from-stash` at the stash's base, the stash row is gone, and the change is in the working tree.
9. Make a new stash in a terminal, then use a menu opened before it: the failure dialog says the stash list changed, and nothing happened.

## 5. Changes tab and trust

1. The Source Control view has no Repositories section, and Changes fills the height. Switching branches still works from the branch picker.
2. Remove the folder from the trusted folders in Settings → Permissions, reopen it, and Apply a stash. The trust dialog opens first, and Cancel runs nothing.
