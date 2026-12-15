# Data model: Agent chat polish

These are all Coris types in `coris_agent`. ACP types stay in `acp.rs` (constitution V).

## QuestionRequest (`conversation.rs`, new `Entry::Question`)

| Field | Type | Notes |
|---|---|---|
| `id` | `RequestId` | Shares the id space of permissions |
| `source` | `QuestionSource` | `Agent { tool_call: Option<String> }` or `McpServer` |
| `message` | `String` | The request's message |
| `body` | `QuestionBody` | See below |
| `state` | `QuestionState` | See below |
| `asked_at` | time | Used for "oldest first" and the folded line's time |

**`QuestionBody`**:
- `Questions(Vec<Question>)`
- `Form(Vec<FormField>)`
- `Link { url: String, elicitation_id: String }`
- `Unsupported`

**`Question`**:

| Field | Type | Notes |
|---|---|---|
| `key` | `String` | `question_<n>` |
| `header` | `String` | Shown on the question's chip |
| `text` | `String` | |
| `options` | `Vec<QuestionOption>` | |
| `several` | `bool` | True when the question allows several answers |
| `other_key` | `Option<String>` | `question_<n>_custom` |

**`QuestionOption`**:

| Field | Type | Notes |
|---|---|---|
| `value` | `String` | Sent back unchanged |
| `label` | `String` | "(Recommended)" removed |
| `description` | `Option<String>` | |
| `recommended` | `bool` | |
| `preview` | `Option<String>` | |

**`FormField`**:

| Field | Type | Notes |
|---|---|---|
| `key` | `String` | |
| `title` | `String` | |
| `description` | `Option<String>` | |
| `required` | `bool` | |
| `kind` | `FieldKind` | See below |

**`FieldKind`**:
- `Text { min, max, pattern }`
- `Number { integer, min, max }`
- `Choice { options: Vec<(value, title)> }`
- `Choices { options, min, max }`
- `Check`

Every kind carries an optional default.

**`QuestionState`**:
- `Pending`
- `Answered { answers: Vec<Answer>, at }`
- `Dismissed { at }`: Esc, or a message sent instead
- `Declined { at }`: MCP form
- `Withdrawn`: cancel, close or crash
- `Opened`: link clicked, waiting for completion
- `Completed`: link

## Answer

| Field | Type | Notes |
|---|---|---|
| `key` | `String` | The question's key |
| `picks` | `Vec<String>` | The picked option values |
| `other` | `Option<String>` | Trimmed. Empty is `None`. |

- **Skipped** = no picks and no other. A skipped question is left out of the reply.
- **Note** = the question is single choice, has one pick, and has `other`. The folded line shows
  the other text in grey after the answer.

`QuestionRequest::reply(&self, Reply) -> FormReply`, where `Reply` is one of:
- `Submit(Vec<Answer>)`
- `Form(BTreeMap<String, FieldValue>)`
- `Dismiss`
- `Decline`
- `Cancel`

`FormReply` is one of:
- `Accept(BTreeMap<String, FieldValue>)`
- `Decline`
- `Cancel`

`FieldValue` is one of: `Text`, `Integer`, `Number`, `Bool`, `Texts`.

**Validation** (`FormField::check(&FieldValue) -> Result<(), String>`): required, range, length,
pattern, and membership in the options. Send is disabled while any check fails.

**State transitions**:

```text
Pending ─Submit──▶ Answered
Pending ─Esc / message instead / Decline─▶ Dismissed | Declined
Pending ─responder cancelled, turn cancel, close, crash─▶ Withdrawn
Pending(Link) ─Open in browser─▶ Opened ─elicitation/complete─▶ Completed
```

Every state except `Pending` and `Opened` is final. A final card cannot be answered.

## SessionUsage additions (`lib.rs`)

| Field | Type | Notes |
|---|---|---|
| `last_turn` | `Option<TurnTokens>` | From the end-turn usage |
| `session_tokens` | `Option<TurnTokens>` | Sum over the turns |

- `TurnTokens` = `{ input, output, thought: Option, cache_read: Option, cache_write: Option }`.
- Both fields use `#[serde(default)]`, so the saved version is unchanged.

## ContextReport (`transcript.rs`, parsed from `/context`)

| Field | Type | Notes |
|---|---|---|
| `used`, `size` | `u64` | As printed; the panel prefers `SessionUsage.context` when newer |
| `autocompact_at` | `Option<u64>` | "Compacts automatically at about 155k" = size − buffer |
| `categories` | `Vec<(Category, u64)>` | `SystemPrompt`, `SystemTools`, `McpTools`, `MemoryFiles`, `Skills`, `Messages`, `Free`, `AutocompactBuffer`, `Other(String)` |
| `mcp_servers` | `Vec<McpServerUsage { name, tools: Vec<String>, tokens }>` | |
| `memory_files` | `Vec<(String, u64)>` | Path and tokens |
| `skills` | `Option<(usize, u64)>` | Count and tokens |
| `at` | time | Shown as "as of" |

`context_report(text) -> Result<ContextReport, String>`. On `Err`, the panel shows the text plain.
`squares(&ContextReport) -> [Square; 100]`: one per 1%, by category; `Free` outlined;
`AutocompactBuffer` hatched. Rounding uses the largest remainder, so there are exactly 100.

## ToolUsage (`transcript.rs`)

| Field | Type | Notes |
|---|---|---|
| `tools` | `Vec<ToolCount { name, calls, tokens }>` | Sorted by tokens. `tokens` is an estimate. |
| `largest` | `Vec<(entry_ix, title, tokens)>` | Top 3 |
| `before_compaction` | `Vec<ToolCount>` | Greyed |

The MCP "used N×" count comes from tool names prefixed `mcp__<server>__`.

## ContextTip

`context_tip(&ContextReport, &ToolUsage, fill) -> Option<Tip>` returns one of:
- `TurnOff { server, tokens }`
- `Compact { frees }`

## Hidden command (`driver.rs`)

`AgentCommand::Hidden { session, text, reply: Reply<Result<String, HiddenError>> }`, where
`HiddenError` is `Busy`, `Unsupported` or `Failed(String)`. While a hidden command runs, the
session holds a `hidden: Option<String>` buffer and its updates bypass the conversation.

## ReopenNotice (`transcript.rs`)

| Field | Type | Notes |
|---|---|---|
| `tokens` | `u64` | |
| `percent` | `u8` | |
| `cost` | `Option<String>` | |

`reopen_notice(&SessionUsage) -> Option<ReopenNotice>` returns `None` when the context is unknown
or zero.

## Remote turn (`driver.rs`, session state)

- `remote_turn: Option<RemoteTurn { since, last_update }>`.
  - Opened by a conversation update while not `prompting`.
  - Closed by a `usage_update`, by 120 s without an update, or when the agent stops.
- `remote_control: bool`: set from `remote_control(prompt_text)` on each sent prompt.
- `refresh_state` gives Running while `prompting || remote_turn.is_some()`.
