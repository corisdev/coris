# Contract: handing a chat session to its agent's CLI

## Settings (`[agents.<id>]`, user layer)

```json
{
  "agents": {
    "my-agent": {
      "name": "My agent",
      "acp": { "program": "my-agent-acp" },
      "cli": { "program": "my-agent", "args": [], "resume": ["--resume", "{session}"] }
    }
  }
}
```

The `resume` list is optional. Without it, "Open <agent> CLI" on the Terminal tab of a chat session opens a shell.

## Command line built

`<cli.program> <cli.args…> <resume with {session} = SessionInfo.agent_session_id>`

| Setting | Value |
|---|---|
| cwd | `SessionInfo.workdir.dir()`, the worktree when the session has one |
| env | the login environment of `020`, plus the agent's `env` |
| credentials | Coris adds none (FR-003) |

## Sequence

1. A chat session is selected, and it has no bound tab. The user presses "Open <agent> CLI"
   (`terminal-reopen`) on the Terminal tab's bar; selecting the tab alone only shows the
   session's terminal, or a new shell in its directory (user feedback, 2026-12-22).
2. If the session has a running turn, Coris waits. The bar reads "Waiting for the chat's turn to
   end"; the user can stop the turn from Chat.
3. Coris sets `in_terminal = true` and closes the agent session: `session/close` when the agent
   offers it, else a local forget.
4. The CLI starts as a bound tab with the "Same session as Chat, shown as the raw CLI" legend.
5. The process exits (any code, signal, or chip closed). Coris sets `in_terminal = false` and
   reloads the session (R3): the chat keeps its copy and appends the turns the CLI made.

## Fallbacks (decided by `coris_agent::cli_launch`)

| Situation | Terminal tab | Right of bar | Chat |
|---|---|---|---|
| No CLI or no `resume` | plain shell in the session's directory | "<agent>'s CLI cannot open this session" | not locked |
| No `agent_session_id` (nothing sent yet) | CLI without resume | "New conversation, not the chat's" | not locked |
| Worktree directory gone | no process | "The session's folder is gone" | unchanged |
| RUN AS Terminal session | unchanged (`027` US6) | no legend | — |

## After exit

Only the user's press of "Open <agent> CLI" starts a CLI; selecting the tab or rendering never
does.

- When the bound CLI exits while the Terminal tab is still shown, its tab is removed (clean exit)
  or kept with the exit line (failure).
- The bar then offers "Open <agent> CLI" (`terminal-reopen`) again. Pressing it repeats the
  Sequence from step 2.

## Unchanged

- Permissions inside the CLI are the CLI's own; Coris's rules (`015`) apply only to ACP sessions.
- The idle stop (`027`) does not touch a session that is `in_terminal`, because it is already closed
  in the adapter.
