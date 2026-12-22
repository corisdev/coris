# Quickstart: Checkpoints, restore and fork (064)

## Automated checks

```sh
cargo test -p coris_git checkpoint        # save/restore/remove on temporary repositories
cargo test -p coris_agent conversation     # rewind cursors, cut into an attempt, uncut
cargo test -p coris_agent driver           # checkpoint before prompt, Cut, Uncut, capability
cargo test -p coris_agent transcript       # the summary
cargo test -p coris_ui checkpoint          # window tests below
```

Core tests (`coris_git::checkpoint`, temporary repositories):

| Check | Expect |
|---|---|
| save with a changed tracked file, a new untracked file and an ignored file | the commit's tree holds the first two, not the ignored one |
| SC-001 | HEAD, the branch, `.git/index` bytes and `refs/stash` are identical before and after `save`, `restore`, `remove` |
| FR-002 | a repository with failing `pre-commit`, `post-commit`, `reference-transaction` hooks and a `core.fsmonitor` command that writes a marker: no marker, no failure |
| US1.7 | two saves with no change return the same id |
| SC-003 | save A; change, add, delete files; save B; restore B→A; restore A→B: the work tree equals B byte for byte (ignored files untouched) |
| restore with `only` | only the listed files change |
| removed worktree | checkpoints of a linked worktree are readable from the main checkout after the worktree is removed |
| SC-002 | 10,000 files, 3 changed: `save` under 300 ms (release build, ignored test `--ignored`) |

Window tests (`coris_ui`, fake agent with rewind and fork):

| Scenario | Expect |
|---|---|
| US1.1–1.3 | three turns in a git folder: three checkpoints, "Checkpoint · <time>" under each message |
| US1.5 | a folder without git: plain time, no Restore or Fork button |
| US1.6 | a checkpoint that fails (a repository whose objects directory is read-only): message sent, notice shown |
| US2 | Edit on the first message, change, Send: the fake received `session/rewind` then the new text; files as at the first checkpoint; "Earlier attempt · N messages" |
| US2.4 | the tick cleared: files unchanged |
| US2.5 | Esc restores the bubble, nothing sent |
| US2.6 / SC-005 | an agent without rewind: no Edit, Restore offers Code only |
| US3 | Restore both: files equal the first checkpoint; divider with Undo; Undo brings both back |
| US3.6 | a file changed by hand is listed unticked and not restored |
| US4 | Fork from here: a new worktree on a new branch with the checkpoint's files; the new session under the original; the fake received `session/fork` with the cursor and the worktree as cwd |
| US4.5 | another agent: its first prompt carries the summary resource |

## Manual walk-through

1. `cargo run -p coris`, open a git folder, start a Claude Code session on a new worktree.
2. Ask for a change, then another: each message shows "Checkpoint · <time>".
3. `git status`, `git stash list`, `git log -1`: unchanged by Coris; `git for-each-ref refs/coris`
   lists one ref for the session.
4. Hover the first message: Edit, Restore checkpoint, Fork from here, Copy. Restore both: the
   files go back; Undo brings them back.
5. Edit the first message, Send: the agent continues from the new text.
6. Fork from here with Codex: a new worktree and session under the original; its first message
   carries the summary.
