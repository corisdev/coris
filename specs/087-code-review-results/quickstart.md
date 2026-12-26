# Quickstart: checking 087

## Gates

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

## Core tests (`coris_agent`, `coris_git`)

| Test | Proves |
|---|---|
| Both columns of [wire.md](./contracts/wire.md) end in the same entry | FR-001, FR-002 |
| The first message with an empty input gives no card; a list with no entry gives "No findings" | R2 |
| Another tool with a `findings` input stays a tool call | FR-002 |
| Missing, wrong and unknown fields; 300 entries; long texts; none readable | Edge Cases, FR-007 |
| Two lists in a turn: one card, ids kept, outcomes taken | Edge Cases |
| Prose and JSON that name files give no card | US6, FR-001 |
| Each row of the table of states, and the order of the rules | FR-005 |
| Reject all, undo, Keep; remove and edit the queued message; restore a checkpoint | US2, US3 |
| A file written by a shell command in the turn: File changed, never Could not fix | R3 |
| Each row of the table of places; a block there twice; a copy elsewhere; `\r\n`; first and last line | FR-010, SC-005 |
| Paths: absolute, `..`, a link out, a folder, from a subfolder of the repository | FR-008 |
| The message for one, several, moved, without a line: exactly the chosen ones | SC-003 |
| `walk`: the card's order, without dismissed ones and those in no diff | US4.6 to 4.8 |
| Saved and read again; a session from before | FR-009 |
| Stopped and failed with and without a list; ended normally without one | US1.7 |
| The variable is set for Claude Code only, and the entry's `env` wins | R1 |

## Window tests (`coris_ui`, FR-013)

The fake agent gets a step that hands over a list as in wire.md.

- None, four and thirty findings; "Show 24 more" keeps the position.
- Fix This idle and busy; a draft in the message box stays; ticking two; Dismiss and Undo; every key; Esc.
- "Run again" sends nothing.
- In Review diff beside a comment; Fix This and Comment from there; Dismiss takes it away.
- Walk Through over two files, one finding in no diff, one dismissed on the way; disabled with none in the diff.
- Review opens at the change of the fix, which names the finding.
- A second review folds the first. Opened again after a restart.
- 200 findings: only the shown rows are built (SC-004).

## With the real agent (uses the plan of whoever runs it)

An ignored test in `acp_versions.rs`: a temporary repository with one planted mistake, `/code-review low` over both versions, one
card each. Run it when the adapter's version changes.

## By hand

1. `cargo run`, a session with Claude Code, a change with a mistake, `/code-review`: the card, its order, the places.
2. Fix This, then Review, Reject, Undo.
3. Add lines above a finding in the editor and save; delete the lines of another; delete a file.
4. Codex `/review`: an ordinary message.
5. Compare `shot … findings` and `findings=<state>` (`shot.rs`) with cards 1 to 12, also `@Just Black`; `findings=narrow` is the chat at 340 px.
