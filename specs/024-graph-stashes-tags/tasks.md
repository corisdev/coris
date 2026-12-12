---

description: "Task list for stashes and tags in the Git Graph"
---

# Tasks: Stashes and tags in the Git Graph

**Input**: Design documents from `specs/024-graph-stashes-tags/`

**Prerequisites**: plan.md, spec.md, research.md (R1–R8), data-model.md, contracts/core-api.md, contracts/ui.md, quickstart.md

**Tests**: Requested, because constitution II requires a test for every core behavior.
- Pure helpers get unit tests next to their code.
- Reads get integration tests in `crates/coris_git/tests/graph.rs`, and writes in a new `crates/coris_git/tests/stash.rs`. Both use temporary repositories and the helpers of `crates/coris_git/tests/common/mod.rs` (`Fixture`).
- Window tests sit in `crates/coris_ui/src/graph_view.rs` and `crates/coris_ui/src/git_panel.rs`, and use `GitRepository` over temporary repositories, as the `005` and `023` tests there do.

**Organization**: There is one phase per user story: US1 (find a stash or a tag, P1) and US2 (act on a stash, P2). The removal of the Repositories section (FR-003) is its own phase after them.
- Signatures are in [contracts/core-api.md](./contracts/core-api.md).
- Element ids, texts and sizes are in [contracts/ui.md](./contracts/ui.md).
- Types and rules are in [data-model.md](./data-model.md).
- Decisions are in [research.md](./research.md).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1, US2 from spec.md

## Starting state

The work starts from `main` at `afbc994`.
- `Repository::graph(filter, remotes)` is called in `crates/coris_ui/src/graph_view.rs` (`Graph::reload`) and in `crates/coris_git/tests/graph.rs`. `SampleRepository::graph` in `crates/coris_ui/src/sample_repo.rs` answers `Unsupported`.
- `GraphWalker::open` in `crates/coris_git/src/graph.rs` labels branches, remotes and tags, and never walks `refs/stash`.
- `refs.rs` lists stashes (name, message, time) and tags (name, time) for the Repositories section, `crates/coris_ui/src/git_refs.rs`. The Changes tab renders that section at the end of `GitPanel::render`.
- The graph toolbar (`graph_toolbar`) has the chips Repo and Branches. Both open `graph_menu_list`, a plain list of `menu_item`s with no filter. `GraphMenu` is `Repo | Filter`, and `Graph.branches` is a `Vec<String>`.
- `ref_chip` draws tags in `WARNING` with no icon.
- The commit menu (`graph_commit_menu`) has no id line since `afbc994`.
- `ExtraIcons` in `crates/coris_ui/src/assets.rs` bundles `SquareSlash`, `MicOff`, `ListTree`, `List` and `Cloud`.

---

## Phase 1: Setup

- [X] T001 Create `crates/coris_git/tests/stash.rs` with `#![cfg(unix)]`, `mod common;` and the imports used by `crates/coris_git/tests/graph.rs` (plan.md Source Code).
- [X] T002 [P] Add the theme tokens of contracts/ui.md List frame and Stash row to `crates/coris_ui/src/theme.rs`:
  - the list widths 300, 340 and 400;
  - the filter field: height 26, background `#1d1f23`, radius 5;
  - `STASH_LANE` = `MUTED`;
  - the stash dot radii 4.5 and 1.6.

  Bundle `Archive` and `Tag` in `icon_assets!(ExtraIcons, …)` in `crates/coris_ui/src/assets.rs` if `gpui_kit` does not already bundle them; the chips, rows and stash chip use them.

---

## Phase 2: Foundational (blocks every story)

- [X] T003 Add the core types to `crates/coris_git/src/lib.rs` and re-export them:
  - the data-model.md `RefDetail` additions `RefDetail.commit`, `RefDetail.base` and `RefDetail.untracked`; `RefDetail.message` now applies to tags as well;
  - data-model.md `GraphOptions` (`GraphOptions.filter`, `GraphOptions.remotes`, `GraphOptions.stashes`, `GraphOptions.tags`, with `Default`);
  - data-model.md `StashMark` and `GraphRow.stash`;
  - data-model.md `STASH_COLOR`;
  - data-model.md `StashRef` (`StashRef.index`, `StashRef.id`) and `StashApplied`;
  - the data-model.md `GitError` addition `StashMoved`, with the message "the stash list changed".

  Update the doc comment on `LaneSegment.color` ("0 to 3, or `STASH_COLOR`").
- [X] T004 Change `Repository::graph` to `graph(&self, options: &GraphOptions)` and add `apply_stash`, `pop_stash`, `drop_stash` and `branch_from_stash` to `coris_git::Repository` in `crates/coris_git/src/lib.rs`, per contracts/core-api.md. Then:
  - `GitRepository::graph` in `crates/coris_git/src/repo.rs` passes `options` to `GraphWalker::open`; for now `open` reads only `filter` and `remotes`;
  - stub the four writes with `Err(GitError::Unsupported)` until their tasks;
  - update `crates/coris_ui/src/sample_repo.rs`: `graph` takes `GraphOptions`, and the four writes answer `Unsupported`;
  - update the callers in `crates/coris_ui/src/graph_view.rs` (`Graph::reload`) and `crates/coris_git/tests/graph.rs`;
  - check that `cargo test --workspace` still passes.
- [X] T005 [P] Unit tests in `crates/coris_git/src/lanes.rs` for `LaneState::push_stash` (contracts/core-api.md Tests, Unit):
  - a stash above HEAD opens lane 1 with `STASH_COLOR` and joins HEAD's lane at the base;
  - two stashes on one base take two lanes;
  - the next branch after a stash gets the color it would have got without the stash.
- [X] T006 Implement `LaneState::push_stash(id, base, base_is_head)` in `crates/coris_git/src/lanes.rs` per contracts/core-api.md Lanes: open the first free slot, colored `STASH_COLOR`, waiting for `base`, without calling `fresh_color`. It makes T005 pass.
- [X] T007 [P] Integration tests in `crates/coris_git/tests/graph.rs` (contracts/core-api.md Tests, Lists and Walker):
  - **Lists**:
    - `refs(Stash)` entries carry `commit`, `base` (the stash commit's first parent), git's message, and `untracked` true only for `stash push -u`;
    - `refs(Tag)` gives an annotated tag the first line of its annotation and a lightweight tag the tagged commit's summary, each with `commit` set.
  - **Walker**:
    - with stashes on, a stash row sits directly above its base, with `stash: Some(StashMark { name: "stash@{0}", .. })`, `parents == [base]`, no ref labels and `color == STASH_COLOR`;
    - the stash's index and untracked commits never become rows;
    - two stashes on one base keep stash order;
    - under Show All, a stash whose base no branch reaches still shows, together with its base;
    - with a branch filter, a stash whose base is not in the walk is left out;
    - with `stashes: false` there are no stash rows, and with `tags: false` there are no `Tag` labels, and the commit rows are the same in both cases;
    - `GraphWalker::position(id)` equals the row index after paging past it, and is `None` for a commit outside the walk.
- [X] T008 Fill the new fields in `crates/coris_git/src/refs.rs` per research R1:
  - for each stash, set `RefDetail.commit` from the stash oid, `RefDetail.base` from the commit's first parent, and `RefDetail.untracked` from `parent_count() >= 3`;
  - for each tag, set `RefDetail.commit` from `peel_to_commit`, and `RefDetail.message` from the annotation's first line (`peel_to_tag`, `message`), else from the commit's summary.
- [X] T009 Implement stash rows and the tags switch in `GraphWalker::open` and `next_page` in `crates/coris_git/src/graph.rs` per research R2 and contracts/core-api.md Reads:
  - honor `GraphOptions.tags` by skipping `refs/tags/` labels while keeping the tags as tips;
  - when `GraphOptions.stashes` is on, read the stashes (`stash_foreach`, `stash@{n}`, and the first parent as base). With no filter, push each base as a tip. After `walk.collect`, insert each stash oid directly above its base, keeping stash order, and drop stashes whose base is not in `ids`;
  - keep a `HashMap<Oid, (StashMark, Oid /* base */)>`. In `next_page`, build a stash row with `parents` cut to `[base]` and `refs` empty, lay it out with `push_stash`, and set `GraphRow.stash`;
  - add `position(&self, id)` over `ids`.

  It makes T007 pass.

**Checkpoint**: the walker gives stash rows and the lists carry their commits; both stories can start.

---

## Phase 3: User Story 1 - Find a stash or a tag (Priority: P1) 🎯 MVP

**Goal**: The toolbar shows Stashes and Tags with counts. The four chips open lists with a focused filter field, an "N of M" heading and "No matches". Clicking a stash or tag selects its commit, loading pages or going back to Show All when needed. Tag chips carry a tag icon.

**Independent Test**: Run quickstart.md section 3, items 1 to 5.

### Tests for User Story 1

- [X] T010 [US1] Unit test in `crates/coris_ui/src/graph_view.rs` for `list_matches(name, text, query)` (research R4):
  - an empty or blank query matches;
  - the query matches the name or the description, in any case;
  - a query that spans the two (`"v1.0 release"` against name `v1.0` and text `Release one`) matches, as `name + " " + text`;
  - a query that matches nothing returns false.

### Implementation for User Story 1

- [X] T011 [US1] Extend the `Graph` entity in `crates/coris_ui/src/graph_view.rs` per data-model.md `Graph` additions:
  - add `Graph.stashes`, `Graph.tags`, `Graph.show_stashes` and `Graph.show_tags` (both `true`), `Graph.menu_filter` and `Graph.pending_reveal`; data-model.md `Graph.branches` becomes a `Vec<BranchChoice>` from `branch_choices()`, keeping remote ones only while `remotes` is on, and data-model.md `Graph.merged` comes from `refs(Branch)`;
  - `GraphMenu` gains `Stashes` and `Tags`;
  - `reload` builds `GraphOptions` from `filter`, `remotes`, `show_stashes` and `show_tags`, and its background task also reads `branch_choices()`, `refs(Branch)`, `refs(Stash)` and `refs(Tag)`, so `First` carries them;
  - the lists are replaced in `first_page` on the same generation check as the rows.
- [X] T012 [US1] Implement `list_matches` and the shared list frame in `crates/coris_ui/src/graph_view.rs` per contracts/ui.md List frame and research R4. `graph_menu_list` builds rows with data-model.md `ListRow.check`, `ListRow.icon`, `ListRow.tint`, `ListRow.name`, `ListRow.text` and `ListRow.when` for the four menus, per the table in data-model.md `ListRow` (Repo text from the block's head label; Branches text from data-model.md `Graph.branches` and `Graph.merged`, age from `short_age`; Stashes and Tags text from data-model.md `RefDetail.message`). It then draws:
  - `graph-menu-filter`, an `InputState` created in `graph_toggle_menu` with the menu's placeholder and focused there, cleared on each open;
  - `graph-menu-count`: `REPOSITORIES · 3`, or `· N of M` while the query is not blank;
  - the rows that pass `list_matches`, or `graph-menu-none` "No matches";
  - a rule and the menu's hint text.

  The frame width depends on the list (Repo 300, Branches and Tags 340, Stashes 400). The Tags list is anchored to its chip's right edge. Keys in the field: Enter runs the first shown row's pick, and Escape closes the list and focuses the table. Row ids stay `graph-repo-*` and `graph-filter-*`, and are new for `graph-stash-<n>` and `graph-tag-<name>`. It makes T010 pass.
- [X] T013 [US1] Add the Stashes and Tags chips to `graph_toolbar` in `crates/coris_ui/src/graph_view.rs` per contracts/ui.md Toolbar. They come after Show Remote Branches, as `graph-stashes` and `graph-tags`, each with its icon, label, count in muted text and ▾. A chip's border is `PRIMARY` while its list is open, which the Repo and Branches chips get too.
- [X] T014 [US1] Implement reveal in `crates/coris_ui/src/graph_view.rs` per research R5 and data-model.md State transitions (Reveal):
  - `Graph::reveal(id)` selects and scrolls a loaded row through the existing selection path, so the details row opens;
  - when the row is not loaded but `GraphWalker::position` finds it, read pages on the background executor up to it, then select it;
  - when it is not in the walk and `filter` is set, store `Graph.pending_reveal`, switch to Show All, and retry once after `first_page`;
  - otherwise push a warning notification: "<name> is not in the graph".

  Stash rows of the Stashes list reveal `RefDetail.commit`, or `RefDetail.base` while `show_stashes` is off. Tag rows reveal `RefDetail.commit`. Picking a row closes the list first.
- [X] T015 [US1] Draw the tag icon in `ref_chip` in `crates/coris_ui/src/graph_view.rs`: an 11 `Tag` icon before the name in the tag color, for `RefLabelKind::Tag` only (contracts/ui.md Tag chips).
- [X] T016 [US1] Window tests in `crates/coris_ui/src/graph_view.rs` (contracts/ui.md Window tests: Chips, Filter, Reveal). Use a temporary repository with 2 stashes, 2 tags and more than 200 commits:
  - `graph-stashes` and `graph-tags` show the counts 2 and 2;
  - opening each of the four lists focuses `graph-menu-filter`; Tags with `rel` read "1 of 2", Stashes with `untracked` read "1 of 2", Branches with a branch name read "1 of N", and Repo with `zzz` shows `graph-menu-none`; Escape closes the list; reopening shows an empty field;
  - with Show Remote Branches on, the Branches list has `origin/main` with the text "remote";
  - clicking `graph-stash-0` selects the stash row;
  - clicking a tag beyond the first page loads to it and selects it;
  - with a branch filter that hides a tag, clicking the tag goes back to Show All and selects it;
  - update the existing `a_toolbar_list_opens_under_its_chip` and `the_repository_selector_and_the_branch_filter_choose_what_shows` tests for the new frame.

**Checkpoint**: User Story 1 works on its own, and quickstart.md section 3 passes.

---

## Phase 4: User Story 2 - Act on a stash (Priority: P2)

**Goal**: Stash rows draw as in the design, and their menu applies, pops, drops (confirmed), creates a branch from, and copies a stash. A conflict keeps the stash and warns (FR-002).

**Independent Test**: Run quickstart.md section 4, items 1 to 9.

### Tests for User Story 2

- [X] T017 [P] [US2] Integration tests in `crates/coris_git/tests/stash.rs` (contracts/core-api.md Tests, Writes):
  - a clean `apply_stash` returns `Clean` and keeps the stash;
  - a clean `pop_stash` returns `Clean` and removes it;
  - `drop_stash` removes it;
  - a conflicting apply and a conflicting pop each return `Conflicts`, keep the stash list unchanged, and leave a conflicted entry in the index;
  - apply over an overlapping local change returns `Command` and changes neither the files nor the stash list;
  - a `StashRef` made stale by a new `git stash push` returns `StashMoved`, and nothing changes;
  - `branch_from_stash` creates the branch at the base, switches to it and drops the stash;
  - an existing branch name returns `Command`; an invalid name returns `InvalidBranchName`.

### Implementation for User Story 2

- [X] T018 [US2] Implement the four writes in `crates/coris_git/src/repo.rs` per contracts/core-api.md Writes and research R3:
  - a private `check_stash(&StashRef)` reads the `refs/stash` reflog with `git2`. It returns `StashMoved` unless entry `StashRef.index` has `id_new() == StashRef.id`;
  - `git stash apply -q`, `pop -q` and `drop -q stash@{n}`, and `git stash branch <name> stash@{n}` after `is_valid_branch_name`, all through `run_git`;
  - on a non-zero exit, read the index with `git2`. Conflicted entries give `Ok(StashApplied::Conflicts)`; otherwise the result is `Command(output)`.

  It makes T017 pass.
- [X] T019 [US2] In `crates/coris_ui/src/git_panel.rs` per data-model.md `CommitOp` / `Op` additions:
  - add `Op::ApplyStash`, `Op::PopStash`, `Op::DropStash` and `Op::StashBranch { stash, name }`, and a `pub(crate) fn run_stash_op` the graph calls;
  - `Op::apply` maps `StashApplied::Conflicts` to `Outcome.conflicts`;
  - the four count in `writes()` (trust check) and `reloads_refs()`, and `StashBranch` also counts in `is_branch_op()`;
  - on `conflicts` from a stash op, push the warning "Stash applied with conflicts. Resolve them in Merge Changes; the stash was kept." (Migrate Changes keeps its own text);
  - add the `failure` titles "Could not apply the stash", "Could not pop the stash", "Could not drop the stash" and "Could not create the branch". For `StashMoved` the message reads "The stash list changed. Refresh and try again." (contracts/ui.md Stash menu).
- [X] T020 [US2] Draw stash rows in `crates/coris_ui/src/graph_view.rs` per contracts/ui.md Stash row:
  - `lane_color(STASH_COLOR)` is `STASH_LANE`;
  - in `cell`, a row with `stash` gets a hollow dot (editor background fill, grey stroke, 1.6 center);
  - `render_row` puts a grey chip with the `Archive` icon and data-model.md `StashMark.name` before the message;
  - `render_details` shows the base as the only parent, and the muted note "Stash · untracked files included" or "not included" from data-model.md `StashMark.untracked`.
- [X] T021 [US2] Add the stash menu to `crates/coris_ui/src/graph_view.rs` per contracts/ui.md Stash menu and research R8:
  - `graph_commit_menu` builds the six stash entries when the row has `stash`, with no id line;
  - `graph-menu-stash-apply` and `graph-menu-stash-pop` call `run_stash_op` at once;
  - `graph-menu-stash-drop` opens `dialog::destructive` ("Drop stash@{n}?", the message, and "Drop");
  - `graph-menu-stash-branch` opens the branch picker at its name step with the stash as target;
  - `graph-menu-stash-copy-name` and `graph-menu-stash-copy-hash` write to the clipboard;
  - the write entries fade while the block is busy, as in `023`.

  The `StashRef` (data-model.md `StashRef.index`, `StashRef.id`) is built by parsing `n` from data-model.md `StashMark.name` (`stash@{n}`) and the row's id.
- [X] T022 [US2] Let the branch picker create a branch from a stash in `crates/coris_ui/src/branch_picker.rs`. `open_branch_picker_at` takes a target, either a start commit (as today) or a `StashRef`. With a stash, Create runs `Op::StashBranch` through `run_stash_op`, and a refusal shows under the field, as `CreateBranch` does (`BranchOpFinished.create_error`).
- [X] T023 [US2] Window tests in `crates/coris_ui/src/graph_view.rs` (contracts/ui.md Window tests: Stash row, Commit menu, Stash ops):
  - the stash row sits above its base, and its menu shows the six entries and no id;
  - the commit menu's first child is `graph-menu-tag`;
  - Apply keeps the row and changes the file;
  - Pop removes the row after the reload;
  - Drop opens the dialog; Cancel keeps the stash and Drop removes it;
  - a conflicting Pop shows the warning and keeps the row;
  - Create Branch from Stash switches to the new branch, and the row is gone;
  - in an untrusted source, Apply opens the trust dialog first, and Cancel runs nothing.

**Checkpoint**: Both stories work, and quickstart.md section 4 passes.

---

## Phase 5: Remove the Repositories section (FR-003)

- [X] T024 Delete `crates/coris_ui/src/git_refs.rs` and `mod git_refs;` in `crates/coris_ui/src/lib.rs` (research R6). In `crates/coris_ui/src/git_panel.rs` per data-model.md `GitPanel` removals:
  - remove `ref_kind`, `ref_expanded`, `refs_open`, `set_ref_kind`, `reload_refs` and `toggle_ref_repo`, and the section's call in `render`;
  - make `run` read `refs(RefKind::Branch)` after ops that reload refs, and fix the `RepoBlock.refs` comment ("branches, for Sync and the graph's Branches list");
  - the Changes section takes the height whether it is open or closed;
  - update the module doc comment;
  - move any test of `git_refs.rs` worth keeping, such as the age texts, to where its function now lives, or drop it with the function.
- [X] T025 Update the tests in `crates/coris_ui/src/git_panel.rs` that set `ref_kind` (the stash test near `panel.ref_kind = RefKind::Stash`) to read `repo.refs(RefKind::Stash)` directly. Add a window test that the panel has no `git-section-refs` or `git-refs` element, and that `changes-view` fills the panel (contracts/ui.md Changes tab).

---

## Phase 6: Polish & Cross-Cutting Concerns

- [X] T026 [P] Add the Deviations table of plan.md (Tags hint, Repo list age, Stash details, Apply and Pop, Stash placement, Commit and stash menus, Remotes) to `specs/024-graph-stashes-tags/spec.md`.
- [X] T027 [P] Update `docs/ARCHITECTURE.md`:
  - **Commit graph**: stashes are rows that branch off their base; tags carry an icon; the toolbar lists stashes and tags with a filter and jumps to their commit; apply, pop, drop and branch from a stash.
  - **Source control**: no Repositories section; branches switch in the picker, and remotes go to Settings → Git (`026`).
- [X] T028 Run the gates `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`, and fix what they report.
- [X] T029 Walk through `specs/024-graph-stashes-tags/quickstart.md` sections 2 to 5 at 1440×900. Compare the toolbar, an open list, a stash row and the Changes tab with `screens/SourceControl.dc.html` and `screens/Main.dc.html`, using `cargo run -p coris_ui --features visual-test --example shot`. Record any difference from contracts/ui.md in the Deviations table of `spec.md`.

---

## Dependencies & Execution Order

- **Setup (T001–T002)**: no dependencies.
- **Foundational (T003–T009)**:
  - T003 comes before T004;
  - T005 → T006 (lanes), and T007 → T008 → T009 (lists, then walker; T009 needs T006);
  - T007 needs T004, because the tests call `graph(&GraphOptions)`.
- **US1 (T010–T016)**: after Phase 2.
  - T011 comes before T012–T014;
  - T010 → T012;
  - T013 needs T012 (`GraphMenu` variants and the frame);
  - T015 is independent;
  - T016 comes last.
- **US2 (T017–T023)**: after Phase 2, independent of US1 in the core.
  - T017 → T018 → T019;
  - T020 needs T009;
  - T021 needs T019 and T020;
  - T022 needs T019;
  - T023 comes last.
  - T020, T021 and T023 edit `graph_view.rs` like US1, so one person runs them after T016.
- **Phase 5 (T024–T025)**: after Phase 2; it touches `git_panel.rs`, so it does not run at the same time as T019.
- **Polish (T026–T029)**: after the phases they cover.

### Within each story

The tests are written first and fail, then the core, then the panel `Op`s, then the view, then the window tests.

## Parallel Examples

**Foundational**: T005 (`lanes.rs`) and T007 (`tests/graph.rs`) together, then T006 and T008 together (`lanes.rs` and `refs.rs`).

**User Story 1**: all tasks edit `graph_view.rs`, so they run in order.

**User Story 2**: T017 (`tests/stash.rs`) in parallel with US1's view work. Then T018 (`repo.rs`) and T020 (`graph_view.rs`) in parallel, and T019 (`git_panel.rs`) and T022 (`branch_picker.rs`) once T018 is done.

**Phase 5**: T024–T025 (`git_panel.rs`, `git_refs.rs`) can run beside US2's `graph_view.rs` tasks, as long as they do not overlap T019 in `git_panel.rs`.

## Implementation Strategy

### MVP first (User Story 1)

1. Phase 1 and Phase 2.
2. Phase 3: the chips, the filtered lists and the jump to a commit.
3. Stop and validate with quickstart.md section 3 and the gates.

### Incremental delivery

1. Setup and Foundational: the walker draws stash rows, and the lists carry their commits.
2. US1: Stashes and Tags in the toolbar, filters on all four lists.
3. US2: the stash menu and its operations.
4. Phase 5: the Repositories section goes away, and Changes fills the panel.
5. Polish: Deviations, `ARCHITECTURE.md`, gates and the visual walk.
