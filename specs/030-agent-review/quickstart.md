# Quickstart: validate 030

## Automated checks

The quality gates from `CLAUDE.md` must pass:

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

While iterating:

```sh
cargo test -p coris_agent follow:: review:: comments::
cargo test -p coris_ui follow review_diff comment
```

What the tests must show, mapped to the spec:

| Check | Kind | Spec |
|---|---|---|
| `follow::target` accepts Read, Edit, Create and Delete inside the working directory and refuses everything else. It takes the line from the location, else from the diff, else 1. | unit | US1.3, edge cases |
| `Follow::due` moves at most once per 250 ms and ends on the latest target. `pause` and `resume` behave as described; `end_turn` keeps the on/off flag. | unit | US1.6, US1.8, edge cases |
| The ACP location line reaches `ToolCall::line`. A transcript saved without it still loads. | unit (`acp.rs`, `saved.rs`) | R1 |
| A fake agent reads `a.rs:10` and then edits `b.rs:4`. The editor shows each file at that line, the bar text is right, and the composer keeps focus while text is typed into it. | window | US1 Independent Test, SC-002 |
| A user scroll pauses following, and a click on the bar resumes at the latest place. Typing in the preview tab makes it a normal tab. | window | US1.6, US1.7 |
| Ctrl Enter sends and turns following on; Enter does not change it. Following is saved and restored with the session. | window, unit | US1.2, US1.10 |
| The Review diff of a fake session with three hunks in two files: Reject removes the hunk on disk; Undo brings it back byte for byte; the keep key keeps the next change; the chat bar then reads one change in one file. | window | US3 Independent Test, SC-004 |
| `undo` over created, modified and deleted files restores every byte. It returns `NoLongerApplies` when the user edited the lines. | unit | US3.5, US3.6, SC-004 |
| A pending change stays pending when the next turn starts. Clear Conversation still keeps every change. | unit, window | clarification 3 |
| Alt ↓ and Alt ↑ move between undecided changes only. | window | US3.8, US3.9 |
| The bytes of `.git/index` are the same before and after Keep all and Reject all, on a temporary repository. | integration | SC-006 |
| A second write of a file in the same turn keeps the decisions of unchanged hunks. | unit | R18, edge case |
| The fake agent's recorded calls are the same for a turn with following on and off. | window | FR-005 |
| `Comments::message` follows `contracts/comment-message.md`. Five comments over two files make one message. | unit | SC-005 |
| Add, range drag, Edit, Delete, Discard (with its dialog) and Send in the Review diff; drafts and sent comments survive a restore. | window | US2 |
| `owner_of` finds the one session of a worktree and none for a shared folder. | unit | R13, edge case |

## Manual walk-through

Run the app on a scratch repository:

```sh
cargo run -p coris
```

1. Start a Claude Code session on a git folder. Send "Read src/main.rs, then add a comment above
   main" with **Ctrl Enter**. A group opens to the right of the chat, the file shows at the
   reported line with the line in the agent color, and the bar reads "Following Claude Code ·
   Reading · main.rs:1". The composer keeps the caret.
2. Scroll the followed editor during the turn. The bar reads "Paused, click to resume". Click
   it: the editor jumps to the agent's latest place.
3. When the turn ends, the chat bar reads "1 file changed +1 −0 · Show changes · Review diff".
   Press **Review diff**.
4. Press **⌥⌘N** (Linux: Ctrl Alt N). The comment is gone from disk and the block reads
   "Rejected · Undo". Press Undo: the comment is back and the block is undecided again.
   With a session of ten changes, time deciding all of them by keyboard alone: under one minute
   (SC-003).
5. Hover line 1 of the change, press the gutter icon, type a comment and press **Comment**.
   Press **Send to Claude Code**. One message with the path, the line, the quoted code and the
   text appears in the chat. The card stays, greyed.
6. Send another message. The first turn's undecided changes are still in the Review diff.
7. Run `git status` and `git diff --cached`: nothing was staged by any decision.
8. Quit and restart. The session's follow state, comments and decisions are as they were.

Visual check against `screens/AgentFlow.dc.html` cards 2 to 4. Visual mode has no Review diff
preset, so this check is done by hand:

```sh
cargo run -p coris_ui --features visual-test --example shot -- <folder> /tmp/030.png
```
