# Research: Diagrams in Markdown (079)

Done on 2026-12-24. The libraries were built and run in a scratch project outside this repository, with the pinned
toolchain (1.100.1), on macOS (Apple silicon). The rest was read in this repository and in the sources of `gpui-kit` 0.13.

## R1. The library

**Decision**: `merman` 0.13.1, with default features off and `svg`, `layout-shoal`, `native-compact`, `parity-svg` and the six
`diagram-*` features of FR-002.

| | `merman` 0.13.1 | `mermaid-rs-renderer` 0.3.1 |
|---|---|---|
| 15 correct samples of the six kinds | 15 drawn; 10 looked at, boxes, lines and labels all there | 13; refuses `<<interface>>` in a class diagram and `->>+` in a sequence |
| 6 samples with a mistake | 6 refused, 5 with the line | Draws 5 of them as if they were right |
| 50 boxes, 100 lines | 53 to 57 ms with measured text (R3) | 1.1 s |
| Stops when asked | A deadline and limits on size | No |
| Colours | A theme of its own format, with roles | A theme |
| License | MIT or Apache-2.0; the EPL-2.0 layout is in features not used here | MIT |
| Upkeep | 40 releases since 2026-02, the last on 2026-12-19; its README says Zed uses it | 7 releases, the last on 2026-07-06 |
| Added to a download | See R2 | About 1.1 MB |

**Why**: the other one is smaller, but it draws wrong text as if it were right, which breaks US4, and refuses text that agents
write often. `merman` forbids `unsafe` in its main crates. `parity-svg` is needed: without it, 4 of the 15 samples are
refused (with `style`, `classDef`, `par` or a `<br/>`), and so is the dense flowchart of 50 boxes.

15 samples are not the 60 of SC-002. The set of 60 is written first (plan, Order of work), before any interface.

**Alternatives**: a JavaScript engine or a browser is ruled out by FR-003. A parser of our own is months of work for six kinds.

**Licenses of the 48 packages added to `Cargo.lock`** (checked 2026-12-24 with `cargo metadata`): 38 are MIT or Apache-2.0, 5
MIT, 1 Apache-2.0, 1 Apache-2.0 or BSL-1.0, and 3 MPL-2.0 (`cssparser`, `cssparser-macros`, `dtoa-short`). None is EPL-2.0.
MPL-2.0 covers its own files only: Coris may ship them unchanged, and their source is public on crates.io.

## R2. Size of the download (SC-005)

Measured as the growth of a small program that already has `resvg`, `serde_json` and `regex`, packed with gzip:

| Release settings | Growth |
|---|---|
| As Coris is built now (no LTO, symbols kept) | 9.0 MB |
| Symbols stripped | 8.4 MB |
| Stripped, `merman` for size (`opt-level = "s"`) | 7.4 MB |
| Stripped, thin LTO, one codegen unit | 8.0 MB |
| Stripped, fat LTO, one codegen unit, all for size (`"z"`) in both programs | 4.9 MB; the dense flowchart then takes 80 ms |

**Finding**: as Coris is built today, SC-005 fails. The download is 25.3 MB on macOS (Apple silicon) and 36.9 MB on Linux
(0.1.0-alpha.24).

**Measured on Coris itself** (2026-12-24, macOS, Apple silicon, 12 cores, whole builds from nothing, the program packed with
`gzip -9`):

| Coris | Packed | Growth | Build |
|---|---|---|---|
| As it was, without `merman` | 26.38 MB | | 2 min 11 s |
| With `merman`, release settings as they were | 35.93 MB | 9.55 MB | not measured whole |
| Symbols stripped, `merman` crates with `opt-level = "z"` | 30.48 MB | **4.10 MB** | 2 min 11 s |
| The same with fat LTO and one codegen unit | 26.98 MB | 0.60 MB | 5 min 24 s |

**Decision**: `strip = "symbols"` for Coris and `opt-level = "z"` for the `merman` crates only, so that the interface stays built for
speed. It meets SC-005 and builds as fast as before. Fat LTO saves 3.5 MB more, but a build takes 2.5 times as long, more than
the plan allows; it can be turned on later.

Part of this is paid by the symbols: Coris without `merman` would be 23.51 MB stripped. A panic in a release no longer names
the functions in a backtrace. The dense flowchart takes 34 ms with these settings. The app starts, and
`scripts/package-macos.sh` makes a zip of 30.27 MB. Linux was not measured.

## R3. Measuring text

**Finding**: `merman` guesses the width of text unless it is told. GPUI has `SvgRenderer::measure_text_width`, which measures with the
same fonts that draw the picture, also for Vietnamese, Chinese and emoji. It can be used off the UI thread.

**Decision**: `draw` takes a function that measures one line, and `coris_ui` gives it that one. Coris's core crates stay free of
GPUI. Widths are kept during one drawing: 50 boxes ask 850 times, and keeping the answers took the time from 345 to 55 ms.
The font family of the request must be used: class members are in the code font, and measured in the other one they ran over
their box.

## R4. What a diagram can reach

**Finding**: Mermaid's `A@{ img: "…" }` puts a picture in a box. With `merman`'s default output the address stays in the SVG, and `usvg`,
under GPUI's renderer, opens it when it is a path. In the trial a picture from `/tmp` appeared in the diagram. That breaks FR-003.

**Decision**: always `SvgPipeline::resvg_safe()`. It checks the whole SVG at the end and leaves only references inside the document
and pictures held in the text. In the trial the same picture was gone and its label stayed. A test holds a real picture's
path, so that a new version of the library cannot bring this back.

- Links stay in the SVG as `<a>`. In Coris the picture has no links. In a file saved by "Save as SVG…" they work, as the author
  wrote them.
- `themeCSS`, `url(https://…)` in a style, `<script>` in a label and `click A call f()`: drawn without them.
- Icons (`icon: "fa:user"`) are not in Coris and show as a question mark, with their label.

**Alternative**: the default output for plain diagrams is smaller and a little faster, but needs a cleaner of our own.

## R5. Limits, and never ending Coris

**Finding**: the deadline is only checked between steps. A label of 400,000 characters ran for 71 s under a deadline of 2 s.
With a source of at most 50,000 bytes and no measuring of texts over 512 bytes, the worst samples ended within 2.0 s.

**Decision**:
- `draw` refuses more than 50,000 bytes before parsing, and gives the library a deadline of 2 s and its `interactive` limits.
- It runs on a thread of its own with a stack of 8 MB, not on GPUI's executor, whose stacks are small: a stack that
  overflows ends the program and cannot be caught. 2,000 nested groups were refused by the limit of 256.
- `catch_unwind` around the call. No panic was seen in the trial. The release profile must keep `panic = "unwind"`.
- The interface waits 2.5 s at most. A thread that is still running then is left alone, and its answer is dropped. It counts
  as one of the two at work until it ends, so hostile texts cannot fill the machine.
- "Flowchart edge limit exceeded" arrives as a mistake in a line. It is turned into `TooLarge`.

## R6. Colours

**Decision**: `Look` becomes a theme document of `merman`, compiled once for each look. The roles of the theme cover boxes, borders, lines,
labels, notes and groups. A trial with Coris's colours gave the look of the board: dark boxes with a blue border, grey lines.

- Colours the author set on a part are kept, and the text on them turned black on yellow by itself. The theme named in the
  diagram is not used; its direction and spacing are.
- A look follows the theme in use, light or dark, so a new theme draws again.

**Finding**: the board draws a choice (a diamond) with a yellow border. The theme has no role for one shape, so it would be blue.
Changing the finished SVG for it would depend on the library's markup. **Decision**: blue, a deviation agreed on 2026-12-24.

## R7. Where the code is

**Decision**: `coris_project::diagram`, beside `media`. No new crate (constitution VI): one module with one user.
**Alternatives**: `coris_agent` knows messages but not files. A crate of its own would keep `cargo test -p coris_project` quicker, but
that alone is no reason under the constitution.

`blocks` needs to find code blocks in Markdown, as `coris_agent::plan` does with `markdown`. `coris_project` takes the same
crate, which is already built.

## R8. In the text component

**Decision**: a block parser and a block renderer (`MarkdownExtensions`) of the text component, in one function that
`agent_markdown`, `markdown_style`, `plan_card::safe` and `editor::markdown_preview` share.

- The parser takes a `Code` node whose language is Mermaid and whose text has its closing fence. An open one stays a code
  block (US1.2). It works in lists and quotes too.
- The node keeps its Markdown, so selecting and copying give the source (FR-008). A selection takes a diagram whole. Copy on
  the message, export and save read the text and need no change.
- The renderer has the window, so it can ask `Diagrams` for the picture. Rows of a chat are only rendered near the view, so
  only those are drawn. A preview renders all of its text; there the queue of R5 keeps the work small.
- `safe` has one shared value so that the text is not parsed again in each frame. The parser joins that value. The renderer
  differs by place, and the component takes a new renderer without parsing.
- The source is drawn as a code block by a text view of its own, without the parser.

**Not drawn**: messages of the user and output of tools do not go through these functions. Release notes, help texts of
language servers and the welcome text do not get the parser either.

## R9. Nothing jumps

**Decision**: when a picture arrives, the row is measured again (`remeasure_items`), which keeps the first visible row. A chat at
its end follows it (`FollowMode::Tail`), as today. When the diagram starts above the top of the view, the scroll place is moved by
the difference in height. The preview has a plain scroll area, where the same difference is added to its offset.
A window test covers a diagram above, across and below the top edge.

## R10. Drawing the picture

- The SVG is parsed and turned into pixels off the UI thread. Today `image_view` does both on it for SVG files. The dense
  sample is 2,681 × 2,983 px, too much for a frame.
- In the text: the natural size, at most the width of the column. In the tab: at the zoom, sharp up to 8,192 px, as
  `050` US3.5. While a sharper picture is made, the last one shows scaled.
- The tab uses `image_view::Picture`. Its zoom functions take a `DocId` today. They will take what holds the picture, a
  file or a diagram tab: the second concrete use.
- Copy as Image needs a PNG. The workspace has `image` with `png`, optional in `coris_ui` for screenshots; it becomes a
  normal dependency there. GPUI already builds that crate.

## R11. Reasons in words

The library's message starts with "Diagram parse error (<kind>): ", which is cut off. The rest is shown as it is, for example
"Unterminated edge label (missing link terminator)". Its hints ("Add a matching `}`") were wrong in one of the samples and are not shown.
The line comes from its byte position. The board's sentence, "“]” is missing", is a sample text.

For a kind that is not supported, the name is the first word of the diagram after front matter, settings and comments.
A text without a known first word reads "This diagram could not be drawn: it does not start with a kind of diagram".

## R12. Gantt and today

The line of today needs a clock. `draw` gives the library the system's time, once per drawing. The tests give a fixed one.
