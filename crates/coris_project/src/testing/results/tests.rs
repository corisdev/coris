use std::time::Duration;

use super::super::tests::{folder, list, write};
use super::super::{Pick, commands, list_tests};
use super::*;
use std::sync::atomic::AtomicBool;

const LIB: &str =
    "mod a {\n#[test]\nfn one() {}\n#[test]\nfn two() {}\n}\n#[test]\n#[ignore]\nfn slow() {}\n";

struct Bench {
    _dir: tempfile::TempDir,
    folder: FolderTests,
    results: Results,
    run: TestRunId,
}

/// A folder of two packages; `picks` run from now on.
fn bench() -> Bench {
    let (dir, root) = folder(&[
        ("Cargo.toml", "[workspace]\nmembers = [\"api\", \"core\"]\n"),
        ("api/Cargo.toml", "[package]\nname = \"api\"\n"),
        ("api/src/lib.rs", LIB),
        ("api/tests/more.rs", "#[test]\nfn extra() {}\n"),
        ("core/Cargo.toml", "[package]\nname = \"core\"\n"),
        ("core/src/lib.rs", "#[test]\nfn lives() {}\n"),
    ]);
    Bench {
        _dir: dir,
        folder: list(&root),
        results: Results::default(),
        run: TestRunId(0),
    }
}

impl Bench {
    fn all(&self) -> Pick {
        Pick::Folder(self.folder.root.as_path().into())
    }

    fn id(&self, package: &str, target: TargetKind, name: &str) -> TestId {
        TestId {
            root: self.folder.root.as_path().into(),
            package: Path::new(package).into(),
            target,
            path: (name
                .split("::")
                .filter(|n| !n.is_empty())
                .map(str::to_owned))
            .collect(),
        }
    }

    fn lib(&self, name: &str) -> TestId {
        self.id("api", TargetKind::Lib, name)
    }

    fn told(&self, id: &TestId) -> Told {
        Told {
            target: id.with(Vec::new()),
            file: self.folder.root.join("api/src/lib.rs").into(),
            names: id.path.clone(),
        }
    }

    fn start(&mut self, picks: Vec<Pick>) {
        let (made, _) = commands(&self.folder, &picks, Path::new("/data"));
        let root = self.folder.root.clone();
        self.run = self.results.begin(&root, picks, made, SystemTime::now());
    }

    fn event(&mut self, kind: Kind) {
        self.results.apply(self.run, &mut self.folder, Event(kind));
    }

    fn ends(&mut self, id: &TestId, state: State) {
        let test = self.told(id);
        self.event(Kind::Ended {
            test,
            state,
            time: None,
            failure: None,
        });
    }

    fn over(&mut self, stopped: bool, ok: bool) -> Option<String> {
        let next = self.results.command_ended(self.run, stopped, ok);
        next.map(|c| c.shown.clone())
    }

    fn state(&self, id: &TestId) -> State {
        self.results.of(id).map_or(State::NotRun, |r| r.state)
    }

    fn end(&self) -> RunEnd {
        self.results.run(self.run).unwrap().end.clone().unwrap()
    }

    /// Runs one test to its end.
    fn once(&mut self, id: &TestId, state: State) {
        self.start(vec![Pick::Item(id.clone())]);
        self.ends(id, state);
        self.over(false, state == State::Passed);
    }

    fn rows(&self, filter: &Filter) -> Rows {
        rows(&self.folder, "repo", &self.results, &HashSet::new(), filter)
    }

    fn labels(&self, filter: &Filter) -> Vec<String> {
        let rows = self.rows(filter).rows;
        (rows.iter())
            .map(|r| format!("{}{}", "  ".repeat(r.depth), r.label))
            .collect()
    }
}

#[test]
fn a_run_goes_from_running_to_its_results() {
    let mut b = bench();
    let (one, two, slow) = (b.lib("a::one"), b.lib("a::two"), b.lib("slow"));
    let lives = b.id("core", TargetKind::Lib, "lives");
    b.start(vec![b.all()]);
    assert!(b.results.is_running(&b.folder.root));
    assert_eq!(b.state(&one), State::Running);
    assert_eq!(b.state(&lives), State::Running);
    b.event(Kind::Began(b.told(&b.lib(""))));
    b.ends(&one, State::Passed);
    b.ends(&two, State::Failed);
    b.ends(&slow, State::Skipped);
    let failure = Failure {
        message: "no".into(),
        ..Failure::default()
    };
    b.event(Kind::Reason(b.told(&two), failure.clone()));
    b.event(Kind::Finished(
        b.told(&b.lib("")),
        Duration::from_millis(200),
    ));
    assert_eq!(b.state(&one), State::Passed);
    assert_eq!(b.state(&slow), State::Skipped);
    assert_eq!(b.results.of(&two).unwrap().failure, Some(failure));
    assert_eq!(
        b.results.of(&b.lib("")).unwrap().time,
        Some(Duration::from_millis(200))
    );
    assert_eq!(b.over(false, false), None);
    // Asked for, but not built or left out by the tool.
    assert_eq!(b.state(&lives), State::NotRun);
    let run = b.results.run(b.run).unwrap();
    assert_eq!(
        run.counts,
        Counts {
            passed: 1,
            failed: 1,
            skipped: 1
        }
    );
    assert_eq!(run.end, Some(RunEnd::Done));
    assert!(run.took.is_some() && !b.results.is_running(&b.folder.root));
    assert_eq!(b.results.failed(&b.folder), std::slice::from_ref(&two));

    // A run of one leaves the others as they are.
    b.once(&two, State::Passed);
    assert_eq!(b.state(&one), State::Passed);
    assert_eq!(b.state(&two), State::Passed);
    assert_eq!(b.results.runs().len(), 1);
    assert!(b.results.failed(&b.folder).is_empty());
}

#[test]
fn stop_puts_back_what_has_no_result() {
    let mut b = bench();
    let (one, two) = (b.lib("a::one"), b.lib("a::two"));
    b.once(&two, State::Failed);
    b.start(vec![Pick::Item(b.lib("a"))]);
    b.ends(&one, State::Passed);
    assert_eq!(b.state(&two), State::Running);
    b.over(true, false);
    assert_eq!(b.end(), RunEnd::Stopped);
    assert_eq!(
        (b.state(&one), b.state(&two)),
        (State::Passed, State::Failed)
    );
}

#[test]
fn a_build_that_fails_leaves_the_results_there_were() {
    let mut b = bench();
    let one = b.lib("a::one");
    b.once(&one, State::Passed);
    b.start(vec![b.all()]);
    b.event(Kind::DidNotBuild);
    b.over(false, false);
    assert_eq!(b.end(), RunEnd::DidNotBuild);
    assert_eq!(b.state(&one), State::Passed);
    // A tool that ends without a word of a test did not get to them.
    b.start(vec![b.all()]);
    b.over(false, false);
    assert_eq!(b.end(), RunEnd::DidNotBuild);
}

#[test]
fn a_program_that_ends_marks_the_test_when_it_is_known() {
    let mut b = bench();
    let (one, two) = (b.lib("a::one"), b.lib("a::two"));
    let ended = |b: &Bench, test: Option<&TestId>, left| Kind::ProgramEnded {
        target: b.told(&b.lib("")),
        test: test.map(|t| t.path.clone()),
        left,
    };
    // Only one had no result.
    b.start(vec![Pick::Item(b.lib("a"))]);
    b.ends(&one, State::Passed);
    b.event(ended(&b, None, 1));
    assert_eq!(b.state(&two), State::Failed);
    assert_eq!(
        b.results
            .of(&two)
            .unwrap()
            .failure
            .as_ref()
            .unwrap()
            .message,
        ENDED
    );
    b.over(false, false);
    assert_eq!(b.end(), RunEnd::ProgramEnded);

    // Named by the tool.
    b.start(vec![Pick::Item(b.lib("a"))]);
    b.event(ended(&b, Some(&one), 2));
    assert_eq!(
        (b.state(&one), b.state(&two)),
        (State::Failed, State::Failed)
    );
    b.over(false, false);

    // Two were open: the target is marked, they are as before.
    let mut b = bench();
    b.start(vec![Pick::Item(b.lib("a"))]);
    b.event(ended(&b, None, 2));
    assert_eq!(
        (b.state(&one), b.state(&two)),
        (State::NotRun, State::NotRun)
    );
    let target = b.lib("");
    assert_eq!(b.state(&target), State::Failed);
    assert_eq!(b.results.failed(&b.folder), std::slice::from_ref(&target));
    b.over(false, false);
    // Its mark goes when tests of it run again.
    b.once(&b.lib("a::one"), State::Passed);
    assert_eq!(b.state(&target), State::NotRun);
}

#[test]
fn commands_follow_each_other_and_stop_ends_them_all() {
    let mut b = bench();
    let (one, lives) = (b.lib("a::one"), b.id("core", TargetKind::Lib, "lives"));
    let picks = vec![Pick::Item(one.clone()), Pick::Item(lives.clone())];
    b.start(picks.clone());
    assert_eq!(b.state(&lives), State::Running);
    b.ends(&one, State::Failed);
    let next = b.over(false, false).unwrap();
    assert!(next.contains("-p core"), "{next}");
    b.ends(&lives, State::Passed);
    assert_eq!(b.results.of(&lives).unwrap().run, (b.run, 1));
    assert_eq!(b.over(false, true), None);
    assert_eq!(b.end(), RunEnd::Done);

    b.start(picks);
    assert_eq!(b.over(true, false), None);
    assert_eq!(
        (b.state(&one), b.state(&lives)),
        (State::Failed, State::Passed)
    );
}

#[test]
fn sums_that_differ_are_told() {
    let mut b = bench();
    let sums = |passed| Sums {
        passed,
        failed: 1,
        skipped: 0,
    };
    b.start(vec![b.all()]);
    b.event(Kind::Sums {
        told: sums(3),
        read: sums(3),
    });
    b.event(Kind::Sums {
        told: sums(40),
        read: sums(39),
    });
    b.over(false, false);
    assert_eq!(
        b.end(),
        RunEnd::Incomplete {
            reported: 45,
            read: 44
        }
    );
    b.start(vec![b.all()]);
    b.event(Kind::Gap);
    b.over(false, true);
    assert!(matches!(b.end(), RunEnd::Incomplete { .. }));
}

#[test]
fn tests_that_nobody_found_join_their_package_and_stay() {
    let mut b = bench();
    let (made, new) = (
        b.lib("a::made::by_macro"),
        b.id("api", TargetKind::Test("own".into()), "x"),
    );
    let case = b.lib("a::one::case_1");
    b.start(vec![b.all()]);
    for id in [&made, &new, &case] {
        b.ends(id, State::Passed);
    }
    b.over(false, true);
    let item = b.folder.find(&made).unwrap();
    assert_eq!((item.line, item.kind), (0, ItemKind::Test));
    assert!(b.folder.target(&new).is_some());
    // The state of a test with cases is theirs.
    let one = b.lib("a::one");
    let look = b.results.look(&one, b.folder.find(&one).unwrap());
    assert_eq!(look.state, State::Passed);

    let root = b.folder.root.clone();
    write(
        &root,
        "api/src/lib.rs",
        "mod a {\n#[test]\nfn two() {}\n}\n",
    );
    let mut after = list_tests(&root, Some(&b.folder), &AtomicBool::new(false));
    after.keep_found(&b.folder);
    b.folder = after;
    b.results.listed(&b.folder);
    assert!(b.folder.find(&made).is_some() && b.folder.find(&new).is_some());
    assert_eq!(b.state(&made), State::Passed);
    // The test it was a case of is gone, and so is it.
    assert!(b.folder.find(&case).is_none() && b.folder.find(&one).is_none());
    assert_eq!(b.state(&case), State::NotRun);
}

#[test]
fn a_change_makes_the_results_of_its_package_out_of_date() {
    let mut b = bench();
    let (one, lives) = (b.lib("a::one"), b.id("core", TargetKind::Lib, "lives"));
    b.once(&one, State::Passed);
    b.once(&lives, State::Passed);
    let at = b.results.of(&one).unwrap().at;
    let file = b.folder.root.join("api/src/other.txt");
    let old = |b: &Bench, id: &TestId| b.results.of(id).unwrap().out_of_date;
    let before = Some(at - Duration::from_secs(5));
    b.results
        .files_changed(&b.folder, &[(file.clone(), before)]);
    assert!(!old(&b, &one));
    let after = Some(at + Duration::from_secs(5));
    b.results
        .files_changed(&b.folder, &[(file.clone(), after), (file.clone(), before)]);
    assert!(old(&b, &one) && !old(&b, &lives));
    b.once(&one, State::Passed);
    assert!(!old(&b, &one));
    // A file that is gone says no time.
    b.results.files_changed(&b.folder, &[(file, None)]);
    assert!(old(&b, &one) && !old(&b, &lives));
}

#[test]
fn a_group_shows_the_first_state_that_counts() {
    use State::*;
    let look = |state| Look {
        state,
        out_of_date: false,
    };
    let of = |states: &[State]| {
        states
            .iter()
            .copied()
            .map(look)
            .reduce(Look::and)
            .unwrap()
            .state
    };
    assert_eq!(of(&[Passed, Skipped]), Passed);
    assert_eq!(of(&[Skipped, Skipped]), Skipped);
    assert_eq!(of(&[Passed, NotRun]), NotRun);
    assert_eq!(of(&[NotRun, Failed, Passed]), Failed);
    assert_eq!(of(&[Failed, Running]), Running);
    // Out of date only by a result that is behind the state.
    let old = |state| Look {
        state,
        out_of_date: true,
    };
    assert!(!look(Failed).and(old(Passed)).out_of_date);
    assert!(look(Passed).and(old(Passed)).out_of_date);
}

#[test]
fn rows_are_folder_package_file_module_and_test() {
    let mut b = bench();
    let everything = Filter::default();
    assert_eq!(
        b.labels(&everything),
        [
            "repo",
            "  api",
            "    src/lib.rs",
            "      a",
            "        one",
            "        two",
            "      slow",
            "    tests/more.rs",
            "      extra",
            "  core",
            "    src/lib.rs",
            "      lives",
        ]
    );
    let two = b.lib("a::two");
    b.start(vec![Pick::Item(b.lib("a"))]);
    b.ends(&b.lib("a::one"), State::Passed);
    b.ends(&two, State::Failed);
    b.event(Kind::Finished(b.told(&two), Duration::from_secs(1)));
    b.over(false, false);
    let shown = b.rows(&everything);
    assert_eq!((shown.tests, shown.failed), (5, 1));
    let states: Vec<_> = shown.rows.iter().map(|r| r.look.state).collect();
    use State::*;
    assert_eq!(
        states,
        [
            Failed, Failed, Failed, Failed, Passed, Failed, Skipped, NotRun, NotRun, NotRun,
            NotRun, NotRun
        ]
    );
    assert_eq!(shown.rows[0].detail, "Rust");
    assert_eq!(shown.rows[1].detail, "cargo test");
    assert_eq!(shown.rows[2].time, Some(Duration::from_secs(1)));
    assert_eq!(shown.rows[5].place.as_ref().unwrap().1, 5);

    let failed = Filter {
        failed: true,
        ..Filter::default()
    };
    let path = ["repo", "  api", "    src/lib.rs", "      a", "        two"];
    assert_eq!(b.labels(&failed), path);
    // Counts and states do not depend on the filter.
    assert_eq!(b.rows(&failed).tests, 5);
    let text = |text: &str| Filter {
        text: text.into(),
        failed: false,
    };
    assert_eq!(b.labels(&text("TWO")), path);
    // A group that matches keeps all that is in it.
    assert_eq!(b.labels(&text("more.rs")).len(), 4);
    assert!(b.labels(&text("nothing")).is_empty());

    let collapsed = HashSet::from([Pick::Item(b.lib("")), Pick::Item(b.lib("a"))]);
    let rows = rows(&b.folder, "repo", &b.results, &collapsed, &everything);
    assert_eq!(rows.rows.len(), 8);
    assert!(rows.rows[2].collapsed && rows.rows[2].look.state == Failed);
    assert_eq!(rows.tests, 5);
}

#[test]
fn modules_with_only_a_module_are_one_row() {
    let (_dir, root) = folder(&[
        ("Cargo.toml", "[package]\nname = \"api\"\n"),
        (
            "src/lib.rs",
            "mod routes;\nmod tests {\n#[test]\nfn x() {}\n}\n",
        ),
        (
            "src/routes.rs",
            "mod orders {\nmod tests {\n#[test]\nfn pays() {}\n}\n}\n",
        ),
    ]);
    let found = list(&root);
    let rows = rows(
        &found,
        "api",
        &Results::default(),
        &HashSet::new(),
        &Filter::default(),
    );
    let labels: Vec<_> = rows.rows.iter().map(|r| r.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "api",
            "api",
            "src/lib.rs",
            "routes::orders",
            "pays",
            "tests",
            "x"
        ]
    );
    let Pick::Item(id) = &rows.rows[3].pick else {
        panic!()
    };
    assert_eq!(id.name(), "routes::orders::tests");
}

#[test]
fn real_names_of_a_script_test_go_under_its_row() {
    let text = "describe.each([1])('of %s', () => { it('is known', () => {}) })\nit.each([1])('sums %i', () => {})\nit('sums 5', () => {})\nit.skip('waits', () => {})\nit('other', () => {})\n";
    let (dir, root) = folder(&[
        (
            "package.json",
            r#"{ "name": "web", "devDependencies": { "vitest": "3" } }"#,
        ),
        ("a.test.ts", text),
        ("node_modules/.bin/vitest", ""),
    ]);
    let mut b = Bench {
        _dir: dir,
        folder: list(&root),
        results: Results::default(),
        run: TestRunId(0),
    };
    let file = TargetKind::File("a.test.ts".into());
    let id = |b: &Bench, names: &[&str]| TestId {
        path: names.iter().map(|n| (*n).to_owned()).collect(),
        ..b.id("", file.clone(), "")
    };
    let sums = id(&b, &["sums %i"]);
    b.start(vec![
        Pick::Item(sums.clone()),
        Pick::Item(id(&b, &["of %s"])),
    ]);
    for names in [
        ["sums 1"].as_slice(),
        &["sums 5"],
        &["of a", "is known"],
        &["of b", "is known"],
    ] {
        b.ends(&id(&b, names), State::Passed);
    }
    // Left out by name: the tool calls that skipped.
    b.ends(&id(&b, &["other"]), State::Skipped);
    b.over(false, true);
    assert_eq!(b.end(), RunEnd::Done);
    assert_eq!(b.state(&id(&b, &["other"])), State::NotRun);
    assert_eq!(b.results.run(b.run).unwrap().counts.skipped, 0);
    assert_eq!(
        b.labels(&Filter::default()),
        [
            "repo",
            "  a.test.ts",
            "    of %s",
            "      is known",
            "        of a \u{203a} is known",
            "        of b \u{203a} is known",
            "    sums %i",
            "      sums 1",
            "    sums 5",
            "    waits",
            "    other",
        ]
    );
    let rows = b.rows(&Filter::default()).rows;
    assert_eq!(rows[1].detail, "Vitest");
    assert_eq!(rows[6].look.state, State::Passed);
    assert!(rows[9].skipped_in_code && rows[9].look.state == State::Skipped);

    // A file that does not load is marked, and its tests are as before.
    b.start(vec![Pick::Item(sums)]);
    let failure = Failure {
        message: "no".into(),
        ..Failure::default()
    };
    b.event(Kind::FileFailed(b.told(&id(&b, &[])), failure));
    b.over(false, false);
    assert_eq!(b.state(&id(&b, &["sums %i", "sums 1"])), State::Passed);
    assert_eq!(b.rows(&Filter::default()).rows[1].look.state, State::Failed);
    let failed = Filter {
        failed: true,
        ..Filter::default()
    };
    assert_eq!(b.labels(&failed), ["repo", "  a.test.ts"]);
}

#[test]
fn a_result_keeps_the_line_its_test_had() {
    let mut b = bench();
    let one = b.lib("a::one");
    b.once(&one, State::Failed);
    assert_eq!(b.results.of(&one).unwrap().line, 3);
    // A case nobody read stands where its test does.
    let case = b.lib("a::one::case_1");
    b.once(&case, State::Failed);
    assert_eq!(b.results.of(&case).unwrap().line, 3);
}

#[test]
fn what_a_run_told_of_goes_with_its_file() {
    let mut b = bench();
    let root = b.folder.root.clone();
    write(&root, "api/src/lib.rs", "mod a;\n");
    write(&root, "api/src/a.rs", "#[test]\nfn one() {}\n");
    b.folder = list(&root);
    let (module, target) = (
        b.lib("a::made"),
        b.id("api", TargetKind::Test("more".into()), "made"),
    );
    b.start(vec![b.all()]);
    b.ends(&module, State::Passed);
    let mut test = b.told(&target);
    test.file = root.join("api/tests/more.rs").into();
    b.event(Kind::Ended {
        test,
        state: State::Passed,
        time: None,
        failure: None,
    });
    b.over(false, true);
    let again = |b: &Bench| {
        let mut after = list(&root);
        after.keep_found(&b.folder);
        [&module, &target].map(|id| after.find(id).is_some())
    };
    assert_eq!(again(&b), [true, true]);
    std::fs::remove_file(root.join("api/src/a.rs")).unwrap();
    std::fs::remove_file(root.join("api/tests/more.rs")).unwrap();
    assert_eq!(again(&b), [false, false]);
}
