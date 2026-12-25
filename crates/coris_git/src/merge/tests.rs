use super::*;

fn kinds(chunks: &[Chunk]) -> Vec<ChunkKind> {
    chunks.iter().map(|c| c.kind).collect()
}

fn file(base: &str, current: &str, incoming: &str) -> MergeFile {
    MergeFile {
        path: "f.rs".into(),
        base: base.into(),
        current: current.into(),
        incoming: incoming.into(),
        working: String::new(),
        current_name: "HEAD".into(),
        incoming_name: "main".into(),
        current_id: None,
        incoming_id: None,
        operation: MergeOperation::Merge,
    }
}

const BASE: &str = "a\nb\nc\nd\ne\nf\ng\nh\ni\n";

#[test]
fn a_change_on_one_side_is_clean() {
    let chunks = chunks(BASE, "a\nB\nc\nd\ne\nf\ng\nh\ni\n", BASE);
    assert_eq!(
        kinds(&chunks),
        [ChunkKind::Same, ChunkKind::Current, ChunkKind::Same]
    );
    assert_eq!(chunks[1].current, 1..2);
    let chunks = chunks_of(BASE, BASE, "a\nb\nc\nd\ne\nf\ng\nh\nI\n");
    assert_eq!(kinds(&chunks), [ChunkKind::Same, ChunkKind::Incoming]);
}

fn chunks_of(base: &str, current: &str, incoming: &str) -> Vec<Chunk> {
    chunks(base, current, incoming)
}

#[test]
fn the_same_change_on_both_sides_is_clean() {
    let side = "a\nB\nc\nd\ne\nf\ng\nh\ni\n";
    assert_eq!(
        kinds(&chunks(BASE, side, side)),
        [ChunkKind::Same, ChunkKind::Both, ChunkKind::Same]
    );
}

#[test]
fn different_changes_of_one_line_conflict() {
    let chunks = chunks(
        BASE,
        "a\nB1\nc\nd\ne\nf\ng\nh\ni\n",
        "a\nB2\nc\nd\ne\nf\ng\nh\ni\n",
    );
    assert_eq!(
        kinds(&chunks),
        [ChunkKind::Same, ChunkKind::Conflict, ChunkKind::Same]
    );
    assert_eq!(
        (&chunks[1].base, &chunks[1].current, &chunks[1].incoming),
        (&(1..2), &(1..2), &(1..2))
    );
}

#[test]
fn conflicts_three_lines_apart_are_joined_and_four_apart_are_not() {
    // As git's zealous level: b and e conflict with c, d between.
    let joined = chunks(
        BASE,
        "a\nB1\nc\nd\nE1\nf\ng\nh\ni\n",
        "a\nB2\nc\nd\nE2\nf\ng\nh\ni\n",
    );
    assert_eq!(
        kinds(&joined),
        [ChunkKind::Same, ChunkKind::Conflict, ChunkKind::Same]
    );
    assert_eq!(joined[1].current, 1..5);
    assert_eq!(joined[1].base, 1..5);
    let apart = chunks(
        BASE,
        "a\nB1\nc\nd\ne\nf\nG1\nh\ni\n",
        "a\nB2\nc\nd\ne\nf\nG2\nh\ni\n",
    );
    assert_eq!(
        kinds(&apart),
        [
            ChunkKind::Same,
            ChunkKind::Conflict,
            ChunkKind::Same,
            ChunkKind::Conflict,
            ChunkKind::Same
        ]
    );
}

#[test]
fn a_conflict_is_trimmed_where_both_sides_agree() {
    // Both sides rewrite b..h, agreeing on everything but one line.
    let chunks = chunks(
        BASE,
        "a\nX\nY\nZ\nW1\nV\nU\nT\nS\ni\n",
        "a\nX\nY\nZ\nW2\nV\nU\nT\nS\ni\n",
    );
    let conflicts: Vec<&Chunk> = chunks
        .iter()
        .filter(|c| c.kind == ChunkKind::Conflict)
        .collect();
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].current, 4..5);
    assert_eq!(conflicts[0].incoming, 4..5);
}

#[test]
fn touching_changes_on_different_sides_conflict() {
    let chunks = chunks(
        BASE,
        "a\nB\nc\nd\ne\nf\ng\nh\ni\n",
        "a\nb\nC\nd\ne\nf\ng\nh\ni\n",
    );
    assert!(kinds(&chunks).contains(&ChunkKind::Conflict));
}

#[test]
fn an_add_add_conflict_has_an_empty_base_and_offers_a_combination() {
    let doc = MergeDoc::new(&file("", "one\n", "two\n"));
    assert_eq!(doc.conflicts().len(), 1);
    assert!(doc.conflicts()[0].adds_only);
    assert_eq!(doc.result(), "");
}

fn two() -> MergeDoc {
    MergeDoc::new(&file(
        BASE,
        "a\nB1\nc\nd\ne\nf\nG1\nh\ni\n",
        "a\nB2\nc\nd\ne\nf\nG2\nh\ni\n",
    ))
}

fn labels(doc: &MergeDoc) -> Vec<&'static str> {
    doc.conflicts().iter().map(|c| c.decision.label()).collect()
}

#[test]
fn the_result_starts_with_the_base_text_in_each_conflict() {
    let doc = two();
    assert_eq!(doc.result(), BASE);
    assert_eq!(doc.remaining(), 2);
    assert_eq!(labels(&doc), ["No Changes Accepted"; 2]);
}

#[test]
fn accept_remove_ignore_and_reset_follow_the_scenarios() {
    let mut doc = two();
    doc.accept(0, Side::Incoming);
    assert_eq!(doc.result(), "a\nB2\nc\nd\ne\nf\ng\nh\ni\n");
    assert_eq!(labels(&doc)[0], "Incoming Accepted");
    // Not adds only: Accept Current replaces the incoming lines.
    doc.accept(0, Side::Current);
    assert_eq!(doc.result(), "a\nB1\nc\nd\ne\nf\ng\nh\ni\n");
    doc.remove(0, Side::Current);
    assert_eq!(labels(&doc)[0], "No Changes Accepted");
    doc.ignore(1);
    assert_eq!(labels(&doc)[1], "Ignored \u{b7} base kept");
    assert_eq!(doc.remaining(), 1);
    doc.reset(1);
    assert_eq!(doc.remaining(), 2);
    assert_eq!(doc.result(), BASE);
}

#[test]
fn accepting_both_sides_of_an_addition_keeps_both_in_order() {
    let base = "a\nz\n";
    let mut doc = MergeDoc::new(&file(base, "a\nc1\nz\n", "a\ni1\nz\n"));
    assert!(doc.conflicts()[0].adds_only);
    doc.accept(0, Side::Incoming);
    doc.accept(0, Side::Current);
    assert_eq!(doc.result(), "a\ni1\nc1\nz\n");
    assert_eq!(labels(&doc)[0], "Incoming and Current Accepted");
    doc.remove(0, Side::Incoming);
    assert_eq!(doc.result(), "a\nc1\nz\n");
    assert_eq!(labels(&doc)[0], "Current Accepted");
    doc.reset(0);
    doc.combine(0, Side::Current);
    assert_eq!(doc.result(), "a\nc1\ni1\nz\n");
    assert_eq!(labels(&doc)[0], "Current and Incoming Accepted");
}

#[test]
fn a_combination_is_not_offered_when_a_side_changes_lines() {
    let mut doc = two();
    doc.combine(0, Side::Incoming);
    assert_eq!(doc.remaining(), 2);
}

#[test]
fn later_conflicts_move_with_the_text_before_them() {
    let mut doc = two();
    doc.set_text(0, "x\ny\nz\n");
    let second = doc.conflicts()[1].result.clone();
    assert_eq!(&doc.result()[second], "g\n");
}

#[test]
fn accept_all_keeps_conflicts_where_only_the_other_side_was_accepted() {
    let mut doc = two();
    doc.accept(1, Side::Current);
    doc.accept_all(Side::Incoming);
    assert_eq!(labels(&doc), ["Incoming Accepted", "Current Accepted"]);
}

#[test]
fn typing_inside_a_conflict_makes_it_manually_edited() {
    let mut doc = two();
    let at = doc.conflicts()[0].result.start;
    assert!(doc.edit(at..at + 1, "q", 0));
    assert_eq!(labels(&doc)[0], "Manually Edited");
    assert_eq!(doc.remaining(), 1);
    // Outside every conflict: only shifts.
    assert!(!doc.edit(0..0, "//\n", 5000));
    assert_eq!(&doc.result()[doc.conflicts()[0].result.clone()], "q\n");
    assert_eq!(&doc.result()[doc.conflicts()[1].result.clone()], "g\n");
    // Deleting the line before a conflict does not touch it.
    let start = doc.conflicts()[1].result.start;
    assert!(!doc.edit(start - 2..start, "", 10_000));
    assert_eq!(labels(&doc)[1], "No Changes Accepted");
}

#[test]
fn undo_steps_through_decisions_and_typing() {
    let mut doc = two();
    doc.accept(0, Side::Incoming);
    let at = doc.conflicts()[1].result.start;
    doc.edit(at..at, "x", 100);
    doc.edit(at + 1..at + 1, "y", 200); // joins the step above
    assert_eq!(labels(&doc), ["Incoming Accepted", "Manually Edited"]);
    assert!(doc.undo());
    assert_eq!(labels(&doc), ["Incoming Accepted", "No Changes Accepted"]);
    assert!(doc.undo());
    assert_eq!(doc.result(), BASE);
    assert!(!doc.undo());
    assert!(doc.redo());
    assert!(doc.redo());
    assert!(doc.result().contains("xyg\n"));
    // Ignored and no decision have the same text but stay apart.
    doc.ignore(0);
    doc.undo();
    assert_eq!(labels(&doc)[0], "Incoming Accepted");
}

#[test]
fn save_writes_markers_for_unhandled_conflicts_only() {
    let mut doc = two();
    doc.accept(0, Side::Incoming);
    assert_eq!(
        doc.file_text(),
        "a\nB2\nc\nd\ne\nf\n<<<<<<< HEAD\nG1\n=======\nG2\n>>>>>>> main\nh\ni\n"
    );
    assert_eq!(doc.complete_text(), "a\nB2\nc\nd\ne\nf\ng\nh\ni\n");
}

#[test]
fn the_files_written_keep_currents_line_endings() {
    let crlf = |t: &str| t.replace('\n', "\r\n");
    let mut doc = MergeDoc::new(&file(
        &crlf(BASE),
        &crlf("a\nB1\nc\nd\ne\nf\ng\nh\ni\n"),
        "a\nB2\nc\nd\ne\nf\ng\nh\ni\n",
    ));
    doc.accept(0, Side::Incoming);
    assert_eq!(doc.complete_text(), crlf("a\nB2\nc\nd\ne\nf\ng\nh\ni\n"));
}

#[test]
fn opening_gits_working_file_leaves_every_conflict_unhandled() {
    let mut f = file(
        BASE,
        "a\nB1\nc\nd\ne\nf\nG1\nh\ni\n",
        "a\nB2\nc\nd\ne\nf\nG2\nh\ni\n",
    );
    f.working = "a\n<<<<<<< HEAD\nB1\n=======\nB2\n>>>>>>> main\nc\nd\ne\nf\n<<<<<<< HEAD\nG1\n\
                 ||||||| base\ng\n=======\nG2\n>>>>>>> main\nh\ni\n"
        .into();
    let doc = MergeDoc::open(&f);
    assert_eq!(doc.result(), BASE);
    assert_eq!(doc.remaining(), 2);
}

#[test]
fn opening_a_saved_file_keeps_earlier_decisions_as_manually_edited() {
    let mut f = file(
        BASE,
        "a\nB1\nc\nd\ne\nf\nG1\nh\ni\n",
        "a\nB2\nc\nd\ne\nf\nG2\nh\ni\n",
    );
    let mut doc = MergeDoc::new(&f);
    doc.accept(0, Side::Incoming);
    f.working = doc.file_text().replace("d\n", "d (edited)\n");
    let reopened = MergeDoc::open(&f);
    assert_eq!(
        labels(&reopened),
        ["Manually Edited", "No Changes Accepted"]
    );
    assert_eq!(reopened.result(), "a\nB2\nc\nd (edited)\ne\nf\ng\nh\ni\n");
    assert_eq!(
        &reopened.result()[reopened.conflicts()[0].result.clone()],
        "B2\n"
    );
    assert_eq!(reopened.file_text(), f.working);
}

#[test]
fn operations_describe_themselves() {
    assert_eq!(
        MergeOperation::Merge.describe("agent/refund", "main"),
        "Merging main into agent/refund"
    );
    assert_eq!(
        MergeOperation::Rebase {
            onto: "main".into()
        }
        .describe("HEAD", "a1f3c9e"),
        "Rebasing a1f3c9e onto main"
    );
}

const SIDES: [Pane; 3] = [Pane::Incoming, Pane::Current, Pane::Result];

#[test]
fn every_pane_gives_a_conflict_the_same_rows() {
    // Incoming adds two lines where Current changes one.
    let doc = MergeDoc::new(&file("a\nb\nc\n", "a\nB1\nc\n", "a\nB2\nB3\nB4\nc\n"));
    let layout = doc.layout(&SIDES);
    let rows = layout.conflict_rows(0).unwrap();
    // One action row and the longest side.
    assert_eq!(rows, 1..5);
    for pane in SIDES {
        let first = layout.units[1].lines[pane as usize].start;
        assert_eq!(layout.row_of(pane, first), 2, "{pane:?}");
        assert_eq!(
            layout.row_of(pane, layout.units[2].lines[pane as usize].start),
            5
        );
    }
    // Current pads its one line with two rows; every pane has the action row.
    assert_eq!(
        layout.padding(Pane::Current),
        [
            Padding {
                line: 1,
                above: true,
                rows: 1
            },
            Padding {
                line: 2,
                above: true,
                rows: 2
            },
        ]
    );
    assert_eq!(
        layout.padding(Pane::Incoming),
        [Padding {
            line: 1,
            above: true,
            rows: 1
        }]
    );
}

#[test]
fn the_result_follows_its_decisions() {
    let mut doc = MergeDoc::new(&file("a\nb\nc\n", "a\nB1\nc\n", "a\nB2\nB3\nB4\nc\n"));
    doc.accept(0, Side::Incoming);
    let layout = doc.layout(&SIDES);
    assert_eq!(layout.units[1].lines[Pane::Result as usize], 1..4);
    assert_eq!(layout.row_of(Pane::Result, 4), 5);
    // An empty conflict in a pane stacks its rows above the next line.
    let doc = MergeDoc::new(&file("a\nz\n", "a\nc1\nz\n", "a\ni1\nz\n"));
    let layout = doc.layout(&SIDES);
    assert_eq!(
        layout.padding(Pane::Result),
        [Padding {
            line: 1,
            above: true,
            rows: 2
        }]
    );
    assert_eq!(layout.row_of(Pane::Result, 1), 3);
    assert_eq!(layout.total_rows(), 4);
}

fn numbered(n: usize, edit: impl Fn(usize) -> Option<&'static str>) -> String {
    (0..n)
        .map(|i| edit(i).map_or_else(|| format!("l{i}\n"), str::to_owned))
        .collect()
}

#[test]
fn collapsing_hides_runs_far_from_every_change_alike_in_each_pane() {
    let base = numbered(30, |_| None);
    // Incoming turns line 1 into two lines; both sides change line 15.
    let incoming = numbered(30, |i| match i {
        1 => Some("x\ny\n"),
        15 => Some("I\n"),
        _ => None,
    });
    let current = numbered(30, |i| (i == 15).then_some("C\n"));
    let mut doc = MergeDoc::new(&file(&base, &current, &incoming));
    assert_eq!(doc.conflicts().len(), 1);
    // Incoming has one line more before the conflict; the Result too, as
    // it takes incoming's clean change.
    assert_eq!(
        doc.hidden(),
        vec![
            [6..13, 5..12, 6..13, 5..12],
            [20..31, 19..30, 20..31, 19..30],
        ]
    );
    // Typing a line into the Result before the conflict leaves that stretch.
    doc.edit(0..0, "new\n", 0);
    assert_eq!(doc.hidden(), vec![[20..31, 19..30, 21..32, 19..30]]);
}

#[test]
fn clean_changes_show_in_their_side_and_the_result() {
    let base = numbered(30, |_| None);
    let incoming = numbered(30, |i| match i {
        1 => Some("x\ny\n"),
        15 => Some("I\n"),
        _ => None,
    });
    let current = numbered(30, |i| match i {
        15 => Some("C\n"),
        25 => Some("c\n"),
        _ => None,
    });
    let doc = MergeDoc::new(&file(&base, &current, &incoming));
    assert_eq!(
        doc.clean(),
        vec![[1..3, 1..1, 1..3, 1..1], [26..26, 25..26, 26..27, 25..25],]
    );
}

#[test]
fn the_agent_prompt_holds_each_unhandled_conflict_with_its_texts() {
    let mut doc = two();
    doc.accept(0, Side::Current);
    let prompt = doc.agent_prompt(Path::new("src/f.rs"));
    assert!(prompt.contains("`src/f.rs` (main into HEAD)"));
    // Only the second conflict is asked about, under its own number.
    assert!(!prompt.contains("## conflict 1"));
    assert!(prompt.contains(
        "## conflict 2\n\nBefore:\n```\nd\ne\nf\n```\n\nBase:\n```\ng\n```\n\n\
         Current (HEAD):\n```\nG1\n```\n\nIncoming (main):\n```\nG2\n```\n\n\
         After:\n```\nh\ni\n```\n"
    ));
}

#[test]
fn an_agent_reply_fills_what_it_answers_in_one_undo_step() {
    let mut doc = two();
    let left = doc
        .apply_agent_reply("Here you go.\n```conflict 1\nB1 and B2\n```\n```conflict 2\nG\n```\n");
    assert_eq!(left, 0);
    assert_eq!(labels(&doc), ["Manually Edited"; 2]);
    assert!(doc.result().contains("a\nB1 and B2\nc\n") && doc.result().contains("f\nG\nh\n"));
    doc.undo();
    assert_eq!(doc.result(), BASE);
}

#[test]
fn an_agent_reply_that_misses_conflicts_says_how_many() {
    let mut doc = two();
    assert_eq!(doc.apply_agent_reply("```conflict 2\nG\n```\n"), 1);
    assert_eq!(labels(&doc), ["No Changes Accepted", "Manually Edited"]);
    // An unreadable reply changes nothing.
    let mut doc = two();
    assert_eq!(doc.apply_agent_reply("I could not do it."), 2);
    assert_eq!(doc.result(), BASE);
    assert!(!doc.can_undo());
}

/// Compare's panes (`066` R6): after any change the unchanged lines are on
/// the same row in every version.
#[test]
fn a_comparison_keeps_unchanged_lines_level() {
    let base = "a\nb\nc\nd\n";
    for (current, incoming) in [
        // One side adds lines, the other changes a later one.
        ("a\nx\ny\nb\nc\nd\n", "a\nb\nC\nd\n"),
        // Both alike, then both differently.
        ("a\nB\nB\nc\nd\n", "a\nB\nB\nc\nd\n"),
        ("a\n1\n2\n3\nc\nd\n", "a\nc\nd\n"),
    ] {
        let chunks = chunks(base, current, incoming);
        let layout = Layout::of_chunks(&chunks);
        for chunk in chunks.iter().filter(|c| c.kind == ChunkKind::Same) {
            for i in 0..chunk.base.len() {
                let row = layout.row_of(Pane::Base, chunk.base.start + i);
                assert_eq!(row, layout.row_of(Pane::Current, chunk.current.start + i));
                assert_eq!(row, layout.row_of(Pane::Incoming, chunk.incoming.start + i));
            }
        }
        // The blank rows fill every pane to the same height.
        for (pane, text) in [
            (Pane::Base, base),
            (Pane::Current, current),
            (Pane::Incoming, incoming),
        ] {
            let blank: usize = layout.padding(pane).iter().map(|p| p.rows).sum();
            assert_eq!(
                text.lines().count() + blank,
                layout.total_rows(),
                "{pane:?}"
            );
        }
    }
}

#[test]
fn a_version_without_the_file_is_all_blank_rows() {
    let layout = Layout::of_chunks(&chunks("", "a\nb\n", ""));
    let blank = [Padding {
        line: 0,
        above: true,
        rows: 2,
    }];
    assert_eq!(layout.padding(Pane::Base), blank);
    assert_eq!(layout.padding(Pane::Incoming), blank);
    assert_eq!(layout.padding(Pane::Current), []);
}
