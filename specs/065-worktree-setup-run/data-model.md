# Data model: Worktree setup, Run and archive (065)

## `WorktreeConfig` (`coris_project::worktree_config`)

| Field | Type | From |
|---|---|---|
| `copy` | `Vec<String>` | `[setup].copy` |
| `setup` | `Vec<String>` | `[setup].run` |
| `run` | `Vec<(String, String)>` | `[run]`, file order |

`read(folder) -> Result<Option<Self>, ConfigError { line, message }>`; `commands_key()` is the
approved text (R2). `copy_path(main, worktree, rel)` refuses absolute paths, `..` and links leaving
the folder. `Ports::pick(workdir, command, free) -> u16`, `Ports::release(workdir)`.

## `Setup` (`coris_project::worktree_setup`)

`steps: Vec<Step { kind: Copy(paths) | Run(command), state, log }>`, `commands_skipped`.

```text
Pending → Running → Done
                  ↘ Failed → (retry) Pending
                           → (skip)  Skipped
```

`start_next()` starts the first pending step unless one runs or failed; `is_done()` when every step is
Done or Skipped. `CommandRun::start(command, dir, env)`, `wait() -> Result<log, log>`,
`stopper().stop()`.

## Approval (`coris_workspace::StateStore`)

Table `worktree_commands (folder TEXT PRIMARY KEY, commands TEXT NOT NULL)`;
`commands_approved(folder, key)`, `approve_commands(folder, key)`.

## UI state (`coris_ui`)

| Where | Field | Meaning |
|---|---|---|
| `SessionView` | `setup: Option<SetupView>` | steps, held messages, open log, `asking`, `untrusted`, the running command's stopper |
| `AgentSessions` | `runs: Vec<RunningCommand>` | session, working copy, branch, name, port, terminal |
| `AgentSessions` | `ports`, `merged`, `reopened`, `run_menu`, `worktree_configs` | ports given; sessions found merged; worktrees reopened (not swept again); open menu; config cache by file time |
| `TerminalTab` | `fixed_label` | the "Run" name kept over the foreground program's |
