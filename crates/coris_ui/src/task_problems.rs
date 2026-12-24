//! Reads the output of a task for problems (`076` US1), on a thread of its
//! own, and puts them in the list that the servers' problems are in. The
//! rules are in `coris_project::problems`, the list in `coris_lsp`.

use std::path::Path;

use coris_lsp::diagnostics::{Reported, Severity};
use coris_project::problems::{self, Matcher, Problem, Reader, Update};
use coris_project::tasks::{RunId, TaskKey};
use coris_project::testing;
use coris_terminal::{OutputReader, OutputTap, output_tap};
use futures::{SinkExt as _, StreamExt as _};
use gpui_kit::{Context, Window};

use crate::Shell;

/// Updates that wait for the window. The reader stops at more, and the
/// terminal goes on without it.
const WAITING: usize = 16;

/// What a run's row says when the program was faster than the reader.
const GAP: &str = "Some of the output was not read for problems";

enum Read {
    Update(Update),
    Gap,
    /// Of a run of tests (`077`).
    Tests(Vec<testing::Event>),
    /// The same, once all of the output was read.
    TestsOver(Vec<testing::Event>),
}

fn reported(problem: Problem) -> Reported {
    Reported {
        path: problem.path,
        line: problem.line,
        column: problem.column,
        end: problem.end,
        severity: match problem.severity {
            problems::Severity::Error => Severity::Error,
            problems::Severity::Warning => Severity::Warning,
            problems::Severity::Information => Severity::Information,
        },
        message: problem.message,
        code: problem.code,
    }
}

/// Reads until the program is done or `send` says that nobody listens.
fn read_output(
    mut reader: Reader,
    mut tests: Option<testing::Reader>,
    output: OutputReader,
    mut send: impl FnMut(Read) -> bool,
) {
    while let Some(part) = output.read() {
        let updates = reader.feed(&part.bytes);
        if !updates.into_iter().all(|u| send(Read::Update(u))) {
            return;
        }
        let mut events = Vec::new();
        if let Some(tests) = &mut tests {
            events.extend(tests.feed(&part.bytes));
        }
        if part.gap {
            reader.gap();
            events.extend(tests.as_mut().into_iter().flat_map(|t| t.gap()));
            if !send(Read::Gap) {
                return;
            }
        }
        if !events.is_empty() && !send(Read::Tests(events)) {
            return;
        }
    }
    for update in reader.finish() {
        send(Read::Update(update));
    }
    if let Some(mut tests) = tests {
        send(Read::TestsOver(tests.finish()));
    }
}

impl Shell {
    /// Run `run` of a task begins: the problems of its last run in `root`
    /// go, and what its terminal gives to the tap is read by `matchers`.
    pub(crate) fn read_problems(
        &mut self,
        (run, task): (RunId, &TaskKey),
        (owner, root): (&Path, &Path),
        matchers: Vec<Matcher>,
        dir: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<OutputTap> {
        self.begin_problems((run, task), (owner, root), cx);
        if matchers.is_empty() {
            return None;
        }
        self.read_output_of((run, run), (matchers, root, dir), None, window, cx)
    }

    /// The problems of the last run of `task` in `root` go.
    pub(crate) fn begin_problems(
        &mut self,
        (run, task): (RunId, &TaskKey),
        (owner, root): (&Path, &Path),
        cx: &mut Context<Self>,
    ) {
        self.lsp.update(cx, |lsp, cx| {
            let key = format!("{}\u{1f}{}", task.file.display(), task.name);
            lsp.registry.begin_run(run.0, &key, &task.name, owner, root);
            cx.notify();
        });
    }

    /// Reads what the terminal of `run` gives to the tap: problems by
    /// `matchers`, listed as those of `listed`, and results by `tests`.
    pub(crate) fn read_output_of(
        &mut self,
        (run, listed): (RunId, RunId),
        (matchers, root, dir): (Vec<Matcher>, &Path, &Path),
        tests: Option<testing::Reader>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<OutputTap> {
        let (tap, output) = output_tap();
        let (mut tell, mut told) = futures::channel::mpsc::channel(WAITING);
        let (root, dir) = (root.to_path_buf(), dir.to_path_buf());
        let read = move || {
            let reader = Reader::new(matchers, &root, &dir);
            // An error: the window is gone.
            read_output(reader, tests, output, |read| {
                futures::executor::block_on(tell.send(read)).is_ok()
            });
        };
        let thread = std::thread::Builder::new().name("task-problems".into());
        if let Err(error) = thread.spawn(read) {
            self.error_toast(
                format!("Could not read the task\u{2019}s problems: {error}"),
                cx,
            );
            return None;
        }
        cx.spawn_in(window, async move |this, cx| {
            while let Some(read) = told.next().await {
                let done = this.update_in(cx, |this, window, cx| {
                    this.output_read((run, listed), read, window, cx)
                });
                if done.is_err() {
                    return;
                }
            }
        })
        .detach();
        Some(tap)
    }

    fn output_read(
        &mut self,
        (run, listed): (RunId, RunId),
        read: Read,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (found, replace) = match read {
            Read::Tests(events) => return self.tests_read(run, events, false, window, cx),
            Read::TestsOver(events) => return self.tests_read(run, events, true, window, cx),
            Read::Gap => {
                // The Tests view says it of a run of tests.
                if self.tasks.runs.get(run).is_some_and(|r| !r.is_test) {
                    self.tasks.runs.noted(run, GAP);
                    cx.notify();
                }
                return;
            }
            Read::Update(Update::Ready) => return self.chain_ready(run, window, cx),
            Read::Update(Update::More) => {
                self.lsp.update(cx, |lsp, cx| {
                    lsp.registry.report_more(listed.0);
                    cx.notify();
                });
                return;
            }
            Read::Update(Update::Add(found)) => (found, false),
            Read::Update(Update::Replace(found)) => (found, true),
        };
        let found: Vec<Reported> = found.into_iter().map(reported).collect();
        self.lsp.update(cx, |lsp, cx| {
            lsp.registry.report(listed.0, &found, replace);
            cx.notify();
        });
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;

    use coris_project::FsEvent;
    use gpui_kit::TestAppContext;
    use gpui_kit::component::input::Position;
    use gpui_kit::test::TestWindowExt as _;

    use crate::edit_commands::tests::{act, press, type_in};
    use crate::files::tests::{Opened, open_proj, write};
    use crate::git_panel::tests::{click, label, present, with};
    use crate::tasks_panel::tests::{
        project_with_worktree, states, trust, use_sh, wait_ended, wait_until,
    };

    /// A folder with `a.c` and `b.c` and these tasks in its `tasks.json`,
    /// trusted, with its Tasks view open. Its servers are off.
    pub(crate) fn open_file_tasks(cx: &mut TestAppContext, tasks: &str) -> Opened {
        let o = open_proj(cx, |proj| {
            write(proj, "a.c", "int one;\nint two = x;\nint three;\n");
            write(proj, "b.c", "int b;\n");
            write(proj, ".vscode/tasks.json", tasks);
        });
        use_sh(cx, &o);
        trust(cx, &o);
        cx.run_until_parked();
        click(cx, o.window, "right-tab-Tasks");
        o
    }

    /// A shell task that prints `lines`, then does `more`.
    pub(crate) fn prints(name: &str, lines: &[&str], more: &str) -> String {
        let echo: Vec<_> = lines.iter().map(|l| format!("echo '{l}'; ")).collect();
        let command = format!("{}{more}", echo.concat());
        serde_json::json!({ "label": name, "type": "shell", "command": command }).to_string()
    }

    pub(crate) fn file(tasks: &[String]) -> String {
        format!("{{ \"tasks\": [{}] }}", tasks.join(","))
    }

    pub(crate) fn run(cx: &mut TestAppContext, o: &Opened, task: &str) {
        let id = format!("task-run-proj/.vscode/tasks.json/{task}");
        click(cx, o.window, &id);
    }

    /// The messages in PROBLEMS, top to bottom.
    pub(crate) fn listed(cx: &mut TestAppContext, o: &Opened) -> Vec<String> {
        let mut rows = Vec::new();
        while present(cx, o.window, &format!("problem-message-{}", rows.len())) {
            let id = format!("problem-message-{}", rows.len());
            rows.push(label(cx, o.window, &id));
        }
        rows
    }

    pub(crate) fn wait_listed(cx: &mut TestAppContext, o: &Opened, expected: &[&str]) {
        let start = std::time::Instant::now();
        while listed(cx, o) != expected {
            assert!(
                start.elapsed().as_secs() < 5,
                "listed {:?}, not {expected:?}",
                listed(cx, o)
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
            cx.run_until_parked();
        }
    }

    pub(crate) fn show_list(cx: &mut TestAppContext, o: &Opened) {
        act(cx, o, |s, _, cx| s.show_problems(cx));
    }

    const ERROR: &str = "a.c:2:11: error: no x here";
    const WARNING: &str = "b.c:1:5: warning: b is not used";

    /// US1.1, 1.2, 1.3, 1.6 and SC-006, with the servers off.
    #[gpui_kit::test]
    fn an_error_is_listed_and_drawn_while_the_task_still_runs(cx: &mut TestAppContext) {
        let slow = prints("build", &[ERROR, WARNING], "sleep 30");
        let fails = prints("fail", &[ERROR], "exit 2");
        let o = open_file_tasks(cx, &file(&[slow, fails]));
        let path = o.proj().join("a.c");
        act(cx, &o, |s, w, cx| s.open_file(path, w, cx));
        assert!(!present(cx, o.window, "status-problems"));
        show_list(cx, &o);
        assert!(label(cx, o.window, "problems-off").contains("so there are no diagnostics"));

        run(cx, &o, "build");
        wait_listed(cx, &o, &["no x here", "b is not used"]);
        assert!(states(cx, &o)[0].is_running());
        assert_eq!(label(cx, o.window, "run-problems-1"), "2 problems");
        assert_eq!(
            label(cx, o.window, "problem-place-0"),
            "build [Ln 2, Col 11]"
        );
        assert_eq!(label(cx, o.window, "status-problems"), "1 error, 1 warning");
        // The switch stays in reach, under the rows.
        assert_eq!(
            label(cx, o.window, "problems-off"),
            "Language servers are off for proj."
        );
        let below = with(cx, o.window, |window, _| {
            window.find("problems-off").bounds().origin.y
                > window.find("problem-1").bounds().origin.y
        });
        assert!(below && present(cx, o.window, "problems-turn-on"));

        // A click goes to its place, and it is drawn there.
        click(cx, o.window, "problem-0");
        let (at, drawn) = cx.update(|cx| {
            let shell = o.shell.read(cx);
            let doc = shell.editors.read(cx).doc(shell.active_doc().unwrap());
            let state = doc.unwrap().state.read(cx);
            let set = state.diagnostics().unwrap();
            let drawn: Vec<_> = set.range(0..usize::MAX).map(|e| e.range.clone()).collect();
            (state.cursor_position(), drawn)
        });
        assert_eq!(at, Position::new(1, 10));
        assert_eq!((drawn.len(), &drawn[0]), (1, &(19..20)));
        // F8 comes back to it.
        press(cx, &o, "home");
        act(cx, &o, |s, w, cx| s.go_to_problem(true, w, cx));
        // It moves with the text.
        press(cx, &o, "home");
        type_in(cx, &o, "  ");
        assert_eq!(
            label(cx, o.window, "problem-place-0"),
            "build [Ln 2, Col 13]"
        );
        act(cx, &o, |s, _, cx| {
            s.stop_run(coris_project::tasks::RunId(1), cx)
        });
        wait_ended(cx, &o);

        // A failed run: its number opens the list.
        act(cx, &o, |s, _, cx| s.toggle_problems(cx));
        run(cx, &o, "fail");
        wait_ended(cx, &o);
        let window = o.window;
        wait_until(cx, "the number", move |cx| {
            present(cx, window, "run-problems-2")
        });
        assert_eq!(label(cx, o.window, "run-problems-2"), "1 problem");
        click(cx, o.window, "run-problems-2");
        assert!(present(cx, o.window, "problems"));
    }

    /// US1.4 and 1.5.
    #[gpui_kit::test]
    fn problems_go_with_the_next_run_of_their_task_or_when_cleared(cx: &mut TestAppContext) {
        let build = "test -e fixed || echo 'a.c:2:11: error: no x here'";
        let build = serde_json::json!({ "label": "build", "type": "shell", "command": build });
        let o = open_file_tasks(
            cx,
            &file(&[build.to_string(), prints("lint", &[WARNING], "exit 0")]),
        );
        show_list(cx, &o);
        assert!(!present(cx, o.window, "problems-clear"));
        run(cx, &o, "build");
        run(cx, &o, "lint");
        wait_listed(cx, &o, &["no x here", "b is not used"]);
        wait_ended(cx, &o);
        write(&o.proj(), "fixed", "");
        run(cx, &o, "build");
        assert_eq!(listed(cx, &o), ["b is not used"], "at once");
        wait_ended(cx, &o);
        assert_eq!(listed(cx, &o), ["b is not used"]);

        click(cx, o.window, "problems-clear");
        assert!(listed(cx, &o).is_empty());
        assert!(!present(cx, o.window, "problems-clear"));
        assert!(!present(cx, o.window, "status-problems"));
    }

    /// US1.7: as a server's problem, into the New session draft.
    #[gpui_kit::test]
    fn send_to_agent_takes_a_tasks_problem(cx: &mut TestAppContext) {
        let o = open_file_tasks(cx, &file(&[prints("build", &[ERROR], "exit 1")]));
        show_list(cx, &o);
        run(cx, &o, "build");
        wait_listed(cx, &o, &["no x here"]);
        assert!(!present(cx, o.window, "problem-fix-0"));
        click(cx, o.window, "problem-send-0");
        let text = act(cx, &o, |s, _, cx| {
            let task = s.draft.as_ref().unwrap().read(cx).task.clone();
            task.read(cx).value().to_string()
        });
        assert_eq!(text, "@a.c:2 no x here (build)");
    }

    /// `078` US4.1: also with servers off.
    #[gpui_kit::test]
    fn the_quick_fix_menu_asks_the_agent_about_a_tasks_problem(cx: &mut TestAppContext) {
        use crate::code_actions::{QuickFix, Refactor};
        let o = open_file_tasks(cx, &file(&[prints("build", &[ERROR], "exit 1")]));
        write(&o.proj(), "a.c", "one\ntwo is here and long\n");
        show_list(cx, &o);
        run(cx, &o, "build");
        wait_listed(cx, &o, &["no x here"]);
        act(cx, &o, |s, w, cx| s.open_file(o.proj().join("a.c"), w, cx));
        let can = |cx: &mut TestAppContext| {
            with(cx, o.window, |w, cx| {
                (
                    w.is_action_available(&QuickFix, cx),
                    w.is_action_available(&Refactor, cx),
                )
            })
        };
        assert_eq!(can(cx), (false, false), "not on the first line");
        crate::edit_commands::tests::select(cx, &o, &[(5..5, false)]);
        assert_eq!(can(cx), (true, false));
    }

    /// `033` FR-016: paths are the worktree's.
    #[gpui_kit::test]
    fn a_run_in_a_worktree_lists_the_worktrees_files(cx: &mut TestAppContext) {
        let o = open_proj(cx, |proj| {
            write(proj, "a.c", "int a;\n");
            project_with_worktree(proj);
            let tree = proj.parent().unwrap().join("proj-fix");
            write(
                &tree,
                "justfile",
                "bad:\n    echo 'a.c:1:5: error: in the tree'; exit 1\n",
            );
        });
        cx.update(|cx| {
            o.shell.update(cx, |s, _| {
                s.terminals.factory = std::rc::Rc::new(|mut command, size, palette, notify| {
                    command.program = Some("/bin/sh".into());
                    let script = "echo 'a.c:1:5: error: in the tree'; exit 1";
                    command.args = vec!["-c".into(), script.into()];
                    coris_terminal::Terminal::spawn(command, size, palette, notify)
                })
            })
        });
        trust(cx, &o);
        let shell = o.shell.clone();
        wait_until(cx, "the worktree's listing", move |cx| {
            cx.update(|cx| shell.read(cx).tasks.folders.len() == 2)
        });
        click(cx, o.window, "right-tab-Tasks");
        show_list(cx, &o);
        click(cx, o.window, "task-run-proj-fix/justfile/bad");
        wait_ended(cx, &o);
        let window = o.window;
        wait_until(cx, "the number", move |cx| {
            present(cx, window, "run-problems-1")
        });
        assert!(listed(cx, &o).is_empty(), "not the folder's");
        click(cx, o.window, "run-problems-1");
        assert_eq!(listed(cx, &o), ["in the tree"]);
        assert!(!present(cx, o.window, "problems-turn-on"));
        // Its file keeps them shown.
        click(cx, o.window, "problem-0");
        let path = act(cx, &o, |s, _, cx| {
            let doc = s.active_doc().unwrap();
            s.editors.read(cx).doc(doc).unwrap().path.clone()
        });
        assert!(path.ends_with(Path::new("proj-fix/a.c")), "{path:?}");
        assert_eq!(listed(cx, &o), ["in the tree"]);
    }

    /// US4.1: a name reads its own form only, an empty list none; an
    /// unknown one is told on the task's row (FR-010).
    #[gpui_kit::test]
    fn a_named_matcher_reads_alone_and_an_empty_list_nothing(cx: &mut TestAppContext) {
        let with_matcher = |name: &str, matcher: serde_json::Value| {
            let command = "echo 'a.c:2:11: error: no x here'; echo '::error file=a.c'; \
                echo 'a.c(1,1): error TS1005: from tsc'";
            serde_json::json!({ "label": name, "type": "shell", "command": command,
                "problemMatcher": matcher })
            .to_string()
        };
        let o = open_file_tasks(
            cx,
            &file(&[
                with_matcher("tsc", "$tsc".into()),
                with_matcher("none", serde_json::json!([])),
                with_matcher("other", "$msCompile".into()),
                with_matcher(
                    "bad",
                    serde_json::json!({ "pattern": { "regexp": "(?<=a)(b)" } }),
                ),
            ]),
        );
        let row = label(cx, o.window, "task-proj/.vscode/tasks.json/other");
        assert!(
            row.contains("Problems are not read") && row.contains("$msCompile"),
            "{row}"
        );
        let row = label(cx, o.window, "task-proj/.vscode/tasks.json/bad");
        assert!(row.contains("Problems are not read"), "{row}");
        show_list(cx, &o);
        for task in ["none", "other", "bad"] {
            run(cx, &o, task);
            wait_ended(cx, &o);
        }
        run(cx, &o, "tsc");
        wait_listed(cx, &o, &["from tsc"]);
        wait_ended(cx, &o);
        assert_eq!(listed(cx, &o), ["from tsc"]);
    }

    /// US4.2 and 4.3: a matcher of the file, whose rounds replace each other
    /// when they end.
    #[gpui_kit::test]
    fn a_watchers_round_takes_the_place_of_the_one_before(cx: &mut TestAppContext) {
        let command = "echo begin; echo 'ERR a.c(3): first'; echo end; \
            while ! test -e go; do sleep 0.02; done; \
            echo begin; echo 'ERR b.c(1): second'; \
            while ! test -e on; do sleep 0.02; done; echo end; sleep 30";
        let watch = serde_json::json!({ "label": "watch", "type": "shell", "command": command,
            "isBackground": true,
            "problemMatcher": {
                "owner": "mine", "severity": "warning",
                "fileLocation": ["relative", "${workspaceFolder}"],
                "pattern": { "regexp": "^ERR (.*)\\((\\d+)\\): (.*)$",
                    "file": 1, "line": 2, "message": 3 },
                "background": { "beginsPattern": "^begin$", "endsPattern": "^end$" } } });
        let o = open_file_tasks(cx, &file(&[watch.to_string()]));
        show_list(cx, &o);
        run(cx, &o, "watch");
        wait_listed(cx, &o, &["first"]);
        assert_eq!(
            label(cx, o.window, "status-problems"),
            "0 errors, 1 warning"
        );
        write(&o.proj(), "go", "");
        wait_listed(cx, &o, &["first", "second"]);
        write(&o.proj(), "on", "");
        wait_listed(cx, &o, &["second"]);
        assert!(states(cx, &o)[0].is_running());
    }

    /// FR-005: with the folder, not saved.
    #[gpui_kit::test]
    fn they_go_when_the_folder_leaves(cx: &mut TestAppContext) {
        let o = open_file_tasks(cx, &file(&[prints("build", &[ERROR], "exit 1")]));
        run(cx, &o, "build");
        wait_ended(cx, &o);
        let proj = o.proj();
        let count = |cx: &mut TestAppContext| {
            let lsp = cx.update(|cx| o.shell.read(cx).lsp.clone());
            cx.update(|cx| lsp.read(cx).registry.task_count(&proj))
        };
        let shell = o.shell.clone();
        let root = o.proj();
        wait_until(cx, "the problem", move |cx| {
            let lsp = cx.update(|cx| shell.read(cx).lsp.clone());
            cx.update(|cx| lsp.read(cx).registry.task_count(&root)) == 1
        });
        assert_eq!(count(cx), 1);
        act(cx, &o, |s, _, cx| {
            s.workspace.projects.clear();
            s.refresh_lsp(cx);
        });
        assert_eq!(count(cx), 0);
    }

    /// More than are kept, and the time the list takes to draw.
    #[gpui_kit::test]
    fn a_long_list_says_that_it_is_cut(cx: &mut TestAppContext) {
        let print =
            "awk 'BEGIN { for (i = 1; i < 1500; i++) print \"a.c:1:\" i \": error: no \" i }'";
        let long = serde_json::json!({ "label": "long", "type": "shell", "command": print });
        let o = open_file_tasks(cx, &file(&[long.to_string()]));
        show_list(cx, &o);
        assert!(!present(cx, o.window, "problems-more"));
        run(cx, &o, "long");
        let window = o.window;
        wait_until(cx, "the note", move |cx| {
            present(cx, window, "problems-more")
        });
        assert_eq!(label(cx, o.window, "problems-more"), "First 1,000 shown");
        assert_eq!(
            label(cx, o.window, "problems-heading"),
            "PROBLEMS \u{b7} 1000"
        );
        let start = std::time::Instant::now();
        for _ in 0..10 {
            act(cx, &o, |_, _, cx| cx.notify());
        }
        println!("a frame with 1,000 rows: {:?}", start.elapsed() / 10);
    }

    /// Edge Cases: the code of a dependency opens read only.
    #[gpui_kit::test]
    fn a_dependencys_file_opens_read_only(cx: &mut TestAppContext) {
        let line = "../.cargo/registry/src/x/lib.c:1:5: error: in a crate";
        let o = open_file_tasks(cx, &file(&[prints("build", &[line], "exit 1")]));
        write(o.dir.path(), ".cargo/registry/src/x/lib.c", "int x;\n");
        show_list(cx, &o);
        run(cx, &o, "build");
        wait_listed(cx, &o, &["in a crate"]);
        click(cx, o.window, "problem-0");
        let read_only = act(cx, &o, |s, _, cx| {
            let id = s.active_doc().unwrap();
            s.editors.read(cx).doc(id).unwrap().read_only
        });
        assert!(read_only);
        assert_eq!(listed(cx, &o), ["in a crate"], "still the folder's");
    }

    /// SC-004: what reading adds to a task that prints 100,000 lines.
    #[test]
    #[ignore = "timing; run with --release -- --ignored --nocapture"]
    fn reading_time() {
        use std::sync::Arc;
        use std::time::{Duration, Instant};

        use super::*;

        const RUNS: usize = 25;
        let dir = tempfile::tempdir().unwrap();
        let once = |reads: bool| {
            let mut command = coris_terminal::SpawnCommand {
                program: Some("/usr/bin/awk".into()),
                args: vec![
                    "BEGIN { for (i = 0; i < 100000; i++) \
                     print \"   Compiling thing-\" i \" v0.1.0 (/some/where/src/lib.rs)\" }"
                        .into(),
                ],
                cwd: Some(dir.path().to_path_buf()),
                ..Default::default()
            };
            let root = dir.path().to_path_buf();
            let reading = reads.then(|| {
                let (tap, output) = output_tap();
                command.tap = Some(tap);
                std::thread::spawn(move || {
                    let reader = Reader::new(Matcher::unnamed(), &root, &root);
                    let mut gap = false;
                    read_output(reader, None, output, |read| {
                        gap |= matches!(read, Read::Gap);
                        true
                    });
                    gap
                })
            });
            let start = Instant::now();
            let terminal = coris_terminal::Terminal::spawn(
                command,
                coris_terminal::TerminalSize::default(),
                crate::theme::terminal_palette(),
                Arc::new(|| {}),
            )
            .unwrap();
            while terminal.exit().is_none() {
                std::thread::sleep(Duration::from_micros(200));
            }
            let took = start.elapsed();
            let read = reading.map(|r| (r.join().unwrap(), start.elapsed()));
            (took, read)
        };
        once(true);
        let (mut off, mut on, mut read) = (Vec::new(), Vec::new(), Vec::new());
        for n in 0..RUNS * 2 {
            // Turn about, so a busy machine slows both alike.
            let (took, reading) = once(n % 2 == 1);
            match reading {
                Some((gap, all)) => {
                    assert!(!gap, "all of it is read");
                    on.push(took);
                    read.push(all);
                }
                None => off.push(took),
            }
        }
        let middle = |times: &mut Vec<Duration>| {
            times.sort();
            times[times.len() / 2]
        };
        let (off, on) = (middle(&mut off), middle(&mut on));
        let more = (on.as_secs_f64() / off.as_secs_f64() - 1.) * 100.;
        let read = middle(&mut read);
        println!("off {off:?}, on {on:?} ({more:+.1} %), all read after {read:?}");
        assert!(more <= 5., "{more:.1} % longer");
    }

    /// Used by the tests of `tasks.json`.
    pub(crate) fn change_file(cx: &mut TestAppContext, o: &Opened, tasks: &str) {
        write(&o.proj(), ".vscode/tasks.json", tasks);
        let dir = o.proj().join(".vscode");
        crate::tests::deliver(cx, o.window, &o.shell, FsEvent::DirChanged(dir));
    }
}
