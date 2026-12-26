use super::*;
use crate::github::Mark;

fn node() -> Value {
    json!({
        "id": "PR_1", "number": 128, "title": "Add the refund endpoint",
        "url": "https://github.com/o/r/pull/128", "isDraft": false, "state": "OPEN",
        "createdAt": "2026-12-26T10:00:00Z", "mergeStateStatus": "BLOCKED",
        "headRefName": "agent/refund", "headRefOid": "c1",
        "headRepository": { "nameWithOwner": "o/r" }, "baseRefName": "main",
        "additions": 51, "deletions": 3, "changedFiles": 2,
        "viewerCanEnableAutoMerge": true,
        "reviewThreads": { "nodes": [] },
        "repository": {
            "nameWithOwner": "o/r", "autoMergeAllowed": true, "squashMergeAllowed": true,
            "mergeCommitAllowed": true, "rebaseMergeAllowed": true,
            "viewerDefaultMergeMethod": "MERGE", "viewerPermission": "WRITE"
        },
    })
}

fn run(name: &str, status: &str, conclusion: Option<&str>) -> Value {
    json!({
        "__typename": "CheckRun", "databaseId": 7, "name": name, "status": status,
        "conclusion": conclusion, "startedAt": "2026-12-26T10:00:00Z", "isRequired": false,
        "detailsUrl": "https://github.com/o/r/actions/runs/1/job/7",
        "checkSuite": { "app": { "slug": "github-actions" },
            "workflowRun": { "event": "push", "workflow": { "name": "CI" } } },
    })
}

fn with(changes: Value) -> PullRequest {
    let mut node = node();
    for (key, value) in changes.as_object().unwrap() {
        node[key] = value.clone();
    }
    pull_request("github.com", "me", &node, &[], 5).unwrap()
}

fn rollup(nodes: Vec<Value>) -> Value {
    json!({ "contexts": { "nodes": nodes } })
}

#[test]
fn a_time_is_read() {
    assert_eq!(time(&json!("1970-01-01T00:00:01Z")), Some(1_000));
    assert_eq!(
        time(&json!("2026-12-02T18:44:07Z")),
        Some(1_796_237_047_000)
    );
    assert_eq!(
        time(&json!("2024-02-29T00:00:00Z")),
        Some(1_709_164_800_000)
    );
    assert_eq!(time(&json!("soon")), None);
}

#[test]
fn the_newest_open_one_of_the_own_branch_wins() {
    let pr = |n: u64, state: &str, at: &str, head: &str| {
        json!({ "id": format!("P{n}"), "number": n, "state": state, "createdAt": at,
            "headRepository": { "nameWithOwner": head } })
    };
    let mut repo = json!({
        "nameWithOwner": "Me/R",
        "pullRequests": { "nodes": [
            pr(1, "MERGED", "2026-03", "me/r"), pr(2, "OPEN", "2026-01", "me/r"),
            // Someone else's branch of the same name.
            pr(3, "OPEN", "2026-04", "you/r"),
        ]},
        "parent": { "pullRequests": { "nodes": [
            pr(4, "OPEN", "2026-02", "me/r"), pr(5, "OPEN", "2026-09", "x/r"),
        ]}},
    });
    assert_eq!(newest(&repo).unwrap().number, 4);
    repo["parent"] = Value::Null;
    assert_eq!(newest(&repo).unwrap().number, 2);
    repo["pullRequests"]["nodes"]
        .as_array_mut()
        .unwrap()
        .remove(1);
    assert_eq!(newest(&repo).unwrap().number, 1);
    // A repository this login cannot see.
    assert_eq!(newest(&Value::Null), None);
}

#[test]
fn each_word_of_a_check_has_a_meaning() {
    use CheckState::*;
    for (status, conclusion, state) in [
        ("QUEUED", None, Waiting),
        ("WAITING", None, Waiting),
        ("SOMETHING_NEW", None, Waiting),
        ("IN_PROGRESS", None, Running),
        ("COMPLETED", Some("SUCCESS"), Passed),
        ("COMPLETED", Some("NEUTRAL"), Passed),
        ("COMPLETED", Some("SKIPPED"), Skipped),
        ("COMPLETED", Some("STALE"), Skipped),
        ("COMPLETED", Some("ACTION_REQUIRED"), Waiting),
        ("COMPLETED", Some("FAILURE"), Failed),
        ("COMPLETED", Some("TIMED_OUT"), Failed),
        ("COMPLETED", Some("STARTUP_FAILURE"), Failed),
        ("COMPLETED", Some("CANCELLED"), Failed),
        ("COMPLETED", Some("SOMETHING_NEW"), Failed),
        ("COMPLETED", None, Failed),
    ] {
        let check = check(&run("a", status, conclusion)).unwrap();
        assert_eq!(check.state, state, "{status} {conclusion:?}");
        assert_eq!(check.cancelled, conclusion == Some("CANCELLED"));
    }
    for (word, state) in [
        ("SUCCESS", Passed),
        ("PENDING", Running),
        ("EXPECTED", Waiting),
        ("ERROR", Failed),
        ("FAILURE", Failed),
    ] {
        let node = json!({ "__typename": "StatusContext", "context": "ci/x", "state": word });
        assert_eq!(check(&node).unwrap().state, state, "{word}");
    }
}

#[test]
fn failed_checks_come_first_and_only_actions_have_a_log() {
    let mut other = run("coverage", "COMPLETED", Some("FAILURE"));
    other["checkSuite"]["app"]["slug"] = json!("codecov");
    other["title"] = json!("71% of lines");
    let mut again = run("test", "COMPLETED", Some("FAILURE"));
    again["startedAt"] = json!("2026-12-26T11:00:00Z");
    let pr = with(json!({ "statusCheckRollup": rollup(vec![
        run("lint", "COMPLETED", Some("SUCCESS")),
        // Ran twice: the later one counts, in whichever order they come.
        again.clone(), run("test", "COMPLETED", Some("SUCCESS")),
        run("mac", "IN_PROGRESS", None),
        other,
    ])}));
    let names: Vec<_> = pr.checks.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["coverage", "test", "mac", "lint"]);
    assert_eq!(pr.checks[0].log, None);
    assert_eq!(pr.checks[0].summary.as_deref(), Some("71% of lines"));
    let job_of = |repo: &str| Job {
        repo: repo.into(),
        id: 7,
    };
    assert_eq!(pr.checks[1].log, Some(job_of("o/r")));
    assert_eq!((pr.mark(), pr.checks_ended()), (Some(Mark::Failed), false));
    // The repository becomes part of a path.
    assert_eq!(job("https://github.com/../x/actions/runs/1", 7), None);
    assert_eq!(job("https://github.com/o/r?x/actions/1", 7), None);
}

#[test]
fn a_required_check_that_never_reported_waits() {
    let base = json!({ "rules": { "nodes": [
        { "type": "REQUIRED_STATUS_CHECKS", "parameters":
            { "requiredStatusChecks": [{ "context": "lint" }, { "context": "deploy" }] } },
    ]}});
    let pr = with(json!({
        "baseRef": base,
        "statusCheckRollup": rollup(vec![run("lint", "COMPLETED", Some("SUCCESS"))]),
    }));
    assert_eq!(pr.checks[0].name, "deploy");
    assert_eq!(pr.checks[0].state, CheckState::Waiting);
    assert!(!pr.checks_ended() && pr.checks[1].required);
    let wait = Wait::Check("deploy".into(), CheckState::Waiting);
    assert_eq!(pr.merge.waits, [wait]);
}

#[test]
fn the_mark_is_the_first_that_applies() {
    let failed = || rollup(vec![run("a", "COMPLETED", Some("FAILURE"))]);
    let running = || rollup(vec![run("a", "IN_PROGRESS", None)]);
    let passed = || rollup(vec![run("a", "COMPLETED", Some("SUCCESS"))]);
    let open = || json!({ "nodes": [{ "isResolved": true }, { "isResolved": false }] });
    let mark = |changes: Value| with(changes).mark();
    let dirty = "DIRTY";
    assert_eq!(mark(json!({})), None);
    assert_eq!(
        mark(json!({ "statusCheckRollup": failed(), "mergeStateStatus": dirty })),
        Some(Mark::Failed)
    );
    assert_eq!(
        mark(json!({ "reviewThreads": open(), "mergeStateStatus": dirty })),
        Some(Mark::Conflict)
    );
    assert_eq!(
        mark(json!({ "statusCheckRollup": running(), "reviewThreads": open() })),
        Some(Mark::Changes)
    );
    assert_eq!(
        mark(json!({ "statusCheckRollup": running(), "reviewDecision": "CHANGES_REQUESTED" })),
        Some(Mark::Changes)
    );
    assert_eq!(
        mark(json!({ "statusCheckRollup": running() })),
        Some(Mark::Running)
    );
    assert_eq!(
        mark(json!({ "statusCheckRollup": passed() })),
        Some(Mark::Passed)
    );
    // A draft has its own icon and the mark; one that is over has none.
    let draft = with(json!({ "statusCheckRollup": failed(), "isDraft": true }));
    assert_eq!(
        (draft.state, draft.mark()),
        (PrState::Draft, Some(Mark::Failed))
    );
    assert_eq!(
        mark(json!({ "statusCheckRollup": failed(), "state": "MERGED" })),
        None
    );
}

#[test]
fn what_github_waits_for() {
    let base = json!({
        "refUpdateRule": { "requiredApprovingReviewCount": 1, "requiresConversationResolution": true },
        "rules": { "nodes": [{ "type": "PULL_REQUEST", "parameters":
            { "requiredApprovingReviewCount": 2, "allowedMergeMethods": ["SQUASH", "REBASE"] } }] },
    });
    let approval = json!({ "nodes": [
        { "state": "APPROVED", "authorCanPushToRepository": true },
        { "state": "APPROVED", "authorCanPushToRepository": false },
    ]});
    let pr = with(json!({
        "baseRef": base, "latestOpinionatedReviews": approval, "reviewDecision": "REVIEW_REQUIRED",
        "reviewThreads": { "nodes": [{ "isResolved": false }] },
    }));
    assert_eq!(pr.merge.waits, [Wait::Approvals(1), Wait::Conversations(1)]);
    // The default is not among those left.
    assert_eq!(pr.merge.methods, [Method::Squash, Method::Rebase]);
    assert_eq!(pr.merge.method, Some(Method::Squash));
    assert_eq!((pr.merge.ready, pr.merge.blocked), (false, None));

    assert_eq!(with(json!({})).merge.waits, [Wait::Rules]);
    assert_eq!(
        with(json!({ "mergeStateStatus": "BEHIND" })).merge.waits,
        [Wait::Behind]
    );
    let unknown = with(json!({ "mergeStateStatus": "UNKNOWN" })).merge;
    assert_eq!((unknown.unknown, unknown.waits.len()), (true, 0));
    for word in ["CLEAN", "HAS_HOOKS", "UNSTABLE"] {
        let merge = with(json!({ "mergeStateStatus": word })).merge;
        assert_eq!((merge.ready, merge.waits.len()), (true, 0), "{word}");
    }
    assert!(
        !with(json!({ "mergeStateStatus": "CLEAN", "isDraft": true }))
            .merge
            .ready
    );
}

#[test]
fn why_it_is_not_possible() {
    let blocked = |changes: Value| with(changes).merge.blocked;
    let repo = |key: &str, value: Value| {
        let mut repo = node()["repository"].clone();
        repo[key] = value;
        json!({ "repository": repo })
    };
    assert_eq!(blocked(json!({ "isDraft": true })), Some(Impossible::Draft));
    assert_eq!(
        blocked(repo("viewerPermission", json!("READ"))),
        Some(Impossible::NoAccess)
    );
    assert_eq!(
        blocked(repo("autoMergeAllowed", json!(false))),
        Some(Impossible::OffInRepository)
    );
    assert_eq!(
        blocked(json!({ "viewerCanEnableAutoMerge": false })),
        Some(Impossible::Other)
    );
    // Ready: auto-merge is not needed.
    let mut ready = repo("autoMergeAllowed", json!(false));
    ready["mergeStateStatus"] = json!("CLEAN");
    assert_eq!(blocked(ready), None);
}

#[test]
fn who_turned_it_on_and_off() {
    let on = |login: &str| {
        let request = json!({ "mergeMethod": "SQUASH", "enabledBy": { "login": login } });
        with(json!({ "autoMergeRequest": request }))
            .merge
            .on
            .unwrap()
    };
    assert_eq!((on("me").by_you, on("me").method), (true, Method::Squash));
    assert_eq!((on("x").by_you, on("x").by.as_deref()), (false, Some("x")));
    let off = |code: &str, login: &str| {
        let event = json!({ "createdAt": "1970-01-01T00:00:01Z", "reasonCode": code,
            "reason": "Pushed to", "disabler": { "login": login } });
        let items = json!({ "nodes": [event] });
        with(json!({ "timelineItems": items }))
            .merge
            .turned_off
            .unwrap()
    };
    let by_me = off("manually_disabled", "me");
    assert_eq!((by_me.by_you, by_me.reason), (true, None));
    let github = off("push_from_non_writer", "me");
    assert_eq!((github.by_you, github.by, github.at), (false, None, 1_000));
    assert_eq!(github.reason.as_deref(), Some("Pushed to"));
}

#[test]
fn open_threads_in_the_order_of_the_files_with_their_replies() {
    let comment = |who: &str, kind: &str, body: &str| {
        json!({ "id": body, "author": { "login": who, "__typename": kind }, "body": body,
            "diffHunk": "@@ -1 +1,2 @@\n a\n+    let x = 1;" })
    };
    let thread = |id: &str, path: &str, line: Value, resolved: bool, bodies: Vec<Value>| {
        json!({ "id": id, "isResolved": resolved, "path": path, "line": line,
            "originalLine": 9, "comments": { "nodes": bodies } })
    };
    let read = threads(&json!({
        "reviewThreads": { "pageInfo": { "hasNextPage": true }, "nodes": [
            thread("t1", "b.rs", json!(3), false, vec![comment("a", "User", "one")]),
            thread("t2", "a.rs", json!(null), false,
                vec![comment("a", "User", "two"), comment("b", "User", "re")]),
            thread("t3", "a.rs", json!(1), true, vec![comment("a", "User", "done")]),
        ]},
        "reviews": { "nodes": [comment("a", "User", "whole"), comment("a", "User", "")] },
        "comments": { "nodes": [comment("ci", "Bot", "report")] },
    }));
    let ids: Vec<_> = read.open.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["t2", "t1"]);
    // An outdated one keeps the line it was written on.
    assert_eq!(read.open[0].place, Some(("a.rs".into(), Some(9))));
    assert_eq!(read.open[0].line_text.as_deref(), Some("    let x = 1;"));
    assert_eq!(read.open[0].replies.len(), 1);
    let general: Vec<_> = read
        .general
        .iter()
        .map(|t| (t.text.as_str(), t.bot))
        .collect();
    assert_eq!(general, [("whole", false), ("report", true)]);
    assert!(read.more);
}
