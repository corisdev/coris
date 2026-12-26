# Implementation Plan: Browser check

**Branch**: `feat/088-browser-check` | **Date**: 2026-12-26 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/088-browser-check/spec.md`

**Design reference**: `shoaldev/shoal-design` @ `94ba595`: `screens/BrowserCheck.dc.html` cards 1–12.

## Summary

The open questions are answered (research R1, R3, R4): both agents pass a tool's picture on, Codex in a place Coris does not read yet;
the server and its window end with the session. Pictures become a part of a tool call in `coris_agent`. A module `mcp::browser` holds the
request, the offer and the warning. The running chip learns whether its port answers. No browser code comes into Coris.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml`.

**Primary Dependencies**: none new. `image`, in the workspace for `coris_ui`, is used in `coris_agent` too and gains the features `jpeg`,
`webp` and `gif`, which GPUI already turns on (R6).

**Storage**: two fields in a tool call's saved entry; a table `mcp_browser` in the state database, schema 17 (R7, R10).

**Testing**: `cargo test` with the fake agent; GPUI window tests; one ignored test with the real adapter ([quickstart](./quickstart.md)).

**Target Platform**: macOS and Linux; nothing that is harder on Windows.

**Project Type**: desktop app (Cargo workspace).

**Performance Goals**: a session with 50 pictures opens and scrolls as one without (SC-006).

**Constraints**: pictures are decoded and ports asked off the interface's thread; at most 16 pictures decoded in a window.

**Scale/Scope**: 100 pictures or 50 MB in a session; four user stories.

## Constitution Check

*Checked before research and again after the design: passes.*

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | Request, offer, warning, limits and ports are in `coris_agent`, `coris_project` and `coris_workspace`. `image` has no GPUI. |
| II. Core logic is tested | yes | Quickstart's table; window tests of FR-013. |
| III. Untrusted until the user says | yes | The button writes text and nothing else. The server goes through the trust question of `051`. The mark is in the state database, never in a settings layer. Pictures come from the answer only and are limited before they are decoded. |
| IV. No credentials | yes | None involved. The warning stands where a browser could be signed in. Pictures are not logged. |
| V. Protocols behind our own types | yes | `rawOutput` is read in `acp`; `ToolPicture` and `McpCall` are Coris's. |
| VI. Simplicity | yes | Two modules, no trait, no new crate or dependency. |

## Project Structure

### Documentation (this feature)

```text
specs/088-browser-check/
├── spec.md
├── plan.md
├── research.md            # R1–R10
├── data-model.md
├── contracts/{wire,core-api,ui}.md
├── quickstart.md
└── tasks.md
```

### Source Code (repository root)

```text
crates/coris_agent/src/
├── pictures.rs                            # NEW: ToolPicture, limits, first frame
├── mcp/browser.rs                         # NEW: request, offer, warning
├── mcp.rs                                 # AddKind::Browser
├── acp/{v1,v2}.rs                         # pictures, rawOutput, McpCall, mcp_stdio
├── conversation.rs                        # the two fields, the oldest dropped
├── transcript.rs                          # a line for a picture
└── testing.rs                             # a step with a picture
crates/coris_agent/tests/acp_versions.rs   # ignored: one real picture
crates/coris_project/src/worktree_config.rs# port_answers, command_of
crates/coris_workspace/src/state.rs        # mcp_browser
crates/coris_ui/src/
├── tool_pictures.rs                       # NEW: drawing, decoding, large view
├── browser_check.rs                       # NEW: request, offer, lines over the message box
├── worktree_run.rs                        # the chip and its menu
├── chat.rs                                # the row of an MCP call, its picture
├── mcp_popover.rs, palette.rs, mcp_view.rs, dialog.rs   # "Browser" in Add server, the warning
├── menus.rs, session_menu.rs              # the command
└── visual.rs                              # views for screenshots
docs/ARCHITECTURE.md
specs/{027,051,065}-*/spec.md
site/content/docs/                         # worktrees, MCP servers
```

**Structure Decision**: the browser is one kind of MCP server, so its rules stand under `mcp`. Pictures belong to every tool and stand
beside `conversation`.

## Design notes

**The request first, then the offer.** A press always puts the text in the message box. What is missing shows above it. So adding,
trusting and reloading need not remember anything (FR-010).

**The chip belongs to the working copy**, not to the session that pressed Run: two sessions in one copy show the same (spec, edge case).

**A picture in a closed group stays in view.** Groups close when the agent goes on; a picture that hides with them is no evidence.

**Room before pixels.** Width and height are read when the picture arrives, so its room is there before it is decoded.

## Order of work

1. **US3**, useful alone: `pictures`, the ways in, saving, drawing; then the real test.
2. **US1**: ports, chip, request, menu, palette.
3. **US2**: the mark, the entry in both forms, the offer. **US1 and US2 ship together.**
4. **US4**: the lines.
5. Documents (FR-014), gates, screenshots, checks by hand.

## Risks

| Risk | Handling |
|---|---|
| Codex was read, not tried | Quickstart, by hand 3. If it fails there, the step still says what the agent did |
| `@latest` changes options or texts | The warning also covers `--config`; a refusal it words differently only loses the line, the agent still reports it |
| Two sessions can each open a window | True of every server; the site's page says it |
| An older Coris reads a session with pictures | It ignores the two fields |

## Spec adjustments found while planning

Made in `spec.md`, marked "Planning, 2026-12-26":

1. The assumptions "not tried yet" and "may have to be downloaded" are replaced by R1, R3 and R4.
2. `--config` and the variables of the options are warned about too (R5).
3. A picture stays in view when its group of steps closes.
4. The limits of R6.

## Complexity Tracking

No violation.
