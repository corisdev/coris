use std::sync::atomic::AtomicBool;
use std::time::Duration;

use super::super::tests::{folder, list, write};
use super::super::{Tool, list_tests};
use super::*;

const TEST: &str = "#[test]\nfn one() {}\n";

/// A workspace of three packages, one in another, and a web page.
fn shop() -> (tempfile::TempDir, PathBuf) {
    folder(&[
        (".gitignore", "target\n*.log\n"),
        (
            "Cargo.toml",
            "[workspace]\nmembers = [\"api\", \"api/core\", \"bare\"]\n",
        ),
        ("README.md", "shop\n"),
        ("api/Cargo.toml", "[package]\nname = \"api\"\n"),
        ("api/src/lib.rs", TEST),
        ("api/fixtures/order.json", "{}"),
        ("api/core/Cargo.toml", "[package]\nname = \"core\"\n"),
        ("api/core/src/lib.rs", TEST),
        ("bare/Cargo.toml", "[package]\nname = \"bare\"\n"),
        ("bare/src/lib.rs", "pub fn nothing() {}\n"),
        (
            "web/package.json",
            "{\"name\": \"web\", \"devDependencies\": {\"vitest\": \"3\"}}",
        ),
        (
            "web/a.test.ts",
            "import { it } from 'vitest'\nit('a', () => {})\n",
        ),
    ])
}

/// The base as it is before the agent does anything. Files are older than it.
fn base(root: &Path) -> Base {
    let old = SystemTime::now() - Duration::from_secs(60);
    for file in list(root).files.keys() {
        let file = std::fs::File::options()
            .write(true)
            .open(root.join(file))
            .unwrap();
        file.set_modified(old).unwrap();
    }
    Base {
        at: SystemTime::now() - Duration::from_secs(1),
        folder: Some(Arc::new(list(root))),
    }
}

fn changed(base: &Base, root: &Path) -> Vec<String> {
    let relative = |file: PathBuf| {
        let file = file.strip_prefix(root).unwrap();
        file.to_str().unwrap().to_owned()
    };
    let changed = base.changed(&list(root));
    changed.into_iter().map(relative).collect()
}

#[test]
fn what_a_command_writes_moves_or_removes_has_changed() {
    let (_dir, root) = shop();
    let base = base(&root);
    assert!(changed(&base, &root).is_empty());
    write(&root, "api/fixtures/order.json", "{\"status\": 422}");
    write(&root, "api/src/new.rs", "");
    write(&root, "api/server.log", "ignored");
    write(&root, "target/debug/api", "ignored");
    std::fs::rename(root.join("README.md"), root.join("READ.md")).unwrap();
    assert_eq!(
        changed(&base, &root),
        [
            "READ.md",
            "README.md",
            "api/fixtures/order.json",
            "api/src/new.rs"
        ]
    );
}

#[test]
fn what_was_written_before_the_folder_was_read_has_changed_too() {
    let (_dir, root) = shop();
    let mut base = base(&root);
    write(&root, "api/src/lib.rs", "fn faster_than_the_reading() {}");
    base.folder = Some(Arc::new(list(&root)));
    assert_eq!(changed(&base, &root), ["api/src/lib.rs"]);
    base.folder = None;
    assert_eq!(changed(&base, &root), ["api/src/lib.rs"]);
}

fn picks(folder: &FolderTests, files: &[&str], choice: Choice) -> Vec<Pick> {
    let files: Vec<PathBuf> = files.iter().map(|f| folder.root.join(f)).collect();
    picks_after(folder, &files, choice)
}

#[test]
fn the_innermost_package_of_each_changed_file_is_picked() {
    let (_dir, root) = shop();
    let folder = list(&root);
    let names = |files: &[&str]| {
        let picks = picks(&folder, files, Choice::ChangedPackages);
        package_names(&folder, &picks)
    };
    assert_eq!(names(&["api/fixtures/order.json"]), ["api"]);
    assert_eq!(names(&["api/core/src/lib.rs"]), ["core"]);
    assert_eq!(names(&["api/src/lib.rs", "api/gone.rs"]), ["api"]);
    let mut both = names(&["api/core/Cargo.toml", "web/page.ts"]);
    both.sort();
    assert_eq!(both, ["core", "web"]);
    // In no package, or in one without tests.
    assert!(names(&["README.md", "Cargo.toml", "bare/src/lib.rs"]).is_empty());
}

#[test]
fn a_directory_that_is_two_packages_runs_the_tests_of_both() {
    let (_dir, root) = folder(&[
        ("Cargo.toml", "[package]\nname = \"api\"\n"),
        ("src/lib.rs", TEST),
        (
            "package.json",
            "{\"name\": \"page\", \"devDependencies\": {\"jest\": \"30\"}}",
        ),
        ("a.test.js", "it('a', () => {})\n"),
    ]);
    let picks = picks(&list(&root), &["Makefile"], Choice::ChangedPackages);
    let tools: Vec<Tool> = (picks.iter())
        .filter_map(|pick| match pick {
            Pick::Package(_, _, tool) => Some(*tool),
            _ => None,
        })
        .collect();
    assert_eq!(tools, [Tool::Cargo, Tool::Jest]);
}

#[test]
fn all_tests_run_only_when_a_package_changed_and_off_runs_none() {
    let (_dir, root) = shop();
    let folder = list(&root);
    let all = Pick::Folder(root.as_path().into());
    assert_eq!(picks(&folder, &["api/src/lib.rs"], Choice::AllTests), [all]);
    assert!(picks(&folder, &["README.md"], Choice::AllTests).is_empty());
    assert!(picks(&folder, &["api/src/lib.rs"], Choice::Off).is_empty());
}

#[test]
fn the_question_names_the_commands() {
    let (_dir, root) = shop();
    let folder = list(&root);
    let commands = |choice| commands_after(&folder, choice, Path::new("/data"));
    assert_eq!(
        commands(Choice::ChangedPackages)[0],
        "cargo test -p <changed packages>"
    );
    assert_eq!(
        commands(Choice::AllTests)[0],
        "cargo test --workspace --tests --no-fail-fast"
    );
    let (_dir, root) = self::folder(&[
        ("Cargo.toml", "[package]\nname = \"api\"\n"),
        ("src/lib.rs", TEST),
    ]);
    let one = commands_after(&list(&root), Choice::ChangedPackages, Path::new("/data"));
    assert_eq!(one, ["cargo test -p api --tests --no-fail-fast"]);
}

#[test]
fn a_choice_is_saved_by_its_key_and_anything_else_is_off() {
    for choice in Choice::ALL {
        let key = choice.key().unwrap_or_default();
        assert_eq!(Choice::from_key(key), choice);
    }
    assert_eq!(Choice::from_key("every save"), Choice::Off);
}

/// Turns in working copies named by a letter.
#[derive(Default)]
struct Bench {
    turns: Turns,
    lines: u64,
}

impl Bench {
    fn start(&mut self, root: &str, session: &str, turn: u32) -> Started {
        let at = SystemTime::now();
        (self.turns).start_turn(Path::new(root), session, turn, at)
    }

    /// The turn ended by itself, with changes. Its line.
    fn end(&mut self, root: &str, session: &str, turn: u32) -> Option<u64> {
        self.end_as(root, session, turn, true, true)
    }

    fn end_as(
        &mut self,
        root: &str,
        session: &str,
        turn: u32,
        normal: bool,
        changed: bool,
    ) -> Option<u64> {
        self.lines += 1;
        let line = self.lines;
        let picks = match changed {
            true => vec![Pick::Folder(Path::new(root).into())],
            false => Vec::new(),
        };
        let of = Due {
            session: session.into(),
            line,
        };
        let root = Path::new(root);
        (self.turns.end_turn(root, of, turn, normal, picks)).then_some(line)
    }

    /// The working copy and sessions of the run that starts.
    fn next(&mut self) -> Option<(String, Vec<String>)> {
        self.turns.next(|_| false).map(told)
    }

    fn over(&mut self, root: &str) {
        self.turns.run_over(Path::new(root));
    }

    fn has_base(&self, root: &str) -> bool {
        self.turns.base(Path::new(root)).is_some()
    }
}

fn told(next: Next) -> (String, Vec<String>) {
    let sessions = next.turns.into_iter().map(|due| due.session).collect();
    (next.root.to_str().unwrap().to_owned(), sessions)
}

fn run(root: &str, sessions: &[&str]) -> Option<(String, Vec<String>)> {
    let sessions = sessions.iter().map(|s| s.to_string()).collect();
    Some((root.into(), sessions))
}

#[test]
fn one_run_goes_on_at_a_time_in_the_order_the_turns_ended() {
    let mut b = Bench::default();
    for (root, session) in [("a", "1"), ("b", "2"), ("c", "3")] {
        assert!(b.start(root, session, 1).read);
    }
    assert!(b.end("b", "2", 1).is_some());
    assert_eq!(b.next(), run("b", &["2"]));
    b.end("c", "3", 1).unwrap();
    b.end("a", "1", 1).unwrap();
    assert_eq!(b.next(), None);
    let waits: Vec<_> = (b.turns.waiting().into_iter())
        .map(|(due, waits)| (due.session, waits))
        .collect();
    let for_run = |s: &str| (s.to_owned(), WaitsFor::Run);
    assert_eq!(waits, [for_run("3"), for_run("1")]);
    b.over("b");
    assert_eq!(b.next(), run("c", &["3"]));
    b.over("c");
    assert_eq!(b.next(), run("a", &["1"]));
    b.over("a");
    assert_eq!(b.next(), None);
    assert!(!b.has_base("a"));
}

#[test]
fn a_run_of_the_user_is_waited_for_and_others_pass_by() {
    let mut b = Bench::default();
    b.start("a", "1", 1);
    b.start("b", "2", 1);
    b.end("a", "1", 1);
    b.end("b", "2", 1);
    let next = b.turns.next(|root| root == Path::new("a"));
    assert_eq!(next.map(told), run("b", &["2"]));
    b.over("b");
    assert_eq!(b.next(), run("a", &["1"]));
}

#[test]
fn nothing_runs_when_nothing_changed_or_the_turn_did_not_end_normally() {
    let mut b = Bench::default();
    b.start("a", "1", 1);
    assert_eq!(b.end_as("a", "1", 1, true, false), None);
    assert_eq!(b.next(), None);
    assert!(!b.has_base("a"));
    // Stopped: its files count for the next turn, even if that changes none.
    b.start("a", "1", 2);
    assert_eq!(b.end_as("a", "1", 2, false, true), None);
    assert_eq!(b.next(), None);
    assert!(b.has_base("a"));
    assert!(!b.start("a", "1", 3).read);
    assert!(b.end("a", "1", 3).is_some());
    assert_eq!(b.next(), run("a", &["1"]));
}

#[test]
fn the_end_of_a_turn_that_another_followed_is_not_looked_at() {
    let mut b = Bench::default();
    b.start("a", "1", 1);
    b.start("a", "1", 2);
    assert_eq!(b.end("a", "1", 1), None);
    assert_eq!(b.next(), None);
    assert!(b.end("a", "1", 2).is_some());
}

#[test]
fn a_new_turn_drops_what_waits_and_stops_what_runs() {
    let mut b = Bench::default();
    b.start("a", "1", 1);
    let line = b.end("a", "1", 1).unwrap();
    let due = vec![Due {
        session: "1".into(),
        line,
    }];
    let started = b.start("a", "1", 2);
    assert_eq!(started.dropped, due);
    assert!(!started.read && !started.stop);
    assert_eq!(b.next(), None);

    let line = b.end("a", "1", 2).unwrap();
    b.next().unwrap();
    let started = b.start("a", "1", 3);
    assert!(started.stop);
    assert_eq!(started.dropped[0].line, line);
    // It still ends: nothing else starts, in no working copy.
    b.start("b", "2", 1);
    b.end("b", "2", 1);
    assert_eq!(b.next(), None);
    assert!(!b.start("a", "1", 4).stop);
    b.over("a");
    assert!(b.has_base("a"));
    assert_eq!(b.next(), run("b", &["2"]));
}

#[test]
fn two_sessions_in_one_working_copy_get_one_run() {
    let mut b = Bench::default();
    b.start("a", "1", 1);
    b.start("a", "2", 1);
    b.end("a", "1", 1);
    assert_eq!(b.next(), None);
    assert_eq!(b.turns.waiting()[0].1, WaitsFor::Turn);
    b.end("a", "2", 1);
    assert_eq!(b.next(), run("a", &["1", "2"]));
    assert_eq!(b.next(), None);
    // A new turn of either stops it for both.
    assert_eq!(b.start("a", "2", 2).dropped.len(), 2);
}

#[test]
fn the_first_session_gets_its_run_when_the_other_changed_nothing_or_was_stopped() {
    let mut b = Bench::default();
    b.start("a", "1", 1);
    b.start("a", "2", 1);
    b.end("a", "1", 1);
    b.end_as("a", "2", 1, false, true);
    assert_eq!(b.next(), run("a", &["1"]));
}

#[test]
fn run_now_does_not_wait_and_nobody_waits_for_it() {
    let mut b = Bench::default();
    let mut lines = Vec::new();
    for (root, session) in [("a", "1"), ("b", "2"), ("c", "3")] {
        b.start(root, session, 1);
        lines.push(b.end(root, session, 1).unwrap());
    }
    assert_eq!(b.next(), run("a", &["1"]));
    let now = b.turns.run_now(lines[2]).unwrap();
    assert_eq!(Some(told(now)), run("c", &["3"]));
    assert!(b.turns.run_now(lines[2]).is_none());
    assert_eq!(b.next(), None);
    b.over("a");
    assert_eq!(b.next(), run("b", &["2"]));
}

#[test]
fn cancel_forgets_the_turn_and_its_files() {
    let mut b = Bench::default();
    b.start("a", "1", 1);
    let line = b.end("a", "1", 1).unwrap();
    b.turns.cancel(line);
    assert_eq!(b.next(), None);
    assert!(!b.has_base("a"));
}

#[test]
fn turning_it_off_forgets_what_waits() {
    let mut b = Bench::default();
    b.start("a", "1", 1);
    let line = b.end("a", "1", 1).unwrap();
    assert_eq!(b.turns.sessions().len(), 1);
    assert_eq!(b.turns.forget(Path::new("a"))[0].line, line);
    assert_eq!(b.next(), None);
    assert!(b.turns.sessions().is_empty());
}

#[test]
fn a_session_that_is_closed_takes_its_run_along_but_not_that_of_another() {
    let mut b = Bench::default();
    b.start("a", "1", 1);
    b.start("a", "2", 1);
    b.end("a", "1", 1);
    b.end("a", "2", 1);
    b.next().unwrap();
    assert!(b.turns.end_session("1").is_empty());
    assert_eq!(b.turns.end_session("2"), [PathBuf::from("a")]);
    b.over("a");
    // One that goes in the middle of its turn holds nobody up.
    b.start("b", "3", 1);
    b.start("b", "4", 1);
    b.end("b", "4", 1);
    b.turns.end_session("3");
    assert_eq!(b.next(), run("b", &["4"]));
}

/// The listing is the one the Tests view has: nothing is parsed twice.
#[test]
fn a_listing_made_from_the_one_before_tells_the_same() {
    let (_dir, root) = shop();
    let base = base(&root);
    write(&root, "web/b.test.ts", "it('b', () => {})\n");
    let before = base.folder.clone().unwrap();
    let now = list_tests(&root, Some(&before), &AtomicBool::new(false));
    assert_eq!(base.changed(&now), [root.join("web/b.test.ts")]);
}
