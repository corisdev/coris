//! SC-004 of `079`: broken, huge and hostile texts neither end Coris, nor
//! hold it up, nor reach a file or the network.

use std::sync::Arc;
use std::time::{Duration, Instant};

use coris_project::diagram::{Cancel, Diagram, Look, Refusal, TextRun, draw};

fn attempt(source: &str) -> Result<Diagram, Refusal> {
    let look = Look {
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
    };
    let measure = Arc::new(|run: &TextRun| Some(run.text.chars().count() as f32 * run.size * 0.55));
    let start = Instant::now();
    let source = source.to_owned();
    // The stack Coris draws on.
    let result = std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(move || draw(&source, &look, measure, &Cancel::default()))
        .unwrap()
        .join()
        .expect("draw never panics");
    let time = start.elapsed();
    assert!(time < Duration::from_millis(2500), "{time:?}");
    if let Ok(diagram) = &result {
        assert_harmless(&diagram.svg);
    }
    result
}

/// Nothing in the picture runs or names something outside it, links aside.
fn assert_harmless(svg: &str) {
    let lower = svg.to_lowercase();
    for mark in [
        "<script",
        "<foreignobject",
        "@import",
        "<iframe",
        "onclick",
        "javascript:",
    ] {
        assert!(!lower.contains(mark), "{mark}: {svg}");
    }
    for (at, _) in lower.match_indices("url(") {
        let inside = lower[at + 4..].trim_start_matches(['"', '\'', ' ']);
        assert!(inside.starts_with('#'), "{}", &lower[at..][..40]);
    }
    for element in lower.split('<').skip(1) {
        let name = element.split([' ', '>', '/']).next().unwrap();
        if matches!(name, "image" | "use" | "feimage" | "style") {
            for address in ["http:", "https:", "file:", "href=\"/", "href=\"."] {
                let own = element.replace("http://www.w3.org", "");
                assert!(!own.contains(address), "{element}");
            }
        }
    }
}

#[test]
fn a_picture_named_in_a_text_is_not_opened() {
    let folder = tempfile::tempdir().unwrap();
    let picture = folder.path().join("secret.svg");
    std::fs::write(&picture, "<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();
    let path = picture.to_str().unwrap();
    for address in [
        path.to_owned(),
        format!("file://{path}"),
        "https://example.com/x.png".into(),
    ] {
        let source = format!(
            "flowchart LR\n  A@{{ img: \"{address}\", label: \"Pic\", w: 60, h: 60 }} --> B[Next]"
        );
        let svg = attempt(&source).unwrap().svg;
        assert!(
            !svg.contains("secret") && !svg.contains("example.com"),
            "{svg}"
        );
        assert!(svg.contains("Pic") && svg.contains("Next"), "{svg}");
    }
    for label in [
        format!("<img src='{path}'/>Next"),
        "<img src='https://example.com/y.png' onerror='x()'/>Next".into(),
    ] {
        let svg = attempt(&format!("flowchart LR\n  A[\"{label}\"] --> B"))
            .unwrap()
            .svg;
        assert!(!svg.contains("href=\"/") && svg.contains("Next"), "{svg}");
    }
}

#[test]
fn styles_scripts_and_calls_do_nothing() {
    for source in [
        "%%{init: {\"themeCSS\": \"@import url(https://example.com/a.css); .node{fill:url(https://example.com/z)}\"}}%%\nflowchart LR\n  A --> B",
        "%%{init: {\"fontFamily\": \"x;background:url(https://example.com)\"}}%%\nflowchart LR\n  A --> B",
        "%%{init: {\"themeVariables\": {\"primaryColor\": \"url(https://example.com/v)\"}}}%%\nflowchart LR\n  A --> B",
        "flowchart LR\n  A --> B\n  style A fill:url(https://example.com/q)",
        "flowchart LR\n  A --> B\n  classDef x fill:url(\"file:///etc/passwd\")\n  class A x",
        "flowchart LR\n  A[\"<script>alert(1)</script>\"] --> B",
        "flowchart LR\n  A --> B\n  click A call evil()\n  click B \"javascript:alert(1)\"",
        "sequenceDiagram\n  participant A\n  link A: Board @ javascript:alert(1)\n  A->>B: <iframe src=\"https://example.com\"></iframe>",
        "classDiagram\n  class A[\"</text><script>alert(1)</script>\"]\n  click A call evil() \"tip\"",
        "gantt\n  dateFormat YYYY-MM-DD\n  Task : t, 2026-01-05, 1d\n  click t call evil()",
        "---\ntitle: \"<script>alert(1)</script>\"\n---\nerDiagram\n  A ||--|| B : \"</text><image href='file:///etc/passwd'/>\"",
    ] {
        // Drawn without them, or refused; `attempt` looks at the picture.
        let _ = attempt(source);
    }
}

fn many(kind: &str, n: usize, line: impl Fn(usize) -> String) -> String {
    let lines: String = (0..n).map(|i| line(i) + "\n").collect();
    format!("{kind}\n{lines}")
}

#[test]
fn huge_labels_end_in_time() {
    for label in [
        "x".repeat(49_000),
        "xy z ".repeat(9_800),
        "ộ".repeat(16_000),
    ] {
        let _ = attempt(&format!("flowchart LR\n  A[\"{label}\"]"));
    }
    assert_eq!(
        attempt(&format!("flowchart LR\n  A[\"{}\"]", "x".repeat(400_000))),
        Err(Refusal::TooLarge)
    );
}

#[test]
fn many_parts_end_in_time() {
    let messages = many("sequenceDiagram", 2600, |i| {
        format!("  A{}->>B{}: m{i}", i % 60, i % 47)
    });
    assert_eq!(attempt(&messages), Err(Refusal::TooLarge));
    let classes = many("classDiagram", 2600, |i| {
        format!("  C{} --> D{}", i % 400, i * 31 % 397)
    });
    assert_eq!(attempt(&classes), Err(Refusal::TooLarge));
    for source in [
        many("flowchart LR", 499, |i| {
            format!("  n{} --> n{}", i * 13 % 200, i * 7919 % 200)
        }),
        many("classDiagram", 499, |i| {
            format!("  C{} --> D{}", i % 60, i * 31 % 97)
        }),
        many("stateDiagram-v2", 499, |i| {
            format!("  S{} --> S{}", i % 60, i * 31 % 97)
        }),
        many("erDiagram", 499, |i| {
            format!("  E{} ||--o{{ F{} : r", i % 60, i * 31 % 97)
        }),
        many("flowchart LR", 6000, |i| format!("  n{i}")),
        many("classDiagram", 5000, |i| format!("  class C{i}")),
        many("gantt\n  dateFormat YYYY-MM-DD", 2000, |i| {
            format!("  T{i} : 2026-01-05, 1d")
        }),
        many("sequenceDiagram", 5000, |i| format!("  actor A{i}")),
        "gantt\n  dateFormat YYYY-MM-DD\n  tickInterval 1millisecond\n  A : 0001-01-01, 9999-12-31"
            .into(),
    ] {
        let _ = attempt(&source);
    }
}

#[test]
fn deep_and_strange_texts_end_in_time() {
    let groups: String = (0..2000).map(|i| format!("subgraph s{i}\n")).collect();
    let deep = format!("flowchart LR\n{groups}A-->B\n{}", "end\n".repeat(2000));
    assert_eq!(attempt(&deep), Err(Refusal::TooLarge));
    let states: String = (0..2000).map(|i| format!("state s{i} {{\n")).collect();
    for source in [
        format!("stateDiagram-v2\n{states}A --> B\n{}", "}\n".repeat(2000)),
        format!("flowchart LR\n  A{}", "(".repeat(49_000)),
        format!("sequenceDiagram\n{}", "loop x\n".repeat(7000)),
        format!(
            "%%{{init: {}1{}}}%%\nflowchart LR\n  A",
            "{\"a\":".repeat(4000),
            "}".repeat(4000)
        ),
        format!("---\na: {}\n---\nflowchart LR\n  A", "[".repeat(40_000)),
        format!("classDiagram\n  class A~{}", "List~".repeat(9000)),
        "flowchart LR\n  A[\"\u{0}\u{1}\u{202e}\u{ffff}\u{feff}\"] --> B".into(),
        "flowchart LR\r\n  A --> B\r\n".into(),
        "\u{feff}flowchart LR\n  A --> B".into(),
        "flowchart".into(),
        "erDiagram\n\n\n".into(),
        "gantt".into(),
    ] {
        let _ = attempt(&source);
    }
}

/// Cut at every tenth byte, as a text that broke off.
fn cut(kind: &str) {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/diagrams");
    let mut tried = 0;
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if !path
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with(kind)
        {
            continue;
        }
        let text = std::fs::read_to_string(path).unwrap();
        let source = text.split("%%= from").next().unwrap();
        for end in (0..source.len()).step_by(10) {
            if let Some(part) = source.get(..end) {
                let _ = attempt(part);
                tried += 1;
            }
        }
    }
    assert!(tried > 50);
}

#[test]
fn cut_flowcharts() {
    cut("flowchart");
}

#[test]
fn cut_sequences() {
    cut("sequence");
}

#[test]
fn cut_classes() {
    cut("class");
}

#[test]
fn cut_states() {
    cut("state");
}

#[test]
fn cut_entities() {
    cut("er");
}

#[test]
fn cut_gantts() {
    cut("gantt");
}
