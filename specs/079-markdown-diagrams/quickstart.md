# Quickstart: checking diagrams in Markdown (079)

## Tests

```sh
cargo test -p coris_project diagram             # kinds, limits, mistakes, colours, blocks in a text
cargo test -p coris_project --test diagram_set  # the 60 diagrams of SC-002
cargo test -p coris_project --test diagram_hostile   # SC-004
cargo test -p coris_project --test boundary     # no type of the library outside
cargo test -p coris_ui --lib diagrams           # window tests of US1, US2, US4
cargo test -p coris_ui --lib diagram_tab        # window tests of US3
```

In a release build:

```sh
cargo test --release -p coris_ui --lib diagrams::tests::fifty_boxes -- --ignored --nocapture
```

| Criterion | Where |
|---|---|
| SC-002, 57 of 60 | `diagram_set`: each file has the list of its labels and the number of its boxes and lines; the test prints what is missing |
| SC-003, 200 ms | `fifty_boxes`: from the request to the picture, with the measuring of GPUI's SVG renderer |
| SC-004 | `diagram_hostile`: see the table in [contracts/core-api.md](./contracts/core-api.md) |
| SC-005 | Two builds of `cache-release.yml`'s command, before and after; compare the archives |
| FR-005 | Window test: rows above keep their place when a picture arrives; a chat at its end stays there |
| FR-008 | Window tests of Copy, export and save on a text with a diagram |
| FR-011 | Window test: the message box holds the text, the fake agent received nothing |
| FR-013 | The window tests above |

## Measured

2026-12-24, macOS, Apple silicon, 12 cores, release build.

| Criterion | Result |
|---|---|
| SC-002 | 60 of 60 drawn |
| SC-003 | 50 boxes and 100 lines: 141 ms for the first diagram after the start, 31 ms for the next ones. The UI thread was busy 0.24 ms |
| SC-005 | Program packed with `gzip -9`: 26.38 MB before, 30.87 MB now, **4.49 MB more**. Linux was not measured |

## By hand

1. `cargo run`, open a folder with a README that has a class diagram, and open its preview. It is drawn. Change a name in
   the source and press Ctrl Shift V: the new name shows.
2. Ask an agent for a sequence diagram. The source streams in; when the block closes, the picture takes its place.
3. Scroll up while a second diagram arrives. What you read does not move.
4. Ask for a mindmap. The source shows with "Coris does not draw mindmap diagrams yet".
5. Open a diagram in its tab, zoom to 200%, Copy as Image, and paste it in another app.
6. Choose another theme. Diagrams take its colours.

## Against the design

```sh
cargo run -p coris_ui --features visual-test --example shot -- <folder> out.png diagrams
cargo run -p coris_ui --features visual-test --example shot -- <folder> out.png diagrams=tab
```

Also `diagrams=mistakes`, `diagrams=nested`, `diagrams=plan` and `diagrams=preview`; add `@Solarized` for another theme. All of
Coris's themes are dark today, so a light look is checked only by a unit test of `coris_project::diagram`.

Compare with `../shoal-design/coris/screens/Diagrams.dc.html`, cards 1 to 5.
