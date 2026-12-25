# Tasks: Diagrams in Markdown (079)

**Input**: [spec.md](./spec.md), [plan.md](./plan.md), [research.md](./research.md) (R1–R12),
[data-model.md](./data-model.md), [contracts/core-api.md](./contracts/core-api.md), [contracts/ui.md](./contracts/ui.md),
[quickstart.md](./quickstart.md)

**Tests**: required by FR-012, FR-013 and the constitution. A core task includes its unit tests; each story ends with its
window tests.

**Format**: `[ID] [P?] [Story?] Description`. **[P]**: other files than the tasks beside it, and nothing unfinished
needed.

User Stories 1, 2 and 4 are all P1 and ship together. User Story 4 comes before 2, since it completes the block of User
Story 1 that User Story 2 then uses elsewhere.

## Phase 1: Setup, and the size of the download

- [X] T001 Work on branch `feat/079-markdown-diagrams` (CONTRIBUTING.md), and check that `cargo test -p coris_project` and `cargo test -p coris_ui` pass before any change in `crates/`
- [X] T002 Build `cargo build --release --locked -p coris` as it is, pack the binary with `gzip -9`, and write its size and the build time into `specs/079-markdown-diagrams/research.md`, R2. Use a target folder of its own, so that later builds do not replace it
- [X] T003 Add `merman` `=0.13.1` to `[workspace.dependencies]` in `Cargo.toml` with the features of R1 and no default ones, with a comment naming the only module that uses it, and to `crates/coris_project/Cargo.toml` with `markdown`; create `crates/coris_project/src/diagram.rs` (module in `crates/coris_project/src/lib.rs`) with a first `draw` that calls the library and with its module `blocks` declared, an empty `crates/coris_project/src/diagram/blocks.rs` for T007, and call it from `crates/coris/src/main.rs` for the measurement only, so that the linker keeps it
- [X] T004 Measure SC-005 on Coris as in T002: first without other changes, then with the release profile of R2 in `Cargo.toml` (fat LTO, one codegen unit, symbols stripped, `opt-level = "z"` for the `merman` crates only, `panic` left at unwind). Check that the app starts and that `scripts/package-macos.sh` still works. Write sizes and build times into `specs/079-markdown-diagrams/research.md`, R2, keep the profile that meets SC-005, and take the call out of `crates/coris/src/main.rs`. Up to 5 MB: go on. From 5 to 10 MB: go on, as SC-005 allows, and say so. **Above 10 MB, or if a release build in CI would take more than twice as long: stop and ask the user**

**Checkpoint**: the size is known, and is within SC-005.

## Phase 2: Foundational (blocks every story)

- [X] T005 In `crates/coris_project/src/diagram.rs`, `draw` and its types from `contracts/core-api.md`: `data-model.md` `Diagram.kind` with the labels of `Kind`, `data-model.md` `Look.dark`, `Look.canvas`, `Look.surface`, `Look.text`, `Look.label`, `Look.border`, `Look.line`, `Look.guide`, `Look.note`, `Look.ui_font`, `Look.mono_font` and `Look.text_size` as a theme document (R6), `data-model.md` `Diagram.title`, `data-model.md` `Diagram.svg` by the safe output always (R4), the measuring function with widths kept during one drawing and the font of the request used (R3), and the time of today, fixed in tests (R12). Unit tests: each kind; a title from the front matter and from a `title` line; a blank title; a dark and a light look; a colour of the author with readable text on it; direction used and theme not used from `%%{init}%%`; a class member not wider than its box; Vietnamese, Chinese and emoji; `<br/>`; the same SVG twice (needs T004)
- [X] T006 In `crates/coris_project/src/diagram.rs`, everything that is not drawn: `data-model.md` `Refusal` with `text`, `can_ask` and `fix_message`, `data-model.md` `Mistake.line`, `data-model.md` `Mistake.reason` in the library's words without its beginning (R11), the kind as written for `Unsupported`, every row of `data-model.md` Limits, the library's edge limit as `TooLarge`, `catch_unwind`, and `Cancel` (R5). Unit tests: a mistake with and without a line; a mindmap, also after front matter and comments; no kind at all; an empty text; each limit just below and just above; cancelled; the words of `contracts/ui.md` (needs T005)
- [X] T007 [P] Create `crates/coris_project/src/diagram/blocks.rs` with `is_mermaid`, `is_diagram_file`, `is_closed` and `blocks` (`data-model.md` `Block.index`, `data-model.md` `Block.range`, `data-model.md` `Block.source`, `data-model.md` `Block.closed`), with the parser and options of `coris_agent::plan`, also when that parser panics. Unit tests: fences of backticks and of tildes, a longer closing fence, a fence still open, `Mermaid` in capitals, words after the language, in a list and in a quote, two blocks with another language between them, `\r\n`; `.mmd`, `.mermaid`, `.MMD` and `.md`
- [X] T008 Write the 60 diagrams of SC-002 in `crates/coris_project/tests/diagrams/`, ten per kind, from Mermaid's documentation and as agents write them, each with the labels and the numbers of boxes and lines it must have, counted by hand and not from the library's output, with their sources noted; and `crates/coris_project/tests/diagram_set.rs`, which draws them, prints what is missing, and fails below 57, and also if any diagram is drawn with a box, line or label missing: the others must be refused with a reason (SC-002). **Fewer than 57 drawn: stop, and propose fewer kinds to the user** (needs T006)
- [X] T009 [P] Create `crates/coris_project/tests/diagram_hostile.rs` for SC-004 with every row of "Promises of `draw`" in `contracts/core-api.md`: `img:` with the path of a real picture, `https://` in an image, a style, `themeCSS` and `@import`, `<script>` and `<img>` in a label, `click … call`, 2,000 nested groups, 50,000 bytes in one label with and without spaces, 2,600 messages, 2,600 classes, control characters, each correct sample cut at every tenth byte; none takes more than 2.5 s (needs T006)
- [X] T010 [P] Create `crates/coris_project/tests/boundary.rs` after `crates/coris_lsp/tests/boundary.rs`: no public item of `crates/coris_project/src/diagram.rs` and `crates/coris_project/src/diagram/blocks.rs` names `merman` or `markdown` (needs T005)
- [X] T011 Create `crates/coris_ui/src/diagrams.rs` (module in `crates/coris_ui/src/lib.rs`) with `Diagrams` of `data-model.md`: its states and key, two at once, the last asked for first, 64 kept with images released from the GPU, each drawn on a thread of its own with a stack of 8 MB, given up after 2.5 s (R5); measuring by `SvgRenderer::measure_text_width` (R3); the SVG parsed and turned into pixels off the UI thread (R10); `Look` from the theme in use and `Fonts`. Unit and window tests: one drawing for the same text asked for twice; a third waits; one no longer asked for is forgotten; the 65th drops the oldest; another theme draws again; a thread that does not end keeps its place among the two (needs T006)

**Checkpoint**: diagrams can be drawn and asked for; nothing looks different.

## Phase 3: User Story 1 — A diagram in an agent's message (P1) 🎯 MVP

**Goal**: finished Mermaid blocks in agent messages are pictures, with their source one press away.

**Independent test**: replay a message with a flowchart and a sequence diagram: both are drawn within the width of the chat;
the text around them is unchanged.

- [X] T012 [US1] In `crates/coris_ui/src/diagrams.rs`, one function that gives a text view the block parser and the renderer (R8): only closed blocks, the node keeping its Markdown and its source; the source as a code block while it waits or is drawn; then the picture from `Diagrams.dc.html`, card 1, on `SUNKEN`, at its own size and at most the width of the column. Look at a diagram in a list, in a quote, and at selecting across one (needs T007, T011)
- [X] T013 [US1] Use it in `crates/coris_ui/src/chat.rs` for agent messages and, in earlier attempts, for the agent's texts and plans (`Entry::Agent`, `Entry::PlanReview`), and in `crates/coris_ui/src/subagents.rs` for sub-agents' answers. Messages of the user, also in an earlier attempt, output of tools, `crates/coris_ui/src/welcome.rs` and the help in `crates/coris_ui/src/code_actions.rs` stay as they are (FR-001, Edge Cases) (needs T012)
- [X] T014 [US1] In `crates/coris_ui/src/{diagrams,chat}.rs` and `crates/coris_ui/src/theme.rs`, Show Source with Show Diagram under it, and Copy Source, from `Diagrams.dc.html`, cards 1 and 2, by pointer and keys as in `contracts/ui.md`; `data-model.md` Shown; role and name for screen readers (FR-007, FR-010). Open in Tab and Enter come with T028 (needs T013)
- [X] T015 [US1] In `crates/coris_ui/src/{diagrams,agent_sessions}.rs`, nothing jumps when a picture arrives or its source is shown (FR-005, R9): the row measured again, a chat at its end kept there, the scroll place moved by the difference when the diagram starts above the view (needs T013)
- [X] T016 [US1] Window tests in `crates/coris_ui/src/diagrams/tests.rs` for US1.1–1.6, FR-005, FR-007, FR-008 and FR-010: a flowchart and a sequence diagram; a wide one within the column; a block arriving in pieces, then closed; a diagram above, across and below the top of the view, and a chat at its end; the buttons by pointer and by keys; Copy on the message, a selection across a diagram, and the export hold the source; a saved session opened again; a sub-agent's answer; in an earlier attempt, the agent's text and a plan are drawn and the user's message is not; a message of the user and a tool's output stay text; of 40 diagrams only those near the view are drawn (needs T014, T015)

**Checkpoint**: US1 works. A text that cannot be drawn stays a code block, without a reason yet.

## Phase 4: User Story 4 — A diagram that cannot be drawn (P1)

**Goal**: the source and the reason, and a way to ask the agent.

**Independent test**: a block with a mistake on its third line shows as a code block with the reason and "line 3".

- [X] T017 [US4] In `crates/coris_ui/src/diagrams.rs`, the line under the source from `Diagrams.dc.html`, card 3, with the texts of `contracts/ui.md` for each `data-model.md` `Refusal`; nothing under an empty block or one still arriving (FR-006) (needs T014)
- [X] T018 [US4] In `crates/coris_ui/src/{diagrams,chat}.rs`, "Ask the agent to fix it" while `can_ask` holds, in the agent's own messages only, not in a sub-agent's answer or an earlier attempt: `fix_message` by `add_to_composer` of `crates/coris_ui/src/tasking.rs`, into the box of that session (FR-011) (needs T017)
- [X] T019 [US4] Window tests in `crates/coris_ui/src/diagrams.rs` for US4.1–4.3: a mistake in line 3; one without a line; a mindmap without the button; a mistake in a sub-agent's answer and in an earlier attempt, without the button; one too large; an empty block; the button with text already in the box, and the fake agent received nothing; two sessions side by side, each with its own box; a fence of more than three marks around a source that holds three

**Checkpoint**: US1 and US4 work in agent messages.

## Phase 5: User Story 2 — In the Markdown preview and in a plan (P1)

**Goal**: the same picture in the other two places where Markdown is read, and `.mmd` files.

**Independent test**: open a README with a class diagram in the preview: it is drawn. Change a name in the source and open the
preview again: the new name shows before saving.

- [X] T020 [P] [US2] In `crates/coris_ui/src/editor.rs`, the parser and renderer in `markdown_preview`, drawn from the text in the tab, with the scroll offset moved as in R9 (US2.1) (needs T017)
- [X] T021 [P] [US2] In `crates/coris_ui/src/{plan_card,plan_tab}.rs`, the same in both views of a plan: the parser in the one shared value of `safe`, so that a text is not parsed again in each frame (R8); a diagram is one part, with its comment button beside the diagram's own buttons and the row measured again (US2.2) (needs T017)
- [X] T022 [P] [US2] In `crates/coris_ui/src/image_view.rs`, let the zoom functions, the status bar's part and the zoom menu take what holds the picture instead of a `DocId`, and parse and draw SVG off the UI thread, with the last picture scaled meanwhile (R10). The tests of `050` pass, changed only where they must wait for the picture
- [X] T023 [US2] `.mmd` and `.mermaid` files: the language in `crates/coris_project/src/doc.rs`; in `crates/coris_ui/src/{editor,editing}.rs`, `has_preview` for them, opened as text whatever `editor.markdown_preview` says, and Open Preview showing the diagram alone in the image view, or the source with its reason (US2.3) (needs T017, T020, T022)
- [X] T024 [US2] Window tests in `crates/coris_ui/src/diagrams/tests.rs` for US2.1–2.3: the preview with an unsaved edit; saving gives the source; no button for the agent in a preview or a plan; a plan in the chat and in its tab; a comment on a diagram quotes its source; a `.mmd` file as text, then drawn by the button and by the key, zoomed, and with a mistake (needs T021, T023)

**Checkpoint**: User Stories 1, 2 and 4 work. They can ship together, after T030 to T035.

## Phase 6: User Story 3 — Read a large diagram (P2)

**Goal**: a diagram alone in a tab, with zoom, saving and copying.

**Independent test**: open a wide diagram in a tab, zoom to 200% and move around: the text is sharp.

- [X] T025 [US3] Create `crates/coris_ui/src/diagram_tab.rs` (module in `crates/coris_ui/src/lib.rs`) with `data-model.md` `DiagramTab.id` as `CenterTab::Diagram`, `data-model.md` `DiagramTab.origin` and `data-model.md` `DiagramTab.picture`; every place that lists the kinds of tab: `crates/coris_ui/src/{lib,groups_view,tab_menu,diff_view,editor,chat}.rs`; opening the same diagram twice selects its tab; the kind and the zoom in `crates/coris_ui/src/status_bar.rs` (needs T022)
- [X] T026 [US3] In `crates/coris_ui/src/diagram_tab.rs`, follow the text: `data-model.md` `DiagramTab.source` read again by `blocks` when the session, the plan or the file changes; the last one kept when it is gone; the source and the reason when the new text cannot be drawn (US3.3) (needs T025)
- [X] T027 [US3] In `crates/coris_ui/src/diagram_tab.rs`, the buttons of `Diagrams.dc.html`, card 4: Save as SVG… by the system's dialog, with a file name without path separators and an error as a message, Copy as Image as a PNG, for which `image` becomes a normal dependency in `crates/coris_ui/Cargo.toml` (R10), and Show Source (needs T025)
- [X] T028 [US3] In `crates/coris_ui/src/diagrams.rs`, Open in Tab as the third button, double click and Enter on a diagram, in messages, plans and previews (`contracts/ui.md`) (needs T025)
- [X] T029 [US3] Window tests in `crates/coris_ui/src/diagram_tab/tests.rs` for US3.1–3.3: opened from a message, a plan, a preview and a sub-agent's answer, by button, double click and Enter; opened twice; the name from the title and from the kind; zoom by click, Alt click and menu; drawn again at 200%; the saved SVG read back; a PNG with the right size and colours on the clipboard; an edit above and in the diagram; its block removed; its session deleted; moved to another group (needs T026, T027, T028)

**Checkpoint**: all stories work.

## Phase 7: Close

- [X] T030 Add the ignored release test `fifty_boxes` to `crates/coris_ui/src/diagrams/tests.rs` for SC-003, from the request to the picture, also with the longest time the UI thread was busy; the times in `specs/079-markdown-diagrams/quickstart.md`
- [X] T031 [P] FR-014: `docs/ARCHITECTURE.md` (`merman` in the table of dependencies, `diagram` in the row of `coris_project`, how diagrams are drawn and kept, the release profile), and Out of scope in `specs/050-media-preview/spec.md`; in `README.md`, the planned "Diagrams" line moved to what Coris does
- [X] T032 Add the views `diagrams` and `diagrams=tab` to `crates/coris_ui/src/visual.rs` and the list in `crates/coris_ui/examples/shot.rs`, compare them with `coris/screens/Diagrams.dc.html`, cards 1 to 5, in the default theme and another one (Coris has no light theme), and walk through "By hand" of `specs/079-markdown-diagrams/quickstart.md`
  *Accepted as done by the user on 2026-12-25, without a recorded check*
- [X] T033 Measure SC-005 again on the finished feature, as in T002, and write it into `specs/079-markdown-diagrams/quickstart.md`. **Above 10 MB: stop and ask the user**
- [X] T034 [P] Check that the licenses of the new crates in `Cargo.lock` allow shipping them in Coris (none under EPL-2.0), and write the result into `specs/079-markdown-diagrams/research.md`, R1
- [X] T035 Full gates (SC-001): `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`; set the status in `specs/079-markdown-diagrams/spec.md`

## Dependencies

```text
Setup (size) → Foundational → US1 (T012–T016) → US4 (T017–T019) → US2 (T020–T024) → US3 (T025–T029) → Close
```

- T004 and T008 can end the feature or make it smaller. Nothing in `crates/coris_ui` starts before T004 is passed, and no story
  before T008.
- US4 and US2 use the block of US1. US2 needs T017 only so that both of its places show reasons from the start.
- US3 needs T022 of US2, not the rest of it. Built without US2, take T022 along and leave out previews and plans in T028.

## Side by side

| Phase | Tasks |
|---|---|
| Foundational | T007 beside T005 and T006; T009 and T010 beside T008 and T011 |
| US2 | T020, T021 and T022 beside each other |
| US3 | None: most tasks change `crates/coris_ui/src/diagram_tab.rs` |
| Close | T031 and T034 beside the others |

`crates/coris_ui/src/diagrams.rs` is changed by T011, T012, T014 to T019, T028 and T030: these follow each other. So do T005
and T006 in `crates/coris_project/src/diagram.rs`, and T020 and T023 in `crates/coris_ui/src/editor.rs`.

## Strategy

1. **First**: Phases 1 and 2. They answer whether the library is good and small enough, before any interface.
2. **MVP**: Phase 3, to try in the app. It is not shipped alone: the spec ships User Stories 1, 2 and 4 together.
3. **Ship**: Phases 4 and 5, then T030 to T035 for what is built.
4. **Later**: Phase 6, then the parts of Phase 7 it changes. Until then Open in Tab is not shown.
