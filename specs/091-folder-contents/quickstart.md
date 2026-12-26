# Quickstart: checking 091

## Gates

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Core tests

`coris_project`, on folders made in the test:

| Test | Proves |
|---|---|
| Each row of R2's table, one sample folder each; subfolder, linked worktree, main checkout | FR-002, FR-003, SC-002 |
| Unknown key is listed; each key of the harmless lists is not; keys Codex ignores | R3 |
| Skills: text only; front matter; both forms of a command; a command in the middle of a word | R4 |
| `read` starts no process (as `formatter_no_process.rs`) | FR-001 |
| Broken JSON, TOML and front matter; a link out; over each limit | US1.6, Edge Cases |
| No value of `env` or a header is in any entry's text or `Debug` | FR-014 |
| Invisible and direction-changing characters, long lines | FR-014 |
| Marks: same in a worktree; changed by command, script, server, rule; not by order of keys, text of a skill, `CLAUDE.md` | US2.1, US2.5, US2.7, FR-009 |
| `judge` and `changes`: each row of the data model; removal; back to an earlier content; declined then changed | US2, FR-008 |

`coris_workspace`: schema 19 to 20; `trust_with` is all or nothing; trust taken away deletes, also from a folder above.

`coris_agent`: the options of the contract, allowed and restricted; `CODEX_CONFIG` with both words and the user's own
keys; `Policy::decide` for a guarded file in each mode, with an Allow action, a Deny action, and in a restricted folder.

## Window tests (`coris_ui`), with the fake agent

- Each place that asks for trust shows the list; Cancel leaves the folder restricted; the list changed behind the dialog.
- A changed hook: nothing reaches the agent before the answer; each of the three answers; the message is sent once, or
  is back in the box.
- A queued message, one from another session, results of a split and a part: held, "need you", then sent.
- The turn runs on while files change; the question comes with the next message.
- Two sessions, two windows: one answer. A worktree that differs, and one that does not.
- Changed text of a skill: no question, and the session is opened again.
- Commit message draft and early start with something not reviewed.
- `.coris/settings.json` that allows more counts only after the yes.
- The row in Settings, the page, the command; keyboard and names.

## With the real agents (ignored; need Node.js and an account)

`crates/coris_agent/tests/restricted_real.rs` grows by the table at the top of `research.md`. The cases without a
message cost nothing; those with one use a small model. After each update of an adapter, on macOS and on Linux.

## By hand

1. A cloned project with hooks: start a session, compare with the drawing, open a file from the list, trust.
2. Pull a commit that changes a hook, send a message: Start Without Them, then Review and allow.
3. Ask the agent to add a hook for itself: the edit asks, the hook does not run in that turn, the next message asks.
4. A folder with 200 skills: sending feels as before (SC-004 is measured in a test).
