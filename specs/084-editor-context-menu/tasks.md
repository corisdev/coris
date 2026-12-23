# Tasks: The editor's context menu, with VS Code's names (084)

**Input**: [spec.md](./spec.md), [plan.md](./plan.md), [research.md](./research.md) (R1–R8),
[data-model.md](./data-model.md), [contracts/core-api.md](./contracts/core-api.md),
[contracts/commands.md](./contracts/commands.md), [quickstart.md](./quickstart.md)

**Tests**: required by FR-020 to FR-022 and the constitution. A core task includes its unit tests;
each story ends with its window tests.

**Format**: `[ID] [P?] [Story?] Description`. **[P]**: other files than the tasks beside it, and
nothing unfinished needed.

## Phase 1: Setup

- [X] T001 Work on branch `feat/084-editor-context-menu` (CONTRIBUTING.md), made from the commit that holds the References tab (`019`), and check that `cargo test -p coris_workspace -p coris_project -p coris_lsp -p coris_ui` passes before any change in `crates/`

## Phase 2: Foundational

None. US2, US3 and US4 each add to what US1 builds; see Dependencies.

## Phase 3: User Story 1 — The commands Coris has, in the menu (P1) 🎯 MVP

**Goal**: a right-click shows the commands that exist today, in FR-002's groups, with their keys.

**Independent test**: with the fake language server on, right-click a symbol: every item shows in
order, and each does what its key or menu-bar entry does.

- [ ] T002 [P] [US1] Create `crates/coris_workspace/src/editor_menu.rs` with `Entry`, `groups` and `Place`, exported from `crates/coris_workspace/src/lib.rs`: the items of `contracts/commands.md` whose action exists today. Rules as in `data-model.md` `Place.definition`, `Place.references`, `Place.selection` (Cut and Copy only, for now), `Place.read_only` and `Place.repository`. Unit tests: all facts true, each false in turn, no empty group, the order of FR-002, no "Show Code Actions" (FR-003)
- [ ] T003 [P] [US1] `Offers` with `data-model.md` `Offers.definition` and `Offers.references`, and `Registry::offers(path)` in `crates/coris_lsp/src/registry.rs`, exported from `crates/coris_lsp/src/lib.rs`; a capability announced as `false` is not offered (R4). Unit tests with the fake server: all, one `false`, none, no server, server not ready
- [ ] T004 [US1] Create `crates/coris_ui/src/editor_menu.rs` (module in `crates/coris_ui/src/lib.rs`): `Shell::open_editor_menu(id, at)` gathers `Place` from memory only (R8: `blame.docs`, else the paths of the known repositories), builds a `PopupMenu` from `groups` with `cx.build_action`, the editor's focus handle as action context, scrollable and no taller than the window; keeps it with its place and dismiss subscription (`data-model.md`, "The open menu"), and takes the focus. Drop it when its file's tab closes
- [ ] T005 [US1] In `crates/coris_ui/src/editor.rs`, let the `context_menu` closure call `open_editor_menu` at the pointer and return the empty `NativeMenu` (R1), and remove the `default_context_menu` use; draw the open menu in the overlay of `crates/coris_ui/src/lib.rs` beside `tab_menu`. Keep `COPY_REMOTE_URL` in `crates/coris_ui/src/tab_menu.rs` equal to the core's label
- [ ] T006 [US1] Compare the menu with a tab's context menu in the real window or with the `shot` example (width, row height, colors, line between groups; one dark and one light theme) and adjust in `crates/coris_ui/src/editor_menu.rs`. If it cannot come close, draw the rows as `crates/coris_ui/src/tab_menu.rs` does and add the arrow keys, Enter and Escape (plan, Risks)
- [ ] T007 [US1] Window tests in `crates/coris_ui/src/editor_menu.rs` for US1.1–1.9 and the edge cases: a click outside and inside the selection; server on, and no server; read-only; outside a repository; Cut and Change All Occurrences picked with the mouse and with Enter; a key changed in `keymap.json`; Escape gives the focus back; the file in two groups, clicked in the one that was not active; a low window; the tab closed while the menu is open

**Checkpoint**: US1 works alone and can ship.

## Phase 4: User Story 2 — One name for each command (P1)

**Goal**: the names of FR-010 in the menu bar, palette, Keymap and context menu.

**Independent test**: the test of T012 passes, and typing "go to references" or "change all
occurrences" in the palette finds the renamed commands.

- [ ] T008 [P] [US2] In `crates/coris_workspace/src/menu.rs`, rename Go to References to Find All References (action name unchanged, FR-013) and add `OTHER_NAMES`, which `palette_entries` puts in the aliases: the "Also found by" column of `contracts/commands.md`. Update its layout test; unit tests for the three other names
- [ ] T009 [P] [US2] In `crates/coris_ui/src/keymap_view.rs`, write every label of `CATALOGUE` in title case with its words unchanged, except Find All References, and add Toggle File Blame (FR-010, FR-011); update the tests there that read a label
- [ ] T010 [P] [US2] The second keys of the commands that exist (R7): `shift-alt-f12` for Find All References in `crates/coris_ui/src/menus.rs`, and `ctrl-f2` / `cmd-f2` for Select All Occurrences in `crates/coris_ui/src/edit_commands.rs`, each bound before today's key
- [ ] T011 [US2] Look for the old names in texts, tooltips and tests of `crates/` and change them
- [ ] T012 [US2] Tests in `crates/coris_ui/src/editor_menu.rs`: each entry of the context menu against the menu bar, the palette and `CATALOGUE`, allowing only the differences of FR-009 (FR-021); US2.1 and US2.2 in the palette; US2.3, title case and search in any case; US2.4, a `keymap.json` that binds `menu::GoToReferences`; both keys act and today's key is the one shown

**Checkpoint**: US1 and US2 work; this is the first release worth shipping.

## Phase 5: User Story 3 — Type definitions and implementations (P2)

**Goal**: three new commands on the same path as definitions and references.

**Independent test**: with the fake server, go from a variable to its type, and list two
implementations.

- [ ] T013 [P] [US3] `type_definition` and `implementation` in `crates/coris_lsp/src/registry.rs` through `locations_request`, `data-model.md` `Offers.type_definition` and `Offers.implementation`, both client capabilities with `linkSupport` in `crates/coris_lsp/src/server.rs`, and both in the default capabilities of the fake server in `crates/coris_lsp/src/testing.rs`. Unit tests: one place, several, links, empty, `false`, a stale version
- [ ] T014 [P] [US3] `AskedKind::TypeDefinitions` and `AskedKind::Implementations` with `heading` and `one` in `crates/coris_project/src/references.rs`; the words of `data-model.md` `AskedKind`. Unit test for all four
- [ ] T015 [US3] In `crates/coris_ui/src/references.rs`, take the words from the core in the four places that match on the kind
- [ ] T016 [US3] In `crates/coris_ui/src/lsp.rs`, let `lsp_go_to` take the kind, replace `again: bool` with `data-model.md` "Show" (`Go`, `List`, `Again`; R5), and add the notices of `contracts/commands.md`; change the callers in `crates/coris_ui/src/menus.rs`, `crates/coris_ui/src/references.rs` and `crates/coris_ui/src/visual.rs`
- [ ] T017 [US3] The actions `GoToTypeDefinition`, `GoToImplementations` and `FindAllImplementations`: handlers and the key of Go to Implementations in `crates/coris_ui/src/menus.rs`, the two Go menu items in `crates/coris_workspace/src/menu.rs`, Find All Implementations in `COMMANDS` of `crates/coris_ui/src/palette.rs`, all three in `CATALOGUE` of `crates/coris_ui/src/keymap_view.rs`, and their entries in `crates/coris_workspace/src/editor_menu.rs` with `data-model.md` `Place.type_definition` and `Place.implementation`, filled in `crates/coris_ui/src/editor_menu.rs`
- [ ] T018 [US3] Window tests in `crates/coris_ui/src/lsp.rs` for US3.1–3.7: Go Back after each jump; one and several; Find All with one; asking again and F4 on implementations; a server that offers part (menu and notice); no result; no server started by any of them (FR-017)

**Checkpoint**: US3 works with the menu of US1.

## Phase 6: User Story 4 — Put code in the chat (P2)

**Goal**: a selection, a file, or a request to explain, in the message box and not sent.

**Independent test**: with a session open, add a selection, a file, then Explain: the box holds all
three and no message was sent.

- [ ] T019 [US4] In `crates/coris_ui/src/mention_menu.rs`, let `append_range_mention` take optional lines and make a `File` mention without them; in `crates/coris_ui/src/problems.rs`, turn the body of `send_problem_to_agent` into `mention_in_chat(path, lines, tail)`, which it calls (R6). In the New session box write the path from the workspace folder; update the test of "Send to agent" with no session
- [ ] T020 [US4] The actions `AddFileToChat`, `AddSelectionToChat` and `ExplainSelection` in `crates/coris_ui/src/edit_commands.rs`, registered as `contracts/commands.md` says, with lines from `Editors::selected_lines`; the three in `COMMANDS` of `crates/coris_ui/src/palette.rs` and `CATALOGUE` of `crates/coris_ui/src/keymap_view.rs`; their entries in `crates/coris_workspace/src/editor_menu.rs`, by `data-model.md` `Place.selection`
- [ ] T021 [US4] Window tests in `crates/coris_ui/src/editor_menu.rs` for US4.1–4.7: the mention's file and lines, a selection that ends at the start of a line, several selections, text already in the box, no session, Explain disabled without a selection, and nothing sent and no agent started in any of them (SC-005)

**Checkpoint**: all stories work.

## Phase 7: Polish and close

- [ ] T022 [P] Update `docs/ARCHITECTURE.md`: `editor_menu` in the `coris_workspace` row, the editor's menu and the new list kinds in the editor and LSP sections
- [ ] T023 [P] Update the specs that name these commands or this menu (FR-023): `specs/017-settings-keymap/spec.md`, `specs/019-lsp/spec.md` (also the path in the New session box), `specs/035-menu-bar/spec.md` and `specs/035-menu-bar/contracts/menus.md`, `specs/057-workbench-feedback/spec.md`, `specs/068-editor-commands/spec.md`
- [ ] T024 Measure SC-002 with a language server that does not answer (the fake one with `hang`): the menu shows within 100 ms of the click; a test in `crates/coris_ui/src/editor_menu.rs` that opening it sends no request
- [ ] T025 Go through "By hand" in `specs/084-editor-context-menu/quickstart.md` with a real rust-analyzer on a test folder; check the fixed symbols of SC-004, and write down what was not checked
- [ ] T026 Run the gates: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`; set the status in `specs/084-editor-context-menu/spec.md`

## Dependencies

```text
T001 ─► US1 (T002, T003 ─► T004 ─► T005 ─► T006 ─► T007)
             ├─► US2 (T008, T009, T010 ─► T011 ─► T012)
             ├─► US3 (T013, T014 ─► T015 ─► T016 ─► T017 ─► T018)
             └─► US4 (T019 ─► T020 ─► T021)
        all ─► Close (T022, T023 ─► T024 ─► T025 ─► T026)
```

- US2, US3 and US4 need only US1. They edit some of the same files (`keymap_view.rs`, `palette.rs`,
  `editor_menu.rs`), so one person does them one after the other, in this order.
- With US2 done first, T012's test also checks the names that US3 and US4 add.
- T013 and T014, and T019, do not need US1 and can start early.

## Parallel examples

- **US1**: T002 (`coris_workspace`) and T003 (`coris_lsp`).
- **US2**: T008 (`coris_workspace`), T009 (`keymap_view.rs`) and T010 (`menus.rs`, `edit_commands.rs`).
- **US3**: T013 (`coris_lsp`) and T014 (`coris_project`).
- **US4**: none; its tasks build on each other.
- **Close**: T022 and T023. The three gates of T026 share the build folder, so `fmt` can run beside
  the others, while `clippy` and `test` wait for each other's lock.

## Implementation strategy

1. **MVP**: US1. The menu is useful with the commands that exist.
2. **First release**: US1 and US2, since US1 already shows a new name that the other places lack.
3. Then US3 and US4, each shippable alone.

Run `cargo test` and `clippy` for the crate touched after each task, and the full gates at each
checkpoint that ships.
