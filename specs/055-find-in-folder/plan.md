# Implementation Plan: Find in Folder and Find in workspace like VS Code

**Branch**: `feat/055-find-in-folder` | **Date**: 2026-12-21 | **Spec**: [spec.md](./spec.md)

## Summary

Make the Search tab's "files to include" and "files to exclude" fields and their two toggles work, offer "Find in Folder…" on every folder of the Files tab (filling "files to include" in VS Code's `./path` form), and seed the query from the focused editor on Cmd/Ctrl Shift F. Pattern parsing, path decisions, the Find in Folder text and the seed live in `coris_project::search`, built on the `ignore` crate's gitignore matcher already in use; `coris_ui` swaps the faded fields for real ones and drops `010`'s folder scope menu.

## Technical Context

**Language/Version**: Rust, toolchain pinned in `rust-toolchain.toml`

**Primary Dependencies**: `ignore` 0.4 (gitignore matcher, walk), `regex` 1 (seed escaping) — both already in `coris_project`; `gpui-kit` 0.13 in `coris_ui`. No new dependency.

**Storage**: None; fields and toggles live for the session (FR-010).

**Testing**: `cargo test` — unit tests in `coris_project::search` (tempdir walks), GPUI window tests in `coris_ui` (`search.rs`, `files.rs`).

**Target Platform**: macOS and Linux desktop; patterns use `/`, paths compared through `Path` components (no hard-coded separators).

**Project Type**: Desktop app (Cargo workspace).

**Performance Goals**: First results within 1 s on 100,000 files with an exclude pattern (SC-004); Find in Folder on a subfolder walks only that subtree (R3).

**Constraints**: Search reads only; runs nothing, writes nothing (FR-012). The walk stays off the interface thread (`010` FR-006).

**Scale/Scope**: One file in `coris_project` (`search.rs`, with its tests), five in `coris_ui` (`search.rs`, `searching.rs`, `files.rs`, `workspace_actions.rs`, `lib.rs`).

## Constitution Check

| Principle | Check | Status |
|---|---|---|
| I. Core crates do not depend on GPUI | Filter, `folder_include`, `seed` in `coris_project`; views only hold text and flags. | Pass |
| II. Core logic is tested | Unit tests for every row of `contracts/search-filter.md` and walk pruning; window tests for fields, toggles, Find in Folder, seeding. | Pass |
| III. Repository code is untrusted | Search still reads files only; `searching_a_repository_with_hooks_runs_nothing` stays. | Pass |
| IV. No credentials | Not touched. | Pass |
| V. Protocol types stay inside wrappers | `Gitignore` is a private field; public API uses `String`, `Path`, `HashSet<PathBuf>`. | Pass |
| VI. Simplicity | No new crate, trait or dependency. `PathFilter`/`FolderFilter` split exists because the include text is parsed once per search but applied per folder (two concrete uses: multi-folder targeting and per-folder open files). | Pass |

Re-check after Phase 1: unchanged, pass.

## Project Structure

### Documentation (this feature)

```text
specs/055-find-in-folder/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/search-filter.md
├── checklists/requirements.md
└── tasks.md             # /speckit-tasks
```

### Source Code (repository root)

```text
crates/coris_project/src/
└── search.rs            # + PathFilter, FolderFilter, folder_include, seed; search_folder prunes with the filter

crates/coris_ui/src/
├── search.rs            # real include/exclude fields, two toggles, glob errors; scope menu removed
├── searching.rs         # find_in_workspace seeds the query; sync_search passes folder names
├── files.rs             # "Find in Folder…" on every directory row; event carries rel
├── workspace_actions.rs # find_in_folder fills "files to include"
└── lib.rs               # FilesEvent::FindInFolder { project, rel }
```

**Structure Decision**: Extend the existing `010` modules; no new module or crate. `docs/ARCHITECTURE.md` needs no change (no new crate, dependency or data flow); the M2 line gains a mention of `055` when done.

## Design notes

1. **Core first** (`coris_project::search`): `PathFilter::parse` splits on commas outside braces, translates items (R2), builds one `Gitignore` per folder for include and exclude, records anchored literal prefixes. `search_folder` uses `options.filter` in `filter_entry` (`walks`) and before reading a file (`searches`).
2. **Search panel**: replace `inert_field` for include/exclude with `Input`s wired like the query (Change → `schedule`, Enter → `run`); replace the inert toggles with `toggle_box`; `run` parses the filter (error → `self.error`), builds per-folder options (`hide_ignored = use_ignore && folder.hide_ignored`, `only` from open docs under the folder), and skips folders whose `folder()` is `None`; `skipped_ignored` follows the toggle.
3. **Find in Folder**: `menu_groups` adds `FindInFolder` to directory rows when the folder is available; the shell computes `folder_include(multi.then(name), rel)`, calls `search.set_include`, shows details, focuses the query and runs.
4. **Seeding**: `find_in_workspace` checks that the active center tab is a file and its editor has focus, reads `value()` and `selected_range()`, calls `seed`; on `Some`, `search.set_query` then `focus` (text selected) and run.
5. **Tests to replace**: `the_scope_limits_the_search_to_one_folder` becomes an include-pattern test; `find_in_folder_shows_the_search_tab` checks the field text.

## Complexity Tracking

None.
