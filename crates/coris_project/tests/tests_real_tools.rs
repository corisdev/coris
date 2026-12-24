//! `specs/077-test-explorer` against the tools themselves: SC-002, SC-003,
//! FR-006 and FR-007. Needs Cargo, and for Vitest and Jest Node.js and a
//! directory `CORIS_JS_TESTS` in which each subdirectory has one of them
//! installed.
//!
//! `cargo test -p coris_project --test tests_real_tools -- --ignored --nocapture`

#![cfg(unix)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use coris_project::testing::{
    FolderTests, Pick, Reader, Results, RunEnd, State, TargetKind, TestCommand, TestId, commands,
    list_tests, write_reporters,
};

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn list(root: &Path) -> FolderTests {
    list_tests(root, None, &AtomicBool::new(false))
}

fn all(folder: &FolderTests) -> Pick {
    Pick::Folder(folder.root.as_path().into())
}

/// Runs a command as a terminal would: in a shell, with both outputs in one.
fn output(command: &TestCommand) -> (Vec<u8>, bool) {
    let output = Command::new("/bin/sh")
        .args(["-c", &format!("{{ {} ; }} 2>&1", command.script)])
        .envs(command.env.iter().cloned())
        .env_remove("RUST_BACKTRACE")
        .current_dir(&command.dir)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    (output.stdout, output.status.success())
}

/// Runs `picks` to the end, as the window does.
fn run(folder: &mut FolderTests, results: &mut Results, picks: Vec<Pick>, data: &Path) -> RunEnd {
    write_reporters(data).unwrap();
    let (made, cannot) = commands(folder, &picks, data);
    assert_eq!(cannot, None);
    let mut next = made.first().cloned();
    let root = folder.root.clone();
    let id = results.begin(&root, picks, made, SystemTime::now());
    while let Some(command) = next {
        let (bytes, ok) = output(&command);
        let mut reader = Reader::new(folder, &command);
        let mut events = Vec::new();
        for chunk in bytes.chunks(4096) {
            events.extend(reader.feed(chunk));
        }
        events.extend(reader.finish());
        for event in events {
            results.apply(id, folder, event);
        }
        next = results.command_ended(id, false, ok).cloned();
    }
    results.run(id).unwrap().end.clone().unwrap()
}

/// "passed failed skipped" of the last run.
fn counts(results: &Results, folder: &FolderTests) -> [usize; 3] {
    let counts = results.run_of(&folder.root).unwrap().counts;
    [counts.passed, counts.failed, counts.skipped]
}

/// The tests that have a result, as "name state".
fn ran(folder: &FolderTests, results: &Results) -> BTreeSet<String> {
    (folder.tests_in(&all(folder)).iter())
        .filter_map(|id| Some((id, results.of(id)?)))
        .map(|(id, result)| format!("{} {}", id.name(), result.state.label()))
        .collect()
}

/// SC-002. With `CORIS_FULL_RUN`, also runs them all.
#[test]
#[ignore = "builds and lists this repository's tests"]
fn this_repositorys_tests_are_found() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let root = std::fs::canonicalize(root).unwrap();
    let mut folder = list(&root);
    let (made, _) = commands(&folder, &[all(&folder)], Path::new("/data"));
    assert_eq!(made.len(), 1, "{made:?}");
    let mut listing = made[0].clone();
    listing.script.push_str(" -- --list --format terse");
    let (bytes, ok) = output(&listing);
    let text = String::from_utf8_lossy(&bytes);
    assert!(ok, "{text}");
    let mut told: BTreeMap<String, usize> = BTreeMap::new();
    for name in text.lines().filter_map(|l| l.strip_suffix(": test")) {
        *told.entry(name.to_owned()).or_default() += 1;
    }
    let mut found: BTreeMap<String, usize> = BTreeMap::new();
    for id in folder.tests_in(&all(&folder)) {
        *found.entry(id.name()).or_default() += 1;
    }
    let total: usize = told.values().sum();
    let missing: Vec<_> = (told.iter())
        .filter(|(name, n)| found.get(*name).copied().unwrap_or_default() < **n)
        .collect();
    let extra: Vec<_> = found.keys().filter(|n| !told.contains_key(*n)).collect();
    let lost: usize = (missing.iter())
        .map(|(name, n)| **n - found.get(*name).copied().unwrap_or_default())
        .sum();
    println!("{total} tests, {lost} not found: {missing:?}; not built: {extra:?}");
    assert!(lost * 20 <= total);

    if std::env::var_os("CORIS_FULL_RUN").is_none() {
        return;
    }
    let mut results = Results::default();
    let picks = vec![all(&folder)];
    let end = run(
        &mut folder,
        &mut results,
        picks,
        &std::env::temp_dir().join("coris-reporters"),
    );
    let [passed, failed, skipped] = counts(&results, &folder);
    println!("{end:?}: {passed} passed, {failed} failed, {skipped} skipped");
    for id in results.failed(&folder) {
        println!(
            "failed: {} {:?}",
            id.name(),
            results.of(&id).unwrap().failure
        );
    }
    assert_eq!(passed + failed + skipped, total);
    let rows = ran(&folder, &results);
    for name in told.keys() {
        assert!(
            rows.iter().any(|row| row.starts_with(&format!("{name} "))),
            "{name}"
        );
    }
}

const API: &str = "[package]\nname = \"api\"\nedition = \"2021\"\n";

fn cargo_project(files: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(dir.path()).unwrap();
    let root = base.join("repo");
    for (path, text) in files {
        write(&root, path, text);
    }
    (dir, root, base.join("data"))
}

fn files(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            let name = entry.file_name();
            if name == "target" || name == "node_modules" || name == "Cargo.lock" {
                continue;
            }
            match path.is_dir() {
                true => walk(&path, out),
                false => drop(out.insert(path.clone(), std::fs::read(&path).unwrap())),
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, &mut out);
    out
}

fn item(folder: &FolderTests, package: &str, target: TargetKind, path: &[&str]) -> Pick {
    let id = TestId {
        root: folder.root.as_path().into(),
        package: Path::new(package).into(),
        target,
        path: path.iter().map(|p| (*p).to_owned()).collect(),
    };
    assert!(path.is_empty() || folder.find(&id).is_some());
    Pick::Item(id)
}

/// SC-003, FR-006 and FR-007 for Cargo.
#[test]
#[ignore = "runs cargo"]
fn cargo_runs_what_was_chosen_and_the_counts_are_its_own() {
    let mixed = "mod a {
    #[test] fn one() {}
    #[test] fn two() { assert_eq!(1, 2) }
    #[test] #[ignore] fn slow() {}
}
mod data { mod a { #[test] fn x() {} } }
macro_rules! made { ($($n:ident)*) => { $(#[test] fn $n() {})* } }
made! { by_macro another }
";
    let (_dir, root, data) = cargo_project(&[
        (
            "Cargo.toml",
            "[workspace]\nresolver = \"2\"\nmembers = [\"api\", \"core\"]\n",
        ),
        (
            "api/Cargo.toml",
            &format!(
                "{API}[features]\nfake = []\n[[test]]\nname = \"gated\"\nrequired-features = [\"fake\"]\n"
            ),
        ),
        ("api/src/lib.rs", mixed),
        ("api/src/main.rs", "fn main() {}\n#[test] fn one() {}\n"),
        ("api/tests/gated.rs", "#[test] fn gated() {}\n"),
        ("api/tests/same.rs", "#[test] fn same() {}\n"),
        (
            "core/Cargo.toml",
            "[package]\nname = \"core-parts\"\nedition = \"2021\"\n",
        ),
        ("core/src/lib.rs", "#[test] fn one() { panic!(\"no\") }\n"),
        (
            "core/tests/same.rs",
            "#[test] fn same() { panic!(\"core\") }\n",
        ),
    ]);
    let before = files(&root);
    let mut folder = list(&root);
    let mut results = Results::default();
    let picks = vec![all(&folder)];
    assert_eq!(run(&mut folder, &mut results, picks, &data), RunEnd::Done);
    assert_eq!(counts(&results, &folder), [7, 3, 1]);
    // Two targets that look the same to Cargo's output are told apart.
    let failed: Vec<_> = (results.failed(&folder).iter())
        .map(|id| (id.package.display().to_string(), id.name()))
        .collect();
    let own = |package: &str, name: &str| (package.to_owned(), name.to_owned());
    assert_eq!(
        failed,
        [
            own("api", "a::two"),
            own("core", "one"),
            own("core", "same")
        ]
    );

    let chosen = |picks: Vec<Pick>| {
        let mut results = Results::default();
        let mut folder = folder.clone();
        assert_eq!(run(&mut folder, &mut results, picks, &data), RunEnd::Done);
        let ran = ran(&folder, &results);
        assert_eq!(counts(&results, &folder).iter().sum::<usize>(), ran.len());
        ran.into_iter().collect::<Vec<_>>()
    };
    let folder = list(&root);
    let lib = |path: &[&str]| item(&folder, "api", TargetKind::Lib, path);
    assert_eq!(chosen(vec![lib(&["a", "one"])]), ["a::one passed"]);
    assert_eq!(chosen(vec![lib(&["a", "slow"])]), ["a::slow passed"]);
    assert_eq!(
        chosen(vec![lib(&["a"])]),
        ["a::one passed", "a::slow skipped", "a::two failed"]
    );
    assert_eq!(chosen(vec![lib(&["data"])]), ["data::a::x passed"]);
    let gated = item(&folder, "api", TargetKind::Test("gated".into()), &["gated"]);
    assert_eq!(chosen(vec![gated]), ["gated passed"]);
    assert_eq!(files(&root), before);
}

#[test]
#[ignore = "runs cargo"]
fn cargo_programs_that_end_and_code_that_does_not_build() {
    let (_dir, root, data) = cargo_project(&[
        ("Cargo.toml", API),
        ("src/lib.rs", "#[test] fn fine() {}\n"),
        (
            "tests/leaves.rs",
            "#[test] fn leaves() { std::process::exit(3) }\n",
        ),
        (
            "tests/two.rs",
            "#[test] fn a() { std::thread::sleep(std::time::Duration::from_secs(9)) }\n#[test] fn b() { std::process::abort() }\n",
        ),
    ]);
    let mut folder = list(&root);
    let mut results = Results::default();
    let picks = vec![all(&folder)];
    assert_eq!(
        run(&mut folder, &mut results, picks, &data),
        RunEnd::ProgramEnded
    );
    let failed: Vec<_> = (results.failed(&folder).iter())
        .map(|id| (id.target.clone(), id.name()))
        .collect();
    let test = |name: &str| TargetKind::Test(name.to_owned());
    assert_eq!(
        failed,
        [
            (test("two"), String::new()),
            (test("leaves"), "leaves".into())
        ]
    );
    write(&root, "src/lib.rs", "#[test] fn fine() { no }\n");
    let picks = vec![all(&folder)];
    assert_eq!(
        run(&mut folder, &mut results, picks, &data),
        RunEnd::DidNotBuild
    );
    // What was known stays.
    assert_eq!(results.failed(&folder).len(), 2);
}

/// SC-003, FR-006 and FR-007 for Vitest and Jest.
#[test]
#[ignore = "needs Node.js and CORIS_JS_TESTS"]
fn scripts_run_what_was_chosen_and_the_counts_are_their_own() {
    let installed = std::env::var_os("CORIS_JS_TESTS").expect("CORIS_JS_TESTS");
    for entry in std::fs::read_dir(installed).unwrap().flatten() {
        let modules = entry.path().join("node_modules");
        let vitest = modules.join(".bin/vitest").is_file();
        let tool = if vitest { "vitest" } else { "jest" };
        let import = match vitest {
            true => "import { describe, it, expect } from 'vitest'\n",
            false => "",
        };
        println!("{}", entry.path().display());
        let mixed = format!(
            "{import}describe('outer', () => {{
  describe('in (a)', () => {{
    it('adds', () => {{}})
    it('adds 1', () => {{ expect(1).toBe(2) }})
  }})
  it.each([1, 2])('sums %i', (n) => {{ expect(n).toBe(1) }})
  it.skip('waits', () => {{}})
  it('Adds', () => {{}})
}})
"
        );
        let one = format!("{import}it('one', () => {{}})\n");
        let json = format!("{{ \"name\": \"web\", \"devDependencies\": {{ \"{tool}\": \"1\" }} }}");
        let (_dir, root, data) = cargo_project(&[
            ("package.json", &json),
            ("v/a.test.js", &one),
            ("sub/v/a.test.js", &one),
            ("v/mixed.test.js", &mixed),
            ("app/[id] x.test.js", &one),
        ]);
        std::os::unix::fs::symlink(&modules, root.join("node_modules")).unwrap();
        let before = files(&root);
        let mut folder = list(&root);
        let mut results = Results::default();
        let picks = vec![all(&folder)];
        assert_eq!(run(&mut folder, &mut results, picks, &data), RunEnd::Done);
        assert_eq!(counts(&results, &folder), [6, 2, 1]);

        let after = folder.clone();
        let chosen = |picks: Vec<Pick>| {
            let mut results = Results::default();
            let mut folder = after.clone();
            assert_eq!(run(&mut folder, &mut results, picks, &data), RunEnd::Done);
            ran(&folder, &results).into_iter().collect::<Vec<_>>()
        };
        let file =
            |name: &str, path: &[&str]| item(&after, "", TargetKind::File(name.into()), path);
        let of = |path: &[&str]| file("v/mixed.test.js", path);
        assert_eq!(chosen(vec![file("v/a.test.js", &[])]), ["one passed"]);
        assert_eq!(
            chosen(vec![file("app/[id] x.test.js", &["one"])]),
            ["one passed"]
        );
        assert_eq!(
            chosen(vec![of(&["outer", "in (a)", "adds"])]),
            ["outer › in (a) › adds passed"]
        );
        assert_eq!(
            chosen(vec![of(&["outer", "in (a)"])]),
            [
                "outer › in (a) › adds 1 failed",
                "outer › in (a) › adds passed"
            ]
        );
        assert_eq!(
            chosen(vec![of(&["outer", "sums %i"])]),
            [
                "outer › sums %i › sums 1 passed",
                "outer › sums %i › sums 2 failed"
            ]
        );
        assert_eq!(
            chosen(vec![of(&["outer", "sums %i", "sums 2"])]),
            ["outer › sums %i › sums 2 failed"]
        );
        // Run Failed over what is left of the first run.
        let failed = results
            .failed(&folder)
            .into_iter()
            .map(Pick::Item)
            .collect();
        assert_eq!(
            chosen(failed),
            [
                "outer › in (a) › adds 1 failed",
                "outer › sums %i › sums 2 failed"
            ]
        );
        assert_eq!(files(&root), before);

        write(&root, "v/a.test.js", "throw new Error('no')\n");
        let picks = vec![file("v/a.test.js", &[])];
        run(&mut folder, &mut results, picks, &data);
        let target = TestId {
            path: Vec::new(),
            ..results.failed(&folder)[0].clone()
        };
        assert_eq!(results.of(&target).unwrap().state, State::Failed);
    }
}
