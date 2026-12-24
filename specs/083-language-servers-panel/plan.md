# Implementation Plan: Language servers panel and scrollbars in the top dropdowns

**Branch**: `feat/083-language-servers-panel` | **Date**: 2026-12-23 | **Spec**: [spec.md](./spec.md)

**Design reference**: `shoaldev/shoal-design` @ `f1d61ac`: `screens/Main.dc.html`,
`screens/CommandPalette.dc.html`.

## Summary

The menu in `coris_ui::lsp_menu` becomes a panel drawn over the window at the quick pick's place
(R1). The search field keeps the focus and a highlight moves over rows and buttons, as in the quick
pick (R2). Actions keep the panel open unless they ask or lead elsewhere (R3). Collapsed folders go
through the existing settings writer into the workspace file. `coris_workspace` turns folders into
paths and back, and rewrites them on Save As (R4, R5). One small helper puts a scrollbar on the
four top dropdowns and picks its mode: macOS only while scrolling, Linux by GNOME's setting, which GPUI
does not read (R6, R7).

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml`.

**Primary Dependencies**: nothing new. `gpui-kit` 0.13 (`component::scroll::Scrollbar`),
`coris_project::search` for the marked match.

**Storage**: `settings.lsp.collapsed_folders` in the `.coris-workspace` file. No database change.

**Testing**: unit tests in `coris_lsp` and `coris_workspace`; GPUI window tests in `coris_ui`; the
`shot` example against the design; by hand on macOS and Linux ([quickstart](./quickstart.md)).

**Target Platform**: macOS and Linux. Windows keeps the component's own rule.

**Project Type**: desktop app.

**Performance Goals**: opening, typing and scrolling under 100 ms with 50 folders of 4 servers
(SC-005).

**Constraints**: the system's scrollbar setting is read off the UI thread; `unsafe` forbidden.

**Scale/Scope**: one panel, four scrollbars, one settings key, one icon.

## Constitution Check

*Checked before research and again after the design: passes.*

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | State urgency is in `coris_lsp`, folder paths in `coris_workspace`, writing in `coris_settings`. Highlight and scrollbar mode are view state and stay in `coris_ui`, as the quick pick's highlight does. |
| II. Core logic is tested | yes | Unit tests with each core function, window tests per story (FR-014). |
| III. Untrusted until the user says | yes | The key only hides rows (FR-009). Starting still goes through `set_lsp_enabled` and its trust question. |
| IV. No credentials | yes | None involved. |
| V. Protocols behind our own types | yes | No LSP type is added to an API. |
| VI. Simplicity | yes | No crate, trait or dependency. The scrollbar helper has four uses. |

## Project Structure

### Documentation (this feature)

```text
specs/083-language-servers-panel/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── core-api.md      # coris_lsp, coris_workspace, the settings key
│   └── ui.md            # layout, keys, what closes the panel, scrollbar modes, test ids
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/coris_lsp/src/lib.rs                # Urgency, ServerState::urgency (R8)
crates/coris_workspace/src/file.rs         # collapsed folders: read, value, Save As (R4, R5)
crates/coris_ui/src/lsp_menu.rs            # becomes lsp_panel.rs: status item, panel, tests (R1–R3)
crates/coris_ui/src/scrollbars.rs          # new: the mode and the helper (R6, R7)
crates/coris_ui/src/palette.rs             # scrollbar; opening closes the other dropdowns
crates/coris_ui/src/branch_picker.rs       # scrollbar, highlight kept in view; same closing
crates/coris_ui/src/lsp_offer.rs           # says whether it showed an offer; tests follow the panel
crates/coris_ui/src/lib.rs                 # overlay in place of the backdrop, field names
crates/coris_ui/src/workspace_actions.rs   # collapsed folders loaded when a workspace opens
crates/coris_ui/src/icons/mod.rs           # View Logs glyph
crates/coris_ui/src/visual.rs, examples/shot.rs   # view `lsp-panel`
assets/icons/codicons/                     # its SVG
docs/ARCHITECTURE.md, specs/019-lsp/spec.md       # FR-015
```

**Structure Decision**: the existing crates. `lsp_menu.rs` is renamed because the menu no longer
exists; its status bar item stays in the same file.

## Order of work

1. Scrollbar helper and its use in the quick pick, branch and theme pickers (User Story 2). It stands alone.
2. Core: `Urgency`, collapsed folder paths, Save As.
3. The panel with rows, buttons, footer and closing rules (User Story 1); the old menu goes.
4. Search mark and keyboard (User Story 3).
5. Collapsed folders loaded and saved (User Story 4).
6. Documents, `shot` comparison, full gates.

## Complexity Tracking

No violations.
