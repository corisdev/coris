# Feature Specification: Session saving that never gets in the way

**Feature Branch**: `perf/070-session-saving` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-22

**Status**: Draft

**Input**: User description: "Write this optimization as a new spec": saving sessions rewrites the whole conversation on the interface's thread, and a crash in the middle of a turn loses that turn.

**Design reference**: none. Nothing new is drawn; the one message shown exists already.

## Clarifications

### Session 2026-12-22

- Q: Which of the possible improvements does this spec cover? → A: How sessions are saved. The release build's size, the README's status text, benchmarks for other areas and splitting large files are separate changes.

## The problem

- Each save writes everything a session holds: every message, tool call and output, and the texts kept for review. A small change, such as a new title, costs as much as a whole conversation.
- The text is prepared and written on the thread that draws the window. `027-agent-sessions` accepted this because "saves are small" (its Deviations, "Saving"). Long sessions, sub-agents (`049`), checkpoints (`064`) and several agents on one task (`066`) make that less and less true.
- A session is marked for saving when a turn ends, not while it runs. If Coris crashes twenty minutes into a turn, Coris's copy has nothing of what the agent wrote in it.

## Relation to other specs

- `027-agent-sessions`: replaces its deviation "Saving" (main thread, 800 ms after a change). What is saved, where (FR-008a) and how a restored session reads (FR-005a, User Story 5) stay.
- `028-chat-details`, `030-agent-review`, `064-checkpoints-fork`: the queue, the review, its comments and the earlier attempts stay part of the saved session.
- `029-side-chat`: a side chat is still not saved.
- `036-multi-window`: windows share one state database; each saves only its own workspace's sessions.
- `060-workspace-autosave`: a workspace saved under a new name takes its sessions along.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Work stays smooth with long sessions (Priority: P1)

Three agents work in sessions of several hundred turns. The developer types in the editor, scrolls a chat and switches sessions; nothing stutters when a turn ends.

**Why this priority**: this cost grows with use, so it hits the people who use Coris most.

**Independent Test**: open a workspace with a saved session of about 10 MB, end a turn and rename the session while typing in the editor; measure the time the interface's thread spends on saving.

**Acceptance Scenarios**:

1. **Given** a session of any length, **When** it is saved, **Then** typing, scrolling and switching sessions go on without a visible pause.
2. **Given** a long session, **When** only its title, its state or a flag changes, **Then** its conversation is not written again.
3. **Given** a long session, **When** a turn adds entries or changes the last ones, **Then** the earlier entries are not written again.
4. **Given** several sessions whose turns end together, **When** they are saved, **Then** scenario 1 still holds.

---

### User Story 2 - A crash costs seconds, not the turn (Priority: P1)

The agent has worked for twenty minutes when Coris crashes. The developer starts Coris again and reads what the agent did, up to the last seconds.

**Why this priority**: the transcript explains the changes left in the files; losing it leaves changes without their story.

**Independent Test**: with the fake agent streaming for a minute, kill Coris's process without warning, start it again: the chat holds everything up to a few seconds before the kill.

**Acceptance Scenarios**:

1. **Given** a turn running, **When** the agent writes text, calls tools or changes files, **Then** the session is saved again and again during the turn, not only at its end.
2. **Given** Coris was killed during a turn, **When** it starts again, **Then** the session shows the turn up to at most 5 seconds before the kill, reads "Idle", and the turn is shown as cancelled, as `027` decides for an interrupted turn. Nothing is sent to the agent.
3. **Given** scenario 2, **When** the session is shown, **Then** the changes the agent made before the last save can be reviewed, with Keep and Reject.
4. **Given** Coris was killed while a save was being written, **When** it starts again, **Then** the session opens with its last complete save; no other session is affected.
5. **Given** an agent that waits for the user or is silent, **When** nothing changes in the session, **Then** nothing is written.

---

### User Story 3 - Nothing is lost on the way out (Priority: P1)

The developer quits right after a turn ends, or deletes a session, or saves the workspace under a new name. What they see next time is what they left.

**Why this priority**: saving beside the interface must not weaken what works today.

**Independent Test**: end a turn and quit at once, 50 times: the last message is there on each start.

**Acceptance Scenarios**:

1. **Given** changes not yet written, **When** the user quits, closes the window, opens another workspace or restarts to update, **Then** they are written before the window's sessions go away.
2. **Given** a save under way, **When** the session is deleted, **Then** it stays deleted.
3. **Given** a save under way, **When** the workspace is saved under a new name, **Then** the sessions under the new name hold the newest content.
4. **Given** a save fails (disk full, no permission), **When** it fails, **Then** "Could not save a session: <reason>" shows once, not again at every try, the session goes on in memory, and Coris tries again with the next change and on quitting. After a save that works, a new failure is shown again.

---

### User Story 4 - Existing sessions keep working (Priority: P1)

The developer updates Coris. Every session is there as before.

**Why this priority**: a new way of saving that loses old sessions would be worse than the old one.

**Independent Test**: start this version on a copy of a state database written by v0.1.0-alpha.20 with sessions in every state; compare each chat, review, queue and flag.

**Acceptance Scenarios**:

1. **Given** sessions saved by an earlier Coris, **When** this version starts, **Then** all of them are listed and open with the same content.
2. **Given** many long sessions from an earlier version, **When** the window opens for the first time after the update, **Then** it opens as fast as before; no question is asked.
3. **Given** a session that cannot be read, **When** the workspace opens, **Then** it is reported as today and its data is left untouched; the others open.
4. **Given** the user goes back to an earlier Coris, **When** it opens the database, **Then** it follows the existing rule for a database of a newer version: it opens it for reading only and changes nothing.

### Edge Cases

- An earlier entry changes late (a tool call that ends after others, a sub-agent's block, a kept or rejected hunk): the change is saved, without the entries around it.
- The conversation gets shorter (Clear, a rewind to a checkpoint and its Undo): the saved copy holds exactly what the chat shows; no dropped entry comes back.
- The agent writes one very long message without a pause: it is saved during the message (User Story 2), without slowing the interface.
- The order of the sessions changes: the order is saved without the conversations.
- Two windows save at the same time: both saves succeed.
- A session with no workspace to save under: not saved, as today.
- "Reopen sessions" is off in Settings: sessions are saved as today and not reopened.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The interface's thread MUST NOT write sessions to the disk, wait for such a write or prepare a whole conversation for it, except in the cases of FR-007.
- **FR-002**: The amount written by a save MUST follow what changed since the last one, not the length of the session.
- **FR-003**: While a turn runs, its changes MUST be saved no later than 5 seconds after they happen, and no more often than once per second for each session.
- **FR-004**: Outside a turn, a change MUST be saved within 2 seconds.
- **FR-005**: Each save MUST be complete or have no effect. A session's fields, conversation, review and comments MUST belong to the same moment.
- **FR-006**: Saves and deletions of a session MUST take effect in the order they were made.
- **FR-007**: Quitting, closing a window, switching the workspace, restarting to update and saving the workspace under a new name (including the Untitled one made by adding a folder) MUST wait until pending saves are written or have failed.
- **FR-008**: A failed save MUST be reported as User Story 3, scenario 4 describes, and MUST keep the changes for the next try.
- **FR-009**: Sessions saved by earlier versions MUST load with the same content, and MUST NOT be removed in their old form before the new one is safely written.
- **FR-010**: What is saved MUST stay what `027` FR-008a allows: no credentials, no environment, no protocol log, and only in the state database.
- **FR-011**: What changed and how it is stored MUST be decided in the core crates, with tests: after any series of changes, loading the saved copy gives the same session as saving it whole.
- **FR-012**: `docs/ARCHITECTURE.md` MUST describe where and when sessions are written, and `027`'s deviation "Saving" MUST point to this spec.

### Key Entities

- **Saved session**: as `027`: the session's fields, conversation, review and comments, per workspace. New: its parts can be written separately.
- **Pending change**: a part of a session that differs from its saved copy. Lives in memory until written.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: Saving keeps the interface busy for at most 2 ms at a time with a session of 10 MB, so no frame is lost at 120 Hz.
- **SC-002**: Renaming a session of 10 MB writes less than 100 KB.
- **SC-003**: In 20 kills at random moments of a streaming turn, the restored chat is never more than 5 seconds behind, and every session opens.
- **SC-004**: In 50 quits right after a turn, no message is missing on the next start.
- **SC-005**: Every session of a v0.1.0-alpha.20 database opens with the same content.
- **SC-006**: Quitting with 5 sessions of 10 MB takes no longer than with v0.1.0-alpha.20.
- **SC-007**: A restored session still shows its chat within 200 ms (`027` SC-011).

## Assumptions

- "Crash" means that Coris's process ends without warning. After a power cut, a save already made may be missing if the disk had not kept it; the database still opens.
- The pause was not measured in the app. A rough check with made-up sessions, on Linux, gave a median of 3 ms, 16 ms and 44 ms for the database write alone at 0.6, 3.2 and 9.7 MB; preparing the text comes on top. The first task of the plan is to measure the app itself, before and after.
- Sizes of real sessions are unknown; 10 MB stands for a very long one. If the measurement shows other numbers, SC-001 and SC-002 keep their limits and the sample size changes.
- Users see no new setting, and saved sessions are not limited in size or number.
- How the parts are stored, and whether old sessions are converted at once or when they next change, is left to `plan.md`.
- Loading sessions faster at start, and shrinking the saved data, are out of scope.
