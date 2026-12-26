//! Window tests of the pull request status (`074`), with a stand-in for
//! `gh`: no network, no login.

use std::fs;
use std::path::Path;

use coris_agent::SessionId;
use coris_agent::testing::{Script, Step};
use coris_git::github::Mark;
use gpui_kit::TestAppContext;
use serde_json::{Value, json};

use super::*;
use crate::agent_sessions::window_tests::{
    agents, git, open_second_with, open_with, repo, start as start_session, wait_idle,
};
use crate::files::tests::Opened;
use crate::git_panel::tests::with;

const GH: &str = include_str!("../../../coris_git/tests/fixtures/gh");

/// The stand-in, and what it answers.
pub(crate) struct Stand {
    dir: tempfile::TempDir,
}

impl Stand {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("own")).unwrap();
        let stand = Stand { dir };
        stand.install();
        stand
    }

    pub fn install(&self) {
        use std::os::unix::fs::PermissionsExt as _;
        let gh = self.dir.path().join("gh");
        fs::write(&gh, GH).unwrap();
        fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).unwrap();
    }

    pub fn uninstall(&self) {
        fs::remove_file(self.dir.path().join("gh")).unwrap();
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    pub fn answer(&self, name: &str, text: &str) {
        fs::write(self.dir.path().join(name), text).unwrap();
    }

    /// The branch has the pull request `pr`, or none.
    pub fn pull(&self, pr: Option<Value>) {
        let own = json!({ "nameWithOwner": "o/r" });
        let nodes = pr.iter().map(|pr| {
            json!({ "id": pr["id"], "number": pr["number"], "state": pr["state"],
                "createdAt": pr["createdAt"], "headRepository": own })
        });
        let nodes: Vec<Value> = nodes.collect();
        let found = json!({ "data": { "r0": {
            "nameWithOwner": "o/r", "pullRequests": { "nodes": nodes } } } });
        let read = json!({ "data": { "viewer": { "login": "me" }, "p0": pr } });
        self.answer("Find", &found.to_string());
        self.answer("Read", &read.to_string());
    }

    /// Every read fails with these words.
    pub fn fail(&self, words: &str) {
        for name in ["Find", "Read"] {
            fs::remove_file(self.dir.path().join(name)).ok();
            self.answer(&format!("{name}.err"), words);
            self.answer(&format!("{name}.exit"), "1");
        }
    }

    pub fn work_again(&self) {
        for name in ["Find.err", "Find.exit", "Read.err", "Read.exit"] {
            fs::remove_file(self.dir.path().join(name)).ok();
        }
    }

    /// The names of the runs since the last call.
    pub fn runs(&self) -> Vec<String> {
        let log = self.dir.path().join("log");
        let text = fs::read_to_string(&log).unwrap_or_default();
        fs::remove_file(log).ok();
        text.lines()
            .filter_map(|l| l.strip_prefix("RUN "))
            .map(str::to_owned)
            .collect()
    }

    /// What was asked for since the last call, but for reads: the name and
    /// what went in.
    pub fn changes(&self) -> Vec<(String, Value)> {
        let log = self.dir.path().join("log");
        let text = fs::read_to_string(&log).unwrap_or_default();
        fs::remove_file(log).ok();
        let (mut name, mut all) = (String::new(), Vec::new());
        for line in text.lines() {
            if let Some(run) = line.strip_prefix("RUN ") {
                name = run.to_owned();
            }
            let reads = [
                "Find", "Read", "Checks", "Threads", "job", "logs", "version",
            ];
            if let Some(input) = line.strip_prefix("IN ")
                && !reads.contains(&name.as_str())
            {
                let input: Value = serde_json::from_str(input).unwrap();
                all.push((name.clone(), input["variables"]["input"].clone()));
            }
        }
        all
    }

    fn env(&self) -> Vec<(OsString, OsString)> {
        let path = format!("{}:/usr/bin:/bin", self.dir.path().display());
        vec![("PATH".into(), path.into())]
    }
}

/// A check of GitHub Actions: `state` is "failed", "running" or "passed".
pub(crate) fn check(name: &str, state: &str) -> Value {
    let (status, conclusion) = match state {
        "running" => ("IN_PROGRESS", None),
        "waiting" => ("QUEUED", None),
        "passed" => ("COMPLETED", Some("SUCCESS")),
        _ => ("COMPLETED", Some("FAILURE")),
    };
    json!({
        "__typename": "CheckRun", "databaseId": 7, "name": name, "status": status,
        "conclusion": conclusion, "startedAt": "2026-12-26T10:00:00Z",
        "completedAt": conclusion.map(|_| "2026-12-26T10:03:12Z"), "isRequired": false,
        "detailsUrl": "https://github.com/o/r/actions/runs/1/job/7",
        "checkSuite": { "app": { "slug": "github-actions" },
            "workflowRun": { "event": "push", "workflow": { "name": "CI" } } },
    })
}

/// #128 with these checks.
pub(crate) fn pull(checks: Vec<Value>) -> Value {
    json!({
        "id": "PR_1", "number": 128, "title": "Add the refund endpoint",
        "url": "https://github.com/o/r/pull/128", "isDraft": false, "state": "OPEN",
        "createdAt": "2026-12-26T10:00:00Z", "mergeStateStatus": "BLOCKED",
        "headRefName": "main", "headRefOid": "1111111111111111111111111111111111111111",
        "headRepository": { "nameWithOwner": "o/r" }, "baseRefName": "trunk",
        "additions": 51, "deletions": 3, "changedFiles": 2,
        "viewerCanEnableAutoMerge": true,
        "statusCheckRollup": { "contexts": { "nodes": checks } },
        "reviewThreads": { "nodes": [] },
        "repository": {
            "nameWithOwner": "o/r", "autoMergeAllowed": true, "squashMergeAllowed": true,
            "mergeCommitAllowed": true, "rebaseMergeAllowed": true,
            "viewerDefaultMergeMethod": "MERGE", "viewerPermission": "WRITE"
        },
    })
}

/// Changes fields of `pull`.
pub(crate) fn with_fields(mut pull: Value, fields: Value) -> Value {
    for (key, value) in fields.as_object().unwrap() {
        pull[key] = value.clone();
    }
    pull
}

/// The branch of `proj` as after `git push`.
pub(crate) fn pushed(proj: &Path) {
    git(proj, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
}

/// A window with a folder on GitHub, one session in it, the stand-in and
/// the reader.
pub(crate) fn open(cx: &mut TestAppContext, pr: Option<Value>) -> (Opened, SessionId, Stand) {
    let answers = Script::new().on_prompt("*", vec![Step::say("", &["ok"])]);
    open_script(cx, answers, pr)
}

pub(crate) fn open_script(
    cx: &mut TestAppContext,
    script: Script,
    pr: Option<Value>,
) -> (Opened, SessionId, Stand) {
    let o = open_with(cx, script, "", |proj| {
        repo(proj);
        git(proj, &["remote", "add", "origin", "git@github.com:o/r.git"]);
        pushed(proj);
    });
    let id = start_session(cx, &o, "");
    wait_idle(cx, &o, &id);
    let stand = begin(cx, &o, pr);
    (o, id, stand)
}

/// The stand-in and the reader for the window `o`, and the first read.
pub(crate) fn begin(cx: &mut TestAppContext, o: &Opened, pr: Option<Value>) -> Stand {
    with(cx, o.window, |w, _| w.activate_window());
    cx.run_until_parked();
    let stand = Stand::new();
    stand.pull(pr);
    let agents = agents(cx, o);
    cx.update(|cx| {
        agents.update(cx, |a, _| a.set_env(stand.env()));
        start(stand.dir.path().join("own"), false, cx);
    });
    pass(cx, 5);
    stand
}

/// Time goes by.
pub(crate) fn pass(cx: &mut TestAppContext, seconds: u64) {
    for _ in 0..seconds.div_ceil(5) {
        cx.executor().advance_clock(TICK);
        cx.run_until_parked();
    }
}

pub(crate) fn of(cx: &mut TestAppContext, o: &Opened) -> Option<Shown> {
    let root = o.proj();
    cx.update(|cx| shown(&root, cx))
}

fn mark(cx: &mut TestAppContext, o: &Opened) -> Option<Mark> {
    of(cx, o)?.pr?.mark()
}

#[gpui_kit::test]
fn it_reads_sooner_while_checks_run(cx: &mut TestAppContext) {
    let running = pull(vec![check("test", "running")]);
    let (o, _, stand) = open(cx, Some(running));
    assert_eq!(stand.runs(), ["Find", "Read"]);
    assert_eq!(mark(cx, &o), Some(Mark::Running));
    stand.pull(Some(pull(vec![check("test", "failed")])));
    pass(cx, 25);
    assert!(stand.runs().is_empty());
    pass(cx, 5);
    assert_eq!(stand.runs(), ["Read"], "no need to look for it again");
    assert_eq!(mark(cx, &o), Some(Mark::Failed));
    pass(cx, 240);
    assert!(stand.runs().is_empty(), "nothing runs any more");
    pass(cx, 60);
    assert!(stand.runs().contains(&"Read".to_owned()));
}

#[gpui_kit::test]
fn a_push_is_read_at_once(cx: &mut TestAppContext) {
    let (o, _, stand) = open(cx, Some(pull(vec![check("test", "passed")])));
    assert_eq!(mark(cx, &o), Some(Mark::Passed));
    stand.runs();
    git(&o.proj(), &["commit", "-q", "--allow-empty", "-m", "more"]);
    pass(cx, 20);
    assert!(stand.runs().is_empty(), "a commit is only here");
    pushed(&o.proj());
    stand.pull(Some(pull(vec![check("test", "running")])));
    pass(cx, 15);
    assert_eq!(stand.runs(), ["Find", "Read"]);
    assert_eq!(mark(cx, &o), Some(Mark::Running));
}

/// FR-004, SC-005: nothing is run where nothing may be read.
#[gpui_kit::test]
fn nothing_runs_for_an_untrusted_folder_a_done_session_or_with_it_off(cx: &mut TestAppContext) {
    let (o, id, stand) = open(cx, Some(pull(vec![check("test", "running")])));
    stand.runs();
    let quiet = |cx: &mut TestAppContext, why: &str| {
        pass(cx, 60);
        assert!(stand.runs().is_empty(), "{why}");
        assert!(of(cx, &o).is_none(), "{why}");
    };
    let trust = |cx: &mut TestAppContext, trusted| {
        let root = o.proj();
        cx.update(|cx| o.shell.read(cx).state.set_trusted(&root, trusted).unwrap());
    };
    trust(cx, false);
    quiet(cx, "untrusted");
    trust(cx, true);
    pass(cx, 5);
    assert_eq!(stand.runs(), ["Find", "Read"]);

    let list = agents(cx, &o);
    let done = |cx: &mut TestAppContext, done| {
        cx.update(|cx| {
            list.update(cx, |a, _| a.session_mut(&id).unwrap().info.done = done);
        })
    };
    done(cx, true);
    quiet(cx, "in Done");
    done(cx, false);

    let status = |cx: &mut TestAppContext, on: bool| {
        cx.update(|cx| {
            o.shell.update(cx, |s, _| {
                let key = "git.pull_request.status";
                s.settings.write(Scope::User, key, on.into()).unwrap();
            })
        })
    };
    status(cx, false);
    quiet(cx, "switched off");
    status(cx, true);
    pass(cx, 5);
    assert_eq!(stand.runs(), ["Find", "Read"]);
}

#[gpui_kit::test]
fn nothing_runs_where_the_branch_is_not_on_github(cx: &mut TestAppContext) {
    let (o, _, stand) = open(cx, None);
    assert_eq!(stand.runs(), ["Find"]);
    git(&o.proj(), &["switch", "-q", "-c", "local"]);
    pass(cx, 20);
    assert!(of(cx, &o).is_none());
    git(&o.proj(), &["switch", "-q", "main"]);
    let url = ["remote", "set-url", "origin", "git@gitlab.com:o/r.git"];
    git(&o.proj(), &url);
    pass(cx, 600);
    assert!(of(cx, &o).is_none());
    assert!(stand.runs().is_empty());
}

#[gpui_kit::test]
fn two_windows_share_one_read(cx: &mut TestAppContext) {
    let (o, _, stand) = open(cx, Some(pull(vec![check("test", "running")])));
    stand.runs();
    // The second window has another folder of the same branch.
    let other = open_second_with(cx, &o, Script::new());
    repo(&other.proj());
    git(
        &other.proj(),
        &["remote", "add", "origin", "git@github.com:o/r.git"],
    );
    pushed(&other.proj());
    let id = start_session(cx, &other, "");
    wait_idle(cx, &other, &id);
    pass(cx, 30);
    assert_eq!(stand.runs(), ["Read"]);
    assert_eq!(mark(cx, &o), Some(Mark::Running));
    assert_eq!(mark(cx, &other), Some(Mark::Running));
}

/// US6.4: it waits longer each time, and works again.
#[gpui_kit::test]
fn a_read_that_fails_keeps_the_last_state(cx: &mut TestAppContext) {
    let (o, _, stand) = open(cx, Some(pull(vec![check("test", "running")])));
    stand.fail("error connecting to api.github.com\n");
    pass(cx, 30);
    let shown = of(cx, &o).unwrap();
    assert_eq!(shown.trouble, Some(Trouble::Offline));
    assert!(shown.pr.is_some());
    stand.runs();
    pass(cx, 55);
    assert!(stand.runs().is_empty());
    pass(cx, 5);
    assert_eq!(stand.runs().len(), 1);
    pass(cx, 115);
    assert!(stand.runs().is_empty());
    stand.work_again();
    stand.pull(Some(pull(vec![check("test", "passed")])));
    pass(cx, 5);
    assert_eq!(of(cx, &o).unwrap().trouble, None);
    assert_eq!(mark(cx, &o), Some(Mark::Passed));
}

#[gpui_kit::test]
fn a_pull_request_opened_in_the_browser_is_found_on_the_way_back(cx: &mut TestAppContext) {
    let (o, _, stand) = open(cx, None);
    assert!(of(cx, &o).unwrap().pr.is_none());
    stand.pull(Some(pull(vec![])));
    stand.runs();
    cx.update(activated);
    cx.run_until_parked();
    assert!(stand.runs().is_empty(), "it has just looked");
    pass(cx, 60);
    cx.update(activated);
    cx.run_until_parked();
    assert_eq!(stand.runs(), ["Find", "Read"]);
    assert!(of(cx, &o).unwrap().pr.is_some());
}
