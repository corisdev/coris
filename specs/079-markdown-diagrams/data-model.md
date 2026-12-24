# Data model: Diagrams in Markdown (079)

Nothing here is saved. A diagram is always drawn again from its text.

## `coris_project::diagram` (no GPUI)

### Kind

`Flowchart`, `Sequence`, `Class`, `State`, `EntityRelationship`, `Gantt`. `label()` gives the words for the tab, the status
bar and screen readers: "Flowchart", "Sequence diagram", "Class diagram", "State diagram", "Entity relationship diagram",
"Gantt chart".

### Look

What a picture takes from Coris (FR-009). Colours are `0xRRGGBB`, as in `theme.rs`.

| Field | Token |
|---|---|
| `dark` | from the brightness of `SUNKEN` in the theme in use |
| `canvas` | `SUNKEN` |
| `surface` | `ELEVATED` |
| `text`, `label` | `FOREGROUND_BRIGHT`, `FOREGROUND` |
| `border` | `PRIMARY` |
| `line` | `MUTED` |
| `guide` | `BORDER_STRONG` |
| `note` | `WARNING_TINT` |
| `ui_font`, `mono_font`, `text_size` | `Fonts`, 13 px |

### Diagram

| Field | Type | Rule |
|---|---|---|
| `kind` | `Kind` | |
| `title` | `Option<String>` | From the front matter or a `title` line; never blank |
| `svg` | `String` | Safe to parse: no script, no HTML, no address of a file or of the network |
| `size` | `(f32, f32)` | The natural width and height, in pixels |

`name()` is the title, else the kind's label.

### Refusal

| Case | Holds | Text under the source |
|---|---|---|
| `Mistake` | `line: Option<usize>` (from 1, in the block), `reason: String` | This diagram could not be drawn: line 3, <reason> |
| `Unsupported` | the kind as written | Coris does not draw <kind> diagrams yet |
| `TooLarge` | | This diagram is too large to draw |

Without a line, "line 3, " is left out. A panic or an error inside the library is a `Mistake` without a line, with the
reason "Coris could not read it".

### Limits

| Limit | Value | Past it |
|---|---|---|
| Source | 50,000 bytes (Mermaid's own `maxTextSize` is 50,000 characters) | `TooLarge`, nothing is parsed |
| Time | 2 s from the start of drawing | `TooLarge` |
| Lines between boxes | 500 (Mermaid's `maxEdges`) | `TooLarge` |
| Nesting, elements, size of the SVG | the library's `interactive` profile | `TooLarge` |
| One text measured | 512 bytes; longer ones are estimated | drawn |

### Block

A Mermaid block found in a Markdown text: `index` (from 0, among the Mermaid blocks of the text), `range` in bytes, `source`
without the fences, `closed`. `blocks(text) -> Vec<Block>` is what a tab uses to follow its text.

## `coris_ui::diagrams`

### Diagrams (one per app)

Key: hash of the source and of the `Look`. A new theme or font therefore draws again.

```text
            asked for by a row that is drawn
   (none) ───────────────────────────────► Waiting ──► Drawing ──► Drawn { diagram, parsed SVG, size, image }
                                              │            └─────► Refused(Refusal)
                                              └── not asked for while two drawings ended: forgotten
```

- At most two are drawn at once; the others wait, the last one asked for first.
- The 64 used last are kept. An image that leaves is released from the GPU.
- `Waiting` and `Drawing` show the source (FR-005).

### Shown

Which diagrams show their source by choice (US1.4): kept in `Diagrams` by `Spot`, which is the place of the text, where the
block starts in it, and a hash of the source. It is not saved, and another text in that place has another `Spot`, so it starts
as a picture.

A place is one of: `Message { session, row }`, `Plan { session, row, part }`, `PlanPart { tab, part }`, `File(doc)`,
`Alone(tab)` for a diagram's own tab, or `Fixed { session, row, name }` for a finished text such as a sub-agent's answer.

### DiagramTab

| Field | Rule |
|---|---|
| `id: DiagramTabId` | `CenterTab::Diagram(id)` |
| `origin` | `Message { session, at, index }`, `Plan { session, at, index }`, `File { doc, index }`, or `Fixed(Spot)` for a text that is finished and has no place of its own: a sub-agent's answer, an earlier attempt. A `.mmd` file is `File` with index 0 |
| `source` | The last text found at `origin` |
| `picture` | Zoom and scroll, as an image tab has |

Each time the tab is drawn, `blocks` is read again from the session or the file. The block at `index` gives the new `source`. If there
is none, or its message or file is gone, the tab keeps what it has (US3.3). If the new text cannot be drawn, the tab shows
the source and the reason. The same `origin` opened twice selects the tab that is open. The tab is not kept over a restart, as plan tabs are not.
