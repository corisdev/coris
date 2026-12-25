# Tasks: Codicons everywhere

**Input**: `specs/063-codicons/` (`spec.md`, `plan.md`, `research.md`, `data-model.md`,
`contracts/icons.md`, `quickstart.md`)

**Tests**: asked by plan D6 (research R5) and constitution II; window tests that name an icon are
updated with the sites they cover.

**Rule for every site task**: the codicon is the one of `contracts/icons.md` “App sites” for that
Lucide name and site; where the design screen draws something else at that place, the screen wins
and the contract row is corrected in the same task. Sizes and colour tokens stay as they are
(FR-006). Calls of `widgets::icon(IconName::X, side, token)` become
`icons::codicon(Codicon::Y, side, token)`; `Button::icon` / `Icon::new` take `Codicon::Y`
directly (plan D1).

## Phase 1: Setup

- [X] T001 [P] Vendor the 44 missing codicons from `microsoft/vscode-codicons` `main`,
  `src/icons/<name>.svg`, unchanged, into `assets/icons/codicons/` (list: research R4 /
  plan Technical Context; check each against the npm 0.0.46 file and keep `main`'s)
- [X] T002 [P] Copy the Commands drawing from `Main.dc.html` (research R6) to
  `assets/icons/commands.svg` with `width`/`height` 16, `stroke="currentColor"`
- [X] T003 [P] Update `assets/icons/README.md`: Codicons are the only interface set, fetched
  2026-12-22, `commands.svg` is Coris's own drawing (FR-009, plan D7)

## Phase 2: Foundational (blocks all stories)

- [X] T004 Add the new variants and `Commands` to `Codicon` and the `codicons!` table, `impl
  IconNamed for Codicon`, and serve `icons/commands.svg` from `icons::load` / `icons::list`, in
  `crates/coris_ui/src/icons/mod.rs` (data-model.md `Codicon.name`, `Codicon` IconNamed path,
  invariant) (depends on T001, T002)
- [X] T005 Test in `crates/coris_ui/src/icons/mod.rs`: every `Codicon` variant loads non-empty
  bytes through `assets::Assets` and its `IconNamed` path equals the `codicon()` path (depends on
  T004)

**Checkpoint**: `cargo test -p coris_ui icons` passes; nothing drawn has changed yet.

## Phase 3: User Story 1 - One icon set in the whole window (P1) 🎯 MVP

**Goal**: every icon the app itself draws is a codicon. **Independent test**: shots of
`quickstart.md` next to `Main.dc.html`; `no_lucide` test passes.

- [X] T006 [P] [US1] Sites in `crates/coris_ui/src/composer.rs` (send, stop, clock, gauge →
  `dashboard`, lock, mode icons `shield` / `code` / `checklist`; leave the Commands button to T022)
- [X] T007 [P] [US1] Sites in `crates/coris_ui/src/chat.rs` (Interactive Rebase tab `list-flat`,
  link-external, copy, …)
- [X] T008 [P] [US1] Sites in `crates/coris_ui/src/subagents.rs` (spinner `loading`, pending
  `circle-large`, stop `debug-stop`, tool kinds `terminal` / `globe` / `file`, `robot`)
- [X] T009 [P] [US1] Sites in `crates/coris_ui/src/tasks_panel.rs` (`filter`, `refresh`,
  `collapse-all`, `play`, `sparkle`, `ellipsis`, `debug-stop`, `tools`, `loading`, `file`)
- [X] T010 [P] [US1] Sites in `crates/coris_ui/src/palette.rs` (Add server rows: `terminal`,
  `globe`, `package` ×2, `vm`; workspace row `root-folder`, folder `folder`)
- [X] T011 [P] [US1] Sites in `crates/coris_ui/src/new_session.rs` (run modes `comment` /
  `terminal`, `server`, `shield`, …)
- [X] T012 [P] [US1] Sites in `crates/coris_ui/src/graph_view.rs` (fetch `cloud`, `list-flat`,
  spinner `loading`, …)
- [X] T013 [P] [US1] Sites in `crates/coris_ui/src/git_settings_view.rs` (fetch `repo-fetch`,
  prune `clear-all`, `trash`, `lock`)
- [X] T014 [P] [US1] Sites in `crates/coris_ui/src/mcp_popover.rs` and
  `crates/coris_ui/src/mcp_view.rs` (`debug-restart`, `terminal`, `link-external`, …)
- [X] T015 [P] [US1] Sites in `crates/coris_ui/src/dialog.rs` (destructive `warning`, permission
  `terminal`, info, question) and `crates/coris_ui/src/toast.rs` (`pass`, `info`, `warning`,
  `error`; `Toast::event` and its fields take `Codicon`)
- [X] T016 [P] [US1] Sites in `crates/coris_ui/src/timeline_panel.rs` (`circle-large`, `pin`, …),
  `crates/coris_ui/src/rebase_view.rs`, `crates/coris_ui/src/diff_view.rs` (`unfold` / `fold`)
- [X] T017 [P] [US1] Sites in `crates/coris_ui/src/editor.rs` (dirty dot `circle-filled`),
  `crates/coris_ui/src/lsp_menu.rs` (`symbol-event`, spinner `loading`),
  `crates/coris_ui/src/title_bar.rs`, `crates/coris_ui/src/sessions.rs`,
  `crates/coris_ui/src/question_card.rs`, `crates/coris_ui/src/context_panel.rs`
- [X] T018 [P] [US1] Sites in `crates/coris_ui/src/history.rs`, `crates/coris_ui/src/banner.rs`,
  `crates/coris_ui/src/agent_usage.rs`, `crates/coris_ui/src/widgets.rs`,
  `crates/coris_ui/src/visual.rs`, `crates/coris_ui/src/session_menu.rs`,
  `crates/coris_ui/src/general_view.rs`, and any `IconName` in `crates/coris/src`
- [X] T019 [US1] Remove `widgets::icon` from `crates/coris_ui/src/widgets.rs` and `ExtraIcons`
  with the Lucide asset tests from `crates/coris_ui/src/assets.rs`; rewrite those tests for the
  codicons the same views draw (data-model.md “Removed”) (depends on T006–T018)
- [X] T020 [US1] `no_lucide` test in `crates/coris_ui/src/assets.rs`: reads every `.rs` under
  `crates/coris_ui/src` and `crates/coris/src` and fails on `IconName` (research R5, SC-001)
  (depends on T019)

**Checkpoint**: no `IconName` in the app; the window draws only codicons except inside kit
components.

## Phase 4: User Story 2 - Icons inside built-in controls (P2)

**Goal**: dialog, button and input draw codicons. **Independent test**: asset test of the table;
by hand, quickstart steps 1, 2 and 4.

- [X] T021 [US2] In `crates/coris_ui/src/assets.rs`: the table from kit icon paths
  (`gpui_kit::assets::IconName::…::path()`, never typed strings) to `Codicon`
  (`contracts/icons.md` “Component paths”, data-model.md component path table), answered first
  by `Assets::load` and listed by `Assets::list`; remove the fallback to
  `gpui_kit::assets::Assets`; test that each table path loads the bytes of its codicon file
  (research R3, FR-004) (depends on T019)

## Phase 5: User Story 3 - The Commands button keeps its own icon (P3)

**Goal**: the composer's Commands button shows `commands.svg`. **Independent test**: composer next
to `Main.dc.html`.

- [X] T022 [US3] Commands button draws `Codicon::Commands` in `crates/coris_ui/src/composer.rs`
  at the size of the composer's other icons, in the button's colour (FR-005) (depends on T006)

## Phase 6: Polish

- [X] T023 Fix window tests across `crates/coris_ui` that assert an icon path or `IconName`
  (`cargo test -p coris_ui`)
- [X] T024 Quality gates of `CLAUDE.md`: `cargo fmt --all --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`
- [X] T025 Walk through `specs/063-codicons/quickstart.md` (shots against the screens and the six
  steps by hand); correct `contracts/icons.md` where the screen disagreed; record the result in
  `plan.md`
  *Accepted as done by the user on 2026-12-25, without a recorded check*

## Dependencies

- T001–T003 → T004 → T005 → Phase 3.
- T006–T018 touch different files and run in parallel; T019 waits for all of them; T020 after T019.
- US2 (T021) after T019 (same file, `ExtraIcons` gone). US3 (T022) after T006 (same file).
- Polish after all stories.

## Parallel example (US1)

T006, T007, T008, T009, T010, T011, T012, T013, T014, T015, T016, T017 and T018 at once: each
owns its files.

## Implementation strategy

MVP is US1 (T001–T020): the visible change. US2 and US3 are small and follow in the same branch;
the feature ships as one change because the spec's rule is “every icon”.
