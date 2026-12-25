#![cfg(unix)]

use std::fs;
use std::os::unix::fs::symlink;

use tempfile::TempDir;

use super::*;
use crate::formatter::{Answer, decide, find_all};

/// Long enough for a busy machine; no test waits for it.
const LONG: Duration = Duration::from_secs(20);

fn put(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// A folder `web` with a formatter that is a shell script, and a `node`
/// that is the shell, so the script runs as it would on Node.js.
struct Project {
    dir: TempDir,
    formatter: Formatter,
}

impl Project {
    fn new(formatter: Formatter, version: &str, script: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let project = Self { dir, formatter };
        let config = match formatter {
            Formatter::Prettier => ".prettierrc",
            Formatter::Biome => "biome.json",
            Formatter::Oxfmt => ".oxfmtrc.json",
        };
        put(&project.web(), config, "{}");
        put(&project.web(), "src/a.ts", "");
        project.install("", version, script);
        fs::create_dir(project.dir.path().join("bin")).unwrap();
        symlink("/bin/sh", project.dir.path().join("bin/node")).unwrap();
        project
    }

    fn web(&self) -> PathBuf {
        fs::canonicalize(self.dir.path()).unwrap().join("web")
    }

    fn install(&self, at: &str, version: &str, script: &str) {
        let package = format!("{at}node_modules/{}", self.formatter.package());
        let bin = match self.formatter {
            Formatter::Prettier => r#""cli.js""#,
            Formatter::Biome => r#"{ "biome": "cli.js" }"#,
            Formatter::Oxfmt => r#"{ "oxfmt": "./cli.js" }"#,
        };
        let manifest = format!(r#"{{ "version": "{version}", "bin": {bin} }}"#);
        put(&self.web(), &format!("{package}/package.json"), &manifest);
        put(&self.web(), &format!("{package}/cli.js"), script);
    }

    fn env(&self) -> Vec<(OsString, OsString)> {
        let bin = self.dir.path().join("bin");
        let path = format!("{}:/usr/bin:/bin", bin.display());
        vec![
            ("PATH".into(), path.into()),
            ("FORCE_COLOR".into(), "1".into()),
        ]
    }

    fn job(&self, file: &str) -> Result<Job, String> {
        let target = Target::new(&self.web(), &self.web().join(file)).unwrap();
        let all = find_all(&self.web());
        let own: Vec<_> = all
            .iter()
            .filter(|c| c.formatter == self.formatter)
            .collect();
        let answer = own.into_iter().fold(None, |before, config| {
            Some(Answer::agree(before, config, &all))
        });
        let decision = decide(true, answer.as_ref(), &target.places(), &target.file);
        prepare(&target, &decision.run.unwrap())
    }

    fn run(&self, text: &str) -> Outcome {
        let job = self.job("src/a.ts").unwrap();
        job.run(text, &self.env(), LONG, &Stop::default())
    }
}

fn args(job: &Job) -> Vec<String> {
    let args = job.args().into_iter().skip(1);
    args.map(|a| a.into_string().unwrap()).collect()
}

#[test]
fn the_text_goes_in_and_the_result_comes_out() {
    let script = "tr a-z A-Z\necho \"$PWD $NO_COLOR ${FORCE_COLOR-none} $1 $3\"";
    let p = Project::new(Formatter::Prettier, "3.10.3", script);
    let web = p.web();
    let last = format!(
        "{} 1 none --ignore-unknown {}\n",
        web.display(),
        web.join("src/a.ts").display()
    );
    assert_eq!(p.run("one\n"), Outcome::Formatted(format!("ONE\n{last}")));
}

/// More than a pipe holds, in both directions at once.
#[test]
fn a_long_text_does_not_block() {
    let p = Project::new(Formatter::Prettier, "3", "cat; echo end");
    let text = "0123456789\n".repeat(100_000);
    assert_eq!(p.run(&text), Outcome::Formatted(format!("{text}end\n")));
}

#[test]
fn line_ends_and_a_byte_order_mark_are_left_to_coris() {
    let p = Project::new(
        Formatter::Prettier,
        "3",
        "cat >/dev/null; printf '\\357\\273\\277a\\r\\nb\\r\\n'",
    );
    assert_eq!(p.run("a \nb\n"), Outcome::Formatted("a\nb\n".into()));
    assert_eq!(p.run("a\nb\n"), Outcome::Unchanged);
}

#[test]
fn each_formatter_gets_its_arguments() {
    let prettier = Project::new(Formatter::Prettier, "3.1.0", "");
    let file = prettier.web().join("src/a.ts").display().to_string();
    let plain = ["--ignore-unknown", "--stdin-filepath", &file];
    assert_eq!(args(&prettier.job("src/a.ts").unwrap()), plain);

    let biome = Project::new(Formatter::Biome, "2.6.12", "");
    let file = biome.web().join("src/a.ts");
    let path = format!("--stdin-file-path={}", file.display());
    let wanted = ["format", "--colors=off", &path];
    assert_eq!(args(&biome.job("src/a.ts").unwrap()), wanted);

    let oxfmt = Project::new(Formatter::Oxfmt, "0.84.0", "");
    put(&oxfmt.web(), ".prettierignore", "x\n");
    let ignore = oxfmt.web().join(".prettierignore");
    let file = oxfmt.web().join("src/a.ts");
    let wanted = [
        format!("--ignore-path={}", ignore.display()),
        format!("--stdin-filepath={}", file.display()),
    ];
    assert_eq!(args(&oxfmt.job("src/a.ts").unwrap()), wanted);
}

/// The configuration is in a package, the rules are also above it.
#[test]
fn ignore_files_count_up_to_the_folder() {
    for (version, several) in [("3.10.3", true), ("2.8.8", false)] {
        let p = Project::new(Formatter::Prettier, version, "");
        put(&p.web(), "pkg/.prettierrc", "");
        put(&p.web(), "pkg/b.ts", "");
        put(&p.web(), "pkg/.gitignore", "x\n");
        put(&p.web(), ".prettierignore", "x\n");
        put(p.dir.path(), ".prettierignore", "above the folder\n");
        let job = p.job("pkg/b.ts").unwrap();
        assert_eq!(job.dir, p.web().join("pkg"));
        let mut wanted = vec![p.web().join(".prettierignore")];
        if several {
            wanted.insert(0, p.web().join("pkg/.gitignore"));
        }
        assert_eq!(job.ignore_files, wanted, "{version}");
    }
}

#[test]
fn oxfmt_is_not_started_for_a_file_git_ignores() {
    let p = Project::new(Formatter::Oxfmt, "0.84.0", "touch \"$PWD/ran\"; echo x");
    put(&p.web(), ".gitignore", "gen\n");
    put(&p.web(), "gen/a.ts", "");
    let job = p.job("gen/a.ts").unwrap();
    let outcome = job.run("a\n", &p.env(), LONG, &Stop::default());
    assert_eq!(outcome, Outcome::Unchanged);
    assert!(!p.web().join("ran").exists());
    assert_eq!(p.run("a\n"), Outcome::Formatted("x\n".into()));
    assert!(p.web().join("ran").exists());
}

#[test]
fn an_empty_text_starts_nothing() {
    let p = Project::new(Formatter::Prettier, "3", "touch \"$PWD/ran\"");
    assert_eq!(p.run(""), Outcome::Unchanged);
    assert_eq!(p.run("\n\n"), Outcome::Unchanged);
    assert!(!p.web().join("ran").exists());
}

#[test]
fn the_nearest_program_inside_the_folder_is_used() {
    let p = Project::new(Formatter::Prettier, "3.0.0", "");
    p.install("src/", "3.5.0", "");
    assert_eq!(p.job("src/a.ts").unwrap().program.version, "3.5.0");
    // One above the folder, and one on the PATH, do not count.
    fs::remove_dir_all(p.web().join("src/node_modules")).unwrap();
    fs::rename(
        p.web().join("node_modules"),
        p.dir.path().join("node_modules"),
    )
    .unwrap();
    symlink("/bin/sh", p.dir.path().join("bin/prettier")).unwrap();
    let missing = Err("Prettier is not installed in this project".to_owned());
    assert_eq!(p.job("src/a.ts"), missing);
}

#[test]
fn links_may_lead_inside_the_folder_only() {
    let p = Project::new(Formatter::Prettier, "3.0.0", "");
    let modules = p.web().join("node_modules");
    // As pnpm lays them out.
    fs::create_dir_all(modules.join(".pnpm")).unwrap();
    fs::rename(modules.join("prettier"), modules.join(".pnpm/prettier")).unwrap();
    symlink(".pnpm/prettier", modules.join("prettier")).unwrap();
    assert!(p.job("src/a.ts").is_ok());
    let outside = Err("Prettier is installed outside this folder".to_owned());
    // The package, then only its script.
    fs::rename(modules.join(".pnpm/prettier"), p.dir.path().join("store")).unwrap();
    fs::remove_file(modules.join("prettier")).unwrap();
    symlink(p.dir.path().join("store"), modules.join("prettier")).unwrap();
    assert_eq!(p.job("src/a.ts"), outside);
    fs::remove_file(modules.join("prettier")).unwrap();
    p.install("", "3.0.0", "");
    fs::remove_file(modules.join("prettier/cli.js")).unwrap();
    symlink(
        p.dir.path().join("store/cli.js"),
        modules.join("prettier/cli.js"),
    )
    .unwrap();
    assert_eq!(p.job("src/a.ts"), outside);
}

#[test]
fn without_node_the_reason_says_so() {
    let p = Project::new(Formatter::Biome, "2", "");
    let env = [("PATH".into(), p.dir.path().join("none").into())];
    let job = p.job("src/a.ts").unwrap();
    assert_eq!(
        job.run("a\n", &env, LONG, &Stop::default()),
        Outcome::Failed("Biome needs Node.js, which was not found".into())
    );
}

/// Whether the process that wrote its number to `file` still runs.
fn alive(file: &Path) -> bool {
    use nix::sys::signal::kill;
    use nix::unistd::Pid;
    let started = Instant::now();
    let pid: i32 = loop {
        let text = fs::read_to_string(file).unwrap_or_default();
        if let Ok(pid) = text.trim().parse() {
            break pid;
        }
        assert!(started.elapsed() < LONG, "it never started");
        std::thread::sleep(TICK);
    };
    // Its parent is gone: the system may take a moment to clear it away.
    for _ in 0..200 {
        if kill(Pid::from_raw(pid), None).is_err() {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}

#[test]
fn a_run_that_hangs_ends_in_time_with_what_it_started() {
    let script = "sleep 60 & echo $! > \"$PWD/child\"; wait";
    let p = Project::new(Formatter::Prettier, "3", script);
    let job = p.job("src/a.ts").unwrap();
    let started = Instant::now();
    let limit = Duration::from_millis(1000);
    let outcome = job.run("a\n", &p.env(), limit, &Stop::default());
    assert_eq!(
        outcome,
        Outcome::Failed("Prettier did not answer in time".into())
    );
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(!alive(&p.web().join("child")));
}

/// It answered, but left a process behind that does not hold the output.
#[test]
fn a_run_that_ends_leaves_nothing_behind() {
    let script = "sleep 60 >/dev/null 2>&1 & echo $! > \"$PWD/child\"; echo b";
    let p = Project::new(Formatter::Prettier, "3", script);
    assert_eq!(p.run("a\n"), Outcome::Formatted("b\n".into()));
    assert!(!alive(&p.web().join("child")));
}

#[test]
fn a_run_can_be_stopped() {
    let p = Project::new(
        Formatter::Prettier,
        "3",
        "echo $$ > \"$PWD/child\"; exec sleep 60",
    );
    let job = p.job("src/a.ts").unwrap();
    let stop = Stop::default();
    let (env, stopper, child) = (p.env(), stop.clone(), p.web().join("child"));
    let run = std::thread::spawn(move || job.run("a\n", &env, LONG, &stop));
    while !child.exists() {
        std::thread::sleep(TICK);
    }
    stopper.stop();
    assert_eq!(run.join().unwrap(), Outcome::Stopped);
    assert!(!alive(&child));
}

#[test]
fn output_without_end_is_not_taken() {
    let p = Project::new(Formatter::Prettier, "3", "head -c 30000000 /dev/zero");
    assert_eq!(
        p.run("a\n"),
        Outcome::Failed("Prettier printed too much".into())
    );
}

fn outcome(formatter: Formatter, version: &str, code: i32, out: &str, errors: &str) -> Outcome {
    let p = Project::new(formatter, version, "");
    let job = p.job("src/a.ts").unwrap();
    let errors = errors.replace("{file}", &job.file.to_string_lossy());
    job.outcome("a\n", Some(code), out.as_bytes(), errors.as_bytes())
}

fn failed(text: &str) -> Outcome {
    Outcome::Failed(text.into())
}

/// The table of research R3.
#[test]
fn outcomes_are_told_by_code_and_output() {
    use Formatter::*;
    let off = "The content was not formatted because the formatter is currently disabled.";
    for (formatter, version, code, out, errors, wanted) in [
        (
            Prettier,
            "3",
            0,
            "b\n",
            "",
            Outcome::Formatted("b\n".into()),
        ),
        (Prettier, "3", 0, "a\n", "", Outcome::Unchanged),
        (Prettier, "3", 0, "", "", Outcome::NotHandled),
        (Prettier, "3", 1, "", "", failed("Prettier failed")),
        (Biome, "2.6.12", 0, "a\n", "", Outcome::Unchanged),
        (Biome, "2.6.12", 1, "a\n", off, Outcome::NotHandled),
        (Biome, "2.6.12", 0, "", "", failed("Biome failed")),
        // A `.ts` file: turned off or ignored, nobody can tell.
        (Biome, "1.9.4", 1, "a\n", off, Outcome::Unchanged),
        (Oxfmt, "0.84.0", 0, "a\n", "", Outcome::Unchanged),
        (
            Oxfmt,
            "0.84.0",
            1,
            "",
            "Unsupported file type for stdin-filepath\n",
            Outcome::NotHandled,
        ),
        (Oxfmt, "0.84.0", 0, "", "", failed("oxfmt failed")),
    ] {
        let got = outcome(formatter, version, code, out, errors);
        assert_eq!(got, wanted, "{formatter:?} {version} {code} {out:?}");
    }
}

#[test]
fn biome_1_says_not_handled_for_a_kind_that_is_not_its_own() {
    let p = Project::new(Formatter::Biome, "1.9.4", "cat; exit 1");
    put(&p.web(), "a.sql", "");
    let job = p.job("a.sql").unwrap();
    let outcome = job.run("select 1\n", &p.env(), LONG, &Stop::default());
    assert_eq!(outcome, Outcome::NotHandled);
}

/// What the real programs print for broken code and configurations.
#[test]
fn the_reason_is_the_first_line_that_says_something() {
    use Formatter::*;
    let bad = "[error] {file}: SyntaxError: Unexpected token, expected \",\" (2:1)\n[error]   1 | const a={b:1\n";
    let config = "[error] Invalid configuration for file \"/w/a.js\":\n[error] YAML Error\n";
    let oxfmt =
        "\n  x Expected `}` but found `EOF`\n   ,-[{file}:2:1]\n 1 | const a={b:1\n   `----\n";
    let biome = "{file}:2:1 parse \u{2501}\u{2501}\n\n  \u{d7} expected `}` but instead the file ends\n  \n    1 \u{2502} const a={b:1\n";
    for (formatter, errors, wanted) in [
        (
            Prettier,
            bad,
            "Prettier: Unexpected token, expected \",\" (2:1)",
        ),
        (
            Prettier,
            config,
            "Prettier: Invalid configuration for file \"/w/a.js\":",
        ),
        (Oxfmt, oxfmt, "oxfmt: Expected `}` but found `EOF` (2:1)"),
        (
            Oxfmt,
            // From the folder it runs in.
            "\n  x Expected `,`\n   ,-[src/a.ts:12:15]\n",
            "oxfmt: Expected `,` (12:15)",
        ),
        (
            Oxfmt,
            "Failed to load configuration file.\nkey must be a string\n",
            "oxfmt: Failed to load configuration file.",
        ),
        (
            Biome,
            biome,
            "Biome: expected `}` but instead the file ends (2:1)",
        ),
        (Prettier, "[error] a\u{1b}\u{7}b\n", "Prettier: a  b"),
    ] {
        assert_eq!(outcome(formatter, "3", 2, "", errors), failed(wanted));
    }
    let long = "\u{e9}".repeat(500);
    let Outcome::Failed(reason) = outcome(Prettier, "3", 2, "", &long) else {
        panic!("not a failure");
    };
    assert_eq!(reason.chars().count(), "Prettier: ".len() + REASON_LIMIT);
}

#[test]
fn output_that_is_not_text_is_a_failure() {
    let p = Project::new(Formatter::Prettier, "3", "printf '\\377\\376'");
    assert_eq!(p.run("a\n"), failed("Prettier failed"));
}
