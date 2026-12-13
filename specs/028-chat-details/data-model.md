# Data model: Chat details

Every type here belongs to Coris (constitution V). ACP types are converted inside `coris_agent::acp` and nowhere else. Types that `027-agent-sessions` already has are marked *(exists)*, together with what this feature adds to them.

## `coris_agent::compose` (new)

### Composing a message

| Type | Fields | Notes |
|---|---|---|
| `Draft` | `text: String`, `tokens: Vec<DraftToken>`, `quotes: Vec<Quote>`, `attachments: Vec<Attachment>` | The composer's content. It is kept per session in memory, as the draft is today. |
| `DraftToken` | `range: Range<usize>` (byte range in `text`), `kind: TokenKind` | Moves and deletes as one character (US5.8). |
| `TokenKind` | `Skill(String)` \| `Mention(Mention)` | A skill must be one of the session's commands (FR-011). |
| `Quote` | `text: String` | Selected from one agent reply (FR-008). |
| `Attachment` | `id: u32`, `name`, `size: u64`, `source: AttachmentSource`, `state: AttachmentState` | US4. |
| `AttachmentSource` | `File { path: PathBuf, text: bool }` (`text`: the first 8 KB are valid UTF-8 with no NUL byte) \| `Image { mime: String, bytes: Option<Arc<[u8]>> }` | `bytes` is `None` after a restore (research R10). |
| `AttachmentState` | `Ok` \| `Unsupported { agent: String }` \| `Unreadable { reason: String }` \| `Missing` | Any state other than `Ok` blocks Send. |
| `Mention` | `kind: MentionKind`, `label: String`, `target: MentionTarget` | `label` is the chip text, for example "orders.rs:40–43" or "3 in api". |
| `MentionKind` | `File`, `FileRange`, `Symbol`, `Session`, `Problems`, `Changes`, `Terminal`, `Url` | |
| `MentionTarget` | `Path(PathBuf)` \| `Range { path, lines: RangeInclusive<u32> }` \| `Session(SessionId)` \| `Folder(PathBuf)` \| `Terminal(u64)` \| `Url(String)` | Resolved at Send, never earlier (FR-012). |
| `Trigger` | `kind: Mention \| Skill`, `start: usize`, `query: String` | Returned by `trigger_at(text, caret)`. |
| `EditorCopy` | `path`, `lines: RangeInclusive<u32>`, `text` | Recorded by the editor on Copy (US5.7). |

### What is sent

| Type | Fields | Notes |
|---|---|---|
| `OutgoingMessage` | `text` (tokens written as text), `quotes`, `attachments`, `mentions: Vec<Mention>`, `resolved: Vec<ResolvedContext>` | Frozen at Send. Retry resends exactly this (FR-001). |
| `ResolvedContext` | `mention_index`, `uri: String`, `text: Option<String>` | Filled in by the UI at Send from the core sources (research R11). `None` means the item is sent as a link. |
| `MentionInput` | `Text(String)` \| `Missing` \| `Session(SavedSession)` \| `Diff(String)` \| `Lines(Vec<String>)` | What the UI gathered for one mention at Send. `Missing` gives `ComposeError::MentionGone`. A URL mention never reads it. |
| `PromptCaps` | `image: bool`, `embedded_context: bool` | From `AgentInfo` (research R1). |
| `PromptPart` | `Text(String)` \| `Image { mime, data: Arc<[u8]> }` \| `Link { uri, name, mime: Option<String>, size: Option<u64> }` \| `Embedded { uri, mime: Option<String>, text }` | Turned into `ContentBlock`s in `acp.rs` only. |
| `ComposeError` | `ImageUnsupported`, `AttachmentNotReady(u32)`, `MentionGone(usize)`, `Empty` | Shown under the composer. |

Validation:
- Text files are limited to 1 MB and images to 5 MB. Larger files are refused when attached (US4.7).
- A message with no text, no quotes, no attachments and no mentions is `Empty` and is not sent.
- When the agent lacks embedded context, `Session`, `Problems`, `Changes` and `Terminal` mentions cannot be created (US5.4).

## `coris_agent::queue` (new)

| Type | Fields | Notes |
|---|---|---|
| `MessageQueue` | `rows: Vec<QueuedMessage>`, `paused: bool` | Belongs to one session and is saved with it (FR-004). |
| `QueuedMessage` | `id: u32`, `message: OutgoingMessage`, `kind: QueueKind` (`AfterTurn` \| `Steer`), `sending: bool` | `Steer` is allowed only when the agent steers (FR-003). |
| `TurnOutcome` | `Ended` \| `Stopped` \| `Cancelled` \| `Failed` | Decides what happens to the queue after a turn. |

Operations, all pure:
- `push`, `remove`, `move_to(id, index)`, `edit(id, text) -> Result<(), Busy>`, `set_kind(id, kind)`;
- `after_turn(outcome) -> Option<QueuedMessage>`: `Ended` takes the first row and marks it `sending`; any other outcome sets `paused = true` and returns `None` (FR-002);
- `resume() -> Option<QueuedMessage>`;
- `sent(id)`, which removes the row;
- `clear()`.

Editing a row that is `sending` returns `Busy` (spec Edge Cases).

State of the queue:

```
running ──turn Ended──► sends first row ──► running
   │
   └──Stopped / Cancelled / Failed──► paused ──Resume queue──► running
```

## `coris_agent::conversation` *(exists)*

| Change | Fields |
|---|---|
| `Entry::User` | was `{ text }`; now `{ message: OutgoingMessage, state: SendState, at: u64, message_id: Option<String>, fork_cursor: Option<String>, steered: bool }` |
| `SendState` (new) | `Sending` \| `Sent` \| `Failed { reason }` |
| `Entry::Agent` | gains `at: u64`, the time of the first chunk (US2.3) |
| `Entry::TurnEnd` | was `{ at }`; now `{ at, record: TurnRecord }` |
| `TurnRecord` (new) | `started_at`, `ended_at` (Unix ms), `steps: u32`, `model: Option<String>`, `cost: Option<(f64, String)>` (research R6) |
| `Entry::Compaction` (new) | `{ id, status: InProgress \| Completed \| Failed \| Cancelled, summary: String, before: Option<u64>, after: Option<u64> }` (research R9) |
| `Update::Cursor` (new) | `{ id, anchor: CursorAnchor, fork: bool }` |
| `CursorAnchor` (new) | `BeforeUser(message_id)` \| `After(EntityRef)`, where `EntityRef` is `Agent(message_id)`, `Thought(message_id)`, `Tool(id)` or `Compaction(id)` |
| `Update::UserEcho` (new) | `{ message_id }`. It records the id on the newest `Sent` user entry that has none; its text is still dropped. |
| `Update::Compaction`, `Update::CompactionChunk` (new) | Status and summary per id. |

Rules:
- A `Cursor` with `fork: true` sets `fork_cursor` on the user entry it lies directly before (research R5). A `Cursor` with `fork: false` clears it.
- `fork_cursor` is not saved.

## `coris_agent` *(exists)*: sessions and agent info

| Change | Fields |
|---|---|
| `SessionInfo` | gains `title_set_by_user: bool`, `read_only: bool`, `queue: MessageQueue` |
| `AgentInfo` (in `acp.rs`, public through `AgentEvent::Process(Ready)`) | gains `prompt: PromptCaps`, `fork: bool`, `close: bool`, `steering: bool` |
| `AgentCommand::Prompt` | was `{ session, text }`; now `{ session, message: OutgoingMessage, parts: Vec<PromptPart> }` |
| `AgentCommand::Steer` (new) | `{ session, parts }` |
| `AgentCommand::Fork` (new) | `{ source: SessionId, session: SessionId, cursor: String, workdir: PathBuf }` |
| `AgentCommand::Clear` (new) | `{ session }`: close the agent's conversation, then open a new one for the same id |
| `SessionEvent::Accepted` (new) | The newest `Sending` user entry becomes `Sent`. |
| `SessionEvent::SendFailed { reason }` (new) | The newest `Sending` user entry becomes `Failed`. |
| `SessionEvent::SteerFellBack` (new) | The steer arrived after the turn ended and was sent as a prompt. |
| `SessionEvent::Forked { from }` (new) | The new session is open. |
| `SessionEvent::TurnEnded(TurnOutcome)` (new) | Replaces reading the outcome from the state. The UI feeds it to the queue. |

Title rule: an agent title (`027` FR-023) is ignored when `title_set_by_user` is true (FR-013).

## `coris_agent::saved` *(exists)*

`VERSION = 2`. Every new field has `#[serde(default)]`, so files of version 1 load. Files with a version above 2 are refused, as today.

- A `Sending` entry is saved as `Failed { "Coris was closed" }`.
- `Image.bytes` is not serialised.
- A `queue` row saved while `sending` comes back with `sending: false` and the queue `paused`.

A "(before clear)" copy is a `SavedSession` with a new `SessionId`, `read_only = true` and `closed = true`. It shares `workdir` and `agent_session_id` with the session it was cleared from (research R8).

## `coris_agent::transcript` (new, pure)

- `entry_markdown(&Entry) -> Option<String>` is used by message Copy.
- `to_markdown(&SessionInfo, &[Entry]) -> String` is used by Copy transcript and Export. The format is US6.4.
- `session_context(&SavedSession) -> String` gives the Session mention content (research R7).
- `collapse(text) -> Option<Collapsed { head: [String; 2], hidden: usize, last: String }>` applies to more than 6 lines (US2.8).
- `context_fill(&SessionUsage) -> Option<u8>` returns the percentage when it is 85 or more (FR-016).

## `coris_git` *(exists)*

`Repository::diff_to(&self, rev: &str) -> Result<Vec<FileDiff>, GitError>` compares the working tree and index with a commit through `git2`. It is a read, so it stays on `git2` (CLAUDE.md, Git).

## `coris_terminal` *(exists)*

`Terminal::last_lines(&self, n: usize) -> Vec<String>` returns the last `n` lines of scrollback and screen, with trailing blank lines trimmed.

## `coris_ui` view state (not persisted)

| Type | Holds |
|---|---|
| `SessionView` *(exists)* | gains `draft: Draft` (mirrored in the `TextareaState` tokens), `mention_menu` / `skill_menu` state, `expanded_messages: HashSet<usize>`, `folded_turns`, `selection_menu: Option<(Point, SelectionTarget)>`, `session_menu_open`, `renaming: Option<Entity<InputState>>`, `drag_over: bool` |
| `AgentSessions` *(exists)* | gains `last_editor_copy: Option<EditorCopy>`, `capabilities: HashMap<agent_id, AgentInfo>` |
