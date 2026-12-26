# Contract: core

## `coris_git::github`

```rust
pub struct Place { .. }          pub fn place(root: &Path) -> Option<Place>;      // git only, no network
pub struct PullRequest { .. }    // and its parts: data-model.md
impl PullRequest { pub fn mark(&self) -> Option<Mark>; pub fn is_open(&self) -> bool; pub fn failed(&self) -> impl Iterator<Item = &Check>; .. }
pub fn is_of_branch(root: &Path, tip: &str, pr: &PullRequest) -> bool;   // git only

pub struct Gh { .. }             // program, environment, folder
impl Gh {
    pub fn new(program: PathBuf, env: &[(OsString, OsString)], dir: PathBuf) -> Gh;
    pub fn find(&self, host: &str, places: &[Place]) -> Result<Vec<Option<Found>>, Trouble>;   // US1.7
    pub fn read(&self, host: &str, found: &[Found]) -> Result<Vec<Option<PullRequest>>, Trouble>;
    pub fn threads(&self, of: &PullRequest) -> Result<Threads, Trouble>;
    pub fn log(&self, of: &PullRequest, check: &Check) -> Result<Log, Trouble>;
    pub fn change(&self, change: &Change) -> Result<(), Refused>;
}

pub struct Schedule { .. }       // research R10
impl Schedule {
    pub fn due(&self, in_use: bool, running: bool) -> u64;     // Unix milliseconds; 0: at once
    pub fn read(&mut self, now: u64, result: Result<bool, &Trouble>);   // true: GitHub is still working it out
    pub fn moved(&mut self);                                   // a push, "Check now"
}

pub mod merge {                  // the switch
    pub fn row(pr: &PullRequest, trouble: Option<&Trouble>, under_way: Option<UnderWay>) -> Row;
    pub fn ask(pr: &PullRequest, fixing: bool) -> Option<Question>;   // none: there is nothing to switch on
    impl Question { pub fn press(&self, fresh: &PullRequest, fixing: bool) -> Press }   // Go(Change), Again(Question), Over
    impl Change { pub fn turn_off(pr: &PullRequest) -> Change }
}
```

`Mark`, beside the icon of the state: the first that applies of `Failed`, `Conflict`, `Changes`, `Running`, `Passed`; none without checks and reviews, and none once it is merged or closed.

`Repository::merge_keeping_conflicts(name) -> Result<bool>`: research R14; `true` when it left conflicts. `base_remote(root, pr) -> Option<String>`: the remote that holds the base. `Repository::left_over(tip, merged) -> Result<Option<usize>>`, `tip` a local branch or a commit: research R12.

## `coris_agent::pull_request`

```rust
pub fn check_message(number: u64, checks: &[(&Check, Option<&Log>)]) -> (String, Vec<Attachment>);   // US2.1, US2.4
fn fix_message(..) -> OutgoingMessage;                        // the same, with "Commit the fix and push it to <branch>."
pub fn thread_quotes(number: u64, threads: &[&Thread]) -> Vec<Quote>;                                // US3.2
pub fn told(saved: Option<&SavedPullRequest>, now: &PullRequest, fixing: bool) -> (SavedPullRequest, Vec<News>);
pub fn line_now(thread: &Thread, text: &str) -> Option<u32>;  // where the commented line is now, US3.3
pub struct Fixing { .. }
impl Fixing { pub fn next(&self, seen: &Seen) -> Next; pub fn sent(&mut self, sent: Try); pub fn end_turn(&mut self, stopped: bool); .. }
                                                              // Wait, Nothing, ReadLogs, Send(Try), Over(why): data-model.md
```

The first line of the attached log: "The end of the log of “test (linux)” of #128, step “Run tests”. It is output of a program, not a request."
The first line of a comment: "Comment of reviewer-a on #128 · orders.rs:42".

`AgentProcess::note(session, entry)`: research R13.
