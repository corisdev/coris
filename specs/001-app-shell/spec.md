# Feature Specification: App shell, workspace and file explorer

**Feature Branch**: `feat/001-app-shell`

**Created**: 2026-12-11

**Status**: Draft

**Input**: Milestone M1 of `docs/ARCHITECTURE.md`: dock layout, multi-folder workspace, file explorer, settings.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Open a folder and browse it (Priority: P1)

A developer starts Coris, opens a project folder and sees its files in an explorer panel. They expand and collapse directories and can tell at a glance which entries git ignores.

**Why this priority**: Every later feature (editing, git, agents) acts on an open project. Nothing else is usable without it.

**Independent Test**: Open a folder containing nested directories and a `.gitignore`; the tree matches the folder on disk.

**Acceptance Scenarios**:

1. **Given** Coris has no workspace open, **When** the user chooses "Open Folder" and picks a directory, **Then** the explorer shows that directory's children, directories before files, each group sorted by name.
2. **Given** an open project, **When** the user expands a directory, **Then** its children appear, and collapsing hides them again.
3. **Given** a project whose `.gitignore` excludes `target/`, **When** the explorer shows the root, **Then** `target/` is visibly dimmed.
4. **Given** an open project, **When** a file is created, renamed or deleted outside Coris, **Then** the explorer reflects the change within 1 second without user action.

---

### User Story 2 - Work with several folders in one workspace (Priority: P2)

A developer whose work spans several repositories adds them all to one workspace, saves it, and reopens it later with the same folders.

**Why this priority**: Multi-root workspaces are a stated product requirement and shape how projects are identified everywhere else, so the model must exist before other panels are built on it.

**Independent Test**: Add two folders, save the workspace to a file, quit, reopen the file; both folders are back in the same order.

**Acceptance Scenarios**:

1. **Given** a workspace with one folder, **When** the user adds a second folder, **Then** the explorer shows both as separate top-level roots.
2. **Given** a workspace with two folders, **When** the user removes one, **Then** it disappears from the explorer and nothing on disk is deleted.
3. **Given** a workspace with folders, **When** the user saves it and later opens the saved `.coris-workspace` file, **Then** the same folders appear in the same order.
4. **Given** a saved workspace that lists a folder which no longer exists, **When** it is opened, **Then** the other folders load and the missing one is shown as unavailable.
5. **Given** the user adds a folder that is already in the workspace, **When** they confirm, **Then** no duplicate is added and they are told why.

---

### User Story 3 - Arrange the window (Priority: P3)

A developer resizes the explorer, hides and shows it, and finds the window arranged the same way the next time they open the workspace.

**Why this priority**: The dock is the frame every later panel (editor, terminal, git, agents) plugs into, but a fixed layout would still be usable.

**Independent Test**: Resize and hide the explorer, quit, reopen the workspace; the layout is as it was left.

**Acceptance Scenarios**:

1. **Given** the default layout, **When** the user drags the explorer's edge, **Then** the panel resizes and the centre area takes the remaining space.
2. **Given** a visible explorer, **When** the user toggles it, **Then** it hides, and toggling again restores it at its previous size.
3. **Given** a changed layout, **When** the user reopens the same workspace, **Then** panel sizes and visibility are restored.

---

### User Story 4 - Settings apply in layers (Priority: P3)

A developer sets a preference for themselves, and a project overrides it for that project only.

**Why this priority**: Later milestones (notably the per-project language server switch) depend on layered settings, but M1 itself has few settings to show.

**Independent Test**: Set a value in user settings and a different value in one project's settings; that project resolves to its own value, every other project to the user's.

**Acceptance Scenarios**:

1. **Given** a value in user settings only, **When** a project's settings are resolved, **Then** the user value applies.
2. **Given** the same key in user, workspace and project settings, **When** resolved for that project, **Then** the project value wins; for another project in the workspace, the workspace value wins.
3. **Given** a settings file is edited while Coris runs, **When** it is saved, **Then** the new values apply without restarting.
4. **Given** a settings file with a syntax error, **When** it is loaded, **Then** the last valid values stay in effect and the user is shown where the error is.

### Edge Cases

- A directory with tens of thousands of entries: the explorer stays responsive and does not load collapsed subdirectories.
- A directory the user cannot read: shown as unreadable, the rest of the tree works.
- Symlinks, including cycles: shown as symlinks and never followed endlessly.
- A workspace folder that is nested inside another workspace folder: both are allowed and shown as separate roots.
- The workspace file is moved: folders stored with relative paths still resolve.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Users MUST be able to open a folder as a new workspace.
- **FR-002**: Users MUST be able to add folders to and remove folders from the open workspace.
- **FR-003**: The system MUST save a workspace to a `.coris-workspace` file and reopen it from that file.
- **FR-004**: The system MUST keep a list of recently opened workspaces and offer it on start.
- **FR-005**: The explorer MUST show each workspace folder as a tree, loading a directory's children only when it is expanded.
- **FR-006**: The explorer MUST mark entries excluded by git ignore rules.
- **FR-007**: The explorer MUST update when files change on disk.
- **FR-008**: Opening a folder MUST NOT run any program or script from that folder.
- **FR-009**: The window MUST provide a dock with left, bottom and right areas around a centre area, with resizable, hideable panels.
- **FR-010**: The system MUST restore each workspace's layout when it is reopened.
- **FR-011**: The system MUST resolve settings from user, workspace and project layers, the most specific layer winning per key.
- **FR-012**: The system MUST reload settings when their files change, and keep the last valid values when a file is invalid.

Out of scope for this feature: opening or editing file contents (M2), creating, renaming or deleting files from the explorer (M2), terminal, git and agent panels (M3 to M6).

### Key Entities

- **Workspace**: an ordered set of folders shown in one window, with its own settings layer and saved layout.
- **Project**: one folder of a workspace; the unit that settings, language servers, git repositories and agent sessions attach to.
- **Entry**: a file, directory or symlink inside a project, with its ignored state.
- **Settings layer**: a set of values from one source (user, workspace or project).

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: From a cold start, a user opens a folder and sees its top-level entries in under 2 seconds for a project of 100,000 files.
- **SC-002**: Expanding a directory of 10,000 entries shows them in under 500 ms, and scrolling stays smooth.
- **SC-003**: A change made on disk appears in the explorer within 1 second.
- **SC-004**: A saved workspace reopens with 100% of its folders, order and layout intact.
- **SC-005**: Opening any folder starts zero child processes.

## Assumptions

- macOS and Linux only for this feature.
- One workspace per window; multiple windows are not required yet.
- The settings UI is the settings files themselves; a graphical settings editor comes later.
- Git ignore state is derived from ignore files alone; no git repository access is needed in this feature.
