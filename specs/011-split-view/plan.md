# Implementation Plan: Split view

**Branch**: `feat/011-split-view` | **Date**: 2026-12-13 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/011-split-view/spec.md`, clarified on 2026-12-13. It also completes `027-agent-sessions` T053 (each Chat pane bound to its own session) and with it milestone M6.

**Design reference**: `shoaldev/shoal-design` @ `ec65498`. Screen: `screens/Split.dc.html`.

## Summary

The center column's Chat tab can show two panes side by side, each bound to one agent session. A chat session's pane shows its conversation and composer; a terminal session's pane shows its terminal. Part A (layout) and Part B (live sessions) are built together: the sessions of `027` already exist, so there is no sample-data stage.

- **`coris_workspace`**: `Layout.split: Option<SplitLayout>` saves the split and the session in each pane with the workspace layout (FR-010), with a round-trip test.
- **`coris_ui`**:
  - a new module `split` holds `Split` (the other pane's session, which pane has focus, whether the right sidebar is shown), the pane header, and the Shell methods: Split right, Close split, Show sidebar, focus a pane, save and restore;
  - `chat.rs` renders the chat of a given session (not only the selected one) and, in a pane, leaves out its title row, which the pane header replaces;
  - `terminals.rs` records which session a terminal tab runs, so a terminal session's pane shows it;
  - the tab bar's "Split right" works; in the split it reads "Close split" and "Show sidebar";
  - the status bar shows "2 panes" and each pane's branch;
  - the permission-elsewhere dialog is not raised for a session that a pane shows.

The focused pane's session is `AgentSessions::selected`, so everything that already follows the selected session (the sidebar highlight, the status bar, New session's folder, the history's "This folder") follows the focused pane without change (research R1).

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` (unchanged).

**Primary Dependencies**: none new. `gpui-kit` as before.

**Storage**: the `layout` table of the state database, through `Layout`'s JSON (a new optional field; old layouts load with no split).

**Testing**:
- `coris_workspace` unit test: `SplitLayout` round trip; a layout without the field loads with `split: None`.
- `coris_ui` window tests with the fake agent (research R6):
  - Split right shows two equal panes with 30-high headers, hides the right sidebar, and puts the next running session on the right (or the same one when alone);
  - Close split returns one pane and the sidebar as it was; no session stops;
  - Show sidebar brings the sidebar back while both panes stay;
  - clicking a pane focuses it; a session chosen in the sidebar goes to the focused pane;
  - a permission request in the right pane shows there, no dialog is raised, and the decision goes to that session only;
  - a terminal session's pane shows its terminal;
  - both panes on one session render;
  - the split and its sessions are restored after reopening.

**Target Platform**: macOS and Linux desktop.

**Project Type**: desktop application in a Cargo workspace. Touches `crates/coris_workspace`, `crates/coris_ui`, `docs/ARCHITECTURE.md`, and `specs/027-agent-sessions` (T053 and its deviation row).

**Performance Goals**: both panes repaint from the same session events; nothing waits on the other pane (SC-004). No extra work when not split.

**Constraints**: at most two panes (FR-005). Pane widths equal within 1 px (SC-002). No new dependency.

**Scale/Scope**: one new UI module (~300 lines with tests), small changes in `chat.rs`, `terminals.rs`, `status_bar.rs`, `lib.rs`, `workspace_actions.rs`, `agent_sessions.rs`, and one field in `coris_workspace`.

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle | Status |
|---|---|
| I. Core crates without GPUI | Pass. The saved shape is a plain serde struct in `coris_workspace`; pane state and rendering stay in `coris_ui`, beside the session selection that already lives there. |
| II. Core logic tested | Pass. `SplitLayout` round trip in `coris_workspace`; interactive behavior (focus, selection, permission routing) by window tests. |
| III. Untrusted code | Pass. No new execution. Permission decisions in a pane go to that pane's session; nothing is approved for the user (FR-008). |
| IV. No credentials | Pass. Nothing new is stored but session ids. |
| V. Protocol types contained | Pass. `SplitLayout` stores session ids as strings; no ACP type crosses a crate. |
| VI. Simplicity | Pass. No new crate, trait or dependency. One struct for the split; the focused pane reuses the existing selection. |

Re-check after Phase 1: unchanged, all pass.

## Project Structure

### Documentation (this feature)

```text
specs/011-split-view/
├── plan.md              # This file
├── research.md          # Decisions R1–R7
├── data-model.md        # Split, SplitLayout, TerminalTab.session
├── quickstart.md        # How to check the feature by hand and by test
├── contracts/
│   └── ui.md            # Element ids, actions, keys, Shell methods
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/
├── coris_workspace/src/lib.rs        # Layout.split, SplitLayout
└── coris_ui/src/
    ├── split.rs                      # new: Split, pane header, Shell split methods, tests
    ├── chat.rs                       # chat of a given session; tab bar buttons
    ├── terminals.rs                  # TerminalTab.session
    ├── agent_sessions.rs             # set the terminal's session; no dialog for a shown session
    ├── status_bar.rs                 # "2 panes", branches
    ├── workspace_actions.rs          # save/restore the split
    ├── theme.rs                      # PANE_HEADER_HEIGHT
    └── lib.rs                        # Shell.split, render the panes, hide the right sidebar
```

**Structure Decision**: one new module in `coris_ui`, following the per-area modules there (`history.rs`, `agent_usage.rs`).

## Complexity Tracking

No constitution violations.
