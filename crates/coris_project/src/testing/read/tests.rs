use std::collections::HashMap;

use super::super::tests::{folder, list};
use super::super::{Pick, commands};
use super::*;

/// Recorded from real tools, in a terminal; see the files' first lines for
/// the projects they are of.
const ALL: &[u8] = include_bytes!("../../../tests/output/libtest-all.txt");
const ONE: &[u8] = include_bytes!("../../../tests/output/libtest-one.txt");
const EXIT: &[u8] = include_bytes!("../../../tests/output/libtest-exit.txt");
const DEEP: &[u8] = include_bytes!("../../../tests/output/libtest-deep.txt");
const NO_BUILD: &[u8] = include_bytes!("../../../tests/output/libtest-nobuild.txt");
const VITEST3: &[u8] = include_bytes!("../../../tests/output/reporter-vitest3.txt");
const VITEST5: &[u8] = include_bytes!("../../../tests/output/reporter-vitest5.txt");
const JEST30: &[u8] = include_bytes!("../../../tests/output/reporter-jest30.txt");

/// The folder that the Cargo output is of, as far as names matter.
fn cargo_folder() -> (tempfile::TempDir, FolderTests) {
    let test = "#[test]\nfn x() {}\n";
    let (dir, root) = folder(&[
        ("Cargo.toml", "[workspace]\nmembers = [\"api\", \"core\"]\n"),
        ("api/Cargo.toml", "[package]\nname = \"api\"\n"),
        ("api/src/lib.rs", test),
        ("api/tests/ends.rs", test),
        ("api/tests/refunds.rs", test),
        ("core/Cargo.toml", "[package]\nname = \"core-parts\"\n"),
        ("core/src/lib.rs", test),
    ]);
    let mut found = list(&root);
    // One that only the run tells of.
    super::super::tests::write(&root, "api/tests/gated.rs", test);
    found.packages[0]
        .targets
        .retain(|t| t.kind != TargetKind::Test("gated".into()));
    (dir, found)
}

fn read(found: &FolderTests, chunks: &[&[u8]]) -> Vec<Kind> {
    let all = [Pick::Folder(found.root.as_path().into())];
    let (mut made, cannot) = commands(found, &all, Path::new("/data"));
    assert_eq!(cannot, None);
    made[0].token = "run1".into();
    let mut reader = Reader::new(found, &made[0]);
    let mut out = Vec::new();
    for chunk in chunks {
        out.extend(reader.feed(chunk));
    }
    out.extend(reader.finish());
    out.into_iter().map(|e| e.0).collect()
}

fn name(told: &Told) -> String {
    let target = match &told.target.target {
        TargetKind::Lib => "lib".to_owned(),
        TargetKind::Bin(name) | TargetKind::Test(name) => name.clone(),
        TargetKind::File(file) => file.display().to_string(),
    };
    let names = told.names.join("::");
    format!("{} {target} {names}", told.target.package.display())
}

fn ends(events: &[Kind]) -> Vec<(String, State)> {
    (events.iter())
        .filter_map(|e| match e {
            Kind::Ended { test, state, .. } => Some((name(test), *state)),
            _ => None,
        })
        .collect()
}

fn reasons(events: &[Kind]) -> HashMap<String, Failure> {
    (events.iter())
        .filter_map(|e| match e {
            Kind::Reason(test, failure) => Some((name(test), failure.clone())),
            Kind::Ended {
                test,
                failure: Some(failure),
                ..
            } => Some((name(test), failure.clone())),
            _ => None,
        })
        .collect()
}

fn sums(events: &[Kind]) -> Vec<(Sums, Sums)> {
    (events.iter())
        .filter_map(|e| match e {
            Kind::Sums { told, read } => Some((*told, *read)),
            _ => None,
        })
        .collect()
}

#[test]
fn cargos_results_are_read_with_their_targets() {
    let (_dir, found) = cargo_folder();
    let events = read(&found, &[ALL]);
    let ends: HashMap<_, _> = ends(&events).into_iter().collect();
    assert_eq!(ends.len(), 18);
    for (name, state) in [
        ("api lib tests::passes", State::Passed),
        ("api lib tests::compares", State::Failed),
        ("api lib tests::ignored", State::Skipped),
        ("api lib tests::ignored_why", State::Skipped),
        ("api lib tests::should_panic", State::Passed),
        ("api lib tests::should_but_does_not", State::Failed),
        ("api lib routes::tests::finds", State::Passed),
        ("api ends leaves", State::Passed),
        ("api gated gated", State::Passed),
        ("api refunds refunds", State::Passed),
        // Told from the library of the other package.
        ("core lib lives", State::Passed),
    ] {
        assert_eq!(ends.get(name), Some(&state), "{name}");
    }
    let sums = sums(&events);
    assert_eq!(sums.len(), 5);
    assert!(sums.iter().all(|(told, read)| told == read));
    assert_eq!(
        sums[0].0,
        Sums {
            passed: 3,
            failed: 7,
            skipped: 2
        }
    );
    let over = events
        .iter()
        .filter(|e| matches!(e, Kind::Finished(..)))
        .count();
    assert_eq!(over, 5);
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Kind::ProgramEnded { .. }))
    );
}

#[test]
fn the_reason_of_each_failure_is_read() {
    let (_dir, found) = cargo_folder();
    // One test at a time looks a little different.
    for output in [ALL, ONE] {
        let reasons = reasons(&read(&found, &[output]));
        let of = |name: &str| reasons[&format!("api lib tests::{name}")].clone();
        assert_eq!(reasons.len(), 7);
        let compares = of("compares");
        assert_eq!(
            compares.message,
            "assertion `left == right` failed: status of x"
        );
        assert_eq!(compares.expected.as_deref(), Some("422"));
        assert_eq!(compares.actual.as_deref(), Some("400"));
        assert_eq!(compares.line(), "expected 422, got 400");
        let long = of("compares_long");
        assert_eq!(long.expected.as_deref(), Some("one\nthree"));
        assert_eq!(long.actual.as_deref(), Some("one\ntwo"));
        assert_eq!(long.line(), "assertion `left == right` failed");
        let differs = of("differs");
        assert_eq!(
            differs.message,
            "assertion `left != right` failed\n  left: 1\n right: 1"
        );
        assert_eq!(differs.expected, None);
        assert_eq!(of("returns").message, "Error: \"no such order\"");
        assert_eq!(
            of("should_but_does_not").message,
            "test did not panic as expected"
        );
        assert_eq!(
            of("panics_with_another").message,
            "panic did not contain expected string\n      panic message: \"early\"\n expected substring: \"late\""
        );
        // Its own panic, not that of the thread it started.
        assert!(
            of("in_a_thread")
                .message
                .starts_with("called `Result::unwrap()`")
        );
        // The place is only given for a line of the folder.
        assert_eq!(compares.place.unwrap().line, 10);
        assert_eq!(of("should_but_does_not").place.unwrap().line, 43);
    }
}

#[test]
fn output_may_be_cut_anywhere() {
    let (_dir, found) = cargo_folder();
    let whole = read(&found, &[ALL]);
    for at in (0..ALL.len()).step_by(7) {
        assert_eq!(read(&found, &[&ALL[..at], &ALL[at..]]), whole, "{at}");
    }
    let bytes: Vec<&[u8]> = ALL.chunks(1).collect();
    assert_eq!(read(&found, &bytes), whole);
}

#[test]
fn a_program_that_ends_early_is_told_with_what_is_known() {
    let (_dir, found) = cargo_folder();
    let ended = |output: &[u8]| {
        let events = read(&found, &[output]);
        let ended = events.iter().find_map(|e| match e {
            Kind::ProgramEnded { target, test, left } => Some((name(target), test.clone(), *left)),
            _ => None,
        });
        (ended.unwrap(), ends(&events))
    };
    let ((target, test, left), ends) = ended(EXIT);
    assert_eq!((target.as_str(), test, left), ("api ends ", None, 3));
    // The next target is read all the same.
    assert_eq!(ends, [("api refunds refunds".to_owned(), State::Passed)]);
    let ((_, test, left), ends) = ended(DEEP);
    assert_eq!((test, left), (Some(vec!["deep".to_owned()]), 1));
    assert_eq!(ends.len(), 1);
}

#[test]
fn a_build_that_fails_has_no_results() {
    let (_dir, found) = cargo_folder();
    assert_eq!(read(&found, &[NO_BUILD]), [Kind::DidNotBuild]);
}

const HEAD: &str = "     Running unittests src/lib.rs (target/debug/deps/api-0123456789abcdef)\n\n";

#[test]
fn a_test_that_starts_another_test_program_is_told_from_it() {
    let (_dir, found) = cargo_folder();
    let inner = "running 1 test\ntest inner ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n\n";
    // Several at a time, and one: then its line is broken in two.
    let end = "\ntest result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.10s\n";
    for text in [
        format!("{HEAD}running 2 tests\n\n{inner}test outer ... ok\ntest b ... ok\n{end}"),
        format!("{HEAD}running 2 tests\ntest outer ... \n{inner}ok\ntest b ... ok\n{end}"),
    ] {
        let events = read(&found, &[text.as_bytes()]);
        let names: Vec<_> = ends(&events).into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["api lib outer", "api lib b"]);
        assert!(sums(&events).iter().all(|(told, read)| told == read));
    }
}

#[test]
fn a_line_that_only_looks_like_a_result_shows_as_a_difference() {
    let (_dir, found) = cargo_folder();
    let text = format!(
        "test early ... ok\n{HEAD}running 1 test\ntest printed ... ok\ntest a ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.10s\n"
    );
    let sums = sums(&read(&found, &[text.as_bytes()]));
    assert_eq!((sums[0].0.passed, sums[0].1.passed), (1, 2));
}

#[test]
fn a_long_message_is_cut() {
    let (_dir, found) = cargo_folder();
    let long = "ệ".repeat(1000);
    let lines: String = (0..100).map(|_| format!("{long}\n")).collect();
    let text = format!(
        "{HEAD}running 1 test\ntest a ... FAILED\n\nfailures:\n\n---- a stdout ----\nthread 'a' panicked at src/x.rs:1:1:\n{lines}\n\nfailures:\n    a\n"
    );
    let reasons = reasons(&read(&found, &[text.as_bytes()]));
    let failure = &reasons["api lib a"];
    assert!(failure.message.len() <= MAX_MESSAGE + 3);
    assert!(failure.message.ends_with('\u{2026}'));
    // Not a file of the folder.
    assert_eq!(failure.place, None);
}

/// The folder that the reporters' output is of, moved to `/work/js`.
fn script_folder(tool: &str, version: &str) -> (tempfile::TempDir, FolderTests) {
    let package = format!("{{ \"name\": \"web\", \"devDependencies\": {{ \"{tool}\": \"1\" }} }}");
    let total = "\n\n\n\n\n\n\n\n\n\n\n\n";
    let (dir, root) = folder(&[
        ("package.json", &package),
        ("src/total.test.js", total),
        ("src/broken.test.js", ""),
        ("src/nested/total.test.js", ""),
        (&format!("node_modules/.bin/{tool}"), ""),
        (
            &format!("node_modules/{tool}/package.json"),
            &format!("{{ \"version\": \"{version}\" }}"),
        ),
    ]);
    (dir, list(&root))
}

/// The output as if it had been made in `root`.
fn moved(output: &[u8], root: &Path) -> Vec<u8> {
    let text = String::from_utf8_lossy(output);
    text.replace("/work/js", &root.to_string_lossy())
        .into_bytes()
}

#[test]
fn what_the_reporters_write_is_read() {
    for (tool, version, output, line) in [
        ("vitest", "3.2.7", VITEST3, 5),
        ("vitest", "5.1.2", VITEST5, 5),
        ("jest", "30.5.2", JEST30, 4),
    ] {
        let (_dir, found) = script_folder(tool, version);
        let events = read(&found, &[&moved(output, &found.root)]);
        let mut ends = ends(&events);
        ends.sort();
        let total = |name: &str| format!(" src/total.test.js {name}");
        let mut expected = vec![
            (" src/nested/total.test.js adds".to_owned(), State::Passed),
            (total("throws"), State::Failed),
            (total("total::later"), State::Skipped),
            (total("total::of a::is known"), State::Passed),
            (total("total::of b::is known"), State::Failed),
            (total("total::sums 1 and 2"), State::Passed),
            (total("total::sums 3 and 4"), State::Passed),
            (total("total::waits"), State::Skipped),
            (total("total::with tax::adds"), State::Passed),
            (total("total::with tax::rounds \u{2192} up"), State::Failed),
        ];
        expected.sort();
        assert_eq!(ends, expected, "{tool} {version}");
        let sums = sums(&events);
        assert_eq!(
            sums[0].0,
            Sums {
                passed: 5,
                failed: 3,
                skipped: 2
            }
        );
        assert_eq!(sums[0].1, sums[0].0);

        let reasons = reasons(&events);
        let rounds = &reasons[&total("total::with tax::rounds \u{2192} up")];
        assert!(rounds.expected.as_ref().unwrap().contains("422"));
        assert!(rounds.actual.as_ref().unwrap().contains("400"));
        let place = rounds.place.as_ref().unwrap();
        assert_eq!(place.line, line);
        assert_eq!(&*place.file, found.root.join("src/total.test.js"));
        assert_eq!(reasons[&total("throws")].message, "no such order");
        let file = events.iter().find_map(|e| match e {
            Kind::FileFailed(told, failure) => Some((name(told), failure.message.clone())),
            _ => None,
        });
        let (file, message) = file.unwrap();
        assert_eq!(file, " src/broken.test.js ");
        assert!(message.contains("cannot load"));
        assert!(events.iter().any(|e| matches!(e, Kind::Started(_))));
    }
}

#[test]
fn events_of_another_run_and_broken_ones_are_ignored() {
    let (_dir, found) = script_folder("vitest", "3.0.0");
    let file = found.root.join("src/total.test.js").display().to_string();
    let end = |token: &str, file: &str| {
        format!(
            "\x1b]7077;{token};{{\"event\":\"end\",\"file\":\"{file}\",\"names\":[\"a\"],\"state\":\"passed\"}}\x07"
        )
    };
    let text = [
        end("other", &file),
        end("run1", "/etc/passwd"),
        "\x1b]7077;run1;{\"event\x07\x1b]7077;run1\x07\x1b]7077;run1;[]\x07".to_owned(),
        end("run1", &file),
    ]
    .concat();
    assert_eq!(read(&found, &[text.as_bytes()]).len(), 1);
}

#[test]
fn a_reason_for_the_agent_holds_the_values_once() {
    let failure = |message: &str, values: Option<(&str, &str)>| Failure {
        message: message.into(),
        expected: values.map(|v| v.0.into()),
        actual: values.map(|v| v.1.into()),
        place: None,
    };
    let values = Some(("422", "400"));
    for (message, values, reason) in [
        (
            "assertion `left == right` failed",
            values,
            "expected 422, got 400",
        ),
        ("", values, "expected 422, got 400"),
        (
            "expected 400 to be 422 // Object.is equality",
            values,
            "expected 422, got 400",
        ),
        (
            "assertion `left == right` failed: status",
            values,
            "assertion `left == right` failed: status \u{b7} expected 422, got 400",
        ),
        ("one\ntwo", values, "one\ntwo\nexpected 422, got 400"),
        (
            "differ",
            Some(("a\nb", "a")),
            "differ\nexpected: a\nb\nactual: a",
        ),
        ("panicked\n  here", None, "panicked\n  here"),
    ] {
        assert_eq!(failure(message, values).reason(), reason);
    }
}
