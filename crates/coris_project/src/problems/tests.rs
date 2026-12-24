use serde_json::json;

use super::*;

/// The folder `/work` of the recorded output, with the files it names.
struct Work(tempfile::TempDir);

impl Work {
    fn new(files: &[&str]) -> Self {
        let work = Self(tempfile::tempdir().unwrap());
        for file in files {
            let path = work.0.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        work
    }

    fn root(&self) -> &Path {
        self.0.path()
    }

    fn reader(&self, matchers: Vec<Matcher>, dir: &str) -> Reader {
        Reader::new(matchers, self.root(), &self.root().join(dir))
    }

    /// Every problem of `output`, as "S file line:column code message".
    fn read(&self, matchers: Vec<Matcher>, dir: &str, output: &str) -> Vec<String> {
        let output = output.replace("/work", &self.root().to_string_lossy());
        let mut reader = self.reader(matchers, dir);
        let mut updates = Vec::new();
        for chunk in output.as_bytes().chunks(7) {
            updates.extend(reader.feed(chunk));
        }
        updates.extend(reader.finish());
        self.listed(&updates)
    }

    /// The list after `updates`.
    fn listed(&self, updates: &[Update]) -> Vec<String> {
        let mut list: Vec<Problem> = Vec::new();
        for update in updates {
            match update {
                Update::Add(new) => list.extend(new.iter().cloned()),
                Update::Replace(all) => list = all.clone(),
                Update::More | Update::Ready => {}
            }
        }
        list.iter().map(|p| self.text(p)).collect()
    }

    fn text(&self, p: &Problem) -> String {
        let severity = match p.severity {
            Severity::Error => "E",
            Severity::Warning => "W",
            Severity::Information => "I",
        };
        let path = p.path.strip_prefix(self.root()).unwrap_or(&p.path);
        let column = p.column.unwrap_or(0);
        let code = p.code.as_deref().unwrap_or("-");
        let place = format!("{}:{}:{column}", path.display(), p.line);
        format!("{severity} {place} {code} {}", p.message)
    }
}

macro_rules! output {
    ($name:literal) => {
        include_str!(concat!("../../tests/output/", $name, ".txt"))
    };
}

fn named(value: serde_json::Value, root: &Path) -> Result<Vec<Matcher>, String> {
    Matcher::read(&value, root, root)
}

#[test]
fn each_tools_errors_are_found_without_a_named_matcher() {
    let work = Work::new(&[
        "rs/src/main.rs",
        "rs/src/pay.rs",
        "c/a.c",
        "c/b.c",
        "go/main.go",
        "es/a.mjs",
        "es/b.mjs",
        "ts/src/a.ts",
    ]);
    let read = |dir, output| work.read(Matcher::unnamed(), dir, output);
    assert_eq!(
        read("rs", output!("rust_err")),
        [
            "E rs/src/main.rs:5:20 E0425 cannot find value `y` in this scope",
            "E rs/src/main.rs:4:18 E0308 mismatched types",
        ]
    );
    let unused = "W rs/src/main.rs:3:9 - unused variable: `unused`";
    assert_eq!(read("rs", output!("rust_warn")), [unused]);
    // The panic of a failed test is no compiler's error.
    assert_eq!(read("rs", output!("rust_test")), [unused]);
    let short = read("rs", output!("rust_short"));
    assert_eq!(short.len(), 1);
    assert!(short[0].starts_with(unused), "{short:?}");
    assert_eq!(
        read("c", output!("clang")),
        [
            "E c/a.c:4:3 - use of undeclared identifier 'y'",
            "W c/a.c:5:18 - format specifies type 'char *' but the argument has type 'int' [-Wformat]",
            "E c/b.c:1:10 - 'nope.h' file not found",
        ]
    );
    let eslint = [
        "E es/a.mjs:1:7 no-unused-vars 'a' is assigned a value but never used",
        "W es/a.mjs:2:1 no-undef 'foo' is not defined",
        "E es/b.mjs:1:5 no-unused-vars 'b' is defined but never used",
    ];
    assert_eq!(read("es", output!("eslint")), eslint);
    // This form ends each message with a full stop.
    let compact = read("es", output!("eslint_compact"));
    assert_eq!(compact, eslint.map(|line| format!("{line}.")));
    let typescript = [
        "E ts/src/a.ts:1:14 2322 Type 'string' is not assignable to type 'number'.",
        "E ts/src/a.ts:2:1 2304 Cannot find name 'foo'.",
    ];
    assert_eq!(read("ts", output!("tsc")), typescript);
    assert_eq!(read("ts", output!("tsc_pretty")), typescript);
    assert_eq!(
        read("go", output!("go_err")),
        ["E go/main.go:8:2 - declared and not used: x"]
    );
    assert_eq!(
        read("go", output!("go_vet")),
        ["E go/main.go:8:14 - fmt.Printf format %d has arg \"a\" of wrong type string"]
    );
}

#[test]
fn other_programs_and_missing_files_give_none() {
    let work = Work::new(&["main.go", "src/main.rs", "a.c", "notes.txt"]);
    let read = |output: &str| work.read(Matcher::unnamed(), "", output);
    // What Go's own log prints, with the name of a file that is there.
    assert_eq!(read(output!("go_run")), [""; 0]);
    let text = "\
error: could not compile `demo` (bin \"demo\") due to 2 previous errors
warning: `demo` (bin \"demo\") generated 1 warning
error: this has no place
thread 'main' panicked at src/main.rs:2:5:
src/main.rs:2:5
notes.txt:1: a match of grep
notes.txt:1:2: a match with a column
2026-12-24 10:12:33: error: a log line
http://localhost:3000:12: error: x
other.c:4:3: error: a file that is not here
../outside.c:4:3: error: a file that is not here
  1:2  error  indented text with no file above  rule
";
    assert_eq!(read(text), [""; 0]);
}

#[test]
fn a_file_counts_inside_the_folder_or_among_dependencies() {
    let all = Work::new(&["app/crates/pay/src/a.rs", "other/b.c", "app/a.c"]);
    let home = Work::new(&[".cargo/registry/src/x-1.0.0/lib.rs"]);
    let root = all.root().join("app/crates/pay");
    let mut reader = Reader::new(Matcher::unnamed(), &root, &root);
    let dependency = home.root().join(".cargo/registry/src/x-1.0.0/lib.rs");
    let output = format!(
        "error: from the workspace's root\n --> crates/pay/src/a.rs:1:2\n\
         error: in a dependency\n --> {}:3:4\n\
         ../../../other/b.c:1:1: error: outside\n{}:1:1: error: outside\n../../a.c:1:1: error: above\n",
        dependency.display(),
        all.root().join("other/b.c").display(),
    );
    let [Update::Add(found)] = &reader.feed(output.as_bytes())[..] else {
        panic!("one update");
    };
    let paths: Vec<_> = found.iter().map(|p| p.path.clone()).collect();
    assert_eq!(paths, [root.join("src/a.rs"), dependency]);
}

#[test]
#[cfg(unix)]
fn a_folder_opened_through_a_link_keeps_its_name() {
    let work = Work::new(&["real/a.c"]);
    let link = work.root().join("link");
    std::os::unix::fs::symlink(work.root().join("real"), &link).unwrap();
    let real = std::fs::canonicalize(work.root().join("real/a.c")).unwrap();
    let mut reader = Reader::new(Matcher::unnamed(), &link, &link);
    let updates = reader.feed(format!("{}:1:1: error: x\n", real.display()).as_bytes());
    let [Update::Add(found)] = &updates[..] else {
        panic!("one update");
    };
    assert_eq!(found[0].path, link.join("a.c"));
}

#[test]
fn a_matcher_of_the_file_reads_its_own_form() {
    let work = Work::new(&["sub/a.txt", "a.txt"]);
    let matcher = json!({
        "owner": "own", "severity": "warning", "fileLocation": ["relative", "${workspaceFolder}/sub"],
        "pattern": { "regexp": "^(ERR|NOTE)? ?(.+)\\((\\d+)\\): (.*)$",
                     "severity": 1, "file": 2, "line": 3, "message": 4 }
    });
    let read = |value, output| work.read(named(value, work.root()).unwrap(), "", output);
    assert_eq!(
        read(
            matcher,
            "ERR a.txt(3): msg\na.txt(4): no word\nERR b.txt(3): gone\n"
        ),
        ["W sub/a.txt:3:0 - msg", "W sub/a.txt:4:0 - no word"]
    );
    // Only a full path counts.
    let absolute = json!({ "fileLocation": "absolute",
        "pattern": { "regexp": "^(.+):(\\d+):(\\d+): (.+)$", "message": 4 } });
    assert_eq!(
        read(absolute, "a.txt:1:2: no\n/work/a.txt:1:2: yes\n"),
        ["E a.txt:1:2 - yes"]
    );
    // A place in one group, and a problem of a whole file.
    let places = json!([
        { "pattern": { "regexp": "^(\\S+) @([\\d,]+) (.+)$", "file": 1, "location": 2, "message": 3 } },
        { "pattern": { "regexp": "^bad file (\\S+)$", "kind": "file" } }
    ]);
    let matchers = named(places, work.root()).unwrap();
    let mut reader = work.reader(matchers, "");
    let updates = reader.feed(b"a.txt @2,3,4,5 here\nbad file a.txt\n");
    let [Update::Add(found)] = &updates[..] else {
        panic!("one update");
    };
    assert_eq!(
        (found[0].line, found[0].column, found[0].end),
        (2, Some(3), Some((4, 5)))
    );
    assert_eq!(
        (found[1].line, found[1].message.as_str()),
        (1, "bad file a.txt")
    );
}

#[test]
fn several_lines_make_a_problem_and_the_last_may_repeat() {
    let work = Work::new(&["a.txt", "b.txt"]);
    let matcher = json!({ "pattern": [
        { "regexp": "^In (.+):$", "file": 1 },
        { "regexp": "^  (\\d+) (.+)$", "line": 1, "message": 2, "loop": true }
    ] });
    let matchers = named(matcher, work.root()).unwrap();
    assert_eq!(
        work.read(
            matchers,
            "",
            "  9 lost\nIn a.txt:\n  1 one\n  2 two\nIn b.txt:\n  3 three\n\n  4 lost\n"
        ),
        [
            "E a.txt:1:0 - one",
            "E a.txt:2:0 - two",
            "E b.txt:3:0 - three"
        ]
    );
}

#[test]
fn a_matcher_builds_on_a_built_in_one_and_an_empty_list_reads_nothing() {
    let work = Work::new(&["a.c", "src/main.rs"]);
    let warnings = json!({ "base": "$gcc", "severity": "info", "fileLocation": "absolute" });
    assert_eq!(
        work.read(
            named(warnings, work.root()).unwrap(),
            "",
            "a.c:1:2: error: no\n/work/a.c:1:2: error: yes\n"
        ),
        ["E a.c:1:2 - yes"]
    );
    // Only the named one reads: no Rust here.
    let output = "error: x\n --> src/main.rs:1:2\na.c:1: warning: y\n";
    assert_eq!(
        work.read(named(json!("$gcc"), work.root()).unwrap(), "", output),
        ["W a.c:1:0 - y"]
    );
    assert_eq!(
        work.read(
            named(json!(["$gcc", "$rustc"]), work.root()).unwrap(),
            "",
            output
        )
        .len(),
        2
    );
    assert!(named(json!([]), work.root()).unwrap().is_empty());
}

#[test]
fn every_built_in_name_reads() {
    for name in [
        "$rustc",
        "$rustc-watch",
        "$tsc",
        "$tsc-watch",
        "$eslint-compact",
        "$eslint-stylish",
        "$gcc",
        "$go",
    ] {
        let found = named(json!(name), Path::new("/w")).unwrap();
        assert_eq!(
            found.iter().any(Matcher::has_rounds),
            name.ends_with("-watch"),
            "{name}"
        );
    }
    assert!(!Matcher::unnamed().is_empty());
}

#[test]
fn what_cannot_be_used_is_refused_with_the_reason() {
    let refused = |value| named(value, Path::new("/w")).unwrap_err();
    let pattern = |regexp: &str| json!({ "pattern": { "regexp": regexp } });
    assert_eq!(
        refused(json!("$msCompile")),
        "Coris does not have the matcher \u{201c}$msCompile\u{201d}"
    );
    let look = refused(pattern("^(?=x)(.*):(\\d+)$"));
    assert!(look.contains("look-around"), "{look}");
    assert!(refused(pattern("(a)\\1")).contains("backreferences"));
    assert_eq!(
        refused(pattern("((a{1000}){1000}){1000}")),
        "a pattern cannot be used: it is too big"
    );
    assert!(refused(json!({ "pattern": { "regexp": "(.*)", "line": 4 } })).contains("no group 4"));
    assert!(refused(json!({ "owner": "x" })).contains("no pattern"));
    assert!(refused(json!({ "base": "$gcc", "fileLocation": ["search", {}] })).contains("search"));
    // A `[` in a class is a plain character in JavaScript.
    assert!(named(pattern("^([^[]+)\\[(\\d+)\\]$"), Path::new("/w")).is_ok());
    assert!(named(pattern("^([\\w-.]+):(\\d+)$"), Path::new("/w")).is_ok());
}

#[test]
fn a_new_round_replaces_the_one_before_when_it_ends() {
    let work = Work::new(&["src/a.ts"]);
    // As recorded: two errors, then the file is fixed.
    for matchers in [
        Matcher::unnamed(),
        named(json!("$tsc-watch"), work.root()).unwrap(),
    ] {
        let output = output!("tsc_watch");
        let second = output.find("File change detected").unwrap();
        let mut reader = work.reader(matchers, "");
        let first = reader.feed(&output.as_bytes()[..second]);
        assert_eq!(work.listed(&first).len(), 2);
        assert!(first.contains(&Update::Ready));
        let rest = reader.feed(&output.as_bytes()[second..]);
        assert_eq!(rest, [Update::Replace(Vec::new()), Update::Ready]);
    }

    let begin = "[10:00:00] File change detected. Starting incremental compilation...\n";
    let error = |n| format!("src/a.ts({n},1): error TS1: e{n}\n");
    let end = "[10:00:00] Found 2 errors. Watching for file changes.\n";
    let mut reader = work.reader(Matcher::unnamed(), "");
    let mut updates = reader.feed([begin, &error(1), &error(2), end].concat().as_bytes());
    // In the next round: a new one shows at once, and nothing goes yet.
    updates.extend(reader.feed([begin, &error(2), &error(3)].concat().as_bytes()));
    assert_eq!(work.listed(&updates).len(), 3);
    updates.extend(reader.feed(end.as_bytes()));
    assert_eq!(
        work.listed(&updates),
        ["E src/a.ts:2:1 1 e2", "E src/a.ts:3:1 1 e3"]
    );
}

#[test]
fn a_run_keeps_a_thousand_and_the_same_problem_once() {
    let work = Work::new(&["a.c"]);
    let mut reader = work.reader(Matcher::unnamed(), "");
    let mut text = "a.c:1:1: error: same\n".repeat(3);
    for n in 1..=MAX_PROBLEMS {
        text.push_str(&format!("a.c:{n}:2: error: e\n"));
    }
    let updates = reader.feed(text.as_bytes());
    assert_eq!(work.listed(&updates).len(), MAX_PROBLEMS);
    assert_eq!(updates.iter().filter(|u| **u == Update::More).count(), 1);
}

#[test]
fn a_gap_joins_nothing() {
    let work = Work::new(&["src/a.rs"]);
    let mut reader = work.reader(Matcher::unnamed(), "");
    assert!(reader.feed(b"error: one\n --> src/a.rs:1").is_empty());
    reader.gap();
    assert!(reader.feed(b":2\n --> src/a.rs:3:4\n").is_empty());
}
