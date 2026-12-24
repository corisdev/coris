# Implementation Plan: Main window shell from the design

**Branch**: `003-main-shell` | **Date**: 2026-12-11 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/003-main-shell/spec.md`

**Design reference**: `shoaldev/shoal-design` @ `0a29a70` (`screens/Main.dc.html`, `screens/Tokens.dc.html`).
The design repository is at `b04f7ee`; the only change since `0a29a70` adds `CHANGELOG.md` and a
README section about it, and touches no screen, so the spec is current.

## Summary

Lay out the main window to the design's `Main` screen inside `coris_ui`: a 40 px title bar, the
sessions sidebar (264), the center column with Chat / Terminal / file tabs and a composer, the
right sidebar (320) with Files / Changes / Search, and a 26 px status bar. Every color, size and
font name comes from `theme.rs`, which mirrors the design's token table; every piece of content
comes from `sample.rs`. The root view `Shell` owns the only state, the selected center tab and the
selected right tab, and each region is a module with a `render` function over that state. Window
tests in a headless GPUI window check the region sizes and tab switching.

Most of this was built in commit `a13475d` on this branch, before this plan. The plan records the
design as built and names what is still open against the spec: size and spacing literals outside
`theme.rs` (research R3), which `/speckit-tasks` turns into work.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned to 1.100.1 in `rust-toolchain.toml` (unchanged)

**Primary Dependencies**: `gpui-kit` 0.13 (re-exports GPUI and `gpui-component`: `TitleBar`, `InputState`/`Input`, `IconName`, `Theme`). Development only: the same crate with feature `test-support` for headless window tests (research R4). No new crate.

**Storage**: N/A. No file is read or written; layout is not persisted (out of scope).

**Testing**: `cargo test --workspace`, including `#[gpui_kit::test]` window tests in `crates/coris_ui/src/lib.rs`; visual comparison with `Main.dc.html` by running the app (constitution II)

**Target Platform**: macOS and Linux desktop

**Project Type**: Desktop application, Cargo workspace; this feature touches only `crates/coris_ui`

**Performance Goals**: None beyond GPUI's normal frame rate; the shell renders fixed data

**Constraints**: No new dependency (FR-008); no color literal outside `theme.rs` (FR-001); only `coris_ui` and `coris` depend on `gpui-kit` (FR-005); no agent, git, LSP, terminal or file-system work (FR-007); only tab selection has an effect (FR-006)

**Scale/Scope**: 6 region modules plus `theme`, `sample`, `widgets`, `assets`; about 2,300 lines in `coris_ui`; 5 window tests

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle | Check | Result |
|---|---|---|
| I. Core crates do not depend on GPUI | Only `crates/coris_ui/Cargo.toml` names `gpui-kit`; no core crate changes. | Pass |
| II. Core logic is tested | No core logic is added. The interactive behavior (tab selection) is covered by window tests; layout by window tests for region sizes plus running the app, as the principle asks. | Pass |
| III. Repository code is untrusted | Nothing is opened or executed; LSP chips show state only (FR-007). | Pass |
| IV. Holds no credentials | Unaffected. | Pass |
| V. External protocols behind own types | No protocol types are used; the sample "ACP" label is a string. | Pass |
| VI. Simplicity | No new crate or trait. `widgets.rs` holds helpers used by at least two regions. The `test-support` feature of an existing, pinned dependency is enabled for tests only, and used in the same change (R4). | Pass |
| Quality gates | fmt, clippy with `-D warnings`, test (SC-001). | Required by tasks |
| Workflow | Own branch `003-main-shell`; `docs/ARCHITECTURE.md` updated in the same change for the test dependency. | Pass |

Post-design re-check: the design artifacts add no crate, dependency or abstraction. The open item
in R3 is a spec requirement (FR-001), not a constitution issue. All gates pass.

## Project Structure

### Documentation (this feature)

```text
specs/003-main-shell/
├── spec.md
├── plan.md              # This file
├── research.md          # Phase 0
├── data-model.md        # Phase 1: view state and placeholder data
├── quickstart.md        # Phase 1: how to verify
├── contracts/
│   └── ui-shell.md      # Phase 1: regions, sizes, element ids, tokens
└── tasks.md             # Phase 2 (/speckit-tasks), not created here
```

### Source Code (repository root)

```text
crates/coris_ui/
├── Cargo.toml           # dev-dependency: gpui-kit with "test-support"
└── src/
    ├── lib.rs           # run(), theme setup, window options, Shell root view, window tests
    ├── theme.rs         # design tokens: colors, fonts, sizes, radii, type (FR-001, FR-002)
    ├── sample.rs        # all placeholder content (FR-003)
    ├── widgets.rs       # Fonts global, chip, dot, icon, heading
    ├── assets.rs        # Coris mark SVG and the component library's icons
    ├── title_bar.rs     # FR-004 regions, one module each
    ├── sessions.rs
    ├── chat.rs          # center tab bar, Chat, Terminal and file tabs
    ├── composer.rs
    ├── right_sidebar.rs # tab bar, Files, Changes, Search
    └── status_bar.rs
assets/brand/coris-mark.svg   # read by assets.rs (from feature 002)
docs/ARCHITECTURE.md          # dependency table: UI tests row
```

**Structure Decision**: Everything stays in `coris_ui`, one module per region as FR-004 names
them. The center tab contents (Chat, Terminal, file) live in `chat.rs` because they share the
center column's frame; splitting them waits until the terminal (M3) and editor (M2) replace the
placeholders. `coris` is unchanged: it calls `coris_ui::run()`.

## Complexity Tracking

No constitution violations to justify.
