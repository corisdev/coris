# Quickstart: Git settings page

These checks prove the feature works. Details are in [data-model.md](./data-model.md) and [contracts/ui.md](./contracts/ui.md).

## 1. Gates

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Scoped while iterating:

```sh
cargo test -p coris_settings git          # git.graph keys and defaults
cargo test -p coris_git graph             # filter Vec, HEAD, reflog, first parent
cargo test -p coris_git identity remote   # identity, remotes, writes through git, mask_url
cargo test -p coris_ui git_settings       # window tests of the page and the gear
```

## 2. Visual

```sh
cargo run -p coris_ui --features visual-test --example shot -- <folder> /tmp/git.png git
```

Compare with `../shoal-design/coris/screens/SettingsGit.dc.html` at 1440×900: chip row, two columns, row heights 44, locked groups at User.

## 3. By hand

Prepare a repository with a merge, a tag, a stash, two remotes (one with `pushurl = no_push`) and a reset-away commit:

```sh
git init /tmp/g && cd /tmp/g && git commit --allow-empty -m a && git switch -c topic \
  && git commit --allow-empty -m b && git switch - && git merge --no-ff topic -m merge \
  && git tag v1 && git commit --allow-empty -m gone && git reset --hard HEAD~1 \
  && git remote add origin https://user:secret@example.com/g.git \
  && git remote add upstream https://example.com/up.git && git config remote.upstream.pushurl no_push
```

Open `/tmp/g` in Coris, then:

1. Settings lists General, Agents, Permissions, Git, Appearance, Keymap.
2. Git Graph → gear: Settings opens at Git with the `g` chip selected.
3. First parent only → On (after `git branch -D topic`, since `--first-parent` still walks a branch's own tip): the graph shows `merge`, `a` only; the row has a dot and Reset; `.coris/settings.json` holds `"first_parent_only": true`. Reset removes the key and `topic`'s commit returns.
4. Include reflog-only commits → On: `gone` appears.
5. Initial branches → Current only, reopen the graph: only `main`'s history.
6. User scope: User details and Remotes are dimmed with a lock and "Pick a folder to edit".
7. Folder scope, User email → type `you@work.example`, Enter: `git config --local user.email` prints it; the row has a dot and Remove. Remove: the global value returns with "· global".
8. Remotes: `origin` shows `https://user:•••@example.com/g.git` and "default"; `upstream` shows push `no_push` and "read only". Add, edit (rename, new push URL) and delete a remote; `git remote -v` agrees after each.
9. Issue linking and Pull request creation are dimmed with "Not available yet".
