# Implementation Plan: Rename the application to Coris

**Branch**: `002-rebrand-coris` | **Date**: 2026-12-11 | **Spec**: [spec.md](./spec.md)

**Input**: Feature specification from `specs/002-rebrand-coris/spec.md`

## Summary

Replace the working name "ADE" with "Coris" in every name a user or developer sees: crate and
directory names, the binary, the window title, the workspace file extension, the settings paths,
and the prose in README, `docs/`, specs and the constitution. Copy the brand SVGs from the design
repository. The work is mechanical: directories move with `git mv` so history follows them, text
changes follow a fixed table of old and new names ([contracts/names.md](./contracts/names.md)), and
a final case-insensitive search proves nothing was missed. No behavior, dependency or toolchain
changes.

## Technical Context

**Language/Version**: Rust, edition 2024, toolchain pinned to 1.100.1 in `rust-toolchain.toml` (unchanged)

**Primary Dependencies**: `gpui-kit` 0.13 for the binary and UI crate; `serde`, `toml`, `serde_json`, `thiserror` in core crates (all unchanged)

**Storage**: Files only: the `*.coris-workspace` JSON file, `~/.config/coris/settings.toml`, `<project>/.coris/settings.toml`. Only names change; formats do not.

**Testing**: `cargo test --workspace`; quality gates `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D warnings`

**Target Platform**: macOS and Linux desktop

**Project Type**: Desktop application, Cargo workspace of nine crates under `crates/`

**Performance Goals**: N/A (rename only)

**Constraints**: No version changes in `Cargo.toml` dependencies or `rust-toolchain.toml` (FR-007). `Cargo.lock` may change only in the nine package names. Brand SVGs copied byte for byte (FR-006).

**Scale/Scope**: 9 crates, about 20 tracked source and doc files, 8 SVG files

## Constitution Check

*GATE: Must pass before Phase 0 research. Re-check after Phase 1 design.*

| Principle | Check | Result |
|---|---|---|
| I. Core crates do not depend on GPUI | Renaming keeps the dependency graph identical: only `coris_ui` and `coris` depend on `gpui-kit`. The constitution text is updated to the new crate names. | Pass |
| II. Core logic is tested | No behavior is added. The workspace file extension is a user-facing contract, so a unit test pins `WORKSPACE_FILE_EXTENSION == "coris-workspace"` (research R6). | Pass |
| III. Repository code is untrusted | Unaffected. | Pass |
| IV. Holds no credentials | Unaffected. | Pass |
| V. External protocols behind own types | Unaffected. | Pass |
| VI. Simplicity | No new crate, trait or dependency. | Pass |
| Quality gates | fmt, clippy and test must pass after the rename (SC-001). | Required by tasks |
| Governance: amendments | Changing the constitution's text is an amendment. It is a wording change with no change of principle, so it is a PATCH bump, 1.0.0 to 1.0.1, with the reason stated (research R5). | Pass |
| Workflow: own branch | The constitution asks for one branch per feature. The plan script names it `002-rebrand-coris`; the working tree is still on `main`. Implementation creates the branch before the first commit. | Pass with action |

Post-design re-check: the design artifacts add no crate, dependency or abstraction. All gates still pass.

## Project Structure

### Documentation (this feature)

```text
specs/002-rebrand-coris/
├── spec.md
├── plan.md              # This file
├── research.md          # Phase 0
├── data-model.md        # Phase 1
├── quickstart.md        # Phase 1
├── contracts/
│   └── names.md         # Phase 1: every user-facing name, old and new
├── checklists/
│   └── requirements.md
└── tasks.md             # Phase 2 (/speckit-tasks), not created here
```

### Source Code (repository root)

```text
Cargo.toml                    # members, default-members, [workspace.dependencies] paths
Cargo.lock                    # regenerated: package names only
README.md
docs/ARCHITECTURE.md          # prose, crate table, dependency diagram (re-aligned)
.specify/memory/constitution.md
specs/001-app-shell/spec.md
assets/brand/                 # new: 8 SVG files from ../shoal-design/coris/brand at 0a29a70
crates/
├── coris/                    # was ade: binary `coris`
├── coris_ui/                 # was ade_ui: APP_NAME = "Coris", window text
├── coris_settings/           # was ade_settings: doc paths ~/.config/coris, .coris
├── coris_workspace/          # was ade_workspace: WORKSPACE_FILE_EXTENSION, new test
├── coris_project/
├── coris_lsp/
├── coris_git/
├── coris_terminal/
└── coris_agent/
.github/workflows/ci.yml      # checked; contains no old names today
```

**Structure Decision**: The existing Cargo workspace layout is kept; only directory and package
names change. `assets/brand/` is a new top-level folder for non-code assets, so that spec 003 and
later packaging read the mark from this repository instead of the design repository.

## Complexity Tracking

No constitution violations to justify.
