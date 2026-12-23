# Contract: `coris_agent` (069)

Names may change while implementing; the guarantees may not. No ACP or `markdown` type is public
(constitution V).

## `coris_agent::plan`

```rust
pub struct PlanReview { /* data-model.md */ }
pub enum PlanState { Shown, Waiting, Approved, ChangesAsked, NotAnswered }
impl PlanReview {
    pub fn state(&self) -> PlanState;
    pub fn title(&self) -> String;       // "Plan" without a leading heading
    pub fn body(&self) -> &str;          // the text without that heading
    pub fn chosen(&self) -> Option<String>; // "asks for edits", for an approved plan
}

pub enum Care { AsksEdits, AcceptsEdits, Alone, AsksNothing, Unknown }   // in the order of FR-004
pub struct Choice { pub option: String, pub care: Care, pub label: String, pub detail: Option<&'static str> }
pub struct Choices { pub allow: Vec<Choice>, pub refuse: Option<String> }
/// `allow` from most to least careful; the first is the main button.
pub fn choices(options: &[PermissionOption]) -> Choices;

pub struct Round { pub number: u32, pub previous: Option<usize> }
/// `None` for an entry that is no plan, or a plan only shown.
pub fn round(entries: &[Entry], ix: usize) -> Option<Round>;
/// The tool calls that plan entries name: the chat does not draw them.
pub fn plan_calls(entries: &[Entry]) -> Vec<&str>;

pub fn parts(text: &str) -> Vec<Part>;
pub fn drawn_lines(parts: &[Part], columns: usize) -> usize;
/// The leading parts that fill `lines`.
pub fn head<'a>(text: &'a str, parts: &[Part], columns: usize, lines: usize) -> &'a str;

pub enum Mark { Same(usize), Changed { old: usize, new: usize }, Added(usize), Removed(usize) }
pub fn compare(old: &[Part], new: &[Part]) -> Vec<Mark>;                 // in reading order
pub fn change_line(marks: &[Mark], previous: u32) -> Option<String>;     // "2 changed, 1 removed since plan 1"; None without a change

impl PlanComments {
    pub fn add(&mut self, plan: u64, part: usize, quote: String, text: &str) -> Option<u32>;
    pub fn edit(&mut self, id: u32, text: &str) -> bool;
    pub fn delete(&mut self, id: u32) -> bool;
    pub fn discard(&mut self, plan: u64);
    pub fn get(&self, id: u32) -> Option<&PlanComment>;
    pub fn of(&self, plan: u64) -> Vec<&PlanComment>;                    // in the order of the plan
    pub fn drafts(&self, plan: u64) -> usize;
    pub fn sent(&self, plan: u64) -> usize;
    pub fn message(&self, plan: u64) -> Option<String>;                  // comment-message.md
    pub fn mark_sent(&mut self, plan: u64);
}
```

- `choices` never leaves out an allowing option and never changes an id (FR-003).
- `compare` names every new part once, and every old part once.

## `Conversation`

```rust
pub fn waiting_plan(&self) -> Option<(usize, &PlanReview)>;
pub fn newest_plan(&self) -> Option<(usize, &PlanReview)>;
pub fn plan_at(&self, at: u64) -> Option<(usize, &PlanReview)>;
```

- `pending_permissions`, `oldest_pending`, `permission` and `cancel_pending` include plan requests.
- At most one plan waits per session.
- The to-do list (`Entry::Plan`) changes only through `Update::Plan` and `PlanRemoved`.

## `MessageQueue`

```rust
/// The next message sent, before every other row; several keep their order.
pub fn push_next(&mut self, message: OutgoingMessage) -> u32;
```

- `after_turn` hands out such a row for every outcome, also when paused. Whether the other rows are
  paused afterwards is as without it.
- One call hands out at most one row.
- A row the agent refused (`send_failed`) is an ordinary row again: it is never sent in a loop.

## `AgentProcess`

```rust
/// `None` answers Cancelled. Ignored when the request no longer waits or the
/// option was not offered.
pub fn decide(&self, session: &SessionId, request: RequestId, option: Option<String>);
```

- `None` counts as the user's answer: a plan becomes `ChangesAsked`.
- After a plan refused outside any turn, `TurnEnded` follows.
- No path of the driver answers a `PermissionKind::Plan` request with an allowing option except
  `decide`.

## `coris_agent::testing`

- `Step::plan_text(id, text)`: a `plan_update` of type `markdown`.
- `Step::ask_plan(tool_call, plan, options)`: a `switch_mode` request with `rawInput.plan`, branches as
  `AskPermission`. Without a plan: the shape of EnterPlanMode.
- Ready option lists `claude_plan_options(...)` and `codex_plan_options()` with the ids, labels and
  kinds of R0, and a way to end the turn as cancelled after the refusal.
