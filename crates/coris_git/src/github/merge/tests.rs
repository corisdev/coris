use super::super::{Decision, Head, Merging, PrState, Review};
use super::*;

fn check(name: &str, state: CheckState) -> Check {
    Check {
        name: name.into(),
        workflow: None,
        state,
        cancelled: false,
        required: false,
        started_at: None,
        ended_at: None,
        url: None,
        log: None,
        summary: None,
    }
}

/// Open, and it waits for one check.
fn pr() -> PullRequest {
    PullRequest {
        id: "PR_1".into(),
        host: "github.com".into(),
        repo: "o/r".into(),
        number: 128,
        url: String::new(),
        title: "T".into(),
        state: PrState::Open,
        head: Head {
            repo: "o/r".into(),
            branch: "b".into(),
            commit: "c1".into(),
        },
        base: "main".into(),
        additions: 0,
        deletions: 0,
        files: 0,
        opened_at: 0,
        ended_at: None,
        merged_by: None,
        checks: vec![check("test", CheckState::Running)],
        review: Review {
            decision: Decision::None,
            ..Default::default()
        },
        merge: Merging {
            waits: vec![Wait::Check("test".into(), CheckState::Running)],
            methods: vec![Method::Squash, Method::Rebase],
            method: Some(Method::Squash),
            ..Default::default()
        },
        read_at: 0,
    }
}

fn changed(change: impl FnOnce(&mut PullRequest)) -> PullRequest {
    let mut pr = pr();
    change(&mut pr);
    pr
}

fn ready(pr: &mut PullRequest) {
    pr.merge.ready = true;
    pr.merge.waits.clear();
}

fn auto() -> AutoMerge {
    AutoMerge {
        by: Some("me".into()),
        by_you: true,
        method: Method::Squash,
    }
}

/// The first table of data-model.md, "The switch".
#[test]
fn each_row_of_the_switch() {
    use UnderWay::*;
    let row = |change: fn(&mut PullRequest), trouble: Option<Trouble>, way| {
        super::row(&changed(change), trouble.as_ref(), way)
    };
    let offline = || Some(Trouble::Offline);
    assert_eq!(row(|_| {}, None, None), Some(Row::Off));
    assert_eq!(row(ready, None, None), Some(Row::Ready));
    assert_eq!(row(|p| p.state = PrState::Merged, None, None), None);
    assert_eq!(row(|p| p.state = PrState::Closed, None, None), None);
    let queued = |p: &mut PullRequest| p.merge.queued = true;
    assert_eq!(row(queued, offline(), Some(Merging)), Some(Row::Queued));
    let way = Some(Row::UnderWay(TurningOff));
    assert_eq!(
        row(|p| p.merge.on = Some(auto()), None, Some(TurningOff)),
        way
    );
    let on = Some(Row::On {
        auto: auto(),
        waits: pr().merge.waits,
    });
    assert_eq!(row(|p| p.merge.on = Some(auto()), offline(), None), on);
    assert_eq!(
        row(ready, offline(), None),
        Some(Row::Trouble(Trouble::Offline))
    );
    let blocked = |p: &mut PullRequest| p.merge.blocked = Some(Impossible::NoAccess);
    assert_eq!(
        row(blocked, None, None),
        Some(Row::Impossible(Impossible::NoAccess))
    );
    assert_eq!(
        row(|p| p.merge.unknown = true, None, None),
        Some(Row::Unknown)
    );
}

/// The second table.
#[test]
fn a_press_goes_only_for_what_was_shown() {
    let when = ask(&pr(), false).unwrap();
    assert_eq!(when.kind(), Kind::WhenReady);
    let Press::Go(change) = when.press(&pr(), false) else {
        panic!("nothing changed");
    };
    assert_eq!(change.under_way(), UnderWay::TurningOn);

    let again = |question: &Question, fresh: PullRequest| match question.press(&fresh, false) {
        Press::Again(q) => {
            assert!(q.changed());
            assert_eq!(q.shown(), &fresh);
            q.kind()
        }
        other => panic!("{other:?}"),
    };
    // Ready by now: this button never merges (FR-017).
    assert_eq!(again(&when, changed(ready)), Kind::Now);
    let differs: [fn(&mut PullRequest); 5] = [
        |p| p.head.commit = "c2".into(),
        |p| p.base = "next".into(),
        |p| p.merge.waits.push(Wait::Approvals(1)),
        |p| p.merge.methods = vec![Method::Squash],
        |p| p.merge.queue = true,
    ];
    for differs in differs {
        assert_eq!(again(&when, changed(differs)), Kind::WhenReady);
    }

    let now = ask(&changed(ready), false).unwrap();
    assert_eq!(now.kind(), Kind::Now);
    assert!(matches!(now.press(&changed(ready), false), Press::Go(_)));
    // Only the commit that was shown (FR-018).
    let moved = changed(|p| {
        ready(p);
        p.head.commit = "c2".into();
    });
    assert_eq!(again(&now, moved), Kind::Now);
    let failed = changed(|p| {
        ready(p);
        p.checks[0].state = CheckState::Failed;
    });
    assert_eq!(again(&now, failed), Kind::Now);
    assert_eq!(again(&now, pr()), Kind::WhenReady);

    // Nothing left to ask.
    let over: [fn(&mut PullRequest); 6] = [
        |p| p.state = PrState::Merged,
        |p| p.state = PrState::Closed,
        |p| p.merge.on = Some(auto()),
        |p| p.merge.queued = true,
        |p| p.merge.unknown = true,
        |p| p.merge.blocked = Some(Impossible::Draft),
    ];
    for over in over {
        assert_eq!(when.press(&changed(over), false), Press::Over);
        assert_eq!(now.press(&changed(over), false), Press::Over);
    }
}

#[test]
fn a_fix_that_can_be_merged_is_part_of_the_question() {
    let question = ask(&pr(), false).unwrap();
    // Turned on while the dialog was open.
    let Press::Again(question) = question.press(&pr(), true) else {
        panic!("it was not said");
    };
    assert!(question.fixing());
    assert!(matches!(question.press(&pr(), true), Press::Go(_)));
    assert!(matches!(question.press(&pr(), false), Press::Go(_)));
}

#[test]
fn the_method_stays_as_chosen_while_it_is_allowed() {
    let mut question = ask(&pr(), false).unwrap();
    assert_eq!(question.method(), Some(Method::Squash));
    question.choose(Method::Merge);
    assert_eq!(question.method(), Some(Method::Squash), "not allowed");
    question.choose(Method::Rebase);
    let Press::Again(again) = question.press(&changed(ready), false) else {
        panic!("ready");
    };
    assert_eq!(again.method(), Some(Method::Rebase));
    let queue = ask(&changed(|p| p.merge.queue = true), false).unwrap();
    assert_eq!((queue.methods(), queue.method()), (&[][..], None));
}

#[test]
fn a_check_that_is_not_required_is_named_only_when_it_merges_now() {
    let names = |pr: &PullRequest| {
        let question = ask(pr, false).unwrap();
        let names = question.not_waited().map(|c| c.name.clone());
        names.collect::<Vec<_>>()
    };
    assert!(names(&pr()).is_empty());
    assert_eq!(names(&changed(ready)), ["test"]);
}

/// Each request, with the commit that was shown and no branch to delete.
#[test]
fn the_requests() {
    let go = |change: fn(&mut PullRequest)| {
        let pr = changed(change);
        match ask(&pr, false).unwrap().press(&pr, false) {
            Press::Go(change) => change,
            other => panic!("{other:?}"),
        }
    };
    let queue = |p: &mut PullRequest| {
        ready(p);
        p.merge.queue = true;
    };
    let squash =
        json!({ "pullRequestId": "PR_1", "expectedHeadOid": "c1", "mergeMethod": "SQUASH" });
    let plain = json!({ "pullRequestId": "PR_1", "expectedHeadOid": "c1" });
    for (change, name, input) in [
        (go(|_| {}), "enablePullRequestAutoMerge", squash.clone()),
        (
            go(|p| p.merge.queue = true),
            "enablePullRequestAutoMerge",
            plain.clone(),
        ),
        (go(ready), "mergePullRequest", squash),
        (go(queue), "enqueuePullRequest", plain),
        (
            Change::turn_off(&pr()),
            "disablePullRequestAutoMerge",
            json!({ "pullRequestId": "PR_1" }),
        ),
    ] {
        let (query, field, sent) = change.request();
        assert_eq!((field, sent), (name, input));
        assert!(query.contains(&format!("{name}(input:$input)")));
        assert!(!query.to_lowercase().contains("delete"));
    }
}

/// contracts/gh.md is all there is (FR-002).
#[test]
fn nothing_else_changes_anything_on_github() {
    let sources = [
        include_str!("../merge.rs"),
        include_str!("../gh.rs"),
        include_str!("../query.rs"),
        include_str!("../log.rs"),
        include_str!("../schedule.rs"),
        include_str!("../../github.rs"),
    ];
    let all = sources.concat();
    let requests: Vec<&str> = all
        .match_indices("\"mutation ")
        .map(|(at, start)| all[at + start.len()..].split('(').next().unwrap())
        .collect();
    assert_eq!(requests, ["TurnOn", "TurnOff", "Merge", "Queue"]);
    assert_eq!(all.matches("mutation").count(), requests.len());
    // Two ways to call `gh`, and its version; REST only reads.
    assert_eq!(all.matches("\"--input\"").count(), 2);
    assert!(!all.contains("--method") && !all.contains("\"-X\""));
    assert_eq!(all.matches("Command::new").count(), 1);
}

#[test]
fn what_it_waits_for_in_one_line() {
    let check = |name: &str| Wait::Check(name.into(), CheckState::Waiting);
    for (waits, text) in [
        (vec![], ""),
        (vec![check("deploy")], "deploy"),
        (
            vec![check("a"), check("b"), Wait::Approvals(1)],
            "2 checks and 1 approval",
        ),
        (
            vec![Wait::Conflict, Wait::Changes, Wait::Conversations(2)],
            "conflicts with main, the requested changes and 2 open comments",
        ),
        (vec![Wait::Behind], "an update from main"),
        (vec![Wait::Rules], "the rules of main"),
    ] {
        assert_eq!(waits_for(&waits, "main"), text);
    }
}

#[test]
fn who_turned_it_off_is_named() {
    use super::super::TurnedOff;
    let off = |by: Option<&str>, by_you, reason: Option<&str>| {
        who_turned_off(&changed(|p| {
            p.merge.turned_off = Some(TurnedOff {
                at: 1,
                by: by.map(Into::into),
                by_you,
                reason: reason.map(Into::into),
            })
        }))
        .unwrap()
    };
    assert_eq!(who_turned_off(&pr()), None);
    assert_eq!(off(Some("me"), true, None), "By you");
    assert_eq!(
        off(Some("reviewer-a"), false, None),
        "By reviewer-a on GitHub"
    );
    assert_eq!(off(None, false, Some("Base moved")), "Base moved");
    assert_eq!(off(None, false, None), "GitHub gave no reason");
}
