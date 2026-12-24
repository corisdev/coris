# Implementation Plan: Search in the workspace

**Branch**: `feat/010-search` | **Date**: 2026-12-12 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/010-search/spec.md`

**Design reference**: `shoaldev/shoal-design` @ `caee77e` (`screens/Search.dc.html`, `screens/SettingsGeneral.dc.html`, `screens/SettingsKeymap.dc.html`). Current with the design repository's `origin/main`.

## Summary

Milestone M2, part 2. The placeholder Search tab becomes a real search:

- `coris_project::search`: a `Query` compiles to a `Matcher` (the `regex` crate for all three options); `search_folder` walks one folder with `ignore::WalkBuilder` in parallel (ignore rules on or off, `.git` always skipped, no symlinks), skips binary files and files over 5 MiB, finds matching lines, cuts long ones, and streams one `FileResult` per file until done, cancelled or at the shared 10,000 limit.
- `coris_ui::search`: a `SearchPanel` entity (field, option chips, scope menu, summary, one `uniform_list` of folder, file and match rows) that debounces typing, runs the search on the background executor and merges results in path order.
- `coris_ui::editor`: opening a match highlights every match of the file through the editor's text decorations, marks the current line through a line decoration, and shows "Match K of N" in the path bar; F4 and Shift F4 walk the result list; the status bar shows "Ln L, Col C".

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` (unchanged)

**Primary Dependencies**: New: `regex` 1 in `[workspace.dependencies]`, used by `coris_project` (already in the lock file through `gpui-component`). Existing: `ignore` 0.4 (`WalkBuilder`, `WalkParallel`), `gpui-kit` (input, text and line decorations, `uniform_list`), `futures` (result channel).

**Storage**: None. Options and scope live for the session.

**Testing**: Unit tests in `coris_project::search` on temporary directories; an ignored release test for SC-004; window tests in `crates/coris_ui/src/search.rs`.

**Target Platform**: macOS and Linux desktop

**Project Type**: Desktop application, Cargo workspace; touches `crates/coris_project`, `crates/coris_ui`, the root `Cargo.toml` and `docs/ARCHITECTURE.md`.

**Performance Goals**: SC-004: first results within 1 s on 100,000 files. The walk is parallel, a whole file is tested with one `is_match` before lines are split, and results reach the UI per file.

**Constraints**: No GPUI in the core; nothing executed or written; cancellation checked per entry.

**Scale/Scope**: Up to 10,000 listed matches.

## Constitution Check

| Principle | Status |
|---|---|
| I. Core crates without GPUI | Pass: walking and matching are in `coris_project`. |
| II. Core logic tested | Pass: every option, skip rule, the cap, cancellation and line cutting have core tests. |
| III. Untrusted repositories | Pass: the search only reads files; the walker runs no program; `.git` is never entered. |
| IV. No credentials | Pass: nothing is logged or sent. |
| V. Protocol types behind ours | Pass: no `regex` or `ignore` type in the public API; `Matcher` wraps the regex. |
| VI. Simplicity | Pass: one new dependency, used in this change and already compiled into the app. |

Re-checked after design: unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/010-search/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   └── core-api.md
└── tasks.md
```

### Source Code

```text
crates/coris_project/src/search.rs     # Query, Matcher, LineMatch, FileResult, search_folder
crates/coris_ui/src/search.rs          # SearchPanel entity and its rows
crates/coris_ui/src/editor.rs          # match highlights, current line, "Match K of N"
crates/coris_ui/src/editing.rs         # FindInWorkspace, NextMatch, PreviousMatch; opening a match
crates/coris_ui/src/right_sidebar.rs   # the Search tab renders SearchPanel
crates/coris_ui/src/status_bar.rs      # Ln L, Col C
crates/coris_ui/src/theme.rs           # MATCH_HIGHLIGHT and search sizes
crates/coris_ui/src/lib.rs             # wiring
Cargo.toml                             # regex
```

**Structure Decision**: the search core joins `coris_project`, which owns reading folders and ignore rules.
