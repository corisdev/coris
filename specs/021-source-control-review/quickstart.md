# Quickstart: Diff view, hunk staging and branches

Validation guide for [spec.md](./spec.md). Contracts: [core-api.md](./contracts/core-api.md), [ui.md](./contracts/ui.md).

## 1. Gates

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

`cargo test -p coris_git --test diff --test branch` runs the core scenarios of core-api.md against temporary repositories.

## 2. A scratch repository

```sh
dir=$(mktemp -d) && cd "$dir"
git init -q -b main review && cd review
printf 'a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\nl\nm\n' > list.txt
git add . && git commit -qm init
git branch topic
git init -q --bare ../remote.git && git remote add origin ../remote.git
git push -q origin main topic && git fetch -q
git switch -q -c feature && git push -q -u origin feature && git switch -q main && git branch -D feature
sed -i.bak '1s/a/A/; 13s/m/M/' list.txt && rm list.txt.bak   # two hunks
echo new > new.txt
```

Open it: `cargo run -p coris -- "$dir/review"`, window 1440×900, Changes tab. Trust the folder when asked.

## 3. Diff (US1)

1. Click `list.txt` in Changes: a tab "list.txt (Working Tree)" opens with two hunks, header "Index compared with working tree".
2. Split: two columns, headers "Index" and "Working tree +2 -2"; back to Unified.
3. Click `new.txt`: one hunk, every line added.
4. Edit `list.txt` outside the app: the open diff updates within 1 s.
5. View Changes on the Changes header: one tab with both files.

## 4. Hunks (US2)

1. Hover the first hunk header, press Stage hunk: `list.txt` is in Staged Changes and Changes; the working tree diff shows only the second hunk.
2. Click `list.txt` in Staged Changes: one hunk; Unstage hunk: it leaves the index.
3. Discard the second hunk, confirm: `git diff` shows only line 1.
4. Change line 13 again outside the app without letting the view reload, then stage the old hunk: the error dialog appears and nothing changes.

## 5. Branches (US3)

1. Press the branch button: picker with Create entries, `main` (checked), `topic`, then `origin/main`, `origin/topic`, `origin/feature`; type `fea`: only `origin/feature` and the create rows.
2. Choose `origin/feature`: local `feature` tracking it is created and checked out (`git branch -vv`).
3. Create new branch… `fix/x`: header shows `fix/x`; the changes are still there.
4. On `topic`, commit a change to line 1; back on `fix/x` with line 1 modified, switch to `topic`: the dialog lists `list.txt`. Try each of Stash & Switch, Migrate Changes (conflict: the file is in Merge Changes and the stash is kept), Force Switch (asks twice).
5. Enter `bad..name` as a new branch: the field says why; nothing is created.

## 6. Design check

At 1440×900 compare the diff header (36), Split headers (28), line height (21) and line numbers (34) with the diff pane of `../shoal-design/coris/screens/SourceControl.dc.html` (SC-004); list differences in the spec's Deviations table.
