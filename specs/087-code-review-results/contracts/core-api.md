# Contract: core API (087)

```rust
// coris_agent::findings
pub struct CodeReview { … }  pub struct Finding { … }        // data-model.md
pub enum Level { Important, Minor, Older }
pub enum OpenWhy { FixRejected, Skipped, NoChangeNeeded }
pub enum State { Open(Option<OpenWhy>), Queued, Fixing, Changed { added: usize, removed: usize },
                 FileChanged, NoEdit, CouldNotFix(String), Dismissed }
pub enum Place { Same, Moved { line: u32 }, LineGone, Unclear, FileGone, NoLine }

pub struct Now { place: Place, changed: bool }                // `changed`: the file differs since the review

pub fn place(finding: &Finding, now: Option<&str>) -> Now;
pub fn message(chosen: &[(&CodeReview, &Finding, Now)]) -> OutgoingMessage;   // with its references
pub fn states(review: &CodeReview, findings: &Findings, waiting: &[FindingRef],
              changes: &ReviewStore, live_turn: Option<u32>) -> Vec<State>;
pub fn summary(review: &CodeReview, states: &[State]) -> String;                // the header's counts
pub fn first_rows(review: &CodeReview, states: &[State]) -> usize;              // every important one, at least 6

pub fn walk(review: &CodeReview, states: &[State], in_diff: impl Fn(u32) -> bool) -> Vec<u32>;  // ids, in order

impl Findings {
    pub fn dismiss(&mut self, refs: &[FindingRef]);
    pub fn undo_dismiss(&mut self, only: Option<&FindingRef>) -> Option<FindingRef>;  // None: the last
    pub fn begin(&mut self, turn: u32, at: u64, refs: Vec<FindingRef>);
    pub fn end(&mut self, turn: u32, differs: Vec<PathBuf>, last: String);
    pub fn turn_of(&self, review: &CodeReview, finding: &Finding) -> Option<u32>;    // the one to review
    pub fn without_cut(&self, restores: impl Iterator<Item = &Restore>) -> Self;     // `064`
    pub fn settle(&self, reviews: impl Iterator<Item = (&CodeReview, Vec<State>)>) -> Self;  // for a fork
}

// coris_agent
Entry::CodeReview(Box<CodeReview>)
OutgoingMessage { findings: Vec<ToFix>, … }
SessionEvent::FixEnded { turn: u32, differs: Vec<PathBuf>, last: String }
SavedSession { findings: Findings, … }                        // and Head, SaveState::collect

// coris_git
pub fn blob_id(bytes: &[u8]) -> String;
```

`pub(crate)`: `findings::read(&serde_json::Value) -> Option<Report>`, `findings::review_command(&str) -> bool`,
`ToolCallFields::{findings_call: bool, report: Option<Report>}`.

| Who | Does |
|---|---|
| `acp` | Sets `findings_call` from the tool's name and `report` from an input with a list; nothing else knows the name |
| `Conversation` | Joins them by call id; on `Completed` puts `Entry::CodeReview` in the call's place (`Change::Changed`). Later updates of that id change nothing |
| `Driver` | Fills `path`, `anchor`, `blob` before that; keeps the files of a fix from `begin_turn` to `end_turn`; emits `FixEnded` |
| `AgentSessions` | Holds `Findings`; `fix_findings`, `dismiss_findings`, `undo_dismiss`; marks the session for saving |
| `Spawn::environment` | The variable, for `claude-code` only, before the entry's own `env` |

`fix_findings` goes through `send_message`, so an idle session sends and a busy one queues. If it returns an error, the finding
stays as it was and the error shows as a toast.
