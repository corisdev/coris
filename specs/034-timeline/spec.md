# Feature Specification: Timeline view

**Feature Branch**: `feat/034-timeline`

**Created**: 2026-12-13

**Status**: Implemented

**Input**: A Timeline view in the right sidebar, after Tasks: the history of the active file, newest first, merged from three sources: Git commits that touched it, edits agents made to it, and the user's own saves kept as local history. Each entry can be compared with the one before it or with the current file, restored, or followed to its commit or session. Depends on `003-main-shell` (the right sidebar's icon bar), `018-editor` (the active file, saves, restoring into a buffer), `021-source-control-review` (the diff view), `027-agent-sessions` (agent edits and their pre-edit text) and `coris_git` reads.

**Design reference**: `corisdev/coris-design` @ `7c0beff` (the Timeline panel is unchanged since `dae88b2`; later commits touch only the composer and chat). Synced to `dae88b2` on 2026-12-14: `2a56330`, `10401d7` and `dae88b2` change only the shared chrome (no logo or menu labels in the title bar, the running and needs-you counts in the Sessions header, the language server item in the status bar), owned by `003`, `035`, `027` and `019`.

**Screens**: `screens/Timeline.dc.html` (`Main` opened on the Timeline view with `orders.rs` active: header, file line, entries, "Load more", footer line, the Timeline icon in the right sidebar's bottom bar); `screens/MenuBar.dc.html` (View › Timeline)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Relation to other specs

- `003-main-shell`: the right sidebar's icon bar gains Timeline (clock with arrow), after Tasks (`033-tasks`).
- `018-editor`: the active editor tab decides the file; a save there is what local history records; Restore Contents edits that tab's buffer.
- `021-source-control-review`: comparisons open in its diff view.
- `027-agent-sessions`: agent edits come from its review store (each change recorded with the text before it), kept with saved sessions; Open Session selects the session.
- `035-menu-bar`: View › Timeline opens this view.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - See a file's Git history and compare a version (Priority: P1)

A developer opens a file and the Timeline view shows the commits that changed it. Clicking one shows what that commit changed in the file.

**Why this priority**: Git history is available for every tracked file with no new storage, and it is the part of the view most often used.

**Independent Test**: In a repository where `src/orders.rs` has 60 commits, open the file and the view: the 50 newest commits are listed with message, folder · author and relative time; "Load more" adds the rest; clicking one opens a diff of the file between that commit's parent and the commit.

**Acceptance Scenarios**:

1. **Given** the right sidebar, **When** it renders, **Then** the bottom bar shows the Timeline icon after Tasks, and the view is titled "Timeline" with Pin the Current Timeline, Refresh and Filter on the right of the title row.
2. **Given** an active editor tab, **When** the view renders, **Then** a line under the title shows the file name and, muted, "<folder> · <directory>" ("orders.rs api · src/routes").
3. **Given** a tracked file, **When** the view renders, **Then** its commits are listed newest first, each with a commit icon, the message's first line, "<folder> · <author>" in muted text and the relative time on the right; the author reads "You" when the commit's author email is the repository's `user.email`.
4. **Given** relative times, **When** rendered, **Then** they read "now", "<n> mins", "<n> hrs", "<n> days", "<n> wks", "<n> mos", "<n> yrs" (singular for 1).
5. **Given** more entries than shown, **When** the user presses "Load more" at the end, **Then** the next 50 entries are appended; "Load more" is gone when nothing is left.
6. **Given** a click on a commit, **When** it opens, **Then** the diff view shows the file at the entry before it (older) on the left and at the commit on the right, titled "<file> (<short id>) ↔ (<short id>)"; for the oldest entry the left side is empty.
7. **Given** a file renamed in history, **When** listed, **Then** commits before the rename are included and compared under the old path.
8. **Given** no active editor, an untracked file or a folder that is not a repository, **When** the view renders, **Then** it shows the entries it has from other sources, or "No history for this file" (or "Open a file to see its history" with no editor).

---

### User Story 2 - Entry actions (Priority: P1)

**Why this priority**: Comparing with the current file and getting a version back are why a timeline is opened.

**Independent Test**: Right-click a commit two versions back: Compare with File shows the diff against the open buffer; Restore Contents puts that version in the buffer, unsaved, and Undo takes it back; Copy Commit ID copies the full id; Open Session is disabled.

**Acceptance Scenarios**:

1. **Given** the context menu of an entry, **When** it opens, **Then** it offers Compare with File, Restore Contents, Copy Commit ID and Open Session; items that do not apply to the entry are disabled, not hidden (Copy Commit ID only for commits, Open Session only for agent edits).
2. **Given** Compare with File, **When** chosen, **Then** the diff view shows the entry's version on the left and the editor's current buffer on the right.
3. **Given** Restore Contents, **When** chosen, **Then** the editor tab's buffer is replaced with the entry's version as one undoable edit and left unsaved; nothing is written to disk until the user saves.
4. **Given** Copy Commit ID, **When** chosen, **Then** the full commit id is on the clipboard.
5. **Given** the footer, **When** the view renders, **Then** it reads "Click an entry to compare that version with the one before it. Right-click: Compare with File, Restore Contents, Copy Commit ID, Open Session."

---

### User Story 3 - Agent edits in the file's history (Priority: P2)

The developer sees where an agent changed the file, alongside commits, and can open the session that did it.

**Why this priority**: What makes this timeline Coris's own; it depends on the review store of `027`.

**Independent Test**: In a session, have the agent edit `orders.rs` twice in two turns; the view shows two "Edited by <agent>" entries with the session's title and line counts; clicking one shows exactly that edit; Open Session selects the session.

**Acceptance Scenarios**:

1. **Given** an agent edit of the file recorded by `027`, **When** listed, **Then** the entry shows the agent's dot, "Edited by <agent>", then muted "<session title> · +<added> −<removed>" (a zero count left out), and its relative time.
2. **Given** several edits to the file within one turn, **When** listed, **Then** they form one entry, the file as it was before the turn's first edit and after its last.
3. **Given** a click on an agent edit, **When** it opens, **Then** the diff view shows the text before and after that edit.
4. **Given** Open Session, **When** chosen, **Then** the session is selected in the sessions sidebar and its chat shown at the turn of the edit.
5. **Given** an agent edit that was later rejected in review, **When** listed, **Then** it is still listed, with "rejected" after the line counts; an edit rejected only in part shows its counts alone.
6. **Given** a session that is deleted, **When** the view renders, **Then** its edits disappear with it: `027` keeps the pre-edit text only with the saved session.

---

### User Story 4 - Local history of saves (Priority: P2)

Every save the user makes in Coris is kept, so a version between commits can be found again.

**Why this priority**: Covers the gap between commits; needs new storage, so it comes after the sources Coris already has.

**Independent Test**: Save a file three times with different text; the view shows three "File Saved" entries; clicking the middle one shows the change between the first and second save; restart Coris and they are still there.

**Acceptance Scenarios**:

1. **Given** a save from the editor (by the user or auto save) that changes the file's content, **When** it is written, **Then** the saved text is recorded and an entry shows a hollow dot, "File Saved", muted "local history" and its relative time.
2. **Given** a save that writes the same content as the last recorded one, **When** it is written, **Then** no entry is added.
3. **Given** local history, **When** it is stored, **Then** it is kept in Coris's user data directory, never inside the folder: the last 50 saves per file and at most 30 days, files over 1 MiB not recorded, total capped at 256 MiB with the oldest dropped first.
4. **Given** a change made outside Coris or by an agent, **When** it happens, **Then** it is not a local-history entry (an agent's edit is one of Story 3).

---

### User Story 5 - Pin, refresh, filter (Priority: P3)

**Why this priority**: Conveniences over Stories 1–4.

**Independent Test**: Pin the timeline on `orders.rs`, open another file: the view still shows `orders.rs`; turn off Git History in Filter: only agent edits and saves remain.

**Acceptance Scenarios**:

1. **Given** Pin the Current Timeline, **When** pressed, **Then** the view stops following the active editor and keeps the current file until unpinned; the button shows it is on.
2. **Given** Refresh, **When** pressed, **Then** the entries are read again; without it, a commit, a save or an agent edit of the file adds its entry within 2 seconds.
3. **Given** Filter, **When** opened, **Then** it offers Git History, Agent Edits and Local History as checkable items, all on by default; the choice is saved with the workspace layout.

### Edge Cases

- A binary file or a file the editor refuses (`018` FR-013): Git entries are listed, comparing them says the file cannot be compared.
- A file in a worktree session's directory: the history is that worktree's branch.
- A commit in a repository with a shallow history: listing stops at the shallow boundary without error.
- Entries with the same time: commits before agent edits before saves.
- Restore Contents on an entry while the agent is in a turn writing the same file: the buffer is changed like any user edit; `027`'s review rules apply.
- A file in a nested repository or a submodule: history comes from the repository that holds the file.
- A file deleted on disk while its tab is open: the history stays listed; Compare with File compares with the buffer.
- With "restore sessions" off, saved sessions are not loaded, so their agent edits are not listed.
- A commit made in a repository the Changes view does not watch (a worktree session's) shows on Refresh or the next change in the file's folder.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The view MUST show the history of one file, the active editor's unless pinned, newest first, merged from Git commits, agent edits and local saves.
- **FR-002**: Git history MUST be read through `git2` (no `git` process, no hooks or filters run; constitution III), following renames, 50 entries at a time with "Load more"; reading MUST NOT block the window.
- **FR-003**: Agent edits MUST come from the changes `027` records per session and turn, merged per file and turn; Coris MUST NOT ask an agent for anything to build the timeline.
- **FR-004**: Local history MUST record the content of each save from the Coris editor that changes the file, MUST be stored only in Coris's user data directory, and MUST NOT contain anything but the file's path, time and content.
- **FR-005**: A click MUST compare the entry with the entry before it among the shown (filtered) entries, except an agent edit, which compares its own before and after (US3.3); Compare with File MUST compare it with the current buffer, or the file on disk when it is not open.
- **FR-006**: Restore Contents MUST change only the editor buffer, as one undoable edit; it MUST NOT write to disk or touch Git.
- **FR-007**: Context menu items that do not apply MUST be disabled, not hidden.
- **FR-008**: Pin, Refresh and the three filters MUST behave as User Story 5; the filter MUST be saved per workspace.
- **FR-009**: File contents from the timeline MUST NOT be logged or sent anywhere (constitution IV).
- **FR-010**: Merging and ordering entries, local history storage and its limits MUST live in core crates without GPUI, with tests (constitution I, II); `git2` types MUST NOT leave `coris_git` (constitution V).
- **FR-011**: Sizes, colours and labels MUST come from `Timeline.dc.html` @ `7c0beff`; where it has no value (empty states, "rejected"), existing right-sidebar styles MUST be reused.

### Key Entities

- **Timeline entry**: kind (commit, agent edit, local save), file, time, title, detail line, a way to get the file's content at that entry; plus commit id and author (commit), agent, session and turn and line counts (agent edit).
- **Local history record**: file path (absolute), time, content; kept per file within the retention limits.
- **Timeline state**: the file followed, pinned or not, filters, how many entries are loaded.

## Out of scope

- History of a folder or of a selection of lines.
- Timeline entries from other tools (VS Code local history, external editors' backups).
- Restoring by writing to disk directly, and restoring several files at once.
- Line blame (`018-editor`, File Blame).

## Deviations from the design

| Area | Design | This spec | Why |
|---|---|---|---|
| Rejected agent edits | Not drawn | Listed with "rejected" | The edit happened; hiding it would make the history misleading |
| Empty states | Not drawn | "Open a file to see its history", "No history for this file" | Needed for files without history |
| Diff titles of saves and agent edits | Not drawn | "Saved <time>", "Before" / "<agent>", "Current" for the buffer | The commit form "(<short id>)" has no id to show for them |
| Agent dot colour | Orange | Orange for every agent (`theme::AGENT`) | The sessions sidebar gives agents no colour of their own |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass; merging, ordering, rename following and local history retention are tested in core crates.
- **SC-002**: For a file with 1,000 commits in a repository of 100,000 commits, the first entries show within 1 second of opening the file on the reference machine, and the window keeps every frame under 16 ms meanwhile.
- **SC-003**: A user finds and restores the version of a file from two saves ago in under 20 seconds.
- **SC-004**: Opening a folder and the Timeline view runs no program (checked with a repository whose hooks and filters would fail).
- **SC-005**: Window tests cover the list with all three kinds, Load more, click to compare, the context menu's enabled and disabled items, Pin and Filter.

## Assumptions

- "The one before" an entry is the next older entry in the shown list, whatever its kind, so a save can be compared with the commit before it.
- The diff view is `021`'s, opened read-only for two historic versions.
- The agent's dot is the colour the sessions sidebar gives that agent.
- Sample files, messages, authors and times in the design are illustrative.
