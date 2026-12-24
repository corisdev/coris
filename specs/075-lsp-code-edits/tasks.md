# Tasks: Quick fixes, rename and format from the language server (075)

**Input**: [spec.md](./spec.md), [plan.md](./plan.md), [research.md](./research.md) (R0–R18),
[data-model.md](./data-model.md), [contracts/core-api.md](./contracts/core-api.md),
[contracts/commands.md](./contracts/commands.md), [quickstart.md](./quickstart.md)

**Tests**: required by FR-017, FR-019 and the constitution. A core task includes its unit tests; each story
ends with its window tests.

**Format**: `[ID] [P?] [Story?] Description`. **[P]**: other files than the tasks beside it, and nothing
unfinished needed.

## Phase 1: Setup

- [X] T001 Work on branch `feat/075-lsp-code-edits` (CONTRIBUTING.md), and check that `cargo test -p coris_lsp -p coris_project -p coris_settings -p coris_workspace -p coris_ui` passes before any change in `crates/`
- [X] T002 Try the two open points of the component in a throwaway change to `crates/coris_ui/src/lsp.rs` and `crates/coris_ui/src/editor_menu.rs`: keep its diagnostic popover away while the underlines stay (R9), and a disabled two-line row in `PopupMenu` with the first entry selected by `SelectDown` (R8). Write what was seen, and the fallback if one is needed, into `specs/075-lsp-code-edits/research.md`; correct T016 (menu) and T020 (hover) to match; drop the throwaway code

## Phase 2: Foundational (blocks every story)

- [X] T003 In `crates/coris_lsp/src/testing.rs`, replies picked by call number, and server requests sent before, during or after a command, whose answers `Recorder` keeps (R18), with a test of each
- [X] T004 Create `crates/coris_lsp/src/change.rs`, exported from `crates/coris_lsp/src/lib.rs` and in `PUBLIC` of `crates/coris_lsp/tests/boundary.rs`: `Snapshot`, `Seen`, `Refused`, and the conversion of a `WorkspaceEdit` by `data-model.md` `Change.files`, `data-model.md` `FileEdits.path`, `data-model.md` `FileEdits.edits` and `data-model.md` `FileEdits.seen` (R1). Unit tests: `changes` and `documentChanges`; several edits at one place kept in order; text beyond ASCII; CRLF; a byte order mark; each value of `Refused`; an open file whose version differs or is named otherwise by the server; a closed file written at or after the request
- [X] T005 In `crates/coris_lsp/src/diagnostics.rs` and `crates/coris_lsp/src/convert.rs`, the opaque `Raw`, and `data-model.md` `Diagnostic.raw` filled with the original (R6). Unit test: `data` of a diagnostic comes back unchanged
- [X] T006 In `crates/coris_lsp/src/server.rs` and `crates/coris_lsp/src/registry.rs`, the capabilities of R5 except snippets and signature help, and `data-model.md` `Offers.code_action`, `Offers.rename`, `Offers.format` and `Offers.format_selection` by server order (R17). Tests in `crates/coris_lsp/tests/registry.rs`: what `initialize` sends, with empty `resourceOperations`; offers with two servers, one starting, one stopped
- [X] T007 In `crates/coris_lsp/src/server.rs` and `crates/coris_lsp/src/registry.rs`, `run_command`, `LspEvent::ApplyEdit` and `data-model.md` `ApplyReply` (R4, needs T003–T006). Tests in `crates/coris_lsp/tests/registry.rs` for SC-004: a request to change files before, during and after a command, and from another server; a dropped reply answers `applied: false`; a command the server does not list is not sent
- [X] T008 [P] Create `crates/coris_project/src/change.rs`, exported from `crates/coris_project/src/lib.rs`: `FileChange`, `Prepared`, `check_place`, `prepare`, `to_raw` and `changed_since` (R1, R2 steps 1 and 2, `contracts/core-api.md`), sharing reading and its reasons with `crates/coris_project/src/replace.rs`. Unit tests: each reason of `data-model.md` `FileError`, the new ones too, with those of the place also from `check_place` alone; files changed before, at and after a time, and ignored ones; `.git` at any depth; a directory that is a link out of the folder; two workspace folders; mixed endings, a byte order mark, no final newline
- [X] T009 In `crates/coris_project/src/change.rs`, `write_all` and `put_back` with `data-model.md` `Written.disk` and `Failed.left` (needs T008). Unit tests for SC-003: a write that fails at the first, a middle and the last file leaves every byte as before; a file changed by something else after our write is left alone and named; `UndoText` with `undo_file` gives the same bytes back
- [X] T010 Create `crates/coris_ui/src/changing.rs` (module in `crates/coris_ui/src/lib.rs`): `Waiting` on the shell, at most one, dropped to cancel (`data-model.md` `Waiting.task`); its text and Cancel in `crates/coris_ui/src/status_bar.rs` after one second (R16); and the message after 10 seconds (FR-015)
- [X] T011 In `crates/coris_ui/src/changing.rs` and `crates/coris_ui/src/editor.rs`, run a `Change` by R2: `check_place` for every file, tabs with unsaved edits too; closed files in the background, then all tabs checked, written and changed in one turn; a change of only the file it was asked in is a tab edit left unsaved (FR-004); a flag for callers that always take the long way (rename). Emit `Saved` for written files and do not set `own_text`, so the change is the user's (needs T004, T009, T010)
- [X] T012 In `crates/coris_ui/src/changing.rs` and `crates/coris_ui/src/replacing.rs`, fill `data-model.md` `Shell.replacing.last` and use the runner of `072` for Undo; local history through `record_all`; the reason "nothing was changed in files"; the messages for changed, refused, out of date and put back failed (`contracts/commands.md`), with unit tests of the texts for one and many (R3)
- [X] T013 In `crates/coris_ui/src/lsp.rs`, answer `LspEvent::ApplyEdit` through T011 (R4). Window tests in `crates/coris_ui/src/changing.rs`: closed, clean and unsaved files in one change; an unsaved tab outside the workspace or under `.git`, after which nothing differs; Undo from the message and the palette, one undo step per tab; a tab edited while files are written, after which no file differs; a read-only tab; an input method composing; a server that asks by itself changes neither disk nor tab (SC-004); an agent's lines and review unaffected; 20 open tabs in one turn, timed, the result in `specs/075-lsp-code-edits/research.md`

**Checkpoint**: a change from the test server is made in all files or in none, and undone. Nothing in the
interface asks for one yet.

## Phase 3: User Story 1 — Fix a problem where it is shown (P1) 🎯 MVP

**Goal**: the light bulb and the Quick Fix menu.

**Independent test**: use `HashMap` without importing it, press the Quick Fix key on the error, pick the
import: the line is added and the error goes away.

- [X] T014 [US1] Create `crates/coris_lsp/src/actions.rs`, exported and in `PUBLIC` of `crates/coris_lsp/tests/boundary.rs`: `Action` and its order by `data-model.md` `Action.group`, `Action.preferred` and `Action.disabled`, with `merge` for several servers (R7). Unit tests: kinds and sub-kinds, no kind, `source*`, a bare command, order with two servers
- [X] T015 [US1] In `crates/coris_lsp/src/registry.rs`, `code_actions` and `pick_action` with `Picked`, change before command (`contracts/core-api.md`, needs T014). Tests in `crates/coris_lsp/tests/registry.rs`: the original diagnostics in the context; the nearest problem of the line; only quick fixes; one of two servers failing or hanging, the other's answer free at once; an entry resolved only when picked; the text changed before the answer
- [X] T016 [US1] Create `crates/coris_ui/src/code_actions.rs` (module in `crates/coris_ui/src/lib.rs`) with the actions `editor::QuickFix` and `editor::Refactor`: the menu below the cursor with its headings, the first entry selected, a disabled entry with its reason, the notes "No quick fixes here" and "No refactorings here" at the cursor, gone at the next key (R8, `contracts/commands.md`); the 500 ms for the other servers and the line that names the missing one (R7); picking runs the change by T011, then the command, or gives the text for a foreign command
- [X] T017 [US1] Keys and places of both actions: `crates/coris_ui/src/lib.rs` (over the component's `ToggleCodeActions`), `COMMANDS` of `crates/coris_ui/src/palette.rs`, `CATALOGUE` of `crates/coris_ui/src/keymap_view.rs`, and the Change group in `crates/coris_workspace/src/editor_menu.rs` and `crates/coris_ui/src/editor_menu.rs` in the order of `084` FR-002, with its unit tests
- [X] T018 [US1] The light bulb in `crates/coris_ui/src/code_actions.rs`, drawn from `crates/coris_ui/src/editor.rs`: `data-model.md` `Bulb`, asked after 300 ms of rest, only on a line with a problem, dropped at any edit or move; in the space after the line number, with nothing moving and the agent's bar still seen (FR-008)
- [X] T019 [US1] "Quick Fix…" on a row in `crates/coris_ui/src/problems.rs`, beside "Send to agent", asked for when the row is under the mouse or selected; it opens the file and the menu at the problem; for a file not open the row does not ask, and pressing opens the file first (R7)
- [X] T020 [US1] In `crates/coris_ui/src/lsp.rs` and `crates/coris_ui/src/code_actions.rs`, our own hover at a problem with the message, source, the server's hover text and "Quick Fix…" with its key (R9); elsewhere the hover of `019` with its tests unchanged
- [X] T021 [US1] Window tests in `crates/coris_ui/src/code_actions.rs` for US1.1–1.6 and the edge cases: menu by key, bulb, hover and PROBLEMS; arrows, Enter, click, Escape; groups, preferred first, disabled with reason; three key presses for an import (SC-007); a fix over two files with Undo; a command whose change is made; a foreign command; a hanging server while typing, no key over 16 ms (SC-005); two servers, one hanging, with the other's entries shown and the line at the end; a problem in a file not open; the menu within 100 ms of the answer; a crash meanwhile; a read-only tab; servers off, where nothing starts (FR-007); names for screen readers

**Checkpoint**: US1 works. It ships with US2 and US3 (spec, Assumptions).

## Phase 4: User Story 2 — Rename a symbol (P1)

**Goal**: a field over the name, and every use changed at once.

**Independent test**: rename a function used in 4 files, one open with unsaved edits: all use the new name,
the folder builds once that tab is saved, and Undo puts everything back.

- [X] T022 [US2] In `crates/coris_lsp/src/registry.rs`, `prepare_rename` and `rename` (R10, `contracts/core-api.md`); in `crates/coris_ui/src/lsp.rs`, before a rename is sent, the files of `changed_since` reported with `files_changed`, from the background (R1, needs T008). Tests in `crates/coris_lsp/tests/registry.rs`: every shape of a prepare answer; a server without prepare; an empty answer; a refused name; a rename that also renames a file; the first of two servers that can
- [X] T023 [US2] Create `crates/coris_ui/src/rename_symbol.rs` (module in `crates/coris_ui/src/lib.rs`) with `editor::RenameSymbol`: the field over the name, its text selected, the states of `data-model.md` `RenameField`, Escape, an empty or equal name, the note "This cannot be renamed", and the change always over T011's long way with "Renamed to …" (R10, `contracts/commands.md`)
- [X] T024 [US2] Key and places of Rename Symbol: `crates/coris_ui/src/lib.rs`, `crates/coris_ui/src/palette.rs`, `crates/coris_ui/src/keymap_view.rs`, and the Change group in `crates/coris_workspace/src/editor_menu.rs` and `crates/coris_ui/src/editor_menu.rs`; F2 in the Explorer still renames a file
- [X] T025 [US2] Window tests in `crates/coris_ui/src/rename_symbol.rs` for US2.1–2.5 and the edge cases: open, unsaved and closed files with Undo; the field kept with the server's reason; the text edited before the answer; a file changed on disk before the rename in a directory Coris does not watch, which the server hears of first; one changed meanwhile, outside the workspace, read-only; a module whose file would be renamed; Cancel in the status bar after a second and the end after ten; F2 in both places; the field's name for screen readers

**Checkpoint**: US1 and US2 work.

## Phase 5: User Story 3 — Format code (P1)

**Goal**: format a file, a selection, or each file as it is saved.

**Independent test**: break the indent of a Rust file and press the Format Document key: it reads as the
project's formatter writes it, and one Undo takes it back.

- [X] T026 [P] [US3] Create `crates/coris_project/src/indent.rs`, exported from `crates/coris_project/src/lib.rs`, with `detect` by `data-model.md` `Indent.size` and `Indent.tabs` (R12). Unit tests: 2, 4 and 8 spaces, tabs, mixed, none, an empty file, comment blocks with ` *`
- [X] T027 [P] [US3] `data-model.md` `EditorSettings.format_on_save` in `crates/coris_settings/src/lib.rs`, in the user and project layers, with tests of both; its row under Auto save in `crates/coris_ui/src/general_view.rs` (`contracts/commands.md`)
- [X] T028 [US3] In `crates/coris_ui/src/editor.rs`, set the detected indentation when a file opens or is loaded again, and keep it for requests (needs T026). Window test: Tab in a file of 4 spaces, of tabs, and without a sign
- [X] T029 [US3] In `crates/coris_lsp/src/registry.rs`, `format` for a file or a range, its edits reduced by `document::diff` (R11). Tests in `crates/coris_lsp/tests/registry.rs`: the options sent; a server that replaces the whole file; the first of two servers that can; no answer
- [X] T030 [US3] Create `crates/coris_ui/src/formatting.rs` (module in `crates/coris_ui/src/lib.rs`) with the handlers of `menu::FormatDocument` and `menu::FormatSelection`: one undo step by `apply_edit`, cursor on the same code, scroll kept, file unsaved; an old answer dropped with its message (FR-002)
- [X] T031 [US3] Format on save in `crates/coris_ui/src/formatting.rs` and `crates/coris_ui/src/editing.rs` (R11): Save and Save All, the setting read for each file's own folder, 2 s each, then saved as it is with "Saved without formatting"; a second Save joins the first; `data-model.md` `WaitingSave`, so that no other action, Cancel or closing loses the save; not for auto save, Save As or the dialogs for closing and quitting; `menu::SaveWithoutFormatting`, enabled when Save is (FR-012)
- [X] T032 [US3] Keys, places and enabled state of the three items: `crates/coris_ui/src/menus.rs`, `crates/coris_ui/src/lib.rs`, `crates/coris_ui/src/palette.rs`, `crates/coris_ui/src/keymap_view.rs`, the Change group in `crates/coris_workspace/src/editor_menu.rs` and `crates/coris_ui/src/editor_menu.rs`; owners in `crates/coris_workspace/src/menu.rs` with its test
- [X] T033 [US3] Window tests in `crates/coris_ui/src/formatting.rs` for US3.1–3.7: document and selection, one Undo, cursor and scroll; items disabled without a server or a selection; on save by key, menu and Save All over two folders with different settings; auto save, Save As, the dialogs and Save without Formatting do not format; a hanging server saves after 2 s; typing while a save waits keeps what was typed; Quick Fix, Cancel, closing the tab and closing the window while a save waits, each with the file written; no message when no server can format

**Checkpoint**: US1, US2 and US3 work together.

## Phase 6: Close the first release

- [X] T034 [P] Update `docs/ARCHITECTURE.md`: `change`, `actions` and `applyEdit` in the `coris_lsp` part, `change` and `indent` in the `coris_project` row, format on save and the shared Undo in the editor part
- [X] T035 [P] Update `specs/019-lsp/spec.md` (parts now built, except completion and signature help), `specs/035-menu-bar/spec.md` and `specs/035-menu-bar/contracts/menus.md` (owners), and `specs/084-editor-context-menu/spec.md` (places now filled) (FR-020)
- [X] T036 Ignored tests with a real rust-analyzer in `crates/coris_ui/src/rename_symbol.rs` and `crates/coris_ui/src/formatting.rs`, their names holding `rust_analyzer`: SC-002 (functions, types and methods; `cargo check`; Undo to the same bytes) and SC-006 (the same text as `cargo fmt`); also a rename on line 1 of a closed file with a byte order mark (R1); run them and write the result into `specs/075-lsp-code-edits/quickstart.md`
- [X] T037 Views for the states of this part in `crates/coris_ui/examples/shot.rs` and `crates/coris_ui/src/visual.rs`; compare with `../shoal-design/coris/screens/CodeEdits.dc.html` and the Settings screens, and list new differences in `specs/075-lsp-code-edits/spec.md` (Deviations)
- [X] T038 Walk through steps 1–6, 9 and 10 of "By hand" in `specs/075-lsp-code-edits/quickstart.md` on macOS and on Linux; write down there what was not checked
- [X] T039 Read the change under `crates/` for `log`, `tracing` and `println!` calls that could hold contents or server messages (FR-018). Run the gates: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`; note in `specs/075-lsp-code-edits/spec.md` which stories are built

**Checkpoint**: US1, US2 and US3 can ship.

## Phase 7: User Story 4 — Complete with imports and placeholders (P2)

**Goal**: the import comes with the item, and Tab goes through its arguments.

**Independent test**: accept a function of another module: the import is added at the top, the first argument
is selected, Tab goes to the next, and one Undo removes all of it.

- [X] T040 [US4] Create `crates/coris_ui/src/completion_menu.rs` (module in `crates/coris_ui/src/lib.rs`), our own list with the behaviour of `019` FR-025 and nothing new (R13): `data-model.md` `CompletionMenu`, keys by `capture_action`, triggers from the provider hook in `crates/coris_ui/src/lsp.rs`, which no longer returns items. Move the completion tests of `crates/coris_ui/src/lsp.rs` to it first; they pass with only the reading of the list changed, and filtering 1,000 items stays under 16 ms (`019` SC-011)
- [X] T041 [P] [US4] Create `crates/coris_lsp/src/snippet.rs`, exported and in `PUBLIC` of `crates/coris_lsp/tests/boundary.rs`: `parse` by `data-model.md` `Snippet.stops`, `data-model.md` `Stop.number` and `data-model.md` `Stop.ranges` (R14). Unit tests: nested stops, choices, variables with and without default, escapes, `$0` missing, one number in several places, later lines indented, text that does not parse
- [X] T042 [US4] `Placeholders` in `crates/coris_lsp/src/snippet.rs` by the transition table of `data-model.md` `Placeholders` (needs T041). Unit tests: one per row of the table, linked places growing together, an outer set going on; a plain item and one with only `$0` inside a place, after which the set is still active (US4.4)
- [X] T043 [US4] In `crates/coris_lsp/src/completion.rs`, `crates/coris_lsp/src/registry.rs` and `crates/coris_lsp/src/server.rs`: `data-model.md` `CompletionItem.snippet`, `CompletionItem.from` and `CompletionItem.raw`, `resolve_completion` with `data-model.md` `Resolved.extra`, and the completion capabilities of R5. Tests in `crates/coris_lsp/tests/changes.rs`: an import given at once and only on resolve; an extra edit that overlaps; `initialize`
- [X] T044 [US4] In `crates/coris_ui/src/completion_menu.rs`, accept with imports (needs T040, T043): the selected item resolved ahead, 300 ms at most on accepting and then the message, the same for extra edits that overlap (FR-013), the cursor at `$0` when that is the only stop, text and extra edits in one `apply_edit`, the scroll moved by the lines added above; rows with kind, match and origin as in the design
- [X] T045 [US4] Placeholders in `crates/coris_ui/src/completion_menu.rs` and `crates/coris_ui/src/editor.rs` (needs T042, T044): fed by `InputEditsEvent`, linked places through the editor's selections, active and waiting ones drawn with `RangeDecoration`, and the key order of `contracts/commands.md`
- [X] T046 [US4] Window tests in `crates/coris_ui/src/completion_menu.rs` for US4.1–4.4: the import in one Undo and the text not moving on screen; resolve hanging; an overlapping import; `foo($0)`; Tab, Shift Tab, Escape, past the last, cursor moved out, then Tab indents; linked places typed at once; the list open over placeholders; a completion inside a placeholder; names for screen readers

**Checkpoint**: US4 can ship.

## Phase 8: User Story 5 — See a function's parameters while typing (P3)

**Goal**: the signature above the line, with the current parameter marked.

**Independent test**: type `foo(` for a function of two parameters: the first is marked; after a comma the
second; after `)` it closes.

- [X] T047 [US5] Create `crates/coris_lsp/src/signature.rs`, exported and in `PUBLIC` of `crates/coris_lsp/tests/boundary.rs`, with `data-model.md` `Signatures.items`, `Signature.current` and `Parameter.range`; `signatures`, `signature_triggers`, `data-model.md` `Offers.signature` and the capability in `crates/coris_lsp/src/registry.rs` and `crates/coris_lsp/src/server.rs` (R15). Tests: labels as text and as offsets, beyond ASCII, the active parameter per signature and out of range, an empty answer
- [X] T048 [US5] Create `crates/coris_ui/src/parameter_hints.rs` (module in `crates/coris_ui/src/lib.rs`) with `editor::ParameterHints`: the popover above the line or below without room, asked on triggers and after each edit or move while open, the last request winning; "1 of 3" with ↑ ↓; its place in the key order; its key, `crates/coris_ui/src/palette.rs` and `crates/coris_ui/src/keymap_view.rs`
- [X] T049 [US5] Window tests in `crates/coris_ui/src/parameter_hints.rs` for US5.1–5.3: triggers and key; the parameter after a comma; several signatures; ↑ ↓ with the completion list open; Escape one at a time with list and placeholders open; the cursor leaving the call; the status for screen readers

**Checkpoint**: all stories work.

## Phase 9: Polish and close

- [X] T050 [P] Update `docs/ARCHITECTURE.md` (own completion list, `snippet`, `signature`) and `specs/019-lsp/spec.md` (FR-025 replaced by FR-013 here, signature help built)
- [X] T051 Views for completion, placeholders and parameter hints in `crates/coris_ui/examples/shot.rs` and `crates/coris_ui/src/visual.rs`; compare with `../shoal-design/coris/screens/CodeEdits.dc.html`
- [X] T052 Walk through steps 7, 8 and 10 of "By hand" in `specs/075-lsp-code-edits/quickstart.md` on macOS and on Linux; write down there what was not checked
- [X] T053 Read the change under `crates/` again for logged contents (FR-018), run the full gates of T039, and set the status in `specs/075-lsp-code-edits/spec.md`

## Dependencies

```text
T001 ─► T002 ─► T003 ─► T004 ─► T005 ─► T006 ─► T007 ─┐
          └───► T008 ─► T009 ─► T010 ─► T011 ◄── T004 │
                                 T011 ─► T012 ─► T013 ◄┘
T013 ─┬─► US1 (T014 ─► T015 ─► T016 ─► T017 ─► T018 ─► T019 ─► T020 ─► T021)
      ├─► US2 (T022 ─► T023 ─► T024 ─► T025)
      └─► US3 (T026, T027 ─► T028 ─► T029 ─► T030 ─► T031 ─► T032 ─► T033)
US1 + US2 + US3 ─► Close (T034, T035 ─► T036 ─► T037 ─► T038 ─► T039)
Close ─► US4 (T040, T041 ─► T042 ─► T043 ─► T044 ─► T045 ─► T046)
Close ─► US5 (T047 ─► T048 ─► T049)
US4 + US5 ─► T050 ─► T051 ─► T052 ─► T053
```

- US1, US2 and US3 need Phase 2 but not each other. They share `registry.rs`, `lib.rs`, `palette.rs`,
  `keymap_view.rs` and `editor_menu.rs`, so work on them one after the other in one checkout.
- US5 does not need US4, but its tests of the key order with list and placeholders do. If US5 comes first,
  those cases of T049 move to T046.

## Parallel examples

- **Foundational**: T008 and T009 (`coris_project`) beside T003–T007 (`coris_lsp`).
- **US1, US2, US5**: none; their tasks build on each other.
- **US3**: T026 (`coris_project`) and T027 (`coris_settings`, `general_view.rs`).
- **US4**: T041 (`coris_lsp`) beside T040 (`coris_ui`).
- **Close**: T034 and T035.

## Implementation strategy

1. **MVP to try out**: Phases 1 and 2, then US1.
2. **First release**: US1, US2 and US3, closed by Phase 6.
3. **Then** US4, then US5, each of which can ship alone. Until T043, servers are told that Coris takes no
   placeholders, so completion stays as in `019`.

Run `cargo test` and `clippy` for the crate touched after each task, and the full gates at each checkpoint
that ships.
