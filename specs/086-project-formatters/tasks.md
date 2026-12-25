# Tasks: Format on save with the project's own formatter

**Input**: `specs/086-project-formatters/` (`plan.md`, `spec.md`, `research.md`, `data-model.md`, `contracts/core-api.md`, `contracts/ui.md`, `quickstart.md`)

**Tests**: required by the constitution (II) and FR-017 to FR-019. Every task ships its tests in the same change. The gates run no real formatter: a stub `node` plays them. Interactive UI gets GPUI window tests.

**Format**: `- [ ] T### [P?] [US?] description (paths)`. `[P]` = different files, no dependency on an unfinished task.

## Phase 1: Setup

- [X] T001 `similar` 2.7 in `[workspace.dependencies]` of `Cargo.toml` and in `crates/coris_project/Cargo.toml`, with `serde`; both land in the same change as their first use (T007 and T003). The module `crates/coris_project/src/formatter.rs` with its line in `lib.rs` (research R10)

## Phase 2: Foundational (blocks every story)

- [X] T002 `Formatter` with names, packages, configuration names and `handles`; `Config`; `place` and `find_all`, in `crates/coris_project/src/formatter.rs` (`data-model.md` "Formatter", "Config"; research R6, R7; FR-001, FR-003). Tests: every name, the key in `package.json` and `package.yaml`, a broken `package.json`, nearest first and not above the base, `node_modules` and git-ignored folders left out of `find_all`; new `crates/coris_project/tests/formatter_no_process.rs`: both start no process
- [X] T003 `Answer` with its picks and its JSON, in `crates/coris_project/src/formatter.rs`: `Answer.agreed`, `Answer.known` and `Answer.declined` as defined in `data-model.md` "Answer" and "How answers change". Tests: each pick of that table, JSON there and back, broken JSON is not answered (depends on T002)
- [X] T004 `decide` in `crates/coris_project/src/formatter.rs`: rules 1 to 4 of `data-model.md` "Decision" (FR-003, FR-004). Tests: each rule; not trusted; `Off`; a formatter not agreed to; two packages; a new configuration beside and below, before and after "Keep As It Is"; a removed configuration that comes back; two agreed formatters that meet; a second new configuration while the first is answered (FR-018) (depends on T003)
- [X] T005 [P] `find_program` in new `crates/coris_project/src/formatter/program.rs`: package, `bin`, version, both inside the base once links are followed (research R4; FR-002). Tests: the nearest one, not above the base, not on the `PATH`, `NotInstalled`, `Outside` through a link, a link inside the base as pnpm makes them (depends on T002)
- [X] T006 The job and `run` in new `crates/coris_project/src/formatter/run.rs`: canonical paths, a file outside the base makes no job, arguments per formatter and version, ignore files, environment, process group, caps, deadline, stop and drop (`contracts/core-api.md`; research R1, R2, R5; FR-008 to FR-011). The group's kill of `crates/coris_project/src/worktree_setup.rs` becomes a function both use. Tests with a stub `node`: arguments of each formatter with Prettier 2 and 3; ignore files above the configuration; git-ignored with oxfmt starts nothing; hangs, prints without end and starts a child: over at the limit with no process of the group left; no `node`; an empty text starts nothing; a program or a file out of the base, also through a link, starts nothing (FR-018) (depends on T004, T005)
- [X] T007 [P] `edits` in new `crates/coris_project/src/formatter/edits.rs` (research R10; FR-014). Tests: applied to the old text they give the new one, for a set of texts with wide characters; added semicolons and changed quotes leave `replace::moved` on the same code; equal texts give none; the deadline still gives a right result (depends on T001)
- [X] T008 Outcome in `crates/coris_project/src/formatter/run.rs`: the table of research R3, Biome 1 included, line ends and byte order mark through `doc::normalize`; `Failed.reason` as defined in `data-model.md` "Outcome of a run". Tests: one per row and version; the real error texts of the three; control characters; output that is empty or not UTF-8 (depends on T006)
- [X] T009 Ignored tests with the real programs in new `crates/coris_project/tests/formatters_real.rs`: installs the three, and compares with each program's own run over the same folder, ignored files among them (`quickstart.md` "With the real programs"; SC-003). Run it here, before any UI, on macOS; Linux in T024 (depends on T007, T008)
- [X] T010 [P] State schema 16 in `crates/coris_workspace/src/state.rs`: `project_formatter.folder` and `project_formatter.json` as defined in `data-model.md` "Answer"; read and save; `set_trusted(_, false)` deletes in the same transaction (research R9; FR-005, FR-007). Tests: migration from 15; round trip; trust taken from the folder and from one above deletes; still trusted through another folder keeps

**Checkpoint**: the core finds, decides and formats, proved against the real programs. Nothing in the app uses it yet.

## Phase 3: User Story 1 — Say yes once, then just save (P1) 🎯 MVP

**Goal**: the question after the first save, and formatted saves after the yes.

**Independent test**: a trusted folder with a Prettier configuration and a stub in Prettier's place: the first save writes the file as it is and asks; Format on Save formats and saves it; the next save asks nothing and the file on disk is formatted.

- [X] T011 [P] [US1] A row of choices in `crates/coris_ui/src/toast.rs`: labels, one of them blue or none, each closes the toast; reached with Tab, names for screen readers, no focus taken (research R12; design cards 1 and 2; FR-016). Window tests: a press runs its choice once, × runs the dismissal, the focus stays in the editor
- [X] T012 [US1] New `crates/coris_ui/src/project_formatter.rs`: the base of a file, by its folder or through `git_panel::Source` for a linked worktree (research R13); answer and trust read from the state; the environment of the language servers; the window's memory (`data-model.md` "In memory, per window"). Tests: a folder, a nested folder, a worktree, a file outside every folder (depends on T008, T010)
- [X] T013 [US1] A save goes through the formatter in `crates/coris_ui/src/formatting.rs`: `format_first` waits for files whose folder is trusted and has a formatter on; finding, running and `edits` off the interface's thread; one kind of answer for formatter and server; `make_format` checks the text that was sent; trust read again when the job is made (plan, "One wait", "Trust"; research R11). Window tests: formatted, one undo step, cursor and scroll kept; edited meanwhile; not trusted, `Off` and not answered run nothing (depends on T007, T012)
- [X] T014 [US1] The question in `crates/coris_ui/src/project_formatter.rs`: looked for after Save and Save All were written; the three cases and texts of `contracts/ui.md` "The question"; once per opening; not while a dialog is open; a press reads the state again; "Format on Save" formats the files of that save in the folder whose text is still the saved one; closes when the answer or the trust changes (US1.1 to 1.7; FR-006, FR-013, FR-018; SC-002, SC-007). Window tests: the independent test; each button of each case; × and reopening; auto save, Save As, Save without Formatting, the closing dialogs, not trusted, no configuration, a dialog open: no question; Save All with several files, one edited since, and over two folders; trust taken away with the question open; answered in another window; a worktree uses its folder's answer; trust taken away and given again asks again (depends on T011, T013)

**Checkpoint**: US1 works. It ships together with US2.

## Phase 4: User Story 2 — Saving stays quick and safe (P1)

**Goal**: whatever the formatter does, the file is saved, in time, and a failure is told once.

**Independent test**: stubs that fail, hang, print nothing or are missing: each time the text is on disk within the limit, unchanged, with one message that gives the reason.

- [X] T015 [US2] Failures in `crates/coris_ui/src/formatting.rs` and `project_formatter.rs`: the texts of `contracts/ui.md` "Failures"; the same reason for the same file once, until a save of it was formatted or unchanged (US2.3, 2.4; FR-010, FR-015). Window tests: the independent test, each with the file on disk; shown once and again; an ignored file without a message (US2.5) (depends on T013)
- [X] T016 [US2] Not handled in `crates/coris_ui/src/formatting.rs`: the server with the time that is left, if "Format on save" is on; remembered per file until a configuration changes; a failure never reaches the server (US2.6; FR-012, FR-013; research R6, R11). Window tests: a stub beside the scripted server: one request when not handled, none after a failure or an ignored file; the second save starts no program (depends on T015)
- [X] T017 [US2] Many files, waiting and stopping in `crates/coris_ui/src/formatting.rs`: four at a time, 2 s for each from its own start, all written within 10 s; Cancel, a second save, Save without Formatting, closing the tab and the window write the file once and stop the program (US2.1, 2.2; FR-009; Edge Cases; SC-004). Window tests: Save All with more files than run at a time; each way to end the wait; Save As, auto save and the closing dialogs start nothing (depends on T015)

**Checkpoint**: US1 and US2 ship together, with US3 in the same release.

## Phase 5: User Story 3 — See and change the choice (P2)

**Goal**: the row "Project formatter" in Settings › General.

**Independent test**: answer "Not in This Project", open Settings › General for the folder: Off. Pick Prettier: the next save is formatted, and no settings file changed.

- [X] T018 [US3] The row in `crates/coris_ui/src/project_formatter.rs`, placed under "Format on save" by `crates/coris_ui/src/general_view.rs`, with `select_menu`; `find_all` and versions read off the interface's thread; the new hint of "Format on save" (US3.1, 3.2; `contracts/ui.md` "Settings"; design card 5; FR-016). Window tests: every state of that table; no row at the User and Workspace scopes; no dot and no Reset; keyboard (depends on T014)
- [X] T019 [US3] A pick there in `crates/coris_ui/src/project_formatter.rs`: the answer, an open question closes, the question of trust first in a folder that is not trusted (US3.3, 3.4; FR-004, FR-005). Window tests: the independent test; two in one place, two packages; trust given and refused; the settings files are byte for byte the same (depends on T018)

**Checkpoint**: US3 works alone on top of US1.

## Phase 6: User Story 4 — Format Document with the same formatter (P2)

**Goal**: Format Document gives what a save gives.

**Independent test**: with the formatter on and no server, Format Document gives the text a save writes, the file is unsaved, and one Undo takes it back.

- [X] T020 [US4] `can_format` and `format` in `crates/coris_ui/src/formatting.rs`: enabled as in `contracts/ui.md` "Format Document"; 10 s; "Not formatted" with the reason, and the server not used in its place; not handled, off and not answered as in `075`; Format Selection unchanged (US4.1 to 4.3; FR-009, FR-012). Window tests: the independent test; a failure changes nothing; Cancel; off uses the server (depends on T016)

**Checkpoint**: every story is built.

## Phase 7: Polish

- [X] T021 [P] `docs/ARCHITECTURE.md`: the crate table, `similar` in Dependencies, "Code edits", the state table; `specs/075-lsp-code-edits/spec.md`: its scope row and the text under "Format on save" (FR-020)
- [X] T022 [P] `site/content/docs/editor/editing.mdx`, `reference/settings.mdx` and `reference/privacy.mdx` (what runs, and when) (FR-020)
- [X] T023 Views for the question, its other two cases, a failure and the row in Settings in `crates/coris_ui/src/visual.rs`, listed in `crates/coris_ui/examples/shot.rs`; compare with `ProjectFormatter.dc.html` cards 1 to 5 (depends on T019)
- [ ] T024 The check by hand of `quickstart.md` in a real project, SC-005 and SC-006 with it; T009's tests on Linux (research R1) (depends on T020). By hand: done, accepted by the user. Linux: open
- [X] T025 Quality gates: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (SC-001)

## Dependencies

- T002 → T003 → T004 → T006 → T008 → T009; T005 before T006; T007 and T010 beside them.
- US1 needs the foundation. US2 needs T013. US3 needs T014. US4 needs T016.
- `formatting.rs` is edited by T013, T015, T016, T017 and T020, `project_formatter.rs` by T012, T014, T015, T018 and T019: never two at the same time.

## Parallel examples

- Foundation: T007 (`edits.rs`) and T010 (`state.rs`) beside T003 to T006; T005 beside T003 and T004.
- US1: T011 (`toast.rs`) at any time. US3 beside US2's T016 and T017 once T015 is done.
- Polish: T021 with T022.

## Implementation strategy

1. Foundation, up to T009: if a real program behaves otherwise than research R3 says, the plan changes before any UI is built.
2. US1, the MVP, then US2. Neither ships without the other.
3. US3 in the same release, as it is the only way to change an answer. US4 last; it could follow later.

The gates of T025 run at the end of every story, not only at the end.
