use super::super::tests::{folder, list, write};
use super::*;

const TESTS: &str = "#[test]\nfn one() {}\n#[test]\nfn two() {}\n";

/// The ids of tests and groups by "target name", as `lib a::one`.
fn pick(found: &FolderTests, package: &str, target: TargetKind, name: &str) -> Pick {
    let separator = match target {
        TargetKind::File(_) => " > ",
        _ => "::",
    };
    let path = (name.split(separator).filter(|n| !n.is_empty()))
        .map(str::to_owned)
        .collect();
    let id = TestId {
        root: found.root.as_path().into(),
        package: Path::new(package).into(),
        target,
        path,
    };
    assert!(id.path.is_empty() || found.find(&id).is_some(), "{name}");
    Pick::Item(id)
}

fn all(found: &FolderTests) -> Pick {
    Pick::Folder(found.root.as_path().into())
}

fn shown(found: &FolderTests, picks: &[Pick]) -> Vec<String> {
    let (made, cannot) = commands(found, picks, Path::new("/data"));
    assert_eq!(cannot, None);
    // Shell text of the folder is never in the script itself.
    for command in &made {
        assert!(!command.script.contains("touch"), "{}", command.script);
    }
    made.into_iter().map(|c| c.shown).collect()
}

fn rust(files: &[(&str, &str)]) -> (tempfile::TempDir, FolderTests) {
    let (dir, root) = folder(files);
    (dir, list(&root))
}

#[test]
fn each_choice_has_its_cargo_command() {
    let (_dir, found) = rust(&[
        ("Cargo.toml", "[workspace]\nmembers = [\"api\", \"core\"]\n"),
        ("api/Cargo.toml", "[package]\nname = \"api\"\n"),
        (
            "api/src/lib.rs",
            "mod a;\nmod b {\n    #[test]\n    fn b_one() {}\n}\n",
        ),
        ("api/src/a.rs", TESTS),
        (
            "api/tests/refunds.rs",
            "#[test]\nfn refunds() {}\n#[test]\nfn twice() {}\n",
        ),
        ("core/Cargo.toml", "[package]\nname = \"core\"\n"),
        ("core/src/lib.rs", TESTS),
    ]);
    let lib = |name| pick(&found, "api", TargetKind::Lib, name);
    let test = |name| pick(&found, "api", TargetKind::Test("refunds".into()), name);
    let one = |pick: Pick| shown(&found, &[pick]);
    assert_eq!(
        one(all(&found)),
        ["cargo test --workspace --tests --no-fail-fast"]
    );
    let package = Pick::Package(
        found.root.as_path().into(),
        Path::new("api").into(),
        Tool::Cargo,
    );
    assert_eq!(one(package), ["cargo test -p api --tests --no-fail-fast"]);
    assert_eq!(
        one(test("")),
        ["cargo test -p api --test refunds --no-fail-fast"]
    );
    assert_eq!(
        one(lib("a::one")),
        ["cargo test -p api --lib --no-fail-fast -- --exact a::one"]
    );
    assert_eq!(
        one(lib("a")),
        ["cargo test -p api --lib --no-fail-fast -- a::"]
    );
    // Failed tests of two targets and two packages.
    assert_eq!(
        shown(
            &found,
            &[
                lib("a::one"),
                lib("b::b_one"),
                test("refunds"),
                pick(&found, "core", TargetKind::Lib, "two"),
            ]
        ),
        [
            "cargo test -p api --lib --test refunds --no-fail-fast -- --exact a::one b::b_one refunds",
            "cargo test -p core --lib --no-fail-fast -- --exact two",
        ]
    );
    let (made, _) = commands(&found, &[all(&found)], Path::new("/data"));
    assert_eq!(made[0].tests.len(), 7);
    assert_eq!(made[0].dir, found.root);
    assert_eq!(made[0].targets.len(), 3);
}

#[test]
fn a_name_that_another_target_has_too_gets_its_own_command() {
    let (_dir, found) = rust(&[
        ("Cargo.toml", "[package]\nname = \"api\"\n"),
        ("src/lib.rs", TESTS),
        ("src/main.rs", TESTS),
    ]);
    let lib = pick(&found, "", TargetKind::Lib, "one");
    let bin = |name| pick(&found, "", TargetKind::Bin("api".into()), name);
    assert_eq!(
        shown(&found, &[lib.clone(), bin("two")]),
        [
            "cargo test -p api --lib --no-fail-fast -- --exact one",
            "cargo test -p api --bin api --no-fail-fast -- --exact two",
        ]
    );
    // Chosen in both, once is enough.
    let (made, _) = commands(&found, &[lib, bin("one")], Path::new("/data"));
    assert_eq!(made.len(), 1);
    assert_eq!(
        made[0].shown,
        "cargo test -p api --lib --bin api --no-fail-fast -- --exact one"
    );
    assert_eq!(made[0].tests.len(), 2);
}

#[test]
fn a_module_whose_path_is_in_another_name_is_run_by_names() {
    let (_dir, found) = rust(&[
        ("Cargo.toml", "[package]\nname = \"api\"\n"),
        (
            "src/lib.rs",
            "mod a {\n#[test]\nfn one() {}\n#[test]\nfn two() {}\n}\nmod data {\nmod a {\n#[test]\nfn x() {}\n}\n}\n",
        ),
    ]);
    // "a::" is in "data::a::x".
    assert_eq!(
        shown(&found, &[pick(&found, "", TargetKind::Lib, "a")]),
        ["cargo test -p api --lib --no-fail-fast -- --exact a::one a::two"]
    );
    assert_eq!(
        shown(&found, &[pick(&found, "", TargetKind::Lib, "data")]),
        ["cargo test -p api --lib --no-fail-fast -- data::"]
    );
}

#[test]
fn an_ignored_test_runs_only_when_chosen_alone() {
    let (_dir, found) = rust(&[
        ("Cargo.toml", "[package]\nname = \"api\"\n"),
        (
            "src/lib.rs",
            "mod a {\n#[test]\n#[ignore]\nfn slow() {}\n#[test]\nfn two() {}\n}\n",
        ),
    ]);
    let slow = pick(&found, "", TargetKind::Lib, "a::slow");
    assert_eq!(
        shown(&found, std::slice::from_ref(&slow)),
        ["cargo test -p api --lib --no-fail-fast -- --include-ignored --exact a::slow"]
    );
    let two = pick(&found, "", TargetKind::Lib, "a::two");
    assert_eq!(
        shown(&found, &[slow, two]),
        ["cargo test -p api --lib --no-fail-fast -- --exact a::slow a::two"]
    );
    assert_eq!(
        shown(&found, &[pick(&found, "", TargetKind::Lib, "a")]),
        ["cargo test -p api --lib --no-fail-fast -- a::"]
    );
}

#[test]
fn the_cases_of_a_test_run_by_its_name() {
    let (_dir, mut found) = rust(&[
        ("Cargo.toml", "[package]\nname = \"api\"\n"),
        ("src/lib.rs", "#[rstest]\n#[case(1)]\nfn sums() {}\n"),
    ]);
    let sums = pick(&found, "", TargetKind::Lib, "sums");
    assert_eq!(
        shown(&found, std::slice::from_ref(&sums)),
        ["cargo test -p api --lib --no-fail-fast -- sums::"]
    );
    let Pick::Item(id) = &sums else { panic!() };
    let case = id.with(vec!["sums".into(), "case_1".into()]);
    found.add(super::super::Added {
        id: case,
        file: found.root.join("src/lib.rs").into(),
        case: true,
    });
    assert_eq!(
        shown(&found, &[sums]),
        ["cargo test -p api --lib --no-fail-fast -- --exact sums::case_1"]
    );
}

#[test]
fn features_that_a_target_needs_are_named() {
    let gated = "[[test]]\nname = \"gated\"\nrequired-features = [\"fake\", \"x/y\"]\n";
    let (_dir, found) = rust(&[
        ("Cargo.toml", "[workspace]\nmembers = [\"api\", \"core\"]\n"),
        (
            "api/Cargo.toml",
            &format!("[package]\nname = \"api\"\n{gated}"),
        ),
        ("api/src/lib.rs", TESTS),
        ("api/tests/gated.rs", "#[test]\nfn gated() {}\n"),
        ("core/Cargo.toml", "[package]\nname = \"core\"\n"),
        ("core/src/lib.rs", TESTS),
    ]);
    assert_eq!(
        shown(&found, &[all(&found)]),
        [
            "cargo test --workspace --tests --features 'api/fake,x/y' --no-fail-fast"
                .replace('\'', "")
        ]
    );
    let target = pick(&found, "api", TargetKind::Test("gated".into()), "");
    assert_eq!(
        shown(&found, &[target]),
        ["cargo test -p api --test gated --features fake,x/y --no-fail-fast"]
    );
    let lib = pick(&found, "api", TargetKind::Lib, "one");
    assert_eq!(
        shown(&found, &[lib]),
        ["cargo test -p api --lib --no-fail-fast -- --exact one"]
    );
}

#[test]
fn two_workspaces_get_a_command_each_and_one_above_runs_no_more_than_the_folder() {
    let (_dir, found) = rust(&[
        ("a/Cargo.toml", "[package]\nname = \"a\"\n[workspace]\n"),
        ("a/src/lib.rs", TESTS),
        ("b/Cargo.toml", "[package]\nname = \"b\"\n[workspace]\n"),
        ("b/src/lib.rs", TESTS),
    ]);
    let (made, _) = commands(&found, &[all(&found)], Path::new("/data"));
    let made: Vec<_> = made
        .iter()
        .map(|c| (c.shown.as_str(), c.dir.clone()))
        .collect();
    assert_eq!(
        made,
        [
            (
                "cargo test -p a --tests --no-fail-fast",
                found.root.join("a")
            ),
            (
                "cargo test -p b --tests --no-fail-fast",
                found.root.join("b")
            ),
        ]
    );

    let (_dir, root) = folder(&[
        (
            "Cargo.toml",
            "[workspace]\nmembers = [\"in/a\", \"in/b\", \"c\"]\n",
        ),
        ("in/a/Cargo.toml", "[package]\nname = \"a\"\n"),
        ("in/a/src/lib.rs", TESTS),
        ("in/b/Cargo.toml", "[package]\nname = \"b\"\n"),
        ("in/b/src/lib.rs", TESTS),
        ("c/Cargo.toml", "[package]\nname = \"c\"\n"),
        ("c/src/lib.rs", TESTS),
    ]);
    let found = list(&root.join("in"));
    assert_eq!(
        shown(&found, &[all(&found)]),
        [
            "cargo test -p a --tests --no-fail-fast",
            "cargo test -p b --tests --no-fail-fast",
        ]
    );
}

#[test]
fn a_long_selection_is_cut_into_commands() {
    let text: String = (0..3000)
        .map(|n| format!("#[test]\nfn test_number_{n}() {{}}\n"))
        .collect();
    let (_dir, found) = rust(&[
        ("Cargo.toml", "[package]\nname = \"api\"\n"),
        ("src/lib.rs", &text),
    ]);
    let ids = found.tests_in(&all(&found));
    let picks: Vec<_> = ids.iter().skip(1).cloned().map(Pick::Item).collect();
    let (made, _) = commands(&found, &picks, Path::new("/data"));
    assert_eq!(made.len(), 2);
    assert!(made.iter().all(|c| c.script.len() < MAX_NAMES + 100));
    let ran: Vec<_> = made.iter().flat_map(|c| c.tests.clone()).collect();
    assert_eq!(ran, ids[1..]);
}

#[test]
fn a_name_with_shell_text_goes_through_a_variable() {
    let (_dir, found) = rust(&[
        ("Cargo.toml", "[package]\nname = \"$(touch ran)'\"\n"),
        ("src/lib.rs", TESTS),
    ]);
    let (made, _) = commands(&found, &[all(&found)], Path::new("/data"));
    assert_eq!(
        made[0].script,
        "cargo test -p \"$CORIS_TASK_1\" --tests --no-fail-fast"
    );
    assert_eq!(
        made[0].env,
        [("CORIS_TASK_1".to_owned(), "$(touch ran)'".to_owned())]
    );
    assert_eq!(
        made[0].shown,
        r"cargo test -p '$(touch ran)'\''' --tests --no-fail-fast"
    );
}

const WEB: &str = r#"{ "name": "web", "devDependencies": { "vitest": "3" } }"#;
const JEST: &str = r#"{ "name": "web", "devDependencies": { "jest": "30" } }"#;

fn install(root: &Path, tool: &str, version: &str) {
    write(root, &format!("node_modules/.bin/{tool}"), "");
    let json = format!("{{ \"version\": \"{version}\" }}");
    write(root, &format!("node_modules/{tool}/package.json"), &json);
}

fn js(files: &[(&str, &str)], tool: &str, version: &str) -> (tempfile::TempDir, FolderTests) {
    let (dir, root) = folder(files);
    install(&root, tool, version);
    (dir, list(&root))
}

fn file(name: &str) -> TargetKind {
    TargetKind::File(name.into())
}

const NAMES: &str = "describe('outer', () => {
  describe('in (a) [b]', () => { it('adds 1+1? $5', () => {}) })
  it.each([1])('sums %i of %s', () => {})
  it.skip('waits', () => {})
  it('adds', () => {})
})
";

#[test]
fn vitest_runs_a_file_and_no_other_that_its_path_is_in() {
    let one = "it('one', () => {})\n";
    let (_dir, found) = js(
        &[
            ("package.json", WEB),
            ("v/a.test.ts", one),
            ("sub/v/a.test.ts", one),
            ("v/a.test.tsx", one),
            ("v/b.test.ts", one),
            ("app/[id].test.ts", one),
            ("sub/app/[id].test.ts", one),
            ("-x.test.ts", one),
        ],
        "vitest",
        "3.2.7",
    );
    let run = |name: &str| shown(&found, &[pick(&found, "", file(name), "")]).remove(0);
    let vitest = "node_modules/.bin/vitest run";
    assert_eq!(
        run("v/a.test.ts"),
        format!("{vitest} v/a.test.ts --exclude=sub/v/a.test.ts --exclude=v/a.test.tsx")
    );
    assert_eq!(run("v/b.test.ts"), format!("{vitest} v/b.test.ts"));
    assert_eq!(
        run("app/[id].test.ts"),
        format!("{vitest} 'app/[id].test.ts' --exclude='sub/app/\\[id\\].test.ts'")
    );
    assert_eq!(run("-x.test.ts"), format!("{vitest} ./-x.test.ts"));
    // All of them: files that only the tool knows of run too.
    assert_eq!(shown(&found, &[all(&found)]), [vitest]);
    let (made, _) = commands(&found, &[all(&found)], Path::new("/my data"));
    let made = &made[0];
    assert_eq!(
        made.script,
        "node_modules/.bin/vitest run --reporter=default --reporter=\"$CORIS_TASK_1\""
    );
    assert_eq!(
        made.env[0].1,
        Path::new("/my data").join("vitest.mjs").to_string_lossy()
    );
    assert_eq!(made.env[1].0, RUN_VARIABLE);
    assert_eq!(made.env[1].1, made.token);
}

#[test]
fn a_script_test_is_chosen_by_a_pattern_of_its_whole_name() {
    let files = [("package.json", WEB), ("a.test.ts", NAMES)];
    let (_dir, found) = js(&files, "vitest", "5.1.2");
    let pattern = |found: &FolderTests, name: &str| {
        let picks = [pick(found, "", file("a.test.ts"), name)];
        let (made, cannot) = commands(found, &picks, Path::new("/data"));
        assert_eq!(cannot, None);
        let held = made[0].env.iter().find(|(_, value)| value.starts_with('^'));
        held.unwrap().1.clone()
    };
    let special = pattern(&found, "outer > in (a) [b] > adds 1+1? $5");
    assert_eq!(
        special,
        r"^outer( > | )in \(a\) \[b\]( > | )adds 1\+1\? \$5$"
    );
    let matches = |pattern: &str, name: &str| Regex::new(pattern).unwrap().is_match(name);
    assert!(matches(&special, "outer in (a) [b] adds 1+1? $5"));
    assert!(matches(&special, "outer > in (a) [b] > adds 1+1? $5"));
    assert!(!matches(&special, "outer in (a) [b] adds 1+1? $55"));
    assert_eq!(
        pattern(&found, "outer > in (a) [b]"),
        r"^outer( > | )in \(a\) \[b\]( > | )"
    );
    let made = pattern(&found, "outer > sums %i of %s");
    assert!(matches(&made, "outer sums -4 of all") && !matches(&made, "outer sums x of all"));

    let files = [("package.json", JEST), ("a.test.ts", NAMES)];
    let (_dir, found) = js(&files, "jest", "30.1.0");
    assert_eq!(pattern(&found, "outer > adds"), "^outer adds$");
    let picks = [pick(&found, "", file("a.test.ts"), "outer > adds")];
    let (made, _) = commands(&found, &picks, Path::new("/data"));
    assert_eq!(
        made[0].shown,
        "node_modules/.bin/jest --runTestsByPath a.test.ts -t '^outer adds$'"
    );
    assert!(made[0].script.ends_with(" --testLocationInResults"));
}

#[test]
fn a_test_made_while_running_runs_by_its_real_name() {
    let text = "describe.each([1])('of %s', () => { it('is known', () => {}) })\nit.each([1])('sums %i', () => {})\n";
    let (_dir, mut found) = js(
        &[("package.json", WEB), ("a.test.ts", text)],
        "vitest",
        "3.0.0",
    );
    let mut picks = Vec::new();
    for path in [
        ["of %s", "is known", "of a.b › is known"].as_slice(),
        &["sums %i", "sums 7"],
    ] {
        let id = TestId {
            root: found.root.as_path().into(),
            package: Path::new("").into(),
            target: file("a.test.ts"),
            path: path.iter().map(|p| (*p).to_owned()).collect(),
        };
        found.add(super::super::Added {
            id: id.clone(),
            file: found.root.join("a.test.ts").into(),
            case: true,
        });
        picks.push(Pick::Item(id));
    }
    let (made, _) = commands(&found, &picks, Path::new("/data"));
    assert_eq!(made[0].env[0].1, r"^of a\.b( > | )is known$|^sums 7$");
}

#[test]
fn files_go_together_unless_a_pattern_takes_more_in_another() {
    let two = "it('one', () => {})\nit('two', () => {})\n";
    let files = [
        ("package.json", WEB),
        ("a.test.ts", two),
        ("b.test.ts", two),
        ("c.test.ts", "it('three', () => {})\nit('ONE', () => {})\n"),
    ];
    let (_dir, found) = js(&files, "vitest", "3.0.0");
    let of = |f, name| pick(&found, "", file(f), name);
    let count = |found: &FolderTests, picks: &[Pick]| shown(found, picks).len();
    assert_eq!(
        count(&found, &[of("a.test.ts", "one"), of("c.test.ts", "three")]),
        1
    );
    assert_eq!(
        count(&found, &[of("a.test.ts", "one"), of("b.test.ts", "one")]),
        1
    );
    assert_eq!(
        count(&found, &[of("a.test.ts", "one"), of("b.test.ts", "two")]),
        2
    );
    // A whole file goes without a pattern.
    assert_eq!(
        count(&found, &[of("a.test.ts", ""), of("b.test.ts", "two")]),
        2
    );
    // Jest takes "ONE" for "one".
    let mut files = files;
    files[0].1 = JEST;
    let (_dir, found) = js(&files, "jest", "27.0.0");
    let of = |f, name| pick(&found, "", file(f), name);
    assert_eq!(
        count(&found, &[of("a.test.ts", "one"), of("c.test.ts", "three")]),
        2
    );
}

#[test]
fn what_cannot_run_says_why() {
    let files = [("package.json", WEB), ("a.test.ts", NAMES)];
    let (_dir, root) = folder(&files);
    let found = list(&root);
    let why = |found: &FolderTests, name: &str| {
        let picks = [pick(found, "", file("a.test.ts"), name)];
        let (made, cannot) = commands(found, &picks, Path::new("/data"));
        assert!(made.is_empty());
        cannot.unwrap()
    };
    let missing = CannotRun::NotInstalled {
        tool: Tool::Vitest,
        dir: root.clone(),
    };
    assert_eq!(why(&found, "outer"), missing);
    install(&root, "vitest", "2.1.9");
    let old = CannotRun::TooOld {
        tool: Tool::Vitest,
        version: "2.1.9".into(),
        needed: 3,
    };
    assert_eq!(why(&found, "outer"), old);
    install(&root, "vitest", "3.0.0");
    assert_eq!(why(&found, "outer > waits"), CannotRun::SkippedInCode);

    let (_dir, found) = js(
        &[("package.json", JEST), ("a.test.ts", NAMES)],
        "jest",
        "26.6.3",
    );
    let old = CannotRun::TooOld {
        tool: Tool::Jest,
        version: "26.6.3".into(),
        needed: 27,
    };
    assert_eq!(why(&found, "outer"), old);
}

#[test]
fn the_tool_of_a_parent_directory_is_used() {
    let one = "it('one', () => {})\n";
    let (_dir, found) = js(
        &[
            (
                "package.json",
                r#"{ "name": "all", "workspaces": ["packages/*"] }"#,
            ),
            ("packages/a/package.json", WEB),
            ("packages/a/src/a.test.ts", one),
        ],
        "vitest",
        "3.1.0",
    );
    let (made, _) = commands(&found, &[all(&found)], Path::new("/data"));
    assert_eq!(made[0].shown, "../../node_modules/.bin/vitest run");
    assert_eq!(made[0].dir, found.root.join("packages/a"));
}

#[test]
fn a_package_with_its_own_tool_is_not_run_twice() {
    let one = "it('one', () => {})\n";
    let (_dir, found) = js(
        &[
            ("package.json", WEB),
            ("a.test.ts", one),
            ("packages/a/package.json", WEB),
            ("packages/a/a.test.ts", one),
        ],
        "vitest",
        "3.1.0",
    );
    assert_eq!(
        shown(&found, &[all(&found)]),
        [
            "node_modules/.bin/vitest run a.test.ts --exclude=packages/a/a.test.ts",
            "../../node_modules/.bin/vitest run",
        ]
    );
}

#[test]
fn reporters_are_written_once_and_again_when_they_differ() {
    let dir = tempfile::tempdir().unwrap();
    let dir = dir.path().join("reporters");
    write_reporters(&dir).unwrap();
    let time = |name: &str| {
        std::fs::metadata(dir.join(name))
            .unwrap()
            .modified()
            .unwrap()
    };
    let first = time("vitest.mjs");
    std::fs::write(dir.join("jest.cjs"), "old").unwrap();
    write_reporters(&dir).unwrap();
    assert_eq!(time("vitest.mjs"), first);
    for (name, text) in REPORTERS {
        assert_eq!(std::fs::read_to_string(dir.join(name)).unwrap(), text);
    }
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
}
