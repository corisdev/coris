# Feature Specification: Diagrams in Markdown

**Feature Branch**: `feat/079-markdown-diagrams` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-22

**Status**: Implemented; the walk by hand in the running app (T032) and a run on Linux are still to do

**Input**: User description: "Render diagrams: draw Mermaid diagrams in agent messages, in plans and in the Markdown preview, which `050-media-preview` left out"

**Design reference**: `shoaldev/shoal-design` @ `2392c37`

**Screens**: `coris/screens/Diagrams.dc.html` (this feature), `coris/screens/PlanReview.dc.html` (the plan in the chat and in its tab)

**Depends on**: `050-media-preview` (the Markdown preview, the image view and its zoom), `027-agent-sessions` (agent messages). It applies to plans when `069-plan-review` is built.

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

Agents explain a structure or a flow with a Mermaid diagram, and many repositories keep them in their README. Coris shows the source text, which few can read as a picture. This feature draws it.

| Left out | Where it goes |
|---|---|
| Math formulas | A later spec |
| PlantUML, Graphviz (`dot`), D2 | Not planned; each needs a program of its own |
| Editing a diagram by dragging | Not planned |
| The preview beside the source | Left out by `050`, still a later spec |
| Diagrams in a diff of a Markdown file | The diff shows text |
| Asking an agent to draw or repair a diagram without a message from the user | Never (`027` FR-018) |

## Clarifications

### Session 2026-12-22

Choices made while writing this spec; the plan follows them.

- Q: Which diagrams? → A: Those agents and READMEs use most: flowchart, sequence, class, state, entity relationship and Gantt. Another kind shows its source, with a note.
- Q: Drawn at once, or on a click? → A: At once. Drawing runs nothing from the text and fetches nothing, so there is nothing to ask about.
- Q: What shows while the agent is still writing it? → A: The source, as any code block. It turns into the picture when the block is closed, so the chat does not jump on each word.
- Q: Whose colours? → A: Coris's own, so diagrams read well on its dark background. Colours the author gave to single parts are kept.

### Session 2026-12-24

Agreed with the user after the plan's research.

- Q: What is too large? → A: More than 50,000 bytes of text or 500 lines between boxes, Mermaid's own limits, or 2 seconds.
- Q: The border of a choice in a flowchart? → A: Blue, as other boxes; the library has no colour for one shape. Deviation.
- Q: Whose words give the reason? → A: The library's, in English. Deviation.
- Q: Icons in a diagram? → A: A question mark with the icon's label; icons are neither shipped nor fetched.
- Q: Links in a saved SVG? → A: They stay as the author wrote them. In Coris they do nothing.
- Q: What if the download grows by more than 5 MB? → A: Up to 10 MB is accepted, once the release settings of the plan have been tried on Coris itself.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - A diagram in an agent's message (Priority: P1)

The developer asks how a request moves through the services. The agent answers with a sequence diagram, and it shows as a picture in the chat.

**Why this priority**: This is where diagrams turn up without the user asking for one.

**Independent Test**: Replay a message with a flowchart and a sequence diagram: both are drawn within the width of the chat; the text around them is unchanged.

**Acceptance Scenarios**:

1. **Given** a finished code block marked `mermaid` in an agent's message, **When** it shows, **Then** the diagram is drawn in its place, as wide as it needs, at most the width of the message, keeping its proportions.
2. **Given** the block is still arriving, **When** it shows, **Then** it is a code block; once it is closed, the diagram takes its place, and a chat scrolled to the end stays at the end.
3. **Given** a diagram, **When** the pointer is over it or it has the focus, **Then** it offers Show Source, Copy Source and Open in Tab.
4. **Given** Show Source, **When** pressed, **Then** the code block shows, with Show Diagram to go back.
5. **Given** Copy on the message, or an export of the session, **When** used, **Then** the Markdown holds the diagram's source, unchanged.
6. **Given** a saved session opened again, **When** it shows, **Then** its diagrams are drawn.

---

### User Story 2 - A diagram in the Markdown preview and in a plan (Priority: P1)

The developer opens a README with an architecture diagram, or reads an agent's plan that has one.

**Why this priority**: The same picture in the two other places where Markdown is read; it costs little after User Story 1.

**Independent Test**: Open a README with a class diagram in the preview: it is drawn. Change a name in the source and open the preview again: the new name shows before saving.

**Acceptance Scenarios**:

1. **Given** the preview of a file with a diagram, **When** it shows, **Then** the diagram is drawn from the text in the tab, unsaved edits included, with the actions of User Story 1.
2. **Given** a plan with a diagram, in the chat or in its own tab, **When** it shows, **Then** it is drawn there too, and a comment on that part (`069`) works as on a code block.
3. **Given** a `.mmd` or `.mermaid` file, **When** it is opened from the Explorer, **Then** it shows as text, with "Open Preview" to see it drawn, by the same button and key as Markdown.

---

### User Story 3 - Read a large diagram (Priority: P2)

A diagram of thirty services is too small in the chat. The developer opens it in a tab and zooms in.

**Why this priority**: Large diagrams are the ones worth drawing, but small ones already work without it.

**Independent Test**: Open a wide diagram in a tab, zoom to 200% and move around: the text is sharp.

**Acceptance Scenarios**:

1. **Given** a diagram, **When** the user picks Open in Tab or double-clicks it, **Then** a tab shows it alone, with Fit, zoom and scrolling as the image view has (`050` US2), sharp at every zoom.
2. **Given** that tab, **When** the user picks Save as SVG… or Copy as Image, **Then** the picture is saved where they choose, or put on the clipboard. Links the author wrote stay in the saved SVG.
3. **Given** a tab opened from a message or a file, **When** that text changes, **Then** the tab shows the new diagram; if the text is gone, it keeps the last one.

---

### User Story 4 - A diagram that cannot be drawn (Priority: P1)

The agent made a mistake in the diagram. The developer still sees what it wrote.

**Why this priority**: Agents get the syntax wrong now and then; a blank space would hide part of the answer.

**Independent Test**: A block with a mistake on its third line shows as a code block with the reason and "line 3".

**Acceptance Scenarios**:

1. **Given** a block with a mistake, **When** it shows, **Then** it is the code block, with one line under it: "This diagram could not be drawn: line 3, …".
2. **Given** such a block in an agent's message, **When** the user presses "Ask the agent to fix it" on that line, **Then** the reason and the source go to the message box, and nothing is sent.
3. **Given** a kind that is not supported, **When** it shows, **Then** the line reads "Coris does not draw <kind> diagrams yet", without the button.

### Edge Cases

- **A diagram that takes too long or is too large**: drawing stops after 2 seconds (the source says so after 2.5 seconds at the latest), and past 50,000 bytes of text or 500 lines between boxes it does not start; the source shows with "This diagram is too large to draw".
- **Links and click actions in a diagram**: drawn as plain text; pressing them does nothing.
- **Pictures, fonts or styles from the network**: not fetched; the part shows without them.
- **Icons in a diagram**: a question mark shows in place of the icon, with its label.
- **HTML in a label**: line breaks work; anything else is shown as text.
- **Settings inside the diagram** (`%%{init…}%%`, a front matter block): layout direction and spacing are used; its theme is not.
- **Colours of the author that make text unreadable on them**: the text turns dark or light to stay readable.
- **Labels in Vietnamese, Chinese or with emoji**: shown whole, in Coris's fonts, and boxes fit them.
- **A block marked `mermaid` in a message of the user, or in a tool's output**: stays text, as other Markdown there does.
- **A chat with many diagrams**: only those near the view are drawn.
- **An empty block**: an empty code block, with no message.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Code blocks marked `mermaid` MUST be drawn as diagrams in agent messages, plans and the Markdown preview, wherever Coris draws those as Markdown.
- **FR-002**: Flowchart (also written `graph`), sequence, class, state, entity relationship and Gantt diagrams MUST be supported.
- **FR-003**: Drawing MUST NOT run any code from the text, start a program, use the network or read a file (constitution III). It MUST NOT need a browser or a JavaScript engine.
- **FR-004**: Drawing MUST NOT block the window, MUST stop at the limits of the Edge Cases, and MUST NOT end Coris whatever the text is.
- **FR-005**: While a diagram is being drawn, its source MUST show; the content above it on screen MUST NOT move when the picture takes its place.
- **FR-006**: Any diagram that is not drawn MUST show its source and the reason. Nothing the agent wrote may be hidden.
- **FR-007**: Show Source, Copy Source and Open in Tab MUST work by pointer and by keyboard.
- **FR-008**: Copying a message, exporting a session and saving a file MUST give the source, never the picture.
- **FR-009**: Colours, fonts and line widths MUST come from Coris's theme; colours the author set on single parts MUST be kept, with readable text.
- **FR-010**: A screen reader MUST be told the kind of diagram and its title, if it has one, and MUST be able to reach the source.
- **FR-011**: "Ask the agent to fix it" MUST only fill the message box of that session. It is offered in the agent's own messages, not in a sub-agent's answer or an earlier attempt.
- **FR-012**: Reading a diagram and turning it into a picture MUST live in a core crate without GPUI and be tested without a window; types of a library used for it MUST stay inside that crate (constitution I, II, V).
- **FR-013**: Window tests MUST cover a diagram in a message, one that is still arriving, in the preview and in a plan, showing its source, one with a mistake, and the tab with zoom.
- **FR-014**: The same change MUST update `050` (Out of scope) and `docs/ARCHITECTURE.md`.

### Key Entities

- **Diagram**: its source, kind, title, and either its picture or the reason it has none.

## Deviations from the design

| Where | Design | This spec | Why |
|---|---|---|---|
| Kinds of diagram | Flowchart, sequence and class, as samples | Also state, entity relationship and Gantt (FR-002) | Not drawn on purpose: the drawing library lays out every kind, in the colours of FR-009 |
| Border of a choice in a flowchart | Yellow | Blue, as other boxes | The library's theme has no colour for one shape |
| Reason under a source with a mistake | "“]” is missing" | The library's own words | The board's sentence is a sample |
| Background of a diagram's own tab | The background of the tab | The sunken one, as in a message | A saved or copied picture needs a background, and the same picture is shown |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: Of a fixed set of 60 diagrams, ten per kind, taken from Mermaid's documentation and from agents' answers, at least 57 are drawn with every box, line and label present; the others show their source with a reason.
- **SC-003**: A diagram of 50 boxes is drawn within 200 ms in a release build, and scrolling and typing stay responsive meanwhile.
- **SC-004**: Broken, huge and hostile texts neither end Coris nor reach the network or a file, in 100% of test runs.
- **SC-005**: Coris's download grows by at most 5 MB. If the release settings of the plan, tried on Coris itself, do not reach that, by at most 10 MB.

## Assumptions

- The picture need not be the same as Mermaid's own, only as clear: same boxes, lines, labels and direction.
- Coris already draws SVG (`050`), so a library that turns the text into SVG would fit. The `merman` crates do this in Rust alone. The plan's research tried them on samples and chose them (R1); SC-002 to SC-005 are still to be proved on Coris itself.
- If no library is good enough, the plan should propose fewer kinds rather than a JavaScript engine.
- User Stories 1, 2 and 4 ship together; 3 can follow. Open in Tab (US1.3, FR-007) and the window test of the tab (FR-013) come with User Story 3; until then the button is not shown.
