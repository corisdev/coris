# Research: Checkpoints, restore and fork (064)

Each entry: the decision, why, and what else was weighed. Nothing in the spec is left open.

## R1. Cutting the conversation: ACP `session/rewind`, behind `unstable_session_rewind`

**Decision.** Coris turns on the `unstable_session_rewind` feature of `agent-client-protocol`
(pinned at 5.9; schema 1.25.0 has `RewindSessionRequest`, `SessionRewindCapabilities`,
`CursorRewindCapabilities`). At `initialize` it declares `clientCapabilities.session.rewind = {}`
beside the `cursors` it already declares (`028`). The agent then marks each cursor it can rewind
to with `capabilities.rewind`, and Coris sends `session/rewind { sessionId, cursorId }` with the
cursor just before the user message to drop. The agent removes that message and everything after
it from the same session, which keeps its id.

**Why.** It is the protocol's own form (the Session Rewind RFD), so any agent that implements it
works. The installed Claude Code adapter 0.119.0 (`061`) implements it for every client that
declares `session.cursors` and `session.rewind` (`dist/v1/acp-agent.js`: `supportsRewind`,
`rewindSession`; `dist/session-rewind.js`); `session/rewind` first stops a running turn as
`session/cancel` does. The spec's assumption that only `_session/rewind` (AIR) exists is out of
date: that is the older extension, refused to clients that did not declare AIR's
`sessionRewind`.

**Alternatives.** `_session/rewind`: needs AIR's private capability and refuses while Claude
works. Imitating a cut by forking before the message into a new session: rejected by the spec
(FR-010, `028` FR-018): it changes the session the user looks at.

**Gate.** Edit and Restore › Conversation are offered for a message only when its cursor
advertises `rewind` (data-model: `Entry::User.rewind_cursor`). An adapter older than 0.119.0
advertises none, so Edit hides and Restore offers Code only, as the spec says.

## R2. Where a checkpoint is made: the driver, just before `session/prompt`

**Decision.** `Driver::begin_turn` is the one place every prompt goes through (Send, the queue,
a steer that fell back, a task failure, Remote Control excluded). For a session opened with
checkpoints on, it draws the message, marks the turn running, then runs
`coris_git::checkpoint::save` on a short-lived thread and waits for it in its `pending` futures
(`Done::Checkpointed`). When it is done the entry gets its checkpoint (or the failure notice) and
the prompt goes out. A Stop while the checkpoint is being saved ends the turn without sending.

**Why.** One choke point, no change to the many send paths in `coris_ui`. The driver thread is
not blocked, so other sessions of the same agent keep streaming. `coris_agent` already depends
on `coris_git`.

**Alternatives.** In `coris_ui` before each `process.prompt`: six call sites, and the queue sends
from the driver's turn end. Blocking the driver thread: simpler, but a slow repository would stall
every session of that agent.

## R3. How a checkpoint is stored: `git2`, a temporary index, a hidden ref per session

**Decision.** `coris_git::checkpoint::save(workdir, session, previous)`:

1. Open the repository of `workdir` with `git2`. Copy the working copy's index file to a temporary
   file in the git directory and open it as a `git2::Index` (the stat cache makes unchanged files
   free, SC-002).
2. `add_all(["*"], DEFAULT)` (honours `.gitignore`, so ignored files stay out) and `update_all`
   (removes deleted files), then `write_tree_to(repo)`.
3. If the tree and HEAD equal those of `previous`, return `previous` (US1.7).
4. Otherwise write a commit: tree, parents `[previous, HEAD]` (those that exist), message
   `coris checkpoint\n\nSession: <id>\nHead: <oid or none>`, a fixed author
   `Coris <checkpoint@coris.invalid>`. Point `refs/coris/checkpoints/<session id>` at it.
5. Delete the temporary index. Return the commit id and the time.

The ref is one per Coris session and moves forward; every older checkpoint stays reachable
through the first parent, so `git gc` keeps all of them (spec Assumptions). Linked worktrees
share `refs/coris/*` with the main checkout, so a removed worktree's checkpoints remain.

**Why.** `git2` runs no hook, no filter driver, no `core.fsmonitor` and nothing from the
repository's config (FR-002, constitution III): safe even in an untrusted folder, where the `git`
CLI could run a command named in `.git/config`. It never touches HEAD, the branch, the real index
or the stash (SC-001). In-process, it costs no process start.

**Deviation.** `CLAUDE.md` routes `coris_git` writes through the `git` CLI "so hooks and
credential helpers behave as in a terminal". A checkpoint must not run hooks and is not a write
the user sees in Source Control, so the reason does not apply; see the plan's Complexity Tracking.

**Alternatives.** `git stash create`: touches nothing but leaves untracked files out and runs
through the CLI. `GIT_INDEX_FILE=… git add -A; git write-tree; git commit-tree; git update-ref`:
four processes and the CLI's fsmonitor and filters. One ref per checkpoint: thousands of refs over
time for no gain.

## R4. How code is restored: write files from the tree, never `git checkout`

**Decision.** `coris_git::checkpoint::restore(workdir, from, to, only)` compares two checkpoint
trees with `git2` (`diff_tree_to_tree`) and, for each file that differs (and is in `only` when
given): writes the blob of `to` (creating directories, keeping the executable bit, a symlink as a
link), or removes the file `to` lacks. Ignored files are in neither tree, so they are never
touched. HEAD, the index and the branch stay as they are; `git status` simply shows the restored
files as changes.

Restore code first saves the current state as a checkpoint (`from`), which is also what Undo
restores back to (FR-007, SC-003).

**Why.** `git checkout <tree> -- .` rewrites the index and cannot remove untracked files;
`git restore --source --worktree` does not remove files the checkpoint lacks. Writing the
differences touches exactly the files that differ.

**Alternatives.** `git2::Repository::checkout_tree` with a separate target: it updates the index
unless used with a scratch index, and its removal of untracked files follows checkout rules that
are harder to reason about than a plain diff.

## R5. Which files were changed by hand

**Decision.** For Restore on message *m*: the files that differ between *m*'s checkpoint and the
current state (R4's diff), minus the files the agent changed in the turns from *m* on
(`ReviewStore::files(turn)` for each of those turns, `034`). What remains was changed by hand or
by a command, and is listed in yellow, unticked (US3.6). Open buffers with unsaved changes to a
listed file are added to that list (edge case), and reloaded after a restore only when ticked.

**Why.** The review store already holds every edit the agent made per turn, from both
`fs/write_text_file` and edit tool calls.

## R6. Undo and the Earlier attempt

**Decision.** Before cutting, when the agent can fork, the driver sends `session/fork` without a
cursor (at the end, as the side chat does, `029`) and keeps the new agent session id; it then
closes it (`session/close` when offered) so it holds nothing open. The cut itself (`rewind`)
follows. Coris moves the dropped entries out of the conversation into one
`Entry::EarlierAttempt` placed at the cut, with: the entries, the restore time, the checkpoint
the code was in before the restore, the kept fork's id, and whether Undo is still offered.

- **Undo** (until the next message is sent): the driver re-attaches the session to the kept fork
  (`session/load`, replay unseen, as a reconnect does), puts the entries back in place of the
  attempt, and the UI restores the code to the attempt's checkpoint (R4). Without a kept fork the
  conversation part is not offered (spec clarification); the code part still is.
- **Fork it**: as Fork from here (R7) from the attempt's checkpoint, with the kept fork as the
  source conversation.
- The next `UserPrompt` clears `undo` on every attempt of that session.

**Why.** Rewind cannot be undone through the protocol; a fork taken just before it holds the
same conversation at no model cost.

## R7. Fork from here: a new worktree at the checkpoint, then the conversation

**Decision.**

1. Branch name: from the fork's name with Settings › General's branch prefix,
   `coris_agent::worktree::suggest_branch` (unique `-2`, `-3`…); when the source is on a branch
   ending in the same name it becomes `<branch>-<n>` (the design's `agent/refund-2`). Editable;
   a taken name disables Fork session (edge case).
2. Worktree: `Repository::add_worktree(path, branch, head)` through the `git` CLI after the trust
   check, as New session does (`027`), where `head` is the checkpoint's `Head:` commit. Then
   `checkpoint::restore(worktree, head tree, checkpoint tree, all)` writes the checkpoint's
   uncommitted state into it, so the new branch carries no Coris commit.
3. Session: same agent with the tick and a cursor that can fork → `session/fork` at that cursor
   with the new worktree as `cwd` (the adapter looks up the source in every project, so another
   `cwd` is fine); its transcript shows the entries before the message, as `028`'s Edit did.
   Otherwise a new session, and the summary (R8) goes with its first message.
4. `SessionInfo.parent` records the source; Sessions lists it indented under it.

**Why.** It reuses New session's worktree path and `028`'s fork. Branching at the checkpoint's
HEAD keeps the user's history free of synthetic commits.

## R8. The summary for another agent

**Decision.** `coris_agent::transcript::summary(entries)`: Markdown with the session title, then
each user message in full, each agent reply cut to its first 600 characters, tool calls as one
line each ("Edited src/a.rs"), and the files changed with their sizes; at most 24 KB, oldest
replies shortened first. It goes as an embedded text resource
(`coris://session-summary`) before the user's first message, or as plain text ahead of it when the
agent takes no embedded context, through `OutgoingMessage.context`. The bubble shows a chip
"Summary of “<title>”".

**Why.** Coris's own transcript, no model call, nothing spent before the user sends (spec
clarification).

## R9. Saving and deleting

**Decision.** The checkpoint id and time are fields of `Entry::User` and are saved with the
transcript; the attempt is an entry and is saved too. Deleting a session deletes its ref
(`checkpoint::remove`, `git2` reference delete) in the session's repository; closing or
archiving keeps it (FR-011). A checkpoint whose commit no longer exists (checked once when the
session is shown, off the UI thread) is shown as plain time and offers neither Restore code nor
Fork (edge case).

## R10. When checkpoints are on

**Decision.** A chat session whose working directory is inside a git repository with a work tree
(`git2::Repository::discover`, not bare), not read-only, not a side chat, not a terminal session.
The UI passes the flag when it opens the session in the driver (`Open`, `Fork`). Nothing else is
asked of the user; the folder's trust does not matter (R3).

## R11. What Restore › Conversation keeps

**Decision.** The message restored to is dropped with what follows it, and its text, quotes,
attachments and mentions go back into the composer, unsent. The divider "Restored to <time> ·
Undo" stands where the message was.

**Why.** A rewind removes a user message and everything after it; no cursor lies between a
message and its reply. Keeping the bubble while the agent no longer has it would show a
conversation the agent does not hold. The checkpoint is the state *before* the message, so the
conversation before the message matches the restored code, and the message is one key away.
US3.4 ("the message itself stays") is changed accordingly in this change.

**Alternatives.** Rewind before the next message instead: keeps the message and its reply, so
the conversation no longer matches the code. Re-sending the message automatically: runs a turn
the user did not ask for.
