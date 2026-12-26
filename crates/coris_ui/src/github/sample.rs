//! The states of the design, for screenshots (`examples/shot.rs`).

use std::path::Path;

use coris_agent::pull_request::check_message;
use coris_agent::{SessionId, SessionWorkdir};
use coris_git::github::{Check, CheckState, Decision, Head, Log, Merging, Review, Thread, Threads};
use gpui_kit::{Entity, Window};

use super::*;
use crate::Shell;

const MINUTE: u64 = 60_000;

fn check(name: &str, state: CheckState, now: u64) -> Check {
    let ran = |from: u64, to: Option<u64>| (Some(now - from), to.map(|t| now - t));
    let (started_at, ended_at) = match state {
        CheckState::Running => ran(2 * MINUTE, None),
        CheckState::Waiting => (None, None),
        _ => ran(10 * MINUTE, Some(10 * MINUTE - 192_000)),
    };
    Check {
        name: name.into(),
        workflow: Some("CI".into()),
        state,
        cancelled: false,
        required: true,
        started_at,
        ended_at,
        url: None,
        log: None,
        summary: None,
    }
}

fn pull(state: PrState, now: u64) -> PullRequest {
    let mut checks = vec![
        check("test (linux)", CheckState::Failed, now),
        check("test (macos)", CheckState::Running, now),
    ];
    let passed = ["lint", "build", "typos", "docs", "audit", "msrv"];
    checks.extend(passed.map(|n| check(n, CheckState::Passed, now)));
    let number = 128;
    PullRequest {
        id: "PR".into(),
        host: "github.com".into(),
        repo: "shoal/shop".into(),
        number,
        url: format!("https://github.com/shoal/shop/pull/{number}"),
        title: "Add the refund endpoint".into(),
        state,
        head: Head {
            repo: "shoal/shop".into(),
            branch: "agent/refund".into(),
            commit: "1".repeat(40),
        },
        base: "main".into(),
        additions: 51,
        deletions: 3,
        files: 2,
        opened_at: now - 125 * MINUTE,
        ended_at: (state != PrState::Open).then_some(now),
        merged_by: None,
        checks,
        review: Review {
            decision: Decision::ChangesRequested,
            reviewers: 1,
            approvals: 0,
            changes_at: Some(now),
            open_threads: 3,
        },
        merge: Merging::default(),
        read_at: now - 20_000,
    }
}

fn threads() -> Threads {
    let thread = |id: &str, author: &str, path: &str, line, text: &str| Thread {
        id: id.into(),
        place: Some((path.into(), Some(line))),
        line_text: None,
        author: author.into(),
        bot: false,
        text: text.into(),
        url: None,
        replies: Vec::new(),
    };
    let first = "Return 422 here, the body is valid JSON.";
    let second = "What if the order was refunded in part?";
    let third = "Nice. Could this be a const?";
    Threads {
        open: vec![
            thread("1", "reviewer-a", "src/orders.rs", 42, first),
            thread("2", "reviewer-a", "src/orders.rs", 57, second),
            thread("3", "reviewer-b", "src/refund.rs", 12, third),
        ],
        general: Vec::new(),
        more: false,
    }
}

/// Puts the state `query` in front, without a reader.
pub(crate) fn show(
    shell: &Entity<Shell>,
    id: &SessionId,
    query: &str,
    folder: &Path,
    window: &mut Window,
    cx: &mut App,
) {
    let now = coris_agent::now_millis();
    let host = "github.com".to_owned();
    let pr = match query {
        "hint" | "signin" => None,
        "merged" | "left" => Some(pull(PrState::Merged, now)),
        "closed" => Some(pull(PrState::Closed, now)),
        _ => Some(pull(PrState::Open, now)),
    };
    let trouble = match query {
        "hint" => Some(Trouble::NoGh),
        "signin" => Some(Trouble::NotSignedIn { host: host.clone() }),
        "old" => Some(Trouble::Offline),
        _ => None,
    };
    let place = Place {
        host,
        repo: "shoal/shop".into(),
        branch: "agent/refund".into(),
        tip: "1".repeat(40),
        pushed: None,
    };
    let branch = Branch {
        pr: pr.clone().map(Rc::new),
        left: (query == "left").then_some(2),
        trouble,
        ..Default::default()
    };
    cx.set_global(GitHub {
        dir: PathBuf::new(),
        started: cx.background_executor().now(),
        branches: BTreeMap::from([(key(&place), branch)]),
        places: BTreeMap::from([(folder.to_path_buf(), Some(place))]),
        places_at: None,
        placing: false,
        busy: BTreeSet::new(),
        step: 0,
        gh: None,
        hint_closed: false,
    });
    shell.update(cx, |shell, cx| {
        shell.agents.update(cx, |a, _| {
            if let Some(session) = a.session_mut(id) {
                session.info.workdir = SessionWorkdir::Worktree {
                    project: folder.into(),
                    worktree: folder.into(),
                    branch: "agent/refund".into(),
                    base: "main".into(),
                };
            }
        });
        match query {
            "popover" | "narrow" | "old" => shell.open_pull_of_row(id, window, cx),
            "passed" => {
                shell.open_pull_of_row(id, window, cx);
                shell.in_pull(id, cx, |open| open.passed = true);
            }
            "comments" => {
                shell.open_pull_of_row(id, window, cx);
                let list = comments::Comments::sample(threads(), &["1", "2"]);
                shell.in_pull(id, cx, |open| open.comments = Some(list));
            }
            "message" => {
                let failed = check("test (linux)", CheckState::Failed, now);
                let said = "---- refund::partial stdout ----\nassertion `left == right` failed\n  \
                    left: 400\n right: 422\ntest result: FAILED. 211 passed; 1 failed";
                let log = Log {
                    step: Some("Run tests".into()),
                    lines: said.lines().map(str::to_owned).collect(),
                    cut: true,
                };
                let (text, log) = check_message(128, &[(&failed, Some(&log))]);
                shell.put_in_message(id, &text, log, window, cx);
                shell
                    .agents
                    .update(cx, |a, cx| a.toggle_attached_text(id, 1, cx));
            }
            _ => {}
        }
    });
}
