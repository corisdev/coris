# Research: Problems from tasks, and tasks from tasks.json (076)

## R1. Getting the output

**Decision**: `coris_terminal` copies the bytes of a task's PTY into a buffer (`tap`), read by a thread of its own.
**Why**: the bytes are what the program wrote: no wrapping, no history limit. Reading the grid would lose lines
once the history is full. The buffer holds 8 MB; what does not fit is left out and the row says so, because
waiting for the matcher would slow the program (FR-006).

## R2. Lines

Escape sequences are dropped, a carriage return or an "erase line" starts the line again (progress bars), and the
first 16 KB of a line are looked at.

## R3. Matchers

- Forms: VS Code's `problemMatcher`: one or several patterns, `loop`, `kind`, `location`, `severity`, `base`,
  `fileLocation`, `background`. `fileLocation: "search"` is refused with a reason: it walks the disk per line.
- The `regex` crate takes linear time whatever the pattern and the text, and refuses look-around, back references
  and patterns that grow too big. That refusal is FR-006's reason on the row. A `[` or `&` inside a JavaScript
  class is escaped, as Rust reads it differently.
- Built in: `$rustc`, `$rustc-watch`, `$tsc`, `$tsc-watch`, `$eslint-compact`, `$eslint-stylish`, `$gcc`, `$go`.
  Without a named matcher all are tried in a strict form: anchored, with line and column. So `main.go:12: text`,
  which Go's `log` prints, is no problem.
- Paths are looked for from the task's directory, then its parents: Cargo prints them from its workspace's root.
  A file outside the folder counts only in a place where tools keep dependencies (`.cargo/registry`,
  `.cargo/git`, `.rustup/toolchains`, `go/pkg/mod`).
- Columns are counted in characters. Tools differ (bytes, UTF-16), which shows only after text beyond ASCII.

## R4. Watchers

A round starts at the begin line and ends at the end line, per matcher. While it runs, what it finds that is not
listed yet is added at once (US1.1), and what the round before had stays (US4.3). At its end the list is what the
round found. The first end line is "ready" for tasks that wait (US3.3).

## R5. One list

**Decision**: the store in `coris_lsp::diagnostics` also keeps problems per run. `Diagnostic.server` becomes
optional. **Why**: it already moves places with edits, sorts, counts and tells views what changed. A store in
`coris_project` would need all of that again and a merge in the UI.
A task's problem is the same as a server's when file, line, severity and the first line of the message are the
same: servers add notes under it. A new run of a task clears the one before in the same folder or worktree.

## R6. Values in a command

**Decision**: a value of plain characters (`A-Z a-z 0-9 _ . / @ % + : , -`) is put in as text. Any other is
passed in an environment variable of the task and the command gets `"$CORIS_TASK_n"`, with the quotes around it
closed and opened again. **Why**: the shell never reads the content of a variable as a command, whatever the
quotes around it, in POSIX shells and fish. Quoting needs to know the context, and one wrong guess runs the value.
In a command that hands text to another interpreter (`sh -c`, `node -e`, `eval`, `ssh`, `make`, `sed`; also in a `process` task) only plain values are filled in;
with another the run stops with a message that names the variable, not the value.
A `process` task is run as `exec` with every word in a variable, which gives it the user's `PATH`.
`${HOME}` and `${PORT:-3000}` are the shell's and are left alone; capital letters tell them from VS Code's.
"Run in Active Terminal" is off for these tasks: their variables and directory cannot be typed.

## R7. Dependent tasks

A chain is planned before anything runs, which finds circles, missing and disabled tasks. A task needed twice runs
once. One that ends with 0, or a background task that is ready, lets what waits go on. After a failure or a stop,
what needs it is "not run"; tasks beside it go on. Each has a row from the start. A task without a command is a
row without a terminal. `"npm: build"` in `dependsOn` is the script of the folder's `package.json`.

## R8. Reading tasks.json

A task without `type` is a process, as in VS Code. The part for the user's system replaces `command` and `args`
and is merged into `options`; the file's own `options` apply to all tasks. In a run for a session's worktree every
path (`workspaceFolder`, `file`, `cwd`) is the one in the worktree.

## R9. Input prompt

An entity of its own, drawn as the quick pick: the palette ranks and remembers what is typed, which a password
must not go through. All inputs of a chain are asked before anything starts, each once.
