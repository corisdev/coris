# Feature Specification: Find in Folder and Find in workspace like VS Code

**Feature Branch**: `feat/055-find-in-folder` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-21

**Status**: Implemented

**Input**: User description: "Find in Folder and Find in Files like VS Code, extending 010-search. (1) "Find in Workspace" (Cmd/Ctrl Shift F) seeds the Search field from the editor: the selected text if it is on one line, else the word under the cursor; nothing seeded when no file tab is focused or the selection spans lines. (2) "Find in Folder…" in the Files tab context menu on every folder (root and subfolders), not only roots: it opens the Search tab, shows the details, and fills "files to include" with the folder's relative path in VS Code form (`./src/ui`; in a multi-folder workspace `./<FolderName>/src/ui`, root row gives `./<FolderName>`), then focuses the query field. (3) Make "files to include" and "files to exclude" real: comma-separated glob patterns (gitignore-style, `**`, `{a,b}`, `./` prefix anchored to the folder, a bare name like `src` matches that folder anywhere), "Search only in Open Editors" toggle working, "Use Exclude Settings and Ignore Files" toggle working (off = search ignored files too). Changing them re-runs the search. Core glob matching lives in coris_project with tests. Replace, search editor and send to agent stay out of scope."

**Design reference**: `shoaldev/shoal-design` @ `7c0beff`

**Screens**: `screens/Main.dc.html` and `screens/Search.dc.html` (the "files to include" and "files to exclude" fields with their toggles, already drawn by `010-search`). No new screen.

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

Builds on `010-search`, which drew the include and exclude fields faded (its FR-013) and offered "Find in Folder…" only on a folder's root row.

- `coris_project`: parsing "files to include" and "files to exclude" into patterns, deciding whether a path is searched, and searching ignored files on request.
- `coris_ui`: the working fields and their two toggles, "Find in Folder…" on every folder of the Files tab, and seeding the query from the editor.

Not part of this feature:

| Left out | Where it goes |
|---|---|
| Replace, Preserve Case, Replace All | `072-replace-in-files` |
| Open New Search Editor, View as List, "Open in editor", "Send to agent" | Built since: View as List in `010`, the others in `080-search-results-out` |
| Exclude patterns from settings (VS Code's `files.exclude`, `search.exclude`) | No such setting exists; the toggle covers ignore files only |
| Search history in the fields | Not planned (`010`) |
| Negated patterns (`!foo`) | Not planned |

## Clarifications

### Session 2026-12-21

- Q: What does "find all" mean here? → A: Cmd/Ctrl Shift F fills the Search field from the editor (selection, or the word under the cursor), as VS Code does. Workspace search and Find All References already exist.
- Q: How far does "Find in Folder" go? → A: All the way: on every folder, filling "files to include", with working include and exclude fields and both toggles.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Find in Folder from the Files tab (Priority: P1)

A developer right-clicks any folder in the Files tab, picks "Find in Folder…", and types a query; only files under that folder are searched.

**Why this priority**: Narrowing a search to the part of the tree under review is the core of the request.

**Independent Test**: In a one-folder workspace, right-click `src/ui`, choose "Find in Folder…", type a word that also occurs outside `src/ui`; only matches under `src/ui` are listed and "files to include" reads `./src/ui`.

**Acceptance Scenarios**:

1. **Given** the Files tab, **When** the user right-clicks any folder row (a root or a subfolder), **Then** the menu offers "Find in Folder…"; a file row does not.
2. **Given** a one-folder workspace, **When** the user picks "Find in Folder…" on the subfolder `src/ui`, **Then** the Search tab opens with its details shown, "files to include" reads `./src/ui`, the query field has focus with its text selected, and the search runs if the query is not empty.
3. **Given** a workspace with more than one folder, **When** the user picks "Find in Folder…" on `src/ui` of the folder named `app`, **Then** "files to include" reads `./app/src/ui`; on the root row of `app` it reads `./app`.
4. **Given** a one-folder workspace, **When** the user picks "Find in Folder…" on the root row, **Then** "files to include" is emptied (the whole folder is searched).
5. **Given** a folder name or path containing a glob character (`*`, `?`, `[`, `{`, `,`), **When** "Find in Folder…" fills the field, **Then** the character is escaped so only that folder matches.
6. **Given** "files to include" already holds text, **When** the user picks "Find in Folder…", **Then** the text is replaced, as in VS Code.

---

### User Story 2 - Filter the search with include and exclude patterns (Priority: P1)

The developer types patterns in "files to include" and "files to exclude" to limit which files are searched.

**Why this priority**: "Find in Folder" is just a filled include pattern; without working fields it cannot exist.

**Independent Test**: Search for a word in a folder with `.rs` and `.toml` files; type `*.rs` in "files to include" and only `.rs` files are listed; type `tests` in "files to exclude" and files under any `tests` folder disappear.

**Acceptance Scenarios**:

1. **Given** the details are shown, **When** they render, **Then** the include and exclude fields take text, are no longer faded, and show the design's placeholders ("e.g. *.rs, src/**", "e.g. target, *.lock").
2. **Given** a query, **When** the user types in either field, **Then** the search runs again 200 ms after the last key, and at once on Enter, as the query field does.
3. **Given** several patterns separated by commas, **When** the search runs, **Then** a file is searched if it matches any include pattern (or the include field is empty) and no exclude pattern; exclude wins over include.
4. **Given** a pattern without a leading `./`, **When** it is matched, **Then** it matches at any depth: `*.rs` matches `a/b/c.rs`, `src` matches every folder named `src` and everything under it, `src/ui` matches that pair of folders anywhere.
5. **Given** a pattern starting with `./`, **When** it is matched, **Then** it is anchored at the folder's root; in a multi-folder workspace, when its first segment names a folder of the workspace, it applies to that folder only and other folders are not searched; otherwise it applies to every folder.
6. **Given** a pattern, **When** it is matched, **Then** `*` matches within one path segment, `**` across segments, `?` one character, `[…]` a character class, `{a,b}` either alternative (commas inside braces do not split patterns), `\` makes the next character literal (`\*`, `\,`), and a pattern that names a folder matches everything under it.
7. **Given** a pattern that cannot be parsed (an unclosed `[` or `{`), **When** the user types it, **Then** the summary line shows the error in `danger`, as an invalid regular expression does (`010` US1-9), and no search runs.
8. **Given** "Search only in Open Editors" is on, **When** the search runs, **Then** only files open in an editor tab are searched, still filtered by both fields; with no file open, the summary reads "No results".
9. **Given** "Use Exclude Settings and Ignore Files" is turned off, **When** the search runs, **Then** files matched by ignore rules are searched as well and the summary drops "· ignored files skipped"; `.git`, binary files and files over 5 MiB are still skipped.
10. **Given** either toggle, **When** the user clicks it, **Then** it shows its on state (`#2d3b4d` fill, `primary` outline) and the search runs again.
11. **Given** the details are hidden, **When** the include or exclude field holds text, **Then** the filter still applies, as in VS Code.

---

### User Story 3 - Seed the search from the editor (Priority: P2)

With a word selected in the editor, the developer presses Cmd Shift F (Ctrl Shift F elsewhere) and the Search tab opens already searching for that word.

**Why this priority**: It saves retyping, but search works without it.

**Independent Test**: Select `parse_args` in an open file and press Cmd Shift F; the field reads `parse_args`, its text is selected and results are listed. Put the cursor inside `parse_args` without a selection and press it again; the same happens.

**Acceptance Scenarios**:

1. **Given** focus in a file editor with a selection on one line, **When** the user presses "Find in workspace", **Then** the field is filled with the selected text, the text in the field is selected and the search runs.
2. **Given** focus in a file editor with an empty selection inside or touching a word, **When** the user presses it, **Then** the field is filled with that word.
3. **Given** a selection spanning more than one line, an empty selection not on a word, or focus outside a file editor, **When** the user presses it, **Then** the field keeps its text, which is selected, as in `010` US3-4.
4. **Given** "Use Regular Expression" is on, **When** the field is seeded, **Then** the seeded text is escaped so it matches literally.
5. **Given** a seeded search, **When** it runs, **Then** "files to include" and "files to exclude" are left as they were.

### Edge Cases

- Spaces around commas are ignored: `*.rs, *.toml` is two patterns; an empty item (`*.rs,,`) is ignored; a field of only commas and spaces is empty.
- A trailing `/` (`src/`) means a folder, the same as `src`.
- `\` is never a path separator: it escapes the next character. Patterns use `/` on every platform, and paths are compared with `/` separators.
- Patterns match the path relative to the folder of the workspace; the folder's own name is matched only through a `./<FolderName>` prefix in a multi-folder workspace.
- Pattern matching is case-sensitive; "Match Case" applies to the query only.
- "Find in Folder…" on a folder that is not available (`001`) is not offered.
- A folder renamed or deleted after "Find in Folder…" leaves the field as it is; the search then finds nothing there.
- A selection longer than 1,000 characters is not used as a seed.
- With "Search only in Open Editors" on, a file open in two panes is searched once; tabs that are not files (diffs, settings, agent sessions) are ignored.
- The exclude toggle off with "Use ignore files in search" on: the toggle wins for this search.
- Opening or closing tabs while "Search only in Open Editors" is on does not re-run the search; the next search uses the tabs open then.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: The Files tab MUST offer "Find in Folder…" on every available folder row and on no file row.
- **FR-002**: "Find in Folder…" MUST open the Search tab with its details shown, fill "files to include" as in US1 (`./<path>`, `./<FolderName>/<path>` with more than one folder, empty for the root of a one-folder workspace), escape glob characters, focus the query field and run the search.
- **FR-003**: "files to include" and "files to exclude" MUST take text and apply comma-separated patterns with the rules of US2-3 to US2-6; changing either MUST re-run the search as the query field does.
- **FR-004**: A pattern that cannot be parsed MUST show its error on the summary line and run nothing.
- **FR-005**: "Search only in Open Editors" MUST limit the search to files open in editor tabs.
- **FR-006**: "Use Exclude Settings and Ignore Files" MUST start on; while on, each folder follows its own "Use ignore files in search" (`010` FR-005); while off, ignored files MUST be searched in every folder and the summary MUST NOT say they were skipped. `.git`, binary files and files over 5 MiB stay skipped (`010` FR-005).
- **FR-007**: Excluded files and folders MUST NOT be read; an excluded folder MUST NOT be walked.
- **FR-008**: "Find in workspace" MUST seed the query from a file editor as in US3 and escape it while "Use Regular Expression" is on.
- **FR-009**: The scope menu ("All folders ▾") of `010` MUST be removed; `./<FolderName>` in "files to include" takes its place (see Deviations).
- **FR-010**: The fields, toggles and the query MUST be kept for the session, not saved (`010` Assumptions).
- **FR-011**: Parsing patterns and deciding whether a path is searched MUST live in `coris_project` and be tested without a window (constitution I and II); the field and toggle behavior MUST have window tests.
- **FR-012**: Searching MUST still run nothing from the workspace and write nothing (constitution III).

### Key Entities

- **Path filter**: the include patterns, the exclude patterns, and whether ignore rules apply; decides for a folder and a relative path whether it is searched.
- **Pattern**: one comma-separated item: anchored (`./`) or matching at any depth, optionally aimed at one folder of the workspace by name.
- **Query** (from `010`): gains the path filter and "only open editors"; loses the folder scope.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: Core tests cover every pattern rule of US2-4 to US2-6, the edge cases above, escaping of "Find in Folder…" paths, an invalid pattern, exclude over include, ignore files on and off, and that an excluded folder is not walked.
- **SC-003**: Window tests show "Find in Folder…" on a subfolder and on a root (one and two folders), typing in each field, both toggles, an invalid pattern, and seeding from a selection, from the word under the cursor and not seeding from a multi-line selection.
- **SC-004**: In a folder of 100,000 small files with `target` in "files to exclude", the first results still arrive within 1 second in a release build (`010` SC-004), and a search narrowed to one subfolder by "Find in Folder…" finishes faster than the same search over the whole folder.

## Assumptions

- Pattern syntax and meaning follow VS Code's search fields; where VS Code depends on the platform for case, Coris is case-sensitive everywhere for predictable results.
- "Search only in Open Editors" reads the files from disk, like the rest of the search; unsaved edits in open tabs are not searched (`010` searches the disk as well).
- The word under the cursor uses the editor's own word boundaries (letters, digits, `_`).
- The design already draws the fields and toggles; their sizes and colors stay as `010` built them.

## Deviations from the design

| Where | Design | Built | Why |
|---|---|---|---|
| Folder scope | Not drawn | Removed (it was `010`'s deviation) | `010` kept "All folders ▾" only until "files to include" worked; `./<FolderName>` now does the same, as in VS Code. |
| Use Exclude Settings and Ignore Files | On | On; "on" means each folder's "Use ignore files in search" applies | Coris has no exclude settings; the toggle stands for the ignore files. |
