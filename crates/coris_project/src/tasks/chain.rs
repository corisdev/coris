//! Tasks that need other tasks (`076` User Story 3, research R7): which run,
//! what may start now, and what a failure keeps from running.

use super::{FolderTasks, SourceKind, TaskKey, find_task};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Waiting,
    Running,
    /// Done, or a background task that is ready: what waits may go on.
    Done,
    Failed,
    NotRun,
}

/// One task of the chain.
#[derive(Debug, Clone)]
pub struct Step {
    pub key: TaskKey,
    needs: Vec<usize>,
    sequence: bool,
    background: bool,
    state: State,
}

/// How a task that started ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    Passed,
    Failed,
    Stopped,
}

/// What follows from an event. Numbers are those of [`Chain::steps`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Next {
    pub start: Vec<usize>,
    /// Each with why: "db failed".
    pub not_run: Vec<(usize, String)>,
}

/// A task the user started, with all it needs.
#[derive(Debug, Clone)]
pub struct Chain {
    /// What a task needs stands before it; the user's own is the last.
    steps: Vec<Step>,
}

impl Chain {
    /// Finds everything `key` needs; an error that names the tasks when they
    /// need each other, are not there or cannot run.
    pub fn plan(folder: &FolderTasks, key: &TaskKey) -> Result<Self, String> {
        let mut chain = Self { steps: Vec::new() };
        chain.add(folder, key, &mut Vec::new())?;
        Ok(chain)
    }

    fn add(
        &mut self,
        folder: &FolderTasks,
        key: &TaskKey,
        above: &mut Vec<TaskKey>,
    ) -> Result<usize, String> {
        if let Some(at) = self.steps.iter().position(|s| s.key == *key) {
            return Ok(at);
        }
        let name = |key: &TaskKey| format!("\u{201c}{}\u{201d}", key.name);
        if let Some(from) = above.iter().position(|k| k == key) {
            let round: Vec<_> = above[from..].iter().chain([key]).map(name).collect();
            return Err(format!(
                "These tasks need each other: {}",
                round.join(" \u{2192} ")
            ));
        }
        let by = above
            .last()
            .map(|by| format!("{} needs {}", name(by), name(key)));
        let Some((_, def)) = find_task(std::slice::from_ref(folder), key) else {
            let by = by.unwrap_or_else(|| name(key));
            return Err(format!("{by}, which is not in tasks.json"));
        };
        if let Some(why) = def.disabled() {
            return Err(match by {
                Some(by) => format!("{by}, which cannot run: {why}"),
                None => format!("{} cannot run: {why}", name(key)),
            });
        }
        above.push(key.clone());
        let custom = def.custom.as_deref();
        let mut needs = Vec::new();
        for needed in custom.into_iter().flat_map(|c| &c.depends_on) {
            needs.push(self.add(folder, &named(folder, key, needed), above)?);
        }
        above.pop();
        self.steps.push(Step {
            key: key.clone(),
            needs,
            sequence: custom.is_some_and(|c| c.sequence),
            background: custom.is_some_and(|c| c.background),
            state: State::Waiting,
        });
        Ok(self.steps.len() - 1)
    }

    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// The user's own task.
    pub fn last(&self) -> usize {
        self.steps.len() - 1
    }

    /// Whether some task has not started yet.
    pub fn waits(&self) -> bool {
        self.steps.iter().any(|s| s.state == State::Waiting)
    }

    /// The first tasks to start.
    pub fn begin(&mut self) -> Next {
        self.next("")
    }

    /// The matcher of task `at` saw the end of a round.
    pub fn ready(&mut self, at: usize) -> Next {
        let step = &mut self.steps[at];
        if step.background && step.state == State::Running {
            step.state = State::Done;
        }
        self.next("")
    }

    pub fn ended(&mut self, at: usize, how: Ended) -> Next {
        let step = &mut self.steps[at];
        if step.state != State::Running {
            return Next::default();
        }
        step.state = match how {
            Ended::Passed => State::Done,
            Ended::Failed | Ended::Stopped => State::Failed,
        };
        let how = match how {
            Ended::Stopped => "was stopped",
            _ => "failed",
        };
        let why = format!("{} {how}", step.key.name);
        self.next(&why)
    }

    /// The user stopped the last task before it started: those that wait do
    /// not start. Returns them.
    pub fn stop(&mut self) -> Vec<usize> {
        let mut stopped = Vec::new();
        for (at, step) in self.steps.iter_mut().enumerate() {
            if step.state == State::Waiting {
                step.state = State::NotRun;
                stopped.push(at);
            }
        }
        stopped
    }

    fn next(&mut self, why: &str) -> Next {
        let mut next = Next::default();
        let mut not_run = |step: &mut Step, at| {
            step.state = State::NotRun;
            next.not_run.push((at, why.to_owned()));
        };
        // What a task needs stands before it, so one pass reaches them all.
        for at in 0..self.steps.len() {
            let failed = |need: &usize| self.steps[*need].state.failed();
            if self.steps[at].state == State::Waiting && self.steps[at].needs.iter().any(failed) {
                not_run(&mut self.steps[at], at);
            }
        }
        // Behind one of a sequence that failed.
        let mut wanted = vec![false; self.steps.len()];
        self.want(self.last(), &mut wanted);
        for (at, step) in self.steps.iter_mut().enumerate() {
            if step.state == State::Waiting && !wanted[at] {
                not_run(step, at);
            }
        }
        self.start(self.last(), &mut next.start);
        next
    }

    /// Marks what may still run for task `at`.
    fn want(&self, at: usize, wanted: &mut [bool]) {
        if std::mem::replace(&mut wanted[at], true) {
            return;
        }
        for &need in &self.steps[at].needs {
            self.want(need, wanted);
            if self.steps[at].sequence && self.steps[need].state.failed() {
                break;
            }
        }
    }

    /// Starts what task `at` waits for, or the task itself.
    fn start(&mut self, at: usize, started: &mut Vec<usize>) {
        if !matches!(self.steps[at].state, State::Waiting | State::NotRun) {
            return;
        }
        let mut ready = true;
        for need in self.steps[at].needs.clone() {
            if self.steps[need].state == State::Done {
                continue;
            }
            ready = false;
            self.start(need, started);
            if self.steps[at].sequence {
                break;
            }
        }
        if ready && self.steps[at].state == State::Waiting {
            self.steps[at].state = State::Running;
            started.push(at);
        }
    }
}

impl State {
    fn failed(self) -> bool {
        matches!(self, Self::Failed | Self::NotRun)
    }
}

/// The task a `dependsOn` names: one of the file, or a script of the folder
/// ("npm: build").
fn named(folder: &FolderTasks, by: &TaskKey, name: &str) -> TaskKey {
    let own = TaskKey {
        name: name.to_owned(),
        ..by.clone()
    };
    if find_task(std::slice::from_ref(folder), &own).is_some() {
        return own;
    }
    let script = name.strip_prefix("npm: ").and_then(|script| {
        let npm = folder.sources.iter().find(|s| s.kind == SourceKind::Npm)?;
        let task = npm.tasks.iter().find(|t| t.name == script)?;
        Some(TaskKey::of(&folder.root, npm, task))
    });
    script.unwrap_or(own)
}

#[cfg(test)]
mod tests {
    use super::super::list_folder;
    use super::super::tests::write;
    use super::*;

    fn plan(tasks: &str, root: &str) -> Result<Chain, String> {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            ".vscode/tasks.json",
            &format!("{{ \"tasks\": [{tasks}] }}"),
        );
        write(
            dir.path(),
            "package.json",
            r#"{ "scripts": { "build": "vite build" } }"#,
        );
        let folder = list_folder(dir.path(), &[]);
        let key = TaskKey {
            folder: dir.path().to_path_buf(),
            file: ".vscode/tasks.json".into(),
            name: root.into(),
        };
        Chain::plan(&folder, &key)
    }

    fn task(label: &str, more: &str) -> String {
        format!(r#"{{ "label": "{label}", "type": "shell", "command": "true"{more} }}"#)
    }

    /// `db`, `web` and `api` for `all`.
    fn three(more: &str) -> Chain {
        let tasks = [
            task("db", ""),
            task("web", ""),
            task("api", ""),
            task(
                "all",
                &format!(r#", "dependsOn": ["db", "web", "api"]{more}"#),
            ),
        ];
        plan(&tasks.join(","), "all").unwrap()
    }

    fn names(chain: &Chain, at: &[usize]) -> Vec<String> {
        at.iter()
            .map(|at| chain.steps[*at].key.name.clone())
            .collect()
    }

    fn at(chain: &Chain, name: &str) -> usize {
        chain.steps.iter().position(|s| s.key.name == name).unwrap()
    }

    fn end(chain: &mut Chain, name: &str, how: Ended) -> (Vec<String>, Vec<String>) {
        let next = chain.ended(at(chain, name), how);
        let not_run: Vec<_> = (next.not_run.iter())
            .map(|(at, why)| format!("{}: {why}", chain.steps[*at].key.name))
            .collect();
        (names(chain, &next.start), not_run)
    }

    #[test]
    fn side_by_side_all_start_and_the_task_after_the_last() {
        let mut chain = three("");
        let first = chain.begin();
        assert_eq!(names(&chain, &first.start), ["db", "web", "api"]);
        assert_eq!(end(&mut chain, "web", Ended::Passed), (vec![], vec![]));
        assert_eq!(end(&mut chain, "db", Ended::Passed).0.len(), 0);
        assert!(chain.waits());
        assert_eq!(end(&mut chain, "api", Ended::Passed).0, ["all"]);
        assert!(!chain.waits());
    }

    #[test]
    fn in_a_sequence_a_failure_keeps_the_rest_from_running() {
        let mut chain = three(r#", "dependsOrder": "sequence""#);
        let first = chain.begin();
        assert_eq!(names(&chain, &first.start), ["db"]);
        assert_eq!(end(&mut chain, "db", Ended::Passed).0, ["web"]);
        let (start, not_run) = end(&mut chain, "web", Ended::Failed);
        assert!(start.is_empty());
        assert_eq!(not_run.len(), 2);
        assert!(not_run.contains(&"api: web failed".to_owned()));
        assert!(not_run.contains(&"all: web failed".to_owned()));
        assert!(!chain.waits());
    }

    #[test]
    fn side_by_side_the_others_go_on_after_a_failure() {
        let tasks = [
            task("db", ""),
            task("gen", ""),
            task("web", r#", "dependsOn": "gen""#),
            task("all", r#", "dependsOn": ["db", "web"]"#),
        ];
        let mut chain = plan(&tasks.join(","), "all").unwrap();
        let first = chain.begin();
        assert_eq!(names(&chain, &first.start), ["db", "gen"]);
        let stopped = end(&mut chain, "db", Ended::Stopped);
        assert_eq!(stopped, (vec![], vec!["all: db was stopped".to_owned()]));
        assert_eq!(end(&mut chain, "gen", Ended::Passed).0, ["web"]);
        assert_eq!(end(&mut chain, "web", Ended::Passed), (vec![], vec![]));
    }

    #[test]
    fn a_shared_task_runs_once_and_a_script_of_the_folder_can_be_needed() {
        let tasks = [
            task("gen", ""),
            task("a", r#", "dependsOn": ["gen", "npm: build"]"#),
            task(
                "b",
                r#", "dependsOn": ["gen", { "type": "npm", "script": "build" }]"#,
            ),
            r#"{ "label": "all", "dependsOn": ["a", "b"] }"#.to_owned(),
        ];
        let chain = plan(&tasks.join(","), "all").unwrap();
        let files: Vec<_> = (chain.steps().iter())
            .map(|s| (s.key.name.as_str(), s.key.file.to_str().unwrap()))
            .collect();
        let own = ".vscode/tasks.json";
        assert_eq!(
            files,
            [
                ("gen", own),
                ("build", "package.json"),
                ("a", own),
                ("b", own),
                ("all", own)
            ]
        );
    }

    #[test]
    fn a_background_task_lets_the_others_go_when_it_is_ready() {
        let tasks = [
            task("watch", r#", "isBackground": true"#),
            task("site", r#", "dependsOn": "watch""#),
        ];
        let mut chain = plan(&tasks.join(","), "site").unwrap();
        chain.begin();
        let watch = at(&chain, "watch");
        assert_eq!(chain.ready(watch).start, [chain.last()]);
        // The next round, and its end, change nothing.
        assert_eq!(chain.ready(watch), Next::default());
        assert_eq!(chain.ended(watch, Ended::Failed), Next::default());
        // A round of a task that ends does not count.
        let mut chain = three("");
        chain.begin();
        assert_eq!(chain.ready(0), Next::default());
        assert!(chain.waits());
    }

    #[test]
    fn stop_keeps_what_waits_from_starting() {
        let mut chain = three(r#", "dependsOrder": "sequence""#);
        chain.begin();
        let stopped = chain.stop();
        assert_eq!(names(&chain, &stopped), ["web", "api", "all"]);
        assert_eq!(end(&mut chain, "db", Ended::Passed), (vec![], vec![]));
    }

    #[test]
    fn what_cannot_run_is_named_before_anything_starts() {
        let circle = [
            task("a", r#", "dependsOn": "b""#),
            task("b", r#", "dependsOn": "c""#),
            task("c", r#", "dependsOn": "b""#),
        ];
        assert_eq!(
            plan(&circle.join(","), "a").unwrap_err(),
            "These tasks need each other: \u{201c}b\u{201d} \u{2192} \u{201c}c\u{201d} \u{2192} \u{201c}b\u{201d}"
        );
        assert_eq!(
            plan(&task("a", r#", "dependsOn": "gone""#), "a").unwrap_err(),
            "\u{201c}a\u{201d} needs \u{201c}gone\u{201d}, which is not in tasks.json"
        );
        let off = [
            task("a", r#", "dependsOn": "g""#),
            r#"{ "label": "g", "type": "gulp" }"#.into(),
        ];
        assert_eq!(
            plan(&off.join(","), "a").unwrap_err(),
            "\u{201c}a\u{201d} needs \u{201c}g\u{201d}, which cannot run: Needs the task type \u{201c}gulp\u{201d} of a VS Code extension"
        );
    }
}
