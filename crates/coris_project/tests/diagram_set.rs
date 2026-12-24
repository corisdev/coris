//! SC-002 of `079`: of sixty diagrams, ten of each kind, at least 57 are
//! drawn with every box, line and label; the others are refused.
//!
//! What each must have stands in the `%%=` lines at its end, counted by hand
//! from its text. A box is a node, a participant, a class, a state (starts,
//! ends, forks and choices too), an entity or a task; groups are not counted.
//! A line is a link, a message, a relation or a transition.

use std::path::Path;
use std::sync::Arc;

use coris_project::diagram::{Cancel, Look, TextRun, draw};

fn look() -> Look {
    Look {
        dark: true,
        canvas: 0x1d1f23,
        surface: 0x2c313a,
        text: 0xd7dae0,
        label: 0xabb2bf,
        border: 0x61afef,
        line: 0x9da5b4,
        guide: 0x495162,
        note: 0x3b372d,
        ui_font: "Inter".into(),
        mono_font: "JetBrains Mono".into(),
        text_size: 13,
    }
}

struct Expected {
    labels: Vec<String>,
    boxes: usize,
    lines: usize,
}

/// The diagram and what it must have.
fn read(path: &Path) -> (String, Expected) {
    let text = std::fs::read_to_string(path).unwrap();
    let (source, notes) = text.split_once("%%= from: ").unwrap();
    let note = |name: &str| {
        let start = format!("%%= {name}: ");
        let line = notes.lines().find_map(|l| l.strip_prefix(&start));
        line.unwrap_or_else(|| panic!("{}: no {name}", path.display()))
    };
    let expected = Expected {
        labels: note("labels").split('|').map(str::to_owned).collect(),
        boxes: note("boxes").parse().unwrap(),
        lines: note("lines").parse().unwrap(),
    };
    (source.to_owned(), expected)
}

/// The `class` of each element.
fn classes(svg: &str) -> impl Iterator<Item = Vec<&str>> {
    svg.split(" class=\"")
        .skip(1)
        .filter_map(|rest| rest.split_once('"'))
        .map(|(names, _)| names.split_whitespace().collect())
}

/// The boxes and lines of a picture, by the marks of each kind.
fn count(kind: &str, svg: &str) -> (usize, usize) {
    let having = |name: &'static str, not: &'static str| {
        classes(svg)
            .filter(|c| c.contains(&name) && !c.contains(&not))
            .count()
    };
    match kind {
        "flowchart" => (
            having("node", "-"),
            having("flowchart-link", "edge-thickness-invisible"),
        ),
        "sequence" => (
            having("actor-top", "-"),
            having("messageLine0", "-") + having("messageLine1", "-"),
        ),
        "class" => (having("node", "-"), having("relation", "-")),
        "state" => (
            having("node", "statediagram-note"),
            having("transition", "note-edge"),
        ),
        "er" => (having("node", "-"), having("relationshipLine", "-")),
        "gantt" => (having("task", "-"), 0),
        _ => panic!("{kind}"),
    }
}

/// The words shown, without spaces: a line may be broken anywhere.
fn words(svg: &str) -> String {
    let mut out = String::new();
    let mut hidden = false;
    for part in svg.split('<').skip(1) {
        let (tag, text) = part.split_once('>').unwrap_or((part, ""));
        let name = tag.split_whitespace().next().unwrap_or_default();
        match name.trim_start_matches('/') {
            "style" | "title" | "desc" => hidden = !name.starts_with('/'),
            _ if !hidden => out.push_str(text),
            _ => {}
        }
    }
    let out = out
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&amp;", "&");
    unspaced(&out)
}

fn unspaced(text: &str) -> String {
    text.split_whitespace().collect()
}

#[test]
fn sixty_diagrams() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/diagrams");
    let mut files: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    files.sort();
    let mut refused = Vec::new();
    let mut wrong = Vec::new();
    for path in &files {
        let name = path.file_stem().unwrap().to_str().unwrap();
        let (kind, _) = name.split_once('-').unwrap();
        let (source, expected) = read(path);
        let measure = Arc::new(|run: &TextRun| {
            let em = if run.font.contains("Mono") { 0.6 } else { 0.55 };
            Some(run.text.chars().count() as f32 * run.size * em)
        });
        let svg = match draw(&source, &look(), measure, &Cancel::default()) {
            Ok(diagram) => diagram.svg,
            Err(refusal) => {
                refused.push(format!("{name}: {}", refusal.text()));
                continue;
            }
        };
        let found = count(kind, &svg);
        if found != (expected.boxes, expected.lines) {
            wrong.push(format!(
                "{name}: {found:?} boxes and lines, not {:?}",
                (expected.boxes, expected.lines)
            ));
        }
        let words = words(&svg);
        for label in &expected.labels {
            if !words.contains(&unspaced(label)) {
                wrong.push(format!("{name}: no \"{label}\""));
            }
        }
    }
    println!("refused: {refused:#?}");
    assert_eq!(files.len(), 60);
    assert!(refused.len() <= 3, "{refused:#?}");
    // One that is drawn must be whole: what is missing would not be seen.
    assert!(wrong.is_empty(), "{wrong:#?}");
}
