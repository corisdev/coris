# Implementation Plan: Search results to the agent, and in a tab

**Branch**: `feat/080-search-results-out` | **Date**: 2026-12-25 | **Spec**: [spec.md](./spec.md)

**Design reference**: `shoaldev/shoal-design` @ `46d598a`: `screens/SearchResults.dc.html`,
`screens/Search.dc.html`. Unchanged since, but for the move to `coris/screens/` (`1a6c3fb`).

## Summary

A new core module, `coris_project::listing`, holds a copy of a list of results: what was asked, and the
files with their lines. The Search view, the References tab and the tree of calls each make one (R1). It
builds the text for the message box and for Copy, with the 16 KB limit and the quoting (R2, R3), and the
rows of a results tab with their context lines (R7). The text is inserted at the end of the message box,
not set, because setting it drops mentions already there (R4). The results tab is a new kind of center tab
drawn row by row (R6). It searches through the same code as the Search view, whose preparation moves from
the panel to `coris_project::search` (R5).

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned in `rust-toolchain.toml`.

**Primary Dependencies**: nothing new. `regex` and `ignore` in `coris_project`; `gpui-kit` 0.13 in
`coris_ui` (`SelectableText`, `PopupMenu`, and its virtual list, not used in Coris so far).

**Storage**: none. Results tabs are not saved (spec, Edge Cases).

**Testing**: unit tests in `coris_project` (`listing`, `search`, `results`), `coris_lsp` (`calls`) and
`coris_workspace` (`nav`); GPUI window tests in `coris_ui`; the `shot` example against the design; see
[quickstart](./quickstart.md).

**Target Platform**: macOS and Linux.

**Project Type**: desktop app.

**Performance Goals**: a tab with 10,000 matches opens within 1 s in a release build (SC-005) and scrolls
without stutter (FR-009), also with context lines: about 50,000 rows.

**Constraints**: searching and reading files for context off the UI thread; a message of at most 16 KB;
results never logged; `unsafe` forbidden.

**Scale/Scope**: 10,000 matches per list, files up to 5 MiB; one center tab kind, three commands, one row menu.

## Constitution Check

*Checked before research and again after the design: passes.*

| Principle | Holds? | How |
|---|---|---|
| I. Core crates without GPUI | yes | The text, its limit, the context lines and the tab's rows are in `coris_project::listing`; what a search covers moves into `coris_project::search`. `coris_ui` draws, keeps the tab's selection and forwards. |
| II. Core logic is tested | yes | Unit tests with each core function; window tests per story (FR-013). |
| III. Untrusted until the user says | yes | Only reads files, as the search does. Lines of files are fenced, so they are neither mentions nor commands (FR-005). Nothing is sent without the user (FR-001). |
| IV. No credentials | yes | None involved. The user sees the text before it goes; nothing is logged (FR-012). |
| V. Protocols behind our own types | yes | `coris_project` does not see `coris_lsp` types: `coris_ui` turns calls into `Place`s, as it does today. |
| VI. Simplicity | yes | No crate, trait or dependency. `Listing` has three makers; the shared search has two users. |

## Project Structure

### Documentation (this feature)

```text
specs/080-search-results-out/
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── core-api.md      # coris_project, coris_lsp, coris_workspace
│   └── ui.md            # texts, commands, keys, the row menu, the tab
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/coris_project/src/listing.rs        # NEW: Listing, its text, context lines, rows (R1–R3, R7)
crates/coris_project/src/search.rs         # Request and Plan, moved out of the panel (R5)
crates/coris_project/src/results.rs        # ResultList::listing
crates/coris_project/src/references.rs     # ReferenceList::listing
crates/coris_lsp/src/calls.rs              # CallTree::direct (R1)
crates/coris_workspace/src/nav.rs          # Place::Results (R8)
crates/coris_workspace/src/menu.rs         # owner of the commands, if any is put in a menu
crates/coris_ui/src/search.rs              # working links, title button, row menu; uses Plan
crates/coris_ui/src/searching.rs           # actions; seed shared by Find in Files and the new tab
crates/coris_ui/src/results_tab.rs         # NEW: the tab, its fields, rows, find row
crates/coris_ui/src/sending_results.rs     # NEW: Shell puts a Listing into the message box (R4)
crates/coris_ui/src/references.rs          # working links; "Send to agent" for calls
crates/coris_ui/src/lsp.rs                 # the answer to a question for a tab (Refresh, R6)
crates/coris_ui/src/tasking.rs             # add_to_composer inserts instead of setting (R4)
crates/coris_ui/src/{lib,chat,groups_view,tab_menu,editor,diff_view,palette,menus,keymap_view}.rs
                                           # the new CenterTab, the commands
crates/coris_ui/src/visual.rs, examples/shot.rs   # view `results=<query>`
docs/ARCHITECTURE.md, specs/{010-search,055-find-in-folder,072-replace-in-files}/spec.md   # FR-014
```

**Structure Decision**: the existing crates. `listing` is apart from `results` because references and
calls fill it too, and because `results` is about a list that changes, `listing` about a copy that does not.

## Order of work

1. **Core for sending**: `Request` and `Plan` moved without new behaviour (the window tests of `010` and
   `055` pass unchanged); `listing` with its text; the three makers.
2. **US1**: inserting in the message box; the links of the Search view and the References tab; the
   command; the worktree line.
3. **US2**: the row menu, by pointer and Shift F10; a single match; Copy.
4. **US3**: rows and context lines in the core; the tab with search, Refresh, going to a line and back;
   Find and Copy; the two commands; references in a tab.
5. **Close**: documents (FR-014), `shot` against the design, SC-005 timing, full gates, by-hand checks.

Steps 1 to 3 ship together; step 4 can follow (spec, Assumptions). Until then "Open in editor" and "Open
New Search Editor" stay faded.

## Points of the spec to settle

The plan follows the spec as written unless this table says otherwise. The spec is brought in line in the last step. How paths of
several folders are sent is settled (spec, Session 2026-12-25).

| Where | Point | In this plan |
|---|---|---|
| Deviations, scope | `055` removed the scope; `./api` in "files to include" took its place | The tab's include field holds `./api` and can be edited there; the counts say "in api". Reword the row |
| US2.2 and FR-005 | The design draws a single match's text plain; FR-005 wants lines of files quoted | FR-005: the line is a code span after the mention (R3) |
| US1.6 | A tree of calls has several levels | The first level only: deeper ones are not callers of the symbol named (R1) |
| Design, card 3 | Code in the tab has syntax colours | Plain text with the matches marked, as in both lists; add to Deviations (R6) |

## Risks

| Risk | Handling |
|---|---|
| Moving the search's preparation changes the Search view | A task of its own, before anything new; existing tests unchanged |
| Inserting in the message box changes "Send to agent" of `033` and `077` | Same text and place; their tests stay, plus one with a mention in the draft, which is lost today |
| A file's text closes the fence and reads as the user's words | The fence is longer than any run of backticks in the text; test with fences in lines and in file names |
| The virtual list is new to Coris | Tried first in step 4 with 50,000 rows; `uniform_list` with one row height is the way back |
| A file changed since the search gives wrong context lines | A match whose line reads differently now gets none (R7) |
| `CenterTab` is matched in many files | The compiler finds the exhaustive ones; `diagram_tab` shows the others (`lib.rs`, `tab_menu.rs`, `groups_view.rs`) |

## Complexity Tracking

No violations.
