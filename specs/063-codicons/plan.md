# Implementation Plan: Codicons everywhere

**Branch**: `feat/063-codicons` | **Date**: 2026-12-22 | **Spec**: [spec.md](./spec.md)

## Summary

Every interface icon becomes a VS Code Codicon, as the design does since `3f880c2`. The app
already draws Codicons in the right sidebar through `icons::Codicon`; this change makes that the
only way. The 189 Lucide `IconName` uses in `coris_ui` move to `Codicon` by the table of
[contracts/icons.md](contracts/icons.md); `Codicon` implements the kit's `IconNamed` so buttons
take it directly; `Assets::load` answers the paths that the kit's dialog, button and input ask for
with codicons; the Commands button keeps the design's own drawing. Two tests prove no Lucide icon
is left.

## Technical Context

**Language/Version**: Rust, edition 2024 (unchanged). **Dependencies**: none new; 44 more
codicon SVGs vendored from `microsoft/vscode-codicons` `main` (CC BY 4.0, licence already in
`assets/icons/codicons/LICENSE`). **Storage**: none. **Testing**: `cargo test -p coris_ui`
(asset and source tests, existing window tests updated where they name an icon); shots against
the design. **Platform**: macOS and Linux, nothing platform-specific. **Scope**: `coris_ui` only
(29 files), `assets/icons/`, `assets/icons/README.md`.

## Constitution Check

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Only `coris_ui` changes. |
| II. Core logic is tested | yes | No core logic; asset and source tests cover the icon tables (research R5). |
| III. Untrusted until the user says | n/a | |
| IV. No credentials | n/a | |
| V. Protocols behind our own types | n/a | |
| VI. Simplicity | yes | No new type or crate: `Codicon` exists; `widgets::icon` and `ExtraIcons` are removed, leaving one helper and one icon table. |

No violation. Re-checked after design: unchanged.

## Decisions

Details and alternatives in [research.md](research.md).

- **D1. One icon type.** `Codicon` (`coris_ui/src/icons/mod.rs`) gains the variants the table
  needs and `impl IconNamed`. `widgets::icon` is removed; its callers call `icons::codicon` with
  the same size and colour token. `ExtraIcons` is removed (R2).
- **D2. Kit icons by path.** `assets.rs` keeps a table from the kit's icon paths (taken from
  `IconName::path()`, not typed) to codicons and answers them before anything else; the fallback to
  the kit's Lucide bundle is removed (R3).
- **D3. Per-site names** follow [contracts/icons.md](contracts/icons.md); the screen wins over the
  table when they disagree (R4).
- **D4. Spinners** draw `Codicon::Loading` through the existing `widgets::spinning`.
- **D5. Commands button.** `assets/icons/commands.svg` from `Main.dc.html`, as
  `Codicon::Commands`, outside the codicons folder (R6).
- **D6. Proof.** A source test fails on any `IconName` in `coris_ui` or `coris`; an asset test
  loads every `Codicon` and every component path (R5).
- **D7. Docs.** `assets/icons/README.md`: Codicons are the only interface set; the list of icons
  fetched on 2026-12-22; the Commands drawing. `docs/ARCHITECTURE.md` does not describe icons and
  does not change.

## Project Structure

### Documentation (this feature)

```text
specs/063-codicons/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/icons.md
└── tasks.md             # /speckit-tasks
```

### Source Code

```text
assets/icons/
├── README.md                  # updated (D7)
├── commands.svg               # new (D5)
└── codicons/*.svg             # + the codicons the table adds
crates/coris_ui/src/
├── icons/mod.rs               # Codicon variants, IconNamed, Commands (D1, D5)
├── assets.rs                  # component path table, ExtraIcons removed, tests (D2, D6)
├── widgets.rs                 # widgets::icon removed; spinning unchanged
└── composer.rs, chat.rs, subagents.rs, tasks_panel.rs, palette.rs, new_session.rs,
    graph_view.rs, mcp_popover.rs, git_settings_view.rs, dialog.rs, timeline_panel.rs,
    rebase_view.rs, toast.rs, sessions.rs, mcp_view.rs, title_bar.rs, question_card.rs,
    editor.rs, context_panel.rs, lsp_menu.rs, history.rs, diff_view.rs, banner.rs,
    agent_usage.rs, visual.rs, session_menu.rs, general_view.rs   # names only (D3)
```

**Structure Decision**: all in `coris_ui`; no crate added.

## Check by hand

2026-12-22: shots of `files` and `changes` put next to `Main.dc.html`: title bar, Sessions header,
center tabs, Source Control toolbar and Commit, activity bar and status bar draw codicons. Not yet
walked through: the six by-hand steps of `quickstart.md` (dialog, selects, spinner and Stop, editor
find, a notification, the dirty tab).

## Complexity Tracking

None.
