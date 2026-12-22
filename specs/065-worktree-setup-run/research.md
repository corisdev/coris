# Research: Worktree setup, Run and archive after merge (065)

## R1. Where the config is read and parsed

**Decision**: `coris_project::worktree_config`: `WorktreeConfig::read(folder)` reads
`<folder>/.coris/worktree.toml` (the main checkout's, spec Assumptions) with the `toml` crate that
`coris_project` already uses for tasks; `parse(text)` returns the config or an error carrying the
line (from the `toml` error's span). `[setup].copy` and `[setup].run` are lists of strings;
`[run]` is a table of name → command, kept in file order (`preserve_order`, already on).

**Rationale**: `coris_project` holds what a folder defines (tasks, `033`); it reads files only and
runs nothing, like the task listing.

**Alternatives**: a settings layer (rejected: it is repository data, not a setting); a new crate
(rejected: no second use).

## R2. Command approval

**Decision**: a table `worktree_commands (folder TEXT PRIMARY KEY, commands TEXT NOT NULL)` in the
state database (schema version 11), next to `trusted_folder`. `commands` is the exact list the
user approved, `WorktreeConfig::commands_key()`: every `[setup].run` command, then every `[run]`
`name=command`, joined by newlines. A config whose key differs from the stored one asks again
(US1.6). Approving needs a trusted folder; untrusting does not clear it (trust is checked first
anyway).

**Rationale**: constitution III (trust in SQLite, never a settings layer); the exact text makes
"changed" exact without hashing.

## R3. Copying

**Decision**: `worktree_config::copy_path(main, worktree, rel)`: refuses an absolute path, a path
with `..`, and a path whose canonical form (after links) leaves the main checkout; copies a file,
or a directory recursively (links inside are copied as links only when they stay inside, else
refused). A missing path is a failed step (US1.3).

## R4. Running setup commands

**Decision**: `coris_project::worktree_setup`: the steps (one Copy step holding all paths, then
one per command) and their states (`Pending`, `Running`, `Done`, `Failed(log)`, `Skipped`) as a
plain state machine with `start`, `finish`, `retry`, `skip`, `next`. A command runs with
`std::process::Command` through the platform shell (`sh -c` on Unix, `cmd /C` on Windows), in the
worktree, with the login environment the agents get, stdin closed, stdout and stderr gathered
into one log (last 64 KB kept). The UI runs a step on the background executor and keeps the
`Child` to stop it (Stop kills its process group and fails the step). Setup commands get no
`PORT` (Edge Cases).

**Rationale**: the steps and output belong to the session's view, not to a terminal tab; a
terminal tab per setup command would take the user away from the chat.

## R5. Holding the first message

**Decision**: a session created on a worktree with setup to do starts its agent at once but keeps
the first message in its queue, paused, until setup ends (or is skipped through); then the queue
resumes (`028` queue). A message the user sends meanwhile joins the queue too (Edge Cases).

## R6. Run, ports and tabs

**Decision**: `[run]` commands run in a terminal tab through the existing task terminal
(`open_task_terminal`, `033`) with `PORT` in the environment and the tab named "Run".
`coris_project::worktree_config::Ports` gives ports: for a (working copy, command) it returns the
port it gave before; else the first port from 8080 up that is free (a `TcpListener` bind on
127.0.0.1 succeeds) and not given to any other running command. A port is released when its
session ends. The running commands are kept per window in `Shell` (`RunningCommand { session,
workdir, branch, name, port, terminal }`); their exit is seen as tasks see theirs.

## R7. Merged, Archive and Reopen

**Decision**: "merged" is `014`'s check (the session's branch reachable from its base). Archive
for a worktree session opens the archive dialog; its steps run in order: stop the session's
running commands, `git worktree remove` (with `--force` only when the user ticked removing
uncommitted changes), `git branch -d` (merged only), then mark the session done. A failing step is
reported and the others still run. Reopen of a done worktree session whose worktree is gone and
whose branch exists runs `git worktree add <path> <branch>` and setup (US1) before the session
continues.

## R8. Trust

**Decision**: copying runs nothing and happens in any folder (paths stay inside, R3). Commands
run only in a trusted folder and after approval (R2); in an untrusted folder the setup shows
"Commands skipped: the folder is not trusted" with Trust folder, which trusts it (as `027`
does) and then asks for approval.
