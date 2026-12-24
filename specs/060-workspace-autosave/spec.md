# Feature Specification: Workspace autosave

**Feature Branch**: `feat/060-workspace-autosave` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-22

**Status**: Draft

**Input**: User description: "Workspace saves itself when folders are added or removed, as in VS Code. Today a saved workspace's file is not rewritten when a folder is added or removed, so the change is lost when the window closes; an unsaved workspace of several folders has no key, so its layout, its place in the recent list and its reopening at start-up are all lost on close or Quit, without a question. Wanted: (A) a saved workspace rewrites its file at once; (B) an unsaved workspace of several folders is kept by Coris in its user data directory as an Untitled workspace, reopened after Quit, and closing its window asks Save / Don't Save / Cancel. Not chosen: forcing Save As when the second folder is added."

**Design reference**: `shoaldev/shoal-design` @ `f57d32b`. The close question reuses the "Unsaved changes · three choices" dialog of `screens/Dialogs.dc.html` (Don't save apart on the left; Cancel; Save as the default). The design draws no Untitled workspace title; the title text is decided here (see Deviations).

## Clarifications

### Session 2026-12-22

- Q: When an Untitled workspace drops to one folder or none, what happens? → A: it stays Untitled until its window is closed (as VS Code); its kept copy and layout stay.
- Q: Is an Untitled workspace listed in the recent list? → A: no; it comes back only by reopening its window after Quit.
- Q: Can Settings › General use the Workspace scope for an Untitled workspace? → A: yes; it writes into the kept copy, and Save As carries those settings into the new file.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - A saved workspace keeps its folders (Priority: P1)

A person has opened a `.coris-workspace` file. They add a folder (or several at once) or remove one. The file on disk changes at once, so closing the window, quitting, or opening the file on another machine shows the same folders.

**Why this priority**: today the change is silently lost; this is data loss in the most common multi-folder setup, and the fix stands alone.

**Independent Test**: open a workspace file, add a folder, quit Coris without any other action, read the file: the folder is listed. Remove it, read again: it is gone.

**Acceptance Scenarios**:

1. **Given** a window showing a workspace file with folders `api` and `web`, **When** the user adds `docs`, **Then** the file lists `api`, `web`, `docs` in that order before any other action, with a folder under the file's directory written relative to it as Save As does.
2. **Given** the same window, **When** the user removes `web` (after the existing question about its changed files), **Then** the file lists `api`, `docs`.
3. **Given** a workspace file holding `settings` and keys Coris does not know, **When** a folder is added, **Then** `settings` and the unknown keys are still in the file, unchanged.
4. **Given** a workspace file that cannot be written (read-only, disk full), **When** a folder is added, **Then** the folder is added in the window and an error toast names the file and the reason; nothing else is lost.

---

### User Story 2 - An unsaved multi-folder workspace survives Quit (Priority: P1)

A person opens one folder, then adds a second. Coris now shows an **Untitled workspace**. Without saving anything, they arrange tabs and quit. On the next start the same window comes back with both folders and the same layout.

**Why this priority**: today everything about this window is lost on Quit, without warning.

**Independent Test**: open one folder, add a second, open a file, quit, start Coris: the window shows both folders and the open file.

**Acceptance Scenarios**:

1. **Given** a window showing one folder opened alone, **When** the user adds a second folder, **Then** the window shows an Untitled workspace of both folders, its title reads "Untitled (Workspace)", and Coris has kept it in its user data directory without asking anything.
2. **Given** an Untitled workspace, **When** the user quits Coris, **Then** no question is asked, and on the next start the window reopens with the same folders and layout (open tabs, split, sidebars).
3. **Given** an Untitled workspace, **When** the user adds or removes a folder, **Then** the kept copy changes at once, as for a saved workspace (User Story 1).
4. **Given** an Untitled workspace, **When** the user opens the recent list (welcome screen, File › Open Recent, palette), **Then** it is not listed.
5. **Given** an Untitled workspace reduced to one folder or none, **Then** it stays an Untitled workspace (it does not turn back into a single-folder window) until it is closed.

---

### User Story 3 - Closing an Untitled workspace asks first (Priority: P2)

A person closes the window of an Untitled workspace. Coris asks whether to save the workspace to a file of their choice.

**Why this priority**: it keeps people from collecting Untitled workspaces they never wanted, and lets them turn a quick setup into a shared file. It needs User Story 2 to exist.

**Independent Test**: build an Untitled workspace, close its window, try each of the three answers.

**Acceptance Scenarios**:

1. **Given** an Untitled workspace, **When** the user closes its window, **Then** a dialog asks "Save workspace configuration as a file?" with Don't save (left, apart), Cancel and Save (default).
2. **Given** that dialog, **When** the user picks **Save**, **Then** the Save As file dialog opens; after a file is chosen the workspace is saved there and the window closes; if the file dialog is cancelled the window stays open.
3. **Given** that dialog, **When** the user picks **Don't save**, **Then** the window closes, and the kept copy and what Coris saved for it since it became Untitled are removed. The folders on disk, and the layout and agent sessions of the folder first opened alone, are as they were when the second folder was added.
4. **Given** that dialog, **When** the user picks **Cancel** (or presses Escape), **Then** the window stays open and nothing changes.
5. **Given** an Untitled workspace window with unsaved files or running agents, **When** the user closes it, **Then** the existing questions about those come first; the workspace question comes after them, and Cancel at any step keeps the window open.
6. **Given** an Untitled workspace, **When** the user opens another folder or workspace in the same window, **Then** the same question is asked before it is replaced; Cancel keeps the Untitled workspace.

---

### User Story 4 - Save As turns an Untitled workspace into a file (Priority: P2)

A person picks File › Save Workspace As… on an Untitled workspace. The workspace now lives in the chosen file, keeps its layout, and no Untitled copy is left behind.

**Why this priority**: completes the Untitled life cycle; without it Untitled copies pile up.

**Independent Test**: build an Untitled workspace with an open file, Save As to a chosen path, quit, start: the window shows the saved file's name, the same open file, and the recent list has the saved file.

**Acceptance Scenarios**:

1. **Given** an Untitled workspace with tabs open, **When** the user saves it as `team.coris-workspace`, **Then** the title becomes "team", the layout moves with it, `team` is added to the recent list, and the Untitled copy is removed.
2. **Given** a saved workspace, **When** the user saves it as another file, **Then** behavior is as today (the original file is not touched).

---

### Edge Cases

- Several Untitled workspaces in several windows each get their own kept copy; quitting reopens all of them.
- A kept Untitled copy whose folders have all disappeared still opens, with the folders marked unavailable, as a workspace file does today.
- A kept Untitled copy deleted by hand outside Coris while Coris is closed: its window is not reopened at start-up, as for any missing workspace today.
- Opening a folder that is already part of an Untitled workspace alone (File › Open Folder) opens it alone in its own window, as today; the two are different workspaces.
- Adding a folder already in the workspace changes nothing and writes nothing (the existing "already in this workspace" note).
- The Untitled copy is plain data: opening it executes nothing and declares no folder trusted; trust stays in the state database.
- Workspace settings: an Untitled workspace has a file, so the Workspace scope of Settings › General is available for it and writes into the kept copy; Save As carries those settings into the new file.
- Writing is atomic: a crash while writing leaves either the old or the new file, never a broken one.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: When a workspace has a file, adding or removing a folder MUST rewrite that file at once, keeping the folders' order, their names, the `settings` key and every key Coris does not know.
- **FR-002**: Writing the workspace file MUST be atomic, and a failed write MUST leave the window's folders as the user set them and show an error naming the file.
- **FR-003**: When a window without a workspace file comes to hold two or more folders, Coris MUST write the workspace to a new file in a `workspaces` folder of its user data directory and treat it as an **Untitled** workspace from then on.
- **FR-004**: An Untitled workspace MUST be found again the same way a saved one is: its layout is saved and it is reopened at the next start (FR-015).
- **FR-005**: An Untitled workspace's title (window title, Explorer header) MUST read "Untitled (Workspace)", and an Untitled workspace MUST NOT be listed in the recent list.
- **FR-006**: Quitting MUST NOT ask about Untitled workspaces.
- **FR-007**: Closing the window of an Untitled workspace MUST ask Save / Don't save / Cancel with the three-choice dialog of the design, after any existing question about unsaved files, running agents or busy terminals.
- **FR-008**: Don't save MUST remove the Untitled file and what Coris saved under it (layout, agent sessions, palette history). It MUST NOT remove anything saved for the folder that was first opened alone. Save MUST open Save As and close the window only once a file is written. Cancel MUST keep the window as it was.
- **FR-009**: Save As from an Untitled workspace MUST write the chosen file, move the saved layout and agent sessions to it, add the chosen file to the recent list, and remove the Untitled file.
- **FR-010**: An Untitled workspace that drops to one folder or none MUST stay Untitled until its window is closed.
- **FR-011**: The logic (when a workspace becomes Untitled, writing, moving and removing it) MUST live in core crates with unit tests; the close question and the title MUST have GPUI window tests.
- **FR-012**: The Workspace section of `docs/ARCHITECTURE.md` MUST describe the Untitled workspace and the rewrite on folder changes.
- **FR-013**: The Workspace scope of Settings › General MUST be available for an Untitled workspace, writing into its kept copy; Save As MUST carry those settings into the chosen file.
- **FR-014**: Replacing an Untitled workspace in its own window (Open Folder, Open Workspace, a recent entry, the palette) MUST ask the question of FR-007 first.
- **FR-015**: A start without a path MUST reopen every kept Untitled workspace, whatever the start-up setting says and also after a crash. A start with a path opens that path only; the Untitled workspaces wait for the next start without one.
- **FR-016**: A workspace file that is not valid JSON MUST NOT be overwritten by a folder change; the error is shown and the file is left as it is.

### Key Entities

- **Workspace file**: the `*.coris-workspace` JSON (`folders`, `settings`, unknown keys kept). Now rewritten on every folder change.
- **Untitled workspace**: a workspace file Coris created in its own user data directory, for a window of several folders the user never saved. It has the same content as any workspace file; what marks it Untitled is where it lives.
- **Saved layout / open-window record**: existing state-database rows keyed by the workspace; an Untitled workspace gets them like a saved one (but no recent entry), and they move or go away with it.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: After adding or removing a folder in a saved workspace, quitting at once and restarting shows the changed folder list in 100% of runs.
- **SC-002**: An Untitled workspace of several folders reopens after Quit with the same folders and open tabs in 100% of runs, with no question asked at Quit.
- **SC-003**: No path closes an Untitled workspace's window without either asking or the user having chosen Quit.
- **SC-004**: After Save As or Don't save, no Untitled file for that workspace remains in the user data directory.
- **SC-005**: Adding or removing a folder causes no visible pause in the window.

## Deviations from the design

- The design has no Untitled workspace; the title "Untitled (Workspace)" follows VS Code.
- The close question reuses the unsaved-file dialog's layout with its own text: title "Save workspace configuration as a file?", body "Its layout and new agent activity are lost if you don't save. The folders themselves are not touched." If a dedicated screen is wanted, it is open work in `../shoal-design`.

## Assumptions

- Folder rename inside Coris does not exist today; a folder's `name` only changes by editing the file by hand, so only add and remove trigger a rewrite. Changes made to the file by another program while it is open are out of scope (Coris writes the folders and settings it holds).
- Untitled files are never deleted automatically except by Don't save and Save As, as in VS Code.
- A single folder opened alone keeps working as today (no file, keyed by its folder); it only becomes Untitled when a second folder is added.
- The layout of the single-folder window is not copied for the folder itself; the window simply keeps what it shows, now saved under the Untitled workspace.
- No new state-database table is needed: the Untitled workspace is keyed by its file, as saved workspaces already are.
