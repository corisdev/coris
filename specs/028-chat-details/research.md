# Research: Chat details

Sources read on 2026-12-13:

- `agent-client-protocol` 5.9.0 and `agent-client-protocol-schema` 1.25.0, the versions in `Cargo.lock`.
- The Claude Code adapter `@agentclientprotocol/claude-agent-acp` 0.117.1 (`dist/`), the version the spec names.
- The current code on `main` after `027-agent-sessions`.
- `gpui-component` / `gpui-base` 0.13.0, which is `gpui-kit`.

Each decision names the requirement it serves.

## R1. Capabilities Coris reads and advertises (FR-018)

Coris reads these from `initialize` and keeps them on `AgentInfo`, which today records only load, resume, list, quota and logins. Unknown or absent means unsupported.

| Capability | Where the agent advertises it | Adapter 0.117.1 |
|---|---|---|
| Images in prompts | `agentCapabilities.promptCapabilities.image` | `true` |
| Embedded context | `promptCapabilities.embeddedContext` | `true` |
| Fork | `sessionCapabilities.fork` (needs the `unstable_session_fork` feature) | `{}` |
| Close | `sessionCapabilities.close` (stable) | `{}` |
| Steering | top-level `InitializeResponse._meta.steering.supported` (extension) | `true` |
| Prompt queueing | `agentCapabilities._meta.claudeCode.promptQueueing` | `true`, but not used (R3) |

Coris advertises these client capabilities in `initialize`. Nothing else changes.

- `session.cursors = {}`, so the agent announces fork points (R5).
- `session.compaction = {}`, so compaction comes as `compaction_update` and not as a tool call (R9).

**Decision**: add the features `unstable_session_fork` and `unstable_session_cursors` to the pinned `agent-client-protocol` in `[workspace.dependencies]`. `unstable_end_turn_token_usage` and `unstable_quota` stay. v2 (`unstable_protocol_v2`) is not enabled.

**Rationale**: fork and cursors exist only behind these features in 5.9. Without them Edit cannot be built (spec Clarifications, Q1).

**Alternatives considered**:
- `unstable` (all unstable features). It pulls in rewind, archive, providers and more that nobody uses (constitution VI).
- v2. It has prompt message ids and a "state update", but the adapter is driven as v1 everywhere else, and switching would touch every call in `acp.rs`.

## R2. Sending at once, "accepted" and failure (US1.1–3, FR-001)

v1 `session/prompt` carries no message id. The response comes when the turn ends. The echo of the user message (`user_message_chunk`) carries a `messageId` that only groups chunks.

**Decision**:
- The UI appends the user entry in the state `Sending` when the user presses Send, before any process work, so it is drawn in the same frame (SC-002).
- The driver emits `SessionEvent::Accepted` on the first `session/update` of that turn or on the prompt's response, whichever comes first (spec Assumptions).
- An error from `session/prompt`, a failed start, or a process exit before acceptance emits `SessionEvent::SendFailed { reason }`. The entry becomes `Failed { reason }` and keeps its full `OutgoingMessage`, so Retry resends it unchanged.
- The echo's `messageId` is recorded on the entry (R5); the echoed text is still dropped as today.
- A send while the process is starting uses the driver's existing `queued_prompt` slot, now holding an `OutgoingMessage`.

**Alternatives considered**: waiting for the echo to call a message accepted. Not every agent echoes, and the first update is enough.

## R3. Queue and steer (US1.4–11, FR-002–004)

The adapter offers two things:
- **Prompt queueing**: a second `session/prompt` waits inside the adapter.
- **Steering**: the extension request `_session/steering { sessionId, prompt, _meta.steering.idleBehavior? }`. It injects a message into the running turn at the next tool boundary (`next`), or `later` while a permission is open, and never interrupts. With `idleBehavior: "promptRequired"`, an idle session returns `{ outcome: "promptRequired" }` and the adapter does nothing.

**Decision**:
- The queue is Coris's own, a pure `MessageQueue` in `coris_agent`. Coris never sends a second `session/prompt` during a turn, so the adapter's own queueing is unused. With Coris's queue, rows stay editable and reorderable, survive a restart, and pause on Stop, none of which the adapter's queue allows.
- After every turn the UI asks the queue what to send next: one row after a normal end, nothing when the turn was stopped, failed or cancelled (FR-002).
- Steering is offered only when `_meta.steering.supported` is true. It is sent as an untyped request (`agent_client_protocol::UntypedMessage`, `_session/steering`) with `idleBehavior: "promptRequired"`. A `promptRequired` answer (the turn ended meanwhile) sends the same message with `session/prompt`, so nothing is lost and no detached turn is started.
- A steered message enters the transcript where it was sent, already accepted when the steering request succeeds.

**Alternatives considered**: the adapter's own prompt queueing. Its rows cannot be edited, reordered or paused, and it is lost on a restart.

## R4. Prompt content (US3–US5, FR-008–012)

Prompt content blocks in v1:
- `Text`
- `Image { data (base64), mimeType, uri? }`
- `ResourceLink { uri, name, mimeType?, size? }`
- `Resource { resource: TextResourceContents { uri, mimeType?, text } | BlobResourceContents }`

`Text` and `ResourceLink` are always allowed.

**Decision**: a pure `compose_prompt(&OutgoingMessage, &PromptCaps) -> Result<Vec<PromptPart>, ComposeError>` in `coris_agent`. `PromptPart` is Coris's own type; only `acp.rs` turns it into `ContentBlock`s.

- Quotes come first: each becomes one text part, `"> line"` per line, followed by a blank line (FR-008).
- The typed text comes next. Skill tokens are written as their text, and mention chips as their label (`@orders.rs:40–43`) where they stand, so the sentence reads naturally.
- Each attachment and mention follows as its own part:

  | Item | With embedded context | Without |
  |---|---|---|
  | Text file ≤ 1 MB | `Resource` (text, `file://` URI) | `ResourceLink` |
  | Other file (binary, not an image) | `ResourceLink` | `ResourceLink` |
  | Image ≤ 5 MB, agent takes images | `Image` (base64) | `Image` (base64) |
  | Image, agent does not take images | `Err(ImageUnsupported)`; Send is disabled (US4.5) | same |
  | File, file range or symbol mention | `Resource` (its text) | `ResourceLink` |
  | Session, problems, changes or terminal mention | `Resource` (`coris://…` URI, Markdown text) | hidden (US5.4) |
  | URL mention | `ResourceLink` with the URL; Coris never fetches it (FR-010) | same |

- `base64` 0.22 becomes a workspace dependency of `coris_agent`. It is already in `Cargo.lock` through `gpui`, so the build does not grow.

**Alternatives considered**: inlining file contents into the text. That is a capability imitation (FR-018), and it loses the URI.

## R5. Edit by fork at a cursor (US2.6–7, FR-006; Clarifications Q1)

The adapter announces fork points with `cursor_update` once the client advertises `session.cursors`. Each update has:
- `cursorId`: `before:<uuid>` for the point before a user message, or `after:<uuid>` for the end of the conversation;
- `capabilities.fork = {}`;
- an `anchor`: `user_message { messageId, position: before }`, or, for a message the client does not hold, an anchor after the last entity the client holds (`agent_message`, `tool_call`, `compaction`).

`session/fork { sessionId, cursorId, cwd }` returns a new agent session whose history ends before the cursor.

**Decision**:
- A new `Update::Cursor { id, anchor, fork: bool }`. `Conversation::apply` attaches the cursor to the user entry it is directly before:
  - for a `user_message` anchor with `before`, the user entry with that `message_id`;
  - for an `after` anchor of any other entity, the first user entry following that entity.
- A later update with `fork` absent or removed clears the attachment.
- A user entry with a fork cursor shows Edit; every other user entry does not.
- Cursors announced during a `session/load` replay are kept even though the replayed entries are dropped (027 R7). They are matched by `message_id` against Coris's saved entries, which recorded the echo's id (R2).
- A restored session that has not reconnected has no cursors, so Edit stays hidden until the agent announces them again.
- `AgentProcess::fork(source, new_session, cursor, workdir)` sends `session/fork` and opens the new Coris session on the returned id. It never omits `cursorId` (FR-006: no fork at the latest position in its place).

**Note**: the adapter also offers `_session/rewind` at the same cursors, but only for JetBrains AIR clients. The spec keeps rewind out of scope, and this does not change that.

## R6. Turn header and footer (US2.4–5, FR-005)

**Decision**: the driver records a `TurnRecord { started_at, ended_at, steps, model, cost }` at each turn's end, carried on `Entry::TurnEnd`.

- **steps**: the tool calls of the turn.
- **model**: the current value of the session's model `ConfigChoice` at the end of the turn. ACP's `usage_update` has no model field, so the model is what the agent reported through its config options.
- **cost**: the session cost from the last `usage_update` after the turn minus the one before it, only when both exist and share a currency (spec Assumptions).

The header "Completed N steps in T ›" is drawn from the record and folds the turn's tool groups (US2.4). A turn with no tool calls has no header.

## R7. Session mention content (US5.3; Clarifications Q2)

**Decision**: a pure `session_context(&SavedSession) -> String` in `coris_agent`. It builds Markdown from:
- the title;
- the latest `Compaction` entry's summary, when one was reported;
- the last `Agent` entry's text.

It reads only Coris's saved copy, so no agent is contacted. With no agent reply, only the title (and summary) is sent.

## R8. Clear, Archive and "(before clear)" (US6.5–7, 12–14; Clarifications Q3, Q4)

**Decision**:
- **Clear**:
  1. Coris saves a copy of the session as a new `SavedSession`: a new `SessionId`, title "<title> (before clear)", `closed = true`, `read_only = true`, and the same `agent_session_id`.
  2. It closes the agent's conversation (`session/close` when advertised; otherwise forgets it locally, as today).
  3. It opens a new conversation (`session/new`) for the same `SessionId` and empties the conversation, review, queue and cursors.

  The agent's old conversation is never deleted.
- A `read_only` session opens from the saved copy and never connects. The UI offers Export and Delete session, not Unarchive (spec US6.7).
- **Archive** is 027's `close`. The history labels `closed` sessions "Archived" and offers Unarchive, which calls the existing reopen. No new flag (FR-017).

## R9. Compaction (US6.8–11, FR-016)

The adapter sends:
- `compaction_update { compactionId, status: in_progress | completed | failed | cancelled, summary? }`;
- `compaction_summary_chunk { compactionId, content }`.

Neither has token counts.

**Decision**:
- A new `Entry::Compaction { id, status, summary, before, after }`. `in_progress` sets the status line to "Compacting…".
- **before** is the context `used` of the last `usage_update` before `in_progress`; **after** is the first one after `completed`. Both are counts the agent reported, so FR-016 holds. If either is missing, the divider shows "Context compacted" alone.
- Compact is offered when the agent's commands include one named `compact`. ACP has no marker for it, so the name is the convention. It is sent as the prompt `/compact`.
- "Context N% full" is computed by a pure `context_fill(&SessionUsage) -> Option<u8>`, from 85 (FR-016).

## R10. Composer: chips, tokens, paste and drop (US4, US5)

`gpui-kit` 0.13 provides what the composer needs:
- `Textarea` inline tokens (`InlineToken { id, text, label }`, `replace_range_with_token`, `tokens()`, `set_tokens`). These are atomic for the caret and delete (US5.8).
- `Textarea::on_paste(|&ClipboardItem| -> bool)` for images and copied files.
- `ExternalPaths` for drops (`on_drop::<ExternalPaths>`).
- `ClipboardEntry::Image` with `ImageFormat::mime_type()`.

**Decision**:
- The composer's model is a core `Draft { text, tokens: Vec<DraftToken { range, kind: Skill(name) | Mention(Mention) }>, quotes, attachments }`. The view mirrors it with gpui-kit tokens.
- The trigger rules are pure functions in `coris_agent::compose`, tested there:
  - `trigger_at(text, caret) -> Option<Trigger { Mention | Skill, start, query }>`: "@" or "/" at the start or after whitespace, never inside a word or path;
  - filtering across kinds.
- Editor copies are recognised by `EditorCopy { path, range, text }`, which the editor records on Copy. A paste whose text equals it becomes a file-range chip (US5.7).
- Pasted images are kept in memory only. A queued or failed message restored after a restart shows such an image as "no longer available", and Send stays blocked until it is removed (spec Edge Cases, missing attachment).

## R11. Mention sources in this build (US5.1, FR-010)

| Kind | Source today | Decision |
|---|---|---|
| Files | the workspace tree (`coris_project`) | offered |
| Symbols, Problems | `coris_lsp` is a stub until M2 | not listed (US5.1 already hides them without a running language server) |
| Sessions | saved sessions of the folder | offered when the folder has another session |
| Changes | `coris_git` has `diff(path, side)` per file and no diff against a commit | add `Repository::diff_to(rev) -> Vec<FileDiff>` (working tree against a commit, through `git2`); base = the worktree's base branch, else `HEAD`; Markdown via `patch_text` |
| Terminal | `coris_terminal` exposes only the visible screen | add `Terminal::last_lines(n)` over scrollback and screen; 200 lines (spec Deviations) |
| URL | the typed text | offered |

Resolution is `compose::resolve_mention`, a pure function tested in `coris_agent`; the UI only gathers each mention's `MentionInput` (constitution I).

## R12. Selection menu and Quote (US3)

`gpui-base`'s `TextViewState::selected_text()` gives the selection of one `TextView`. Each agent reply is one `TextView`, so a selection inside one reply is the only case that yields a quote. A selection spanning entries (window selection) gives Copy only (US3.2).

**Decision**: the right-click menu is built like the existing hand-made menus (`graph_view.rs`), with a backdrop and `anchored`. Quote takes `selected_text()` of the reply's `TextView`.

## R13. Transcript Markdown, copy and export (US2.2, US6.3–4, FR-014)

**Decision**: pure functions in `coris_agent::transcript`:
- `entry_markdown(&Entry)`;
- `to_markdown(&SessionInfo, &[Entry]) -> String`, in the format of US6.4. Thoughts and diffs are left out; there is one line per tool call: verb, target, outcome.

Copy transcript and Export use the same function on Coris's saved entries (FR-014). A 2,000-entry session builds in one pass, which is well under the 1 s target (SC-005).

## R14. Persistence

`SavedSession` `VERSION` goes to 2. New fields use `#[serde(default)]` so version 1 still loads.

- **On `SessionInfo`**: `title_set_by_user`, `read_only`, and `queue: MessageQueue` (rows and paused flag).
- **On user entries**: the `OutgoingMessage` (quotes, attachments by name, size and path, mention labels and targets), the state (a `Sending` entry is saved as `Failed { "Coris was closed" }`), and `message_id`. Cursors are not saved, because the agent announces them again.
- **On `TurnEnd`**: the record.
- **New**: `Compaction` entries.

The `agent_session` table is unchanged, since the JSON is opaque to it.
