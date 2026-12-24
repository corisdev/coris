//! Mermaid diagrams (`079`): a text drawn as an SVG, or the reason why not.
//!
//! The text may come from an agent or from a file of the project, and it is
//! drawn without asking, so drawing runs nothing of it, starts nothing and
//! opens neither a file nor a connection. `merman` is known only here; none
//! of its types leave this module.

mod blocks;

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use merman::model::runtime::RuntimePolicy;
use merman::model::semantic::SemanticDiagramModel as Model;
use merman::svg::{RenderResourcePolicy, SvgPipeline};
use merman::theme::{Appearance, ThemeCompiler, ThemeSelection};
use merman::{
    OperationControl, RenderError, RenderOutput, RenderRequest, Renderer, SvgEnvironment,
    SvgRequest, TerminalDiagnosticClass,
};
use serde_json::json;

pub use blocks::{Block, blocks, is_closed};

/// The longest text that is drawn; Mermaid's own limit is as many characters.
const MAX_SOURCE: usize = 50_000;
/// The most lines between boxes, Mermaid's own limit.
const MAX_LINES: usize = 500;
/// Drawing stops after this.
const MAX_TIME: Duration = Duration::from_secs(2);
/// Longer texts are not measured: one measuring cannot be stopped.
const MAX_MEASURED: usize = 512;

const NO_KIND: &str = "it does not start with a kind of diagram";
const NOT_READ: &str = "Coris could not read it";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Flowchart,
    Sequence,
    Class,
    State,
    EntityRelationship,
    Gantt,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::Flowchart => "Flowchart",
            Kind::Sequence => "Sequence diagram",
            Kind::Class => "Class diagram",
            Kind::State => "State diagram",
            Kind::EntityRelationship => "Entity relationship diagram",
            Kind::Gantt => "Gantt chart",
        }
    }

    fn from_word(word: &str) -> Option<Kind> {
        Some(match word {
            "flowchart" | "flowchart-elk" | "graph" => Kind::Flowchart,
            "sequenceDiagram" => Kind::Sequence,
            "classDiagram" | "classDiagram-v2" => Kind::Class,
            "stateDiagram" | "stateDiagram-v2" => Kind::State,
            "erDiagram" => Kind::EntityRelationship,
            "gantt" => Kind::Gantt,
            _ => return None,
        })
    }
}

/// What a picture takes from Coris. Colours are `0xRRGGBB`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Look {
    pub dark: bool,
    pub canvas: u32,
    pub surface: u32,
    pub text: u32,
    pub label: u32,
    pub border: u32,
    pub line: u32,
    pub guide: u32,
    pub note: u32,
    pub ui_font: String,
    pub mono_font: String,
    /// In pixels.
    pub text_size: u32,
}

/// One line of text in a font of the picture.
#[derive(Debug, Clone, Copy)]
pub struct TextRun<'a> {
    pub text: &'a str,
    /// A `font-family` list.
    pub font: &'a str,
    pub size: f32,
    pub weight: &'a str,
    pub italic: bool,
}

/// The width of a line, by the fonts that will draw it; `None` to estimate.
pub type Measure = Arc<dyn Fn(&TextRun) -> Option<f32> + Send + Sync>;

/// Stops a drawing from another thread.
#[derive(Debug, Clone, Default)]
pub struct Cancel(OperationControl);

impl Cancel {
    pub fn cancel(&self) {
        self.0.cancel();
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Diagram {
    pub kind: Kind,
    /// From the front matter or a `title` line; never blank.
    pub title: Option<String>,
    /// Safe to parse: no script, no HTML, no address of a file or the network
    /// but in the author's links.
    pub svg: String,
    /// Width and height at 100 %.
    pub size: (f32, f32),
}

impl Diagram {
    /// The title, else the kind.
    pub fn name(&self) -> &str {
        self.title.as_deref().unwrap_or(self.kind.label())
    }
}

/// Why a text is not drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// `line` counts from 1 in the text given to [`draw`].
    Mistake {
        line: Option<usize>,
        reason: String,
    },
    /// A kind of diagram Coris does not draw, as written.
    Unsupported(String),
    TooLarge,
}

impl Refusal {
    /// What the user reads under the source.
    pub fn text(&self) -> String {
        match self {
            Refusal::Mistake { .. } => {
                format!("This diagram could not be drawn: {}", self.mistake())
            }
            Refusal::Unsupported(kind) => format!("Coris does not draw {kind} diagrams yet"),
            Refusal::TooLarge => "This diagram is too large to draw".into(),
        }
    }

    /// Whether an agent could repair the text.
    pub fn can_ask(&self) -> bool {
        matches!(self, Refusal::Mistake { .. })
    }

    fn mistake(&self) -> String {
        match self {
            Refusal::Mistake {
                line: Some(line),
                reason,
            } => format!("line {line}, {reason}"),
            Refusal::Mistake { line: None, reason } => reason.clone(),
            _ => String::new(),
        }
    }

    /// The library, or what draws its picture, gave up without a reason.
    pub fn unread() -> Self {
        Refusal::Mistake {
            line: None,
            reason: NOT_READ.into(),
        }
    }
}

/// `source` as a Mermaid block of Markdown.
pub fn fenced(source: &str) -> String {
    // A fence longer than any run of backticks in the text.
    let longest = source
        .split(|c| c != '`')
        .map(str::len)
        .max()
        .unwrap_or_default();
    let fence = "`".repeat(longest.max(2) + 1);
    format!("{fence}mermaid\n{}\n{fence}", source.trim_end_matches('\n'))
}

/// The message that asks an agent to repair `source`.
pub fn fix_message(source: &str, refusal: &Refusal) -> String {
    format!(
        "This Mermaid diagram could not be drawn: {}. Please fix it.\n\n{}",
        refusal.mistake().trim_end_matches('.'),
        fenced(source),
    )
}

/// Whether a fence's language is Mermaid.
pub fn is_mermaid(language: &str) -> bool {
    language.eq_ignore_ascii_case("mermaid")
}

/// Whether a file holds one Mermaid diagram.
pub fn is_diagram_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("mmd") || is_mermaid(e))
}

/// Draws `source`. Blocks for up to 2 s, on a deep stack: call it on a thread
/// of its own, not on the UI's.
pub fn draw(
    source: &str,
    look: &Look,
    measure: Measure,
    cancel: &Cancel,
) -> Result<Diagram, Refusal> {
    let clock = RuntimePolicy::deterministic()
        .try_with_system_clock()
        .and_then(|policy| policy.clone().try_with_system_time_zone().or(Ok(policy)))
        .unwrap_or_default();
    draw_at(source, look, measure, cancel, clock)
}

/// [`draw`] with the clock that places today in a Gantt chart.
fn draw_at(
    source: &str,
    look: &Look,
    measure: Measure,
    cancel: &Cancel,
    clock: RuntimePolicy,
) -> Result<Diagram, Refusal> {
    if source.len() > MAX_SOURCE {
        return Err(Refusal::TooLarge);
    }
    let kind = kind_of(source)?;
    // The library may meet a text its author did not think of.
    catch_unwind(AssertUnwindSafe(|| {
        render(source, kind, look, measure, cancel, clock)
    }))
    .unwrap_or_else(|_| Err(Refusal::unread()))
}

/// The kind a text starts with, after front matter, settings and comments.
fn kind_of(source: &str) -> Result<Kind, Refusal> {
    let word = first_word(source);
    if let Some(kind) = Kind::from_word(word) {
        return Ok(kind);
    }
    let known = merman::diagram_header_facts()
        .iter()
        .any(|fact| fact.label.split_whitespace().next() == Some(word));
    Err(if known {
        Refusal::Unsupported(word.to_owned())
    } else {
        Refusal::Mistake {
            line: None,
            reason: NO_KIND.into(),
        }
    })
}

fn first_word(source: &str) -> &str {
    let mut rest = source.trim_start_matches('\u{feff}').trim_start();
    if let Some(after) = rest.strip_prefix("---")
        && let Some(end) = after.find("\n---")
    {
        rest = after[end + 4..].trim_start_matches('-');
    }
    loop {
        rest = rest.trim_start();
        rest = if rest.starts_with("%%{") {
            match rest.find("}%%") {
                Some(end) => &rest[end + 3..],
                None => return "",
            }
        } else if rest.starts_with("%%") {
            rest.split_once('\n').map_or("", |(_, next)| next)
        } else {
            break;
        };
    }
    rest.split(|c: char| c.is_whitespace() || matches!(c, ';' | ':' | '(' | '{'))
        .next()
        .unwrap_or_default()
}

fn render(
    source: &str,
    kind: Kind,
    look: &Look,
    measure: Measure,
    cancel: &Cancel,
    clock: RuntimePolicy,
) -> Result<Diagram, Refusal> {
    let control = cancel.0.child().with_deadline(MAX_TIME);
    let refuse = |error| refusal(source, error);
    let renderer = Renderer::new().with_runtime_policy(clock);

    let parsed = renderer
        .parse_semantic(source, control.child())
        .map_err(refuse)?
        .ok_or_else(Refusal::unread)?;
    let (own_title, lines) = match parsed.model() {
        Model::Flowchart(m) => (None, m.edges.len()),
        Model::Sequence(m) => (
            m.title.clone(),
            m.messages
                .iter()
                .filter(|m| m.from.is_some() && m.to.is_some())
                .count(),
        ),
        Model::Class(m) => (None, m.relations.len()),
        Model::State(m) => (None, m.relations.len()),
        Model::Er(m) => (None, m.relationships.len()),
        Model::Gantt(m) => (m.title.clone(), 0),
        _ => (None, 0),
    };
    if lines > MAX_LINES {
        return Err(Refusal::TooLarge);
    }
    let title = own_title
        .into_iter()
        .chain(parsed.metadata().title.clone())
        .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
        .find(|t| !t.is_empty());

    let environment = SvgEnvironment::deterministic()
        .with_resource_policy(RenderResourcePolicy::interactive())
        .with_line_width_measurer(kept(measure));
    let mut request = SvgRequest::default()
        .with_environment(environment)
        .with_native_theme(theme(look)?);
    // Any other output lets an address through, and the SVG parser under GPUI
    // opens the files an SVG names.
    request.pipeline = Some(SvgPipeline::resvg_safe());
    let output = renderer
        .render(RenderRequest::svg(source, control, request))
        .map_err(refuse)?;
    match output {
        RenderOutput::Svg(Some(svg)) => {
            let svg = svg.into_parts().0;
            let size = size_of(&svg).ok_or_else(Refusal::unread)?;
            Ok(Diagram {
                kind,
                title,
                svg,
                size,
            })
        }
        _ => Err(Refusal::unread()),
    }
}

/// The size of a picture, from its `viewBox`.
fn size_of(svg: &str) -> Option<(f32, f32)> {
    let (_, rest) = svg.split_once("viewBox=\"")?;
    let mut numbers = rest.split_once('"')?.0.split_whitespace().skip(2);
    let mut next = || numbers.next()?.parse().ok().filter(|n: &f32| *n > 0.);
    Some((next()?, next()?))
}

/// Keeps the widths of one drawing: the same text is measured many times.
fn kept(
    measure: Measure,
) -> impl Fn(&str, &merman::svg::TextStyle) -> Option<f64> + Send + Sync + 'static {
    type Key = (String, String, u64, String, bool);
    let widths: Mutex<HashMap<Key, Option<f64>>> = Mutex::default();
    move |text, style| {
        if text.len() > MAX_MEASURED {
            return None;
        }
        let run = TextRun {
            text,
            font: style.font_family.as_deref().unwrap_or("sans-serif"),
            size: style.font_size as f32,
            weight: style.font_weight.as_deref().unwrap_or("400"),
            italic: style.font_style.as_deref() == Some("italic"),
        };
        let key = (
            text.to_owned(),
            run.font.to_owned(),
            style.font_size.to_bits(),
            run.weight.to_owned(),
            run.italic,
        );
        let known = widths.lock().ok()?.get(&key).copied();
        known.unwrap_or_else(|| {
            let width = measure(&run).map(f64::from);
            if let Ok(mut widths) = widths.lock() {
                widths.insert(key, width);
            }
            width
        })
    }
}

/// A look as a theme document of the library. The theme a text names is not
/// used; colours it sets on single parts are.
fn theme(look: &Look) -> Result<ThemeSelection, Refusal> {
    let hex = |colour: u32| format!("#{colour:06x}");
    let (name, appearance) = if look.dark {
        ("dark", Appearance::Dark)
    } else {
        ("light", Appearance::Light)
    };
    let (surface, text) = (hex(look.surface), hex(look.text));
    let document = json!({
        "schema_version": 2,
        "typography": {
            "sans": [look.ui_font, "sans-serif"],
            "mono": [look.mono_font, "monospace"],
            "base_size_px": look.text_size,
        },
        "form": {"elevation": "flat", "radius": 5, "stroke_width": 1, "connector_width": 1.25},
        "appearances": {name: {
            "seed": {
                "canvas": hex(look.canvas),
                "surface": surface,
                "ink": text,
                "accent": hex(look.border),
                "callout": hex(look.note),
            },
            "roles": {
                "surface.node": surface,
                "surface.container": hex(look.canvas),
                "surface.callout": hex(look.note),
                "surface.emphasis": surface,
                "stroke.border": hex(look.border),
                "stroke.connector": hex(look.line),
                "stroke.guide": hex(look.guide),
                "text.primary": text,
                "text.title": text,
                "text.on_emphasis": text,
                "text.callout": text,
                "text.muted": hex(look.label),
            },
        }},
    });
    ThemeCompiler::new()
        .compile_json(document.to_string().as_bytes(), Some(appearance))
        .map(ThemeSelection::compiled)
        .map_err(|_| Refusal::unread())
}

fn refusal(source: &str, error: RenderError) -> Refusal {
    let diagnostic = match error {
        RenderError::Cancelled(_) | RenderError::ResourceLimitExceeded(_) => {
            return Refusal::TooLarge;
        }
        RenderError::Parse(diagnostic) => diagnostic,
        _ => return Refusal::unread(),
    };
    match diagnostic.class() {
        TerminalDiagnosticClass::Parse => {}
        TerminalDiagnosticClass::ResourceLimit | TerminalDiagnosticClass::Cancelled => {
            return Refusal::TooLarge;
        }
        _ => return Refusal::unread(),
    }
    let message = diagnostic.terminal_safe_message();
    if message.contains("edge limit exceeded") {
        return Refusal::TooLarge;
    }
    // "Diagram parse error (flowchart-v2): Unterminated …"
    let reason = match message.split_once("): ") {
        Some((start, reason)) if start.starts_with("Diagram parse error (") => reason,
        _ => &message,
    };
    let line = diagnostic
        .terminal_diagnostic_details()
        .span
        .and_then(|span| source.as_bytes().get(..span.start.min(source.len())))
        .map(|before| before.iter().filter(|b| **b == b'\n').count() + 1);
    Refusal::Mistake {
        line,
        reason: reason.trim().trim_end_matches('.').to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// Every character as wide, and wider in the code font.
    fn measure() -> Measure {
        Arc::new(|run| {
            let em = if run.font.contains("Mono") { 0.6 } else { 0.5 };
            Some(run.text.chars().count() as f32 * run.size * em)
        })
    }

    /// 2026-01-08.
    fn clock() -> RuntimePolicy {
        RuntimePolicy::deterministic().with_fixed_unix_millis(1_767_830_400_000)
    }

    fn try_draw(source: &str) -> Result<Diagram, Refusal> {
        draw_at(source, &look(), measure(), &Cancel::default(), clock())
    }

    fn drawn(source: &str) -> Diagram {
        try_draw(source).unwrap_or_else(|e| panic!("{source}\n{}", e.text()))
    }

    fn mistake(source: &str) -> (Option<usize>, String) {
        match try_draw(source) {
            Err(Refusal::Mistake { line, reason }) => (line, reason),
            other => panic!("{source}\n{other:?}"),
        }
    }

    #[test]
    fn each_kind_is_drawn() {
        for (source, kind) in [
            ("flowchart TD\n  A[First] --> B{Second}", Kind::Flowchart),
            ("graph LR; First-->Second;", Kind::Flowchart),
            ("sequenceDiagram\n  First->>Second: hi", Kind::Sequence),
            ("classDiagram\n  First <|-- Second", Kind::Class),
            ("stateDiagram-v2\n  First --> Second", Kind::State),
            (
                "erDiagram\n  First ||--o{ Second : has",
                Kind::EntityRelationship,
            ),
            (
                "gantt\n  dateFormat YYYY-MM-DD\n  First : a, 2026-01-05, 5d\n  Second : after a, 2d",
                Kind::Gantt,
            ),
        ] {
            let diagram = drawn(source);
            assert_eq!(diagram.kind, kind);
            assert_eq!(diagram.title, None);
            assert_eq!(diagram.name(), kind.label());
            assert!(diagram.svg.starts_with("<svg"));
            assert!(
                diagram.svg.contains("First") && diagram.svg.contains("Second"),
                "{source}"
            );
        }
    }

    #[test]
    fn a_title_comes_from_the_front_matter_or_its_line() {
        for source in [
            "---\ntitle: Refund rules\n---\nflowchart TD\n  A-->B",
            "sequenceDiagram\n  title Refund rules\n  A->>B: x",
            "gantt\n  title Refund  rules\n  dateFormat YYYY-MM-DD\n  A : 2026-01-05, 1d",
        ] {
            let diagram = drawn(source);
            assert_eq!(diagram.title.as_deref(), Some("Refund rules"), "{source}");
            assert_eq!(diagram.name(), "Refund rules");
        }
        let blank = drawn("---\ntitle: \"  \"\n---\nflowchart TD\n  A-->B");
        assert_eq!(blank.title, None);
    }

    #[test]
    fn colours_are_those_of_the_look() {
        let source = "flowchart TD\n  A --> B";
        let dark = drawn(source).svg.to_lowercase();
        assert!(
            dark.contains("#2c313a") && dark.contains("#61afef") && dark.contains("#9da5b4"),
            "{dark}"
        );
        let light = Look {
            dark: false,
            canvas: 0xf0f0f1,
            surface: 0xffffff,
            text: 0x101112,
            border: 0x4078f2,
            ..look()
        };
        let light = draw_at(source, &light, measure(), &Cancel::default(), clock()).unwrap();
        let light = light.svg.to_lowercase();
        assert!(light.contains("#4078f2") && light.contains("#101112"));
        assert!(!light.contains("#61afef"));
    }

    #[test]
    fn a_colour_of_the_author_is_kept_with_readable_text() {
        let source = "flowchart TD\n  A[Paid] --> B\n  style A fill:#ffee88";
        let svg = drawn(source).svg.to_lowercase();
        assert!(svg.contains("#ffee88"), "{svg}");
        // Light text on it could not be read.
        assert!(svg.contains("#000") || svg.contains("#1"), "{svg}");
    }

    #[test]
    fn settings_give_the_direction_but_not_the_theme() {
        let themed = drawn("%%{init: {\"theme\": \"forest\"}}%%\nflowchart TD\n  A --> B");
        assert_eq!(themed.size, drawn("flowchart TD\n  A --> B").size);
        assert!(themed.svg.to_lowercase().contains("#2c313a"));
        let (w, h) = drawn("flowchart LR\n  A --> B --> C --> D").size;
        assert!(w > h);
        let (w, h) = drawn("flowchart TD\n  A --> B --> C --> D").size;
        assert!(h > w);
        let far = "%%{init: {\"flowchart\": {\"rankSpacing\": 300}}}%%\nflowchart TD\n  A --> B";
        assert!(drawn(far).size.1 > themed.size.1 + 100.);
    }

    #[test]
    fn the_measured_width_sizes_the_boxes() {
        let source =
            "classDiagram\n  class Order {\n    +refund(amount, reason, currency) Result\n  }";
        let fonts = Arc::new(Mutex::new(Vec::new()));
        let seen = fonts.clone();
        let wide: Measure = Arc::new(move |run| {
            seen.lock().unwrap().push(run.font.to_owned());
            Some(run.text.chars().count() as f32 * 30.)
        });
        let wide = draw_at(source, &look(), wide, &Cancel::default(), clock()).unwrap();
        // The member has 41 characters.
        assert!(wide.size.0 > 41. * 30.);
        assert!(drawn(source).size.0 < 41. * 13.);
        assert!(!fonts.lock().unwrap().is_empty());
    }

    #[test]
    fn labels_in_any_script_and_line_breaks() {
        let svg = drawn(
            "flowchart TD\n  A[\"Yêu cầu hoàn tiền\"] --> B[\"退款请求\"]\n  B --> C[\"Done 🎉\"]\n  C --> D[\"up<br/>down\"]",
        )
        .svg;
        for label in ["Yêu cầu", "退款请求", "🎉", "up", "down"] {
            assert!(svg.contains(label), "{label}");
        }
        assert!(!svg.contains("br/"));
    }

    #[test]
    fn the_same_text_gives_the_same_picture() {
        let source = "gantt\n  dateFormat YYYY-MM-DD\n  A : 2026-01-05, 9d\n  B : 3d";
        assert_eq!(drawn(source), drawn(source));
    }

    #[test]
    fn a_mistake_has_its_line_and_the_words_of_the_library() {
        let (line, reason) =
            mistake("flowchart TD\n  A[Refund] --> B\n  B --yes-> C[Call provider");
        assert_eq!(line, Some(3), "{reason}");
        assert!(
            !reason.contains("parse error") && !reason.is_empty(),
            "{reason}"
        );
        // Front matter counts: the line is the one of the block.
        let (line, _) = mistake("---\ntitle: x\n---\nflowchart TD\n  A[ --> B");
        assert_eq!(line, Some(5));
        let refusal = Refusal::Mistake {
            line: Some(3),
            reason: "no end".into(),
        };
        assert_eq!(
            refusal.text(),
            "This diagram could not be drawn: line 3, no end"
        );
        let refusal = Refusal::unread();
        assert_eq!(
            refusal.text(),
            "This diagram could not be drawn: Coris could not read it"
        );
        assert!(refusal.can_ask());
    }

    #[test]
    fn other_kinds_are_named_as_written() {
        for (source, word) in [
            ("mindmap\n  root((Refunds))", "mindmap"),
            (
                "---\ntitle: x\n---\n%% a note\n%%{init: {}}%%\n\n  mindmap\n  a",
                "mindmap",
            ),
            ("pie title Pets\n  \"Dogs\" : 3", "pie"),
            ("gitGraph\n  commit", "gitGraph"),
            ("gitGraph:\n  commit", "gitGraph"),
            ("journey\n  title x", "journey"),
            ("timeline\n  title x", "timeline"),
            ("xychart-beta\n  title x", "xychart-beta"),
        ] {
            let refusal = try_draw(source).unwrap_err();
            assert_eq!(refusal, Refusal::Unsupported(word.into()), "{source}");
            assert!(!refusal.can_ask());
        }
        assert_eq!(
            Refusal::Unsupported("mindmap".into()).text(),
            "Coris does not draw mindmap diagrams yet"
        );
        for source in [
            "hello there",
            "",
            "  \n",
            "%% only a comment",
            "---\ntitle: x\n---\n",
        ] {
            assert_eq!(mistake(source), (None, NO_KIND.into()), "{source:?}");
        }
    }

    fn lines(kind: &str, line: impl Fn(usize) -> String, n: usize) -> String {
        let lines: Vec<_> = (0..n).map(line).collect();
        format!("{kind}\n{}", lines.join("\n"))
    }

    #[test]
    fn past_a_limit_a_text_is_too_large() {
        let long = |n: usize| {
            let start = "flowchart TD\n  A --> B\n%% ";
            format!("{start}{}", "x".repeat(n - start.len()))
        };
        assert!(try_draw(&long(MAX_SOURCE)).is_ok());
        assert_eq!(try_draw(&long(MAX_SOURCE + 1)), Err(Refusal::TooLarge));
        assert_eq!(
            Refusal::TooLarge.text(),
            "This diagram is too large to draw"
        );
        assert!(!Refusal::TooLarge.can_ask());
        let flow = |n| {
            lines(
                "flowchart LR",
                |i| format!("  a{} --> b{}", i % 9, i % 7),
                n,
            )
        };
        let class = |n| {
            lines(
                "classDiagram",
                |i| format!("  A{} --> B{}", i % 9, i % 7),
                n,
            )
        };
        let sequence = |n| lines("sequenceDiagram", |_| "  A->>B: x".into(), n);
        assert_eq!(try_draw(&flow(501)), Err(Refusal::TooLarge));
        assert_eq!(try_draw(&class(501)), Err(Refusal::TooLarge));
        assert_eq!(try_draw(&sequence(501)), Err(Refusal::TooLarge));
        assert!(try_draw(&sequence(500)).is_ok());
        let nested = |n: usize| {
            format!(
                "flowchart LR\n{}A-->B\n{}",
                (0..n)
                    .map(|i| format!("subgraph s{i}\n"))
                    .collect::<String>(),
                "end\n".repeat(n)
            )
        };
        assert_eq!(try_draw(&nested(2000)), Err(Refusal::TooLarge));
    }

    #[test]
    fn a_long_text_is_not_measured() {
        let measure: Measure = Arc::new(|run| {
            assert!(run.text.len() <= MAX_MEASURED);
            None
        });
        let source = format!("flowchart TD\n  A[\"{}\"]", "x".repeat(4000));
        assert!(draw_at(&source, &look(), measure, &Cancel::default(), clock()).is_ok());
    }

    #[test]
    fn a_cancelled_drawing_ends() {
        let cancel = Cancel::default();
        cancel.cancel();
        let result = draw_at(
            "flowchart TD\n  A-->B",
            &look(),
            measure(),
            &cancel,
            clock(),
        );
        assert_eq!(result, Err(Refusal::TooLarge));
    }

    #[test]
    fn a_panic_is_a_text_not_read() {
        let measure: Measure = Arc::new(|_| panic!("measuring"));
        let result = draw_at(
            "flowchart TD\n  A-->B",
            &look(),
            measure,
            &Cancel::default(),
            clock(),
        );
        assert_eq!(result, Err(Refusal::unread()));
    }

    #[test]
    fn the_message_to_an_agent_holds_the_reason_and_the_text() {
        let refusal = Refusal::Mistake {
            line: Some(3),
            reason: "no end".into(),
        };
        assert_eq!(
            fix_message("flowchart TD\n  A[\n", &refusal),
            "This Mermaid diagram could not be drawn: line 3, no end. Please fix it.\n\n```mermaid\nflowchart TD\n  A[\n```"
        );
        let ticks = fix_message("flowchart TD\n  A[\"```` x\"]", &refusal);
        assert!(ticks.contains("\n`````mermaid\n") && ticks.ends_with("\n`````"));
    }

    #[test]
    fn languages_and_files_of_mermaid() {
        assert!(is_mermaid("mermaid") && is_mermaid("Mermaid"));
        assert!(!is_mermaid("mermaidjs") && !is_mermaid(""));
        for (file, is) in [
            ("a.mmd", true),
            ("a.MMD", true),
            ("dir/a.mermaid", true),
            ("a.md", false),
            ("mmd", false),
        ] {
            assert_eq!(is_diagram_file(Path::new(file)), is, "{file}");
        }
    }
}
