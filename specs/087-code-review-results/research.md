# Research: Code review results (087)

Tried on 2026-12-26 with what Coris installs: `claude-agent-acp` 0.119.2 and the Claude Code in it, `/code-review` on
a small repository, over ACP 1 and 2. The probe spoke ACP to the adapter directly; Coris itself was not run.

## R1. Do the findings arrive as data?

**Decision**: Coris starts Claude Code's adapter with `CLAUDE_CODE_REPORT_FINDINGS=1`.

| Environment | Level | ACP | What came |
|---|---|---|---|
| as Coris sets it today | medium | 1 | Text. The command itself says "Do not call the ReportFindings tool even if it is available" |
| with the variable | medium | 1, 2 | `ReportFindings` with the whole list |
| with the variable | low | 1 | The same |
| with the variable | low `--fix` | 2 | The list twice, the second time with `outcome` on each |
| with the variable | low, nothing wrong | 1 | A list with no entry |

**Rationale**: without it there is no card at all, at any level tried. The documentation says that a host may ask for the list and
that this "applies at every effort level" (code.claude.com/docs/en/code-review-local, "How findings are reported"),
but not how. The name of the variable was found in the program; it was not found in the documentation, whose list of
variables could be read only in part.

**What else it changes**: without the variable `/code-review` runs in a subagent, and only its answer reaches the
conversation. With it, the review ran in the conversation itself in all five runs. What it reads then stays in the session's
context. That costs context, and it is also why "Fix This" needs no long explanation.

**Alternatives**: reading the JSON block or the lines `file:line — important — …` of the text answer: that is reading
prose (FR-001), and at medium the last message is not even the JSON but a list in words. A tool of Coris's own over
MCP: the command would not call it. Asking the maintainers for a `_meta` option: worth doing, not worth waiting for.

An entry `env` of the user's own settings is laid over it, so `"CLAUDE_CODE_REPORT_FINDINGS": "0"` is a way out: tried
with T008 on 2026-12-26 over ACP 2, it gave no list. Such an entry replaces the built-in one (`Registry::new`), so it
must name the commands as well.

## R2. How the call looks

See [contracts/wire.md](./contracts/wire.md). What matters:

- The first message has an **empty input** and the title "Report findings: none found", also when four follow. Only a
  list that is there may be read as "no findings", so the card comes when the call **completes**.
- Over ACP 2 only the first message names the tool. Later ones have the id alone. The wrapper has no memory, so it hands on
  "this is a findings call" and "this input holds a list" separately, and `Conversation` joins them by id.
- No permission was asked for the call.
- After it the agent writes a summary in words. It stays below the card as an ordinary message.
- The tool takes at most 32 findings. Paths are relative to the repository.
- There is `short_summary` (up to 60 characters) beside `summary`, which holds two or three sentences. The row shows the
  short one if there is one; the open finding shows the whole.

**What was reviewed** is not in the data, only `level`. The card shows what the user typed after the command.

## R3. Edits made by a shell command

**Finding**: `Driver::snapshot` records only calls of kind edit, delete and move. In the `--fix` run the agent changed
the file with `python3` in a shell command. Coris has no record of that, and the spec would have called it "Could not fix".

**Decision**: when a turn starts that carries findings, the driver keeps the text of their files and compares when it
ends. A file that differs without a recorded edit gives an eighth state, **File changed**: "The file changed in this turn.
Coris did not see who changed it." with Show in Diff in place of Review.

**Rationale**: true in every case, also when the user edited it. It does not enter the review store, where Reject
could throw the user's own lines away.

**Alternatives**: recording it as the agent's edit (breaks FR-006); recording every command's edits by comparing
the whole working copy (a feature for `027`, for all turns, not only these).

## R4. What is stored and what is worked out

**Decision**: stored are the agent's data (an entry), what the user dismissed, and for each fix the turn, its findings and
the files that differ. The state is worked out from these, the queue and the review store ([data-model](./data-model.md)).

**Rationale**: removing a queued message, rejecting and undoing a reject, restoring a checkpoint and Clear then need no
code of their own. The entry cannot hold the user's part: the window's entries are a copy that the driver replaces, as
`PlanComments` found (`069`).

**The link** from a message to its findings is a field of `OutgoingMessage`, saved with it. Editing a queued message
changes only its text, so the link stays.

## R5. Following lines

**Decision**: when the list arrives, the driver keeps for each finding its line and up to 3 lines on each side, more
(up to 20) until that block is there only once in the file. Later: the block at the old place, else exactly one place in
the file, else nothing.

| Result | Card |
|---|---|
| Same place | `orders.rs:42` |
| One other place | `orders.rs:47 · was line 42` |
| The line is nowhere | `payments.rs · these lines are gone` |
| The line is there, but not the block, or several times | `payments.rs · the code around it has changed` |
| No file | `provider.rs · the file is gone` |

**Rationale**: "only while they can be followed for certain" (FR-010). A small block keeps nothing of the file but these
lines in the database.

**Alternatives**: a line diff from the old text: always gives an answer, also a wrong one, and needs the whole file kept. git: many
reviews are of changes not committed.

"The code has changed since this review" compares the git blob id of the files that have findings
(`coris_git::blob_id`, which `git2` has); no new dependency. Other reviewed files are not known.

## R6. Where a place may lead

`file` is joined to the session's working copy, then to the top of its repository, and must pass the driver's
existing `contained` check, which follows links. Otherwise the finding has no path, only the agent's text.

## R7. A review that ends without a list

**Decision**: one place (`findings::review_command`) knows that a message starting with `/code-review` is a review.
When such a turn is stopped or fails without a list, `Conversation` adds a card that says so. When it ends normally
without one, nothing is added: the agent has answered in words.

"Nothing to review" of the design's card 8 is such an answer and stays a message. A failed `ReportFindings` call stays a tool
call.

## R8. Drawing

- The card is an `Entry` of its own, as the plan's card, with the plan's safe Markdown (`plan_card::safe`: no pictures, no HTML).
- In diffs it goes through `diff_comments::under`, which already puts cards below lines and measures rows by a signature.
- States and places are worked out once per change and kept with the session's view, not in each frame: `ReviewStore`
  compares texts on each call.
- The message of a fix is an ordinary user message, folded after 6 lines as any (`027` FR-007).

## Not tried

`high` and above; a review by a custom skill; whether Codex hands over anything; Claude Code installed by the user
in place of the bundled one. All end in "no card" at worst.
