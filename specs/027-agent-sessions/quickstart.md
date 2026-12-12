# Quickstart: Agent sessions over ACP

This guide checks [spec.md](./spec.md) through the test gates and by hand. The calls and screens it exercises are in [core-api.md](./contracts/core-api.md) and [ui.md](./contracts/ui.md).

## 1. Gates

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p coris_agent                          # registry, conversation reducer, permissions, review store, naming, saved sessions (in-process fake agent)
cargo test -p coris_agent --features test-support --test process   # real subprocess: spawn errors, stderr, crash and reconnect, two agents isolated, stop sequence, idle stop
cargo test -p coris_git worktree                   # add/remove worktree, failure cleanup, diff_texts
cargo test -p coris_ui agent                       # window tests driven by the fake agent (SC-008)
```

Expected: all pass with no network access and no agent installed.

## 2. Fake agent by hand

```sh
cargo build -p coris_agent --features test-support --bin coris-fake-agent
```

Add to `~/.config/coris/settings.toml`:

```toml
[agents.fake]
name = "Fake"
acp = { program = "/abs/path/to/target/debug/coris-fake-agent", args = ["--script", "demo"] }
```

The built-in `demo` script answers any prompt with streamed text, a thought, a plan, a read, an edit asking permission with a diff, and a command asking permission. Start Coris on a scratch git repository, open New session, pick Fake:

| Step | Expect |
|---|---|
| Start with "In the folder itself", task "hello" | Sidebar row Starting → Running; text streams; Thinking row collapsed; plan card updates in place (US1) |
| Tool calls | one card, spinner → ✓, `+n −m`, Open opens the file (US2) |
| Edit permission | diff in the card, number hints; Reject → agent receives a refusal, file unchanged; Accept → file written, open clean tab reloads (US3) |
| Review | turn summary "2 files changed"; Review tab: Reject one hunk → only that hunk reverted on disk; Keep the other file; the script's edit written behind Coris's back also listed (US3a) |
| Command permission | Allow once / Always allow… / Deny; outcome replaces the buttons (US3.4) |
| Switch to another session during a pending request | Dialog "agent permission from another session" (US3.6) |
| Stop during the `wait` step | "Stopped by you", composer accepts the next message (US5) |
| Two Fake sessions, then `ps` | one `coris-fake-agent` process for both (SC-010) |
| Add a second fake agent id, start a session; kill the first agent's process | first agent's sessions show "Disconnected", the other agent keeps streaming; next message reconnects and continues (SC-007) |
| Leave idle (fake started with `--idle-secs 5` test hook) | process exits; the row's hollow dot; next message reconnects silently (US5.10) |

## 3. Worktrees

In a git folder, New session → New git worktree, branch suggested as `agent/<task words>`, base = default branch. Start two Fake sessions with tasks that write different files.

- `git worktree list` shows both under `~/.coris/worktrees/<folder>-agent-…`.
- Each file exists only in its worktree; `git status` in the folder itself is clean (SC-002 shape).
- An existing branch name → the dialog stays open with the reason; nothing created (US4.3).
- End a session, row menu → Remove worktree: refused with uncommitted changes; after a commit in the worktree, removed and the branch still exists (US4.8, FR-014).

## 4. Restore

Quit with one live session: confirmation names it. Start Coris again: both sessions listed as Done with full chats; nothing running (`ps`). Send a message to the Fake session (the fake supports `session/load`): it continues and history is not duplicated (US5.7–8, SC-009). With the fake's `--no-load` flag: "This agent cannot continue a past conversation" and "Start new conversation".

## 5. Real agents (SC-002, manual)

Prerequisites: Node with `npm`; `claude` logged in; `codex` installed and logged in.

1. Launch Coris from the Dock (not a terminal) to check the login environment (R13). Press Install on Claude Code and Codex: the pinned adapters land in `<data>/agents/<id>` and the cards turn "Found on this computer". A second start of each agent takes well under a second.
2. In one git repository start Claude Code on `agent/a` ("create docs/a.md with one line") and Codex on `agent/b` ("create docs/b.md with one line"), both New git worktree, both Chat.
3. Both stream at once; approve each edit; each file exists only in its worktree; the folder's working copy is unchanged.
4. Record for each adapter whether its edits arrived as `fs/write_text_file` or were written by the agent and captured by snapshot (R5); both must show in Review. Note differences in the Deviations table.
4a. Check the token rule (FR-018) in the ACP log: the only `session/prompt` requests are the ones the user sent; reconnect and restore send none.
5. Measure: first reply text visible within 1 s of arrival (SC-003), decision to agent within 1 s (SC-004), Stop within 5 s (SC-005), dialog to running session under 30 s (SC-006).
6. Log Codex out and start a session: the login notice and "Open in terminal" appear; Coris asks for nothing (FR-015).

## 6. Design check

`cargo build -p coris_agent --features test-support --bin coris-fake-agent`, then `cargo run -p coris_ui --features visual-test --example shot -- <git folder> out.png chat` (or `chat=review`, `new-session`) with the fake agent's demo script, compared with `Main.dc.html` at 1440×900; the New session dialog against `NewSession.dc.html`.
