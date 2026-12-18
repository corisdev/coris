# Quickstart: checking 012

## Prerequisites

- `claude` on the login `PATH` and logged in. For step 2, `codex` too.
- A git folder with a few tracked files, trusted in Coris.

## Automated

```sh
cargo test -p coris_agent      # resume_command, agent_lines, hand-off in the driver (fake agent)
cargo test -p coris_git        # RepoStatus::kind_of
cargo test -p coris_ui         # window tests: agent menu, tab letter, bar following edits, locked composer
cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
```

## Walk-through

1. **Claude Code hand-off (US1, SC-002).**
   1. Start a chat session with Claude Code and send "say hi".
   2. Select Terminal. Expected: `claude` opens on the same conversation within 3 s, showing "say
      hi", and the legend shows on the right.
   3. Select Chat. Expected: the composer reads "Continuing in Terminal".
   4. Back in the CLI, send "say bye", then quit it.
   5. Select Chat. Expected: both turns show, and a new message continues from "say bye".
2. **Codex id check (R1).**
   1. Do the same with Codex.
   2. If `codex resume <id>` does not open the conversation, remove Codex's `resume` and record a
      deviation.
3. **Fallbacks.**
   1. Open a new session's Terminal before sending anything. Expected: the CLI starts with a new
      conversation, and the message says so.
   2. Select Terminal while a turn runs. Expected: the wait message shows, and the CLI starts when
      the turn ends.
4. **Agent lines (US2).**
   1. Ask the agent to add a function to a file, then open the file. Expected: every new line has
      the green bar, and the path bar shows the legend.
   2. Type above the function. Expected: the bars move with the lines.
   3. Change one marked line. Expected: it loses its bar.
   4. Reject a hunk in review. Expected: its lines lose their bars.
   5. Select another session. Expected: the bars go away.
5. **Tab letter (US3).**
   1. Edit and save a tracked file. Expected: `M` in `warning` shows within 1 s.
   2. Commit it. Expected: the letter goes away.
   3. Create a new file. Expected: `U`.
6. **Agent menu (US4).**
   1. In a session, type a draft and open the agent selector. Expected: a missing agent is dimmed.
   2. Pick another agent. Expected: a New session draft holds the text, and the old session is
      unchanged.
   3. Choose "Add Agent…". Expected: Settings opens at Agents.
7. **Visual (SC-005).** Compare these with `Main.dc.html`:

   ```sh
   cargo run -p coris_ui --features visual-test --example shot -- <folder> out.png
   ```
