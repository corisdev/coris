# Research: Rename the application to Coris

The Technical Context has no open questions. The decisions below settle how the rename is done.

## R1. Moving the crates

- **Decision**: Move each crate directory with `git mv crates/ade_x crates/coris_x`, then change
  package names in each crate's `Cargo.toml` and the paths in the workspace `Cargo.toml`.
- **Rationale**: `git mv` lets `git log --follow` and blame keep history across the move. `members =
  ["crates/*"]` picks the new directories up without change.
- **Alternatives considered**: Keep directory names and change only package names. Rejected:
  directory and crate names would disagree, and FR-001 asks for both.

## R2. Changing text

- **Decision**: Apply the fixed table in [contracts/names.md](./contracts/names.md), one pattern at
  a time, then review the diff by hand. Prose is edited by hand, not by pattern, because "ADE" as a
  product name becomes "Coris", but "ADE" as the category stays as "agent development environment
  (ADE)".
- **Rationale**: Blind replacement of `ade` would hit words like "made" and "grade" and would turn
  the category phrase into the product name.
- **Alternatives considered**: A single case-insensitive search and replace. Rejected for the reason above.

## R3. `Cargo.lock`

- **Decision**: Let Cargo rewrite it on the next `cargo metadata` or build, offline, then check that
  `git diff Cargo.lock` touches only the nine internal package names.
- **Rationale**: Keeps every external version pinned (FR-007) and avoids running `cargo update`.
- **Alternatives considered**: Edit the lock file by hand. Rejected: error-prone, and Cargo would
  rewrite it anyway.

## R4. User-visible text in the window

- **Decision**: `APP_NAME` in `coris_ui` becomes `"Coris"`, used for the window title. The
  placeholder text in the empty window becomes "Coris". Spec 003 replaces that placeholder.
- **Rationale**: FR-003: user-visible text says "Coris".

## R5. Constitution

- **Decision**: Replace the product name and crate names, open with "Coris is a Rust-native agent
  development environment (ADE)", and bump the version from 1.0.0 to 1.0.1 with Last Amended
  2026-12-11.
- **Rationale**: The Governance section requires an amendment to state its reason. Renaming changes
  no principle, so under semantic versioning it is a PATCH.
- **Alternatives considered**: Leave the constitution unchanged. Rejected: it would name crates
  that no longer exist, and FR-005 lists it.

## R6. Tests

- **Decision**: Add a unit test in `coris_workspace` that checks `WORKSPACE_FILE_EXTENSION` equals
  `"coris-workspace"`. Existing tests need only the import renames.
- **Rationale**: The extension is a compatibility surface (User Story 2). A test stops it from
  changing without anyone noticing.
- **Alternatives considered**: No new test, since no logic changes. Rejected: the extension is
  exactly the kind of constant that later drifts.

## R7. Brand assets

- **Decision**: Copy the eight files from `../shoal-design/coris/brand/*.svg` to `assets/brand/` after
  checking that the design checkout is at `0a29a70` with a clean `brand/` folder. Then compare
  checksums with `git -C ../shoal-design show 0a29a70:brand/<file>`.
- **Rationale**: FR-006 asks for unmodified files at the recorded commit. The design repository is
  read-only for this work.
- **Alternatives considered**: Also copy `brand-sheet.png`. Rejected: it is a reference image, not
  an asset (spec Assumptions). Embed the SVGs in the binary now. Deferred to spec 003, which first
  uses the mark.

## R8. Stale build output

- **Decision**: Prove that no `ade` binary is produced with `cargo metadata`, whose target list must
  contain the `coris` binary and nothing named `ade`. Do not judge by `target/`, which still holds
  old artifacts.
- **Rationale**: A clean rebuild of GPUI is slow, and `target/` is ignored by git.

## R9. Untracked files of spec 003

- **Decision**: `crates/coris_ui/src/theme.rs` and `sample.rs` are untracked and belong to spec 003.
  They move with the directory. The one old name in them (the `.ade` folder in `sample.rs`) is fixed
  in the working tree, and the files are committed with spec 003, not here.
- **Rationale**: Each feature is its own commit, as the user asked.

## R10. Search that proves completeness (SC-003)

- **Decision**: `git grep -nPi '(?<![a-z])ade(?![a-z])'` over all tracked files, `Cargo.lock`
  included. It matches `ADE`, `ade_x`, `.ade`, `ade-workspace` and `ade` alone, but not words such
  as "made" or "grade".
- **Expected remaining matches**: the category phrase "agent development environment (ADE)", and
  this feature's own spec documents, which must name the old names. Both are listed in the spec's
  "Kept on purpose" section during implementation.
