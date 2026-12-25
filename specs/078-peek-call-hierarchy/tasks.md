# Tasks: Peek, callers, and asking the agent for a fix (078)

**Input**: [spec.md](./spec.md), [plan.md](./plan.md), [research.md](./research.md) (R1–R12),
[data-model.md](./data-model.md), [contracts/core-api.md](./contracts/core-api.md),
[contracts/commands.md](./contracts/commands.md), [quickstart.md](./quickstart.md)

**Tests**: required by FR-010, FR-011 and the constitution. A core task includes its unit tests; each story ends with
its window tests.

**Format**: `[ID] [P?] [Story?] Description`. **[P]**: other files than the tasks beside it, and nothing unfinished
needed.

The phases follow the plan's order of work: User Story 3 is P1 like User Story 1, needs none of it, and ships first.

## Phase 1: Setup

- [X] T001 Work on branch `feat/078-peek-call-hierarchy` (CONTRIBUTING.md), and check that `cargo test -p coris_lsp -p coris_git -p coris_project -p coris_workspace -p coris_ui` passes before any change in `crates/`
- [X] T002 Try the panel in a throwaway change to `crates/coris_ui/src/editor.rs`: blank rows from a `SpacerProvider` below a line, and over them a box with a read-only `EditorState` that takes the focus, a child of `file-view` placed from `row_bounds` in prepaint (R1). Look at the first and last visible line, a wrapped line, a fold above it, scrolling the line out at the top while the box still shows, the wheel over the box, typing a bracket in it, and scroll and cursor after the rows go. Write what was seen into `specs/078-peek-call-hierarchy/research.md`; correct T018 to match; drop the throwaway code. If blank rows do not work, the fallback is a panel floating over the lines below; it changes US1.1, so ask the user and correct the spec before T018

## Phase 2: Foundational (blocks every story)

- [X] T003 In `crates/coris_ui/src/lsp.rs`, take the conversion of `Location`s to `Place`s out of `lsp_show_locations` into a function of its own (R4); its tests there still pass
- [X] T004 In `crates/coris_ui/src/code_actions.rs`, let `note_at_cursor` take any text, not only a fixed one (`contracts/commands.md`, Texts)

**Checkpoint**: nothing looks different.

## Phase 3: User Story 3 — See who calls it (P1) 🎯 MVP

**Goal**: callers, and what a function calls, as a tree in the References tab, from a file.

**Independent test**: for a function called by two others, one of which is called by a third: Show Call Hierarchy lists the two;
opening the first shows the third; a click goes to the call.

- [X] T005 [US3] Create `crates/coris_lsp/src/calls.rs` (module in `crates/coris_lsp/src/lib.rs`, and in the lists of `crates/coris_lsp/tests/boundary.rs`) with the types of `data-model.md` and `CallTree` of `contracts/core-api.md` (R7): `data-model.md` `CallTree.level` and its changes, `data-model.md` `CallTree.direction`, `data-model.md` `Row.kind`, `data-model.md` `Calls.more`, `data-model.md` `CallTree.selected` and `data-model.md` `CallTree.opened`. Unit tests: every change of a level; an answer for a row that does not wait; two levels; a function that calls itself, and a cycle over two; F4 over the rows shown, wrapping, without opening any; selection kept when a row above opens; the summary
- [X] T006 [US3] In `crates/coris_lsp/src/{registry,convert,server}.rs`, the client capability, `data-model.md` `Offers.calls`, `call_hierarchy`, `calls` (R6) and `standing` with `Standing::reason`, with the limit of `data-model.md` `Calls.calls` and the call sites of `data-model.md` `Call.places` in the caller's file for both directions (needs T005). Tests in `crates/coris_lsp/tests/registry.rs`: on the name; inside the body, asked again by the name of the innermost function; outside any; both directions; 1,001 callers; a caller outside the folders is read only; a dropped future sends `$/cancelRequest`; a server without the capability; an answer for a text that has changed; every `Standing` with its text, also outside the folders
- [X] T007 [P] [US3] In `crates/coris_project/src/references.rs`, `data-model.md` `AskedKind` `Callers` and `Called` with their words. Unit test: `each_kind_has_its_words`
- [X] T008 [US3] In `crates/coris_workspace/src/{menu,editor_menu}.rs`, Show Call Hierarchy after Find All References in the Go menu, and last in the Find group while `data-model.md` `Place.calls` holds; in `crates/coris_ui/src/{menus,editor_menu,keymap_view}.rs`, the action `menu::ShowCallHierarchy`, its key in the context `FileEditor` (R9), and its row in Settings › Keymap. Unit tests of both menus; the existing test of names in `crates/coris_ui/src/menus.rs` covers `084` FR-009 (needs T006)
- [X] T009 [US3] In `crates/coris_ui/src/{lsp,references,lib}.rs`, run the command (R6, R8): ask on the background executor, then show the tree in place of the list (`data-model.md` `ReferencesPanel.shown`), its requests held with it so that a new list drops them (FR-005, FR-006); each level is asked for when its row opens; Refresh, Clear and earlier searches work for both kinds; the notes "No function here", "`<server>` cannot list callers" and those of `Standing::reason` (needs T003, T004, T007, T008)
- [X] T010 [US3] In `crates/coris_ui/src/references.rs`, draw the tree from `screens/PeekCalls.dc.html`, card 3: name, `file:line`, "· n calls", the Git letter from the Explorer's (R7), "again", "and more", a waiting and a failed level, the summary, "No callers found in `<folder>`", the turning button for trees only, tooltips with where the called function is; roles, levels and names for screen readers; click, double click, arrows, Enter, F4 and the counter in the path bar; a moved place by `open_reference` (US3.1–3.7, FR-007) (needs T009)
- [X] T011 [US3] Window tests in `crates/coris_ui/src/references.rs` for US3.1–3.8: two levels, one request for each opened row and none before; a function that calls itself; turning the list and back; the click, F4 and Shift F4; Git letters and the summary; no callers; outside a function the list stays; a new list while a level waits; a file changed since, then Refresh; the Search view keeps its list; a server without calls; one that still starts; a file without a server; the folder off, and none starts (FR-009)

**Checkpoint**: US3 works in files. It can ship.

## Phase 4: User Story 4 — Ask the agent for a fix (P2)

**Goal**: a last group in the Quick Fix menu that fills the message box.

**Independent test**: on an error with no server fix, press Ctrl .: the menu has the agent's entry; picking it fills the
message box of the folder's session with the file, line and message, and sends nothing.

- [X] T012 [P] [US4] In `crates/coris_workspace/src/editor_menu.rs`, Quick Fix… also shows when `data-model.md` `Place.problem` holds; Refactor… does not. Unit tests: a problem without a server; a file open read only
- [X] T013 [US4] In `crates/coris_ui/src/problems.rs`, `send_problem_to_agent` for several problems (R10): one gives today's text; several give one mention of the line, then their messages with sources, joined by "; "
- [X] T014 [US4] In `crates/coris_ui/src/{code_actions,editor_menu}.rs`, `can_fix` also with a problem on the cursor's line; the group AGENT last, with "Ask the agent to fix this", also when servers offer nothing or fail, not for Refactor…; "No quick fixes here" only without a problem; the light bulb as it is (R10) (needs T012, T013)
- [X] T015 [US4] Window tests in `crates/coris_ui/src/code_actions.rs` for US4.1–4.4 and FR-008: with and without server fixes; a server that fails; a task's problem with servers off; two problems on a line; no problem; no light bulb for this entry alone; text already in the message box; no session; nothing is sent

**Checkpoint**: US3 and US4 work, each alone.

## Phase 5: User Story 1 — Peek at a definition (P1)

**Goal**: the definition's code under the line, in files and in diffs, closed with everything as it was.

**Independent test**: in a diff, peek at a function of another file: its code shows under the line; Escape closes it, with
the diff at the same scroll and the cursor where it was.

### In a file

- [X] T016 [P] [US1] In `crates/coris_lsp/src/registry.rs`, `lend` and `give_back` (R3) with `data-model.md` `OpenDoc.lent`: `ensure` passes over files that are only lent, and a tab that opens a lent file syncs its text. Tests in `crates/coris_lsp/tests/registry.rs`: a lent file is answered for; one of a language without a running server starts none, also after another file opens; lent twice; lent, then opened with another text, then given back; closed as a tab while lent
- [X] T017 [P] [US1] In `crates/coris_project/src/references.rs`, `Peek` of `contracts/core-api.md`, with `data-model.md` `Peek.list` never empty and `data-model.md` `Peek.before`. Unit tests: no place; stepping ends at both ends; two deeper and back, each with its selection; into a list again
- [X] T018 [US1] Create `crates/coris_ui/src/peek.rs` (module in `crates/coris_ui/src/lib.rs`) and use it in `crates/coris_ui/src/editor.rs`: the panel on blank rows for `data-model.md` `OpenPeek.host` `File`, one per tab, with the height, scroll and `data-model.md` `OpenPeek.before` of R1; its line moved by `shift_ranges`, closing by itself when deleted or folded away, with the lines in view kept (R1) (needs T002, T017)
- [X] T019 [US1] In `crates/coris_ui/src/peek.rs` and `crates/coris_ui/src/theme.rs`, what is in the panel, from `screens/PeekCalls.dc.html`, cards 1 and 5: title, Open File, Close, the code in a read-only editor with the place marked, "read only", the message of a refused file; the text of an open tab with unsaved edits, else the file on disk read off the UI thread and followed (R4, R11, FR-003); role and name (FR-004)
- [X] T020 [US1] In `crates/coris_workspace/src/{menu,editor_menu}.rs`, Peek Definition after Go to Definition in the Go menu and "Peek ›" last in Go to, with `data-model.md` `Entry.children`, which ends `Copy` on `Entry` and changes `row` in `crates/coris_ui/src/editor_menu.rs`; in `crates/coris_ui/src/{menus,editor_menu,keymap_view}.rs`, the action, its key in `FileEditor` and `Peek`, the submenu and the row in Settings › Keymap (R9). Unit tests of both menus (after T008 and T012, same files)
- [X] T021 [US1] In `crates/coris_ui/src/{peek,lsp}.rs`, ask and open: the message of `019` without a definition, notes when no server is ready or it does not offer this (`contracts/commands.md`, Texts), F12 as it is, a late answer that opens nothing, a second peek in the tab that replaces the first (needs T003, T016, T018, T019, T020)
- [X] T022 [US1] In `crates/coris_ui/src/peek.rs`, the keys of `contracts/commands.md` and the mouse: Escape also from the host, Enter, double click and the title through `open_location`; several definitions listed at the right, under the code below a width of 480; a peek inside the panel, for which the file shown is lent and one outside the folders adopted; Back (US1.4–1.6) (needs T021)
- [X] T023 [US1] Window tests in `crates/coris_ui/src/peek.rs` for US1.1 and US1.3–1.7 and SC-002, SC-005, FR-002: scroll, cursor, selection, text, undo, line numbers and places visited before and after, at the last visible line, with wrapping, and with the line scrolled away before Escape; a bracket typed in the panel changes no file; Enter, then Go Back; several definitions; deeper and Back; an unsaved edit shown; an edit above moves the panel, deleting its line closes it, and folding it too, without moving a view scrolled elsewhere; outside the workspace; a refused file; two tabs, each with its own; no server, and none starts (FR-009)

### In a diff

- [X] T024 [P] [US1] In `crates/coris_git/src/diff.rs`, `line_now` (R5, FR-010). Unit tests: the same text; lines added and removed above; the line changed; removed; `\r\n` against `\n`; repeated lines; an empty file; no newline at the end
- [X] T025 [US1] In `crates/coris_ui/src/{diff_view,code_actions}.rs`, a place in every diff (FR-013, R5): `data-model.md` `DiffTab.place` set by a click or right-click in the code, the name there underlined; the focus followed in all diffs, with the context `DiffView`; notes in a diff, under the place or at the top without one (`contracts/commands.md`, Texts). Window tests in `diff_view.rs`: a note with and without a place, tabs and wide characters before the name, a wrapped line, both sides of a split diff, a drag still selects and copies, a click still makes its change the current one, the keys of a review still work
- [X] T026 [US1] In `crates/coris_workspace/src/editor_menu.rs`, `diff_entries` over `data-model.md` `DiffPlace`, with `data-model.md` `DiffPlace.unserved`, `data-model.md` `DiffPlace.server` and `data-model.md` `Entry.reason`; in `crates/coris_ui/src/{diff_view,editor_menu}.rs`, the right-click menu of a diff with Peek Definition and Show Call Hierarchy, reasons under the names, and which diffs count, by `DiffKey` as in R5 (FR-001), in one function without a window. Unit tests: that function for every `DiffKey`; each reason with its folder or server name, and which wins when several hold (needs T008, T020, T025)
- [X] T027 [US1] In `crates/coris_ui/src/{peek,diff_view,diff_comments}.rs`, the panel under a line for `data-model.md` `OpenPeek.host` `Diff`, by the path of comments and across both sides, in the signature of the rows; the file lent, the line found with `line_now` or the note of FR-001; a diff read again keeps the panel, opens a gap that took its line, and closes it when the line is gone or its change is kept or rejected (R2) (needs T016, T022, T024, T025)
- [X] T028 [US1] In `crates/coris_ui/src/{lsp,menus}.rs`, Show Call Hierarchy from a diff's place, the file lent until the function is known; the keys of both commands in `DiffView`, with the same reasons as the menu, as notes; both on in the Go menu and the palette while any diff is in front, not only with an open file (needs T009, T026, T027)
- [X] T029 [US1] Window tests in `crates/coris_ui/src/peek.rs` for US1.2 and FR-001 in the unified and the split form: SC-002 for scroll, place and selection; rows level on both sides; a comment under the same line; the file changed on disk while open; an unsaved edit above the line, and one of the line; staged with and without unstaged changes; a session's review; a file changed in two turns, with one panel under the right one; a change kept, and one rejected, under an open panel, without moving a view scrolled elsewhere; a commit, a comparison and the Timeline, which do not act; a removed line, by key and by menu; a folder with servers off, a server that still starts, one without definitions, by key and by menu, and a worktree outside the folders; callers from a diff; both commands on in the Go menu with a diff in front, and a note from there in the diff of a commit

**Checkpoint**: US1 works in files and diffs.

## Phase 6: User Story 2 — Peek at references (P2)

**Goal**: the uses of a symbol beside the code of the chosen one.

**Independent test**: peek at the references of a function used in 3 files: they are listed by file beside the code of the
first; ↓ shows the next.

- [X] T030 [US2] In `crates/coris_workspace/src/{menu,editor_menu}.rs` and `crates/coris_ui/src/{menus,editor_menu,keymap_view}.rs`, Peek References: after Find All References in the Go menu, in "Peek ›", second in the menu of a diff, on in the Go menu and the palette while any diff is in front; no key. Unit tests: a server with only one of the two, hidden in a file and off with its reason in a diff; the diff's three items in order (needs T026)
- [X] T031 [US2] In `crates/coris_ui/src/peek.rs`, the list by file with counts and the title of `screens/PeekCalls.dc.html`, card 2; the first use shown; one editor kept while the places are in one file; "Open in References", which moves the list there by `Peek::into_list` and closes the panel (US2.1, US2.2) (needs T022, T030)
- [X] T032 [US2] Window tests in `crates/coris_ui/src/peek.rs` for US2.1 and US2.2, in a file and in a diff: on in the Go menu with a diff in front; three files, ↓ and ↑, a click in the list; none found; under the code below a width of 480; "Open in References" gives the list of Shift F12, and F4 goes through it

**Checkpoint**: all stories work.

## Phase 7: Close

- [X] T033 Create `crates/coris_lsp/tests/real_calls.rs`, ignored by default, for SC-004 as `quickstart.md` and R12 describe; run it with a real rust-analyzer, and write the result into `specs/078-peek-call-hierarchy/quickstart.md`
- [X] T034 Add the ignored release test `five_mebibytes` to `crates/coris_ui/src/peek.rs` for SC-003, in a file and a diff; the times in `specs/078-peek-call-hierarchy/quickstart.md`
- [X] T035 [P] FR-012: `docs/ARCHITECTURE.md` (callers, peek, lent files, a place in diffs), `specs/019-lsp/spec.md` (the References tab), `specs/021-source-control-review/spec.md` (the right-click menu), `specs/035-menu-bar/spec.md` with `specs/035-menu-bar/contracts/menus.md` (Go), `specs/075-lsp-code-edits/spec.md` (the group and the note), `specs/084-editor-context-menu/spec.md` (its items are built)
- [X] T036 Add the views `peek` and `calls` to `crates/coris_ui/src/visual.rs` and the list in `crates/coris_ui/examples/shot.rs`, compare them and the Quick Fix menu with `screens/PeekCalls.dc.html`, and walk through "By hand" of `quickstart.md`
  *Accepted as done by the user on 2026-12-25, without a recorded check*
- [X] T037 Full gates (SC-001): `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`; set the status in `specs/078-peek-call-hierarchy/spec.md`

## Dependencies

```text
Setup → Foundational → US3 (T005–T011)
                     → US4 (T012–T015)
                     → US1 in a file (T016–T023) → US1 in a diff (T024–T029) → US2 (T030–T032) → Close
```

- US3, US4 and US1 in a file do not need each other. They share the menu files, so T008, T012 and T020 follow each other.
- US1 in a diff needs US3, as its menu and T028 hold Show Call Hierarchy. Without US3, leave out that item and T028.
- US2 needs the panel of US1. In a diff it needs nothing more than T027.
- T002 decides how T018 is built. US3 and US4 do not wait for it.

## Side by side

| Phase | Tasks |
|---|---|
| US3 | T007 beside T005 and T006 |
| US4 | T012 beside T013; the whole phase beside T005 to T007 |
| US1 | T016 and T017 beside each other, T024 at any time after Setup |
| Close | T035 beside T033 and T034 |

`crates/coris_ui/src/peek.rs` is changed by T018, T019, T021 to T023, T027, T029, T031, T032 and T034: these follow each
other. So do T006 and T016 in `crates/coris_lsp/src/registry.rs`, and T007 and T017 in
`crates/coris_project/src/references.rs`.

## Strategy

1. **MVP**: Phases 1 to 3. Callers of a function, two levels and more, from a file. T002 can wait until Phase 5.
2. **Second**: Phase 4, small and on its own.
3. **Third**: Phase 5. Peek is of use in files after T023; the review of a change, which the spec is about, after T029.
4. **Last**: Phase 6, then the checks of Phase 7. T035 and T037 are done for each part that ships before that.
