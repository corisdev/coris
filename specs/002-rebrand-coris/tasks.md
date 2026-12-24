---

description: "Task list for renaming the application to Coris"
---

# Tasks: Rename the application to Coris

**Input**: Design documents from `specs/002-rebrand-coris/`

**Prerequisites**: plan.md, spec.md, research.md, data-model.md, contracts/names.md, quickstart.md

**Tests**: The spec asks for no new tests. The plan adds one unit test that pins the workspace file
extension (research R6, constitution principle II). It is part of User Story 2.

**Organization**: Tasks are grouped by user story. The old and new names for every task are in
[contracts/names.md](./contracts/names.md). Do not replace `ade` blindly: edit prose by hand so the
category phrase "agent development environment (ADE)" stays (research R2).

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependencies)
- **[Story]**: Which user story this task belongs to (US1, US2, US3)

## Starting state

The nine crate directories were already moved with `git mv` (`crates/ade*` to `crates/coris*`,
staged), but no file contents were changed. The workspace does not build until Phase 2 is done.
`crates/coris_ui/src/theme.rs` and `sample.rs` are untracked and belong to spec 003 (research R9).

---

## Phase 1: Setup

**Purpose**: Branch and confirm the starting state

- [X] T001 Create and switch to branch `002-rebrand-coris` from `main`, keeping the working tree (`git switch -c 002-rebrand-coris`), at the repository root
- [X] T002 Confirm `git status` shows the nine renames `crates/ade*` to `crates/coris*`; for any crate not yet moved, run `git mv crates/ade_<x> crates/coris_<x>` in `crates/` (research R1)

---

## Phase 2: Foundational (the workspace builds under the new names)

**Purpose**: Package names, paths and `use` statements, so every later task can build and test

**⚠️ CRITICAL**: No user story can be verified until `cargo build --workspace` passes

- [X] T003 Update `Cargo.toml` at the root: `default-members = ["crates/coris"]`; `[workspace.dependencies]` keys and paths to `coris_settings` and `coris_ui`; the comment to name `coris_ui` and the `coris` binary
- [X] T004 [P] Rename the package to `coris`, the dependency to `coris_ui`, and the description to "Coris, an agent development environment (ADE)." in `crates/coris/Cargo.toml`; call `coris_ui::run()` in `crates/coris/src/main.rs`
- [X] T005 [P] Rename the package and its `coris_settings` dependency in `crates/coris_lsp/Cargo.toml`; update the `use` and the doc link to `coris_settings::LspSettings` in `crates/coris_lsp/src/lib.rs`
- [X] T006 [P] Rename the package, its `coris_settings` dependency, and the description to "Multi-root workspaces and the .coris-workspace file." in `crates/coris_workspace/Cargo.toml`; update `use coris_settings::Settings` in `crates/coris_workspace/src/lib.rs`
- [X] T007 [P] Rename the package in `crates/coris_agent/Cargo.toml`, `crates/coris_git/Cargo.toml`, `crates/coris_project/Cargo.toml`, `crates/coris_settings/Cargo.toml`, `crates/coris_terminal/Cargo.toml` and `crates/coris_ui/Cargo.toml`
- [X] T008 Let Cargo rewrite `Cargo.lock` offline (`cargo metadata --offline --format-version 1 > /dev/null`), then check that `git diff Cargo.lock` changes only the nine internal package names and no `version` line (research R3, FR-007)
- [X] T009 Run `cargo build --workspace` from the root `Cargo.toml` and fix any remaining old crate name it reports

**Checkpoint**: The workspace builds; user story work can begin

---

## Phase 3: User Story 1 - The product is called Coris everywhere a user looks (Priority: P1) 🎯 MVP

**Goal**: The binary, the window and every document say Coris

**Independent Test**: Build, run `coris`, read the window title and the README; the quickstart steps 2 and 3 pass

### Implementation for User Story 1

- [X] T010 [P] [US1] Set `APP_NAME` to `"Coris"`, replace the window text "ADE: Agent Development Environment" with "Coris", and rename the crates listed in the module doc in `crates/coris_ui/src/lib.rs` (research R4)
- [X] T011 [P] [US1] Change "ADE never stores API keys" to "Coris never stores API keys" in the module doc of `crates/coris_agent/src/lib.rs`
- [X] T012 [P] [US1] Retitle `README.md` to "# Coris" and open with "Coris is an agent development environment (ADE): a Rust-native desktop app for running and supervising AI coding agents …"
- [X] T013 [P] [US1] In `docs/ARCHITECTURE.md`: replace the product name in prose (opening sentence as in T012, "Coris stores none"); rename every crate in the table and the text; re-align the dependency diagram so the arrows of the `coris_workspace` and `coris_lsp` lines still start under `coris_ui`'s arrow; change the paths to `*.coris-workspace`, `~/.config/coris/settings.toml` and `<project>/.coris/settings.toml` (data-model.md: Workspace file.Name, Settings layers.Path)
- [X] T014 [P] [US1] In `.specify/memory/constitution.md`: title "# Coris Constitution"; open with "Coris is a Rust-native agent development environment (ADE): …"; rename the crates in principle I; replace "ADE" with "Coris" in principles III and IV; set **Version** 1.0.1 and **Last Amended** 2026-12-11 (research R5)
- [X] T015 [P] [US1] In `specs/001-app-shell/spec.md`: replace the product name "ADE" with "Coris" and `.ade-workspace` with `.coris-workspace` (data-model.md: Workspace file.Name)
- [X] T016 [P] [US1] Check `.github/workflows/ci.yml` for old names (expected: none; it calls `cargo` with `--workspace` only) and change any found (FR-005)
- [X] T017 [US1] Run quickstart steps 2 and 3 from `specs/002-rebrand-coris/quickstart.md`: `cargo metadata` lists the `coris` binary and nothing named `ade`, and `cargo run -p coris` opens a window titled "Coris"

**Checkpoint**: User Story 1 works on its own

---

## Phase 4: User Story 2 - Files on disk use the new name (Priority: P1)

**Goal**: The workspace file and the settings paths carry Coris's names

**Independent Test**: `cargo test -p coris_workspace` passes, including the extension test; the settings docs name the new paths

### Implementation for User Story 2

- [X] T018 [P] [US2] Set `WORKSPACE_FILE_EXTENSION` to `"coris-workspace"` and change the doc comments to `*.coris-workspace` in `crates/coris_workspace/src/lib.rs` (data-model.md: Workspace file.Name)
- [X] T019 [US2] Add the unit test `workspace_file_extension_is_coris_workspace`, asserting `WORKSPACE_FILE_EXTENSION == "coris-workspace"`, to the `tests` module of `crates/coris_workspace/src/lib.rs` (data-model.md: Workspace file.Rule; depends on T018)
- [X] T020 [P] [US2] Change the settings paths in the module doc to `~/.config/coris/settings.toml`, the `.coris-workspace` file and `<project>/.coris/settings.toml` in `crates/coris_settings/src/lib.rs` (data-model.md: Settings layers.Path)
- [X] T021 [P] [US2] Change the sample folder `.ade` to `.coris` in `API_TREE` in `crates/coris_ui/src/sample.rs`; the file stays untracked and is committed with spec 003 (research R9)
- [X] T022 [US2] Run `cargo test -p coris_workspace -p coris_settings` (tests in `crates/coris_workspace/src/lib.rs` and `crates/coris_settings/src/lib.rs`) and confirm the new test runs and passes

**Checkpoint**: User Stories 1 and 2 both work on their own

---

## Phase 5: User Story 3 - Brand assets are available to the application (Priority: P2)

**Goal**: The eight Coris SVG files are in this repository

**Independent Test**: Quickstart step 5: eight files, all byte-identical to the design repository at `0a29a70`

### Implementation for User Story 3

- [X] T023 [US3] Check that `git -C ../shoal-design rev-parse --short HEAD` prints `0a29a70` and `git -C ../shoal-design status --porcelain brand/` prints nothing; if either fails, stop and report, and do not change `../shoal-design` (research R7)
- [X] T024 [US3] Create `assets/brand/` and copy the eight files from `../shoal-design/coris/brand/*.svg` into it, without `brand-sheet.png` (data-model.md: Brand asset.Set)
- [X] T025 [US3] Compare each file in `assets/brand/` with `git -C ../shoal-design show 0a29a70:brand/<file>` using `cmp`; every file must match (data-model.md: Brand asset.Rule)

**Checkpoint**: All user stories work on their own

---

## Phase 6: Polish & Cross-Cutting Concerns

- [X] T026 Run `git grep -nPi '(?<![a-z])ade(?![a-z])'` (research R10) and fix any match that is not on purpose; replace the placeholder under "Kept on purpose" in `specs/002-rebrand-coris/spec.md` with each remaining match and its reason
- [X] T027 Run `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` from the root `Cargo.toml` and record each result in the report (SC-001)
- [X] T028 Run quickstart step 7 from `specs/002-rebrand-coris/quickstart.md`: no change to `rust-toolchain.toml`, no `version` change in `Cargo.lock` (FR-007)
- [X] T029 Commit on `002-rebrand-coris`. Stage only this feature's paths: `Cargo.toml`, `Cargo.lock`, `crates/` (without `crates/coris_ui/src/theme.rs` and `sample.rs`), `README.md`, `docs/ARCHITECTURE.md`, `docs/DESIGN-SYNC.md` (defines the Design reference block this spec uses), `.specify/memory/constitution.md`, `specs/001-app-shell/spec.md`, `specs/002-rebrand-coris/` and `assets/brand/`. Leave `specs/003-main-shell/` unstaged. Do not push. Then stop and report before starting spec 003

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)**: none
- **Foundational (Phase 2)**: after Setup; blocks every story, because nothing builds before it
- **User Stories (Phases 3 to 5)**: after Phase 2; independent of each other
- **Polish (Phase 6)**: after all stories. T026 needs every rename done; T029 comes last

### User Story Dependencies

- **US1 (P1)**: after Phase 2; no dependency on other stories
- **US2 (P1)**: after Phase 2; no dependency on US1. T013 (US1) also updates the settings paths in `docs/ARCHITECTURE.md`; US2's own test does not depend on it
- **US3 (P2)**: needs only Phase 1. It touches no Rust code, so it can run in parallel with Phase 2

### Within Each Story

- T019 after T018 (same file)
- T017 after T010 to T016; T022 after T018 to T021

### Parallel Opportunities

- Phase 2: T004 to T007 touch different crates and run in parallel after T003
- US1: T010 to T016 are all different files
- US2: T018, T020 and T021 are different files
- US3 is independent of all Rust work

---

## Parallel Example: User Story 1

```text
Task: "T010 APP_NAME and window text in crates/coris_ui/src/lib.rs"
Task: "T012 Title and opening sentence in README.md"
Task: "T013 Prose, crate table, diagram and paths in docs/ARCHITECTURE.md"
Task: "T014 Names and version 1.0.1 in .specify/memory/constitution.md"
Task: "T015 Product name and extension in specs/001-app-shell/spec.md"
```

## Parallel Example: User Story 2

```text
Task: "T018 WORKSPACE_FILE_EXTENSION in crates/coris_workspace/src/lib.rs"
Task: "T020 Settings paths in crates/coris_settings/src/lib.rs"
Task: "T021 .coris sample folder in crates/coris_ui/src/sample.rs"
```

---

## Implementation Strategy

### MVP First (User Story 1)

1. Phases 1 and 2: the workspace builds under the new names
2. Phase 3: binary, window and docs say Coris
3. **Validate**: quickstart steps 2 and 3

### Incremental Delivery

1. Add US2: on-disk names and the extension test, then validate with T022
2. Add US3: brand assets, then validate with T025
3. Polish: the completeness search, quality gates, one commit

The user asked for one commit per feature, so the stories are not committed separately; T029
makes the single commit.

---

## Notes

- [P] tasks touch different files and have no dependency on unfinished tasks
- Never edit `../shoal-design`; it is read-only
- No dependency or toolchain version changes (FR-007)
