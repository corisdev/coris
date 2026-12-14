# Implementation Plan: Application menu bar

**Branch**: `feat/035-menu-bar` | **Date**: 2026-12-14 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/035-menu-bar/spec.md`, synced to design `dae88b2`: the
menus are the operating system's own and are never drawn in the title bar.

**Design reference**: `corisdev/coris-design` @ `dae88b2`. Screens: `MenuBar.dc.html`.

## Summary

The nine menus and the macOS Coris menu are one static table in a new core module,
`coris_workspace::menu`, naming each item's GPUI action by string (R1). `coris_ui::menus` turns the
table into GPUI menus and hands them to the platform with `set_menus` on every platform (R9); macOS
draws them, Windows and Linux keep them undrawn. An item is enabled when its action has a handler
on the focus path, which is what macOS asks each time a menu opens; `Shell` registers each handler
only while its item can act, and items of features not built have no handler (R2). Shortcuts come
from the keymap (R3). Checked toggles, Open Recent and New Session in Folder are rebuilt from a small
`MenuState` when it changes (R6). The palette lists every action item as "<Menu>: <Item>" from the
same table and runs it by dispatching the same action (R10). New Session takes ⌘N / Ctrl N and Reject
agent hunk moves to ⌘⌥N / Ctrl Alt N (R4); Stop Turn has no key (R5).

About 50 items act at once (`contracts/menus.md`, "Now: yes"); the other items are placed and
disabled until the spec that owns them adds a handler.

## Technical Context

**Language/Version**: Rust, edition 2024, the toolchain pinned in `rust-toolchain.toml` (unchanged).

**Primary Dependencies**: no new dependency. GPUI's app menu API through `gpui-kit` 0.13
(`gpui_fast` 0.1.22: `Menu`, `MenuItem`, `OsAction`, `SystemMenuType`, `App::set_menus`,
`Window::is_action_available`); gpui-component's input actions (`input::Undo`, …) for the Edit items.

**Storage**: none. The menu state is derived; recents and settings are read where they live today.

**Testing**: `coris_workspace` unit tests for the table and its functions; `coris_ui` GPUI window
tests for action names, the menus handed to the test platform, availability per condition, palette
dispatch and the moved bindings (R12).

**Target Platform**: macOS (system menu bar) and Linux (no visible menu); Windows behaves as Linux.

**Project Type**: desktop application in a Cargo workspace; touches `coris_workspace`, `coris_ui`,
`docs/ARCHITECTURE.md`.

**Performance Goals**: SC-002, a menu opens within one frame: availability is a dispatch-path lookup;
`set_menus` runs only when `MenuState` changes, never per frame.

**Constraints**: constitution I (the table in a core crate, no GPUI type in it); III (opening a menu
runs nothing; Git and task items keep their owners' trust checks); no Esc binding for Stop Turn.

**Scale/Scope**: 9 menus, 150 entries, about 90 new action types (declarations only), about 50
handlers wired to existing operations.

## Constitution Check

| Principle | Check |
|---|---|
| I. Core crates do not depend on GPUI | Pass: the table names actions by string; `coris_ui` builds them. |
| II. Core logic is tested | Pass: `coris_workspace::menu` ships with unit tests (order, owners, titles, macOS layout). |
| III. Repository code is untrusted | Pass: no item runs folder code beyond what its owner already does with its own checks. |
| IV. No credentials | Pass: Help links carry no query string (FR-013). |
| V. Protocol types stay inside | Pass: no protocol type involved. |
| VI. Simplicity | Pass: one module per side, no trait; actions declared with the existing `actions!` macro. The ~90 handler-less actions are the price of FR-008 (disabled, never hidden) under GPUI's per-action availability; they are one-line declarations. |

Re-checked after Phase 1: unchanged.

## Project Structure

### Documentation (this feature)

```text
specs/035-menu-bar/
├── spec.md
├── plan.md              # this file
├── research.md          # R1–R12
├── data-model.md
├── quickstart.md
├── contracts/
│   └── menus.md         # every item, its action, whether it acts now, and when
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/coris_workspace/src/
├── lib.rs               # pub mod menu
└── menu.rs              # NEW: the table, for_platform, palette_title, palette_entries + tests

crates/coris_ui/src/
├── menus.rs             # NEW: menu actions, MenuState, building GPUI menus, set_menus, handlers' helpers + window tests
├── lib.rs               # Shell: conditional on_action handlers, MenuState sync, init
├── palette.rs           # commands from the table; duplicates removed
├── agent_sessions.rs    # StopTurn, MarkSessionDone actions; NewSession ⌘N / Ctrl N; Reject moved
├── keymap_view.rs       # catalogue rows for the new bound actions
└── terminals.rs         # Ctrl N kept for the program in a focused terminal (Linux)

docs/ARCHITECTURE.md     # coris_workspace::menu and the menu data flow
```

**Structure Decision**: the existing crates; one new module on each side of the GPUI boundary.

## Complexity Tracking

None.
