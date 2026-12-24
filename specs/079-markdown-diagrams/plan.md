# Implementation Plan: Diagrams in Markdown

**Branch**: `feat/079-markdown-diagrams` | **Date**: 2026-12-24 | **Spec**: [spec.md](./spec.md)

**Design reference**: `shoaldev/shoal-design` @ `2392c37`; both screens are the same at `d9727a1`, under `coris/screens/`:
`Diagrams.dc.html`, `PlanReview.dc.html`.

## Summary

- **Drawing**: `coris_project::diagram` turns Mermaid text into a safe SVG with the `merman` crate, or into the reason why not.
- **In text**: one block parser and renderer for the text component, used by agent messages, plans and the Markdown preview.
  `coris_ui::diagrams` draws off the UI thread and keeps the pictures.
- **In a tab**: a new center tab with the zoom of the image view.
- **First of all**: the size of the download. As Coris is built today, `merman` adds about 9 MB, above the 5 MB of SC-005. A
  release profile brings the growth to 4.1 MB (measured on Coris, R2).

Reasons are in [research.md](./research.md) (R1–R12), types in [data-model.md](./data-model.md), functions in
[contracts/core-api.md](./contracts/core-api.md), actions and texts in [contracts/ui.md](./contracts/ui.md), checks in
[quickstart.md](./quickstart.md).

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` (1.100.1; `merman` needs 1.95).

**Primary Dependencies**: new: `merman` 0.13.1, only inside `coris_project::diagram`. `coris_project` also takes `markdown` 1.0, and
`coris_ui` takes `image` 0.25 always; both are in the workspace already.

**Storage**: nothing is saved.

**Testing**: unit tests and two corpora in `coris_project` (60 diagrams; hostile texts); GPUI window tests (FR-013); an ignored
test in a release build (SC-003).

**Target Platform**: macOS and Linux. **Project Type**: desktop app.

**Performance Goals**: 50 boxes within 200 ms (SC-003); 53 to 57 ms in the trial, without making the pixels.

**Constraints**: 2 s and 50,000 bytes per diagram; two at once; no file, network or program; download at most 5 MB larger, or 10 MB if the release profile cannot do it (SC-005).

**Scale/Scope**: 4 new source files, 1 new kind of tab, 64 pictures kept.

## Constitution Check

*Checked before research and again after the design: no violation.*

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Reading, drawing, limits, reasons and finding blocks are in `coris_project`. Text is measured by a function that `coris_ui` passes in (R3). |
| II. Core logic is tested | yes | Tests come with each part; every story has window tests. |
| III. Untrusted until the user says | yes | Diagrams are drawn without asking, so they must reach nothing: the safe output only, with a test that names a real picture (R4). The button for the agent only fills the message box. |
| IV. No credentials | yes | None involved. Nothing is logged. |
| V. Protocols behind our own types | yes | No type of `merman` leaves the module; `tests/boundary.rs` checks it. |
| VI. Simplicity | yes | No crate or trait. One dependency, used in the same change and pinned. `image_view` is made general for its second user. |

## Project Structure

### Documentation (this feature)

```text
specs/079-markdown-diagrams/
├── plan.md, research.md, data-model.md, quickstart.md
├── contracts/core-api.md, contracts/ui.md
└── tasks.md                                     # made by /speckit-tasks
```

### Source Code

```text
Cargo.toml                                       # merman; the release profile (R2)
crates/{coris_project,coris_ui}/Cargo.toml       # merman and markdown; image always
crates/coris_project/src/diagram.rs              # NEW: draw, Look, Refusal, limits, theme, reasons (R1, R3–R6, R11, R12)
crates/coris_project/src/diagram/blocks.rs       # NEW: the Mermaid blocks of a text, closed or not
crates/coris_project/tests/diagram_set.rs, tests/diagrams/   # NEW: the 60 diagrams (SC-002)
crates/coris_project/tests/{diagram_hostile,boundary}.rs     # NEW: SC-004; no library type outside
crates/coris_project/src/doc.rs                  # .mmd and .mermaid
crates/coris_ui/src/diagrams.rs                  # NEW: queue, pictures kept, the block and its buttons, the scroll place (R5, R8–R10)
crates/coris_ui/src/diagram_tab.rs               # NEW: US3
crates/coris_ui/src/{diagrams,diagram_tab}/tests.rs   # NEW: the window tests of every story, and fifty_boxes
crates/coris_ui/src/{chat,plan_card,plan_tab,subagents,editor}.rs   # the parser and renderer in each text
crates/coris_ui/src/image_view.rs                # pictures of a file or a diagram; SVG drawn off the UI thread
crates/coris_ui/src/{lib,groups_view,tab_menu,diff_view,editing}.rs   # the new tab; previews of .mmd
crates/coris_ui/src/visual.rs, examples/shot.rs
docs/ARCHITECTURE.md, specs/050-media-preview/spec.md   # FR-014
README.md                                        # the line on diagrams
```

**Structure Decision**: drawing is in `coris_project`, beside `media`, which already holds how pictures are zoomed. A crate of its
own has no second user (R7).

## Order of work

1. **Size, on Coris itself**: add `merman` and one call, build a release before and after with the profile of R2, compare the
   archives and the build time. Above 5 MB, SC-005 allows up to
   10 MB; **stop above 10 MB**, and ask.
2. **The 60 diagrams and the hostile texts**, with `draw`. Stop here too if fewer than 57 are drawn.
3. **US1 and US4** in agent messages: the queue, the block, its buttons, the reasons, nothing jumps.
4. **US2**: the preview, plans, `.mmd` files.
5. **US3**: the tab, zoom, saving and copying. It can ship later.
6. Documents, the comparison with the design, the release measurement.

## Risks

| Risk | Handling |
|---|---|
| The release profile does not reach 5 MB, or makes CI too slow | Step 1, before other work. SC-005 then allows up to 10 MB; above that, ask |
| A new version of `merman` lets a file or an address through | Pinned to `=0.13.1`; the hostile tests run on each update |
| `merman` is young and changes often: 40 releases in 10 months | One module knows it. Its texts that Coris reads (the edge limit, the start of a message) have tests |
| A step inside the library runs past the deadline | Limits on the source and on measured texts; a thread of its own; the interface gives up after 2.5 s (R5) |
| The scroll place moves when a picture arrives above | R9, with window tests at three places |
| Debug builds draw slowly, and window tests wait | Dependencies are built with `opt-level = 1` already; window tests use small diagrams |

## Changes made to the spec

Agreed on 2026-12-24 and written into `spec.md` (Clarifications, Session 2026-12-24).

| Where | Change | Why |
|---|---|---|
| Deviations | A choice in a flowchart has a blue border, not a yellow one | The library's theme has no colour for one shape (R6) |
| Deviations | The reason is in the library's words | "“]” is missing" on the board is a sample (R11) |
| Edge cases | "Fixed size" is 50,000 bytes or 500 lines between boxes | Mermaid's own limits (R5) |
| Edge cases | Icons show as a question mark with their label | They would have to be shipped or fetched (R4) |
| US3.2 | Links the author wrote stay in a saved SVG | They do nothing inside Coris (R4) |
| Screens | `coris/screens/…` | The design moved |
| SC-005 | Up to 10 MB if the release profile does not reach 5 MB | The smaller library draws wrong text as if it were right (R1) |

## Complexity Tracking

Nothing to justify.
