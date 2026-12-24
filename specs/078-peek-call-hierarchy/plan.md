# Implementation Plan: Peek, callers, and asking the agent for a fix

**Branch**: `feat/078-peek-call-hierarchy` | **Date**: 2026-12-24 | **Spec**: [spec.md](./spec.md)

**Design reference**: `shoaldev/shoal-design` @ `fca210c`; the four screens are the same at `d9727a1`, under
`coris/screens/`: `PeekCalls.dc.html`, `MenuBar.dc.html`, `CodeEdits.dc.html`, `Search.dc.html`.

## Summary

- **Callers**: `coris_lsp` asks for a function's callers and called functions and keeps the tree of them. The References
  tab shows that tree in place of its list.
- **Peek**: one panel, `coris_ui::peek`. In a file it stands on blank rows that the editor component can keep between
  lines, as the merge editor's boxes do. In a diff it is drawn under the line, as comments are. The places come from the
  requests of `019`, and the list at the right is the list of the References tab.
- **Diffs**: they have no cursor today, so a click sets a place in them. `coris_git` finds that line in the current file.
- **The agent's entry**: a last group in the Quick Fix menu that calls what "Send to agent" in PROBLEMS calls.

Reasons are in [research.md](./research.md) (R1–R12), types in [data-model.md](./data-model.md), functions in
[contracts/core-api.md](./contracts/core-api.md), commands and texts in [contracts/commands.md](./contracts/commands.md),
checks in [quickstart.md](./quickstart.md).

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml` (1.100.1).

**Primary Dependencies**: no new one. `lsp-types` 0.97 has the call hierarchy; `gpui-kit` 0.13 has `SpacerProvider`.

**Storage**: nothing is saved. As today, the References tab does not outlive the window.

**Testing**: unit tests in `coris_lsp`, `coris_git` and `coris_project`; integration tests against the fake server
(`coris_lsp::testing`); GPUI window tests (FR-011); an ignored test with a real rust-analyzer (SC-004) and one in a
release build (SC-003).

**Target Platform**: macOS and Linux. **Project Type**: desktop app.

**Performance Goals**: the panel shows within 100 ms of the answer for files up to 5 MiB (SC-003, release build).

**Constraints**: no command starts a server or trusts a folder; opening a menu asks no server, git or disk (`084` FR-008);
files named in answers are read off the UI thread.

**Scale/Scope**: 3 new source files, 3 commands, 1,000 calls shown per level.

## Constitution Check

*Checked before research and again after the design: no violation.*

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | The tree is in `coris_lsp::calls`, a line's place in the current file in `coris_git::diff`, the peek's places and way back in `coris_project::references`, the menu's items in `coris_workspace`. The panel draws and forwards. |
| II. Core logic is tested | yes | Tests come with each part; every story has window tests (FR-011). |
| III. Untrusted until the user says | yes | A file is lent to the servers that already run (R3). A test checks that peeking starts none. The agent's entry only fills the message box. |
| IV. No credentials | yes | None involved. Nothing is logged. |
| V. Protocols behind our own types | yes | A call keeps the server's item as the opaque `Raw` of `075`. `tests/boundary.rs` gets the new module. |
| VI. Simplicity | yes | No crate, trait or dependency. One panel for both kinds of peek and both hosts; one tab for lists and trees. |

## Project Structure

### Documentation (this feature)

```text
specs/078-peek-call-hierarchy/
├── plan.md, research.md, data-model.md, quickstart.md
├── contracts/core-api.md, contracts/commands.md
└── tasks.md                                     # made by /speckit-tasks
```

### Source Code

```text
crates/coris_lsp/src/calls.rs                    # NEW: Call, CallTree: levels, "again", rows, steps, summary (R7)
crates/coris_lsp/src/registry.rs                 # call_hierarchy, calls, lend; Offers.calls (R3, R6)
crates/coris_lsp/src/{convert,server,lib}.rs     # answers to calls; the client capability; the module
crates/coris_lsp/tests/{registry,boundary}.rs    # requests, cancelling, nothing started; the boundary
crates/coris_lsp/tests/real_calls.rs             # NEW: SC-004, ignored
crates/coris_git/src/diff.rs                     # line_now (R5)
crates/coris_project/src/references.rs           # AskedKind::{Callers, Called}; Peek: list and way back (R4)
crates/coris_workspace/src/{menu,editor_menu}.rs # Go menu; Peek › and Show Call Hierarchy; the diff's menu (R9)
crates/coris_ui/src/peek.rs                      # NEW: the panel, opening, closing, following (R1, R2, R4)
crates/coris_ui/src/{editor,diff_view,diff_comments}.rs   # its two hosts; a place and a right-click menu in diffs (R2, R5)
crates/coris_ui/src/{lsp,references}.rs          # one conversion to places; the tree in the tab (R7, R8)
crates/coris_ui/src/{code_actions,problems}.rs   # the AGENT group (R10)
crates/coris_ui/src/{menus,editor_menu,keymap_view,theme,visual,lib}.rs, examples/shot.rs
docs/ARCHITECTURE.md, specs/{019-lsp,035-menu-bar,075-lsp-code-edits}/spec.md   # FR-012
specs/{021-source-control-review,084-editor-context-menu}/spec.md               # the diff's menu; built items
```

**Structure Decision**: the tree of calls is in `coris_lsp`, beside `problem_list`, because each row holds what its
server needs to be asked again. The places of a peek stay in `coris_project::references`, whose list they use.

## Order of work

1. **US3**, on its own: requests, the tree, the tab, the command in files. It can ship first.
2. **US4**, on its own: the last group of the Quick Fix menu.
3. **US1 in files**: lending, the panel on blank rows, keys, going deeper and back.
4. **US1 in diffs**: a place in the diff, `line_now`, the panel under a line, the menu. Show Call Hierarchy works there
   from then on.
5. **US2**: the list at the right, "Open in References".
6. Documents, the comparison with the design, the real server and the release measurement.

## Risks

| Risk | Handling |
|---|---|
| Keys in the panel reach the file under it: `file_view` takes key presses for `surround`, following and places visited | The panel is a child of `file-view`, outside the element with those handlers. A window test types a bracket in the panel. |
| The panel's line is scrolled away, the panel is not drawn, and its keys go nowhere | Escape is also handled by the host while a peek is open; tested in both hosts |
| Blank rows are whole lines of the editor's text | The panel's height is a whole number of rows; other heights are not needed |
| A lent file later makes `Registry::ensure` start a server | `ensure` passes over files that are only lent; tested with a file of another language (R3) |
| rust-analyzer answers for a function's name only | The function around the cursor is asked for by its name (R6) |
| A session's worktree outside the workspace folders has no server | The edge case in the spec: a note says so. Peek then does not work in reviews of such sessions. |

## Changes made to the spec

Agreed on 2026-12-24 and written into `spec.md` (Clarifications, Session 2026-12-24): the place in a diff (FR-013), which
diffs count and where the reason shows (FR-001), a server that cannot list callers, the rows of "Called by <name>"
(US3.3), no function at the cursor (US3.8), SC-003 in a release build, and `021` and `084` in FR-012.

After `/speckit-analyze`, on the same day: which diffs count for all three commands, the size of the panel in a small
pane, a panel that closes by itself, a folded line, a change kept or rejected, and the reasons when no server can answer.

## Complexity Tracking

Nothing to justify.
