# Feature Specification: Chat details: messages, composer and transcript

**Feature Branch**: `feat/028-chat-details`

**Created**: 2026-12-13

**Status**: Implemented

**Input**: The chat details of `ChatDetails.dc.html` cards 1–7 and 9 (message toolbar and time, the finished turn's header and footer, Edit in a new session, Quote from a selection, long sent messages collapsed, attachments, skills anywhere in the message, sending at once with Retry, the session "⋯" menu) and three cards of `AgentFlow.dc.html`: 1 (queue and steer), 8 (context compacted) and 9 (mentions beyond files). Builds on `027-agent-sessions` (sessions, transcript, composer, commands menu, status line, usage popover, Done flag). Card 8 of `ChatDetails.dc.html` (the status line follows the tool) is already a requirement of `027-agent-sessions` (User Story 2, scenario 7) and is not repeated here.

**Design reference**: `shoaldev/shoal-design` @ `dae88b2` Synced to `dae88b2` on 2026-12-14: `2a56330`, `10401d7` and `dae88b2` change only the shared chrome (no logo or menu labels in the title bar, the running and needs-you counts in the Sessions header, the language server item in the status bar), owned by `003`, `035`, `027` and `019`.

**Screens**: `screens/ChatDetails.dc.html` (cards 1–7, 9); `screens/AgentFlow.dc.html` (cards 1, 8, 9)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Relation to other specs

- `027-agent-sessions`: everything here sits on its sessions, transcript and composer. This spec lifts three of its Out of scope items (mentioning files with `@`, attaching files and images, the composer's "+" menu) and the "No Rename" deviation. Its rules stay: Coris never auto-approves (constitution III), never spends agent tokens on its own behalf (FR-018), shows usage only as the agent reports it (FR-021), and takes commands and skills only from the agent (FR-024).
- The status line of `027-agent-sessions` (User Story 2, scenario 7, and `ChatDetails.dc.html` card 8) is reused as it is; this spec only says when it starts ("Sending…") and adds "Compacting…".
- `069-plan-review`: changes asked for a plan go before the messages already queued.
- `029-side-chat` uses the quote, the selection menu and the turn footer defined here.
- `019-lsp` (symbols, problems), `020-terminal` (terminal output) and `021-source-control-review` (changes) supply the content of some mentions; a mention kind is offered only when its source is available.

## What the agent supports

The Claude Code ACP adapter (`@agentclientprotocol/claude-agent-acp` 0.117.1, per the design changelog of 2026-12-13) advertises `loadSession`, session `list`, `resume`, `fork`, `delete`, `close`, `title`, images and embedded context in prompts, `usage_update` (context used, context size, cost), the model as a config option, token usage on the prompt response, prompt queueing and steering, and compaction reporting. Forking at a chosen point needs session cursors (`session/fork` `cursorId`, unstable in ACP): the agent announces cursors on the session and marks those it can fork at. Rewind of a conversation and archive / unarchive exist only as extensions for another client and are not used.

Every feature below that needs an agent capability is shown only when the session's agent advertises it, and is hidden or disabled (as the scenario says) otherwise; Coris never imitates a capability the agent lacks. Protocol types stay inside the agent crate (constitution V); the logic of queues, quotes, attachments, mentions and exports lives in core crates, and the views render it.

## Clarifications

### Session 2026-12-13

- Q: When is Edit shown on a user message, given that a fork can start before that message only at a fork-capable session cursor the agent announced there? → A: Edit is shown on each user message that has a cursor advertising `capabilities.fork` just before it, and forks with that cursor (`session/fork` `cursorId`, unstable session cursors); with no such cursor Edit is hidden.
- Q: What is sent for an "@ Sessions" mention, given Coris may not ask an agent for a summary and has none of its own? → A: The session's title, the latest compaction summary the agent reported (when there is one) and the last agent reply, all from Coris's saved transcript.
- Q: What does "Archive session" do that "Close session" does not, given the protocol has no archive for Claude Code? → A: Nothing more: in the "⋯" menu it is "Close session" of `027-agent-sessions` under the design's name, with the same behavior (027 User Story 5, scenarios 12–13); the history labels closed sessions "Archived" and offers Unarchive, which brings the session back to the sidebar; the agent's own session is not touched.
- Q: After Clear conversation, what happens to the saved transcript and the agent's old conversation? → A: The part before Clear is kept as an archived session in the history, titled "<title> (before clear)"; the agent's old conversation is closed, never deleted.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Send without waiting, queue and steer (Priority: P1)

The developer presses Send and sees the message in the transcript at once. While the agent works they keep typing: each new message waits in a queue above the composer, or, when it should change what the agent does right now, is sent as a steer.

**Why this priority**: Sending is the most frequent action in the chat. Today a message appears only when the agent takes it and a running turn refuses new ones; both make the chat feel slow and block the user.

**Independent Test**: With the fake agent, send a message: it shows at once at 60% with "Sending…" and turns solid when the agent accepts it. While the turn runs, type two more and press Enter twice: "QUEUED · 2" appears; when the turn ends the first is sent, and after that turn the second.

**Acceptance Scenarios**:

1. **Given** an idle session, **When** the user presses Send (or Enter), **Then** the message enters the transcript at once at 60% opacity with "Sending…" under it, the composer empties, and the status line of `027-agent-sessions` starts at once.
2. **Given** a message "Sending…", **When** the agent accepts the prompt (its first update for the turn or the prompt's response), **Then** the message becomes solid and "Sending…" goes away.
3. **Given** a send that fails (the agent is not connected, the adapter refuses the prompt, the process exits), **When** this happens, **Then** the message stays in place with "Not sent · <reason>" and Retry; Retry sends the same content again (text, quotes, attachments, mentions); the status line stops.
4. **Given** a running turn, **When** the user presses Enter with text in the composer, **Then** the message is added to a "QUEUED · <n>" list above the composer instead of being refused, each row with its text and "After this turn"; the composer's hint reads "Enter queue" and, when the agent supports steering, "Alt Enter steer".
5. **Given** queued messages, **When** a turn ends normally, **Then** the first queued message is sent as in scenario 1 and leaves the queue; exactly one queued message is sent per finished turn.
6. **Given** a queued row, **When** the user acts on it, **Then** they can reorder it (drag), edit its text in place, remove it (×), or, for an agent that supports steering, set it to "Steer: next step".
7. **Given** an agent that supports steering, **When** the user presses Alt Enter during a turn or sets a row to Steer, **Then** the message is sent to the agent while the turn runs, to be taken at its next step, without stopping the turn; it enters the transcript at the point it was sent.
8. **Given** an agent that does not advertise steering, **When** the queue renders, **Then** there is no Steer chip and Alt Enter queues like Enter.
9. **Given** queued messages, **When** the user stops the turn (Esc or Stop), **Then** the queue is kept and paused, with "Resume queue"; nothing is sent until the user presses it. A message the user sends while the queue is paused is sent on its own; the queue stays paused until Resume queue.
10. **Given** a turn that ends failed or is cancelled by the agent, **When** queued messages remain, **Then** the queue pauses as in scenario 9.
11. **Given** the user switches session, **When** they come back, **Then** each session keeps its own queue, as it keeps its draft.

---

### User Story 2 - Read and reuse messages (Priority: P1)

Each message carries its time and a small toolbar to copy it, and the user can edit one of their messages into a new session. A finished turn reads as one unit: a header that says how many steps it took, the reply, and a footer with time, agent, model, cost and duration. Long pasted messages do not flood the transcript.

**Why this priority**: These make a long transcript readable and reusable; the turn footer is also what the side chat (`029-side-chat`) shows.

**Independent Test**: Run a turn with three tool calls; after it ends, the turn starts with "Completed 3 steps in <T> ›" and ends with "<time> · <agent> · <model> · <duration>" (plus the cost when reported). Hover your message: Copy and Edit appear; Copy puts the Markdown on the clipboard and shows a check for 1.5 s.

**Acceptance Scenarios**:

1. **Given** a message, **When** the pointer is over it or keyboard focus is on it, **Then** a toolbar appears under it (right-aligned under the user's message, left-aligned under the agent's) with Copy, and Edit on the user's own messages; buttons 24 × 22, radius 4, on the elevated surface.
2. **Given** Copy, **When** pressed, **Then** the message is put on the clipboard as Markdown and the button shows a check for 1.5 s.
3. **Given** any message, **When** it renders, **Then** its time (hh:mm, local) is next to the toolbar; it is always visible on the last agent message of a turn and on hover elsewhere.
4. **Given** a finished turn with tool calls, **When** it renders, **Then** it starts with "Completed <N> steps in <T> ›", where N is the number of tool calls of the turn and T the turn's duration ("1 min 12 s"); the turn's tool call groups are folded under it and a click shows them.
5. **Given** a finished turn, **When** it renders, **Then** it ends with a footer "<time> · <agent> · <model> · <cost> · <duration>": the time the turn ended, the agent's name, the model the agent reported for the turn, the turn's cost when the agent reports cost (the difference between the reported session cost before and after the turn), and the duration. Parts the agent does not report are left out with their separator.
6. **Given** Edit on one of the user's messages, **When** pressed, **Then** a new session is created by forking the conversation at the session cursor the agent announced just before that message, with the same agent, folder and working directory; it opens selected with that message's text (and its quotes, attachments and mentions) in its composer, not sent. The original session is unchanged.
7. **Given** a user message with no cursor just before it that currently advertises fork (the agent cannot fork, or announces no session cursors, or not at that point), **When** the toolbar renders, **Then** Edit is not shown on that message; Coris never forks at the latest position in its place.
8. **Given** a sent user message longer than 6 lines as drawn (a long line counts as the lines it wraps to), **When** it renders, **Then** it shows its first 2 lines at 55% opacity, "Show <N> more lines", and its last sentence (at most its last 2 lines) at full strength; "Show <N> more lines" and "Show less" sit on the right of the bubble; a click anywhere on the bubble expands it, and "Show less" collapses it again. Agent messages are never collapsed.
9. **Given** the composer is empty and no popup is open, **When** the user presses Up, **Then** the latest message they sent in this session (its text) is put back in the composer with the caret at its end; Up again goes one message further back, Down comes forward, and Down past the latest empties the composer. Once the recalled text is edited the arrows only move the caret; in a text of several lines they walk its lines first and change message only from its first (Up) or last (Down) line. Nothing is sent.

---

### User Story 3 - Quote part of a reply (Priority: P2)

The developer selects a sentence in an agent reply, right-clicks and chooses Quote; it sits above the draft and goes out as a Markdown block quote with the next message.

**Why this priority**: Answering a precise point is common, but the chat is usable without it.

**Independent Test**: Select part of an agent reply, right-click, Quote: a quote with a blue bar and × appears above the draft; send "Use 422 here instead.": the agent receives "> <selection>" followed by the text.

**Acceptance Scenarios**:

1. **Given** a text selection inside one agent reply, **When** the user releases the mouse button after selecting, or right-clicks it, **Then** a one-row toolbar just above the selection's first line offers Ask in a Side Chat (`029-side-chat`, hidden when that spec says so), Quote, and Copy (Ctrl C) (`057` FR-006).
2. **Given** a selection in a user message, a tool call or across several messages, **When** the user releases the mouse button after selecting, or right-clicks, **Then** only Copy is offered; there is no Quote button on any message toolbar. (Opening on release is not in the design, which shows a right-click; added after user feedback.)
3. **Given** Quote, **When** chosen, **Then** the selected text appears above the draft with a blue bar on its left and × to remove it; quoting again stacks another quote under the first.
4. **Given** quotes above the draft, **When** the message is sent, **Then** each quote is sent as a Markdown block quote before the typed text, in the order they were added, and the quotes are cleared; the sent message shows them as block quotes.
5. **Given** quotes and an empty text, **When** the user presses Send, **Then** the quotes are sent alone.

---

### User Story 4 - Attach files and images (Priority: P2)

The developer attaches a log file and a screenshot through the "+" menu, by dropping them on the chat or by pasting an image; they show as chips and thumbnails in the composer and go to the agent with the message.

**Why this priority**: Logs and screenshots are frequent context for a task, and the adapter takes them; it builds on sending (User Story 1).

**Independent Test**: Drop a text file and paste a PNG into the composer of a session whose agent takes images: a chip "ci-log.txt 48 KB" and a 64 × 48 thumbnail appear; send: the agent receives the file's content and the image. With the fake agent set to refuse images, the image chip turns to warning and Send is disabled until it is removed.

**Acceptance Scenarios**:

1. **Given** the composer, **When** it renders, **Then** a "+" button opens a menu with Attach file… (a file picker), Mention (opens the "@" menu of User Story 5) and the agent's commands as in `027-agent-sessions`; the "Commands" button of 027 moves into this menu.
2. **Given** files dragged over the chat, **When** they are over it, **Then** a dashed zone "Drop files to attach" covers the composer; dropping attaches them.
3. **Given** an image on the clipboard, **When** the user pastes (Ctrl V) in the composer, **Then** it is attached as an image; pasted text stays text (except User Story 5, scenario 7).
4. **Given** attachments, **When** they render, **Then** they form the first row of the composer: images as 64 × 48 thumbnails, radius 6, other files as chips with their name and size; each has × to remove it.
5. **Given** an image attached in a session whose agent does not advertise images, **When** it renders, **Then** its chip is in the warning color with "not supported by <agent>", and Send is disabled until it is removed.
6. **Given** a message with attachments, **When** it is sent, **Then** text files go as embedded context when the agent advertises it, otherwise as links to the file; images go as images; the sent message shows the attachments as chips and thumbnails.
7. **Given** a file that cannot be read, or is larger than the limit in Assumptions, **When** the user attaches it, **Then** it is not attached and the reason shows under the composer.

---

### User Story 5 - Mention context with "@" and use skills anywhere (Priority: P2)

The developer types "@" to attach a file, a symbol, another session, the folder's problems, the session's changes, terminal output or a URL, each as a chip; and types "/" anywhere in the message to insert a skill as a purple token.

**Why this priority**: Precise context makes the agent faster and cheaper; skills mid-sentence follow how people write. Both build on sending.

**Independent Test**: Type "Fix @" and pick Problems › "3 in api": a chip appears in the text; send: the agent receives the problems with file, line and message as attached context. Type "then /rev" and press Tab: "/review" becomes a purple token.

**Acceptance Scenarios**:

1. **Given** the composer, **When** the user types "@" at the start or after a space, **Then** a menu opens at the caret, upward, with the kinds Files, Symbols, Sessions, Problems, Changes, Terminal and URL, each with an example of what it attaches; a kind whose source is not available is not listed (Symbols and Problems without a running language server, `019-lsp`; Terminal without a terminal tab in the session's folder; Changes outside a git repository; Sessions when the folder has no other session).
2. **Given** the "@" menu, **When** the user types, **Then** the text filters across all kinds; Tab narrows to the highlighted kind; ↑ ↓ move, Enter picks, Esc closes and leaves the text as typed.
3. **Given** a pick, **When** made, **Then** it becomes a chip in the text at the caret and is sent as attached context with the message: a file with its content; a symbol with its source range; a session as its title, the latest compaction summary its agent reported (when there is one) and its last agent reply, read from Coris's saved transcript without contacting any agent; problems with file, line and message; changes as the diff of the session's working directory against its base branch (a worktree session) or against HEAD (a session in the folder itself); terminal as its last command and output; a URL as a link for the agent to fetch.
4. **Given** an agent that does not advertise embedded context, **When** the "@" menu opens, **Then** only Files, Symbols and URL are offered, sent as links; the other kinds are hidden.
5. **Given** the composer, **When** the user types "/" at the start of the message or after a space anywhere in it, **Then** the skill list of `027-agent-sessions` (FR-024) opens at the caret, upward, filtered as they type; a "/" inside a word or path (as in `src/a`) does not open it.
6. **Given** the skill list, **When** the user presses Enter or Tab, **Then** the skill is inserted as a token in purple (#c678dd) on 15% purple; Enter on a skill that takes no text (no input hint) while the composer holds only its slash word also sends it at once (added after user feedback); Esc leaves the text as typed; a message can hold several tokens, sent as their text ("/review").
7. **Given** text copied from an editor tab of Coris, **When** it is pasted into the composer and the clipboard still holds exactly that text, **Then** it becomes a file-range chip ("orders.rs:40–43") sent as that range of the file, not as pasted text.
8. **Given** chips and tokens, **When** the user moves the caret or deletes, **Then** each chip or token behaves as one character.

---

### User Story 6 - Manage the conversation: rename, copy, export, clear, compact, archive (Priority: P3)

From a "⋯" menu at the end of the session header the developer renames the session, copies or exports the transcript, clears the conversation to start again with an empty context, compacts it when the context fills up, or archives the session.

**Why this priority**: Housekeeping for long sessions; daily use is possible without it.

**Independent Test**: Open "⋯" › Export as Markdown…, save: the file holds every message, quote and tool call line in order. Ctrl L › Clear: the transcript empties and the agent starts again with an empty context in the same working directory.

**Acceptance Scenarios**:

1. **Given** a chat session, **When** its header renders, **Then** a "⋯" button closes it, after the usage button; it opens a menu: Rename… (F2), Copy transcript, Export as Markdown…, separator, Clear conversation… (Ctrl L), Compact conversation, separator, Archive session.
2. **Given** Rename… or F2 with the chat focused, **When** chosen, **Then** the title in the header becomes editable; Enter saves, Esc cancels; a title the user set is kept over later titles from the agent (`027-agent-sessions` FR-023) and is saved.
3. **Given** Copy transcript, **When** chosen, **Then** the whole transcript is put on the clipboard as Markdown in the format of scenario 4.
4. **Given** Export as Markdown…, **When** chosen, **Then** a save dialog opens with the session's title as file name; the file holds the title, agent, folder and date, then each message in order (the user's with its quotes as block quotes and its attachments and mentions by name, the agent's as written), one line per tool call (verb, target, outcome), the plan, permission outcomes and the turn footers; thoughts and diffs are not included.
5. **Given** Clear conversation… or Ctrl L, **When** chosen, **Then** a dialog asks "Clear this conversation? <agent> starts again with an empty context. Files, the branch and the worktree are kept." with Cancel and Clear.
6. **Given** Clear, **When** confirmed, **Then** Coris closes (never deletes) the agent's conversation and opens a new one with the same agent in the same working directory, the transcript is emptied, the review of earlier turns ends (undecided changes count as kept, as in `027-agent-sessions` User Story 3a, scenario 7), the queue is emptied, and the session keeps its title, folder and worktree. Clear is disabled during a turn.
7. **Given** a cleared session, **When** the history lists sessions, **Then** the conversation before Clear is there as an archived session "<title> (before clear)" with its saved transcript, agent, folder and time; it shares the live session's working directory, so it opens read-only from Coris's saved copy (as a restored session, `027-agent-sessions` User Story 5, scenario 7) and offers Copy transcript, Export and Delete session but not Unarchive.
8. **Given** "/clear" typed alone in the composer, **When** sent, **Then** it does what Clear conversation… does, with the same confirmation; it is not sent to the agent.
9. **Given** an agent that offers a compact command for the session, **When** the menu renders, **Then** Compact conversation is shown; it sends that command to the agent as a turn; for an agent that offers none it is not shown.
10. **Given** the agent reports a context size, **When** the context used reaches 85% or more, **Then** the composer and the usage popover show "Context <N>% full" with "Compact now" (when scenario 9 applies); "/compact" in the composer does the same as the menu item.
11. **Given** compaction runs, **When** the agent works on it, **Then** the status line says "Compacting…".
12. **Given** the agent reports a compaction, **When** it arrives, **Then** the transcript shows a divider "Context compacted · <before> → <after> tokens ⌄" at that point (before = the context used the agent reported just before the compaction, after = the first it reported after; left out when either is missing); expanding it shows the summary the agent kept, when it reports one; the messages above the divider stay readable at 70% opacity.
13. **Given** Archive session, **When** chosen, **Then** it does what "Close session" of `027-agent-sessions` (User Story 5, scenario 12) does, under the same conditions (not during a turn): the session leaves the sidebar and stays saved; nothing is sent to the agent.
14. **Given** an archived (closed) session, **When** the history lists it, **Then** its row is labelled "Archived" and offers Unarchive, which brings it back to the sidebar as opening it does (027 User Story 5, scenario 13).

### Edge Cases

- Send while the agent's process is starting: the message waits "Sending…" until it is ready; a start that fails turns it to "Not sent" with the start's reason and Retry.
- A queued message whose session ends, fails or is closed: the queue is kept with the session's draft; a restored session restores neither the queue's sending nor steers in flight, only the rows, paused.
- Editing a queued row while it is being sent: the row being sent can no longer be edited; the edit is refused.
- An attached file changes or disappears before Send: its content is read at Send; a missing file turns its chip to an error and blocks Send until removed.
- An image pasted while the agent's capabilities are not yet known (process starting): the chip is accepted and checked when the agent is ready, then turns to warning if needed.
- A mentioned session with no agent reply yet: only its title (and compaction summary, if any) is sent.
- A mention whose target is gone at Send (deleted file, closed terminal, ended session): its chip turns to an error and Send is blocked until it is removed.
- A selection that spans an agent reply and other entries: Quote takes only the part inside one agent reply; if none, only Copy is offered.
- Copy or export of a transcript with a turn still running: includes what has arrived so far.
- Clearing the same session several times: each Clear adds its own "(before clear)" session, newest first in the history.
- Clear while a permission request waits: Clear is disabled during a turn, so the request must be answered or the turn stopped first.
- "/clear" or "/compact" typed with other text: sent to the agent as typed, not handled by Coris.
- An agent that reports compaction without token counts or a summary: the divider says "Context compacted" alone and does not expand.
- A restored session (`027-agent-sessions` User Story 5, scenario 7): message times, turn headers, footers, quotes, chips and compaction dividers are shown from Coris's saved copy without contacting the agent.

## Requirements *(mandatory)*

### Functional Requirements

**Sending and queue**

- **FR-001**: A message MUST enter the transcript the moment the user sends it, marked as sending until the agent accepts the prompt, and MUST stay in place with its reason and Retry when the send fails; Retry MUST resend exactly the same content.
- **FR-002**: During a turn, a new message MUST be queued, not refused; Coris MUST send one queued message per normally finished turn, in queue order, and MUST pause the queue when the turn is stopped, cancelled or fails.
- **FR-003**: Steer MUST be offered only when the agent advertises steering, and MUST NOT stop the running turn.
- **FR-004**: The queue MUST belong to its session, kept like the draft, and saved with the session.
- **FR-004a**: A message of another session (`089`) in the queue MUST carry an envelope and the sender's name, MUST NOT be editable or become a steer, and MUST be removable. One that came while the session was closed, or whose agent did not start, MUST wait for "Start Turn".

**Messages and turns**

- **FR-004b**: A message of "Fix failing checks" (`074` User Story 5) MUST say "Sent by Fix failing checks · 1 of 3" where the time stands and MUST NOT offer Edit or Fork; it is sent only while the queue and the message box are empty.
- **FR-005**: Every message MUST carry its time; every finished turn MUST show its step count and duration at its start and its footer at its end; model and cost MUST be shown only as the agent reports them (`027-agent-sessions` FR-021).
- **FR-006**: Copy MUST put the message's Markdown on the clipboard. Edit MUST create a new session by forking the agent's conversation at the fork-capable session cursor the agent announced just before the message, and MUST NOT change the original session; it MUST be hidden on any message without such a cursor.
- **FR-007**: User messages longer than 6 lines MUST be collapsed as described in User Story 2, scenario 8; agent messages MUST NOT be collapsed.
- **FR-007a**: Up and Down in the composer MUST recall only the session's own sent messages as described in User Story 2, scenario 9, and MUST NOT send anything.

**Quotes, attachments, mentions, skills**

- **FR-008**: Quote MUST be offered only for a selection inside one agent reply, and quotes MUST be sent as Markdown block quotes before the typed text.
- **FR-009**: Attachments MUST be added only by the user (menu, drop, paste) and sent only with the message they belong to; images MUST be blocked from sending when the agent does not advertise images; file contents MUST be embedded only when the agent advertises embedded context, else sent as links.
- **FR-010**: Each mention kind MUST be offered only when its source is available and the agent can receive it (User Story 5, scenarios 1 and 4); a URL mention MUST be sent as a link, and Coris MUST NOT fetch it.
- **FR-011**: Skill tokens MUST come only from the commands the agent offered for the session (`027-agent-sessions` FR-024) and MUST be sent as their text.
- **FR-012**: Coris MUST NOT add context the user did not attach, mention or quote (`027-agent-sessions` FR-018); a mention reads its source only when the message is sent.

**Session menu**

- **FR-013**: Rename MUST set a title that later agent titles do not replace.
- **FR-014**: Copy transcript and Export as Markdown MUST produce the same Markdown from Coris's own saved transcript, without contacting the agent; export MUST write only where the user chose.
- **FR-015**: Clear MUST ask for confirmation, MUST keep files, branch and worktree, MUST start a new conversation with the same agent in the same working directory, and MUST keep the conversation before Clear as a read-only archived session; it MUST close, never delete, the agent's old conversation; "/clear" alone MUST do the same and MUST NOT reach the agent.
- **FR-016**: Compact MUST be shown only when the agent offers a compact command, and MUST only send that command; "Context N% full" MUST be computed only from the context used and size the agent reports, from 85%; the compaction divider's counts MUST come only from context usage the agent reported around the compaction, and its summary only from the agent.
- **FR-017**: Archive MUST be the "Close session" of `027-agent-sessions` with no other effect and MUST NOT call any agent extension; Unarchive MUST bring the session back to the sidebar; the history MUST label closed sessions "Archived".
- **FR-017a**: "Send to Session…" (`089` User Story 1) MUST be in the "⋯" menu after Export as Markdown…, on a message's toolbar and in the menu of a selection.

**Boundaries**

- **FR-018**: Anything that depends on an agent capability (fork, images, embedded context, steering, compaction, usage) MUST be hidden or disabled when the agent does not advertise it, never imitated by Coris.
- **FR-019**: Protocol types MUST stay inside the agent crate; queue, quote, attachment, mention and export logic MUST live in core crates and be tested there (constitution I, II, V).
- **FR-020**: Colors, sizes and fonts MUST come from the theme; the purple of skill tokens, the opacities (55% collapsed, 60% sending, 70% compacted) and the sizes of User Story 2 and User Story 4 follow the design.

### Key Entities

- **Outgoing message**: text with skill tokens and mention chips, quotes, attachments; state (sending, sent, failed with reason).
- **Queued message**: an outgoing message waiting in a session's queue, with its kind (after this turn, steer) and position; the queue has a paused flag.
- **Quote**: text selected from one agent reply.
- **Attachment**: a file (path, name, size) or an image (bytes, type), with its state (ok, unsupported by the agent, unreadable).
- **Mention**: kind (file, file range, symbol, session, problems, changes, terminal, URL) and its target; resolved to content or a link at Send.
- **Session cursor**: a position in the agent's conversation the agent announced, with whether it can fork there; kept by the agent crate and exposed to core only as "Edit is possible before this message".
- **Turn record**: start and end time, number of tool calls, model and cost as reported, duration.
- **Compaction marker**: position in the transcript, tokens before and after and summary as reported.
- **Session** (from 027) gains: a user-set title flag and the queue; "archived" is 027's closed state, not a new flag. A "(before clear)" session also records that it is read-only, sharing the working directory of the session it was cleared from.

## Out of scope

- Following the agent in the editor, comments on diff lines, Keep / Reject per change in Review diff, drafting commit messages and pull requests, system notifications (`AgentFlow.dc.html` cards 2–7): other specs.
- The status line's text per tool (`ChatDetails.dc.html` card 8): `027-agent-sessions`.
- Rewinding a conversation in place, or "Start Over" in the same session: the adapter offers rewind only as an extension for another client (`_session/rewind`, JetBrains AIR), as with archive.
- Fetching URLs, summarising sessions or anything else that would make Coris spend tokens or reach the network on the user's behalf.
- Dictation; editing a sent message in place.

## Deviations from the design

| Where | Design | Spec | Why |
|---|---|---|---|
| Mentions (`AgentFlow` card 9) | Terminal attaches "last command output" | The last command and its output only once the terminal reports command boundaries; until then the last 200 lines of the terminal's output | `020-terminal` has no shell integration yet (command marks are "Later") |
| Mentions (`AgentFlow` card 9) | Every kind always offered | Kinds without content (Sessions, Problems, Changes, Terminal) hidden when the agent does not advertise embedded context | Coris does not imitate capabilities the agent lacks |
| Mentions (`AgentFlow` card 9) | A session attaches "with its summary" | Its title, the latest compaction summary the agent reported (if any) and its last agent reply | Coris has no summary of its own and may not ask an agent for one (`027` FR-018) |
| Compaction divider (`AgentFlow` card 8) | Token counts before → after | The context used the agent reported just before and after the compaction; left out when missing | ACP's `compaction_update` carries no counts |
| Composer (`027` Commands button) | — | The Commands button moves into the "+" menu | The design's "+" menu (`c31c1b2`) is now built; one entry point |
| Selection menu (`ChatDetails` card 2) | A vertical menu under the selection | One row of buttons just above the selection's first line | User feedback (`057` FR-006): the menu covered the text it was about |
| Queue | Rows reorder by drag; clicking edits in place | A ↑ button reorders; clicking a row's text takes it back into the composer | Simpler; no drag state needed |
| Status line | "Sending…" | Only the user bubble says "Sending…" | One place is enough |
| Edit | Works on any message | Only on messages sent after a reconnect (cursors announced during `session/load` are not kept) | Replay cursors are not reliable |
| User message | Bubble at most 520 px wide, on the right | The bubble fits its text, on the right, at most 85% of the transcript's column; "Show <N> more lines" and "Show less" sit on its right | As in Claude Code for VS Code; decided by the user, 2026-12-16 (`048`) |
| Retry | Resends the entry | A restored failed entry is retried as a new entry | The saved entry has no live state |
| Attachments | Read off the main thread | Files read synchronously at Send (at most 1 MB / 5 MB) | Keeps the code simple; limits bound the cost |
| Collapsed message | Click expands | Only the Show more link expands | Avoids clicks that clash with text selection |
| Edit draft | Quotes and attachments come back | Only the text comes back | Mentions and attachments are not re-created |
| "+" menu | Menu with Mention and commands | The "+" opens the file picker; the Commands button stays | Smaller scope |
| "⋯" menu | Rename inline in the title; F2 and Ctrl L | Rename is an input in the menu; no F2 or Ctrl L bindings | Fewer key contexts |
| "@" menu | Kind rows with Tab to narrow | Item rows under kind headings; Tab picks like Enter | One list is simpler |
| Mention paste | Chip on a copy from the editor | A paste of text equal to an open editor's selection becomes the chip | The editor's Copy is not hooked |
| Context | Counts in the popover | "Context N% full" above the composer and Compact now in the popover | — |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass; queue, quotes, attachments, mentions, export and clear are tested in core crates against the scripted fake agent.
- **SC-002**: A sent message is drawn in the transcript within one frame (16 ms) of Send, whether or not the agent's process is ready.
- **SC-003**: With two queued messages and three turns, exactly one queued message is sent per finished turn, in order, and none after a Stop until Resume queue.
- **SC-004**: With an agent that advertises neither images, embedded context, fork, steering nor compaction, window tests show none of the features that need them enabled.
- **SC-005**: An exported transcript of a 2,000-entry session is written in under 1 second and contains every message in order.
- **SC-006**: After Clear, the agent's next reply shows no knowledge of the earlier conversation (checked with the fake agent), and the session's files, branch and worktree are unchanged.
- **SC-007**: Window tests cover the message toolbar, collapse and expand, Quote from a selection, the attachment warning blocking Send, the "@" and "/" menus with chips and tokens, the queue's rows, and the "⋯" menu with the Clear confirmation.

## Assumptions

- The capabilities listed in "What the agent supports" are read from what each agent advertises when its session opens; a capability the agent stops advertising after an update is treated as absent.
- Attached text files are limited to 1 MB each and images to 5 MB; larger files are refused with the reason. Binary files other than images are sent as links.
- A skill token is sent as plain text ("/review"); whether a skill in the middle of a message is acted on is the agent's decision.
- "Accepted" means the agent's first update for the turn or its response to the prompt, whichever comes first.
- The turn's cost is the difference between the session cost the agent reported before and after the turn; with no report before the turn, the footer leaves cost out.
- Coris recognises text copied from its own editor by remembering the file, range and text of its last copy.
- Sample texts, names, paths and numbers in the screens are illustrative.
