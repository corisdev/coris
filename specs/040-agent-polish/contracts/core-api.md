# Contract: core API (`coris_agent`)

These are public additions. No ACP type appears in them.

```rust
// conversation.rs
pub enum Entry { /* … */ Question(QuestionRequest) }
pub enum Update { /* … */ Question(QuestionRequest), QuestionState(RequestId, QuestionState) }
impl Conversation {
    pub fn pending_questions(&self) -> usize;
    /// The oldest pending permission or question, so the UI can pick the right chip.
    pub fn oldest_pending(&self) -> Option<Pending<'_>>;   // Pending::Permission | Pending::Question
}
impl QuestionRequest {
    pub fn reply(&self, reply: Reply) -> FormReply;
    pub fn folded_lines(&self) -> Vec<(String, String, Option<String>)>; // header, answer, note
}
impl FormField { pub fn check(&self, value: &FieldValue) -> Result<(), String>; }

// driver.rs (AgentHandle)
pub fn answer(&self, session: SessionId, request: RequestId, reply: Reply);
pub fn opened_link(&self, session: SessionId, request: RequestId);

// lib.rs
pub struct TurnTokens { pub input: u64, pub output: u64, pub thought: Option<u64>,
                        pub cache_read: Option<u64>, pub cache_write: Option<u64> }
/// `Some(true)` for `/remote-control [name]`, `Some(false)` for `/remote-control off`.
pub fn remote_control(prompt: &str) -> Option<bool>;

// transcript.rs
pub fn context_report(text: &str) -> Result<ContextReport, String>;
pub fn squares(report: &ContextReport) -> [Square; 100];
pub fn tool_usage(conversation: &Conversation) -> ToolUsage;
pub fn context_tip(report: &ContextReport, tools: &ToolUsage, fill: u8) -> Option<Tip>;
pub fn reopen_notice(usage: &SessionUsage) -> Option<ReopenNotice>;

// driver.rs (AgentHandle)
/// Runs a local command (`/context`, `/mcp disable x`) without touching the transcript.
pub fn hidden(&self, session: SessionId, text: String,
              reply: impl FnOnce(Result<String, HiddenError>) + Send + 'static);

// testing.rs (feature test-support)
impl Script { pub fn after_prompt(self, steps: Vec<(Duration, Step)>) -> Self; }
impl Step {
    pub fn ask(id: &str, questions: &[TestQuestion]) -> Step;   // form elicitation with tool_call_id
    pub fn form(fields: &[TestField]) -> Step;                  // MCP-style form
    pub fn link(url: &str, id: &str) -> Step;
    pub fn complete_link(id: &str) -> Step;
}
impl Script { pub fn local_command(self, name: &str, answer: &str) -> Self; } // answered without echo
```

## ACP mapping (`acp.rs` only)

| ACP | Coris |
|---|---|
| `ClientCapabilities.elicitation { form, url }` | always announced |
| `elicitation/create` Form, scope with `tool_call_id`, `question_<n>` keys | `QuestionBody::Questions` |
| `elicitation/create` Form, other | `QuestionBody::Form`, or `Unsupported` |
| `elicitation/create` Url | `QuestionBody::Link` |
| `oneOf` / `anyOf` `EnumOption { const, title, description, _meta["_claude/askUserQuestionOption"].preview }` | `QuestionOption` |
| `FormReply::Accept(map)` | `ElicitationAction::Accept { content }` |
| `FormReply::Decline` / `Cancel` | `Decline` / `Cancel` |
| `responder.cancellation()` | `QuestionState::Withdrawn` |
| `elicitation/complete` | `QuestionState::Completed` |
| `PromptResponse.usage { input, output, thought, cached_read, cached_write }` | `TurnTokens` |
