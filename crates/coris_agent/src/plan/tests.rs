use super::*;
use crate::testing::{PlanOption, claude_plan_options, codex_plan_options};
use crate::{RequestId, Update};

fn options(list: &[PlanOption]) -> Vec<PermissionOption> {
    list.iter()
        .map(|(id, label, kind)| PermissionOption {
            id: id.to_string(),
            label: label.to_string(),
            kind: *kind,
        })
        .collect()
}

use PermissionOptionKind::{AllowAlways, AllowOnce, RejectOnce};

/// FR-004, SC-002: the most careful choice first, whatever the order.
#[test]
fn the_main_button_is_the_most_careful_choice() {
    let mut list = options(&claude_plan_options());
    for _ in 0..list.len() {
        list.rotate_left(1);
        for reversed in [false, true] {
            let mut list = list.clone();
            if reversed {
                list.reverse();
            }
            let choices = choices(&list);
            let ids: Vec<&str> = choices.allow.iter().map(|c| c.option.as_str()).collect();
            assert_eq!(
                ids,
                ["exit-plan-default", "exit-plan-auto", "exit-plan-bypass"]
            );
            assert_eq!(choices.allow[0].label, "Approve, ask for edits");
            assert_eq!(choices.allow[2].care, Care::AsksNothing);
            assert_eq!(choices.refuse.as_deref(), Some("reject"));
        }
    }
    let list = options(&[
        (
            "exit-plan-accept-edits",
            "Yes, auto-accept edits",
            AllowAlways,
        ),
        (
            "exit-plan-default",
            "Yes, manually approve edits",
            AllowOnce,
        ),
    ]);
    let cares: Vec<Care> = choices(&list).allow.iter().map(|c| c.care).collect();
    assert_eq!(cares, [Care::AsksEdits, Care::AcceptsEdits]);
    assert_eq!(choices(&list).refuse, None);
}

#[test]
fn one_way_to_approve_reads_approve() {
    let choices = choices(&options(&codex_plan_options()));
    assert_eq!(choices.allow.len(), 1);
    assert_eq!(choices.allow[0].label, "Approve");
    assert_eq!(choices.allow[0].option, "implement_plan");
    assert_eq!(choices.refuse.as_deref(), Some("revise_plan"));
}

#[test]
fn a_choice_is_judged_by_its_words() {
    for (id, label, kind, want) in [
        ("a", "Ask before each edit", AllowOnce, Care::AsksEdits),
        (
            "a",
            "Go, and don\u{2019}t ask for edits",
            AllowOnce,
            Care::Unknown,
        ),
        ("a", "Never ask before edits", AllowOnce, Care::Unknown),
        // An answer that is kept does not ask each time.
        ("a", "Manually approve", AllowAlways, Care::Unknown),
        ("a", "Full access", AllowOnce, Care::AsksNothing),
        ("yolo", "Go", AllowOnce, Care::AsksNothing),
        ("a", "Auto review", AllowOnce, Care::Alone),
        ("a", "Yes", AllowOnce, Care::Unknown),
    ] {
        let option = options(&[(id, label, kind)]).remove(0);
        assert_eq!(care(&option), want, "{label}");
    }
}

/// US1.7: an unknown choice keeps the agent's words and comes last; two
/// alike keep theirs too, or they could not be told apart.
#[test]
fn an_unknown_choice_keeps_its_text_and_comes_last() {
    let list = options(&[
        ("x", "Ship it", AllowOnce),
        ("b", "Yes, bypass permissions", AllowAlways),
        ("a1", "Auto here", AllowAlways),
        ("a2", "Auto in a worktree", AllowAlways),
        ("no", "No", RejectOnce),
    ]);
    let labels: Vec<String> = choices(&list).allow.into_iter().map(|c| c.label).collect();
    assert_eq!(
        labels,
        [
            "Auto here",
            "Auto in a worktree",
            "Approve and bypass permissions…",
            "Ship it"
        ]
    );
}

fn asked(state: PermissionState) -> Entry {
    Entry::PlanReview(Box::new(PlanReview {
        at: 1,
        agent_id: None,
        text: "x".into(),
        request: Some(PermissionRequest {
            id: RequestId(1),
            tool_call: "t".into(),
            title: String::new(),
            kind: crate::PermissionKind::Plan,
            command: None,
            diffs: vec![],
            options: options(&claude_plan_options()),
            state,
            reason: None,
        }),
        answered_at: None,
    }))
}

fn decided(option: &str, kind: PermissionOptionKind) -> PermissionState {
    PermissionState::Decided {
        option: option.into(),
        kind,
    }
}

/// US3.6, FR-011.
#[test]
fn plans_are_numbered_since_the_last_approval() {
    let refused = || asked(decided("reject", RejectOnce));
    let mut shown = crate::Conversation::default();
    shown.apply(Update::PlanText {
        id: "p".into(),
        text: "x".into(),
    });
    let entries = vec![
        refused(),
        shown.entries()[0].clone(),
        asked(PermissionState::Cancelled),
        asked(decided("exit-plan-default", AllowOnce)),
        asked(PermissionState::Pending),
    ];
    let at = |ix| round(&entries, ix).map(|r| (r.number, r.previous));
    assert_eq!(at(0), Some((1, None)));
    assert_eq!(at(1), None, "only shown");
    assert_eq!(at(2), Some((2, Some(0))));
    assert_eq!(at(3), Some((3, Some(2))));
    assert_eq!(at(4), Some((1, None)), "after an approval");
    assert_eq!(at(9), None);
}

#[test]
fn what_was_chosen_is_said_when_there_was_a_choice() {
    let said = |entry: &Entry| match entry {
        Entry::PlanReview(p) => p.chosen(),
        _ => None,
    };
    assert_eq!(
        said(&asked(decided("exit-plan-default", AllowOnce))).as_deref(),
        Some("asks for edits")
    );
    assert_eq!(said(&asked(decided("reject", RejectOnce))), None);
}

fn plan(text: &str) -> PlanReview {
    PlanReview {
        at: 1,
        agent_id: None,
        text: text.into(),
        request: None,
        answered_at: None,
    }
}

/// US1.2.
#[test]
fn a_leading_heading_is_the_title() {
    let p = plan("\n# Hoàn tiền `một phần`\n\n1. a\n");
    assert_eq!(p.title(), "Hoàn tiền một phần");
    assert_eq!(p.body(), "1. a\n");
    let p = plan("Refunds\n=======\ntext");
    assert_eq!((p.title().as_str(), p.body()), ("Refunds", "text"));
    let p = plan("1. a\n\n# Later\n");
    assert_eq!(
        (p.title().as_str(), p.body()),
        ("Plan", "1. a\n\n# Later\n")
    );
    let p = plan("#\n\ntext");
    assert_eq!((p.title().as_str(), p.body()), ("Plan", "text"));
}

const LONG: &str = "\
Mở đầu với **chữ đậm**
trên hai dòng.

## Steps

3. Kiểm tra số tiền

   ```rust
   fn a() {
       b();
   }
   ```
   - nested
     more
   - [x] done

   after the list
4. Test

| a | b |
|---|---|
| 1 | 2 |

[ref]: https://example.com
";

#[test]
fn a_plan_is_split_into_what_the_user_sees() {
    let parts = parts(LONG);
    let seen: Vec<(PartKind, u8, Option<&str>)> = parts
        .iter()
        .map(|p| (p.kind, p.depth, p.marker.as_deref()))
        .collect();
    use PartKind::*;
    assert_eq!(
        seen,
        [
            (Paragraph, 0, None),
            (Heading, 0, None),
            (Item, 1, Some("3.")),
            (Item, 2, Some("•")),
            (Item, 2, Some("☑")),
            (Item, 1, None),
            (Item, 1, Some("4.")),
            (Other, 0, None),
        ]
    );
    assert_eq!(
        parts[2].source,
        "Kiểm tra số tiền\n\n```rust\nfn a() {\n    b();\n}\n```"
    );
    assert_eq!(parts[3].source, "nested\nmore");
    // Everything but white space, markers and the reference is in one part.
    let mut rest = LONG.to_owned();
    for p in parts.iter().rev() {
        rest.replace_range(p.range.clone(), "");
    }
    let rest: String = rest.split_whitespace().collect();
    assert_eq!(rest, "3.--[x]4.[ref]:https://example.com");
    assert!(super::parts(" \n").is_empty());
}

#[test]
fn a_long_plan_is_cut_after_the_lines_it_fills() {
    let text: String = (1..=40).map(|i| format!("{i}. step {i}\n")).collect();
    let all = parts(&text);
    assert_eq!(drawn_lines(&all, 80), 40);
    assert!(head(&text, &all, 80, 12).ends_with("12. step 12"));
    let short = "one\n\ntwo";
    assert_eq!(head(short, &parts(short), 80, 12), short);
    // One long block is cut inside.
    let code = format!("```\n{}```\n", "x\n".repeat(5000));
    let all = parts(&code);
    assert_eq!(drawn_lines(&all, 80), 5000);
    assert!(head(&code, &all, 80, 12).lines().count() < 20);
    // A long line wraps.
    assert_eq!(drawn_lines(&parts(&"word ".repeat(40)), 50), 4);
}

fn marks(old: &str, new: &str) -> Vec<Mark> {
    compare(&parts(old), &parts(new))
}

/// US3.4: a renumbered step is no change.
#[test]
fn two_plans_are_compared_by_their_parts() {
    let old = "1. Add a request type\n\
               2. Check the amount against what is left to refund\n\
               3. New module payments.rs\n\
               4. Cover it with tests\n";
    let new = "1. Add a request type\n\
               2. Check the amount against what is left; answer 422\n\
               3. Cover it with\n   tests\n\
               4. Write the documentation\n";
    let found = marks(old, new);
    assert_eq!(
        found,
        [
            Mark::Same(0),
            Mark::Changed { old: 1, new: 1 },
            Mark::Removed(2),
            Mark::Same(2),
            Mark::Added(3),
        ]
    );
    assert_eq!(
        change_line(&found, 1).as_deref(),
        Some("1 changed, 1 added, 1 removed since plan 1")
    );
    assert_eq!(change_line(&marks(old, old), 1), None);
}

#[test]
fn every_part_is_named_once() {
    let long = |skip: usize| -> String {
        (0..60)
            .filter(|i| *i != skip)
            .map(|i| format!("- step {i} of the plan\n"))
            .collect()
    };
    for (old, new) in [
        (long(3), long(50)),
        (long(99), "Nothing alike\0here\n\n- x\n".to_owned()),
        (String::new(), long(1)),
        (long(1), String::new()),
        // Moved to the end.
        (
            "- a b\n- c d\n- e f\n".into(),
            "- c d\n- e f\n- a b\n".into(),
        ),
    ] {
        let (a, b) = (parts(&old), parts(&new));
        let (mut seen_old, mut seen_new) = (Vec::new(), Vec::new());
        let marks = compare(&a, &b);
        let mut same = 0;
        for m in &marks {
            match m {
                Mark::Same(n) => {
                    same += 1;
                    seen_new.push(*n)
                }
                Mark::Added(n) => seen_new.push(*n),
                Mark::Changed { old, new } => {
                    seen_old.push(*old);
                    seen_new.push(*new);
                }
                Mark::Removed(o) => seen_old.push(*o),
            }
        }
        assert_eq!(seen_new, (0..b.len()).collect::<Vec<_>>());
        assert!(seen_old.is_sorted());
        assert_eq!(seen_old.len() + same, a.len());
    }
}

/// Contract `comment-message.md`.
#[test]
fn the_drafts_of_a_plan_are_one_message_in_its_order() {
    let mut c = PlanComments::default();
    c.add(7, 3, "```\na\n\nb\n```".into(), " One function. ");
    let second = c.add(7, 1, "Check the amount".into(), "422").unwrap();
    c.add(8, 0, "other".into(), "other plan");
    assert_eq!(c.add(7, 0, "x".into(), " \n"), None);
    assert!(c.edit(second, "Return 422, not 400.") && !c.edit(second, " "));
    assert_eq!(
        c.message(7).as_deref(),
        Some(
            "> Check the amount\n\nReturn 422, not 400.\n\n\
             > ```\n> a\n>\n> b\n> ```\n\nOne function."
        )
    );
    assert_eq!((c.drafts(7), c.sent(7)), (2, 0));
    c.mark_sent(7);
    assert_eq!((c.drafts(7), c.sent(7), c.drafts(8)), (0, 2, 1));
    assert_eq!(c.message(7), None);
    assert!(
        !c.edit(second, "x") && !c.delete(second),
        "a sent one stays"
    );
    c.discard(7);
    assert_eq!(c.sent(7), 2);
    c.discard(8);
    assert_eq!(c.drafts(8), 0);
}

#[test]
fn the_plain_head_has_the_words_without_the_marks() {
    let text = "# Report\n\n**1) Files**\n- `[default]` is [read](https://a.b)\n- two\n\n```\nx = 1\n```\n\n| a | b |\n|---|---|\n| c | d |";
    assert_eq!(
        plain_head(text, 1000),
        "Report 1) Files [default] is read two x = 1 a b c d"
    );
    assert_eq!(plain_head("đường dẫn", 5), "đường");
}
