//! SC-003 of `specs/086-project-formatters`: a file formatted by Coris is
//! the same, byte for byte, as after the project's own command.
//!
//! Needs Node.js, npm and the network, so it is not part of the gates:
//! `cargo test -p coris_project --test formatters_real -- --ignored`

#![cfg(unix)]

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use coris_project::formatter::{Answer, Outcome, Stop, Target, decide, find_all, prepare};

fn write(root: &Path, rel: &str, text: &str) {
    let path = root.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

const FILES: [(&str, &str); 12] = [
    (
        "src/a.ts",
        "const  a = {b:1,c:'x'}\nexport function f( a,b ){return a+b}\n",
    ),
    ("src/b.jsx", "export const B=()=><p className='x'>đặt</p>\n"),
    ("src/done.js", "function a() {}\n"),
    ("src/c.css", ".a{color:red;margin:0}\n"),
    ("src/d.json", "{\"a\":1,\n\"b\":[1,2]}\n"),
    ("README.md", "# Title\n* one\n* two\n"),
    ("src/e.yaml", "a:   1\nb:\n    - x\n"),
    ("src/f.sql", "select  1\n"),
    ("src/broken.ts", "const a = {b:1\n"),
    ("pkg/src/g.ts", "const  g = 'pkg'\n"),
    ("dist/h.ts", "const  h = 'ignored'\n"),
    ("gen/i.ts", "const  i = 'ignored by git'\n"),
];

/// `package` with this configuration, checked against `own` run in the folder.
fn check(package: &str, configs: &[(&str, &str)], own: &[&str]) {
    let dir = tempfile::tempdir().unwrap();
    let web = std::fs::canonicalize(dir.path()).unwrap().join("web");
    write(&web, "package.json", "{ \"private\": true }\n");
    write(&web, ".gitignore", "node_modules\ngen\n");
    for (rel, text) in FILES.iter().chain(configs) {
        write(&web, rel, text);
    }
    let run = |program: &str, args: &[&str]| {
        Command::new(program)
            .args(args)
            .current_dir(&web)
            .output()
            .unwrap()
    };
    assert!(run("git", &["init", "-q"]).status.success());
    let install = ["install", "--no-audit", "--no-fund", package];
    let installed = run("npm", &install);
    assert!(
        installed.status.success(),
        "{}",
        String::from_utf8_lossy(&installed.stderr)
    );

    let all = find_all(&web);
    let answer = all
        .iter()
        .fold(None, |a, config| Some(Answer::agree(a, config, &all)));
    let env: Vec<(OsString, OsString)> = std::env::vars_os().collect();
    let mut ours: Vec<(PathBuf, String, Outcome)> = Vec::new();
    for (rel, text) in FILES {
        let file = web.join(rel);
        let target = Target::new(&web, &file).unwrap();
        let decision = decide(true, answer.as_ref(), &target.places(), &file);
        let job = prepare(&target, &decision.run.unwrap()).unwrap();
        let outcome = job.run(text, &env, Duration::from_secs(20), &Stop::default());
        let new = match &outcome {
            Outcome::Formatted(new) => new.clone(),
            _ => text.to_owned(),
        };
        ours.push((file, new, outcome));
    }
    let output = run(&format!("node_modules/.bin/{}", own[0]), &own[1..]);
    for (file, new, outcome) in &ours {
        let theirs = std::fs::read_to_string(file).unwrap();
        assert_eq!(
            *new,
            theirs,
            "{package}: {} {outcome:?} {output:?}",
            file.display()
        );
    }
    let of = |rel: &str| &ours.iter().find(|(f, ..)| f.ends_with(rel)).unwrap().2;
    assert!(matches!(of("src/a.ts"), Outcome::Formatted(_)));
    assert_eq!(*of("src/f.sql"), Outcome::NotHandled, "{package}");
    assert_eq!(*of("src/done.js"), Outcome::Unchanged, "{package}");
    for ignored in ["dist/h.ts", "gen/i.ts"] {
        assert_eq!(*of(ignored), Outcome::Unchanged, "{package} {ignored}");
    }
    let Outcome::Failed(reason) = of("src/broken.ts") else {
        panic!("{package}: {:?}", of("src/broken.ts"));
    };
    println!("{package}: {reason}");
    assert!(reason.contains("(2:1)"), "{reason}");
}

#[test]
#[ignore = "needs Node.js, npm and the network"]
fn prettier_formats_as_its_own_command() {
    let configs = [
        (".prettierrc", "{ \"semi\": false }\n"),
        (".prettierignore", "dist\n"),
        ("pkg/.prettierrc", "{ \"singleQuote\": true }\n"),
    ];
    check("prettier@3.10.3", &configs, &["prettier", "--write", "."]);
}

#[test]
#[ignore = "needs Node.js, npm and the network"]
fn biome_formats_as_its_own_command() {
    let root = r#"{
  "vcs": { "enabled": true, "clientKind": "git", "useIgnoreFile": true },
  "files": { "includes": ["**", "!dist"] },
  "formatter": { "indentStyle": "space" }
}
"#;
    let pkg = "{ \"root\": false, \"extends\": \"//\", \"javascript\": { \"formatter\": { \"quoteStyle\": \"single\" } } }\n";
    let configs = [("biome.json", root), ("pkg/biome.json", pkg)];
    check(
        "@biomejs/biome@2.6.12",
        &configs,
        &["biome", "format", "--write", "."],
    );
}

#[test]
#[ignore = "needs Node.js, npm and the network"]
fn oxfmt_formats_as_its_own_command() {
    let configs = [
        (".oxfmtrc.json", "{ \"semi\": false }\n"),
        (".prettierignore", "dist\n"),
        ("pkg/.oxfmtrc.json", "{ \"singleQuote\": true }\n"),
    ];
    check("oxfmt@0.84.0", &configs, &["oxfmt"]);
}
