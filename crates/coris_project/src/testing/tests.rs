use super::*;

/// A folder with these files.
pub(super) fn folder(files: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap().join("repo");
    std::fs::create_dir_all(&root).unwrap();
    for (path, text) in files {
        write(&root, path, text);
    }
    (dir, root)
}

pub(super) fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

pub(super) fn list(root: &Path) -> FolderTests {
    list_tests(root, None, &AtomicBool::new(false))
}

/// Every test as "package target name:line".
fn all(folder: &FolderTests) -> Vec<String> {
    let mut out = Vec::new();
    folder.each_test(|id, item| {
        let target = match &id.target {
            TargetKind::Lib => "lib".to_owned(),
            TargetKind::Bin(name) => format!("bin {name}"),
            TargetKind::Test(name) => format!("test {name}"),
            TargetKind::File(file) => file.display().to_string(),
        };
        let package = &folder.package(id).unwrap().name;
        let skipped = if item.skipped { " skipped" } else { "" };
        out.push(format!(
            "{package} {target} {}:{}{skipped}",
            id.name(),
            item.line
        ));
    });
    out
}

const API: &str = "[package]\nname = \"api\"\n";
const ONE: &str = "#[test]\nfn one() {}\n";

#[test]
fn a_rust_test_is_a_function_with_an_attribute_that_ends_in_test() {
    let (_dir, root) = folder(&[
        ("Cargo.toml", API),
        (
            "src/lib.rs",
            r##"
// #[test] fn in_a_comment() {}
const TEXT: &str = r#"
#[test]
fn in_a_string() {}
"#;
fn not_a_test() {}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plain() {}
    #[tokio::test(flavor = "multi_thread")]
    /// Words between them.
    async fn of_tokio() {}
    #[gpui_kit::test]
    #[ignore = "slow"]
    fn ignored() {}
    #[test_case(1; "one")]
    fn cases(_: u8) {}
    #[derive(Debug)]
    struct Attest;
    mod deeper {
        #[test]
        fn inside() {
        }
    }
}
"##,
        ),
    ]);
    let found = list(&root);
    assert_eq!(
        all(&found),
        [
            "api lib tests::plain:12",
            "api lib tests::of_tokio:15",
            "api lib tests::ignored:18 skipped",
            "api lib tests::cases:20",
            "api lib tests::deeper::inside:25",
        ]
    );
    assert_eq!(found.language, Some("Rust"));
    assert_eq!(found.unread, 0);
    let tests = &found.packages[0].targets[0].items[0];
    assert_eq!(
        (tests.line, tests.end_line, tests.kind),
        (9, 28, ItemKind::Group)
    );
    let inside = &tests.children[4].children[0];
    assert_eq!((inside.line, inside.end_line), (25, 26));
    assert!(tests.children[3].pattern.is_some());
}

#[test]
fn modules_are_followed_to_their_files() {
    let (_dir, root) = folder(&[
        ("Cargo.toml", API),
        (
            "src/lib.rs",
            "mod beside;\nmod inside;\n#[path = \"other/place.rs\"]\nmod named;\nmod gone;\nmod inline {\n    mod part;\n}\nmod twice;\nmod loops;\n",
        ),
        ("src/beside.rs", "mod child;\n#[test]\nfn a() {}\n"),
        ("src/beside/child.rs", ONE),
        ("src/inside/mod.rs", "mod child;\n"),
        ("src/inside/child.rs", ONE),
        ("src/other/place.rs", "mod child;\n#[test]\nfn a() {}\n"),
        ("src/other/child.rs", ONE),
        ("src/inline/part.rs", ONE),
        ("src/twice.rs", ONE),
        ("src/main.rs", "mod twice;\n"),
        ("src/loops.rs", "#[path = \"loops.rs\"]\nmod loops;\n"),
        // No target reaches it.
        ("src/stray.rs", ONE),
        ("src/broken.rs", ""),
    ]);
    let found = list(&root);
    assert_eq!(
        all(&found),
        [
            "api lib beside::child::one:2",
            "api lib beside::a:3",
            "api lib inside::child::one:2",
            "api lib named::child::one:2",
            "api lib named::a:3",
            "api lib inline::part::one:2",
            "api lib twice::one:2",
            "api bin api twice::one:2",
        ]
    );
    // A file of two targets has each test twice.
    let items = found.items_of(&root.join("src/twice.rs"), ONE);
    let targets: Vec<_> = items.iter().map(|(id, _)| id.target.clone()).collect();
    assert_eq!(targets, [TargetKind::Lib, TargetKind::Bin("api".into())]);
    assert!(!found.knows(&root.join("src/stray.rs")));
    assert!(found.knows(&root.join("src/twice.rs")));
}

#[test]
fn a_file_with_errors_still_has_its_tests() {
    let (_dir, root) = folder(&[
        ("Cargo.toml", API),
        (
            "src/lib.rs",
            "#[test]\nfn one() {}\n\nfn broken( {\n\n#[test]\nfn two() {}\n",
        ),
    ]);
    assert!(all(&list(&root)).contains(&"api lib one:2".to_owned()));
}

#[test]
fn modules_that_multiply_end() {
    let mut files = vec![("Cargo.toml".to_owned(), API.to_owned())];
    files.push(("src/lib.rs".into(), "#[path=\"m0.rs\"] mod a;\n".into()));
    for at in 0..40 {
        let next = at + 1;
        files.push((
            format!("src/m{at}.rs"),
            format!("#[path=\"m{next}.rs\"] mod a;\n#[path=\"m{next}.rs\"] mod b;\n"),
        ));
    }
    let files: Vec<_> = files
        .iter()
        .map(|(p, t)| (p.as_str(), t.as_str()))
        .collect();
    let (_dir, root) = folder(&files);
    assert!(all(&list(&root)).is_empty());
}

#[test]
fn targets_are_those_that_cargo_tests() {
    let (_dir, root) = folder(&[
        (
            "Cargo.toml",
            r#"
[package]
name = "my-api"
[[bin]]
name = "off"
test = false
[[bin]]
name = "tool"
path = "tools/tool.rs"
required-features = ["fake"]
[[test]]
name = "own"
harness = false
[[test]]
name = "gated"
path = "tests/other_name.rs"
required-features = ["fake", "dep/x"]
"#,
        ),
        ("src/lib.rs", ONE),
        ("src/main.rs", ONE),
        ("src/bin/off.rs", ONE),
        ("src/bin/found.rs", ONE),
        ("src/bin/dir/main.rs", ONE),
        ("src/bin/dir/part.rs", ONE),
        ("tools/tool.rs", ONE),
        ("tests/own.rs", ONE),
        ("tests/other_name.rs", ONE),
        ("tests/plain.rs", "mod common;\n#[test]\nfn one() {}\n"),
        ("tests/common/mod.rs", ONE),
        ("examples/shown.rs", ONE),
        ("benches/fast.rs", ONE),
    ]);
    let found = list(&root);
    assert_eq!(
        all(&found),
        [
            "my-api lib one:2",
            "my-api bin dir one:2",
            "my-api bin found one:2",
            "my-api bin my-api one:2",
            "my-api bin tool one:2",
            "my-api test gated one:2",
            "my-api test plain common::one:2",
            "my-api test plain one:3",
        ]
    );
    let gated = &found.packages[0].targets[5];
    assert_eq!(gated.features, ["fake", "dep/x"]);
    assert_eq!(found.packages[0].targets[0].program, "my_api");
}

#[test]
fn targets_that_are_not_looked_for_are_not_found() {
    let (_dir, root) = folder(&[
        (
            "Cargo.toml",
            "[package]\nname = \"api\"\nautotests = false\nautobins = false\n[lib]\npath = \"lib.rs\"\nname = \"other\"\n",
        ),
        ("lib.rs", ONE),
        ("src/lib.rs", ONE),
        ("src/main.rs", ONE),
        ("tests/a.rs", ONE),
    ]);
    let found = list(&root);
    assert_eq!(all(&found), ["api lib one:2"]);
    assert_eq!(found.packages[0].targets[0].program, "other");
}

#[test]
fn a_workspace_may_be_above_the_folder_or_be_one_of_two() {
    let member = "[package]\nname = \"part\"\n";
    let (_dir, root) = folder(&[
        (
            "Cargo.toml",
            "[workspace]\nmembers = [\"in/*\"]\nexclude = [\"out\"]\n",
        ),
        ("in/a/Cargo.toml", member),
        ("in/a/src/lib.rs", ONE),
        ("out/Cargo.toml", "[package]\nname = \"out\"\n[workspace]\n"),
        ("out/src/lib.rs", ONE),
        ("out/b/Cargo.toml", "[package]\nname = \"b\"\n"),
        ("out/b/src/lib.rs", ONE),
    ]);
    let found = list(&root);
    let dirs = |found: &FolderTests| -> Vec<(PathBuf, PathBuf)> {
        (found.packages.iter())
            .map(|p| (p.run_dir.clone(), p.base.clone()))
            .collect()
    };
    let out = root.join("out");
    assert_eq!(
        dirs(&found),
        [
            (out.clone(), out.clone()),
            (root.clone(), root.clone()),
            (out.clone(), out.clone()),
        ]
    );
    // Opened by itself, a member runs where it is.
    let inside = root.join("in/a");
    assert_eq!(dirs(&list(&inside)), [(inside.clone(), root.clone())]);
}

#[test]
fn ignored_files_are_left_out_and_unreadable_ones_counted() {
    let (_dir, root) = folder(&[
        ("Cargo.toml", "[workspace]\nmembers = [\"a\", \"b\"]\n"),
        (".gitignore", "old/\n"),
        ("a/Cargo.toml", "[package]\nname = \"same\"\n"),
        ("a/src/lib.rs", ONE),
        ("b/Cargo.toml", "[package]\nname = \"same\"\n"),
        ("b/src/lib.rs", "mod text;\n#[test]\nfn one() {}\n"),
        ("old/Cargo.toml", "[package]\nname = \"old\"\n"),
        ("old/src/lib.rs", ONE),
        ("bad/Cargo.toml", "[package\n"),
        // No ignore file names it here.
        ("node_modules/x/Cargo.toml", "[package]\nname = \"x\"\n"),
        ("node_modules/x/src/lib.rs", ONE),
    ]);
    std::fs::create_dir(root.join(".git")).unwrap();
    std::fs::write(root.join("b/src/text.rs"), [0xff, 0xfe, 0x00]).unwrap();
    let found = list(&root);
    assert_eq!(all(&found), ["same lib one:2", "same lib one:3"]);
    assert_eq!(found.unread, 2);
    let ids = found.tests_in(&Pick::Folder(root.as_path().into()));
    assert_eq!(&*ids[0].package, Path::new("a"));
    assert_eq!(&*ids[1].package, Path::new("b"));
    assert!(found.dirs().contains(&root.join("a/src")));
    assert!(!found.dirs().contains(&root.join("old")));
    assert!(!found.dirs().contains(&root.join("node_modules/x")));
}

#[test]
fn the_innermost_item_is_at_the_cursor() {
    let text = "mod tests {\n    mod a {\n        #[test]\n        fn one() {\n        }\n    }\n    #[test]\n    fn two() {}\n}\nfn other() {}\n";
    let (_dir, root) = folder(&[("Cargo.toml", API), ("src/lib.rs", text)]);
    let items = list(&root).items_of(&root.join("src/lib.rs"), text);
    let at = |line| at_line(&items, line).map(TestId::name);
    assert_eq!(at(5).as_deref(), Some("tests::a::one"));
    assert_eq!(at(3).as_deref(), Some("tests::a"));
    assert_eq!(at(8).as_deref(), Some("tests::two"));
    assert_eq!(at(9).as_deref(), Some("tests"));
    assert_eq!(at(10), None);
}

const VITEST: &str = r#"{ "name": "web", "devDependencies": { "vitest": "^3" } }"#;

#[test]
fn a_script_test_is_a_call_of_the_tool() {
    let text = r#"
import { describe, it, test, expect } from 'vitest'
const cast = <string>name
const found = /x/.test('not a test')
describe('total', () => {
  it('adds', () => { expect(1).toBe(1) })
  describe.only("with 'tax'", () => {
    test.concurrent('rounds\tup', async () => {
      it('not looked at', () => {})
    })
  })
  it.skip('waits', () => {})
  it.todo('later')
  it.each([1, 2])('sums %i of $name 100%%', (a) => {})
  it.for([1])('plain', () => {})
  it.skipIf(process.env.CI)('sometimes', () => {})
})
describe.skip('off', () => { it('too', () => {}) })
for (const x of [1]) {
  test(`made ${x}. it`, () => {})
}
test(name, () => {})
it.each`
  a | b
  ${1} | ${2}
`('of $a', () => {})
it()
"#;
    let (_dir, root) = folder(&[("package.json", VITEST), ("src/total.test.ts", text)]);
    let found = list(&root);
    let file = "web src/total.test.ts";
    assert_eq!(
        all(&found),
        [
            format!("{file} total › adds:6"),
            format!("{file} total › with 'tax' › rounds\tup:8"),
            format!("{file} total › waits:12 skipped"),
            format!("{file} total › later:13 skipped"),
            format!("{file} total › sums %i of $name 100%%:14"),
            format!("{file} total › plain:15"),
            format!("{file} total › sometimes:16"),
            format!("{file} off › too:18 skipped"),
            format!("{file} made ${{x}}. it:20"),
            format!("{file} name:22"),
            format!("{file} of $a:23"),
        ]
    );
    let of = |name: &str| {
        let mut found_pattern = None;
        found.each_test(|id, item| {
            if id.path.last().unwrap() == name {
                found_pattern = item.pattern.clone();
            }
        });
        found_pattern
    };
    assert_eq!(
        of("sums %i of $name 100%%").as_deref(),
        Some(r"sums (?:-?\d+|NaN) of .* 100%")
    );
    assert_eq!(of("made ${x}. it").as_deref(), Some(r"made .*\. it"));
    assert_eq!(of("plain").as_deref(), Some("plain"));
    assert_eq!(of("adds"), None);
    assert_eq!(found.packages[0].tool, Tool::Vitest);
}

#[test]
fn other_functions_of_that_name_are_not_tests() {
    let (_dir, root) = folder(&[
        ("package.json", VITEST),
        (
            "a.test.js",
            "function test(name) {}\ntest('no')\nit('yes', () => {})\n",
        ),
        (
            "b.spec.tsx",
            "import { test } from '@playwright/test'\ntest('no', () => {})\n",
        ),
        (
            "c.test.tsx",
            "it('shows', () => { render(<Total a={1} />) })\n",
        ),
        ("d.ts", "it('no', () => {})\n"),
        ("__tests__/e.js", "it('no', () => {})\n"),
    ]);
    assert_eq!(
        all(&list(&root)),
        ["web a.test.js yes:3", "web c.test.tsx shows:1"]
    );
}

#[test]
fn a_test_file_has_the_tool_of_its_package_or_of_one_above() {
    let plain = r#"{ "name": "plain" }"#;
    let one = "it('one', () => {})\n";
    let both = r#"{ "devDependencies": { "vitest": "3", "jest": "30" } }"#;
    let (_dir, root) = folder(&[
        ("package.json", VITEST),
        ("packages/a/package.json", plain),
        ("packages/a/a.test.js", one),
        (
            "packages/b/package.json",
            r#"{ "name": "b", "dependencies": { "jest": "30" } }"#,
        ),
        ("packages/b/__tests__/b.js", one),
        ("packages/c/package.json", both),
        ("packages/c/vitest.config.ts", ""),
        ("packages/c/c.test.js", one),
        ("packages/d/package.json", both),
        ("packages/d/d.test.js", one),
    ]);
    let found = list(&root);
    let packages: Vec<_> = (found.packages.iter())
        .map(|p| {
            let run_dir = p.run_dir.strip_prefix(&root).unwrap();
            (p.name.as_str(), p.tool, run_dir.to_str().unwrap())
        })
        .collect();
    assert_eq!(
        packages,
        [
            ("plain", Tool::Vitest, ""),
            ("b", Tool::Jest, "packages/b"),
            ("c", Tool::Vitest, "packages/c"),
            ("d", Tool::Jest, "packages/d"),
        ]
    );
    // Without either there is nothing.
    let (_dir, root) = folder(&[("package.json", plain), ("a.test.js", one)]);
    assert!(list(&root).is_empty());
}

#[test]
fn only_changed_files_are_parsed_again() {
    let (_dir, root) = folder(&[
        ("Cargo.toml", API),
        ("src/lib.rs", "mod a;\nmod b;\n"),
        ("src/a.rs", ONE),
        ("src/b.rs", ONE),
    ]);
    let before = list(&root);
    write(&root, "src/b.rs", "#[test]\nfn renamed() {}\n");
    write(&root, "tests/new/main.rs", ONE);
    let after = list_tests(&root, Some(&before), &AtomicBool::new(false));
    assert_eq!(
        all(&after),
        [
            "api lib a::one:2",
            "api lib b::renamed:2",
            "api test new one:2"
        ]
    );
    let same = |path: &str| {
        let path = Path::new(path);
        Arc::ptr_eq(&before.parsed[path].1, &after.parsed[path].1)
    };
    assert!(same("src/a.rs") && same("src/lib.rs") && !same("src/b.rs"));
    let mut changed: Vec<_> = after.changed_since(&before);
    changed.sort();
    let changed: Vec<_> = changed
        .iter()
        .map(|(path, at)| (path.clone(), at.is_some()))
        .collect();
    assert_eq!(
        changed,
        [
            (root.join("src/b.rs"), true),
            (root.join("tests/new/main.rs"), true)
        ]
    );

    std::fs::remove_file(root.join("src/a.rs")).unwrap();
    let last = list_tests(&root, Some(&after), &AtomicBool::new(false));
    assert_eq!(all(&last).len(), 2);
    assert_eq!(last.changed_since(&after), [(root.join("src/a.rs"), None)]);
}

#[test]
fn deep_files_do_not_end_the_program() {
    let deep = format!("{}1{}", "(".repeat(50_000), ")".repeat(50_000));
    let modules = format!("{}{}", "mod a {".repeat(5_000), "}".repeat(5_000));
    let (_dir, root) = folder(&[
        ("Cargo.toml", API),
        ("src/lib.rs", &modules),
        ("package.json", VITEST),
        ("a.test.js", &format!("x = {deep}\nit('one', () => {{}})\n")),
    ]);
    list(&root);
}

/// SC-005, in a release build:
/// `cargo test --release -p coris_project ten_thousand -- --ignored --nocapture`
#[test]
#[ignore = "measures a release build"]
fn ten_thousand() {
    let mut files = vec![("Cargo.toml".to_owned(), API.to_owned())];
    let mut lib = String::new();
    for module in 0..200 {
        lib.push_str(&format!("mod part_{module};\n"));
        let tests: String = (0..50)
            .map(|n| {
                let body =
                    "    let order = paid(1500);\n    assert_eq!(order.total(), 1500);\n".repeat(5);
                format!("    #[test]\n    fn does_this_{n}() {{\n{body}    }}\n")
            })
            .collect();
        files.push((
            format!("src/part_{module}.rs"),
            format!("fn code() {{}}\n#[cfg(test)]\nmod tests {{\n{tests}}}\n"),
        ));
    }
    files.push(("src/lib.rs".into(), lib));
    let files: Vec<_> = files
        .iter()
        .map(|(p, t)| (p.as_str(), t.as_str()))
        .collect();
    let (_dir, root) = folder(&files);
    let start = std::time::Instant::now();
    let found = list(&root);
    let listed = start.elapsed();
    let results = Results::default();
    let time = |filter: &Filter| {
        let start = std::time::Instant::now();
        let rows = rows(&found, "repo", &results, &HashSet::new(), filter);
        (start.elapsed(), rows)
    };
    let (all, shown) = time(&Filter::default());
    let filter = Filter {
        text: "this_7".into(),
        failed: false,
    };
    let (filtered, some) = time(&filter);
    println!("listed in {listed:?}, rows in {all:?}, filtered in {filtered:?}");
    assert_eq!(shown.tests, 10_000);
    assert!(some.rows.len() < shown.rows.len());
    if !cfg!(debug_assertions) {
        assert!(listed.as_secs_f32() < 2.0);
        assert!(all.as_millis() < 100 && filtered.as_millis() < 100);
    }
}
