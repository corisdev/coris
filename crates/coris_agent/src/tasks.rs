//! Background tasks: the commands and monitors an agent leaves running
//! (`073`).
//!
//! The agent's own list says what a task is and how it ended; nothing here
//! guesses either. One [`TaskList`] holds the tasks of a session with their
//! output. `Debug` never prints a task's name or output, so neither reaches a
//! log.

use std::fmt;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::saved::Marks;

/// Output kept of one task (FR-008).
const OUTPUT_LIMIT: usize = 1024 * 1024;
/// Dropped at once when the limit is passed, so a busy task does not move
/// its whole output for each new line.
const OUTPUT_SLACK: usize = OUTPUT_LIMIT / 16;
/// Output saved of one task.
const SAVED_LINES: usize = 200;
const SAVED_BYTES: usize = 64 * 1024;
/// Output alone is saved at most this often.
const OUTPUT_SAVE_EVERY: Duration = Duration::from_secs(30);
/// Ended tasks listed, and kept without a card in the transcript.
const ENDED_KEPT: usize = 10;

/// The agent's id of a task, unique in its session.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TaskId(pub String);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskKind {
    Command,
    Monitor,
    Other,
}

/// Who or what stopped a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StoppedBy {
    User,
    Agent,
    /// Found running in a saved session.
    CorisClosed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskState {
    Running,
    /// Stop was asked; it still runs.
    Stopping,
    Finished,
    Failed,
    /// It ended and the agent did not say how.
    Ended,
    Stopped(StoppedBy),
    /// The agent went away and nobody can tell.
    NotKnown,
}

impl TaskState {
    /// Still running, as far as anyone knows.
    pub fn is_running(self) -> bool {
        matches!(self, TaskState::Running | TaskState::Stopping)
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackgroundTask {
    pub id: TaskId,
    /// The sub-agent whose task it is.
    pub owner: Option<String>,
    /// The command, else the title of its tool call.
    pub name: String,
    pub kind: TaskKind,
    /// The tool call that has its card.
    pub call: Option<String>,
    pub can_stop: bool,
    pub state: TaskState,
    /// Unix milliseconds.
    pub started_at: u64,
    pub ended_at: Option<u64>,
    /// "exit code 3", or the agent's text.
    pub reason: Option<String>,
    /// The last Stop did not work.
    #[serde(default)]
    pub stop_failed: bool,
    #[serde(default)]
    pub output: TaskOutput,
}

impl fmt::Debug for BackgroundTask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BackgroundTask")
            .field("id", &self.id)
            .field("owner", &self.owner)
            .field("name", &Length(self.name.len()))
            .field("kind", &self.kind)
            .field("call", &self.call)
            .field("can_stop", &self.can_stop)
            .field("state", &self.state)
            .field("started_at", &self.started_at)
            .field("ended_at", &self.ended_at)
            .field("reason", &self.reason.as_ref().map(|r| Length(r.len())))
            .field("stop_failed", &self.stop_failed)
            .field("output", &self.output)
            .finish()
    }
}

/// A text or output by its size only.
struct Length(usize);

impl fmt::Debug for Length {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "‹{} bytes›", self.0)
    }
}

/// What a task wrote, the oldest part cut at the limit.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct TaskOutput {
    #[serde(with = "text")]
    bytes: Vec<u8>,
    cut: bool,
    shared: bool,
    #[serde(skip)]
    end: OutputPlace,
}

/// How far an output was read, for [`TaskOutput::since`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OutputPlace {
    /// How often it began anew.
    turn: u32,
    /// Bytes written since then.
    written: u64,
}

/// Two outputs are the same when they read the same.
impl PartialEq for TaskOutput {
    fn eq(&self, other: &Self) -> bool {
        (&self.bytes, self.cut, self.shared) == (&other.bytes, other.cut, other.shared)
    }
}

impl Eq for TaskOutput {}

/// Bytes saved as text: a list of numbers would take four times the room.
mod text {
    use serde::{Deserialize as _, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&String::from_utf8_lossy(bytes))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        String::deserialize(d).map(String::into_bytes)
    }
}

impl fmt::Debug for TaskOutput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TaskOutput")
            .field("bytes", &Length(self.bytes.len()))
            .field("cut", &self.cut)
            .field("shared", &self.shared)
            .finish()
    }
}

impl TaskOutput {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The start of the output is gone.
    pub fn is_cut(&self) -> bool {
        self.cut
    }

    /// The agent shares what this task writes.
    pub fn is_shared(&self) -> bool {
        self.shared
    }

    /// What was written after `place`, and whether it replaces what was read
    /// until then; `None` reads all that is kept.
    pub fn since(&self, place: Option<OutputPlace>) -> (bool, &[u8]) {
        let more = place
            .filter(|p| p.turn == self.end.turn)
            .and_then(|p| usize::try_from(self.end.written.checked_sub(p.written)?).ok())
            .and_then(|new| self.bytes.len().checked_sub(new));
        match more {
            Some(from) => (false, &self.bytes[from..]),
            None => (true, &self.bytes),
        }
    }

    /// Its end now, to go on from later.
    pub fn end(&self) -> OutputPlace {
        self.end
    }

    /// The agent sent the whole output again.
    pub fn set(&mut self, bytes: &[u8]) {
        // Often it is what is known and some more.
        if let Some(more) = bytes
            .strip_prefix(self.bytes.as_slice())
            .filter(|_| !self.cut)
        {
            return self.push(more);
        }
        self.bytes.clear();
        self.cut = false;
        self.end.turn = self.end.turn.wrapping_add(1);
        self.end.written = 0;
        self.push(bytes);
    }

    pub fn push(&mut self, bytes: &[u8]) {
        self.shared = true;
        self.end.written += bytes.len() as u64;
        self.bytes.extend_from_slice(bytes);
        if self.bytes.len() > OUTPUT_LIMIT {
            self.keep_last(OUTPUT_LIMIT - OUTPUT_SLACK);
        }
    }

    /// Cuts the front to at most `limit` bytes, after a line feed unless the
    /// last line alone is longer.
    fn keep_last(&mut self, limit: usize) {
        let Some(over) = self.bytes.len().checked_sub(limit).filter(|o| *o > 0) else {
            return;
        };
        // From one before, for a cut that falls just after a line feed.
        let start = self.bytes[over - 1..]
            .iter()
            .position(|b| *b == b'\n')
            .map(|i| over + i)
            .filter(|start| *start < self.bytes.len())
            .unwrap_or(over);
        self.bytes.drain(..start);
        self.cut = true;
    }

    /// The end of the output, as it is saved.
    pub fn saved(&self) -> TaskOutput {
        let body = self.bytes.strip_suffix(b"\n").unwrap_or(&self.bytes);
        let start = body
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, b)| **b == b'\n')
            .nth(SAVED_LINES - 1)
            .map_or(0, |(i, _)| i + 1);
        let mut saved = TaskOutput {
            bytes: self.bytes[start..].to_vec(),
            cut: self.cut || start > 0,
            shared: self.shared,
            end: OutputPlace::default(),
        };
        saved.keep_last(SAVED_BYTES);
        saved
    }
}

/// What the agent, or a Stop, changed about one task.
#[derive(Clone, PartialEq, Eq)]
pub enum TaskChange {
    Started(BackgroundTask),
    Updated {
        id: TaskId,
        name: Option<String>,
        can_stop: Option<bool>,
    },
    Stopping(TaskId),
    StopFailed(TaskId),
    Output {
        id: TaskId,
        bytes: Vec<u8>,
        /// The whole output again, not more of it.
        replace: bool,
    },
    Ended {
        id: TaskId,
        state: TaskState,
        reason: Option<String>,
        at: u64,
    },
}

impl TaskChange {
    pub fn id(&self) -> &TaskId {
        match self {
            TaskChange::Started(task) => &task.id,
            TaskChange::Stopping(id)
            | TaskChange::StopFailed(id)
            | TaskChange::Updated { id, .. }
            | TaskChange::Output { id, .. }
            | TaskChange::Ended { id, .. } => id,
        }
    }
}

impl fmt::Debug for TaskChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TaskChange::Started(task) => f.debug_tuple("Started").field(task).finish(),
            TaskChange::Updated { id, name, can_stop } => f
                .debug_struct("Updated")
                .field("id", id)
                .field("name", &name.as_ref().map(|n| Length(n.len())))
                .field("can_stop", can_stop)
                .finish(),
            TaskChange::Stopping(id) => f.debug_tuple("Stopping").field(id).finish(),
            TaskChange::StopFailed(id) => f.debug_tuple("StopFailed").field(id).finish(),
            TaskChange::Output { id, bytes, replace } => f
                .debug_struct("Output")
                .field("id", id)
                .field("bytes", &Length(bytes.len()))
                .field("replace", replace)
                .finish(),
            TaskChange::Ended {
                id,
                state,
                reason,
                at,
            } => f
                .debug_struct("Ended")
                .field("id", id)
                .field("state", state)
                .field("reason", &reason.as_ref().map(|r| Length(r.len())))
                .field("at", at)
                .finish(),
        }
    }
}

/// Why every running task of a session is over at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// Coris ended the session or the agent's process, as the user asked.
    ByUser,
    /// The agent's process exited by itself.
    AgentGone,
    /// The tasks were running in a saved session.
    CorisClosed,
}

/// What a question says of the tasks an action stops.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndingTasks {
    /// Up to three, each on one line.
    pub names: Vec<String>,
    /// How many others.
    pub more: usize,
}

/// `None` when nothing stops: there is nothing to ask about.
pub fn ending(names: &[String]) -> Option<EndingTasks> {
    const NAMED: usize = 3;
    (!names.is_empty()).then(|| EndingTasks {
        names: names
            .iter()
            .take(NAMED)
            .map(|name| crate::one_line(name.trim()))
            .collect(),
        more: names.len().saturating_sub(NAMED),
    })
}

/// The background tasks of one session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TaskList {
    tasks: Vec<BackgroundTask>,
    unsaved: Marks<TaskId>,
    /// Only their output differs from what is saved.
    unsaved_output: Marks<TaskId>,
    output_saved_at: SavedAt,
    /// Cleared with their conversation: what still comes of them is not of
    /// this one.
    gone: std::collections::HashSet<TaskId>,
}

/// When output alone was last saved; says nothing of the tasks, so any two
/// are equal.
#[derive(Debug, Clone, Copy, Default)]
struct SavedAt(Option<Instant>);

impl PartialEq for SavedAt {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for SavedAt {}

impl TaskList {
    /// The tasks of a saved session; those still running stopped when Coris
    /// closed, and nobody knows when.
    pub fn from_saved(mut tasks: Vec<BackgroundTask>) -> Self {
        tasks.sort_by_key(|t| t.started_at);
        let mut list = TaskList {
            tasks,
            ..TaskList::default()
        };
        list.close(End::CorisClosed, 0);
        for task in &mut list.tasks {
            task.ended_at = task.ended_at.filter(|at| *at > task.started_at);
        }
        list
    }

    /// Whether something the user can see changed.
    pub fn apply(&mut self, change: TaskChange) -> bool {
        let id = change.id().clone();
        if self.gone.contains(&id) {
            return false;
        }
        let Some(task) = self.tasks.iter_mut().find(|t| t.id == id) else {
            match change {
                TaskChange::Started(task) => self.tasks.push(task),
                // Its start was missed: the end is still the truth.
                TaskChange::Ended {
                    id,
                    state,
                    reason,
                    at,
                } => self.tasks.push(BackgroundTask {
                    id,
                    owner: None,
                    name: String::new(),
                    kind: TaskKind::Other,
                    call: None,
                    can_stop: false,
                    state,
                    started_at: at,
                    ended_at: Some(at),
                    reason,
                    stop_failed: false,
                    output: TaskOutput::default(),
                }),
                _ => return false,
            }
            self.unsaved.0.insert(id);
            return true;
        };
        let changed = match change {
            TaskChange::Started(new) if task.name.is_empty() => {
                let known = std::mem::replace(task, new);
                task.state = known.state;
                task.ended_at = known.ended_at;
                task.reason = known.reason;
                task.can_stop &= task.state.is_running();
                task.started_at = task.started_at.min(known.started_at);
                if known.output.shared {
                    task.output = known.output;
                }
                true
            }
            TaskChange::Started(new) => update(task, Some(new.name), Some(new.can_stop)),
            TaskChange::Updated { name, can_stop, .. } => update(task, name, can_stop),
            TaskChange::Stopping(_) => {
                let runs = task.state == TaskState::Running;
                if runs {
                    task.state = TaskState::Stopping;
                    task.stop_failed = false;
                }
                runs
            }
            TaskChange::StopFailed(_) => {
                let stopping = task.state == TaskState::Stopping;
                if stopping {
                    task.state = TaskState::Running;
                    task.stop_failed = true;
                }
                stopping
            }
            TaskChange::Output { bytes, replace, .. } => {
                if replace {
                    task.output.set(&bytes);
                } else {
                    task.output.push(&bytes);
                }
                self.unsaved_output.0.insert(id);
                return true;
            }
            TaskChange::Ended {
                state, reason, at, ..
            } => match task.state {
                TaskState::Running | TaskState::Stopping => {
                    // Unless nobody can tell any more.
                    let asked = task.state == TaskState::Stopping && state != TaskState::NotKnown;
                    task.state = if asked {
                        TaskState::Stopped(StoppedBy::User)
                    } else {
                        state
                    };
                    task.reason = reason.filter(|_| !asked);
                    end(task, at);
                    true
                }
                // The result came after the end.
                TaskState::Ended if state != TaskState::Ended => {
                    task.state = state;
                    task.reason = reason;
                    true
                }
                _ => false,
            },
        };
        if changed {
            self.unsaved.0.insert(id);
        }
        changed
    }

    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty()
    }

    pub fn get(&self, id: &TaskId) -> Option<&BackgroundTask> {
        self.tasks.iter().find(|t| t.id == *id)
    }

    /// The task whose card is this tool call's.
    pub fn of_call(&self, call: &str) -> Option<&BackgroundTask> {
        self.tasks.iter().find(|t| t.call.as_deref() == Some(call))
    }

    /// Newest first.
    pub fn running(&self) -> Vec<&BackgroundTask> {
        let mut running: Vec<_> = self
            .tasks
            .iter()
            .rev()
            .filter(|t| t.state.is_running())
            .collect();
        running.sort_by_key(|t| std::cmp::Reverse(t.started_at));
        running
    }

    pub fn running_count(&self) -> usize {
        self.tasks.iter().filter(|t| t.state.is_running()).count()
    }

    /// The last ones that ended, newest first.
    pub fn ended(&self) -> Vec<&BackgroundTask> {
        let mut ended: Vec<_> = self
            .tasks
            .iter()
            .rev()
            .filter(|t| !t.state.is_running())
            .collect();
        ended.sort_by_key(|t| std::cmp::Reverse(t.ended_at.unwrap_or(t.started_at)));
        ended.truncate(ENDED_KEPT);
        ended
    }

    /// For the questions that name what will stop.
    pub fn running_names(&self) -> Vec<String> {
        self.running().iter().map(|t| t.name.clone()).collect()
    }

    /// Every running task is over, for the same reason. Whether there was one.
    pub fn close(&mut self, why: End, at: u64) -> bool {
        let mut changed = false;
        for task in self.tasks.iter_mut().filter(|t| t.state.is_running()) {
            task.state = match why {
                End::ByUser => TaskState::Stopped(StoppedBy::User),
                End::AgentGone => TaskState::NotKnown,
                End::CorisClosed => TaskState::Stopped(StoppedBy::CorisClosed),
            };
            end(task, at);
            self.unsaved.0.insert(task.id.clone());
            changed = true;
        }
        changed
    }

    /// Forgets old tasks without a card. `has_card`: the transcript holds
    /// this tool call.
    pub fn prune(&mut self, has_card: impl Fn(&str) -> bool) {
        let last: Vec<TaskId> = self.ended().iter().map(|t| t.id.clone()).collect();
        let unsaved = &mut self.unsaved.0;
        self.tasks.retain(|t| {
            let keep = t.state.is_running()
                || last.contains(&t.id)
                || t.call.as_deref().is_some_and(&has_card);
            if !keep {
                unsaved.insert(t.id.clone());
            }
            keep
        });
    }

    /// The conversation starts again without them.
    pub fn clear(&mut self) {
        for task in self.tasks.drain(..) {
            self.gone.insert(task.id.clone());
            self.unsaved.0.insert(task.id);
        }
    }

    /// Whether a save now would write something, `take_unsaved` that is.
    pub fn has_unsaved(&self) -> bool {
        !self.unsaved.0.is_empty() || (self.output_is_due() && !self.unsaved_output.0.is_empty())
    }

    fn output_is_due(&self) -> bool {
        self.output_saved_at
            .0
            .is_none_or(|at| at.elapsed() >= OUTPUT_SAVE_EVERY)
    }

    /// The tasks that differ from what is saved, as they are saved; `None`
    /// for one that is gone.
    pub(crate) fn take_unsaved(&mut self) -> Vec<(TaskId, Option<BackgroundTask>)> {
        let mut ids = std::mem::take(&mut self.unsaved.0);
        if self.output_is_due() && !self.unsaved_output.0.is_empty() {
            ids.append(&mut self.unsaved_output.0);
            self.output_saved_at.0 = Some(Instant::now());
        }
        ids.into_iter()
            .map(|id| {
                self.unsaved_output.0.remove(&id);
                let task = self.get(&id).map(|task| BackgroundTask {
                    output: task.output.saved(),
                    ..task.without_output()
                });
                (id, task)
            })
            .collect()
    }

    /// These were not saved after all.
    pub(crate) fn mark_unsaved(&mut self, ids: impl IntoIterator<Item = TaskId>) {
        self.unsaved.0.extend(ids);
    }

    pub(crate) fn mark_all_unsaved(&mut self) {
        self.unsaved
            .0
            .extend(self.tasks.iter().map(|t| t.id.clone()));
    }
}

impl BackgroundTask {
    fn without_output(&self) -> BackgroundTask {
        BackgroundTask {
            id: self.id.clone(),
            owner: self.owner.clone(),
            name: self.name.clone(),
            kind: self.kind,
            call: self.call.clone(),
            can_stop: self.can_stop,
            state: self.state,
            started_at: self.started_at,
            ended_at: self.ended_at,
            reason: self.reason.clone(),
            stop_failed: self.stop_failed,
            output: TaskOutput::default(),
        }
    }
}

fn update(task: &mut BackgroundTask, name: Option<String>, can_stop: Option<bool>) -> bool {
    let name = name.filter(|n| !n.is_empty() && *n != task.name);
    let can_stop = can_stop.filter(|c| *c != task.can_stop && task.state.is_running());
    let changed = name.is_some() || can_stop.is_some();
    if let Some(name) = name {
        task.name = name;
    }
    if let Some(can_stop) = can_stop {
        task.can_stop = can_stop;
    }
    changed
}

fn end(task: &mut BackgroundTask, at: u64) {
    task.ended_at = Some(at.max(task.started_at));
    task.can_stop = false;
    task.stop_failed = false;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(id: &str) -> TaskId {
        TaskId(id.into())
    }

    fn task(name: &str, started_at: u64) -> BackgroundTask {
        BackgroundTask {
            id: id(name),
            owner: None,
            name: format!("run {name}"),
            kind: TaskKind::Command,
            call: Some(name.into()),
            can_stop: true,
            state: TaskState::Running,
            started_at,
            ended_at: None,
            reason: None,
            stop_failed: false,
            output: TaskOutput::default(),
        }
    }

    #[test]
    fn a_question_names_three_tasks_and_counts_the_others() {
        let names = |n: usize| -> Vec<String> { (0..n).map(|i| format!("t{i}")).collect() };
        assert_eq!(ending(&[]), None);
        let of = |n| {
            let ending = ending(&names(n)).unwrap();
            (ending.names.join(","), ending.more)
        };
        assert_eq!(of(1), ("t0".into(), 0));
        assert_eq!(of(3), ("t0,t1,t2".into(), 0));
        assert_eq!(of(4), ("t0,t1,t2".into(), 1));
        let lines = ending(&["\nfor i in 1\ndo x\n".into()]).unwrap();
        assert_eq!(lines.names, ["for i in 1 do x"]);
    }

    /// What still comes of a cleared conversation's tasks is not of the new
    /// one.
    #[test]
    fn a_cleared_task_does_not_come_back() {
        let mut list = TaskList::default();
        list.apply(TaskChange::Started(task("a", 1)));
        list.clear();
        assert!(!list.apply(ended("a", TaskState::Finished, 5)));
        assert!(list.is_empty());
    }

    /// Nobody saw whether the agent did as asked before it went.
    #[test]
    fn a_task_being_stopped_when_the_agent_goes_is_not_known() {
        let mut list = TaskList::default();
        list.apply(TaskChange::Started(task("a", 1)));
        list.apply(TaskChange::Stopping(id("a")));
        list.apply(ended("a", TaskState::NotKnown, 5));
        assert_eq!(list.get(&id("a")).unwrap().state, TaskState::NotKnown);
    }

    fn ended(name: &str, state: TaskState, at: u64) -> TaskChange {
        TaskChange::Ended {
            id: id(name),
            state,
            reason: (state == TaskState::Failed).then(|| "exit code 3".into()),
            at,
        }
    }

    fn output(name: &str, text: &str, replace: bool) -> TaskChange {
        TaskChange::Output {
            id: id(name),
            bytes: text.into(),
            replace,
        }
    }

    fn one() -> TaskList {
        let mut list = TaskList::default();
        assert!(list.apply(TaskChange::Started(task("a", 10))));
        list
    }

    fn state(list: &TaskList) -> TaskState {
        list.get(&id("a")).unwrap().state
    }

    #[test]
    fn each_reported_end_is_final() {
        for end in [
            TaskState::Finished,
            TaskState::Failed,
            TaskState::Stopped(StoppedBy::Agent),
        ] {
            let mut list = one();
            assert!(list.apply(ended("a", end, 50)));
            assert_eq!(state(&list), end);
            let task = list.get(&id("a")).unwrap();
            assert_eq!((task.ended_at, task.can_stop), (Some(50), false));
            assert_eq!(task.reason.is_some(), end == TaskState::Failed);
            assert!(!list.apply(ended("a", TaskState::Ended, 60)));
            assert!(!list.apply(ended("a", TaskState::Finished, 60)));
            assert!(!list.apply(TaskChange::Stopping(id("a"))));
            assert!(!list.close(End::AgentGone, 70));
            assert_eq!(state(&list), end);
            assert_eq!(list.get(&id("a")).unwrap().ended_at, Some(50));
        }
    }

    #[test]
    fn an_end_without_a_result_takes_a_later_one() {
        let mut list = one();
        assert!(list.apply(ended("a", TaskState::Ended, 50)));
        assert!(!list.apply(ended("a", TaskState::Ended, 60)));
        assert!(list.apply(ended("a", TaskState::Failed, 70)));
        let task = list.get(&id("a")).unwrap();
        assert_eq!(task.state, TaskState::Failed);
        assert_eq!(task.reason.as_deref(), Some("exit code 3"));
        assert_eq!(task.ended_at, Some(50));
        assert!(!list.apply(ended("a", TaskState::Finished, 80)));
    }

    #[test]
    fn a_stop_ends_as_stopped_by_the_user_whatever_is_reported() {
        let mut list = one();
        assert!(list.apply(TaskChange::Stopping(id("a"))));
        assert_eq!(state(&list), TaskState::Stopping);
        assert_eq!(list.running_count(), 1);
        assert!(!list.apply(TaskChange::Stopping(id("a"))));
        assert!(list.apply(ended("a", TaskState::Failed, 50)));
        assert_eq!(state(&list), TaskState::Stopped(StoppedBy::User));
        assert_eq!(list.get(&id("a")).unwrap().reason, None);
    }

    #[test]
    fn a_stop_that_failed_leaves_the_task_running() {
        let mut list = one();
        assert!(!list.apply(TaskChange::StopFailed(id("a"))));
        list.apply(TaskChange::Stopping(id("a")));
        assert!(list.apply(TaskChange::StopFailed(id("a"))));
        assert_eq!(state(&list), TaskState::Running);
        assert!(list.get(&id("a")).unwrap().stop_failed);
        // The next Stop clears it, and so does the end.
        list.apply(TaskChange::Stopping(id("a")));
        assert!(!list.get(&id("a")).unwrap().stop_failed);
        list.apply(TaskChange::StopFailed(id("a")));
        list.apply(ended("a", TaskState::Finished, 50));
        assert_eq!(state(&list), TaskState::Finished);
        assert!(!list.get(&id("a")).unwrap().stop_failed);
    }

    #[test]
    fn closing_ends_only_what_runs() {
        for (why, end) in [
            (End::ByUser, TaskState::Stopped(StoppedBy::User)),
            (End::AgentGone, TaskState::NotKnown),
            (End::CorisClosed, TaskState::Stopped(StoppedBy::CorisClosed)),
        ] {
            let mut list = one();
            list.apply(TaskChange::Started(task("b", 11)));
            list.apply(ended("b", TaskState::Finished, 20));
            assert!(list.close(why, 50));
            assert_eq!(state(&list), end);
            assert_eq!(list.get(&id("b")).unwrap().state, TaskState::Finished);
            assert_eq!(list.running_count(), 0);
        }
    }

    #[test]
    fn an_end_before_the_start_makes_the_task_already_ended() {
        let mut list = TaskList::default();
        assert!(list.apply(ended("a", TaskState::Finished, 50)));
        assert_eq!(state(&list), TaskState::Finished);
        // What it was comes later and does not bring it back.
        assert!(list.apply(TaskChange::Started(task("a", 10))));
        let task = list.get(&id("a")).unwrap();
        assert_eq!(task.state, TaskState::Finished);
        assert_eq!((task.name.as_str(), task.started_at), ("run a", 10));
        assert!(!task.can_stop);
    }

    #[test]
    fn a_repeated_report_changes_only_the_name_and_stop() {
        let mut list = one();
        assert!(!list.apply(TaskChange::Started(task("a", 99))));
        let mut again = task("a", 99);
        again.name = "pnpm dev".into();
        again.can_stop = false;
        assert!(list.apply(TaskChange::Started(again)));
        let known = list.get(&id("a")).unwrap();
        assert_eq!((known.name.as_str(), known.started_at), ("pnpm dev", 10));
        assert!(!known.can_stop);
        list.apply(ended("a", TaskState::Finished, 50));
        // An ended task cannot be stopped, whatever comes.
        assert!(!list.apply(TaskChange::Updated {
            id: id("a"),
            name: None,
            can_stop: Some(true),
        }));
    }

    #[test]
    fn the_same_command_twice_is_two_tasks() {
        let mut list = one();
        let mut second = task("b", 11);
        second.name = "run a".into();
        list.apply(TaskChange::Started(second));
        list.apply(ended("a", TaskState::Finished, 50));
        assert_eq!(list.running_names(), ["run a"]);
        assert_eq!(list.of_call("a").unwrap().state, TaskState::Finished);
        assert_eq!(list.of_call("b").unwrap().state, TaskState::Running);
    }

    #[test]
    fn unknown_tasks_take_nothing_but_a_start_or_an_end() {
        let mut list = TaskList::default();
        assert!(!list.apply(output("a", "x", false)));
        assert!(!list.apply(TaskChange::Stopping(id("a"))));
        assert!(!list.apply(TaskChange::StopFailed(id("a"))));
        assert!(list.is_empty());
    }

    #[test]
    fn both_lists_are_newest_first_and_old_tasks_without_a_card_go() {
        let mut list = TaskList::default();
        for n in 0..14 {
            list.apply(TaskChange::Started(task(&format!("t{n:02}"), n)));
        }
        for n in 0..12 {
            list.apply(ended(&format!("t{n:02}"), TaskState::Finished, 100 + n));
        }
        assert_eq!(list.running_names(), ["run t13", "run t12"]);
        let names = |tasks: Vec<&BackgroundTask>| -> Vec<String> {
            tasks.iter().map(|t| t.id.0.clone()).collect()
        };
        let shown = names(list.ended());
        assert_eq!(shown.len(), ENDED_KEPT);
        assert_eq!((shown[0].as_str(), shown[9].as_str()), ("t11", "t02"));
        // Of the two oldest one still has its card.
        list.take_unsaved();
        list.prune(|call| call == "t00");
        assert!(list.of_call("t00").is_some());
        assert!(list.of_call("t01").is_none());
        assert_eq!(list.running_count(), 2);
        assert_eq!(list.take_unsaved(), [(id("t01"), None)]);
    }

    #[test]
    fn output_is_added_or_replaced_also_after_the_end() {
        let mut list = one();
        assert!(!list.get(&id("a")).unwrap().output.is_shared());
        list.apply(output("a", "one\n", false));
        list.apply(output("a", "two\n", false));
        assert_eq!(
            list.get(&id("a")).unwrap().output.bytes(),
            b"one\ntwo\n".as_slice()
        );
        list.apply(ended("a", TaskState::Finished, 50));
        assert!(list.apply(output("a", "three\n", true)));
        let kept = &list.get(&id("a")).unwrap().output;
        assert_eq!(kept.bytes(), b"three\n");
        assert!(kept.is_shared() && !kept.is_cut());
    }

    #[test]
    fn output_is_read_on_from_a_place() {
        let mut o = TaskOutput::default();
        o.push(b"one\n");
        assert_eq!(o.since(None), (true, &b"one\n"[..]));
        let place = o.end();
        assert_eq!(o.since(Some(place)), (false, &b""[..]));
        o.push(b"two\n");
        assert_eq!(o.since(Some(place)), (false, &b"two\n"[..]));
        // All of it again, with more: only more.
        o.set(b"one\ntwo\nthree\n");
        assert_eq!(o.since(Some(place)), (false, &b"two\nthree\n"[..]));
        // Something else, even when it is longer.
        let place = o.end();
        o.set(b"another text, longer than the one before\n");
        assert_eq!(o.since(Some(place)), (true, o.bytes()));
        // More than is kept.
        let place = o.end();
        o.push(&b"x\n".repeat(OUTPUT_LIMIT));
        assert_eq!(o.since(Some(place)), (true, o.bytes()));
        let place = o.end();
        o.push(b"end\n");
        assert_eq!(o.since(Some(place)), (false, &b"end\n"[..]));
    }

    #[test]
    fn long_output_is_cut_after_a_line() {
        let mut kept = TaskOutput::default();
        let line = format!("{}\n", "x".repeat(99));
        for _ in 0..OUTPUT_LIMIT / 100 + 200 {
            kept.push(line.as_bytes());
            assert!(kept.bytes().len() <= OUTPUT_LIMIT);
        }
        assert!(kept.is_cut());
        assert_eq!(kept.bytes().len() % 100, 0);
        assert!(kept.bytes().len() > OUTPUT_LIMIT / 2);
        kept.set(b"new");
        assert!(!kept.is_cut());
    }

    #[test]
    fn a_line_longer_than_the_limit_is_cut_inside() {
        for end in ["", "\n"] {
            let mut kept = TaskOutput::default();
            kept.push(b"first\n");
            kept.push(format!("{}{end}", "y".repeat(OUTPUT_LIMIT + 10)).as_bytes());
            assert!(kept.is_cut());
            assert_eq!(kept.bytes().len(), OUTPUT_LIMIT - OUTPUT_SLACK);
        }
    }

    #[test]
    fn the_saved_output_is_the_last_lines() {
        let mut kept = TaskOutput::default();
        kept.push(b"a\nb");
        assert_eq!(kept.saved(), kept);
        for n in 0..SAVED_LINES {
            kept.push(format!("\nline {n}").as_bytes());
        }
        for end in ["", "\n"] {
            kept.push(end.as_bytes());
            let saved = kept.saved();
            assert!(saved.is_cut());
            let text = std::str::from_utf8(saved.bytes()).unwrap();
            assert_eq!(text.lines().count(), SAVED_LINES);
            assert!(text.starts_with("line 0\n") && text.trim_end().ends_with("line 199"));
        }
        let mut wide = TaskOutput::default();
        for _ in 0..100 {
            wide.push(format!("{}\n", "z".repeat(999)).as_bytes());
        }
        let saved = wide.saved();
        assert!(saved.is_cut() && saved.bytes().len() <= SAVED_BYTES);
        assert_eq!(saved.bytes().len() % 1000, 0);
    }

    #[test]
    fn only_changed_tasks_are_saved_and_output_alone_seldom() {
        let mut list = one();
        list.apply(TaskChange::Started(task("b", 11)));
        assert_eq!(list.take_unsaved().len(), 2);
        assert!(!list.has_unsaved());
        list.apply(output("a", "one\n", false));
        // The first output is due at once.
        assert_eq!(list.take_unsaved().len(), 1);
        list.apply(output("a", "two\n", false));
        assert!(!list.has_unsaved());
        assert!(list.take_unsaved().is_empty());
        // A change of state takes the output with it.
        list.apply(ended("a", TaskState::Finished, 50));
        let taken = list.take_unsaved();
        assert_eq!(taken.len(), 1);
        assert_eq!(
            taken[0].1.as_ref().unwrap().output.bytes(),
            b"one\ntwo\n".as_slice()
        );
        // Later the output alone is due again.
        list.apply(output("b", "three\n", false));
        list.output_saved_at.0 = Instant::now().checked_sub(OUTPUT_SAVE_EVERY);
        assert!(list.has_unsaved());
        assert_eq!(list.take_unsaved()[0].0, id("b"));
        list.mark_unsaved([id("b")]);
        assert_eq!(list.take_unsaved().len(), 1);
    }

    #[test]
    fn a_saved_task_that_ran_stopped_when_coris_closed() {
        let mut list = one();
        list.apply(output("a", "caf\u{e9} \u{1b}[1mbold\u{1b}[0m\n", false));
        let json = serde_json::to_string(&list.take_unsaved()[0].1).unwrap();
        let saved: BackgroundTask = serde_json::from_str(&json).unwrap();
        let list = TaskList::from_saved(vec![saved]);
        let task = list.get(&id("a")).unwrap();
        assert_eq!(task.state, TaskState::Stopped(StoppedBy::CorisClosed));
        assert_eq!(task.ended_at, None);
        assert_eq!(
            task.output.bytes(),
            "caf\u{e9} \u{1b}[1mbold\u{1b}[0m\n".as_bytes()
        );
    }

    #[test]
    fn debug_never_shows_a_name_or_output() {
        let mut list = TaskList::default();
        let mut secret = task("a", 10);
        secret.name = "deploy --token hunter2".into();
        let changes = [
            TaskChange::Started(secret),
            TaskChange::Updated {
                id: id("a"),
                name: Some("deploy hunter2".into()),
                can_stop: None,
            },
            output("a", "hunter2\n", false),
            TaskChange::Ended {
                id: id("a"),
                state: TaskState::Failed,
                reason: Some("hunter2".into()),
                at: 50,
            },
        ];
        for change in changes {
            let shown = format!("{change:?}");
            assert!(!shown.contains("hunter2"), "{shown}");
            assert!(shown.contains("bytes›"));
            list.apply(change);
        }
        assert!(!format!("{list:?}").contains("hunter2"));
    }
}
