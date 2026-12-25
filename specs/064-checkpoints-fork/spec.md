# Feature Specification: Checkpoints, restore and fork

**Feature Branch**: `feat/064-checkpoints-fork` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-22

**Status**: Draft

**Input**: User description: cards 1–4 of the design's “Checkpoints, forks and worktrees” board (2026-12-21). Before each message is sent, Coris saves the session's working copy as a checkpoint; under each message the user can Edit it in place, Restore checkpoint (conversation, code or both), Fork from here into a new session on its own branch and worktree, or Copy. The rest of the board is split off: worktree setup, Run and archive after merge in `065-worktree-setup-run`; one task with several agents and Compare in `066-parallel-attempts`.

**Design reference**: `shoaldev/shoal-design` @ `3f880c2` (content from `cae9856`, icons from `3f880c2`). Screens: `Checkpoints.dc.html` cards 1 “A checkpoint on every message”, 2 “Edit an earlier message”, 3 “Restore, and what is left”, 4 “Fork from here” and the protocol notes at the foot of the board; `Main.dc.html` (also `Tasks.dc.html`, `Timeline.dc.html`): the checkpoint line under the first message, the restore dialog and the fork dialog. Changelog entry “Checkpoints, forks and worktrees” (2026-12-21). The Run button in the same session header is `065`.

**Depends on**: `027-agent-sessions` (sessions, worktrees, transcript), `028-chat-details` (message toolbar, time under a message, session cursors and fork, “⋯” menu), `034-timeline` (which edits were the agent's).

## Clarifications

### Session 2026-12-22

- Q: Where is a checkpoint kept? → A: As a commit on a hidden ref of the session's repository (`refs/coris/checkpoints/…`), made from the working copy as it is (tracked and untracked files, not ignored ones). The branch, the index, the stash and the user's working copy are not touched, and no repository hook runs (design card 1; constitution III).
- Q: What replaces `028`'s Edit, which opens a new session holding the message as a draft? → A: Edit is now in place (card 2) and needs the agent to cut its own conversation (ACP's `session/rewind`, which Claude Code offers). Agents that cannot get Fork from here instead, as the board says; the old “Edit into a new session” is replaced by Fork from here with the same agent (`028` FR-006 changes accordingly).
- Q: How can Restore be undone, and what is the “Earlier attempt”, when the agent's rewind drops the later messages? → A: Just before cutting, Coris forks the agent's conversation at its end and keeps that fork aside, together with a checkpoint of the code as it was. The folded “Earlier attempt” is that fork: Undo puts it back as the session's conversation and code, “Fork it” turns it into a visible session. An agent that cannot fork gets no Undo of the conversation (the code part still can be undone).
- Q: Who writes the summary another agent gets when forking? → A: Coris, from its own saved transcript (the user's messages, the agent's replies, the files changed), sent as context with the fork's first message. No agent is asked to summarise, so no tokens are spent before the user sends (decided by default; revisit if the summary proves too long).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - A checkpoint before every message (Priority: P1)

The user sends messages as today. Before each one reaches the agent, Coris saves the working copy as a checkpoint; the line under the message reads “Checkpoint · 16:41”.

**Why this priority**: Restore, edit and fork all start from a checkpoint; nothing else works without it.

**Independent Test**: In a worktree session with a fake agent that edits two files per turn, send three messages: three checkpoints exist under the hidden ref, each holding the files as they were before that message; `git status`, the branch, the index and `git stash list` are as before.

**Acceptance Scenarios**:

1. **Given** a chat session in a git repository (its own worktree or the folder itself), **When** the user sends a message, **Then** before the message is sent Coris saves a checkpoint of the session's working copy: every tracked and untracked file, not ignored ones.
2. **Given** a checkpoint, **When** it is saved, **Then** the branch, HEAD, the index, the stash and the files on disk are unchanged, and no git hook of the repository runs.
3. **Given** a user message with a checkpoint, **When** it renders, **Then** the time under it (`028`) reads “Checkpoint · <time>” with a small `history`-style icon before it, at 12 in `#636b78`, with the tooltip “Checkpoint saved before this message”.
4. **Given** the pointer over a user message or keyboard focus on it, **When** its toolbar shows (`028` US2.1), **Then** it holds, in a group with a 1 px `#3e4452` border on `#2c313a` (radius 6, padding 1): Edit message, Restore checkpoint, Fork from here, Copy; buttons 24 × 22, radius 4, `#9da5b4`, with those tooltips. Buttons the session cannot use are not shown (US2.6, US3.8, US4.7).
5. **Given** a session in a folder that is not a git repository, or a terminal session, **When** a message is sent, **Then** no checkpoint is saved and the line keeps the plain time.
6. **Given** a checkpoint that cannot be saved (disk full, repository locked), **When** the message is sent, **Then** it is still sent, the line reads the plain time, and a notice says that no checkpoint was saved and why.
7. **Given** the working copy unchanged since the previous checkpoint, **When** a message is sent, **Then** the new checkpoint points at the same saved state (no new snapshot is stored twice).

---

### User Story 2 - Edit an earlier message (Priority: P1)

The user sees that an earlier instruction was incomplete. They edit it in place; the conversation is cut there, the code goes back to that message's checkpoint, and the new text runs.

**Why this priority**: It is the most common reason to go back, and it replaces opening a new session for it.

**Independent Test**: With a fake agent that supports rewind, after three turns press Edit on the first message, change the text and Send: the agent received a rewind to before that message and then the new text; the files are as at the first checkpoint; the later messages are folded into “Earlier attempt · 6 messages”.

**Acceptance Scenarios**:

1. **Given** Edit message, **When** pressed, **Then** the message becomes an editor in place (`#2c313a`, the message's width), holding its text, quotes, attachments and mentions, with the cursor at the end.
2. **Given** the editor, **When** it renders, **Then** below it a tick “Also restore the code to <time>” (ticked by default) with the hint “<N> files the agent changed after this message go back”, and Cancel and Send on the right; under the editor the line “<N> messages after this one move to an earlier attempt”.
3. **Given** Send, **When** pressed, **Then** the conversation is cut just before this message (US3.4 keeps the cut part), the code goes back to the checkpoint if ticked (US3, same rules), and the new text is sent as a new message, which gets its own checkpoint.
4. **Given** the tick cleared, **When** Send is pressed, **Then** the files stay as they are now and only the conversation is cut.
5. **Given** Esc or Cancel, **When** pressed, **Then** the message goes back to how it was and nothing changes.
6. **Given** an agent that cannot cut its conversation, **When** the toolbar renders, **Then** Edit message is not shown; Fork from here is (US4).
7. **Given** a turn running, **When** the user presses Edit, **Then** the editor opens, and Send first cancels the running turn (as Stop does) before cutting.

---

### User Story 3 - Restore to a checkpoint (Priority: P1)

The agent went the wrong way. The user restores the conversation, the code, or both, to the checkpoint before a message, and can still read what was dropped or undo it.

**Why this priority**: The safety net that lets the user let an agent try things.

**Independent Test**: After three turns, Restore checkpoint on the first message with both ticks: the files equal the first checkpoint, the conversation ends before the first message's reply, a divider “Restored to 16:41 · Undo” is shown, and “Earlier attempt · 6 messages · +109” is folded below it. Undo brings both back.

**Acceptance Scenarios**:

1. **Given** Restore checkpoint, **When** pressed, **Then** a dialog opens (460 wide, `#21252b`, 1 px `#3e4452`, radius 10, padding 16 × 18, gap 12, over a `rgba(15,17,21,0.55)` scrim): the title “Restore to the checkpoint at <time>?” (15, semibold, `#d7dae0`).
2. The dialog has two ticks, both ticked: “Conversation” with “Remove everything after this message. It stays as an earlier attempt.”, and “Code” with the files that will change and their sizes (`payments.rs +38 · orders.rs +13 · refund.rs new`, file names in the code font, added counts in `#98c379`). Ticks are 14 × 14, radius 3, `#61afef` when ticked, `#4b5263` border when not.
3. The warning “Commands the agent ran (installs, migrations, pushes) are not undone.” sits on `#3a3528` in `#e5c07b` (12.5, radius 6) with a `warning` icon. Cancel and the main button close the row; the main button reads “Restore both”, “Restore conversation”, “Restore code”, or is disabled as “Restore” with no tick.
4. **Given** Conversation ticked, **When** restored, **Then** the agent's conversation is cut before this message (a rewind can only cut before a user message), the message's text, quotes, attachments and mentions go back into the composer unsent, and the dropped messages are kept as the Earlier attempt (Clarifications).
5. **Given** Code ticked, **When** restored, **Then** the session's working copy is made equal to the checkpoint: changed files are written back, files created after it are removed, deleted ones are brought back; ignored files are left alone. Before that Coris saves the current state as a checkpoint, so Undo can bring it back.
6. **Given** files edited by hand after the checkpoint (changes not made by the agent's tool calls, `034`), **When** the dialog renders, **Then** they are listed under Code in `#e5c07b` with their own tick, unticked by default: those files are restored only if the user ticks it.
7. **Given** a restore done, **When** the transcript renders, **Then** a divider “Restored to <time> · Undo” marks the cut, and below it the dropped part folds into a row “Earlier attempt · <N> messages · +<lines>” with Fork it. The row opens to show the dropped messages read-only. Undo is offered until the next message is sent; it puts back what was restored (conversation, code, or both).
8. **Given** an agent that cannot cut its conversation, **When** the dialog opens, **Then** only Code is offered (Restore code), as the board's protocol note says.
9. **Given** a turn running, **When** the user restores, **Then** the dialog says the turn will be stopped, and Restore stops it first.

---

### User Story 4 - Fork from here (Priority: P2)

The user wants to try another way without losing this one: they fork the session at a message into a new session on its own branch and worktree, with the same agent continuing the conversation, or another agent starting from a summary.

**Why this priority**: Valuable but needs restore's checkpoints first; the session stays useful without it.

**Independent Test**: Fork from here on the second message with Claude Code and the tick on: a new worktree on `agent/refund-2` holds the files of the second message's checkpoint; the new session sits under the original in Sessions and its agent conversation was forked at that message. Pick Codex instead: the new session's first message carries Coris's summary.

**Acceptance Scenarios**:

1. **Given** Fork from here, **When** pressed, **Then** a dialog like Restore's opens, titled “Fork “<session title>””, with rows (label 64 wide, 12.5, `#9da5b4`; fields 28 high on `#1d1f23`, 1 px `#3e4452`, radius 6): Name (“<title> · fork”, editable), Agent (a segmented choice of the installed agents, the session's agent first and selected), From (“Checkpoint <time> · before any change” for the first message, otherwise “Checkpoint <time> · after “<previous message…>””), Branch (“<branch prefix><name>-<n> · new worktree” in the code font, editable).
2. A tick “Bring the conversation up to here” (ticked) with the hint “<agent> continues the same conversation in the fork.” for the session's agent, or “<agent> starts fresh with a written summary of the conversation.” for another.
3. **Given** Fork session, **When** pressed, **Then** a new branch is created at the checkpoint's state and a new worktree for it (in the worktree location of Settings › General), and a new session starts there with the chosen agent and name.
4. **Given** the same agent and the tick on, **When** the fork starts, **Then** the agent's conversation is forked at that message (`028`'s session cursor), so it continues from there; the new session's transcript shows the messages up to that point.
5. **Given** another agent, or an agent that cannot fork, with the tick on, **When** the user sends the fork's first message, **Then** Coris's summary of the conversation up to that point is sent with it as context; the tick off starts it empty.
6. **Given** a fork, **When** the sidebar renders, **Then** it is listed under the original session, indented, and the original is unchanged.
7. **Given** Fork is reachable, **When** the user looks for it, **Then** it is on every user message with a checkpoint, in the session header's “⋯” menu (“Fork session…”, from the latest checkpoint) and on an Earlier attempt (“Fork it”, from the state the attempt ended in).
8. **Given** a session in a folder that is not a git repository, **When** the toolbar renders, **Then** Fork from here is not shown.

---

### Edge Cases

- The checkpoint's commit was removed by hand (ref deleted, repository pruned): the line shows the plain time; Restore code and Fork are not offered for that message.
- A worktree removed while its session is kept (`014` cleanup): Restore code and Fork from a checkpoint still work (the checkpoints are in the repository); restoring into the missing worktree is not offered.
- Large untracked files: they are part of the checkpoint like any other untracked file; ignored files never are.
- Two sessions working in the same folder: each session's checkpoints are its own; restoring one session's code warns that another session works in the same folder.
- A session with added folders (`085`): checkpoints cover its own working copy only. Restore leaves the added folders as they are, and the dialog says so with their names.
- A branch name already taken when forking: the field shows the clash and Fork session is disabled until it is changed.
- Session deleted: its checkpoints are removed with it. Archived (closed) sessions keep theirs.
- A restore while the editor has unsaved changes to a file being restored: the dialog lists that file with the hand-edited ones; the unsaved buffer is reloaded only if the user ticked it.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Before each message of a chat session in a git repository is sent, Coris MUST save a checkpoint of the session's working copy (tracked and untracked files, not ignored) on a hidden ref of that repository.
- **FR-002**: Saving, restoring and removing checkpoints MUST NOT change the branch, HEAD, the index or the stash, MUST NOT run repository hooks, and MUST NOT send anything to a remote.
- **FR-003**: A failed checkpoint MUST NOT block the message; the user MUST be told.
- **FR-004**: User messages with a checkpoint MUST show “Checkpoint · <time>” and a hover toolbar with Edit message, Restore checkpoint, Fork from here and Copy, each shown only when the session can do it.
- **FR-005**: Edit MUST edit the message in place, cut the conversation before it, optionally restore the code (ticked by default), and send the new text. It MUST be offered only for agents that can cut their conversation; it replaces `028`'s Edit into a new session.
- **FR-006**: Restore MUST ask once, with Conversation and Code ticked; the main button MUST follow the ticks; it MUST warn that commands the agent ran are not undone.
- **FR-007**: Restoring code MUST make the working copy equal to the checkpoint for tracked and untracked files, and MUST first save the current state so it can be undone. Files changed by hand after the checkpoint MUST be asked about separately, unticked by default.
- **FR-008**: The dropped part of a conversation MUST be kept as an Earlier attempt that can be opened read-only and forked; Undo MUST be offered until the next message.
- **FR-009**: Fork MUST create a new branch and worktree at the checkpoint's state and start a new session there with the chosen agent; with the same agent and the tick on, the agent's conversation MUST be forked at that message; otherwise Coris's own summary MUST go with the first message.
- **FR-010**: Anything that needs an agent capability (cutting the conversation, forking it) MUST be hidden when the agent does not offer it, never imitated (`028` FR-018); the code part never needs the agent.
- **FR-011**: A session's checkpoints MUST be deleted when the session is deleted and kept otherwise.

### Key Entities

- **Checkpoint**: the saved state of a session's working copy just before one of its messages; belongs to one session and one message; holds the time and the files' state; lives in the repository, not in Coris's database.
- **Earlier attempt**: the part of a conversation dropped by an edit or a restore: its messages (read-only), the code state it ended in, and, when the agent can fork, the agent's conversation kept aside.
- **Fork**: a session started from a checkpoint of another, with its own branch and worktree, its parent session and the checkpoint it came from.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: After any number of messages, the branch, HEAD, index and stash of the repository are byte-for-byte what they would be without checkpoints.
- **SC-002**: Saving a checkpoint of a working copy of 10,000 files adds under 300 ms before the message is sent when few files changed.
- **SC-003**: A restore followed by Undo leaves every tracked and untracked file as it was before the restore.
- **SC-004**: A fork with the same agent continues the conversation without resending it: the agent receives no transcript from Coris.
- **SC-005**: Window tests show Edit only for agents that can cut their conversation, and Conversation in Restore only for those agents.

## Assumptions

- The Claude Code adapter accepts ACP's `session/rewind` from a client that declares `session.rewind` (0.119.0 and later; plan research R1). `_session/rewind` stays AIR's. An adapter that does not offer it gets no Edit, and Restore offers Code only.
- “Files the agent changed” comes from the agent's edits recorded per session (`034`); anything else changed since the checkpoint counts as by hand.
- Checkpoints are kept in the repository's object store; git's own garbage collection does not remove them while their refs exist.
- The fork's branch name follows Settings › General's branch prefix, as for new sessions.
