# Contract: core API of diagrams

What `coris_ui` calls. Types are in [../data-model.md](../data-model.md). Signatures are a guide. No type of `merman`
appears in any of them; a test in `crates/coris_project/tests/boundary.rs` reads the public API for it.

```rust
// coris_project::diagram

/// Whether a fence's language, or a file's extension, is Mermaid: "mermaid" (any case);
/// "mmd" and "mermaid" for files.
pub fn is_mermaid(language: &str) -> bool;
pub fn is_diagram_file(path: &Path) -> bool;

/// Whether a fenced block, as written with its fences, has its closing one.
pub fn is_closed(block: &str) -> bool;

/// The Mermaid blocks of a Markdown text, in order.
pub fn blocks(markdown: &str) -> Vec<Block>;

/// The width of one line of text in the fonts of the picture.
pub struct TextRun<'a> { pub text: &'a str, pub font: &'a str, pub size: f32, pub weight: &'a str, pub italic: bool }
pub type Measure = Arc<dyn Fn(&TextRun) -> Option<f32> + Send + Sync>;

/// Draws `source`. Blocks for up to 2 s: call it off the UI thread.
pub fn draw(source: &str, look: &Look, measure: Measure, cancel: &Cancel) -> Result<Diagram, Refusal>;

/// What the user reads under the source, and what goes to the message box.
impl Refusal { pub fn text(&self) -> String; pub fn can_ask(&self) -> bool; }
pub fn fix_message(source: &str, refusal: &Refusal) -> String;

/// `source` as a fenced block, for text that has no fences of its own.
pub fn fenced(source: &str) -> String;
```

## Promises of `draw`

| Promise | Test |
|---|---|
| Never panics, for any text | A corpus of broken and hostile texts, and each valid sample cut at every tenth byte |
| Returns within 2 s, plus the time of one measured text | 50,000 bytes in one label; 2,600 messages; 2,600 classes |
| The SVG has no `<script`, `<foreignObject`, `<image` with an address, `@import`, or `url(` other than `url(#…)` | Texts with `img:`, `themeCSS`, `style … fill:url(…)`, `<img>` and `click` |
| Opens no file and no connection | `img:` with the path of a real picture: the drawn picture does not hold it |
| The same text and look give the same SVG | Drawn twice |
| Every label is in the SVG | The 60 samples of SC-002 |

`img:` with a real path matters: the SVG parser under GPUI opens the files an SVG names (research R4).
