---

description: "Task list for chat details: messages, composer and transcript"
---

# Tasks: Chat details: messages, composer and transcript

**Input**: Design documents from `specs/028-chat-details/`

**Prerequisites**: plan.md, spec.md, research.md (R1–R14), data-model.md, contracts/core-api.md, contracts/ui.md, quickstart.md

**Tests**: Required, because constitution II requires a test for every core behaviour.
- Pure logic gets unit tests next to the code.
- The driver is tested against the in-process scripted fake agent, in `crates/coris_agent/src/driver/tests.rs`.
- Window tests (`#[gpui_kit::test]`) run in `crates/coris_ui` with the in-process fake.
- No test uses the network or a real agent.

**Organization**: one phase per user story of spec.md, in priority order: US1, US2 (P1), US3, US4, US5 (P2), US6 (P3).
- Signatures are in [contracts/core-api.md](./contracts/core-api.md).
- Texts, sizes and keys are in [contracts/ui.md](./contracts/ui.md).
- Types and rules are in [data-model.md](./data-model.md).
- Decisions are in [research.md](./research.md).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1–US6 from spec.md

## Starting state

The work starts from `feat/028-chat-details`, branched from `main` after `027-agent-sessions` and `015-settings-permissions`.

**`coris_agent`**
- `Entry::User { text }` is text only (`conversation.rs`). `Entry::TurnEnd { at }` carries no record.
- The echo of the user's prompt (`Update::UserChunk`) is dropped.
- `AgentProcess::prompt(&SessionId, String)` (`driver.rs`) drops a prompt unless the session is Idle, except for one `queued_prompt` while Starting.
- `Conn::prompt` (`acp.rs`) sends a single text block.
- `AgentInfo` (`acp.rs`) records load, resume, list, quota and logins only.
- `SessionInfo` (`lib.rs`) has `closed` but no user-title flag.
- `SavedSession::VERSION = 1` (`saved.rs`).
- The fake `testing::Script` has no capability flags, no cursors, no compaction and no steering.

**`coris_ui`**
- `SessionView` (`agent_sessions.rs`) holds a gpui-kit `TextareaState` composer.
- `send_from` refuses to send during a turn and has no Sending or Failed state.
- `chat.rs` draws user bubbles without a toolbar, agent replies as selectable `TextView`s, and a bare turn time at `TurnEnd`.
- `composer.rs` has a Commands button and inserts commands as plain text.
- The sessions row menu has Close and Delete. `history.rs` lists closed sessions with no label.

**Other crates**
- `coris_git` has `diff(path, side)` per file and `patch_text`, but no diff against a commit.
- `coris_terminal` exposes only the visible screen.
- `coris_lsp` is a stub.

---

## Phase 1: Setup

- [X] T001 In `Cargo.toml`, give the workspace `agent-client-protocol` the features `unstable_session_fork` and `unstable_session_cursors` next to the existing two, and add `base64 = "0.22"` to `[workspace.dependencies]` (research R1, R4).
- [X] T002 In `crates/coris_agent/Cargo.toml`, add `base64.workspace = true`. Create `compose.rs`, `queue.rs` and `transcript.rs` with doc comments, and declare and re-export them in `crates/coris_agent/src/lib.rs`.
- [X] T003 [P] Create `crates/coris_ui/src/session_menu.rs` with a doc comment and declare it in `crates/coris_ui/src/lib.rs`. Add the sizes and colours of contracts/ui.md to `crates/coris_ui/src/theme.rs`:
  - message toolbar button 24 × 22, radius 4;
  - thumbnail 64 × 48, radius 6;
  - quote bar width;
  - skill token `#c678dd` on 15%;
  - opacities 0.55 (collapsed), 0.60 (sending) and 0.70 (above a compaction).

---

## Phase 2: Foundational (blocks every story)

- [X] T004 [P] Implement the drafting types in `crates/coris_agent/src/compose.rs`:
  - the types `Draft`, `DraftToken`, `TokenKind`, `Quote`, `Attachment`, `AttachmentSource`, `AttachmentState`, `Mention`, `MentionKind`, `MentionTarget`, `OutgoingMessage`, `ResolvedContext`, `PromptCaps`, `PromptPart` and `ComposeError` (data-model.md); data-model.md `DraftToken.range` is a byte range in `Draft.text`, and data-model.md `Mention.target` is resolved only at Send;
  - `freeze(&Draft) -> OutgoingMessage`.

  Unit tests: skill tokens become their text, and mention chips their label.
- [X] T005 Implement `compose_prompt` in `crates/coris_agent/src/compose.rs`, following the R4 table:
  - quotes first, as block quotes (data-model.md `OutgoingMessage.quotes`);
  - then the text, then one part per attachment and resolved mention;
  - text files as `Embedded` or `Link` according to `PromptCaps.embedded_context`, and images as `Image`;
  - the errors `ImageUnsupported`, `AttachmentNotReady`, `MentionGone` and `Empty`.

  Unit tests: one per table row, plus quotes-only and empty.
- [X] T006 [P] Implement `MessageQueue`, `QueuedMessage`, `QueueKind` and `TurnOutcome` in `crates/coris_agent/src/queue.rs`, with the operations of contracts/core-api.md. Follow data-model.md `MessageQueue.paused` and `QueuedMessage.sending`: `edit` on a sending row returns `Busy`, and `after_turn` takes one row on `Ended` and pauses otherwise. Derive Serialize and Deserialize. Unit tests cover each operation and each `TurnOutcome`.
- [X] T007 Extend `crates/coris_agent/src/conversation.rs`, following data-model.md:
  - `Entry::User { message, state, at, message_id, fork_cursor, steered }` with `SendState`;
  - `Entry::Agent.at`;
  - `Entry::TurnEnd { at, record: TurnRecord }`;
  - `Entry::Compaction`;
  - the updates `Update::Cursor`, `Update::UserEcho`, `Update::Compaction` and `Update::CompactionChunk`.

  `apply` rules:
  - an echo records data-model.md `Entry::User.message_id` on the newest `Sent` user entry that has none;
  - a `Cursor` sets or clears `fork_cursor` on the user entry directly after its anchor (R5);
  - compaction entries are upserted by id, and their summary chunks appended.

  Update every existing match on `Entry::User { text }` across `crates/coris_agent` and `crates/coris_ui` to read `message.text`. Unit tests cover echo, cursors (before-user, after-agent, after-tool, removed) and compaction upserts.
- [X] T008 In `crates/coris_agent/src/lib.rs`, add the `SessionInfo` fields `title_set_by_user`, `read_only` and `queue: MessageQueue`, all with `#[serde(default)]`. In `crates/coris_agent/src/saved.rs`:
  - set `VERSION` to 2 and accept both 1 and 2;
  - save `Sending` entries as `Failed { "Coris was closed" }` (data-model.md `Entry::User.state`);
  - do not save data-model.md `Entry::User.fork_cursor`;
  - keep data-model.md `SessionInfo.queue` and `SessionInfo.title_set_by_user`;
  - skip image bytes;
  - restore a queue that was sending as `paused`.

  Unit tests: a v1 JSON fixture loads; a v2 round trip keeps the queue, the user title and the turn records.
- [X] T009 In `crates/coris_agent/src/acp.rs`, do the capability work:
  - read `promptCapabilities.image` and `.embeddedContext`, `sessionCapabilities.fork` and `.close`, and `_meta.steering.supported` into `AgentInfo { prompt: PromptCaps, fork, close, steering }`;
  - advertise the client capabilities `session.cursors` and `session.compaction` in `initialize`;
  - convert `PromptPart` to `ContentBlock`: `Image` is base64-encoded with `base64::engine::general_purpose::STANDARD`, `Embedded` becomes a `TextResourceContents` resource, and `Link` becomes a `ResourceLink`;
  - convert `cursor_update` into `Update::Cursor`, `compaction_update` and `compaction_summary_chunk` into the compaction updates, and the `messageId` of `user_message_chunk` into `Update::UserEcho`.

  Keep every ACP type inside this file (constitution V).
- [X] T010 Extend the fake agent in `crates/coris_agent/src/testing.rs` per contracts/core-api.md:
  - script settings `caps(image, embedded, fork, close, steering)`, `echo_ids`, `cursors`;
  - steps `Compact { summary, status }`, `AcceptLate(ms)`, `RefusePrompt(reason)`;
  - handlers for `_session/steering` (recorded as `session/steering:<text>`, answering `injected` during a turn and `promptRequired` when idle), `session/fork` (recording the cursor and replaying the source's prompts before it) and `session/close`;
  - every prompt part recorded (`[image mime]`, `[link uri]`, `[embedded uri]`).
- [X] T011 Change the driver's prompt path in `crates/coris_agent/src/driver.rs`:
  - `AgentCommand::Prompt { session, message, parts }` and `AgentProcess::prompt(session, message, parts)`;
  - `queued_prompt` holds the message while Starting;
  - emit `SessionEvent::Accepted` on the first update of the turn or on the response;
  - emit `SessionEvent::SendFailed { reason }` on a prompt error, a failed start, or a process exit before acceptance;
  - emit `SessionEvent::TurnEnded(TurnOutcome)` at every end;
  - build `TurnRecord` (data-model.md `TurnRecord.steps`, `.model`, `.cost`) from the turn's tool calls, the model `ConfigChoice`, and the usage cost before and after (R6).

  Update the callers in `crates/coris_ui/src/agent_sessions.rs` to build the message with `freeze` and `compose_prompt`.
- [X] T012 Driver tests in `crates/coris_agent/src/driver/tests.rs`:
  - `AcceptLate`, then `Accepted`;
  - `RefusePrompt`, then `SendFailed`, and a retry records an identical prompt line;
  - a send while Starting;
  - exit before acceptance;
  - the turn record with model and cost, and without cost when only one usage report exists;
  - the parts recorded for an image, a link and an embedded file.

**Checkpoint**: the core is ready for every story, and `cargo test -p coris_agent --features test-support` passes.

---

## Phase 3: User Story 1 - Send without waiting, queue and steer (P1) 🎯 MVP

**Goal**: a message shows at once, and messages sent during a turn queue or steer.

**Independent Test**: spec US1. With the fake agent, a message is at 60% with "Sending…" until it is accepted. "QUEUED · 2" sends one row per finished turn.

- [X] T013 [US1] Implement steering in `crates/coris_agent/src/driver.rs` and `acp.rs`:
  - `AgentCommand::Steer { session, parts }` and `AgentProcess::steer`;
  - send `_session/steering` as an `UntypedMessage` with `_meta.steering.idleBehavior = "promptRequired"`;
  - an `injected` answer marks the steered entry accepted;
  - a `promptRequired` answer sends `session/prompt` with the same parts and emits `SteerFellBack`;
  - an error emits `SendFailed`;
  - the turn is never cancelled (R3, FR-003).

  Driver tests: injected during a turn, fell back when idle, refused when `steering` is false.
- [X] T014 [US1] Make the send path in `crates/coris_ui/src/agent_sessions.rs` instant:
  - `send_from` appends `Entry::User { state: Sending }` and clears the composer before any process work (SC-002);
  - `Accepted` and `SendFailed` update the entry;
  - Retry resends the stored `OutgoingMessage`;
  - during a live turn, Enter pushes onto `info.queue` as `AfterTurn`, and Alt Enter steers when `AgentInfo.steering`, else queues;
  - on `TurnEnded`, call `queue.after_turn` and send the returned row;
  - "Resume queue" calls `queue.resume`;
  - a steer appends `Entry::User { steered: true }` at the point it was sent (data-model.md `Entry::User.steered`);
  - a message sent while the queue is paused is sent on its own and does not resume the queue (US1.9);
  - mark the session dirty when the queue changes (FR-004).
- [X] T015 [P] [US1] Render the sending states in `crates/coris_ui/src/chat.rs`:
  - a `Sending` bubble at 60% with "Sending…";
  - a `Failed` bubble with "Not sent · <reason>" in `danger` and a Retry button;
  - the 027 status line starts at Send with "Sending…" and stops on `Failed`.
- [X] T016 [US1] Render the queue in `crates/coris_ui/src/composer.rs` (contracts/ui.md, Queue):
  - "QUEUED · n" with rows: text edited in place, the "After this turn" or "Steer: next step" chip per data-model.md `QueuedMessage.kind` (Steer only when the agent steers), drag to reorder, ×;
  - "Resume queue" when paused;
  - the hint "Enter queue · Alt Enter steer";
  - Alt Enter wired in the chat key actions.
- [X] T017 [US1] Window tests in `crates/coris_ui/src/agent_sessions.rs`:
  - after Send and before the executor runs, the user entry is already in the list (SC-002);
  - Sending, then Sent;
  - Not sent, then Retry;
  - two queued rows over three turns (SC-003);
  - Stop pauses, and Resume queue resumes; a message sent while paused leaves the queue paused after its turn;
  - Steer with a steering fake (the steered entry sits where it was sent), and no Steer chip without one;
  - queues kept per session across a switch (US1.11);
  - the queue restored paused after a save and restore.

**Checkpoint**: US1 works on its own and is the MVP.

---

## Phase 4: User Story 2 - Read and reuse messages (P1)

**Goal**: times, a Copy and Edit toolbar, turn headers and footers, and long user messages collapsed.

**Independent Test**: spec US2. A turn with three tool calls starts with "Completed 3 steps in …" and ends with its footer. Copy puts the message on the clipboard as Markdown.

- [X] T018 [P] [US2] Implement `entry_markdown` and `collapse` in `crates/coris_agent/src/transcript.rs`, with unit tests: quotes as block quotes and attachments by name; exactly 6 lines not collapsed, 7 lines collapsed with `hidden = 4`.
- [X] T019 [US2] Implement fork in `crates/coris_agent/src/driver.rs` and `acp.rs`:
  - `AgentCommand::Fork` and `AgentProcess::fork(source, session, cursor, workdir)`;
  - send `session/fork { sessionId, cursorId, cwd }` and never omit `cursorId`;
  - register the new session on the returned id;
  - emit `AgentSessionId`, `Modes`, `Config`, `State(Idle)` and `Forked { from }`;
  - keep `Update::Cursor` during a `session/load` replay while dropping the other replayed updates (R5).

  Driver tests:
  - with `echo_ids` and `cursors`, every echoed prompt gets a `fork_cursor`;
  - fork records the cursor, and the new session's history ends before it;
  - the source is unchanged;
  - with `fork` false the command is refused;
  - cursors are kept through a load.
- [X] T020 [US2] Add the message toolbar to `crates/coris_ui/src/chat.rs` (contracts/ui.md, Transcript):
  - it shows on hover or focus, right-aligned under user messages and left-aligned under agent messages;
  - Copy writes `entry_markdown` and shows a check for 1.5 s;
  - Edit appears only on user entries with `fork_cursor`;
  - times are hh:mm local, always on the last agent message of a turn.
- [X] T021 [US2] Wire Edit in `crates/coris_ui/src/agent_sessions.rs`: create a new `SessionView` with the same agent, folder and workdir, call `AgentProcess::fork`, select it, and put the edited message's text, quotes, attachments and mentions into its draft without sending. The original session stays as it was.
- [X] T022 [US2] Draw the turn header and footer in `crates/coris_ui/src/chat.rs`:
  - header "Completed N steps in T ›", which folds the turn's tool groups (US2.4);
  - footer "<time> · <agent> · <model> · <cost> · <duration>" from `TurnRecord`, leaving out missing parts with their separator; it replaces 027's turn time;
  - user bubbles of more than 6 lines collapsed with `collapse`: first 2 lines at 55%, "Show N more lines", the last line, and "Show less" (US2.8).
- [X] T023 [US2] Window tests in `crates/coris_ui/src/agent_sessions.rs`:
  - the toolbar shows on hover, and Copy puts the clipboard text and shows the check;
  - Edit appears only with a cursor, and creates a forked session holding the draft (no new prompt recorded);
  - no Edit for a fake without fork (SC-004);
  - header and footer text with and without a cost;
  - collapse and expand.

**Checkpoint**: US1 and US2 work; the P1 scope is complete.

---

## Phase 5: User Story 3 - Quote part of a reply (P2)

**Goal**: Quote a selection from an agent reply into the next message.

**Independent Test**: spec US3. Select part of an agent reply, right-click, Quote, send: the fake records "> selection" followed by the text.

- [X] T024 [US3] Add the selection menu to `crates/coris_ui/src/chat.rs`. A right-click on an agent reply's `TextView` with a selection (`TextViewState::selected_text`) opens a hand-made menu (backdrop plus `anchored`, like `graph_view.rs`) with Quote and Copy (Ctrl C). "Ask in a Side Chat" is left out until `029-side-chat`. Any other selection gets Copy only (R12).
- [X] T025 [US3] Show quotes in `crates/coris_ui/src/composer.rs`:
  - `draft.quotes` above the draft, each with a blue bar and ×, stacked in the order they were added;
  - sending with quotes and no text is allowed (US3.5);
  - sent user bubbles show their quotes as block quotes (`crates/coris_ui/src/chat.rs`).
- [X] T026 [US3] Window tests in `crates/coris_ui/src/agent_sessions.rs`: Quote from a selection is sent as a block quote before the text; a selection in a user message offers Copy only; two quotes stack and × removes one; quotes are cleared after Send.

---

## Phase 6: User Story 4 - Attach files and images (P2)

**Goal**: attach files and images by menu, drop or paste, and send them as the agent allows.

**Independent Test**: spec US4. A dropped text file and a pasted PNG become a chip and a thumbnail and are sent. With a fake that refuses images, the image is in warning and Send is disabled.

- [X] T027 [P] [US4] Implement `check_attachment` and `attachment_state` in `crates/coris_agent/src/compose.rs`:
  - data-model.md `Attachment.size` limits: 1 MB for text files, 5 MB for images;
  - data-model.md `Attachment.state` values (`AttachmentState`): `Unsupported`, `Unreadable` and `Missing`;
  - an image added before the capabilities are known is re-checked at Ready (spec Edge Cases);
  - the text-or-binary rule of data-model.md `AttachmentSource.File.text`.

  Unit tests for each state and for the text rule (UTF-8, a NUL byte).
- [X] T028 [US4] Add the "+" menu to `crates/coris_ui/src/composer.rs`:
  - Attach file… (`prompt_for_paths`, several files allowed), Mention, and the agent's commands;
  - remove the 027 Commands button;
  - the attachment row: 64 × 48 thumbnails (radius 6) or "name size" chips, each with ×; the warning colour with "not supported by <agent>"; `danger` for unreadable or missing items;
  - Send disabled while any item is not `Ok`;
  - the reason for a refused file shown under the composer (US4.7).
- [X] T029 [US4] Paste and drop in `crates/coris_ui/src/composer.rs` and `crates/coris_ui/src/chat.rs`:
  - `Textarea::on_paste` attaches `ClipboardEntry::Image` (mime from `ImageFormat`) and copied files; pasted images keep their bytes in memory only (data-model.md `Attachment.source`, `Image.bytes`);
  - text stays text;
  - `on_drop::<ExternalPaths>` over the chat shows the dashed "Drop files to attach" zone and attaches the files;
  - files are read at Send, not at attach (spec Edge Cases), off the main thread;
  - sent bubbles show the attachments as chips and thumbnails.
- [X] T030 [US4] Window tests in `crates/coris_ui/src/agent_sessions.rs`:
  - drop a text file and paste a PNG, send, and the fake records `[embedded file://…]` and `[image image/png]`;
  - an image with a no-image fake blocks Send until removed;
  - an oversized file is refused with its reason;
  - a file deleted before Send turns to an error;
  - with no embedded context, the file is sent as a link.

---

## Phase 7: User Story 5 - Mention context with "@" and use skills anywhere (P2)

**Goal**: "@" chips for files, sessions, changes, terminal output and URLs, and "/" skill tokens anywhere in the message.

**Independent Test**: spec US5. "Fix @" plus a pick gives a chip that is sent as context. "then /rev" plus Tab gives a purple "/review" token.

- [X] T031 [P] [US5] Implement `trigger_at`, `filter_skills`, `mention_kinds` and `EditorCopy::{matches, label}` in `crates/coris_agent/src/compose.rs`. Unit tests:
  - "@" and "/" open at the start and after whitespace, and not in `src/a` or `a@b`;
  - the kinds offered with and without embedded context (US5.4);
  - the label "orders.rs:40–43".
- [X] T032 [US5] Implement `resolve_mention`, `changes_base` and `TERMINAL_LINES` in `crates/coris_agent/src/compose.rs` (contracts/core-api.md; data-model.md `MentionInput`). Unit tests:
  - one per `MentionKind`;
  - a URL never reads its input and is sent as a link (FR-010);
  - `Missing` gives `MentionGone`;
  - `changes_base` returns the base branch, else `HEAD`.
- [X] T033 [P] [US5] Implement `session_context(&SavedSession)` in `crates/coris_agent/src/transcript.rs`: the title, the latest compaction summary and the last agent reply (Clarifications Q2, R7). Unit tests cover with and without a summary, and with no reply.
- [X] T034 [P] [US5] Add `Repository::diff_to(rev) -> Result<Vec<FileDiff>, GitError>` (the working tree and index against a commit, via `git2`) in `crates/coris_git/src/lib.rs` and `crates/coris_git/src/diff.rs`. Tests use a temp repository with staged and unstaged changes.
- [X] T035 [P] [US5] Add `Terminal::last_lines(n)` (scrollback plus screen, trailing blank lines trimmed) in `crates/coris_terminal/src/lib.rs`, with a unit test feeding more lines than the screen.
- [X] T036 [US5] Build the "@" menu in `crates/coris_ui/src/composer.rs`:
  - it opens upward at the caret on the `trigger_at` Mention trigger;
  - kinds come from `mention_kinds`, with `MentionSources` filled from the workspace (files), the folder's other saved sessions, the git repository (changes) and the session folder's terminal tabs; symbols and problems stay false (R11);
  - typing filters across kinds; Tab narrows; ↑ ↓, Enter and Esc;
  - a pick becomes a gpui-kit `InlineToken` mirrored into `draft.tokens`.
- [X] T037 [US5] Build the "/" skill tokens in `crates/coris_ui/src/composer.rs`:
  - the 027 skill list opens at the caret on the Skill trigger anywhere;
  - Enter or Tab inserts a purple token;
  - Esc leaves the typed text.

  Record `EditorCopy` on Copy in `crates/coris_ui/src/editor.rs`, keep the last one in `AgentSessions.last_editor_copy`, and turn a paste matching it into a file-range chip (US5.7).
- [X] T038 [US5] Gather each mention's `MentionInput` at Send, off the main thread, in `crates/coris_ui/src/agent_sessions.rs`:
  - file and file range: the file text;
  - session: the saved session;
  - changes: `patch_text` of `diff_to(changes_base(..))`;
  - terminal: `last_lines(TERMINAL_LINES)`;
  - a target that is gone: `Missing`.

  Call `resolve_mention` for each mention and store the results in data-model.md `OutgoingMessage.resolved`. A `MentionGone` marks the chip as an error and blocks Send (spec Edge Cases). The UI holds no resolution rule (constitution I).

- [X] T039 [US5] Window tests in `crates/coris_ui/src/agent_sessions.rs`:
  - "@" lists only the available kinds;
  - a file mention is sent as embedded context;
  - "/rev" plus Tab inserts the token, sent as "/review";
  - a "/" in a path opens nothing;
  - a chip and a token delete as one character;
  - a paste of an editor copy becomes a range chip;
  - a deleted mentioned file blocks Send.

---

## Phase 8: User Story 6 - Manage the conversation (P3)

**Goal**: a "⋯" menu with Rename, Copy transcript, Export, Clear, Compact and Archive.

**Independent Test**: spec US6. Export writes every message in order. Clear empties the transcript, the agent starts with an empty context, and a "(before clear)" copy appears in the history.

- [X] T040 [P] [US6] Implement `to_markdown`, `context_fill` and `before_clear_copy` in `crates/coris_agent/src/transcript.rs` (the US6.4 format; data-model.md `SessionInfo.read_only`, `SessionInfo.closed`). Unit tests:
  - the export format: header, messages, block quotes, one line per tool call, plan, permission outcomes, footers, and no thoughts or diffs;
  - fill below 85 is `None`, and 85 or more is `Some`;
  - the copy gets the title suffix, a new id, `read_only` and `closed`;
  - a conversation with a running turn exports what has arrived (spec Edge Cases);
  - a 2,000-entry export runs in under 1 s (SC-005).
- [X] T041 [US6] Implement Clear in `crates/coris_agent/src/driver.rs` and `acp.rs`:
  - `AgentCommand::Clear` and `AgentProcess::clear`, refused during a turn;
  - send `session/close` when advertised, otherwise forget the old id;
  - send `session/new` with the same workdir for the same `SessionId`;
  - emit `AgentSessionId`, a reset `Conversation` and `State(Idle)`.

  Driver tests: close then new are recorded; the next reply has no earlier prompts (SC-006); no close is sent when it is not advertised.
- [X] T042 [US6] Compaction in `crates/coris_agent/src/driver.rs`: record the context `used` of the last usage report before `in_progress` and the first after `completed` into data-model.md `Entry::Compaction.before` and `.after` (R9). Driver tests with `Compact` between `Usage` steps, and without usage reports.
- [X] T043 [US6] Build the "⋯" menu in `crates/coris_ui/src/session_menu.rs`, opened from the last button of the session header in `crates/coris_ui/src/chat.rs`. It holds the items of contracts/ui.md:
  - **Rename… (F2)**: an inline `Input`; Enter sets the title and data-model.md `SessionInfo.title_set_by_user`, and later agent titles are ignored in `agent_sessions.rs` (FR-013); Esc cancels;
  - **Copy transcript**;
  - **Export as Markdown…**: `prompt_for_new_path` with "<title>.md", written only there (FR-014);
  - **Clear conversation… (Ctrl L)**: the `013-dialogs` confirmation;
  - **Compact conversation**: only when the agent has a `compact` command; sends "/compact";
  - **Archive session**: 027's close.
- [X] T044 [US6] Wire Clear in `crates/coris_ui/src/agent_sessions.rs`. On confirm:
  1. save `before_clear_copy` as a new session;
  2. end the review of earlier turns, so undecided changes count as kept;
  3. empty the queue;
  4. call `AgentProcess::clear`.

  Also:
  - Clear is disabled during a turn;
  - "/clear" and "/compact" typed alone are handled by Coris, and with other text are sent as typed;
  - a `read_only` session opens from its saved copy without connecting, has a menu of only Copy, Export and Delete, and shows "Read-only copy from before Clear" in place of the composer.
- [X] T045 [US6] Compaction and context in the UI:
  - the status line says "Compacting…" while a compaction is `InProgress`;
  - the divider "Context compacted · before → after tokens ⌄" shows counts only when both are known and expands to the summary;
  - entries above it are drawn at 70% (`crates/coris_ui/src/chat.rs`);
  - "Context N% full" with "Compact now" appears in the composer and the usage popover (`crates/coris_ui/src/composer.rs`).
- [X] T046 [US6] History in `crates/coris_ui/src/history.rs`: a closed session's row shows "Archived" and Unarchive, which reopens it; "(before clear)" rows show the label without Unarchive.
- [X] T047 [US6] Window tests in `crates/coris_ui/src/agent_sessions.rs`:
  - the "⋯" items;
  - Rename survives an agent `Title`;
  - Copy transcript matches `to_markdown`;
  - Clear asks, then empties the transcript and adds a "(before clear)" history row;
  - Clear is disabled during a turn;
  - "/clear" alone opens the dialog and nothing is sent;
  - Compact is hidden without a `compact` command;
  - the compaction divider;
  - Archive, then Unarchive;
  - save and restore a session holding message times, a turn header and footer, quotes, attachment and mention chips, a skill token and a compaction divider: all render from the saved copy and no agent is contacted (spec Edge Cases, restored session).

---

## Phase 9: Polish & Cross-Cutting

- [X] T048 [P] Window test in `crates/coris_ui/src/agent_sessions.rs` with a fake that advertises no images, no embedded context, no fork, no steering and no `compact` command: no Edit, no Steer, no Compact, "@" limited to Files and URL, and images blocked (SC-004).
- [X] T049 [P] Update `docs/ARCHITECTURE.md`:
  - Agents: Coris's queue and steering through `_session/steering`, fork at cursors, compaction, prompt parts;
  - the dependency table: `base64`, and the two ACP features;
  - `coris_git::diff_to` and `coris_terminal::last_lines`.
- [X] T050 Check the modes of the `shot` example (`crates/coris_ui/examples/shot.rs`) and add a `chat` mode showing a session with the toolbar, a queue and a turn footer if none exists. Compare with the design: run `cargo run -p coris_ui --features visual-test --example shot -- <folder> /tmp/chat.png chat` against `ChatDetails.dc.html` and `AgentFlow.dc.html` @ `b0b3d17`, and record every difference (including those listed in plan.md, Deviations) in the Deviations table of `specs/028-chat-details/spec.md`.
- [X] T051 Run the quality gates (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`) and walk through `specs/028-chat-details/quickstart.md` §4 with the real adapter. Then set the spec's Status to Implemented.

---

## Dependencies & Execution Order

- **Setup (T001–T003)** comes first.
- **Foundational (T004–T012)** blocks every story:
  - T004 comes before T005;
  - T007 comes before T009 and T011;
  - T009 and T010 come before T011, then T012.
- **US1 (T013–T017)** depends only on Foundational. It is the MVP.
- **US2 (T018–T023)** depends on Foundational. T021 uses the draft fields from T004. It is independent of US1, apart from sharing `agent_sessions.rs`.
- **US3 (T024–T026)** depends on Foundational; the quote parts come from T005.
- **US4 (T027–T030)** depends on Foundational and on the composer row from T016 if US1 is done first. Otherwise it is independent.
- **US5 (T031–T039)** depends on Foundational. T034 and T035 can run at any time.
- **US6 (T040–T047)** depends on Foundational. T044 empties the queue from US1 (T014).
- **Polish (T048–T051)** comes after the stories that are delivered.

Within a story, the core and test tasks come before the UI tasks, and the window tests come last.

## Parallel Opportunities

- Setup: T003 can run in parallel with T001 and T002.
- Foundational: T004 and T006 in parallel; T009 and T010 once T007 is done.
- US1: T015 (in `chat.rs`) in parallel with T013 (driver).
- US2: T018 in parallel with T019.
- US4: T027 in parallel with any UI work.
- US5: T031 and T032 (same file, one after the other) in parallel with T033, T034 and T035 (other files or crates).
- US6: T040 in parallel with T041 and T042.
- Polish: T048 and T049 in parallel.

### Example: US5

```text
Parallel: T031 → T032 compose.rs triggers, resolve_mention | T033 transcript.rs session_context | T034 coris_git diff_to | T035 coris_terminal last_lines
Then:     T036 "@" menu → T037 "/" tokens + editor copy → T038 resolve at Send → T039 window tests
```

## Implementation Strategy

1. **MVP**: Setup, Foundational and US1. Messages send at once, failures can be retried, and messages queue and steer during a turn. Run the gates.
2. **P1 complete**: add US2 (toolbar, Edit by fork, header and footer, collapse).
3. **P2**: US3 (quote), then US4 (attachments), then US5 (mentions and skills). Each is checked against its Independent Test.
4. **P3**: US6 (the "⋯" menu, clear, compact, archive).
5. **Polish**: SC-004 coverage, `ARCHITECTURE.md`, the visual comparison, the real adapter.

Commit after each phase with Conventional Commits ending in `(028)`, for example `feat(agent): message queue and steering (028)`.
