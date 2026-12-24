# Feature Specification: Rename the application to Coris

**Feature Branch**: `002-rebrand-coris`

**Created**: 2026-12-11

**Status**: Implemented

**Input**: The product is named Coris. The repository still uses the working name "ADE" in crate names, the binary, file names and text.

**Design reference**: `shoaldev/shoal-design` @ `0a29a70`

**Screens**: `screens/Brand.dc.html`, `brand/*.svg`, README section "Brand"

## User Scenarios & Testing *(mandatory)*

### User Story 1 - The product is called Coris everywhere a user looks (Priority: P1)

A developer installs and starts the application. The command they type, the window title and every piece of text they read say Coris.

**Why this priority**: The name is visible in every later feature. Renaming after more code exists costs more.

**Independent Test**: Build, run `coris`, read the window title and the README; search the repository for the old name.

**Acceptance Scenarios**:

1. **Given** a fresh build, **When** the user runs `coris`, **Then** the application starts, and no binary named `ade` is produced.
2. **Given** the running application, **When** the user reads the window title, **Then** it says "Coris".
3. **Given** the repository, **When** it is searched case-insensitively for "ade" as a whole word or as a crate-name prefix, **Then** every remaining match is listed in this spec's "Kept on purpose" section.

---

### User Story 2 - Files on disk use the new name (Priority: P1)

A developer saves a workspace and keeps per-project settings. Both use Coris's names.

**Why this priority**: File names are a compatibility surface. They must be final before anyone saves real workspaces.

**Independent Test**: Save a workspace and a project setting; check the names on disk.

**Acceptance Scenarios**:

1. **Given** an open workspace, **When** the user saves it, **Then** the file extension is `.coris-workspace`.
2. **Given** a project, **When** project settings are read or written, **Then** the path is `<project>/.coris/settings.toml`.

---

### User Story 3 - Brand assets are available to the application (Priority: P2)

The interface can show the Coris mark, and packaging can use the app icon, without reaching into another repository.

**Why this priority**: The title bar of spec 003 needs the mark. Packaging the icon into installers is later work.

**Independent Test**: The files exist under `assets/brand/` and are byte-identical to the design repository at the recorded commit.

**Acceptance Scenarios**:

1. **Given** the repository, **When** `assets/brand/` is listed, **Then** it contains the eight SVG files of `../shoal-design/coris/brand/`.

### Edge Cases

- No released version exists, so no migration from `.ade/` or `.ade-workspace` is provided. Files with the old names are ignored.
- "ADE" stays where it is the category, in the phrase "agent development environment (ADE)".

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Crates MUST be named `coris`, `coris_ui`, `coris_settings`, `coris_workspace`, `coris_project`, `coris_lsp`, `coris_git`, `coris_terminal`, `coris_agent`, with directory names to match.
- **FR-002**: The binary MUST be named `coris`.
- **FR-003**: The window title and all user-visible text MUST say "Coris". Lowercase `coris` is used only for the binary, crate names and file names.
- **FR-004**: The workspace file extension MUST be `coris-workspace`; the per-project settings directory MUST be `.coris`; the user settings file MUST be `~/.config/coris/settings.toml`.
- **FR-005**: README, `docs/`, existing specs, the project constitution (`.specify/memory/constitution.md`) and CI configuration MUST use the new names.
- **FR-006**: `assets/brand/` MUST contain the SVG files from the design repository at the recorded commit, unmodified.
- **FR-007**: No dependency version and no toolchain version changes as part of this feature.

### Kept on purpose

Result of `git grep -nPi '(?<![a-z])ade(?![a-z])'` over tracked and untracked files after the rename:

| Where | Match | Why it stays |
|---|---|---|
| `README.md`:3, `docs/ARCHITECTURE.md`:3, `.specify/memory/constitution.md`:3, `crates/coris/Cargo.toml`:3 | "agent development environment (ADE)" | The category of software, not the product name (Edge Cases). |
| `Cargo.lock`: three `checksum` lines | `…99ade5f…`, `…fd1ade9…`, `…09ade6d…` | Hexadecimal SHA-256 digests of third-party crates; the pattern only matches by chance. |
| `specs/002-rebrand-coris/` (all documents) | `ade`, `ade_*`, `.ade`, `ade-workspace`, ADE | This feature's own record of the old names; it has to name them. |

Outside this repository, `../shoal-design/coris/README.md` still names `crates/ade_ui`; that repository is read-only for this work.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: `cargo run -p coris` opens a window titled "Coris".
- **SC-003**: The repository search of User Story 1, scenario 3 returns only entries listed under "Kept on purpose".

## Assumptions

- No version has been released, so nobody has files with the old names; no migration is needed (see Edge Cases).
- Renaming the constitution's text is a wording change, not a change of principle: it is recorded as a patch amendment under the constitution's Governance section.
- Only the SVG files are copied; `brand-sheet.png` stays in the design repository as a reference image.
- The lockup SVGs keep the wordmark as live text, as delivered; converting it to outlines is packaging work, not part of this feature.
- Sample data in the design (folder names such as `.coris` in the file tree) already uses the new name and needs no change.
