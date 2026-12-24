# Research: Main window shell from the design

Sources: `../shoal-design` at `0a29a70` (`README.md` token table, `screens/Main.dc.html`,
`screens/Tokens.dc.html`), `crates/coris_ui` at `a13475d`, `docs/ARCHITECTURE.md`.

## R1. Where the tokens live and how they are checked (FR-001, FR-002)

- **Decision**: `crates/coris_ui/src/theme.rs` holds every token as a `pub const`: colors as `u32`
  hex, sizes as `f32` pixels, font names as `&str`. Each color constant's doc comment names its One
  Dark Pro key. Two helpers, `color(u32) -> Rgba` and `size(f32) -> Pixels`, are the only way
  regions turn tokens into GPUI values. The whole README table is kept, including tokens the shell
  does not draw yet (`#![allow(dead_code)]`), so it can be compared line by line.
- **Check against the design**: all 19 colors of the README table match `theme.rs`. `theme.rs`
  adds the solid tints from `Tokens.dc.html` (added `#2f3a33`, removed `#3d2f35`, approval
  `#38322f`) and an approval border. Note: the README says the tokens live in
  `crates/ade_ui/src/theme.rs`; that is the design repository's stale path, not ours.
- **Rationale**: one file is easy to diff against the design; a theme loader is M7.
- **Alternatives**: loading a JSON theme now (rejected: M7 scope, adds parsing); using
  `gpui-component`'s `Theme` as the source (rejected: its keys do not match the design's names; it
  is instead set *from* the tokens in `apply_theme`, so the composer's input matches).

## R2. Fonts and fallback (edge case)

- **Decision**: at start, `Fonts::install` checks `cx.text_system().all_font_names()` once and
  stores a `Fonts` global: Inter or `.SystemUIFont`; JetBrains Mono or Menlo (macOS) /
  DejaVu Sans Mono (Linux). Fonts are not bundled.
- **Rationale**: bundling fonts would add assets and licensing; the spec allows the fallback.
- **Alternatives**: naming a font list and letting the text system fall back (rejected: GPUI
  takes one family name per style).

## R3. Size and spacing literals outside `theme.rs` (FR-001) — open

- **Finding**: region modules contain about 130 `px(n)` literals (paddings, gaps, icon sizes,
  offsets). FR-001 says sizes come from `theme.rs`. Some values are off the design's spacing step
  (`Tokens.dc.html`: "All gaps and paddings sit on a 2 px step: 6, 8, 10, 12, 14, 16"), for
  example `px(5.)`, `px(7.)`, `px(17.)`. The design's radius scale names `10 input`; `theme.rs`
  names 10 "bubble" and adds 12 "composer".
- **Decision**: add to `theme.rs` a spacing scale (`SPACE_6` … `SPACE_16`, plus 2 and 4 for
  fine offsets), icon sizes, and the window-button offset now written in `lib.rs`; replace the
  literals in the regions with them. A value that is off the step is checked against
  `Main.dc.html`: if the markup has it, it becomes a named constant with a comment saying where it
  is used; otherwise it moves to the nearest step. Rename `RADIUS_BUBBLE` to `RADIUS_INPUT` with
  the design's name, keeping the composer's 12 if the markup has it. Verified by
  `grep -nE 'px\([0-9.]+\)' crates/coris_ui/src/*.rs` returning only `theme.rs`.
- **Rationale**: FR-001 reads "colors, sizes and font names"; leaving sizes in place would need a
  spec change, and a spacing scale is something the design already defines.
- **Alternatives**: narrow FR-001 to shell sizes only (rejected: the spec is explicit and the
  design has a scale to follow).

## R4. Window tests without a new dependency (FR-008, SC-002)

- **Decision**: enable `gpui-kit`'s `test-support` feature as a dev-dependency of `coris_ui` and
  write `#[gpui_kit::test]` tests that open a headless window (`TestAppContext::open_window`),
  render a frame, look elements up by id (`window.find(id)`) and click them
  (`window.click(id, cx)`). `Cargo.lock` grows with the feature's transitive crates; the `coris`
  binary's dependency tree does not change.
- **Rationale**: same pinned crate, so no new entry in `[workspace.dependencies]`; tests run under
  `cargo test --workspace` in CI without a display and without moving the pointer.
- **Alternatives**: screenshot comparison (rejected: needs a GPU and reference images); manual
  checks only (rejected: tab switching is interactive behavior, constitution II).

## R5. View state and how tabs switch (FR-006)

- **Decision**: `Shell` holds `center: CenterTab` and `right: RightTab`, plus the composer's
  `Entity<InputState>` and the mark image. Region modules are free functions
  `render(..., cx: &mut Context<Shell>)`; a tab's click handler calls `cx.listener` to
  `Shell::select_center` / `select_right`, which set the field and `cx.notify()`. The three
  in-content links that are tab selections in the design ("Open", "Show changes", "Send to agent")
  use the same two methods.
- **Rationale**: one owner of state, no entity per region while regions hold no state of their own.
- **Alternatives**: one `Entity` per region (rejected: no state to own yet, constitution VI);
  GPUI actions with a keymap (rejected: keymap is M7).

## R6. Title bar on macOS

- **Decision**: use `gpui-component`'s `TitleBar::window_options()` / `title_bar_options()` with
  the traffic lights moved to centre them in the 40 px bar; the mark follows the 80 px the
  component reserves for them. Recorded as a deviation in the spec.
- **Alternatives**: hiding the system buttons and drawing our own (rejected: loses native window
  behavior on macOS).

## R7. Things the component library cannot express (FR-008)

Letter spacing, inset shadows, partial wavy underlines and per-run ellipsis are not available in
GPUI 0.13 styles. Each is built as the nearest equivalent and listed in the spec's "Deviations
from the design". The file tab's colors come from a small highlighter over the one sample file in
`chat.rs`; tree-sitter highlighting arrives with the editor in M2.
