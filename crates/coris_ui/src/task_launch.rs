//! Starting a task (`076`): what it needs first, the answers it asks for,
//! and the order they run in. The rules are in `coris_project::tasks`
//! (`Chain`, `Values`); this opens the terminals and keeps the rows.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;

use coris_agent::SessionWorkdir;
use coris_project::tasks::{
    Chain, Ended, Input, Launch, NewRun, Next, OpenFile, RunId, RunState, TaskDef, TaskKey, Values,
    dir_in_worktree, find_task,
};
use gpui_kit::{App, Context, Window};

use crate::tasking::RunIn;
use crate::tasks_panel::folder_name;
use crate::terminals::TaskTerminal;
use crate::toast::{self, Toast};
use crate::{CenterTab, Shell};

/// Where a task and what it needs run.
struct Place {
    /// The workspace folder whose trust and settings apply.
    owner: PathBuf,
    /// The folder of the task, and where it runs: the same, or a session's
    /// worktree of it.
    folder: PathBuf,
    root: PathBuf,
    name: String,
    send_to: Option<String>,
}

/// A task of a chain that is about to start.
struct Planned {
    key: TaskKey,
    def: TaskDef,
    /// Of its source.
    dir: PathBuf,
}

/// Tasks of which some wait for others.
pub(crate) struct RunningChain {
    chain: Chain,
    /// The run of each step; the last is the user's own.
    runs: Vec<RunId>,
    tasks: Vec<Planned>,
    /// What each step starts, until it does: it holds what the user typed.
    launches: Vec<Option<Launch>>,
    place: Place,
}

impl Shell {
    /// Runs a task the user confirmed, after those it needs.
    pub(crate) fn start_task(
        &mut self,
        key: &TaskKey,
        run_in: RunIn,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((source, def)) = find_task(&self.tasks.folders, key) else {
            return;
        };
        let mut place = Place {
            owner: self.task_owner(&key.folder),
            folder: key.folder.clone(),
            root: key.folder.clone(),
            name: folder_name(self, &key.folder),
            send_to: None,
        };
        match run_in {
            RunIn::ActiveTerminal => {
                if def.custom.is_none()
                    && let Some(tab) = self.terminals.active_tab()
                {
                    let terminal = &tab.pane.read(cx).terminal;
                    terminal.paste(&def.command);
                    terminal.write(b"\r");
                    self.select_center(CenterTab::Terminal, cx);
                }
                return;
            }
            RunIn::SendFailures => {
                let Some((session, workdir)) = self.task_target(&key.folder, cx) else {
                    return;
                };
                if let SessionWorkdir::Worktree {
                    worktree, branch, ..
                } = &workdir
                {
                    let dir = &source.dir;
                    if dir_in_worktree(&key.folder, dir, worktree).is_none() {
                        let relative = dir.strip_prefix(&key.folder).unwrap_or(dir);
                        let shown = if relative.as_os_str().is_empty() {
                            place.name
                        } else {
                            relative.display().to_string()
                        };
                        let text = format!("{shown} is not in the session\u{2019}s worktree");
                        toast::show(Toast::note(text), window, cx);
                        return;
                    }
                    place.root = worktree.clone();
                    place.name = branch.clone();
                }
                place.send_to = Some(session.0);
            }
            RunIn::NewTerminal => {}
        }

        let folders = &self.tasks.folders;
        let Some(folder) = folders.iter().find(|f| f.root == key.folder) else {
            return;
        };
        let chain = match Chain::plan(folder, key) {
            Ok(chain) => chain,
            Err(why) => return toast::show(Toast::error(why), window, cx),
        };
        let tasks: Vec<Planned> = (chain.steps().iter())
            .filter_map(|step| {
                let (source, def) = find_task(folders, &step.key)?;
                Some(Planned {
                    key: step.key.clone(),
                    def: def.clone(),
                    dir: source.dir.clone(),
                })
            })
            .collect();
        let mut inputs: Vec<Input> = Vec::new();
        for input in tasks.iter().flat_map(|t| t.def.inputs()) {
            if !inputs.iter().any(|known| known.id == input.id) {
                inputs.push(input.clone());
            }
        }
        if inputs.is_empty() {
            self.launch_chain(chain, tasks, place, BTreeMap::new(), window, cx);
            return;
        }
        self.ask_inputs(
            inputs,
            Box::new(move |this, answers, window, cx| {
                this.launch_chain(chain, tasks, place, answers, window, cx)
            }),
            window,
            cx,
        );
    }

    /// The file last looked at: the Terminal tab shows after a run.
    fn task_file(&self, cx: &App) -> Option<OpenFile> {
        let editors = self.editors.read(cx);
        let doc = (self.recent.iter().rev()).find_map(|tab| match tab {
            CenterTab::File(id) => editors.doc(*id),
            _ => None,
        })?;
        let state = doc.state.read(cx);
        let text = state.value();
        Some(OpenFile {
            path: doc.path.clone(),
            line: state.cursor_position().line + 1,
            selected: (text.get(state.selected_range()))
                .unwrap_or_default()
                .to_owned(),
        })
    }

    fn launch_chain(
        &mut self,
        mut chain: Chain,
        tasks: Vec<Planned>,
        place: Place,
        answers: BTreeMap<String, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let environment = self.tasks.tool_environment.clone();
        let env = Box::new(move |name: &str| {
            let all = environment();
            let value = all.into_iter().find(|(key, _)| key == name)?.1;
            Some(value.to_string_lossy().into_owned())
        });
        let mut values = Values::new(&place.folder, &place.root, self.task_file(cx), env);
        values.inputs = answers;
        // All of them, before anything runs.
        let launches = tasks.iter().map(|t| values.launch(&t.dir, &t.def));
        let launches: Vec<Launch> = match launches.collect() {
            Ok(launches) => launches,
            Err(why) => return toast::show(Toast::error(why), window, cx),
        };
        let runs = (tasks.iter().zip(&launches))
            .map(|(task, launch)| {
                let command = match task.def.command.as_str() {
                    "" => &task.def.shown,
                    command => command,
                };
                self.tasks.runs.start(NewRun {
                    task: task.key.clone(),
                    is_test: false,
                    name: task.def.name.clone(),
                    command: command.to_owned(),
                    place: place.name.clone(),
                    dir: launch.dir.clone(),
                    root: place.root.clone(),
                    terminal: None,
                    send_to: place.send_to.clone(),
                })
            })
            .collect();
        let next = chain.begin();
        let running = RunningChain {
            chain,
            runs,
            tasks,
            launches: launches.into_iter().map(Some).collect(),
            place,
        };
        self.follow_chain(running, next, true, window, cx);
    }

    /// Does what follows from an event of the chain, and keeps it while some
    /// of it waits. `shown`: the user pressed Run just now.
    fn follow_chain(
        &mut self,
        mut running: RunningChain,
        next: Next,
        shown: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut todo = VecDeque::from([next]);
        while let Some(next) = todo.pop_front() {
            self.tell_not_run(&running, &next);
            for at in next.start {
                if let Some(how) = self.start_step(&mut running, at, shown, window, cx) {
                    todo.push_back(running.chain.ended(at, how));
                }
            }
        }
        if running.chain.waits() {
            self.tasks.chains.push(running);
        }
        cx.notify();
    }

    fn tell_not_run(&mut self, running: &RunningChain, next: &Next) {
        for (at, why) in &next.not_run {
            self.tasks.runs.not_run(running.runs[*at], Some(why));
        }
    }

    /// Starts one task; how it ended when that is known at once.
    fn start_step(
        &mut self,
        running: &mut RunningChain,
        at: usize,
        shown: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Ended> {
        let run = running.runs[at];
        let launch = running.launches[at].take()?;
        let Some(command) = launch.script.clone() else {
            // It only starts others, and they are done.
            self.tasks.runs.started(run, None);
            self.tasks.runs.finish(run, Some(0), None);
            return Some(Ended::Passed);
        };
        if let Err(why) = launch.check() {
            self.tasks.runs.not_run(run, Some(&why));
            toast::show(Toast::error(why), window, cx);
            return Some(Ended::Failed);
        }
        let (task, place) = (&running.tasks[at], &running.place);
        let matchers = task.def.matchers(&place.root, &launch.dir);
        let tap = self.read_problems(
            (run, &task.key),
            (&place.owner, &place.root),
            matchers,
            &launch.dir,
            window,
            cx,
        );
        let terminal = TaskTerminal {
            command,
            dir: launch.dir,
            env: launch.env,
            tap,
            behind: !shown,
        };
        let Some(pane) = self.open_task_terminal(terminal, &place.owner, window, cx) else {
            let why = "its terminal could not start";
            self.tasks.runs.not_run(run, Some(why));
            return Some(Ended::Failed);
        };
        let terminal = pane.read(cx).terminal.id().0;
        self.tasks.runs.started(run, Some(terminal));
        cx.observe_in(&pane, window, move |this, pane, window, cx| {
            this.task_pane_changed(run, &pane, window, cx)
        })
        .detach();
        self.start_task_tick(cx);
        None
    }

    fn take_chain(&mut self, run: RunId) -> Option<(RunningChain, usize)> {
        let chains = &mut self.tasks.chains;
        let (n, at) = (chains.iter().enumerate())
            .find_map(|(n, c)| Some((n, c.runs.iter().position(|r| *r == run)?)))?;
        Some((chains.remove(n), at))
    }

    /// Run `run` ended with `state`: what waits for it starts, or never
    /// does.
    pub(crate) fn chain_ended(
        &mut self,
        run: RunId,
        state: RunState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((mut running, at)) = self.take_chain(run) {
            let next = running.chain.ended(
                at,
                match state {
                    RunState::Passed { .. } => Ended::Passed,
                    RunState::Stopped { .. } => Ended::Stopped,
                    _ => Ended::Failed,
                },
            );
            self.follow_chain(running, next, false, window, cx);
        }
    }

    /// The watcher in `run` finished a round.
    pub(crate) fn chain_ready(&mut self, run: RunId, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((mut running, at)) = self.take_chain(run) {
            let next = running.chain.ready(at);
            self.follow_chain(running, next, false, window, cx);
        }
    }

    /// A terminal was closed: the task in it is stopped, which starts none.
    pub(crate) fn task_terminal_closed(&mut self, terminal: u64, cx: &mut Context<Self>) {
        let run = self.tasks.runs.of_terminal(terminal);
        let run = run.filter(|r| r.state.is_running()).map(|r| r.id);
        self.tasks.runs.terminal_closed(terminal);
        if let Some(run) = run {
            self.tests_terminal_closed(run, cx);
        }
        if let Some((mut running, at)) = run.and_then(|run| self.take_chain(run)) {
            let next = running.chain.ended(at, Ended::Stopped);
            self.tell_not_run(&running, &next);
            if running.chain.waits() {
                self.tasks.chains.push(running);
            }
        }
        cx.notify();
    }

    /// Whether `run` is the task the user started and others run for it.
    pub(crate) fn starts_others(&self, run: RunId) -> bool {
        self.tasks
            .chains
            .iter()
            .any(|c| c.runs.last() == Some(&run))
    }

    /// Stop on the task that started the others: those that wait will not
    /// start, those that run go on.
    pub(crate) fn stop_chain(&mut self, run: RunId, cx: &mut Context<Self>) {
        if let Some((mut running, _)) = self.take_chain(run) {
            for at in running.chain.stop() {
                self.tasks.runs.not_run(running.runs[at], None);
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_kit::TestAppContext;

    use crate::edit_commands::tests::{act, press, type_in};
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, label, present, with};
    use crate::task_problems::tests::{change_file, file, open_file_tasks, prints, run};
    use crate::tasks_panel::tests::{states, use_sh, wait_ended, wait_until};

    use super::*;

    fn toasts(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        with(cx, o.window, |w, cx| toast::texts(w, cx))
    }

    /// What the newest run printed.
    fn printed(cx: &mut TestAppContext, o: &Opened) -> String {
        wait_ended(cx, o);
        cx.update(|cx| {
            let shell = o.shell.read(cx);
            let terminal = shell.tasks.runs.runs()[0].terminal.unwrap();
            let tab = shell.terminals.tabs.iter().find(|t| t.id.0 == terminal);
            let lines = tab.unwrap().pane.read(cx).terminal.last_lines(50);
            lines.join("\n").trim().to_owned()
        })
    }

    /// The rows of the runs, newest first: name and state.
    fn rows(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        let ids: Vec<u64> = cx.update(|cx| {
            let runs = &o.shell.read(cx).tasks.runs;
            runs.runs().iter().map(|r| r.id.0).collect()
        });
        ids.iter()
            .map(|id| label(cx, o.window, &format!("run-{id}")))
            .collect()
    }

    fn wait_file(cx: &mut TestAppContext, o: &Opened, name: &str) {
        let path = o.proj().join(name);
        wait_until(cx, name, move |_| path.exists());
    }

    /// US2.1, 2.2, 2.3 and 2.5.
    #[gpui_kit::test]
    fn the_files_tasks_come_first_and_run_as_it_says(cx: &mut TestAppContext) {
        let o = open_file_tasks(
            cx,
            r#"{ // The team's.
            "tasks": [
              { "label": "show", "type": "shell", "command": "echo", "args": ["$WHO", "$PWD", "${relativeFile}:${lineNumber}", "${selectedText}"],
                "options": { "cwd": "${workspaceFolder}/sub", "env": { "WHO": "me" } } },
              { "label": "secret", "type": "shell", "command": "exit 0", "hide": true },
              { "label": "gulp", "type": "gulp", "task": "x" } ] }"#,
        );
        assert_eq!(
            label(cx, o.window, "tasks-source-proj/Tasks"),
            "Tasks .vscode/tasks.json"
        );
        assert!(!present(
            cx,
            o.window,
            "task-proj/.vscode/tasks.json/secret"
        ));
        assert!(
            label(cx, o.window, "task-proj/.vscode/tasks.json/gulp")
                .starts_with("gulp Needs the task type")
        );
        // Disabled: nothing happens, and no command offers it.
        run(cx, &o, "gulp");
        assert!(states(cx, &o).is_empty());
        let commands = act(cx, &o, |s, _, _| s.task_commands());
        assert_eq!(commands.len(), 1, "{commands:?}");

        run(cx, &o, "show");
        assert_eq!(
            toasts(cx, &o),
            ["Open a file first: the task uses ${relativeFile}"]
        );
        let odd = "a $(touch ran); b.c";
        write(&o.proj(), odd, "one\ntwo `touch ran`\n");
        write(&o.proj(), "sub/x", "");
        let path = o.proj().join(odd);
        act(cx, &o, |s, w, cx| s.open_file(path, w, cx));
        crate::edit_commands::tests::select(cx, &o, &[(4..19, false)]);
        run(cx, &o, "show");
        let sub = std::fs::canonicalize(o.proj().join("sub")).unwrap();
        let text = printed(cx, &o).replace('\n', "");
        assert!(text.starts_with("me ") && text.contains("sub"), "{text}");
        assert!(text.contains(&format!("{odd}:2 two `touch ran`")), "{text}");
        assert!(!sub.join("ran").exists() && !o.proj().join("ran").exists());
        // Again, with the terminal in front: the file still is the one.
        run(cx, &o, "show");
        assert!(printed(cx, &o).contains("touch ran"));
        // The row shows the command of the file, not what was filled in.
        let command = act(cx, &o, |s, _, _| s.tasks.runs.runs()[0].command.clone());
        assert!(command.contains("${relativeFile}"), "{command}");
    }

    /// US2.4 and FR-012.
    #[gpui_kit::test]
    fn a_task_asks_first_and_escape_runs_nothing(cx: &mut TestAppContext) {
        let o = open_file_tasks(
            cx,
            r#"{ "tasks": [{ "label": "up", "type": "shell",
                "command": "echo ${input:who} ${input:to}; printf %s ${input:key} | wc -c" }],
              "inputs": [
                { "id": "who", "type": "promptString", "description": "Your name", "default": "me" },
                { "id": "to", "type": "pickString", "description": "Where to", "options": ["dev", { "label": "Live", "value": "prod" }], "default": "prod" },
                { "id": "key", "type": "promptString", "description": "Key", "password": true } ] }"#,
        );
        run(cx, &o, "up");
        assert_eq!(label(cx, o.window, "task-prompt-text"), "Your name");
        press(cx, &o, "escape");
        assert!(!present(cx, o.window, "task-prompt"));
        assert!(states(cx, &o).is_empty());

        run(cx, &o, "up");
        press(cx, &o, "enter");
        assert_eq!(label(cx, o.window, "task-prompt-text"), "Where to");
        assert_eq!(label(cx, o.window, "task-prompt-row-1"), "Live");
        press(cx, &o, "enter");
        assert_eq!(label(cx, o.window, "task-prompt-text"), "Key");
        type_in(cx, &o, "s3 cret");
        press(cx, &o, "enter");
        assert!(!present(cx, o.window, "task-prompt"));
        let text = printed(cx, &o);
        assert!(text.starts_with("me prod") && text.ends_with('7'), "{text}");
        let runs = act(cx, &o, |s, _, _| format!("{:?}", s.tasks.runs.runs()));
        assert!(!runs.contains("s3 cret"));

        // By filter and by mouse; a click outside runs nothing.
        run(cx, &o, "up");
        press(cx, &o, "enter");
        type_in(cx, &o, "de");
        assert!(!present(cx, o.window, "task-prompt-row-1"));
        click(cx, o.window, "task-prompt-row-0");
        click(cx, o.window, "task-prompt-backdrop");
        assert_eq!(states(cx, &o).len(), 1);
    }

    /// US2.6: listed before it is trusted, asked about on Run.
    #[gpui_kit::test]
    fn an_untrusted_folder_asks_before_the_first_task_of_a_chain(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            write(
                proj,
                ".vscode/tasks.json",
                r#"{ "tasks": [
                  { "label": "gen", "type": "shell", "command": "touch ran", "runOptions": { "runOn": "folderOpen" } },
                  { "label": "all", "type": "shell", "command": "exit 0", "dependsOn": "gen" } ] }"#,
            );
        });
        use_sh(cx, &o);
        cx.run_until_parked();
        click(cx, o.window, "right-tab-Tasks");
        run(cx, &o, "all");
        assert!(present(cx, o.window, "dialog"));
        assert!(states(cx, &o).is_empty() && !o.proj().join("ran").exists());
        click(cx, o.window, "dialog-confirm");
        wait_file(cx, &o, "ran");
        let shell = o.shell.clone();
        wait_until(cx, "both", move |cx| {
            cx.update(|cx| {
                let runs = &shell.read(cx).tasks.runs;
                runs.runs().iter().all(|r| r.state.ended())
            })
        });
        assert_eq!(states(cx, &o).len(), 2);
    }

    /// US2.7 and Edge Cases.
    #[gpui_kit::test]
    fn the_list_follows_the_file(cx: &mut TestAppContext) {
        let o = open_file_tasks(cx, &file(&[prints("one", &[], "exit 0")]));
        change_file(cx, &o, &file(&[prints("two", &[], "exit 0")]));
        let window = o.window;
        wait_until(cx, "the new task", move |cx| {
            cx.executor().advance_clock(Duration::from_millis(100));
            present(cx, window, "task-proj/.vscode/tasks.json/two")
        });
        assert!(!present(cx, o.window, "task-proj/.vscode/tasks.json/one"));
        change_file(cx, &o, "{ \"tasks\": [");
        wait_until(cx, "the note", move |cx| {
            cx.executor().advance_clock(Duration::from_millis(100));
            label(cx, window, "tasks-source-proj/Tasks") == "Tasks Could not read tasks.json"
        });
    }

    /// US3.1 and 3.2.
    #[gpui_kit::test]
    fn a_sequence_runs_in_order_and_stops_at_a_failure(cx: &mut TestAppContext) {
        let needs = |name: &str, on: &str| {
            format!(
                r#"{{ "label": "{name}", "type": "shell", "command": "test -e web", "dependsOn": {on}, "dependsOrder": "sequence" }}"#
            )
        };
        let o = open_file_tasks(
            cx,
            &file(&[
                prints("db", &[], "sleep 0.1; touch db"),
                prints("web", &[], "test -e db && touch web"),
                prints("bad", &[], "exit 3"),
                needs("all", r#"["db", "web"]"#),
                needs("off", r#"["bad", "web"]"#),
            ]),
        );
        run(cx, &o, "all");
        assert_eq!(rows(cx, &o)[..2], ["all proj waiting", "web proj waiting"]);
        // The later ones start behind what the user looks at.
        act(cx, &o, |s, _, cx| s.select_center(CenterTab::Chat, cx));
        let shell = o.shell.clone();
        wait_until(cx, "all three", move |cx| {
            cx.update(|cx| {
                let runs = &shell.read(cx).tasks.runs;
                (runs.runs().iter()).all(|r| matches!(r.state, RunState::Passed { .. }))
            })
        });
        let (center, tabs) = act(cx, &o, |s, _, _| (s.center, s.terminals.tabs.len()));
        assert_eq!((center, tabs), (CenterTab::Chat, 3));

        run(cx, &o, "off");
        wait_ended(cx, &o);
        let shown = rows(cx, &o);
        assert_eq!(
            shown[..3],
            [
                "off proj Not run: bad failed",
                "web proj Not run: bad failed",
                "bad proj exit 3"
            ]
        );
        assert_eq!(act(cx, &o, |s, _, _| s.terminals.tabs.len()), 4);
        // Run Last Task repeats the user's own.
        let last = act(cx, &o, |s, _, _| s.tasks.runs.last().unwrap().name.clone());
        assert_eq!(last, "off");
    }

    /// US3.3 and 3.4.
    #[gpui_kit::test]
    fn a_ready_watcher_lets_go_and_stop_keeps_the_rest(cx: &mut TestAppContext) {
        let watch = r#"{ "label": "watch", "type": "shell", "isBackground": true,
            "command": "echo begin; while ! test -e go; do sleep 0.02; done; echo end; sleep 30",
            "problemMatcher": { "pattern": { "regexp": "^(x):(1):(.*)$", "file": 1, "line": 2, "message": 3 },
              "background": { "beginsPattern": "^begin", "endsPattern": "^end" } } }"#;
        let site = r#"{ "label": "site", "type": "shell", "command": "touch site", "dependsOn": "watch" }"#;
        let o = open_file_tasks(cx, &file(&[watch.into(), site.into()]));
        run(cx, &o, "site");
        assert_eq!(rows(cx, &o)[0], "site proj waiting");
        // Stop on the one that waits: the watcher goes on.
        assert!(present(cx, o.window, "run-stop-2"));
        click(cx, o.window, "run-stop-2");
        assert_eq!(rows(cx, &o)[0], "site proj stopped");
        assert!(states(cx, &o)[1].is_running());
        write(&o.proj(), "go", "");
        std::thread::sleep(Duration::from_millis(200));
        cx.run_until_parked();
        assert!(!o.proj().join("site").exists());

        run(cx, &o, "site");
        wait_file(cx, &o, "site");
        let shell = o.shell.clone();
        wait_until(cx, "the site", move |cx| {
            cx.update(|cx| {
                let runs = &shell.read(cx).tasks.runs;
                matches!(runs.runs()[0].state, RunState::Passed { .. })
            })
        });
        assert!(states(cx, &o)[1].is_running());
    }

    /// US3.5, and a closed terminal.
    #[gpui_kit::test]
    fn a_circle_runs_nothing_and_a_closed_terminal_counts_as_stopped(cx: &mut TestAppContext) {
        let task = |name: &str, on: &str| {
            format!(
                r#"{{ "label": "{name}", "type": "shell", "command": "sleep 30", "dependsOn": [{on}] }}"#
            )
        };
        let o = open_file_tasks(
            cx,
            &file(&[
                task("a", r#""b""#),
                task("b", r#""a""#),
                task("c", r#""gone""#),
                task("slow", ""),
                task("d", r#""slow""#),
            ]),
        );
        run(cx, &o, "a");
        run(cx, &o, "c");
        let said = toasts(cx, &o);
        assert!(
            said.iter()
                .any(|t| t.starts_with("These tasks need each other")),
            "{said:?}"
        );
        assert!(
            said.iter().any(|t| t.contains("\u{201c}gone\u{201d}")),
            "{said:?}"
        );
        assert!(states(cx, &o).is_empty());

        run(cx, &o, "d");
        act(cx, &o, |s, _, cx| {
            let id = s.terminals.tabs[0].id;
            s.remove_terminal(id, cx);
        });
        assert_eq!(
            rows(cx, &o),
            ["d proj Not run: slow was stopped", "slow proj stopped"]
        );
    }
}
