# Feature Specification: Agent sessions over ACP

**Feature Branch**: `feat/027-agent-sessions` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-12

**Status**: Implemented (the side-by-side check with the real Claude Code and Codex adapters is still to be walked through); design `b0b3d17` built: User Stories 1b and 8 (FR-025 to FR-028), with the deviations noted under each; design `dae88b2` built: User Story 9; the clarifications of 2026-12-17 built: restored sessions read "Idle" (FR-005a) and User Story 10, the cache clock (the check of the cache after a resume with the real Claude Code adapter, T107, is still to be done)

**Input**: Milestone M6 of `docs/ARCHITECTURE.md`: agents over ACP. Real agent sessions in the sessions sidebar and the Chat tab, replacing the sample data of `003-main-shell`: the agent registry (built-in Claude Code and Codex plus user-added agents in settings), starting an agent's ACP adapter as a subprocess on stdio, streaming the agent's messages, thoughts and tool calls into the chat, permission requests answered with Allow once / Allow always / Deny (never auto-approved, constitution III), proposed edits shown as diffs to accept or reject, several sessions running in parallel each bound to one project, a session optionally running in its own git worktree on a new branch, cancelling a turn, and the New session dialog's Part B (`006-new-session` User Story 3) wired to it. Done when Claude Code and Codex run side by side.

**Design reference**: `shoaldev/shoal-design` @ `dae88b2` (counts in the Sessions header `dae88b2`, User Story 9; new session as a draft chat `4b72b43`, Done group and Mark as done `f8046e5`; was `ec65498`, `ab12363`, `33b7fe5`, `4ec2942`, `c31c1b2`, before that `26e4c8c`)

**Screens**: `screens/Main.dc.html` (sessions sidebar, chat, tool calls, permission card, composer); `screens/NewSession.dc.html` (the dialog up to `ec65498`; from `4b72b43` the draft chat of User Story 1b); `screens/Split.dc.html` (two chats side by side); `screens/Dialogs.dc.html` (permission from another session)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Clarifications

### Session 2026-12-12

- Q: Are past sessions restored when Coris starts again? → A: Restored and resumed: listed with their chats; resumed with the agent when it can load a past conversation, otherwise read-only with a new conversation offered (User Story 5, scenarios 7 to 9; FR-008a).
- Q: Do the rules of Settings › Permissions decide requests in this milestone? → A: No; every request asks the user, and applying the rules stays with `015-settings-permissions` Part B (FR-011).

### Session 2026-12-12 (design `4ec2942`: session history and usage)

- Q: Where does the history popover take its sessions from? → A: Coris's own saved sessions always (at once, nothing started), plus the sessions an agent lists with `session/list` when its process is already running; Coris never starts an adapter only to list (User Story 7; FR-020).
- Q: What does "Remove from list" do once there is a history? → A: It is renamed "Delete session" and still deletes the session and its saved chat; a new "Close session" takes a session out of the sidebar and keeps it saved and in the history (User Story 7, scenarios 12 to 14).

### Session 2026-12-12 (after comparing Zed and Athas)

Direction from the user: take whichever of Zed's and Athas's ACP clients does it better, prefer what is faster and lighter, spend no agent tokens Coris does not need, and make the chat look and feel as polished as Claude Code for VS Code.

- Q: Are edits held until Accept, or written and reviewed afterwards? → A: Written when the agent writes them, then reviewed per hunk, per file or per turn with Keep / Reject, as Zed and Athas do; the agent's own permission request, with its diff, still comes before (User Story 3a; FR-010).
- Q: One adapter process per session, or shared? → A: One process per agent, shared by all of that agent's sessions, as Zed does; an idle process is stopped and sessions reconnect on their next message (FR-004, SC-007, SC-010).
- Q: How are built-in adapters found and started? → A: An adapter installed by Coris into its own data folder at a pinned version, else one on the search path, else a pinned `npx` fallback, as Athas does (FR-002, User Story 1 scenario 3).

### Session 2026-12-13 (design `4b72b43`, `f8046e5`, `de6c5d2`: new session as a chat, Done group)

- Q: What replaces the New session dialog? → A: A "New session" tab with an empty chat and pickers on the composer (Folder, Where, Branch, Agent, Run as); the session is created by the first message, and nothing exists on disk before (User Story 1b; FR-025, FR-026). The dialog's rules that still hold (agent found or not, Install, worktree creation, the defaults of Settings › General, the warning for two sessions in one working copy) move to the pickers unchanged.
- Q: What is "Done" now? → A: A flag Coris keeps itself, set by "Mark as done" in the session header; flagged sessions leave their folder group for a collapsed "Done" group at the end of the sidebar (User Story 8; FR-027). The adapter offers no archive that Coris can rely on.
- Q: The sessions sidebar already calls an ended or restored session "Done" (User Story 5, scenarios 4 and 7). Does every such session go to the Done group? → A: No; the group holds only sessions the user marked, and the state of an ended session reads "Ended" so the two words do not clash (the recommendation, taken on 2026-12-14 when User Story 8 was built).
- Q: The status line rule of `ChatDetails.dc.html` card 8 (text replaced on every tool call, rotating verbs only when no tool runs) contradicts User Story 2 scenario 7 (one verb per turn, kept while tools run), which the user asked for. Which wins? → A: Neither as written (user, 2026-12-13, revised the same day): the line never names the tool call, since its group line already does and the two lines repeat each other; it always shows a verb, which changes on every tool call instead of staying for the whole turn. User Story 2 scenario 7 is updated.
- Message actions, the time under a message, the turn header and footer, quotes, attachments, mentions, queueing, the session "⋯" menu and compaction are specified in `028-chat-details`; the side chat in `029-side-chat`; following the agent, line comments and Keep / Reject per change in `030-agent-review`.

### Session 2026-12-14 (design `dae88b2`: counts in the Sessions header)

- Q: Where do "N agents running" and "N needs approval" go now that the title bar loses them? → A: Into the Sessions sidebar header after "SESSIONS": a running count (agent dot and the number) and an orange "N needs you" pill that opens the next waiting session and cycles through several; each hidden at zero (User Story 9). The title bar drops both (`003-main-shell` FR-009).

### Session 2026-12-17 (after comparing Claude Code for VS Code)

- Q: After Coris restarts, every session reads "Ended", which reads as "the agent closed it" or "its cache is gone" (asked by the user after a restart on 2026-12-17). What should a restored session read? → A: "Idle". A chat session that was open with its agent when Coris quit is restored as one whose process the idle stop took (User Story 5, scenario 10): Idle, not connected, continued on its next message. "Ended" is left for sessions the user ended and for terminal sessions, whose program is gone. Claude Code for VS Code brings a conversation back after a reload and has no ended state for it (User Story 5, scenarios 7 and 8; FR-005a; SC-012).
- Q: How does the user know whether the next message still uses the agent's prompt cache? → A: A cache clock beside the context ring, counted by Coris from the end of the session's last turn against the cache window in the agent's definition; nothing is sent to the agent for it. Claude Code for VS Code shows such a clock (User Story 10; FR-029 to FR-031).
- Q: Does Coris continue a turn that a restart interrupted, as Claude Code for VS Code does within an hour? → A: No. It would send a prompt the user did not send (FR-018); the turn is restored as cancelled and the user sends the next message.

## Relation to other specs

This spec is the Part B of several earlier specs, as far as they concern agents, and replaces their sample data with real sessions:

- `003-main-shell`: the sessions sidebar, the Chat tab and the composer.
- `006-new-session`: the whole dialog. Its Part A is not built yet; this spec builds it with real data directly, and answers its two open questions (User Story 1, scenarios 8 and 9). From design `4b72b43` the dialog is replaced by the draft chat of User Story 1b.
- `028-chat-details`, `029-side-chat`, `030-agent-review`: later specs that extend the chat, the composer and the review built here.
- `012-main-window-controls`: User Story 1 (the permission card), the agent selector and the counters (in the title bar up to `b0b3d17`, in the Sessions header from `dae88b2`, User Story 9). Its other stories (language servers, problems, terminal, file tab) stay with that spec.
- `069-plan-review`: replaces the card, the number keys and Enter of User Story 3, and its dialog for sessions not on screen, for plan requests only.
- `011-split-view`: only so far as two chat sessions can be shown side by side; the split itself is that spec's.

Layout, sizes, colors and wording follow those specs and the screens above; this spec adds behavior and only names a size where none of them does.

## Look and feel

Where the screens above do not decide, the chat follows the interaction patterns of Claude Code for VS Code, built with Coris's own tokens and type (no other product's branding or assets):

- Quiet, document-like transcript: the user's message in a soft bubble, the agent's reply as plain Markdown without a frame, generous line height, code blocks with a copy button.
- The agent's turn sits on a timeline (`33b7fe5`): a thin line on the left with a dot per entry (grey for text, green for a finished group of tool calls, red when one failed, a spinner while one runs).
- Consecutive tool calls are one summary line ("Read 2 files, created a file +51 › · 1 failed"), collapsed; open, each call is a compact row (verb, target, result) that opens its output or diff in place; a running group shows its latest action.
- Edits show `+n −m` on the summary line and on their row; their diff opens under the row.
- Reasoning is a single muted "Thought for <n>s" line, collapsed.
- The plan is a checklist that ticks off in place.
- Permission requests appear inline at the bottom of the transcript, with the choices as buttons and as number keys (1, 2, 3), Escape to deny.
- Streaming text grows smoothly with a caret at its end; the view follows the bottom until the user scrolls up.
- While a turn runs, one status line closes the transcript (`ab12363`): a spinner, what the agent does and the elapsed time.
- The composer is one rounded field with its controls inside it; Stop ends a turn, Escape never does (asked by the user 2026-12-14: a stray Esc lost work).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Start a chat session with an agent (Priority: P1)

A developer opens New session, picks Claude Code and a folder, types a task and starts. The agent starts, receives the task, and its reply streams into the Chat tab.

**Why this priority**: Without a real session nothing else in this milestone can be seen or tested. This story alone is a usable product: a chat with one agent in one folder.

**Independent Test**: With Claude Code's ACP adapter reachable, open the dialog, choose "In the folder itself", type "List the files in this folder", press Start session; the session appears selected in the sidebar and the agent's reply streams into the chat.

**Acceptance Scenarios**:

1. **Given** the main window, **When** the user presses "+ New session" or runs "New session" (Ctrl N), **Then** the New session dialog of `006-new-session` opens with the agents of the registry, the folders of the open workspace and the defaults of Settings › General.
2. **Given** the AGENT section, **When** the dialog opens, **Then** each agent card says "Found on this computer", "Will be fetched on first start" (only `npx` found) or "Not installed", decided by looking for its commands on the search path without running them.
3. **Given** an agent marked "Not installed", **When** the user looks at its card, **Then** the card is shown dimmed and cannot be selected, and its line names the command that was not found; a built-in agent's card also offers "Install", which, on the user's click, installs its adapter at the version Coris pins into Coris's data folder with the user's own `npm` and shows the progress; if no agent is found, Start session is disabled and the footer says "No agent found on this computer".
4. **Given** Chat and "In the folder itself", **When** the user presses Start session, **Then** the dialog closes, the session appears selected under its folder in the sidebar with the state "Starting", and the agent's adapter starts in that folder.
5. **Given** a task, **When** the agent is ready, **Then** the task is sent as the first message, shown as the user's message in the chat, and the session state becomes "Running".
6. **Given** an empty task, **When** the user presses Start session, **Then** the session starts and waits for the first message from the composer, in the state "Idle".
7. **Given** a running turn, **When** the agent sends text, **Then** it appears in the chat as it arrives, rendered as Markdown (paragraphs, lists, inline code, code blocks), without waiting for the turn to end.
8. **Given** a running turn, **When** the agent sends its reasoning, **Then** it is shown as a collapsed "Thinking" row that the user can expand; it is never mixed into the reply text.
9. **Given** the agent sends a plan, **When** it arrives or changes, **Then** the chat shows one plan block with each entry and its state (pending, in progress, done), updated in place.
10. **Given** the turn ends, **When** the agent stops, **Then** the session state becomes "Idle" and the composer accepts the next message; sending it starts the next turn in the same session.
11. **Given** the adapter cannot start or exits during start (command missing, adapter crash, agent not logged in), **When** this happens, **Then** the dialog's choice is not lost: the session shows "Failed" with the reason in the chat and the last lines the adapter wrote to its error output, and offers "Retry" and "Open in terminal".
12. **Given** an adapter that is still starting after 20 seconds (for example while `npx` downloads it), **When** the time passes, **Then** the chat shows "Still starting…" with Cancel; Coris does not give up on its own.
13. **Given** a second session with the same agent, **When** it starts, **Then** it uses the agent's running process and is ready without a new process start.
14. **Given** a session, **When** it starts, **Then** its sidebar row and chat header show its title: the first line of the task, or "New session" without one; a session still titled "New session" (or "Untitled session") takes the first line of its first message; once the agent gives the session a title (`session_info_update`), that title replaces Coris's and is saved (FR-023).
15. **Given** the agent offers commands for the session (`available_commands_update`, which carries its slash commands and the skills of the folder it works in), **When** the user types "/" at the start of an empty composer or presses the Commands button, **Then** a menu above the composer lists them, "/<name>" with the agent's input hint and description, filtered as the user types the name (names that start with the text first); ↑ ↓ move the highlight, ⏎ or ⇥ or a click puts "/<name> " in the composer without sending it, Esc closes the menu; ⏎ with nothing listed sends the text as typed. The Commands button shows only once the agent offered commands (FR-024).

---

### User Story 1b - Start a session from a draft chat (Priority: P1)

*Design `4b72b43` (`NewSession.dc.html`); replaces the dialog of User Story 1, scenarios 1 to 4, 6 and 11. Built. The draft lives in the Chat tab while no session is selected (the tab reads "New session", italic, with a hollow dot and a close mark); the Terminal tab stays beside it. The composer has no Attach or mode chip before the session exists, and the folder menu shows each folder's path without a language tag. "Add Agent…" opens Settings. "Folder itself" on another branch switches the working copy with `git switch` when the message is sent, after the folder's trust check; a refused switch keeps the draft with git's message. Every menu opens under the start of the toolbar.*

A developer presses "+", sees an empty chat that asks what the agent should do, sets folder, worktree, branch and agent on the pickers above the composer, and types the first message. The session exists from that message on.

**Why this priority**: It is the new way into every session; the dialog it replaces is gone from the design.

**Independent Test**: In a workspace with two folders, press "+" on the second folder's row, keep "New worktree", type a task and press Enter; the draft row turns into a running session under that folder on a new worktree, and closing a second, untouched draft leaves nothing on disk.

**Acceptance Scenarios**:

1. **Given** the main window, **When** the user presses "+" in the SESSIONS header or runs "New Session" (Ctrl N), **Then** a "New session" tab opens (italic title, hollow dot) with an empty chat: the heading "What should <agent> do in <folder>?", the composer in the middle of the tab, and a row of pickers attached to the top of the composer: Folder, Where, Branch, Agent, Run as. The defaults come from Settings › General as the dialog's did.
2. **Given** a folder row in the sidebar, **When** the pointer is over it, **Then** it shows its own "+", which opens the draft with that folder chosen.
3. **Given** a draft, **When** it is open, **Then** the sidebar shows a "New session · Draft" row under the chosen folder with "<agent> · new worktree" or "<agent> · <branch>" under it, and moves the row when the folder changes; nothing is created on disk and no adapter starts.
4. **Given** the Folder picker, **When** it opens, **Then** it lists "FOLDERS IN THIS WORKSPACE" with a filter box, each folder with its path and language, "No matching folders" when nothing matches, and "Add Folder to Workspace…" at the end; under them "ALSO WORK IN" with the other folders and "Another Folder…" (`085` User Story 4), so the menu opens in a window with one folder too.
5. **Given** the Where picker, **When** it opens, **Then** it offers "New worktree" (a separate copy and branch for this session) and "Folder itself".
6. **Given** the Branch picker with "New worktree", **When** it opens, **Then** it starts with "NEW BRANCH FOR THE WORKTREE" (the proposed name, editable) and lists the branches to pick its base "from"; with "Folder itself" it lists BRANCHES to work on, the default branch first; both lists have a filter box.
7. **Given** the Agent picker, **When** it opens, **Then** it lists the registry's agents with their found state (User Story 1, scenarios 2 and 3); an agent not installed is dimmed and cannot be picked; "Add Agent…" ends the list.
8. **Given** the Run as picker, **When** it opens, **Then** it offers Chat and Terminal; Terminal starts the agent's CLI as User Story 6 does.
9. **Given** the pickers, **When** any of them changes, **Then** one line under the composer says the choice in words: "<agent> in <folder>, as chat, on a new worktree from <base>" or "…, in your working copy on <branch>"; only one picker menu is open at a time.
10. **Given** a draft with a message, **When** the user sends it, **Then** the session is created as User Story 1, scenarios 4 and 5, describe, with the model, the options and the added folders chosen in the draft (`085`), the tab becomes its Chat tab and the draft row its session row.
11. **Given** a draft, **When** the user closes its tab, **Then** the draft is discarded without a question; nothing was created.
12. **Given** the session cannot start (User Story 1, scenario 11), **When** it fails, **Then** the first message and the pickers' choice stay in the session for Retry.

---

### User Story 2 - Follow what the agent does (Priority: P1)

The developer sees each tool call the agent makes, what it touched and how it ended.

**Why this priority**: Reviewing an agent's work is what the product is for; a reply without its tool calls hides what happened.

**Independent Test**: Ask the agent to read a file and run `ls`; two tool call rows appear, each with its kind, its target and its outcome.

**Acceptance Scenarios**:

1. **Given** the agent starts a tool call, **When** it arrives, **Then** it joins its group's summary line on the timeline (`Main.dc.html` @ `33b7fe5`): the kinds of the group's calls in the order they first came, with counts ("Read 2 files, ran a command"), the lines added and removed, and "· <n> failed"; while a call runs the line reads "<Verb>ing <target>…" (with "waiting for your approval" when the session waits) and the dot is a spinner. Opening the line lists each call as a row with its state, its verb (Read, Edit, Create, Delete, Move, Search, Run, Fetch, Think, Tool), and its target path or command, in the order the calls were made.
2. **Given** a tool call's state changes, **When** the update arrives, **Then** its row and its group's line change in place: on the row "◌" while pending or running, "✓" in `success` when completed, "✕" in `danger` and "failed" when failed; the group's dot is green once every call finished, red when one failed.
3. **Given** a tool call that changed a file, **When** it completes, **Then** its row shows the lines added (and removed) and "Open", which opens the file in an editor tab (`018-editor`); a file inside the session's folder or worktree opens there.
4. **Given** a tool call with output or a diff, **When** the user clicks its row, **Then** the output (code font) or the diff (added lines in `success`, removed in `danger`) opens under the row, cut after 200 lines with "… <n> more lines". A picture the tool returns shows under the row instead of the text "[image]", and stays in view while its group is closed (`088` User Story 3).
5. **Given** several consecutive tool calls, **When** they render, **Then** they share one summary line, collapsed by default; text from the agent between them starts a new group, drawn as plain text with a grey dot. Thoughts and the plan (a card of checkboxes) sit on the timeline without a dot; a decided permission request stays on it as its outcome line, a pending one is the card under it.
6. **Given** the files the session changed, **When** the turn ends, **Then** a summary under the last card reads "<n> files changed +<added> −<removed>" with "Show changes", which opens the Changes tab on the session's folder or worktree. Once User Story 3a is built, the summary offers Review, Keep all and Reject all in place of Show changes.
7. **Given** a running turn, **When** neither the agent's text is streaming in nor a permission card waits, **Then** a status line closes the transcript (`Main.dc.html` @ `ab12363`): on the left a spinner and a verb in the manner of Claude Code's spinner ("Percolating…", "Pondering…"), picked at random when the turn starts and changed on every tool call; the line never names the tool call, since its group line already says what runs; right after the verb the elapsed time, counting every second ("45s", "4m 5s", "1h 5m 3s"). Stop ends the turn; the line itself has no stop hint. The line sits right under the last entry and scrolls with the transcript, not pinned above the composer. Under the system's reduce motion setting the spinner stands still. It is gone once the turn ends.

---

### User Story 3 - Decide what the agent may do (Priority: P1)

The agent asks before running a command or writing a file; the developer allows once, allows always, or denies. A request about an edit shows the edit's diff; every edit, asked about or not, can be reviewed afterwards (User Story 3a).

**Why this priority**: Constitution III: agents act only through the user's decisions. Without this the agent either cannot act or acts unchecked.

**Independent Test**: Ask the agent to run `cargo test`; a permission card appears with the command and three choices; Deny makes the agent receive a refusal, and the session continues.

**Acceptance Scenarios**:

1. **Given** the agent asks for permission, **When** the request arrives, **Then** the chat shows the permission card of `012-main-window-controls` with the exact command or the file and its change, and the session state becomes "Needs approval" in the sidebar and the title bar counter.
2. **Given** the card, **When** it renders, **Then** its buttons are the choices the agent offered, labeled Allow once, Allow always (named after what it allows when the agent says, as "Always allow cargo test" in the design) and Deny; Allow once is the primary button. A choice the agent did not offer is not shown.
3. **Given** a request to write or edit a file, **When** the card renders, **Then** it shows the proposed change as a diff (removed lines in `danger`, added lines in `success`, the unified view of `021-source-control-review`), with "Open diff" to see it whole in a diff tab, and the buttons read Accept and Reject instead of Allow once and Deny.
4. **Given** the user decides, **When** they press a button, **Then** the decision goes to that session's agent only, the card shows the outcome ("Allowed once", "Always allowed", "Denied") in place of the buttons, and the session state returns to "Running".
5. **Given** a pending request, **When** the user cancels the turn or the session ends, **Then** the request is answered as cancelled and the card reads "Cancelled".
6. **Given** a request for a session that is not on screen, **When** it arrives, **Then** the session row shows the Approve chip and the dialog "agent permission from another session" of `Dialogs.dc.html` opens, with "Open session", Deny and Allow once. When another dialog is open, the request waits and its dialog opens after that one closes, oldest first, and only if the request still waits for an answer; Enter decides nothing for the first 500 ms (`013-dialogs` FR-011a, FR-013). A request about another session (`089`) opens the dialog with "Open session" only: its card has the text and what it means.
7. **Given** any request, **When** the user has not decided, **Then** it stays pending without a time limit; Coris never answers it on the user's behalf, in this milestone (FR-011).
8. **Given** the keymap's approve and deny keys (`017-settings-keymap`), **When** the chat has a pending request and the composer is empty, **Then** they choose Allow once (or Accept) and Deny (or Reject).

---

### User Story 3a - Review what the agent changed (Priority: P1)

Edits the agent makes are written right away, so the agent can build and test them; the developer then keeps or rejects them, hunk by hunk, file by file or the whole turn.

**Why this priority**: Diff review is half of the milestone's scope. Reviewing after the write lets the agent keep working while the user reads, which is what Zed and Athas found works.

**Independent Test**: Ask the agent to change two files; both are written; Reject one hunk of the first file and Keep the second file; the first file loses only that hunk and the second is unchanged.

**Acceptance Scenarios**:

1. **Given** the agent writes a file through Coris, **When** the write arrives, **Then** it is written at once inside the session's working directory, and the change is recorded against the current turn with the text the file had before.
2. **Given** the agent edits a file with its own tools, **When** the edit's tool call starts and completes, **Then** Coris records the file's text at start and diffs it at completion, so the change is reviewable too.
3. **Given** recorded changes, **When** the turn ends, **Then** the summary under the turn reads "<n> files changed +a −r" with "Review", "Keep all" and "Reject all".
4. **Given** "Review", **When** it opens, **Then** a diff tab lists the turn's files, each with its hunks and Keep / Reject per hunk and per file; an open editor tab of a changed file marks the agent's hunks and offers Keep / Reject in place.
5. **Given** Reject on a hunk, file or turn, **When** the user presses it, **Then** exactly those changes are undone on disk and in open editors, and the session is told nothing (the agent sees the file as it is on its next read).
6. **Given** a file the user edited after the agent did, **When** they reject the agent's hunk, **Then** only that hunk is reverted when it still applies; otherwise Coris says it no longer applies and changes nothing.
7. **Given** changes never kept nor rejected, **When** the next turn starts, **Then** they count as kept; review stays available from each turn's summary until the session ends. *Replaced by `030-agent-review`: changes stay undecided across turns, and the Review diff and the chat's bar cover the whole session.*

---

### User Story 4 - Several agents in parallel, each on its own worktree (Priority: P1)

The developer starts Claude Code on one task and Codex on another in the same repository, each on its own branch and worktree, and both work at once without touching each other's files or the user's working copy.

**Why this priority**: This is the milestone's done-when: Claude Code and Codex run side by side.

**Independent Test**: In a git folder, start Claude Code with "New git worktree" on `agent/a` and Codex on `agent/b`, each asked to create a different file. Both run at once; each file exists only in its own worktree; the folder's working copy is unchanged.

**Acceptance Scenarios**:

1. **Given** "New git worktree", **When** the dialog renders, **Then** the branch field holds a name made of Settings › General "Branch prefix" and a short form of the task (or `session-<n>` when the task is empty), and the base selector holds the repository's default branch, listing its local branches.
2. **Given** a valid new branch name, **When** the user presses Start session, **Then** a worktree is created on that branch from the base, in its own directory under "Worktree location" (named after the folder and the branch), before the agent starts; the agent works in the worktree.
3. **Given** a branch name that exists, is not a valid branch name, or a worktree that cannot be created, **When** the user presses Start session, **Then** the dialog stays open with the reason under the branch field, and nothing is created.
4. **Given** a worktree session, **When** it renders in the sidebar, **Then** its row shows the branch and the "own worktree" chip, as in the design; its tool call paths and "Open" refer to files in the worktree.
5. **Given** two or more sessions running, **When** they work at the same time, **Then** each streams into its own chat, the user can switch between them in the sidebar at any time without interrupting either, and each keeps its own composer draft and scroll position.
6. **Given** two chat sessions, **When** the user opens Split right (`011-split-view`), **Then** each pane shows one session with its own composer and permission cards.
7. **Given** a session in a folder that is not a git repository, **When** the dialog renders, **Then** "New git worktree" is unavailable and "In the folder itself" is selected, as `006-new-session` says.
8. **Given** a worktree session that has ended, **When** the user chooses "Remove worktree" from the session's menu, **Then** Coris asks for confirmation, refuses when the worktree has uncommitted changes (saying so), and otherwise removes the worktree and keeps the branch.
9. **Given** a folder group in the sidebar, **When** the user clicks its header, **Then** it folds to "▸ <folder> <count>" (count in regular weight, as the Done group) and shows only its selected session and those waiting for an approval; a second click opens it again. Folded groups are saved with the workspace layout.

---

### User Story 5 - Stop, resume and end a session (Priority: P2)

The developer stops a turn that goes the wrong way, gives new instructions, and ends sessions they no longer need.

**Why this priority**: Needed for daily use, but the milestone can be shown without it.

**Independent Test**: Start a long task, press Stop; the agent stops within seconds, pending tool calls end as cancelled, and the next message starts a new turn.

**Acceptance Scenarios**:

1. **Given** a running turn, **When** it runs, **Then** the composer's send button becomes Stop; pressing it cancels the turn. Escape does not.
2. **Given** a cancel, **When** the agent confirms, **Then** the session becomes "Idle", running tool calls end as cancelled, pending permission requests read "Cancelled", and the chat shows "Stopped by you".
3. **Given** an agent that does not stop within 10 seconds of a cancel, **When** the time passes, **Then** the turn is ended as cancelled (Coris stops waiting), and the chat offers "End session" in case the agent keeps working.
4. **Given** a session, **When** the user chooses "End session" from its menu in the sidebar, **Then** the session is closed with the agent (its process keeps serving the agent's other sessions, and stops when none is left or when idle), the session stays in the sidebar as "Done" with its chat readable, and its composer is disabled.
5. **Given** an agent process that exits unexpectedly, **When** this happens, **Then** every session of that agent stops its turn, the chat shows the reason and the last lines of the adapter's error output, and the next message (or "Reconnect") starts the process again and continues the conversation when the agent can load it, otherwise offers "Start new conversation"; sessions of other agents are not affected.
6. **Given** Coris quits with sessions running, **When** the user quits, **Then** Coris asks for confirmation naming the number of running sessions in every window (`036-multi-window`), and on confirmation stops every adapter; worktrees and branches stay on disk. Opening another workspace (a folder, a workspace file, a recent one or a clone) with sessions running asks the same way, "Open <workspace>?", and on confirmation saves and stops them; the opened workspace then lists its own sessions as in scenario 7.
7. **Given** Coris starts again with the same workspace, **When** the window opens, **Then** the sessions of that workspace are listed again under their folders, each with its chat as it was when Coris quit; no adapter starts on its own (constitution III). A chat session that was open with its agent when Coris quit (Starting, Idle, Running or Needs approval) reads "Idle" and is not connected, with the row mark and the menu ("End session", "Reconnect") of a session whose process the idle stop took (scenario 10); a session the user had ended reads "Ended", a failed one "Failed", and a terminal session "Ended", since its program is gone (clarified 2026-12-17; before, every restored session read "Ended").
8. **Given** a restored chat session, **When** the user sends a message or presses "Resume" ("Reconnect" on one that reads "Idle"), **Then** the adapter starts in the session's directory and, when the agent can load a past conversation, continues that conversation; when it cannot, the chat says "This agent cannot continue a past conversation" and offers "Start new conversation" in the same directory, with the old transcript kept above.
9. **Given** a restored session whose worktree no longer exists, **When** it renders, **Then** its row says "worktree removed" and it can be read but not resumed.
10. **Given** an agent process with no live turn and no background task (`073`) for 30 minutes and an agent that can load past conversations, **When** the time passes, **Then** Coris stops the process to free memory; its sessions stay Idle and reconnect without a word on their next message.

---

### User Story 6 - Add an agent and run any agent in a terminal (Priority: P3)

The developer adds an agent that is not built in, and runs any agent's own CLI in a terminal tab when its chat does not offer something they need.

**Why this priority**: Extends the product beyond two agents and keeps a fallback when an adapter breaks; the milestone is met without it.

**Independent Test**: Add an agent to the user settings with an ACP command; it appears in New session as found and a chat session with it starts.

**Acceptance Scenarios**:

1. **Given** the user settings, **When** an agent is added under `[agents.<id>]` with a name, an ACP command, a CLI command and environment variables, **Then** it appears in New session after the built-in agents; an entry with the id of a built-in agent overrides that agent's commands.
2. **Given** an agent with only a CLI command, **When** the dialog renders, **Then** Chat is unavailable for it and Terminal is selected.
3. **Given** Terminal in RUN AS, **When** the session starts, **Then** the agent's CLI runs in a new terminal tab (`020-terminal`) in the session's folder or worktree, and the session appears in the sidebar; its state follows the terminal's process (Running until it exits, then Done).
4. **Given** a chat session, **When** the user chooses "Open in terminal" from its menu, **Then** the agent's CLI opens in a terminal tab in the same directory.
5. **Given** an invalid agent entry (no name, neither command), **When** settings load, **Then** it is skipped and the problem is reported where settings errors are reported; the other agents still load.

---

### User Story 7 - Find a past session and see what a session uses (Priority: P3)

The developer reopens an older session from a history list, including one the agent knows from its own CLI, and checks how much of the context window and how many tokens a session has used.

**Why this priority**: Convenience on top of the sidebar; every session is already listed there.

**Independent Test**: With the fake agent running and listing two sessions of the folder, open the history button: the folder's Coris sessions and the agent's two sessions appear newest first; open one of the agent's, it loads with its past messages; open the usage button of a session whose agent reported usage: Context and Usage show the reported numbers.

**Acceptance Scenarios**:

1. **Given** the sessions sidebar, **When** it renders, **Then** its header holds the SESSIONS label and two icon buttons, history and + (New session), in place of the "+ New session" chip.
2. **Given** the history button, **When** the user presses it, **Then** a popover opens under it with the tabs "This folder" and "Workspace", a search field and the sessions newest first, each row with a dot when the session is running (`success`) or waits for approval (`agent`, the approval color), its title, its agent (and its folder on the Workspace tab) and its age ("now", "4m", "1h", "yesterday", "3d", "2w"); the footer explains the tab and that opening resumes the session.
3. **Given** "This folder", **When** it lists, **Then** it holds the sessions of the folder of the selected session (else the first folder of the workspace); "Workspace" holds those of every folder.
4. **Given** an agent whose process runs and that offers `session/list`, **When** the popover opens, **Then** Coris asks that agent for its sessions in each listed folder and adds those Coris does not already have, titled as the agent titles them ("Untitled session" otherwise); agents whose process is not running are not started.
5. **Given** the search field, **When** the user types, **Then** only rows whose title, agent or folder contain the text (case ignored) stay; "No sessions match" when none does.
6. **Given** a row of a Coris session, **When** the user clicks it, **Then** the popover closes and that session is selected, as a click on its sidebar row does.
7. **Given** a row of an agent's session, **When** the user clicks it, **Then** it becomes a Coris session under its folder, selected, and opens with its agent: with `session/load` the agent's replay of the past conversation is shown in the chat; when the agent can only resume, the conversation continues without the past messages; when it can do neither, the chat says so and offers a new conversation (User Story 5, scenario 8).
8. **Given** Escape or a click beside the popover, **When** it is open, **Then** it closes.
9. **Given** a chat session, **When** its header renders, **Then** a usage button (gauge) follows the chips; it opens a popover with ENVIRONMENT (the folder's name and the working directory, and for a worktree the branch with "from <base> · own worktree"), CONTEXT ("About <n> tokens", "of <size> · <p>%" and a bar) and USAGE · THIS SESSION (Input tokens, Output tokens, Cost "reported by <agent>").
10. **Given** an agent that does not report context, tokens or cost, **When** the popover renders, **Then** that section or row is left out; ENVIRONMENT is always shown.
11. **Given** usage the agent reported, **When** the session is saved and restored, **Then** the popover shows the last reported numbers.
12. **Given** a session not in the middle of a turn, **When** the user chooses "Close session" from its menu or the × that shows when the pointer is over its row, **Then** the session is ended with its agent if it was still open, leaves the sidebar, stays saved, and the newest session left in the sidebar is selected; a session with a running turn offers neither.
13. **Given** a closed session, **When** the user opens it from the history, **Then** it comes back to the sidebar, selected; it stays closed across restarts until then.
14. **Given** an ended session, **When** the user chooses "Delete session" (formerly "Remove from list"), **Then** the session and its saved chat are deleted and it is no longer in the history.
15. **Given** the sessions sidebar, **When** it renders, **Then** its foot holds "AGENTS · USAGE" and one row per agent (`Main.dc.html` @ `ec65498`): a dot (`agent` while one of its sessions runs a turn, `success` when installed, `subtle` when not), its name, and either "Not installed" or, when the agent reports quota, a 44-wide meter and the percentage of its tightest limit, blue below 70%, yellow from 70%, red from 90%. An agent that reports no quota (for example one billed by API key) shows no meter.
16. **Given** an agent's row, **When** the user clicks it, **Then** a usage popover opens above the section with one tab per agent, Refresh and Close. PLAN LIMITS lists each meter the agent reports, in its own words, with a bar, "<p>% used" and "Resets in <time>"; IN CORIS · LAST 24 HOURS shows the agent's sessions Coris started in the last day, their input and output tokens and their cost when the agent reports it; the footer says when the limits were last reported. A tab of an agent that is not installed says "<agent> is not installed". Refresh and opening a tab ask a running agent again; no agent is started for it (constitution III). Escape, Close or a click beside it closes the popover.

---

### User Story 8 - Mark a session as done (Priority: P2)

*Design `f8046e5` (`Main.dc.html`). Built. The Done group's fold is not saved with the layout (folded at every start). The button is hidden on a session already in Done. The Done group's rows show the session's state where the design shows its age or "merged into main".*

The developer marks a finished session as done; it leaves its folder group and waits in a collapsed Done group at the end of the sidebar.

**Why this priority**: Keeps the sidebar to the sessions that still need attention; without it the list only grows.

**Independent Test**: Mark one of two sessions as done; it moves into "Done 1" at the end of the list, collapsed; open the group, select it, and its chat is as it was; restart Coris and it is still in Done.

**Acceptance Scenarios**:

1. **Given** a chat session, **When** its header renders, **Then** a "Mark as done" button (double check, 26 × 22) sits before the usage button, titled "Mark as done: moves the session to Done".
2. **Given** a session not in the middle of a turn, **When** the user presses "Mark as done" (or runs "Session: Mark as Done"), **Then** the session leaves its folder group and joins the "Done" group at the end of the session list; its agent session is ended as "End session" does when it was still open.
3. **Given** a session with a running turn, **When** the user marks it as done, **Then** Coris asks first, as "End session" does.
4. **Given** the Done group, **When** it renders, **Then** it is a 26-high row "▸ Done <count>" (600 weight, count in regular weight), collapsed by default; a click opens and closes it, and its rows show the title in `muted` and "<folder> · <agent> · <state>" under it.
5. **Given** a session in Done, **When** the user sends it a message or resumes it, **Then** it returns to its folder group.
6. **Given** the Done flag, **When** Coris restarts, **Then** the flag is kept with the saved session; it is never sent to the agent.


---

### User Story 9 - See what runs and what needs you from the Sessions header (Priority: P2)

*Design `dae88b2` (`Main.dc.html`, the Sessions header). Built. "Needs you" counts sessions with a permission request; questions join once `028-chat-details` adds them. `074` adds sessions whose pull request stopped by itself: "Merge when ready" or "Fix failing checks" went off.*

The developer glances at the Sessions header to see how many agents work and presses "1 needs you" to jump to the session that waits for them.

**Why this priority**: Orientation across sessions; each session row already shows its own state.

**Independent Test**: With two running sessions and one waiting for approval, the header reads "SESSIONS ● 2  1 needs you"; pressing the pill selects the waiting session; with two waiting, pressing it again selects the other; with none, both are gone.

**Acceptance Scenarios**:

1. **Given** running sessions, **When** the Sessions header renders, **Then** after "SESSIONS" (8 px apart) it shows an `agent` dot (7 px) and the number of running sessions in 500 weight, `foreground`, no letter spacing; its tooltip reads "N sessions running: <title>, <title>" ("1 session running: …").
2. **Given** sessions waiting for the user (a permission request, or a question once `028-chat-details` adds them), **When** the header renders, **Then** an "N needs you" pill follows (6 px apart): 18 high, padding 0 × 6, radius 9, `approval-border` border, `agent` text in 500 weight; tooltip "N session needs you: go to it (Ctrl Shift A)" ("sessions need" for several), the key read from the keymap.
3. **Given** the pill, **When** the user presses it or Ctrl Shift A (⌘⇧A on macOS, command "Session: Go to Next Waiting Session"), **Then** the waiting session after the selected one, oldest request first, is selected and its chat shown; with one waiting it is that one; with several, pressing again cycles through them.
4. **Given** no running session or no waiting session, **When** the header renders, **Then** that count is hidden; the history button stays at the right end.
5. **Given** the per-session marks (Approve chip, running dot), **When** the counts show, **Then** the marks stay as they are.

---

### User Story 10 - See whether the prompt cache is still warm (Priority: P3)

*Added 2026-12-17. No design screen yet: built from the context ring's parts (`048-chat-context`) until the design draws it. Built. The cache window is looked up by the agent's id rather than kept in its definition, so it holds when the user's settings replace a built-in's commands.*

The developer sees, before typing, whether the next message will still use the agent's prompt cache, so that a session idle for a minute and one idle for two hours are told apart.

**Why this priority**: After the cache expires the next message sends the whole context again at full price (`040-agent-polish` User Story 6); the session's state alone does not say when that is.

**Independent Test**: With the fake agent served under Claude Code's id (a 60-minute cache window), finish a turn: a clock appears before the context ring, titled "Prompt cache: warm for about 59 min". With the time moved on 56 minutes it is yellow; at 61 minutes it reads "likely expired". Quit and start Coris between two of the checks: the clock reads the same as without the restart.

**Acceptance Scenarios**:

1. **Given** a chat session whose agent's definition names a cache window (Claude Code: 60 minutes) and whose last turn has ended, **When** the composer renders, **Then** a clock icon sits before the context ring, in `muted`, with the tooltip "Prompt cache: warm for about <n> min", where n is the window less the time since the last turn ended, in whole minutes rounded down (below one minute: "less than a minute").
2. **Given** five minutes or less left, **When** it renders, **Then** the clock is in the ring's yellow.
3. **Given** the window has passed, **When** it renders, **Then** the clock is in `subtle` and its tooltip reads "Prompt cache: likely expired. The next message sends the whole context again."
4. **Given** a running turn, **When** the composer renders, **Then** the clock is hidden; it starts again from the full window when the turn ends, however the turn ended.
5. **Given** a session with no finished turn, a terminal session, or an agent whose definition names no cache window (Codex and user-added agents), **When** the composer renders, **Then** there is no clock.
6. **Given** the Context popover (`048-chat-context`), **When** it opens on a session that has a clock, **Then** a row "Cache" under the total and its bar reads "warm for about <n> min" or "likely expired".
7. **Given** Coris quits and starts again, or the agent's process is stopped (idle stop, crash), **When** the session renders, **Then** the clock goes on from the saved end of the last turn; it never starts again from the full window without a turn.
8. **Given** the clock, **When** it runs, **Then** Coris sends nothing to the agent to measure the cache or to keep it warm (FR-018).

### Edge Cases

- The agent sends a message, tool call or plan update for a session that has ended: it is ignored.
- The agent writes something that is not a protocol message on its output: the line is skipped and kept in the ACP log; a session fails only when the connection itself breaks (User Story 5, scenario 5).
- The agent asks Coris to read a file: Coris serves it only from inside the session's folder or worktree, and returns the editor's unsaved text when the file is open with changes; any other path is refused.
- The agent asks Coris to write a file: it is written only inside the session's folder or worktree (anything else is refused), through the open editor buffer when the file is open so unsaved text is never lost silently, and recorded for review (User Story 3a). When the open buffer has unsaved changes, the agent's text is applied to the buffer as one undoable edit and the buffer is saved, as Zed does; the user's unsaved edits are saved with it, and one Undo in the editor takes the agent's edit back.
- Very long replies and tool outputs: the chat stays responsive; it renders only what is on screen.
- Two sessions in the same folder without worktrees: allowed, with a warning in the dialog that they share the working copy.
- The worktree location does not exist: it is created; if it cannot be, Start session reports the reason (User Story 4, scenario 3).
- The agent needs a login: Coris shows the agent's own message and "Open in terminal" so the user logs in with the agent's CLI; Coris never asks for or stores the credential.
- The agent offers modes or models: the composer's mode and model controls list what the agent offers; an agent that offers none hides the model control.
- The model button opens the model menu: the agent's models, each with the line the agent gives it and a tick on the current one; when the agent offers a thought-level option, an Effort row of steps under them, then the agent's speed and model settings as switches and lists (`085` User Story 2); the footer "The list comes from <agent>. This session only." The button shows the model and the effort. Picking a model closes the menu; an effort step keeps it open.
- The mode button (a letter in a ring, the mode's name, ▾) opens the mode menu: "MODE" with "Shift Tab to switch", the agent's modes with an icon, their description and a tick, and the footer "This session only". Shift Tab in the composer switches to the next mode, with or without a draft. A mode that skips permissions is still confirmed once per session.
- Only one composer popup is open at a time; Esc or a click beside it closes it.
- A mode or model chosen in a session that is not open with its agent (restored, idle-stopped, crashed) reopens it without a prompt and reaches the agent once it is open; the menu shows the choice at once. Sessions saved before options had kinds still show their model.
- A folder removed from the workspace while one of its sessions runs: the session keeps running and is listed under "Other" until it ends.

## Requirements *(mandatory)*

### Functional Requirements

**Registry and detection**

- **FR-001**: The agent registry MUST hold the built-in agents (Claude Code, Codex) and the agents of the user settings; user entries override built-in ones with the same id.
- **FR-002**: Whether an agent is installed MUST be decided by looking for its adapter in Coris's data folder and its commands on the search path, without running anything (constitution III). Installing an adapter MUST happen only on the user's click, at a version pinned by Coris. *(Changed by `061`: the click may also install a newer release the user confirmed; the pin is the minimum.)*

**Sessions**

- **FR-003**: A session MUST be bound to one agent, one workspace folder and one working directory (the folder, or a worktree of it) for its whole life. The user can add more folders for it to work in beside its own (`085` User Story 4).
- **FR-004**: All chat sessions of one agent MUST share that agent's adapter process; sessions MUST NOT share conversation state or decisions, and requests from the agent MUST be routed to the session they name. A failing agent process MUST NOT affect sessions of other agents.
- **FR-005**: A session's state MUST be one of Starting, Idle, Running, Needs approval, Done, Failed, and the session rows and the Sessions header counts (User Story 9) MUST follow it within one second.
- **FR-005a**: A restored chat session that was open with its agent when Coris quit MUST read Idle and not connected. Done (shown as "Ended") MUST come only from the user's End session, Mark as done or Close session, or from a terminal session whose program exited or was not restored.
- **FR-006**: Messages, thoughts, plans and tool calls MUST appear in the chat as they arrive, in order.
- **FR-007**: The user MUST be able to cancel a running turn and to end a session at any time. Ending a session MUST NOT end other sessions of the same agent.
- **FR-008**: Quitting Coris, or opening another workspace, MUST stop every adapter it started, after confirmation when any session is running; the sessions of one workspace MUST NOT be listed in or saved under another.
- **FR-008a**: Sessions and their conversations MUST be saved per workspace with the session state of `docs/ARCHITECTURE.md` (not in the workspace file), restored on the next start without starting any agent, and resumed only by the user's action; the saved conversation MUST NOT contain credentials or environment values.

**Permissions and edits**

- **FR-009**: Every permission request MUST be shown to the user with the exact command or change and answered only by the user's choice among the options the agent offered, or as cancelled when the turn or session ends (constitution III).
- **FR-010**: File writes requested by an agent MUST stay inside the session's working directory or a folder the user added to the session (`085`) and MUST be recorded with the previous text so that each hunk, file and turn can be kept or rejected afterwards (User Story 3a); a permission request that carries a diff MUST show it before the user decides.
- **FR-011**: In this milestone every permission request MUST ask the user; the standing rules of Settings › Permissions (`015-settings-permissions`) do not decide requests yet, and the composer's permission mode is the agent's own mode. "Allow always" is the agent's own option and lasts as the agent decides; adding a command rule from it belongs to `015-settings-permissions` Part B.
- **FR-012**: File reads requested by an agent MUST stay inside the session's working directory or a folder the user added to the session (`085`).

**Worktrees**

- **FR-013**: A worktree session MUST create its branch and worktree before the agent starts, MUST NOT change the folder's own working copy or current branch, and MUST NOT leave a branch or worktree behind when creation fails halfway.
- **FR-014**: Removing a worktree MUST keep its branch and MUST refuse when the worktree has uncommitted changes.

**Boundaries**

- **FR-015**: Coris MUST NOT ask for, store, log or send any credential of an agent (constitution IV); environment variables from an agent entry are passed to its process and never shown in logs.
- **FR-016**: Protocol types MUST stay inside the agent crate (constitution V); the interface works with Coris's own session, message, tool call and permission types.
- **FR-017**: Colors, sizes and fonts MUST come from `crates/coris_ui/src/theme.rs`. The agent sample data in `crates/coris_ui/src/sample.rs` that real sessions replace MUST be removed, except where window tests still need it.
- **FR-018**: Coris MUST NOT spend agent tokens on its own behalf: no extra prompts for titles, branch names or summaries, no context attached to a prompt beyond what the user typed or attached, and no replay of past messages to the agent; restored chats are shown from Coris's own saved copy. A message that an agent sends to another session (`089`) starts a turn there only after the user allowed it, once or for those two sessions; the user's own "Send to Session…" sends nothing. A split of work (`090`) sends the prompts that its card showed when the user pressed Start, one to each part, and later one message with the results of the parts to the session that proposed it: at most once by itself, or when the user presses "Send Results Now". The one other exception is "Fix failing checks" (`074` User Story 5): off until the user turns it on for one pull request, and three messages at most.
- **FR-019**: The chat MUST follow the Look and feel section where the screens do not decide.

**History and usage**

- **FR-020**: The history MUST list Coris's saved sessions without contacting an agent, and MAY add sessions an agent lists with `session/list` only from a process that is already running, asking again when a process becomes ready while the history is open; opening the history MUST NOT start an adapter (constitution III).
- **FR-021**: Usage MUST be shown as the agent reports it (`usage_update` for the context window and cost, the prompt response's usage for tokens) and MUST NOT be estimated by Coris; what is not reported is not shown.
- **FR-023**: A session's title MUST be the agent's title when it gives one, else the first line of the task or of the first message, else "New session"; Coris MUST NOT prompt the agent for a title (FR-018).
- **FR-024**: The composer's commands MUST be the ones the agent offered for the session, shown as the agent describes them; Coris MUST NOT read the folder's skill files itself, and picking a command only edits the composer. A new session's draft, whose agent does not run until the first message (FR-025), lists the commands the same agent last offered in a session of the same folder (none known: a slash opens nothing); its menu works as the composer's, with the footer "Commands and skills <agent> offered in this folder last." (clarified 2026-12-14: the draft's placeholder promised "/ for a skill").
- **FR-022**: Plan limits MUST come only from the agent over ACP's `quota` capability (`quota/status` and `quota/status_update`), shown as the agent reports them; Coris MUST NOT read an agent's account or credentials to get them, and MUST NOT start an agent to refresh them. The account itself is shown only as the agent reports it over ACP (`085` User Story 3).

- **FR-025**: A new session MUST start as a draft chat; nothing MUST be created on disk and no adapter started until the first message is sent (User Story 1b).
- **FR-026**: The draft's pickers MUST offer the same choices, defaults and checks as the dialog they replace (agents found without running them, worktree or folder itself, base branch, Chat or Terminal); the line under the composer MUST describe the current choice.
- **FR-027**: The Done flag MUST be kept by Coris with the saved session and MUST NOT depend on the agent; marking a session done MUST end it with its agent as "End session" does.
- **FR-028**: The sessions sidebar MUST list Done sessions only in the Done group, collapsed by default, after every folder group.
- **FR-028a**: A folded folder group MUST still show its selected session and every session waiting for an approval (User Story 4, scenario 9).

**Cache clock**

- **FR-029**: The cache clock MUST be computed only from the time the session's last turn ended, as Coris recorded it, and the cache window in the agent's definition; Coris MUST NOT send any request to measure the cache or to keep it warm (FR-018). Its wording MUST say it is an estimate ("about", "likely"), since no agent reports when its cache expires; it is a time Coris measured, not usage, so FR-021 holds.
- **FR-030**: The time the last turn ended MUST be saved with the session and restored with it.
- **FR-031**: A session whose agent's definition names no cache window MUST show no clock.

### Key Entities

- **Agent**: id, name, ACP command, CLI command, environment, installed state (`docs/ARCHITECTURE.md`, Agents); for a built-in agent whose cache window is known, that window (User Story 10).
- **Session**: id, agent, folder, working directory (folder or worktree with branch and base), run mode (chat, terminal), title (the agent's title, else the first line of the task or of the first message, else "New session"), the commands the agent offers, state, created time, the time its last turn ended (User Story 10), files changed.
- **Conversation entry**: one of user message, agent message, thought, plan, tool call, permission request, notice (stopped, failed, login needed), in arrival order.
- **Tool call**: id, kind, title, target paths or command, state (pending, running, completed, failed, cancelled), output, diffs.
- **Permission request**: the tool call it is about, the options the agent offered, state (pending, decided with the chosen option, cancelled).
- **Saved session**: the session's fields, its conversation entries and the agent's own conversation id when it gave one, kept per workspace; from User Story 8 also the Done flag.
- **Draft session**: folder, where (worktree or folder itself), branch or base, agent, run mode and the unsent text; held in memory only, never saved.
- **Worktree**: folder, path, branch, base branch, created by which session.

## Out of scope

- Mentioning files with `@` and attaching files or images in the composer (now `028-chat-details`); dictation.
- Applying the rules of Settings › Permissions to requests, and adding rules from "Always allow" (FR-011; `015-settings-permissions` Part B).
- Notifications when Coris is in the background (`014-settings-general`); the in-app dialog of User Story 3, scenario 6 is in scope.
- Removing a worktree automatically after its branch is merged ("Remove worktree after merge", `014-settings-general`).
- Agents' own terminals requested over the protocol (Zed and Athas offer them): an agent runs its commands itself and reports their output in its tool calls; lending it a Coris terminal is a later spec.
- Undoing a permission decision: the protocol cannot take a decision back.
- Model and effort settings beyond what the agent offers.
- Usage limits and quotas across sessions; the usage popover shows one session's own report.
- A cache window for user-added agents in the settings, and checking the clock against the cached tokens an agent reports (User Story 10).
- Continuing a turn that a restart interrupted (Clarifications 2026-12-17).
- The `006-new-session` Part A as a separate step: the dialog is built once, with real data.

## Deviations from the design

| Where | Design | Built | Why |
|---|---|---|---|
| Test fake | `Channel::duplex` in process | The in-process fake speaks over line pipes (`Lines`) | Same JSON-RPC path as the real process; no extra API surface |
| Driver | Open and prompt as one step | `open_after` queues the prompt after the open or resume | Avoids a race when the process is still starting |
| Settings | Errors as a separate list | `agents()` errors are reported through Layer notes | Reuses the existing banner path |
| Saved session | Transcript only | `SavedSession` also holds the review store | Keep and Reject still work after a restart |
| Events | As in data-model | `Notice::TurnEnded`, `SessionEvent::Connected` and `TurnStarted` added | The UI needs them for the turn summary and the elapsed timer |
| Review | Review in a diff tab | Kept or rejected inline in the chat's turn summary, per hunk, file or turn | The diff tab for `Proposed` changes was not wired; inline covers the same choices. `030-agent-review` builds the tab (the Review diff) |
| Show full diff | Opens a diff tab | The diff opens under the tool call's row (`33b7fe5`) | Same reason |
| ACP log | A tab | A dialog with the redacted log | Smaller change; the log is read rarely |
| Saving | Written in the background | Written on the main thread after an 800 ms debounce | Saves are small; SQLite access stays on one thread. Replaced by `070-session-saving`: only what changed, written in the background |
| Row menu | Rename | No Rename | Not needed for the done-when; left for later |
| Row (`4ec2942`) | No close button | A × over the row's top right on hover, and "Close session" in the menu | Asked for by the user; the design has no way to take a session out of the sidebar without deleting it |
| Editor | Keep / Reject next to each agent hunk, ⌘Y / ⌘N | Agent hunks are marked in the gutter and tinted; one bar above the text, "Agent change K of N" with Keep ⌘Y and Reject ⌥⌘N, acts on the hunk at or after the cursor. On Linux the keys are Ctrl+Shift+Y / Ctrl+Alt+N | One bar instead of buttons on each hunk; Ctrl+Y is Redo outside macOS; ⌘N / Ctrl N belong to New Session (`035` R4) |
| Split view | Sessions bound to split panes (T053) | Built with `011-split-view`: the focused pane is the selected session; a terminal session's pane shows its terminal | — |
| Idle stop | Only agents that can load | Idle processes stop after 30 min whatever the agent supports | Resume falls back to a new conversation with a notice |
| Permission card | "Claude Code wants to run a command" | Title "<agent> wants to run a command" / "<agent> wants to edit a file" with the command or the path relative to the session's folder; other kinds keep the agent's title | As the design; the edit's diff is in the tool card just above |
| New session dialog | 600 wide | 560 wide (`NEW_SESSION_WIDTH`); its height follows the content and the worktree row reads "Branch … from <base> ▾" | Width chosen in T005; base is cycled by click, not a list |
| Agents in the sidebar (`ec65498`) | "+ Add" next to AGENTS · USAGE | No "+ Add" | Agents are added in the user settings (US6); there is no Settings page to open yet |
| Agent usage (`ec65498`) | Plan name ("Subscription") on PLAN LIMITS | Left out | ACP's quota reports no plan name |
| Agent usage (`ec65498`) | "Resets Mon 09:00", "In Coris · today" | Always relative ("Resets in 4 d 12 h"), and "In Coris · last 24 hours" | Coris has no time zone data; a local clock would need a new dependency |
| Agent usage (`ec65498`) | Limits named "Current session", "Weekly · Fable" | Named as the agent reports them, after their pool's name when there are several pools ("Plan usage · 5-hour limit", "Fable weekly") | The design's rule: show limits in the agent's own terms |
| Agent usage (`ec65498`) | Limits shown at any time | Only after the agent ran in this Coris session; the last snapshot stays until Coris quits | Quota comes over ACP from a running agent, which Coris does not start on its own |
| Shots (T076) | — | `shot` gained `chat`, `chat=review` and `new-session`, served by `coris-fake-agent`; compared with `Main.dc.html` and `NewSession.dc.html` | The choice hints, the close button, "1 agent running" and "1 line" were fixed after the comparison |
| Checks | T075 walkthrough | Walked through by the user with Claude Code; Codex side by side and the SC-003–006 / SC-010 measurements not recorded | Codex is not installed on the reference machine. §1 gates and the fake-agent paths of §2–§4 are covered by the window and process tests |
| Composer "+" menu (`c31c1b2`) | "+" opens Attach file, Mention file, Browse the web | No "+"; the Commands button opens the agent's commands (US1.15) | Attaching and mentioning files are out of scope for this milestone (Out of scope); a later spec |
| Commands menu | No screen (only the Commands button in `c31c1b2`) | A popup like the mode menu, 440 wide, above the whole composer so the text stays in view: "COMMANDS", rows "/<name>" with the hint and the description, scrolling past 340, footer "Commands and skills from <agent>. This session only." | Built from the composer popups' parts until the design draws it |
| Status line (`ab12363`) | Pinned above the composer; elapsed time on the right with "Esc to interrupt" | Right under the last entry, scrolling with the transcript; the elapsed time with its seconds right after the verb; no stop hint | Asked by the user: the line belongs to the text it reports on, and Stop already stops the turn |
| Esc in the composer | Stops a running turn, as in Claude Code | Never stops a turn; only Stop does. Esc still closes a popup and denies a waiting permission | Asked by the user 2026-12-14: a stray Esc interrupted work |
| Model menu (`c31c1b2`) | Effort slider and an Ultracode switch | Effort only when the agent offers a thought-level option; Ultracode and the like only as the options the agent reports (`085`) | Coris shows only what the agent offers over ACP |
| Timeline (`33b7fe5`) | A run's result on the group line ("3 passed", "exit 101") | The line count, or "failed" | ACP reports no exit code or test summary; Coris does not parse output |
| Timeline (`33b7fe5`) | Plan item in progress drawn like a pending one | Its checkbox has an `agent`-colored border | Shows which item the agent is on |
| Timeline (`33b7fe5`) | Permission card removed once decided | The outcome line ("Run ls · Allowed once") stays on the timeline | The decision stays visible in the transcript |
| Usage popover (`4ec2942`) | Context bar split into Tool results and Messages | One bar segment for the whole context | ACP's `usage_update` reports only the tokens in use and the window size; the split is not reported, so it is left out as the changelog allows |
| Usage popover (`4ec2942`) | Branch row for every session | Branch row only for worktree sessions | A session in the folder itself has no branch or base of its own |
| Shots | — | `shot … chat=history` and `chat=usage` (the latter with the design's sample usage, as the fake reports none there); compared with `Main.dc.html` @ `4ec2942` | |
| History (`4ec2942`) | Age of last activity | Age since the session was created (Coris sessions) or the agent's last activity (listed ones) | Coris keeps no last-activity time for its sessions |
| Status line (`ab12363`) | Last item inside the scrolling transcript | Pinned under the transcript, above the composer, in the transcript's column | The transcript is a virtualised list of entries; at the bottom it looks the same |
| Status line (`ab12363`) | Hidden while agent text is streaming in | Shown under the last entry for the whole running turn, also while the agent's text streams in | As in Claude Code for VS Code; decided by the user, 2026-12-16 |
| Cache clock (User Story 10) | No screen | A 15 px clock icon in a 28 × 28 box before the context ring (`muted`, `warning` in the last five minutes, `subtle` once expired) and a row "Cache" under the bar of the Context popover | Asked by the user 2026-12-17, after Claude Code for VS Code; drawn from the ring's parts until the design draws it |
| Mode menu (`c31c1b2`) | "· workspace default" on one mode, a dot on the button when it differs, "Defaults in Settings" link | None of the three | Workspace defaults for modes belong to `015-settings-permissions`; there is no Settings window to link to yet |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass; the agent crate's behavior is tested against a scripted fake agent, without network access or a real agent.
- **SC-002**: Done-when of M6: Claude Code and Codex run at the same time on two worktrees of one repository, each completes a task that creates a file, and each file exists only in its own worktree while the folder's working copy is unchanged.
- **SC-003**: The first text of a reply appears in the chat within 1 second of the agent sending it, and scrolling a chat of 2,000 entries keeps every frame under 16 ms on the reference machine (Apple M-series, 1440×900).
- **SC-004**: A permission decision reaches the agent within 1 second of the click, and in a test session no tool call that needed permission runs without a decision.
- **SC-005**: Stop ends a turn of a well-behaved agent within 5 seconds.
- **SC-006**: A user starts a worktree session from the dialog in under 30 seconds.
- **SC-007**: Killing one agent's adapter process leaves every session of other agents running and responsive, and the killed agent's sessions continue on their next message.
- **SC-008**: Window tests show the dialog's choices and errors, a streamed reply, a tool call changing state, the three outcomes of a permission card, switching sessions with their drafts kept, and Stop, all driven by the fake agent.
- **SC-009**: After quitting and starting again, every session of the workspace is listed with its full chat, and a session of an agent that can load past conversations continues it on the first message.
- **SC-010**: Four sessions of the same agent run on one adapter process; Coris itself adds less than 50 MB of memory for them beyond that process.
- **SC-011**: Opening a restored session shows its full chat within 200 ms without contacting the agent.
- **SC-012**: After quitting and starting again, no chat session that was open when Coris quit reads "Ended".
- **SC-013**: The cache clock reads the same before and after a restart, to the minute, and the ACP log shows no request sent for it.

## Assumptions

- The built-in agents are reached through their published ACP adapters, as `coris_agent::builtin_agents` names them, at versions Coris pins; Node and `npm` are the user's to install, and "Not installed" says what is missing.
- For Claude Code, Coris starts the adapter with `ANTHROPIC_API_KEY` set empty, as Zed does, so the login of the user's `claude` CLI is used rather than a key that happens to be in the environment; an agent entry in the user settings can set it back.
- An agent's login is done in its own CLI before or during use; Coris passes the user's environment to the adapter so the CLI's stored login is found.
- Each session's default mode and model are what the agent reports as current; the composer changes them only for that session.
- Claude Code keeps its prompt cache for 60 minutes after a request on a subscription login; it can be shorter (5 minutes on usage overage), and Coris cannot tell which applies, hence "about". Whether a conversation continued in a new adapter process (after a restart or the idle stop) still uses the cache inside the window is not verified; check it on the first build against the cached tokens reported at the end of the first turn after a resume, and if it does not, the clock MUST read "likely expired" once the session is not connected.
- A new worktree's branch has no Vietnamese accents ("Sửa lỗi" gives `sua-loi`), whether suggested, typed or made by a fork. Branch names are suggested from the task in lower-case kebab-case, at most 40 characters after the prefix, made unique with a number when taken.
- Worktree directories are named `<folder>-<branch with / replaced by ->` under the worktree location.
- Sample session titles, branches and texts in the design are illustrative.
- The design reference is the current `shoal-design` HEAD; the screens listed have not changed for chat and sessions since the specs that first described them.
