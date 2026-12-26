# Contract: core API and the tool

## The tool `split_work`

```json
{ "reason": "The API, the page and the docs do not touch the same files.",
  "parts": [ { "title": "Refund endpoint", "prompt": "…", "agent": "Codex" } ] }
```

`parts` is an array of 2 to 4 objects; `agent` may be missing. The description tells the agent what a part does not know: this conversation and its
uncommitted changes; that a part should commit its work; that the user is asked; that results come as a message of their own, once, so it must not wait.

Answers:

| Case | Text |
|---|---|
| Started | "Started 2 of 3 parts." with agent, branch and session id of each, those that did not start with the reason, what the user changed, and "Their results come as one message when all are done. Do not wait for them in this turn." |
| None started | error, each reason |
| Refused, denied, expired | error, "Not started: …" with the words of the chat |

## `coris_agent::split`

```rust
impl Draft {
    pub fn new(proposal: &Proposal, ground: Ground, mode: Mode, prefix: &str, agent: impl FnMut(Option<&str>) -> PartAgent) -> Draft;
    pub fn left(&self) -> usize;
    pub fn can_start(&self) -> bool;
    pub fn changes(&self, proposal: &Proposal) -> Option<String>;
    pub fn approved(&self, at: u64) -> Split;
}
impl Split {
    pub fn state(&self, part: usize, seen: Option<Seen>) -> PartState;
    pub fn is_open(&self, sessions: &[&SessionInfo]) -> bool;
    pub fn due(&self, states: &[PartState]) -> bool;
    pub fn line(&self, states: &[PartState]) -> String;      // "3 parts · 1 done, 2 stopped"
    pub fn restored(&mut self);
}
impl Results { pub fn text(&self) -> String; pub fn title(&self) -> String; }
```

`Seen` is what the interface reads of a part's session: `info`, `setup: Option<SetupSeen>`, `sending`.

## `coris_agent::between`

`Between::decide` gets `SessionCall::Split`: not trusted, set to Deny, a part, an attempt, the count, an open split, denied in this turn; else `Ask`,
never `Go`. `Between::answer(…, Answer::Once)` runs the same rules again. `Answer::Deny` is kept for the turn.

## `AgentSessions` and `Shell` (`coris_ui`)

```rust
AgentSessions::parts_of(&self, lead: &SessionId) -> Vec<PartState>
AgentSessions::send_results(&mut self, lead: &SessionId, cx)     // Send Results Now
AgentSessions::stop_parts(&mut self, lead: &SessionId, cx)       // Stop All Parts
Shell::start_parts(&mut self, lead: &SessionId, request: RequestId, window, cx)
Shell::try_part_again(&mut self, lead: &SessionId, part: usize, window, cx)
Shell::archive_parts(&mut self, lead: &SessionId, window, cx)
```
