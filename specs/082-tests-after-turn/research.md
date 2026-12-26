# Research: Run tests after the agent's turn

What was unknown before the design, and what the code says.

## R1. Which files a turn changed, "however the agent changed them"

**Decision**: the listing of `077` (`list_tests`), made at the start and the end of a turn. It has the time and size of every file that is not ignored.
**Rationale**: it sees what commands write, leaves ignored files out, needs no git repository, writes nothing, and parses only what changed.
**Alternatives**: `SessionEvent::FileChanged` sees only what the agent reports or writes through Coris. Checkpoints (`064`) need git, are saved only before a
prompt (not before a turn that starts by itself), and write objects for each turn.

A file that was put back as it was, with a new time, counts: one run too many, never one too few.

## R2. The package of a file

The innermost directory of a package that holds it, as for "out of date" (`Results::files_changed`). A directory that is both a Cargo and an npm package gives
two picks. A file in no package (a README at the root of a workspace) causes nothing. `Cargo.toml` and `Cargo.lock` at the root of a virtual workspace are in no
package either; FR-006 says packages with a changed file.

## R3. Where a session's tests run

`Tests.roots` holds every folder and worktree. The working copy of a session is `SessionInfo.workdir`; `task_owner` gives the folder a worktree belongs to, and
that is where trust and the choice are looked up. A session whose working copy is not in the workspace gets nothing.

## R4. One run in all of Coris

Windows are separate `Shell`s in one process; `github::fixing` already keeps a global and goes through `Windows::shells` in `cx.defer`. The same here: the global
holds the order, `look` runs deferred, so no window is updated while another one is.

## R5. The line in the transcript

`PrLine` (`074`) shows the way: `AgentProcess::note` for a session with a process, the interface's copy otherwise. The line changes, so it has an id and is
replaced in place, as a step of `089`. A run that goes on when Coris quits is saved as stopped (`Entry::to_saved`).

## R6. When a turn has ended

`SessionEvent::TurnEnded(outcome)` comes for each end. `Queue::after_turn` tells whether the next message goes out at once. `Conversation::running_subagents`
lists those at work; their end arrives as an ordinary update, so ends that wait for them are looked at again when the sessions change. A turn that starts by itself sends
`TurnStarted` like any other.

## R7. Starting a run of `077` from a turn

`Shell::start_tests` does what is needed but tells problems in a toast and counts as the user's last run. It is split: making the commands and beginning the run
stay in one function that returns the run or why there is none; the toast is the caller's. `open_task_terminal` with `behind` opens no tab in front.
The row under RUNNING AND RECENT has one note: "after a turn", or "after a turn, without unsaved changes".

## R8. Compare

`Shell::last_test` reads the output of the last command in a worktree. A run of `077` can have several commands, and its results are known: `Results::run_of`
gives the counts of the whole run. After a restart the saved line still has them.

## R9. Listing before a run

The tests of a folder are listed when its view or a file is open. For a turn they are listed for R1 anyway, so a test the
agent just wrote is known; the result goes the usual way through `tests_listed`.

## R10. A worktree that is not set up

`SetupView` goes once setup is over, also after a step the user skipped, so the session keeps `not_set_up`. It is not saved: after a restart Coris no longer
knows, and tests run; a missing tool is then told as such.
