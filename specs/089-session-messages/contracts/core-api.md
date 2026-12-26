# Contract: core

## `coris_agent::between`

```rust
pub const SERVER: &str = "coris";
pub struct Peer { pub id: SessionId, pub title: String, pub agent: String }
pub enum SessionCall { .. }                       // data-model.md
pub struct SessionStep { .. }
impl SessionStep {
    pub fn answer(&self) -> (String, bool);       // what the agent is told, and whether it is an error
    pub fn words(&self) -> Words;                 // before, name, after, note: "You denied it. The agent was told."
}
pub fn tools() -> Vec<ToolSpec>;                  // name, description, input schema
pub fn parse(tool: &str, arguments: &Value) -> Result<Asked, String>;   // the call and the id it names

pub struct World<'a> { pub sessions: &'a [&'a SessionInfo], pub values: &'a PermissionValues, pub trusted: bool }
pub struct Sender<'a> { pub session: &'a SessionInfo, pub turn: u32 }

impl Between {
    pub fn decide(&mut self, from: Sender, asked: &Asked, request: RequestId, world: &World) -> Verdict;  // Ask, Hold, Go(By), No(Why)
    pub fn answer(&mut self, from: Sender, asked: &Asked, request: RequestId, answer: Answer, world: &World) -> Verdict;      // the user pressed
    pub fn stamp(&mut self) -> u64;               // SessionStep.at
    pub fn gone(&mut self, from: &SessionId, request: RequestId);  // the agent does not wait any more
    pub fn sent(&mut self, from: &SessionId, to: &SessionId);
    pub fn user_wrote(&mut self, session: &SessionId);
    pub fn resume(&mut self, a, b) -> Vec<Held>;  // Continue: the held calls that go now
    pub fn stop(&mut self, a, b) -> Vec<Held>;    // Stop Messages: the held calls that do not go
    pub fn forget(&mut self, session: &SessionId) -> Vec<Held>;
    pub fn exchanges(&self, session: &SessionId) -> Vec<Exchange>;  // for the line over the message box: other, count, held
    pub fn tell(&mut self, sender: &SessionId, note: String);
    pub fn notes(&mut self, sender: &SessionId) -> Option<String>;
}

pub fn receive(to: &SessionInfo) -> Receive;      // Now, Queue, BehindAnswer, Keep, No(Why): the table of User Story 6
pub fn cannot_take(to: &SessionInfo) -> Option<&'static str>;           // why the user cannot put text there
pub fn state_word(s: &SessionInfo) -> &'static str;  pub fn folder_name(s: &SessionInfo) -> String;
pub fn list(from: &SessionInfo, world: &World) -> (String, usize);      // the answer, and how many
pub fn read(of: &Peer, entries: &[Entry], last: usize) -> (String, usize);
pub fn source_line(from: &FromSession) -> String; // research R7
pub fn handed(text: &str, from: &Peer) -> String; // the quote of User Story 1
pub struct Loss { .. }  impl Loss { pub fn lines(&self) -> Vec<(String, String)>; pub fn with_worktree(&self) -> Option<String>; pub fn same(&self, now: &Loss) -> bool }
```

## `coris_agent::driver`

`SessionEvent::SessionCall { request, tool_call, asked }`: a call of the session. `SessionEvent::CallGone(request)`: the agent does not wait for it any more.

`AgentProcess::show_step(session, step)`: the call waits, with this entry. `AgentProcess::end_call(session, step, text, error)`: the entry in its last state, and
the answer. A turn that is stopped, a session that is closed or cleared, and a process that ends settle what waits as `TurnEnded`.

`McpLaunch.own: bool`: Coris gives its server. `AgentCaps.sessions: bool`: the agent takes it.

## `coris_agent::permissions`

`Action::{SessionRead, SessionMessage, SessionRename, SessionArchive}`; `Action::never_allow()` for the second and the last.
`PermissionValues::for_sessions(action) -> Level`: the level with the mode.
