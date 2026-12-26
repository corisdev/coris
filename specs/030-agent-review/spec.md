# Feature Specification: Supervise the agent's work: follow, line comments, per-change decisions

**Feature Branch**: `feat/030-agent-review`

**Created**: 2026-12-13

**Status**: Draft

**Input**: Cards 2 (Follow the agent), 3 (Comment on a line of the diff) and 4 (Keep or reject each change) of the AgentFlow board. Depends on `027-agent-sessions` (sessions, tool calls, the turn status line, the recorded pre-edit text and the review of User Story 3a), `018-editor` (editor tabs), `021-source-control-review` (the diff view of a changed file) and `017-settings-keymap` (bindings). Queued sending of comments during a turn comes from `028-chat-details`.

**Design reference**: `shoaldev/shoal-design` @ `dae88b2` Synced to `dae88b2` on 2026-12-14: `2a56330`, `10401d7` and `dae88b2` change only the shared chrome (no logo or menu labels in the title bar, the running and needs-you counts in the Sessions header, the language server item in the status bar), owned by `003`, `035`, `027` and `019`.

**Screens**: `screens/AgentFlow.dc.html` (cards 2, 3, 4), plus `screens/Main.dc.html` (chat status line, the "N files changed … Show changes · Review diff" bar, editor) and `screens/MenuBar.dc.html` (Session › Follow the Agent, Review Changes)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

The design changelog says AgentFlow is not yet applied to the interactive screens (`Main`, `SourceControl`, Settings); until it is, the board's cards are the reference for these three features.

## Clarifications

- Q: Following opens files in the editor, but editor tabs fill the whole center column (`011-split-view`: the split belongs to the Chat tab; files show across the column), which would hide the chat and the composer that keeps focus. Where does the followed file open? → A: In an editor group to the right of the chat's group (`011-split-view` User Story 4). When the chat's group is the only one, following splits right once to make it; the group stays after following ends.
- Q: The Review diff keys are drawn as Ctrl Y / Ctrl N, but Ctrl N is New Session (`MenuBar.dc.html`) and Ctrl Y is Redo outside macOS; `027-agent-sessions` already chose ⌘Y / ⌘N on macOS and Ctrl Shift Y / Ctrl Shift N on Linux for the editor bar. Which keys does the Review diff use? → A: The same keys as the editor bar of 027, one pair of bindings for both places: Keep ⌘Y (Ctrl Shift Y on Linux), Reject ⌥⌘N (Ctrl Alt N on Linux; 027 moved Reject off ⌘N when ⌘N became New Session, `035`).
- Q: `027-agent-sessions` User Story 3a scenario 7 counts every undecided change as kept when the next turn starts. Does the Review diff then hold only the last turn's changes, or every undecided change of the session? → A: Drop the automatic keep. Changes stay undecided across turns until the user decides, and the Review diff and the chat bar cover the whole session. This replaces `027` User Story 3a scenario 7. Clear Conversation still keeps every undecided change, as before.

### Session 2026-12-22

- The three questions above were answered while planning (`plan.md`).

## Relation to other specs

- `027-agent-sessions` User Story 3a already requires, and has built: writing the agent's edits at once and recording the text from before each edit; Keep / Reject per hunk, per file and per turn; Reject restoring exactly that hunk on disk and in open editors without telling the agent; "no longer applies" when the user edited over the hunk; the editor bar "Agent change K of N" with Keep / Reject. This spec does not restate those rules; it uses them.
- What this spec adds to 027's review (User Story 3):
  - The **Review diff tab** that 027 drew but did not build (027, Deviations: "Review in a diff tab"); it is opened from the "Review diff" link of the chat bar and Session › Review Changes.
  - **Decided changes stay visible** as "Kept" or "Rejected" with **Undo**; undoing a Reject puts the agent's text back. 027 has no undo.
  - **Keep all / Reject all** across the review, not only per turn.
  - **Keyboard**: a focused change, keep and reject keys, Alt ↓ / Alt ↑ to move.
  - The chat's "N files changed" bar **counts only undecided changes**; 027's summary counts everything the turn changed.
  - The chat shows **one bar per session** under the last turn summary with changes, with "Show changes · Review diff"; it replaces 027's inline Review, Keep all and Reject all of each turn summary.
  - Explicitly: neither Keep nor Reject stages or commits.
- `018-editor` decided that every open adds a tab and there is no preview tab. Following adds one preview tab (User Story 1); since 2026-12-23 search results use preview tabs too, one per editor group (`010` US2).
- `021-source-control-review`: line comments also work in its diff view of a changed file, when the file is in a session's worktree (User Story 2).
- `028-chat-details`: comments sent during a turn go to its queue, which is built.
- `069-plan-review`: comments on an agent's plan look and work like the line comments here.
- `027-agent-sessions` User Story 3a scenario 7 (undecided changes count as kept when the next turn starts) is replaced by this spec (third clarification).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Follow the agent in the editor (Priority: P2)

While the agent works, the developer watches the file and line it is reading or editing, without leaving the composer.

**Why this priority**: It makes a running turn easy to watch, but review after the fact (User Story 3) already shows every change.

**Independent Test**: With the fake agent scripted to read `a.rs` at line 10 and then edit `b.rs` at line 4, turn following on and send a message: the editor shows `a.rs` scrolled to line 10, then `b.rs` at line 4, each line marked in the agent color, the bar reads "Following <agent>", and the composer keeps keyboard focus throughout.

**Acceptance Scenarios**:

1. **Given** a running turn, **When** the chat's status line renders (027 User Story 2, scenario 7), **Then** it holds a crosshair button "Follow the agent", drawn in the `agent` color with an `agent` outline while following is on.
2. **Given** a draft in the composer, **When** the user presses Ctrl Enter, **Then** the message is sent and following is turned on for the session; Enter sends without changing following.
3. **Given** following is on and a tool call of the session that reads or edits a file arrives with a file location inside the session's working directory, **When** it starts, **Then** the file opens in the preview tab (or its existing tab is selected when it is already open in a normal tab), scrolls to the location's line, and that line is marked with the `agent` color as a background; an edit without a line goes to the first line its diff changes, a location without either to the top of the file.
4. **Given** following, **When** the editor shows a followed file, **Then** a bar on top of the editor shows the crosshair, "Following <agent>", what the agent does (027's verb, as "Editing"), the file name and line in the code font ("orders.rs:42"), and Stop.
5. **Given** following, **When** the editor opens or scrolls a file, **Then** keyboard focus stays in the composer.
6. **Given** following, **When** the user scrolls, clicks or types in the followed editor, **Then** following pauses: the editor stops moving, and the bar reads "Paused, click to resume"; a click on the bar resumes and jumps to the agent's latest location.
7. **Given** the user types in the preview tab, **When** the first change is made, **Then** the preview tab becomes a normal tab and stays open; the next followed file opens in a new preview tab.
8. **Given** following, **When** the turn ends (completed, stopped or failed), **Then** the bar and the line mark go away and the opened tabs stay; following stays on for the session's next turn.
9. **Given** Stop on the bar, the crosshair pressed again, or Session › Follow the Agent, **When** following is on, **Then** it turns off for the session and the bar goes away.
10. **Given** a new session, **When** it starts, **Then** following is off; the on or off state is saved with the session and restored with it.

---

### User Story 2 - Comment on lines of the agent's diff (Priority: P1)

The developer leaves comments on specific lines while reading the agent's changes and sends them all to the agent as one message.

**Why this priority**: Pointing at a line is the most precise feedback a reviewer can give; it turns review into the next instruction without retyping paths and code.

**Independent Test**: In the Review diff of a fake-agent session, add a comment on line 42 and one on lines 44 to 46, press "Send to <agent>": one user message appears in the chat with both comments, each with its file, line or range and quoted code, and both comments stay greyed on their lines.

**Acceptance Scenarios**:

1. **Given** the Review diff (User Story 3) or the diff view of `021-source-control-review` for a file inside a session's worktree, **When** the pointer is over a line, **Then** a comment button appears in the gutter of that line.
2. **Given** the comment button, **When** the user clicks it, **Then** a comment field opens under the line with Cancel and Comment; Comment adds the text as a draft shown under the line as a card: "You", "line <n>", Edit · Delete, and the text.
3. **Given** the line numbers, **When** the user drags over several of them, **Then** the comment covers that range and its card reads "lines <a>–<b>".
4. **Given** at least one draft, **When** the diff renders, **Then** a bar at its foot reads "<n> comments in <m> files" with Discard and "Send to <agent>"; drafts from every file of that session count, wherever they were written.
5. **Given** Discard, **When** the user presses it, **Then** a confirmation (`013-dialogs`, destructive) asks "Discard <n> comments?"; on confirm every draft of the session is removed.
6. **Given** "Send to <agent>", **When** the session is idle, **Then** one ordinary user message is sent to that session, shown in the chat like any message, holding each comment in file order with the path relative to the working directory, the line or range, the quoted code of those lines and the comment text; the drafts become sent comments and the bar goes away.
7. **Given** a running turn, **When** the user presses "Send to <agent>", **Then** the message joins the queue of `028-chat-details` as any message sent during a turn does.
8. **Given** a sent comment, **When** its file is shown in either diff, **Then** the card stays on its line, greyed, without Edit; it goes away once the text of its lines changes or they leave the diff.
9. **Given** a session, **When** Coris quits and starts again, **Then** its drafts and sent comments are restored with it.

---

### User Story 3 - Keep or reject each change in the Review diff (Priority: P1)

The developer opens one diff of everything the agent changed and decides change by change, by mouse or keyboard, with Undo for a wrong decision.

**Why this priority**: Deciding each change is the core of supervising an agent; 027 offers it only inline in the chat, without undo or keyboard.

**Independent Test**: With a fake-agent session that changed three hunks in two files, open Review diff, Reject the first change (the file on disk loses it), Undo (it comes back), Keep the second with the keep key: the chat bar then counts one change in one file.

**Acceptance Scenarios**:

1. **Given** the chat's bar "<n> files changed +a −r" (027 User Story 2, scenario 6), **When** the user presses "Review diff", or chooses Session › Review Changes, **Then** the Review diff opens as a center tab for that session (selected if already open); the tab is titled "Review · <session title>".
2. **Given** the Review diff, **When** it renders, **Then** its header reads "<n> changes in <m> files", counting undecided changes, with Reject all and Keep all, and each change is a block titled "<file> · @@ <line>,<count>" with Reject and Keep, its removed lines in `danger` and added lines in `success`; a change is one hunk as 027 records it.
3. **Given** Keep on a change, **When** the user presses it, **Then** the change leaves the review: its block collapses to "Kept" with Undo, the file is not touched, and the editor no longer marks the hunk.
4. **Given** Reject on a change, **When** the user presses it, **Then** 027's reject runs for that hunk and the block collapses to "Rejected" with Undo; a hunk that no longer applies stays undecided with 027's message.
5. **Given** Undo on a kept change, **When** pressed, **Then** the change is undecided again.
6. **Given** Undo on a rejected change, **When** pressed, **Then** the agent's text for that hunk is put back on disk and in open editors and the change is undecided again; when the user has edited those lines since, Coris says it no longer applies and changes nothing.
7. **Given** Keep all or Reject all, **When** pressed, **Then** every undecided change of the review is kept or rejected, each with its own Undo.
8. **Given** the Review diff has focus, **When** the user presses Alt ↓ or Alt ↑, **Then** focus moves to the next or previous undecided change and scrolls it into view; the focused change has a `primary` outline.
9. **Given** a focused change, **When** the user presses the keep or the reject key, **Then** that change is kept or rejected and focus moves to the next undecided change.
10. **Given** any decision, **When** it is made, **Then** nothing is staged or committed, and the repository's index is unchanged.
11. **Given** the chat's bar, **When** decisions are made, **Then** its counts and line totals include only undecided changes; once none is left, the bar is hidden.
12. **Given** a Review diff with no undecided change, **When** it renders, **Then** the decided blocks stay with their Undo until the tab is closed.

### Edge Cases

- A tool call whose location is outside the session's working directory, or a file that no longer exists: following skips it and keeps the last file on screen.
- Tool calls arrive faster than the eye can follow: the editor moves at most once every 250 ms and always ends on the latest location.
- The user switches the chat to another session while one session is followed: the editor stops moving; returning to the session resumes following if it is still on.
- Two sessions follow at once in a split: only the session of the focused chat pane moves the editor.
- A comment drafted on a line that the agent later changes: the draft keeps the code it quoted when written and is still sent.
- A comment on a removed line: it quotes the removed text and names the line in the old file ("removed line 43").
- The session that owns the diff has ended or is restored and closed with its agent: "Send to <agent>" reopens the session as sending any message does (027 User Story 5, scenario 8).
- The Changes diff of a folder used by several sessions without worktrees: no comment button; there is no single session to send to.
- Reject all with some hunks that no longer apply: the others are rejected; the rest stay undecided with the message.
- A file rejected whole (created by the agent and deleted on Reject): Undo creates it again with the agent's text.
- The agent writes a file again during the turn after the user decided some of its changes: a change whose lines are the same as before keeps its decision; only new or different changes are undecided.
- Two turns changed the same lines: both changes are listed; rejecting the older one says it no longer applies, and the newer one can be kept or rejected.

## Requirements *(mandatory)*

### Functional Requirements

**Follow**

- **FR-001**: Following MUST be a per-session on/off state, off for a new session, saved and restored with the session, turned on by the status line's crosshair, Ctrl Enter (send and follow) and Session › Follow the Agent, and off by the same toggles or Stop.
- **FR-002**: While following is on and a turn runs, Coris MUST show each file location that the session's read and edit tool calls report, inside the session's working directory, in the editor at its line, marked in the `agent` color, under a bar naming the agent, its action, the file and the line.
- **FR-003**: Following MUST NOT take keyboard focus from the composer, and MUST pause on any scroll, click or typing by the user in the followed editor until the user resumes it.
- **FR-004**: Following MUST use one preview tab that the next followed file replaces; a preview tab the user types in becomes a normal tab.
- **FR-005**: Following MUST use only what the agent already reports in its tool calls; it MUST NOT send anything to the agent or spend tokens (027 FR-018).

**Line comments**

- **FR-006**: The Review diff and the `021` diff view of a file in a session's worktree MUST let the user add, edit and delete draft comments on a line or a range of lines.
- **FR-007**: "Send to <agent>" MUST send every draft of the session as one ordinary user message, visible in the chat, holding for each comment the relative path, the line or range, the quoted code and the text; nothing else is added to it.
- **FR-008**: Drafts and sent comments MUST be kept per session and saved with it; a sent comment MUST be shown greyed on its lines until their text changes.
- The findings of an agent's code review stand in the same diffs beside these comments, told apart by their edge, icon and name (`087`). They are not comments: they are never drafts, and "Send to <agent>" does not send them.

**Per-change decisions**

- **FR-009**: The Review diff MUST list the session's undecided changes, one block per recorded hunk, with Keep and Reject per change and Keep all and Reject all for the whole review.
- **FR-010**: Keep and Reject MUST use 027's review (FR-010 of 027) and MUST be undoable: undoing Keep makes the change undecided; undoing Reject restores the agent's text when the lines are unchanged since the reject, and otherwise changes nothing and says so.
- **FR-011**: Keep, Reject, their Undo, Keep all and Reject all MUST NOT stage, unstage or commit anything.
- **FR-012**: The Review diff MUST support a focused change, Alt ↓ / Alt ↑ to move between undecided changes, and keep and reject keys from the keymap (`017-settings-keymap`) acting on the focused change.
- **FR-013**: The chat's files-changed bar MUST count only undecided changes and MUST be hidden when none is left.

**Boundaries**

- **FR-014**: Colors, sizes and fonts MUST come from `crates/coris_ui/src/theme.rs`; the decision state and comments are owned by the agent crate, the views render them (constitution I), with tests in the same change (constitution II).

### Key Entities

- **Follow state**: per session: on or off, paused or not, the latest location (file, line, action).
- **Change**: one recorded hunk of 027 with its decision: undecided, kept or rejected, and what Undo needs (the agent's text of the hunk).
- **Comment**: session, file, line or range (new or old side), the quoted code, the text, state (draft or sent).

## Out of scope

- Following in sessions run as a terminal (`027` User Story 6): they report no tool calls.
- Threads, replies or resolving comments; the agent answers in the chat.
- Comments on the Git Graph's commit diffs or on files outside a session's working directory.
- Staging from the Review diff; staging stays in Source Control (`021`).
- Queueing and steering messages (`028-chat-details`).

## Deviations from the design

| Where | Design | Spec | Why |
|---|---|---|---|
| Review diff keys (card 4) | Ctrl Y / Ctrl N | ⌘Y / ⌥⌘N on macOS, Ctrl Shift Y / Ctrl Alt N on Linux, the keys of 027's editor bar | Ctrl N is New Session; Ctrl Y is Redo outside macOS |
| Discard (card 3) | Discards at once | Asks first with the destructive dialog | The drafts are the user's typed text |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass; follow, comments and decisions are tested against the scripted fake agent.
- **SC-002**: With following on, the editor shows a reported location within 300 ms of the tool call arriving, and the composer keeps focus in a window test that types into it during a followed turn.
- **SC-003**: A developer reviews a turn of 10 changes with the keyboard alone (move, keep, reject) in under one minute.
- **SC-004**: Reject followed by Undo leaves every file byte for byte as before the Reject, in tests over created, modified and deleted files.
- **SC-005**: Five comments over two files reach the agent as exactly one message, and each names the right file, line and code.
- **SC-006**: No decision changes the git index, checked by a test that compares the index before and after Keep all and Reject all.

## Assumptions

- "The status line" of card 2 is the chat's turn status line of 027 (User Story 2, scenario 7), which exists only while a turn runs; outside a turn following is switched from Session › Follow the Agent or Ctrl Enter.
- File locations come from the tool calls the agent sends (ACP `locations`, a path and optionally a line); agents that report none are not followed, and Coris does not guess locations from output.
- "Ends with the turn" means the bar and the moving editor stop when the turn ends; the session's on or off state carries over to the next turn ("remembered per session").
- Sample files, lines and messages on the board are illustrative.
- The comment button shows in the unified mode of a diff; comments already written show in both modes.
