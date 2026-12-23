# Research: Background tasks (073)

Each entry: the decision, why, and what else was weighed. "Tried" means the real adapters were
driven by a small program outside the repository on 2026-12-23, in an empty folder: Claude Code
adapter 0.119.0 and 0.119.2, Codex adapter 2.14.1 and 2.17.0. "Read" means read in their code only.

## R0. What the adapters really do

One prompt (read a file, start a background command, start a sub-agent, end the turn), three ways of
connecting:

| | v1, as Coris connects today | v1, announcing the other client's extension | ACP v2 |
|---|---|---|---|
| Task start, end | no / no | yes, with `failed` or `completed` | yes; see R4 for the end |
| Stop one task | refused | yes | yes, also Claude Code's monitors |
| Output | no (Codex sends chunks Coris ignores) | Claude Code: a file; Codex: none at all | both push it |
| A turn the agent starts | only its text | yes, with the reason | yes, no reason |
| Output of a Read call | yes | **gone, both agents** | yes |
| Sub-agents (`049`) | `subagent_update` | **another form: no type, no stop for one** | `subagent_update` |
| Tool input, permission request | full | **reduced; the request has no `kind`** | full |

The spec's assumptions, checked:

- True: both adapters treat whoever announces the extension as that other client, everywhere.
- Changed: with v2 a monitor of Claude Code can be stopped alone, and Codex does send output.
- Changed: with v2 Coris reads no file. The Claude Code adapter reads it and pushes the text, so
  FR-009 is met by not reading anything.

## R1. How Coris takes tasks: ACP v2 for the two built-in agents

**Decision.** Coris connects to the built-in agents with protocol version 2, whose sessions report
`background` work, and never announces the other client's extension. An agent that answers with
version 1 is started again and used as today, without tasks (FR-014). Agents the user added keep
version 1.

**Codex waits (the user, 2026-12-23).** Only Claude Code is recorded over both versions so far. Codex
stays on version 1, and shows no tasks, until its recordings show that nothing else changes (T011);
then `AgentProcess::version` takes it in.

**Why.** FR-002 cannot be met with the extension: the text of a Read call never arrives, and a
sub-agent loses its type and its own Stop. The adapter offers no way to ask for tasks alone. The
spec says to look at version 2 in that case. Version 2 is also the protocol's own answer, not
another product's.

**Cost.** It is the larger way: a second wrapper beside today's, and `unstable_protocol_v2` of
`agent-client-protocol` 5.9, which that crate calls a preview. Both adapters Coris pins have it
(0.117.1 read, 2.14.1 tried), so no pin has to move.

**Alternatives.**

- *The extension, repairing what is lost.* The Read text could come back through the raw messages of
  Claude Code, not for Codex. The sub-agents' Stop cannot.
- *Version 1 with Claude Code's raw messages* (`emitRawSDKMessages`, used by `052`). Tried: it
  reports start, end, reason and file, and changes nothing else. But one task cannot be stopped
  (User Story 2, P1), and Codex has nothing like it.
- *Version 2 for agents the user added.* No second agent to try it with; FR-014 asks for no change.

## R2. What version 2 changes besides tasks

Coris's own types stay; only the wrapper differs. The full mapping is in
[contracts/acp-v2.md](./contracts/acp-v2.md). What needs care:

| Topic | Version 1 | Version 2 | Handling |
|---|---|---|---|
| End of a turn | the answer to `session/prompt` | `state_update` `idle` with a stop reason and tokens; the answer only says the prompt was taken | the wrapper completes `prompt()` on that `idle`; the driver keeps its logic |
| Steer | `_session/steering` | a prompt during a turn (Claude Code, tried); Codex keeps the request (read) | `steer()` picks |
| Modes | `modes`, `session/set_mode` | the option of category `mode` | mapped to `SessionModes` |
| Load, resume | two requests | `session/resume`, with or without a replay | mapped; `replay_complete` ends a replay |
| Diffs | old and new text | changed paths and a git patch | one `ProposedDiff` per hunk, from the patch |
| Files through the editor | `fs/*` | none | nothing lost: neither adapter ever calls them (read) |
| Messages, tool calls | created, then updated | upserts; a field set to `null` is cleared | mapped |

**What is lost, and how it is met:**

- *SSE servers* (`051`): version 2 has no such transport. An enabled SSE server is reported as one
  the agent does not accept, as for Codex today. Claude Code still loads the SSE servers of its own
  settings. This is a step back for a user who set one in Coris; the user accepted it on 2026-12-23.
- *The MCP list at the start of a turn* (`052`, raw `system/init`): not sent. The popover reads the
  hidden `/mcp`, which works (tried), when it opens. It lists servers, states and the number of
  tools, not the tools' names.

- *Found by the recordings of Claude Code 0.117.1 (2026-12-23)*: the same conversation, but that a
  command's output comes without the code fence version 1 puts around it. Coris draws output as plain
  lines, so the two fence lines go from the card and nothing else changes. Codex is not recorded yet.

**FR-002 is proved** by recordings of the same prompts over both versions, turned into
`Conversation`s and compared (R11).

## R3. What counts as a task

**Decision.** Exactly the items of a session's `background` list: `terminal` → command, `tool_call`
→ monitor when the call is Claude Code's `Monitor`, else other. `subagent` is left to `049`. A
`background` that is absent changes nothing; `[]` means none.

- The id is the terminal's or call's id. For both agents a terminal's id is that of its tool call
  (tried), which ties the task to its card.
- The task starts when its call started, so a command sent to the background later counts from its
  start. A reported end before the first listing goes straight to the end state.
- A child session has its own list; its tasks go to the root with the child's id.
- Lists are repeated often and in another order: they are applied as sets.

## R4. How a task ended

| Reported | State |
|---|---|
| the user's Stop was sent, then any end | Stopped |
| exit code 0; tool call `completed` | Finished |
| another exit code; tool call `failed` | Failed, "exit code 3" |
| a signal | Failed, with the signal |
| tool call `cancelled` | Stopped |
| an end with neither code nor signal, or gone from the list | **Ended** |

**The gap.** Claude Code reports the end of a background command with an empty exit status, whatever
the code was (tried, 0.119.0 and 0.119.2). Its last output line does say `[exited with code 3]`.
FR-003 forbids reading results out of output, so Coris does not turn that line into "Failed". The
card reads "Ended · 48s" with that line under it, so the user still sees the result. The state
was added to the spec with the user's consent. Codex reports the code. If a later adapter does, the card reads
Finished or Failed with no change in Coris.

**Alternatives.** Reading "Finished" would be false for a failed test run. Matching the line, only
for Claude Code, is possible and tempting; it breaks when the wording changes, and any program can
print it.

## R5. Turns the agent starts by itself

**Decision.** The wrapper knows from `state_update` when work starts and ends. `running` while no
prompt of Coris is open is a turn that is not ours: with a `user_message` of another client first it
is a remote turn (`040`), else a self-started one. It ends at `idle`. The 2-second and 120-second
guesses of `note_remote_turn` stay for version 1 only.

- `Entry::SelfStarted { reason }` is drawn as the line. Version 2 gives no reason, so it reads "Went
  on by itself" (scenario 1 allows it). The field exists for an agent that gives one.
- Hidden commands (`040`) also make the session `running`; the capture takes them first.
- A prompt sent as such a turn starts belongs to Coris once its own `user_message` id arrives. The
  driver sends it although the session runs, and the turn is the message's from then on.
- The end of Coris's prompt goes to the driver in order with the updates. The agent may go on in the
  same instant, and its `running` would else be read while the prompt still seemed open.
- Stop, the end of the process and the token count treat such a turn as any other.

## R6. Stop

**Decision.** `terminal/cancel` or `tool_call/cancel` with the session that listed the item (the
child's for a child's task). Offered while the item has the `cancel` capability. The answer only
says the request was taken; the task ends when its end is reported. An error, or no end within
10 seconds, returns it to running with "Could not be stopped" (`Timeouts::task_stop`, shortened in
tests).

**Why.** Tried with both: the turn and the other task go on. `session/cancel` leaves listed work
running in version 2, which gives scenario 4.

## R7. What holds the agent's process

**Decision.** `IdleClock` gets a third count: listed background items of the agent's sessions,
sub-agents included. While it is above zero `idle_for` is zero; when it falls to zero the clock
restarts. The idle stop and `replace_outdated` both read `idle_for`, so both wait (FR-005). A "Not
known" task is not listed by anyone and does not count.

**End session needs a change.** `Driver::close` sends no `session/close` today. Listed work would
outlive the session in the shared process. It now sends it whenever the agent offers it.

**The process ends.** Running tasks become "Not known" when it exits by itself, "Stopped" when Coris
stopped it after asking, and "Stopped when Coris closed" when found running in a saved session.
Coris ends the agent's process group as today.

## R8. Where tasks and their output live

**Decision.** `coris_agent::tasks::TaskList`, one per session, holds tasks and output. The driver
keeps a list without output, for the clock and for Stop, and forwards `SessionEvent::Task`. The
interface's copy keeps the output: one copy, at most 1 MB per task, cut at a line.

The card is still the tool call's entry. It asks the list for the task with its id, so a transcript
without tasks draws as before, and a rewind removes the card without touching the list.

**Saving.** A new table `session_task` (schema 14), one row per task, marked and copied by
`SaveState` like a changed file (`070`). It is written on each change of state, and at most every
30 s for output. Saved output is the last 200 lines and at most 64 KB.

**Alternatives.** In the head: rewritten about every second, with all output. On the tool call's
entry: a monitor started by a hook has none, and a rewind would lose a running task.

## R9. Drawing output

**Decision.** `coris_terminal::Terminal` can be made without a program (`Terminal::output`): the
same emulator, fed with bytes. `terminal_view`, links and the find bar of `071` work on it
unchanged; keys, paste and mouse reports go nowhere. Its replies to queries are dropped, and
clipboard writes are ignored (FR-010).

- The card's two lines come from `coris_terminal::plain_tail`, which runs the end of the bytes
  through the emulator, so a progress line reads as its last state.
- The tab shows up to 10,000 lines, as terminals do. "Earlier output is not kept" shows when either
  limit cut something.
- New output marks the session; a 100 ms timer redraws once (FR-008).
- An open tab needs memory for its grid, as a terminal does. SC-004's 5 MB is measured with the
  card on screen and the tab closed.

**Measured (SC-004, 2026-12-23, macOS, release build, two runs).** `output_time` in
`background_tasks.rs`: the fake agent writes over the protocol, a window test types and draws about
60 times a second. The time is what a key, the output that came and the drawing hold the interface's
thread; the drawing on the GPU is not in it.

| | Run 1 | Run 2 |
|---|---|---|
| Lines a second, for | 10,761, 72 s | 11,008, 71 s |
| A frame, typing alone: median, 99% | 7.5 ms, 11.3 ms | 2.7 ms, 6.3 ms |
| A frame while it writes: median, 99%, longest | 3.0 ms, 11.1 ms, 31.5 ms | 6.6 ms, 10.8 ms, 19.5 ms |
| Memory of the process | 44.9 MB, 2.6 MB more | 44.8 MB, 2.6 MB more |

The first measurement gave 7.3 MB more: `plain_tail` kept a short history, for which the emulator
takes 1,000 rows at once, about 5 MB for each drawing of a card. It now has a taller screen and no
history. Not measured on Linux.

**The placeholder.** Claude Code first sets the output to "Command running in background with ID: …"
and replaces it once the command writes. A silent command would show it for hours (tried). The
wrapper drops this text at the moment the item is listed. It decides nothing about the task.

## R10. The questions

**Decision.** `coris_agent::tasks::ending(names)` gives the names to show (three) and the number of
others. Each action has one question; tasks are a line in it.

| Action | Today | With running tasks |
|---|---|---|
| End session | none | asks, destructive |
| Mark as done | asks during a turn | asks, both facts in one text |
| Clear, Delete, Close, Archive, Remove worktree | ask in most cases | same dialog, names the tasks |
| Open in terminal (hand-off, `012`) | none | asks: the CLI takes the session and its tasks stop |
| Quit, Restart to update, Close window, Open another workspace | ask with their numbers | also "N background tasks"; asked with tasks alone |
| Keep, among attempts (`066`) | none | asks: the others are archived |
| The user's Update of an adapter | asks to install | the same: it ends nothing |

Hand-off, Close window, Open another workspace and Keep are not in the spec's list; FR-006 covers
them.

**Update of an adapter.** Read in the code: an install never stops the running process, which keeps
its version; `replace_outdated` starts the new one with the next session once `idle_for` is not zero,
so not while a task runs. "N background tasks will stop" would be untrue there, so US3.4 was reworded
with the user's consent.

**Remove worktree** in the sidebar is offered for ended sessions only, whose tasks have ended; the
tick of that name in Archive's dialog is covered by Archive. The worktrees removed by themselves after
a merge (`027` R10) stay while a task of their session runs.

## R11. Tests

- The fake agent learns to speak version 2: `Step::{Background, Output, Exit, SelfTurn}` and a
  record of `terminal/cancel`. Today's script steps play over both versions, and the driver's tests
  run over both.
- Recordings: one per built-in agent and version, in `crates/coris_agent/tests/fixtures/acp/`, made
  by a script in the same folder and **cleaned of accounts, ids and home paths** (the adapters send
  the user's e-mail in `auth/status_update`). A test compares the `Conversation`s.
- The protocol log keeps lines. Terminal output and `rawInput` of a listed command are replaced by
  their length before they reach it (FR-010).
