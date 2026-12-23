//! SC-002 of `specs/071-terminal-links-find-split`: output of real programs
//! (`links/<program>.txt`) printed into a terminal, and every link in it
//! (`links/<program>.links`: `text => target`, in any order).

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use coris_terminal::{
    LinkTarget, Palette, Places, Point, Rgb, SpawnCommand, Terminal, TerminalSize, resolve,
};

/// Printed after the output: all of it is on the screen then.
const END: &str = "=end=";

fn terminal(file: &Path, rows: u16, cols: u16) -> Terminal {
    let palette = Palette {
        ansi: [Rgb::default(); 16],
        foreground: Rgb::default(),
        background: Rgb::default(),
        cursor: Rgb::default(),
        selection: Rgb::default(),
    };
    let command = SpawnCommand {
        program: Some("/bin/sh".into()),
        args: vec![
            "-c".into(),
            format!("cat \"$0\"; printf '{END}'; read x"),
            file.to_string_lossy().into_owned(),
        ],
        ..SpawnCommand::default()
    };
    let size = TerminalSize {
        rows,
        cols,
        ..TerminalSize::default()
    };
    Terminal::spawn(command, size, palette, Arc::new(|| {})).unwrap()
}

/// Every link in the output of `name`, run in `folder` of the workspace.
fn check(name: &str, folder: &str) {
    let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/links");
    let read = |end: &str| std::fs::read_to_string(samples.join(format!("{name}.{end}"))).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("work");
    let here = |text: &str| text.replace("{DIR}", &root.to_string_lossy());

    let expected: BTreeSet<(String, String)> = here(&read("links"))
        .lines()
        .map(|l| l.split_once(" => ").unwrap())
        .map(|(text, target)| (text.to_owned(), target.to_owned()))
        .collect();
    std::fs::create_dir_all(root.join(folder)).unwrap();
    for (_, target) in &expected {
        let file = Path::new(target.split(':').next().unwrap());
        if file != root && file.is_absolute() {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "").unwrap();
        }
    }
    let output = here(&read("txt"));
    let (_, output) = output.split_once('\n').unwrap();
    let file = dir.path().join("output");
    std::fs::write(&file, output).unwrap();
    let places = Places {
        now: Some(root.join(folder)),
        folders: vec![root.clone()],
        ..Places::default()
    };

    // Wide enough for every line, and so narrow that most of them wrap.
    for cols in [250, 40] {
        let rows = 200;
        let t = terminal(&file, rows, cols);
        let start = Instant::now();
        while !t.screen().text().contains(END) {
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut found = BTreeSet::new();
        for row in 0..i32::from(rows) {
            for col in 0..cols {
                let at = Point { row, col };
                let Some(link) = resolve(&t.link_candidates(at), &places) else {
                    continue;
                };
                assert!(link.candidate.spans.iter().any(|s| s.contains(at)));
                if let LinkTarget::Folder(path) = &link.target {
                    assert_eq!(path, &root, "{name}: a folder at {at:?}");
                }
                found.insert((link.candidate.text, link.target.label()));
            }
        }
        assert_eq!(found, expected, "{name} at {cols} columns");
    }
}

#[test]
fn cargo() {
    check("cargo", "");
}

#[test]
fn rustc() {
    check("rustc", "");
}

#[test]
fn tsc() {
    check("tsc", "");
}

#[test]
fn eslint() {
    check("eslint", "web");
    check("eslint-unix", "web");
}

#[test]
fn python() {
    check("python", "");
    check("pytest", "");
}

#[test]
fn go() {
    check("go-build", "");
    check("go-test", "gomod/store");
}

#[test]
fn gcc() {
    check("gcc", "");
}

#[test]
fn grep() {
    check("grep", "");
}

#[test]
fn git_diff() {
    check("git-diff", "");
}
