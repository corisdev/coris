# Research: Split work between sessions

What was unknown before the design, and what the code or a trial says.

## R1. How the agent proposes

**Decision**: a tool `split_work` of Coris's own server (`089` R1), whose call stays open while the card stands.
**Rationale**: the way is built, tried with Claude Code and Codex, and tied to the session. The answer to the call is how the lead learns what runs.
**Alternatives**: several `suggest_task` calls gathered into one card: they are answered at once, so the lead would go on before the user decided.

The count of parts is not checked where the arguments are read but where a call is decided, so a refused split shows in the chat (design card 8).
An empty prompt or one over 20,000 characters is refused while reading, as for the other tools.

## R2. What the card has to know first

**Decision**: `coris_git` reads in the background: `head_commit`, `branch_choices`, `changed_files`, all there. The card comes after it.
**Rationale**: the card names commit, branches and uncommitted files; without a repository there must be no card.

## R3. From one commit, with the lead's branch as base

`GitRepository::add_worktree(path, branch, base)` resolves `base` with `revparse_single`, so a commit id works. `SessionWorkdir::Worktree.base` stays
the lead's branch: archiving and pull requests ask whether the part is merged into *it*. With a detached HEAD it is the commit.

## R4. How a part's turn ended

The transcript has `TurnEnd` without an outcome; `SessionEvent::TurnEnded(TurnOutcome)` has it, and comes for each way a turn can end, also for a
message that could not go out and for a crash. **Decision**: `Part.ended` is set by that event and emptied when a message is sent to the part.
A session that never opened ends with `Ended { reason }`: read from its state.

## R5. The message with the results

**Decision**: one `OutgoingMessage` with a new field `results`, made in core. Its text is what the agent reads, the field is what the chat draws.
**Rationale**: `from` names one session, and results have several. With `is_users()` false for both, recall, edit, steering, the title and the count of
`089` need no new case. The text begins with `SOURCE_PREFIX`: the log hides it already.
Size and files come from `diff_to(base commit)` in the part's worktree, as Compare reads them (`066`), with uncommitted and new files.
The last answer is the last text of the agent, at most 4,000 characters, four times that in one message.

## R6. Setup of several worktrees

`begin_setup` asks for one session. **Decision**: it takes several, asks once, and gives the answer to each. The approval is saved for the folder, so a
second question could not come anyway once the first is answered; three dialogs at once could.

## R7. The mode of a part

Coris decides an agent's requests with the `Policy` of the folder. **Decision**: `SessionInfo.mode`, and `Policy.values.mode` is the stricter of the two
when the policy is sent. It cannot loosen anything, whatever is in a saved session.

## R8. The prompt, exactly

`prompt_text` turns typed lists into Markdown, and a message of the user can carry mentions. **Decision**: `OutgoingMessage.proposed_by`, set only for
the first message of a part: the text goes out as it is, the chat says who wrote it, and the traffic log leaves it out by its exact value.

## R9. Who may lead

Side chats, drafts and merge resolvers are not in the list of sessions; an attempt and a part say so themselves. A read-only copy never calls.
The count is not a setting. "Already denied in this turn" is kept in `Between` beside the denied messages.

## R10. An agent that cannot start

The registry says what is installed and can chat; `AgentAccount` says who is logged out, as far as the agent has told (`085`). An agent not asked yet is
taken as signed in: if it is not, the part's session says so and the part has failed.
