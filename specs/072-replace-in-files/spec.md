# Feature Specification: Replace in Files

**Feature Branch**: `feat/072-replace-in-files` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-22

**Status**: Implemented; the walk by hand of the quickstart, on macOS and on Linux, is still to do (T035)

**Input**: User description: "Replace in Files: make the Replace field, Preserve Case, Replace All and the Replace and Dismiss buttons of the Search view work, and enable Edit › Replace in Files"

**Design reference**: `shoaldev/shoal-design` @ `02430e5`

**Screens**: `screens/Search.dc.html` (the Replace field with Preserve Case, Replace All, and the Replace and Dismiss buttons of a match), `screens/MenuBar.dc.html` (Edit › Replace in Files)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

`010-search` drew the Replace field and its buttons faded (its FR-013) and `055-find-in-folder` left them so. This feature makes them work on the results those specs already find.

| Left out | Where it goes |
|---|---|
| Replace inside one file | The find bar of a file, `010-search` US5 |
| Open New Search Editor, "Open in editor", "Send to agent" | `080-search-results-out` |
| A diff tab for each file before replacing | Not planned: the list shows every change, and Changes shows them after |
| Renaming a symbol | The language server spec for rename and code actions |
| Matches that span lines | The search works line by line (`010`) |
| Changing case in a replacement (`\U`, `\l`) | Not planned |

## Clarifications

### Session 2026-12-22

Choices made while writing this spec; the first four were confirmed by the user on 2026-12-23.

- Q: Are files that are not open in a tab written straight to disk? → A: Yes, as in VS Code, with one Undo for the whole replacement.
- Q: What happens to a file open with unsaved edits? → A: The replacement is made in the tab and left unsaved, so edits the user has not saved are never written for them. Files open without unsaved edits are changed and saved.
- Q: What if a file changed after the search, for example by an agent? → A: A match is replaced only if its line still reads as it did in the list. Others are left alone and counted in the message.
- Q: Does Replace All ask first? → A: Yes, always, with the number of matches and files, as in VS Code. Replacing one match or one file does not ask.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Replace everywhere (Priority: P1)

A developer renames a term across the workspace: they search it, type the new text, look over the list and replace it all.

**Why this priority**: This is the feature; the rest refines it.

**Independent Test**: In a folder where "colour" appears 12 times in 5 files, search it, type "color" in Replace, press Replace All and confirm: the 5 files on disk hold "color", the list is empty and a message says "Replaced 12 matches in 5 files".

**Acceptance Scenarios**:

1. **Given** the Search view, **When** the user runs Replace in Files from the menu, the palette or its key, **Then** the view opens with the Replace field shown and the search field focused, filled from the editor as Find in Files fills it (`055` US3).
2. **Given** results and the Replace field shown with text in it, **When** the list renders, **Then** each match shows the old text struck through on the removed colour, followed by the new text on the added colour. With the field empty, or hidden by the chevron, the list looks as it does today.
3. **Given** results, **When** the user presses Replace All, **Then** a dialog asks "Replace 12 matches in 5 files with 'color'?" with Replace and Cancel; with an empty field it asks "Delete 12 matches in 5 files?" with Delete and Cancel.
4. **Given** that dialog, **When** the user confirms, **Then** every match in the list is replaced, the replaced rows leave the list, and a message says "Replaced 12 matches in 5 files" with Undo.
5. **Given** a file that is not open, **When** its matches are replaced, **Then** it is written with its byte order mark, line endings and final newline kept (`018` FR-005), and no tab opens.
6. **Given** a file open without unsaved edits, **When** its matches are replaced, **Then** its tab shows the new text and is saved, with the cursor and scroll kept, and Undo in that tab takes the replacement back in one step.
7. **Given** a file open with unsaved edits, **When** its matches are replaced, **Then** they are replaced in the tab, which stays unsaved, and the message adds "1 file left unsaved".
8. **Given** the search field empty, a search still running or no results, **When** the view renders, **Then** Replace All is disabled.

---

### User Story 2 - Choose what to replace (Priority: P1)

A developer wants most matches replaced, but not the ones in a changelog or a string.

**Why this priority**: A term rarely means the same thing everywhere; without a choice, Replace All is not safe to use.

**Independent Test**: With 12 matches, dismiss one file of 3 and one single match, then Replace All: the dialog says 8, and the dismissed ones are unchanged on disk.

**Acceptance Scenarios**:

1. **Given** a match under the pointer or selected, **When** its row renders with the Replace field shown, **Then** it has Replace and Dismiss at its right; with the field hidden, it has Dismiss only.
2. **Given** a match row, **When** the user presses Replace, **Then** the matches of that line are replaced as in User Story 1, without a dialog, and the next match is selected and shown in the editor.
3. **Given** a file, directory or folder row, **When** the pointer is on it or it is selected, **Then** it has Replace All and Dismiss for what is under it. Replace All on a file acts at once; on a directory or a folder it asks as scenario 1.3 does.
4. **Given** any row, **When** the user presses Dismiss, **Then** it and what is under it leave the list and the counts, nothing on disk changes, and Replace All no longer touches it.
5. **Given** dismissed rows, **When** the search runs again, by an edit of a field, an option or Refresh, **Then** they come back if they still match.
6. **Given** the list has the focus, **When** the user presses the Replace or Dismiss key, **Then** it acts on the selected row.

---

### User Story 3 - Take it back (Priority: P1)

A developer replaced more than they meant to and wants the files as they were.

**Why this priority**: One press can change hundreds of files that no tab shows. Git helps only for what was committed.

**Independent Test**: Replace 12 matches in 5 files, press Undo in the message: the 5 files hold the same bytes as before.

**Acceptance Scenarios**:

1. **Given** a replacement just made, **When** the user presses Undo in its message or runs "Undo Last Change in Files" from the palette, **Then** every file it changed is put back as it was, on disk and in its tab, and the search runs again.
2. **Given** a file changed since the replacement, by the user, an agent or another program, **When** Undo runs, **Then** that file is left as it is and a message names it; the others are put back.
3. **Given** a second replacement, **When** it is made, **Then** Undo is for that one; the earlier one can no longer be undone this way.
4. **Given** a file the replacement saved, **When** the user opens its Timeline, **Then** the replacement is there as a save (`034`), so its text can be compared and restored later.

---

### User Story 4 - Patterns and case (Priority: P2)

A developer reorders arguments with a regular expression, or renames `userId`, `UserId` and `USERID` at once.

**Why this priority**: Plain text covers most uses; this makes the options beside the field true.

**Independent Test**: With Use Regular Expression on, replace `get(\w+)\(\)` by `$1()`: `getName()` becomes `Name()`. With Preserve Case on, replacing "user" by "client" turns "User" into "Client" and "USER" into "CLIENT".

**Acceptance Scenarios**:

1. **Given** Use Regular Expression on, **When** the replacement holds `$1` to `$99`, **Then** each stands for that group of the match, and `$0` and `$&` for the whole match; `$$` is a dollar sign. A group that took no part gives nothing. A number that names no group in the pattern is plain text.
2. **Given** Use Regular Expression on, **When** the replacement holds `\n` or `\t`, **Then** they are a line break, in the line ending of the file, and a tab; `\\` is a backslash.
3. **Given** Use Regular Expression off, **When** text is replaced, **Then** every character of the replacement is taken as typed.
4. **Given** Preserve Case on, **When** a match is all capitals, all lower case or starts with a capital, **Then** the new text follows it; for words joined by `-` or `_` with the same number of parts, each part follows its own. Any other mix takes the text as typed.
5. **Given** any of these options, **When** the user changes it or the text, **Then** the list shows what each match becomes, and that is exactly what is written.

### Edge Cases

- **Agent at work**: files an agent changes during the replacement follow the rule of a changed line. The replacement is the user's edit, not the agent's, in the review and on the agent's lines (`012`, `030`).
- **File removed, read-only or not writable**: it is left as it is and named with the reason; the others are still replaced. Its rows stay in the list.
- **File that is not valid UTF-8**: the search lists its matches, but it is never written; it is named as skipped.
- **File in two tab groups**: both tabs show the change. A file open in another Coris window with unsaved edits is written on disk, and that window shows "Changed on disk" (`018` US4).
- **Long line shown cut** (`010`): every match on the line is counted and replaced, also those the row does not show.
- **More than 10,000 matches**: only the listed ones are replaced. The dialog says "Replace the first 10,000 matches…", and the search runs again afterwards.
- **Match too long to preview**: on a line shown cut, a match of over 1 KiB shows "…" as its new text and says "Too long to preview". It is counted and replaced like others.
- **Several matches on one line**: they are replaced together, once each; new text that matches the search again is not replaced again.
- **The new text equals the old**: nothing is written for that match and it is not counted. Its row stays in the list when this is so for every match of the line.
- **Search in ignored files on** (`055`): listed ignored files are replaced like others. Files under `.git` are never searched, so never written.
- **Symbolic links**: not followed by the search, so not written.
- **Closing the window while a large replacement runs**: it stops after the file being written; no file is left half written.
- **Restricted folder**: replacing is allowed, as editing is; it runs nothing from the folder.

## Requirements *(mandatory)*

### Functional Requirements

**The view**

- **FR-001**: The Replace field, Preserve Case, Replace All, and Replace and Dismiss on rows MUST work and no longer be faded; `010` FR-013 keeps only the parts named under "Left out".
- **FR-002**: Typing in the Replace field MUST update the preview without running the search again. Enter in it MUST NOT replace anything.
- **FR-003**: The preview MUST show for each match exactly the text that will be written (but for a match too long to preview, see Edge Cases), with colours and names for screen readers that tell the old text from the new.
- **FR-004**: The replacement text and Preserve Case MUST be kept for the session, not saved, like the other fields (`055` FR-010).
- **FR-005**: Replace in Files MUST be enabled whenever Find in Files is, from the menu, the palette and its key.

**Replacing**

- **FR-006**: Only matches in the list MUST be replaced: never one that was dismissed, was not listed, or whose line no longer reads as it did when found. The check MUST be made on the text as it is when the file is written: the tab's for an open file, the disk's otherwise.
- **FR-007**: Each file MUST be written atomically and at most once per replacement, keeping its byte order mark, line endings, final newline and permissions.
- **FR-008**: A file with unsaved edits MUST be changed in its tab only and left unsaved, also when auto save is off; with auto save on, auto save then follows its own rule. This also holds for a file opened while a replacement or an Undo runs.
- **FR-009**: A file that is not valid UTF-8 MUST NOT be written.
- **FR-010**: Replacing over many files MUST NOT block the window. While it runs for more than one second, the view MUST show its progress and a Cancel button; cancelling keeps what was done, and the message and Undo cover that part. The same holds for Undo over many files; what a cancelled Undo did not reach can still be undone.
- **FR-011**: One message MUST sum up each replacement: matches and files replaced, matches skipped because their line changed, files left unsaved, and files that failed with the reason for each. When more than three failed, the message names the first three and the Search view offers the whole list with the reasons. Replacing a single line shows no message unless something was skipped or failed.
- **FR-012**: Replacing MUST NOT run any program, hook or formatter, stage anything in git, or trust a folder (constitution III).

**Undo**

- **FR-013**: The last replacement of the window, of any size, MUST be undoable as in User Story 3 until the next one that changed something or until the window closes or changes workspace. The palette command "Undo Last Change in Files" is shared with the language server's changes over several files (`075` FR-005): it undoes whichever was made last.
- **FR-014**: Undo MUST give back the exact bytes of each file it puts back, and MUST NOT touch a file that changed since.
- **FR-015**: Files saved by a replacement or its Undo MUST be recorded in local history as saves from the editor are, within its limits (`034` FR-004).

**Design of the change**

- **FR-016**: Building the new text of a match and of a file (groups, escapes, case, changed lines), and writing files, MUST live in `coris_project` and be tested without a window (constitution I and II).
- **FR-017**: File contents, the search and the replacement MUST NOT be logged or sent anywhere (constitution IV).
- **FR-018**: Window tests MUST cover the preview, Replace on a match, a file and a folder, Dismiss, Replace All with its dialog, a file open with and without unsaved edits, a line changed after the search, and Undo.
- **FR-019**: The same change MUST update `010`, `055` and `035`, which name these parts as not built, and `docs/ARCHITECTURE.md` where it describes the search.

### Shortcuts

| Command | Linux | macOS | Acts when |
|---|---|---|---|
| Replace in Files | Ctrl Shift H | ⇧ ⌘ H | Anywhere but a focused terminal |
| Replace All | Ctrl Alt Enter | ⌥ ⌘ Enter | The focus is in the Search view |
| Replace the selected row | Ctrl Shift 1 | ⇧ ⌘ 1 | The focus is in the Search view |
| Dismiss the selected row | Delete | ⌘ ⌫ | The focus is on the list |

They are listed in Settings › Keymap (`017`).

### Key Entities

- **Replacement**: the search, the new text, Preserve Case, and the listed matches it applies to.
- **Match**: as in `010`, plus what it becomes and whether it was dismissed.
- **Report**: for one replacement, what was replaced, skipped, left unsaved and failed.
- **Undo record**: for one replacement, each file changed with its text before and how it was left, so a later change can be told.

## Deviations from the design

| Where | Design | This spec | Why |
|---|---|---|---|
| Matches with a replacement | Only the match highlight | Old text struck through, then the new | The user must see what is written; VS Code does the same. The colours are the diff view's |
| Replace and Dismiss | On the selected match | Also on hover, and on file, directory and folder rows | Needed to choose by file; as in VS Code |
| Replace and Dismiss under the pointer | – | Drawn over the end of the row; on the selected row beside the text | At rest a match keeps the whole width of the row |
| Replace All in the search of an empty list | Drawn bright | Faded, with the reason in its tooltip | It cannot act |
| Dialog, message, progress | Not drawn | The dialog of `013-dialogs`, a notification, the summary line | Existing parts |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: In tests over LF, CRLF, mixed line endings, a byte order mark, no final newline and text beyond ASCII, a replacement changes only the bytes of the matches, and Undo gives back the same bytes.
- **SC-003**: In a test where files change between the search and the replacement, no line that changed is written over.
- **SC-004**: Replacing 10,000 matches in 1,000 files takes under 3 seconds on the reference machine in a release build, and typing in the editor stays responsive meanwhile.
- **SC-005**: For every option of User Story 4, the text the list shows and the text on disk after replacing are the same, in tests.
- **SC-006**: A developer replaces a term across a workspace in three steps after searching: type the text, press Replace All, confirm.

## Assumptions

- The search reads files from disk, not from tabs (`055` Assumptions). A match in a file with unsaved edits is therefore replaced only if its line still stands at the same place in the tab; the others count as skipped.
- The search list holds each line cut to a length; the plan must make the count and the replacement cover the whole line, and tell a changed line from an unchanged one beyond the cut.
- Local history keeps files up to 1 MiB, so Undo keeps its own copy of the text before and does not rely on it.
- Patterns never match empty text in Coris (`010`), so a replacement cannot insert text where nothing was found.
- This spec does not depend on `068` or `071`.
- User Stories 1, 2 and 3 ship together; 4 can follow.
