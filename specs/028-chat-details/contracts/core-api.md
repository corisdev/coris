# Contract: core crate additions

The types are in [data-model.md](../data-model.md) and the decisions in [research.md](../research.md). Nothing here depends on GPUI (constitution I). No ACP, `git2` or `rusqlite` type appears in a public signature (constitution V).

## `coris_agent::compose`

```rust
pub fn trigger_at(text: &str, caret: usize) -> Option<Trigger>;          // "@" or "/" at start or after whitespace (US5.1, US5.5)
pub fn filter_skills<'a>(commands: &'a [SlashCommand], query: &str) -> Vec<&'a SlashCommand>;
pub fn mention_kinds(sources: &MentionSources, caps: PromptCaps) -> Vec<MentionKind>; // US5.1, US5.4
pub fn check_attachment(name: &str, size: u64, image: bool) -> Result<(), String>;   // limits (US4.7)
pub fn attachment_state(a: &Attachment, caps: PromptCaps, agent: &str) -> AttachmentState; // US4.5
pub fn freeze(draft: &Draft) -> OutgoingMessage;                       // tokens → text, quotes and attachments kept
pub fn compose_prompt(msg: &OutgoingMessage, caps: PromptCaps) -> Result<Vec<PromptPart>, ComposeError>; // R4
pub fn resolve_mention(m: &Mention, input: MentionInput) -> Result<ResolvedContext, ComposeError>; // URL: never reads input, returns a link
pub fn changes_base(worktree_base: Option<&str>) -> &str;   // base branch, else "HEAD"
pub const TERMINAL_LINES: usize = 200;
impl EditorCopy { pub fn matches(&self, pasted: &str) -> bool; pub fn label(&self) -> String; } // "orders.rs:40–43"
```

`MentionSources { files: bool, symbols: bool, problems: bool, sessions: bool, changes: bool, terminal: bool }` is filled in by the UI. Symbols and problems are false until `coris_lsp` provides them (research R11).

| Call | Behaviour |
|---|---|
| `trigger_at` | Returns `None` for a "/" inside a word or path (`src/a`) and for a "@" inside a word (an email address). |
| `compose_prompt` | Puts the quotes first as block quotes, then the text, then one part per attachment and resolved mention, following the table in R4. Any image when `!caps.image` gives `ImageUnsupported`. An attachment that is not `Ok` gives `AttachmentNotReady`. A mention whose resolution failed gives `MentionGone`. |

## `coris_agent::queue`

```rust
impl MessageQueue {
    pub fn push(&mut self, message: OutgoingMessage, kind: QueueKind) -> u32;
    pub fn remove(&mut self, id: u32);
    pub fn move_to(&mut self, id: u32, index: usize);
    pub fn edit(&mut self, id: u32, text: String) -> Result<(), Busy>;
    pub fn set_kind(&mut self, id: u32, kind: QueueKind);   // Steer only if the agent steers; the UI checks
    pub fn after_turn(&mut self, outcome: TurnOutcome) -> Option<QueuedMessage>;
    pub fn resume(&mut self) -> Option<QueuedMessage>;
    pub fn sent(&mut self, id: u32);
    pub fn clear(&mut self);
    pub fn rows(&self) -> &[QueuedMessage];
    pub fn paused(&self) -> bool;
}
```

## `coris_agent::transcript`

```rust
pub fn entry_markdown(entry: &Entry) -> Option<String>;
pub fn to_markdown(info: &SessionInfo, entries: &[Entry]) -> String;
pub fn session_context(saved: &SavedSession) -> String;
pub fn collapse(text: &str) -> Option<Collapsed>;
pub fn context_fill(usage: &SessionUsage) -> Option<u8>;
pub fn before_clear_copy(saved: &SavedSession, new_id: SessionId) -> SavedSession; // R8: title suffix, read_only, closed
```

## `AgentProcess` *(exists)*

```rust
pub fn prompt(&self, session: &SessionId, message: OutgoingMessage, parts: Vec<PromptPart>); // was (text: String)
pub fn steer(&self, session: &SessionId, parts: Vec<PromptPart>);
pub fn fork(&self, source: &SessionId, session: SessionId, cursor: String, workdir: PathBuf);
pub fn clear(&self, session: &SessionId);
```

| Call | Behaviour |
|---|---|
| `prompt` | While the session is Idle it sends `session/prompt`. While it is Starting it is held in `queued_prompt` and sent at Ready. The first update of the turn, or the response, emits `Accepted`. A start that fails, a prompt error, or a process exit before acceptance emits `SendFailed { reason }`. Every end of the turn emits `TurnEnded(outcome)` and `Conversation` with `TurnEnd { record }`. It is never sent during a turn: the UI queues instead. |
| `steer` | Only when `AgentInfo.steering` is set. It sends `_session/steering` with `idleBehavior: "promptRequired"`. If the answer is `injected`, the steered entry is marked accepted. If the answer is `promptRequired`, the driver sends `session/prompt` with the same parts and emits `SteerFellBack`. An error emits `SendFailed`. The running turn is never cancelled (FR-003). |
| `fork` | Only when `AgentInfo.fork` is set and the cursor is one the agent announced with fork. It sends `session/fork { sessionId, cursorId, cwd }`, registers `session` on the returned id, emits `AgentSessionId`, `Modes`, `Config`, `State(Idle)` and `Forked { from }`. On an error the new session ends `Failed { reason }`. The source session is untouched. |
| `clear` | Only while there is no turn. It sends `session/close` when advertised, otherwise forgets the old id. It then sends `session/new` with the same workdir for the same `SessionId` and emits `AgentSessionId`, `Conversation` (reset) and `State(Idle)`. |

Changes to the protocol handling in `acp.rs`:
- `initialize` advertises `session.cursors` and `session.compaction`. It reads `promptCapabilities`, `sessionCapabilities.fork` and `.close`, and `_meta.steering.supported` (R1).
- `cursor_update` becomes `Update::Cursor`; `compaction_update` and `compaction_summary_chunk` become `Update::Compaction*`; the `messageId` of `user_message_chunk` becomes `Update::UserEcho`.
- During a `session/load` replay, `Update::Cursor` is kept and every other update is dropped, as today (R5).
- `PromptPart` is turned into `ContentBlock`: `Image` is base64-encoded here, and `Embedded` becomes `TextResourceContents`.

## `testing::Script` *(exists)*

New script settings:
- `caps(image, embedded, fork, close, steering)`;
- `echo_ids(bool)`, which echoes each prompt with a `messageId`;
- `cursors(bool)`, which announces a `before:<id>` fork cursor before each echoed prompt.

New steps:
- `Compact { summary, status }`;
- `UsageAt { used, size, cost_cents }` (exists as `Usage`);
- `AcceptLate(ms)`, which delays the first update;
- `RefusePrompt(reason)`.

New behaviour:
- `on_steer(steps)`, or recording `session/steering:<text>`.
- Prompts are recorded with all their parts: `session/prompt:` followed by the text parts, then `[image mime]`, `[link uri]` and `[embedded uri]`, so tests can assert exactly what was sent.
- `session/fork` records the cursor and starts a session whose history is the source's prompts before it.
- `session/close` is recorded.

## `coris_git`

```rust
fn diff_to(&self, rev: &str) -> Result<Vec<FileDiff>, GitError>;   // working tree + index vs rev, via git2 (R11)
```

## `coris_terminal`

```rust
impl Terminal { pub fn last_lines(&self, n: usize) -> Vec<String>; }  // scrollback + screen (R11)
```
