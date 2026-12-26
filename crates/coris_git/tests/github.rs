//! `gh` as Coris runs it (`074`), with a stand-in: no network, no login.
#![cfg(unix)]

mod common;

use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use common::Fixture;
use coris_git::github::merge::{Press, Refused, ask};
use coris_git::github::{Found, Gh, Place, PrState, Trouble, base_remote, is_of_branch, place};
use tempfile::TempDir;

struct Stand {
    dir: TempDir,
}

impl Stand {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let gh = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/gh");
        fs::copy(gh, dir.path().join("gh")).unwrap();
        fs::create_dir(dir.path().join("own")).unwrap();
        Stand { dir }
    }

    fn answer(&self, name: &str, text: &str) -> &Self {
        fs::write(self.dir.path().join(name), text).unwrap();
        self
    }

    fn log(&self) -> String {
        fs::read_to_string(self.dir.path().join("log")).unwrap_or_default()
    }

    fn own(&self) -> PathBuf {
        self.dir.path().join("own")
    }

    fn gh(&self) -> Gh {
        let mut env: Vec<(OsString, OsString)> = vec![
            ("PATH".into(), std::env::var_os("PATH").unwrap()),
            ("GH_TOKEN".into(), "gho_secret".into()),
        ];
        for key in ["GH_REPO", "GH_HOST", "GH_DEBUG", "GH_PAGER"] {
            env.push((key.into(), "theirs".into()));
        }
        Gh::new(self.dir.path().join("gh"), &env, self.own())
    }
}

fn at(repo: &str, branch: &str) -> Place {
    Place {
        host: "github.com".into(),
        repo: repo.into(),
        branch: branch.into(),
        tip: "t".into(),
        pushed: None,
    }
}

const FIND: &str = r#"{"data":{"r0":{"nameWithOwner":"o/r","pullRequests":{"nodes":[{"id":"PR_1","number":128,"state":"OPEN","createdAt":"2026","headRepository":{"nameWithOwner":"o/r"}}]}},"r1":null},"errors":[{"type":"NOT_FOUND","message":"no"}]}"#;

fn read_answer(state: &str, more: bool) -> String {
    format!(
        r#"{{"data":{{"viewer":{{"login":"me"}},"p0":{{"id":"PR_1","number":128,"title":"T","url":"https://github.com/o/r/pull/128","state":"{state}","createdAt":"2026-12-26T10:00:00Z","headRefName":"b","headRefOid":"HEAD_OID","headRepository":{{"nameWithOwner":"o/r"}},"baseRefName":"main","repository":{{"nameWithOwner":"o/r"}},"statusCheckRollup":{{"contexts":{{"pageInfo":{{"hasNextPage":{more},"endCursor":"c"}},"nodes":[{{"__typename":"CheckRun","name":"test","databaseId":7,"status":"COMPLETED","conclusion":"FAILURE","detailsUrl":"https://github.com/o/r/actions/runs/1/job/7","checkSuite":{{"app":{{"slug":"github-actions"}}}}}}]}}}}}}}}}}"#
    )
}

fn found() -> Found {
    Found {
        id: "PR_1".into(),
        number: 128,
    }
}

#[test]
fn it_runs_outside_the_folders_with_its_questions_off_and_no_token_in_sight() {
    let stand = Stand::new();
    stand.answer("Find", FIND).answer("Find.exit", "1");
    // One of the two repositories is not there for this login.
    let places = [at("o/r", "b\"){evil}"), at("o/hidden", "x")];
    let got = stand.gh().find("github.com", &places).unwrap();
    assert_eq!(got, [Some(found()), None]);
    let log = stand.log();
    let args: Vec<_> = log.lines().filter_map(|l| l.strip_prefix("ARG ")).collect();
    assert_eq!(
        args,
        [
            "api",
            "-i",
            "--hostname",
            "github.com",
            "graphql",
            "--input",
            "-"
        ]
    );
    let own = fs::canonicalize(stand.own()).unwrap();
    assert!(log.contains(&format!("DIR {}\n", own.display())));
    for set in [
        "GH_PROMPT_DISABLED=1",
        "GH_NO_UPDATE_NOTIFIER=1",
        "GH_PAGER=cat",
        "NO_COLOR=1",
    ] {
        assert!(log.contains(&format!("ENV {set}\n")), "{set}");
    }
    for unset in ["GH_REPO", "GH_HOST", "GH_DEBUG"] {
        assert!(!log.contains(&format!("ENV {unset}=")), "{unset}");
    }
    // The user's own token goes on to `gh` and nowhere else.
    assert_eq!(log.matches("gho_secret").count(), 1);
    // A branch's name is data, not part of the query.
    let input = log.lines().find_map(|l| l.strip_prefix("IN ")).unwrap();
    let input: serde_json::Value = serde_json::from_str(input).unwrap();
    assert_eq!(input["variables"]["b0"], "b\"){evil}");
    assert!(!input["query"].as_str().unwrap().contains("evil"));
}

#[test]
fn it_is_ended_when_it_does_not_answer() {
    let stand = Stand::new();
    stand.answer("hang", "");
    let gh = stand.gh().with_limit(Duration::from_millis(300));
    let start = Instant::now();
    let failed = Err(Trouble::Failed("gh did not answer".into()));
    assert_eq!(gh.find("github.com", &[at("o/r", "b")]), failed);
    assert!(start.elapsed() < Duration::from_secs(10));
}

#[test]
fn without_the_program_or_a_login_it_says_so() {
    let gone = Gh::new("/nowhere/gh".into(), &[], std::env::temp_dir());
    let places = [at("o/r", "b")];
    assert_eq!(gone.find("github.com", &places), Err(Trouble::NoGh));
    let stand = Stand::new();
    stand.answer("Find.exit", "4");
    let host = "github.com".to_owned();
    assert_eq!(
        stand.gh().find("github.com", &places),
        Err(Trouble::NotSignedIn { host })
    );
}

#[test]
fn five_are_read_at_a_time_and_more_checks_page_by_page() {
    let stand = Stand::new();
    stand.answer("Read", &read_answer("OPEN", true)).answer(
        "Checks",
        r#"{"data":{"node":{"statusCheckRollup":{"contexts":{"pageInfo":{"hasNextPage":false},"nodes":[{"__typename":"StatusContext","context":"late","state":"FAILURE"}]}}}}}"#,
    );
    let read = stand.gh().read("github.com", &vec![found(); 7]).unwrap();
    assert_eq!(read.len(), 7);
    let first = read[0].as_ref().unwrap();
    assert_eq!((first.number, first.state), (128, PrState::Open));
    let names: Vec<_> = first.checks.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["late", "test"]);
    // Only the first of each request is there: the others are gone.
    assert_eq!(read[1], None);
    assert_eq!(stand.log().matches("RUN Read\n").count(), 2);
}

#[test]
fn the_end_of_a_log_is_asked_for_by_its_job() {
    let stand = Stand::new();
    stand
        .answer("Read", &read_answer("OPEN", false))
        .answer("version", "gh version 2.108.0 (2026-12-16)\n")
        .answer("job", r#"{"steps":[{"name":"Run tests","conclusion":"failure","started_at":"2026-12-26T10:00:00Z","completed_at":"2026-12-26T10:00:09Z"}]}"#)
        .answer("logs", "2026-12-26T09:59:59.1Z before\n2026-12-26T10:00:05.1Z left: 400\n");
    let gh = stand.gh();
    let pr = gh
        .read("github.com", &[found()])
        .unwrap()
        .remove(0)
        .unwrap();
    let log = gh.log(&pr, &pr.checks[0]).unwrap();
    assert_eq!(log.step.as_deref(), Some("Run tests"));
    assert_eq!((log.lines, log.cut), (vec!["left: 400".to_owned()], false));
    let said = stand.log();
    assert!(said.contains("ARG repos/o/r/actions/jobs/7/logs\n"));
    assert!(said.contains("ARG --allow-escape-sequences\n"));

    // An older one does not know that flag, and does not need it.
    stand.answer("version", "gh version 2.96.0 (2026-07-02)\n");
    fs::remove_file(stand.dir.path().join("log")).unwrap();
    stand.gh().log(&pr, &pr.checks[0]).unwrap();
    assert!(!stand.log().contains("--allow-escape-sequences"));

    // Without the step the end of the whole log; without the log, why.
    fs::remove_file(stand.dir.path().join("job")).unwrap();
    assert_eq!(stand.gh().log(&pr, &pr.checks[0]).unwrap().lines.len(), 2);
    fs::remove_file(stand.dir.path().join("logs")).unwrap();
    stand.answer("logs.err", "gh: Not Found (HTTP 404)");
    let failed = Err(Trouble::Failed("gh: Not Found (HTTP 404)".into()));
    assert_eq!(stand.gh().log(&pr, &pr.checks[0]), failed);
}

/// A repository on branch `agent/x` with one commit and `origin` at `url`.
fn repo(url: &str) -> Fixture {
    let f = Fixture::new();
    fs::write(f.work.join("a"), "a").unwrap();
    f.git_in(&f.work, &["add", "."]);
    f.git_in(&f.work, &["commit", "-q", "-m", "one"]);
    f.git_in(&f.work, &["checkout", "-q", "-b", "agent/x"]);
    f.git_in(&f.work, &["remote", "add", "origin", url]);
    f
}

#[test]
fn the_place_of_a_branch_comes_from_git() {
    let f = repo("git@github.com:O/r.git");
    let git = |args: &[&str]| f.git_in(&f.work, args);
    // Never pushed.
    assert_eq!(place(&f.work), None);
    git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    git(&["config", "branch.agent/x.remote", "origin"]);
    git(&["config", "branch.agent/x.merge", "refs/heads/main"]);
    // Made from `origin/main`: that is not the branch.
    assert_eq!(place(&f.work), None);
    git(&["update-ref", "refs/remotes/origin/agent/x", "HEAD"]);
    let got = place(&f.work).unwrap();
    assert_eq!(
        (got.host.as_str(), got.repo.as_str(), got.branch.as_str()),
        ("github.com", "O/r", "agent/x")
    );
    assert_eq!(got.pushed.as_ref(), Some(&got.tip));

    // Pushed under another name, then deleted there after a merge.
    git(&["update-ref", "-d", "refs/remotes/origin/agent/x"]);
    git(&["config", "branch.agent/x.merge", "refs/heads/x-1"]);
    let got = place(&f.work).unwrap();
    assert_eq!((got.branch.as_str(), got.pushed), ("x-1", None));

    // A worktree has its own branch.
    let tree = f.dir.path().join("tree");
    git(&["worktree", "add", "-q", "-b", "y", tree.to_str().unwrap()]);
    git(&["update-ref", "refs/remotes/origin/y", "HEAD"]);
    assert_eq!(place(&tree).unwrap().branch, "y");

    // The remote it is pushed to, not the one it is pulled from.
    git(&[
        "remote",
        "add",
        "fork",
        "https://user:pw@ssh.github.com/me/r",
    ]);
    git(&["config", "remote.pushDefault", "fork"]);
    git(&["update-ref", "refs/remotes/fork/agent/x", "HEAD"]);
    assert_eq!(place(&f.work).unwrap().repo, "me/r");

    git(&["checkout", "-q", "--detach"]);
    assert_eq!(place(&f.work), None);
    assert_eq!(place(f.dir.path().join("own").as_path()), None);
}

#[test]
fn other_hosts_are_not_github() {
    for (url, host) in [
        ("https://acme.ghe.com/o/r.git", Some("acme.ghe.com")),
        ("ssh://git@ssh.github.com:443/o/r.git", Some("github.com")),
        ("git@gitlab.com:o/r.git", None),
        ("git@github.example.com:o/r.git", None),
        ("git@github-work:o/r.git", None),
        ("/srv/git/r.git", None),
        // The name goes into a command the user is offered.
        ("https://a;b.ghe.com/o/r.git", None),
        ("https://-a.ghe.com/o/r.git", None),
    ] {
        let f = repo(url);
        f.git_in(
            &f.work,
            &["update-ref", "refs/remotes/origin/agent/x", "HEAD"],
        );
        let got = place(&f.work).map(|p| p.host);
        assert_eq!(got.as_deref(), host, "{url}");
    }
}

#[test]
fn a_merged_one_of_an_older_branch_of_the_same_name_does_not_count() {
    let f = repo("git@github.com:o/r.git");
    let head = |dir| f.git_in(dir, &["rev-parse", "HEAD"]).trim().to_owned();
    let (work, tip) = (&f.work, head(&f.work));
    f.git_in(work, &["checkout", "-q", "--orphan", "old"]);
    f.git_in(work, &["commit", "-q", "-m", "other"]);
    let other = head(work);
    let stand = Stand::new();
    let read = |state: &str, commit: &str| {
        stand.answer(
            "Read",
            &read_answer(state, false).replace("HEAD_OID", commit),
        );
        let read = stand.gh().read("github.com", &[found()]);
        read.unwrap().remove(0).unwrap()
    };
    assert!(is_of_branch(work, &tip, &read("MERGED", &tip)));
    assert!(!is_of_branch(work, &tip, &read("MERGED", &other)));
    assert!(is_of_branch(work, &tip, &read("OPEN", &other)));
    // Where its base is fetched from.
    let open = read("OPEN", &tip);
    assert_eq!(base_remote(work, &open).as_deref(), Some("origin"));
    f.git_in(
        work,
        &["remote", "set-url", "origin", "git@github.com:me/r"],
    );
    assert_eq!(base_remote(work, &open), None);
    // A commit that is not here cannot be told.
    let unknown = "1".repeat(40);
    assert!(is_of_branch(work, &tip, &read("MERGED", &unknown)));
}

/// One request for a press, and none again when no answer comes (FR-019).
#[test]
fn a_change_is_sent_once() {
    let stand = Stand::new();
    let answer = read_answer("OPEN", false).replace(
        "\"repository\":{\"nameWithOwner\":\"o/r\"}",
        "\"mergeStateStatus\":\"BLOCKED\",\"viewerCanEnableAutoMerge\":true,\"repository\":{\"nameWithOwner\":\"o/r\",\"autoMergeAllowed\":true,\"squashMergeAllowed\":true,\"viewerPermission\":\"WRITE\"}",
    );
    stand.answer("Read", &answer);
    let gh = stand.gh();
    let pr = gh
        .read("github.com", &[found()])
        .unwrap()
        .remove(0)
        .unwrap();
    let question = ask(&pr, false).unwrap();
    let Press::Go(change) = question.press(&pr, false) else {
        panic!("nothing changed");
    };
    let sent = |stand: &Stand| stand.log().matches("RUN TurnOn\n").count();
    assert_eq!(sent(&stand), 0);
    stand
        .answer("TurnOn.err", "gh: HTTP 502")
        .answer("TurnOn.exit", "1");
    assert_eq!(
        gh.change(&change),
        Err(Refused::Lost(Trouble::Failed("gh: HTTP 502".into())))
    );
    assert_eq!(sent(&stand), 1);
    let said = r#"{"data":{"enablePullRequestAutoMerge":{"clientMutationId":null}}}"#;
    fs::remove_file(stand.dir.path().join("TurnOn.exit")).unwrap();
    stand.answer("TurnOn", said);
    assert_eq!(gh.change(&change), Ok(()));
    let log = stand.log();
    let input = log
        .lines()
        .rev()
        .find_map(|l| l.strip_prefix("IN "))
        .unwrap();
    let input: serde_json::Value = serde_json::from_str(input).unwrap();
    let sent = &input["variables"]["input"];
    assert_eq!(sent["expectedHeadOid"], "HEAD_OID");
    assert_eq!(sent["mergeMethod"], "SQUASH");
}
