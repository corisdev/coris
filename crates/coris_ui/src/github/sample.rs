//! The states of the design, for screenshots (`examples/shot.rs`).

use std::path::Path;

use coris_agent::pull_request::{SavedPullRequest, check_message, told};
use coris_agent::{SessionId, SessionWorkdir};
use coris_git::github::{
    AutoMerge, Check, CheckState, Decision, Head, Impossible, Log, Merging, Method, Review, Thread,
    Threads, TurnedOff, Wait,
};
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
        merge: Merging {
            methods: vec![Method::Squash, Method::Merge, Method::Rebase],
            method: Some(Method::Squash),
            ..Default::default()
        },
        read_at: now - 20_000,
    }
}

/// What the switch "Merge when ready" shows in the state `query`.
fn switched(pr: &mut PullRequest, query: &str, now: u64) {
    let running = |name: &str| Wait::Check(name.into(), CheckState::Running);
    let none_failed = |pr: &mut PullRequest| {
        pr.checks[0].state = CheckState::Running;
        pr.review = Review {
            decision: Decision::Required,
            ..Review::default()
        };
    };
    let on = Some(AutoMerge {
        by: None,
        by_you: true,
        method: Method::Squash,
    });
    match query {
        "on" | "ask" | "fix" => {
            none_failed(pr);
            pr.merge.waits = vec![
                running("test (linux)"),
                running("test (macos)"),
                Wait::Approvals(1),
            ];
            pr.merge.on = on.filter(|_| query != "ask");
        }
        "narrow" | "narrow-ask" => {
            none_failed(pr);
            pr.head.branch = "agent/refund-partial-amounts-and-shipping-costs".into();
            pr.checks[0].name = "integration-tests (ubuntu-24.04, postgres 16)".into();
            pr.merge.waits = vec![running(&pr.checks[0].name), Wait::Approvals(2)];
            pr.merge.on = on.filter(|_| query == "narrow");
        }
        "held" => {
            pr.merge.waits = vec![
                Wait::Check("test (linux)".into(), CheckState::Failed),
                Wait::Conflict,
                Wait::Changes,
            ];
            pr.merge.conflict = true;
            pr.merge.on = on;
        }
        "went-off" => {
            none_failed(pr);
            pr.merge.turned_off = Some(TurnedOff {
                at: now,
                by: None,
                by_you: false,
                reason: Some("The base branch was changed".into()),
            });
        }
        "ready" | "now" => {
            none_failed(pr);
            pr.checks[0].state = CheckState::Passed;
            pr.checks[1].state = CheckState::Passed;
            pr.review.decision = Decision::Approved;
            pr.merge.ready = true;
        }
        // The base requires no checks.
        "now-failed" => pr.merge.ready = true,
        "blocked" => pr.merge.blocked = Some(Impossible::OffInRepository),
        _ => {}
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
    let mut pr = match query {
        "hint" | "signin" => None,
        "merged" | "left" => Some(pull(PrState::Merged, now)),
        "closed" => Some(pull(PrState::Closed, now)),
        _ => Some(pull(PrState::Open, now)),
    };
    if let Some(pr) = &mut pr {
        switched(pr, query, now);
    }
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
        refused: (query == "refused").then(|| {
            let why = "Could not reach GitHub.".to_owned();
            (UnderWay::TurningOn, why)
        }),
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
        placed: 0,
        fixing: BTreeMap::new(),
        asking: BTreeMap::new(),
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
                if query == "went-off" {
                    let saved = pr.as_ref().map(|pr| told(None, pr, false).0);
                    session.info.pull_request = saved.map(|s| SavedPullRequest {
                        went_off: true,
                        ..s
                    });
                }
            }
        });
        if let Some(pr) = pr.as_ref().filter(|_| matches!(query, "on" | "narrow")) {
            shell.turn_on_fixing(id, pr, cx);
        }
        match (query, &pr) {
            ("ask" | "narrow-ask" | "now" | "now-failed", Some(pr)) => {
                return shell.ask_merge(id, pr, window, cx);
            }
            ("fix", Some(pr)) => return shell.ask_fixing(id, pr, window, cx),
            _ => {}
        }
        match query {
            "popover" | "narrow" | "old" | "on" | "held" | "refused" | "ready" | "blocked" => {
                shell.open_pull_of_row(id, window, cx)
            }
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
