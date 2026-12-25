# Feature Specification: Format on save with the project's own formatter

**Feature Branch**: `feat/086-project-formatters` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-25

**Status**: Draft

**Input**: User description: "Format on Save as in VS Code: Coris finds out by itself whether a project uses Prettier, Biome or oxfmt, asks once, and then formats each file on save with it"

**Design reference**: `shoaldev/shoal-design` @ `3ab61d3`, folder `coris/`

**Screens**: `screens/ProjectFormatter.dc.html` (every state of this feature), `screens/SettingsGeneral.dc.html` and `screens/SettingsGeneralWorkspace.dc.html` ("Format on save", "Project formatter"), `screens/CodeEdits.dc.html` (the text under "Format on save")

**Depends on**: `075-lsp-code-edits` (Format on save, Format Document, Save without Formatting), `015-settings-permissions` (trust).

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

## Scope

`075` formats with the language server. Most web projects have a formatter of their own instead, and its style is the one their checks ask for. This feature uses that formatter, the one installed in the project.

| Left out | Where it goes |
|---|---|
| ESLint, and the problems Biome and oxlint report | A later spec: they need changes in how Coris speaks to language servers |
| Fixing lint problems or sorting imports on save | Not planned, as in `075` |
| Other formatters (`rustfmt`, `gofmt`, Ruff, dprint), or a command of the user's own | A later spec. Rust and Go are formatted by their language servers |
| Installing a formatter, or using one from outside the project | Not planned: another version formats differently |
| Formatting files that an agent writes | Not planned: the agent's own hooks do that |
| Format Selection with the project's formatter | A later spec, if asked for |

## Clarifications

### Session 2026-12-25

Agreed with the user:

- Q: Is it on for every project from the start? → A: No. Coris asks once per project. Formatting a project that has no agreed style turns a change of one line into one of hundreds, and a formatter can run code of the repository.
- Q: Does it format on auto save? → A: No, as in `075`: code must not move while the user types.
- Q: Does a formatter keep running in the background? → A: No. One short run per save.

Choices made while writing this spec, approved by the user on 2026-12-25:

- Q: What shows that a project uses a formatter? → A: Its configuration (FR-001), not only that it is installed: a package can bring one along that the project does not use.
- Q: And when there is configuration for two in the same place? → A: The question lists both and the user picks. Biome is often used for lint only, next to Prettier, so Coris cannot tell.
- Q: Where is the answer kept? → A: In Coris's own database beside the folder's trust, never in a settings file, so that a repository cannot give it (constitution III; as in `082`).
- Q: Does the answer last, unlike the switch of language servers? → A: Yes. A formatter runs only when the user saves or formats, never because a folder was opened.
- Q: What if the user has "Format on save" off in Settings and says yes here? → A: The project's formatter runs. The setting then speaks only for files it does not format.

Settled when the spec was read again after the plan:

- Q: Which saves bring the question? → A: Save and Save All, the two that would format. Not auto save, Save As, Save without Formatting, or Save in the dialogs for closing and quitting.
- Q: After Save All, what does "Format on Save" format at once? → A: Every file of that save in this folder that the formatter is for and that was not edited since.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Say yes once, then just save (Priority: P1)

The developer opens a web project that uses Prettier, edits a file and saves. Coris asks "Format with Prettier on save?". They say yes, and from then on every save is in the project's style.

**Why this priority**: This is the feature. Without it, saved files fail the project's own format check.

**Independent Test**: In a trusted folder with a Prettier configuration and a test program in Prettier's place, save a badly formatted file: the file is written as it is and the question shows. Pick Format on Save: the file is formatted and saved. Save again after an edit: no question, and the file on disk is formatted.

**Acceptance Scenarios**:

1. **Given** a trusted folder with a formatter's configuration and no answer yet, **When** the user saves a file the formatter is for with Save or Save All, **Then** the file is saved at once as it would be today, and a message asks "Format with Prettier on save?" with "Format on Save" and "Not in This Project".
2. **Given** the question, **When** it shows, **Then** it stays until answered or closed, names the folder and says: "Runs the Prettier installed in this project. Its configuration and plugins are code from the repository."
3. **Given** "Format on Save", **When** the user picks it, **Then** the file just saved, or after Save All each such file of the folder, is formatted and saved again, unless it was edited since, and later saves in the folder are formatted without a question.
4. **Given** "Not in This Project", **When** the user picks it, **Then** Coris does not ask again for this folder, and saving works as today.
5. **Given** the question closed without an answer, **When** the user goes on, **Then** nothing runs, and it is asked again only after the folder is opened the next time.
6. **Given** configuration for two formatters in the same place, **When** the question shows, **Then** it reads "Format on save?" and has a button for each, and "Not in This Project".
7. **Given** a folder without such configuration, **When** the user saves, **Then** nothing is asked and saving works as today.

---

### User Story 2 - Saving stays quick and safe (Priority: P1)

The developer saves a file in the middle of a change, with a bracket missing. The file is saved, and one message says why it was not formatted.

**Why this priority**: A formatter that loses or delays a save is worse than none.

**Independent Test**: With test programs that fail, hang, print nothing, or are missing, save a file: each time its text is on disk within the time limit, unchanged, and one message gives the reason.

**Acceptance Scenarios**:

1. **Given** the folder's formatter is on, **When** the user saves with the key, the menu or Save All, **Then** each file is formatted and then written. The change is one undo step, and the cursor and scroll stay on the same code.
2. **Given** auto save, Save As, Save without Formatting, or Save in the dialogs for closing and quitting, **When** a file is written, **Then** no formatter runs.
3. **Given** the formatter fails, is not installed, or takes over 2 seconds, **When** the user saves, **Then** the file is written as it is, and "Saved without formatting" gives the reason, such as "Prettier: Property assignment expected (1:6)", "Prettier is not installed in this project", "Prettier is installed outside this folder" or "Prettier needs Node.js, which was not found".
4. **Given** the same file fails for the same reason at the next save, **When** the user saves, **Then** the message does not show again until the formatter went through that file without a failure.
5. **Given** a file the project tells its formatter to ignore, **When** the user saves, **Then** it is written as it is, without a message.
6. **Given** a file of a kind the formatter does not handle, or for which the project turned it off, **When** the user saves, **Then** saving works as today: by the language server if "Format on save" is on in Settings, else as it is. Biome 1 does not tell a kind that is turned off from an ignored file: such a file is written as it is.

---

### User Story 3 - See and change the choice (Priority: P2)

The developer said no months ago, and the team has since agreed on Prettier.

**Why this priority**: A question asked once needs a place where its answer can be changed.

**Independent Test**: Answer "Not in This Project", then open Settings › General for the folder: the row reads Off. Pick Prettier: the next save is formatted, and no settings file changed.

**Acceptance Scenarios**:

1. **Given** Settings › General at a folder's scope, **When** the page shows, **Then** under "Format on save" a row "Project formatter" shows Off or the formatters in use, and offers Off and those found in the folder. Of two in the same place one can be on; in different packages, both. At the User and Workspace scopes the row is not there.
2. **Given** a folder without a formatter's configuration, **When** the page shows, **Then** the row reads "None found" and is disabled.
3. **Given** a folder that is not trusted, **When** the user picks a formatter there, **Then** the question of trust comes first; without trust it stays off.
4. **Given** a formatter picked there, **When** nothing was answered before, **Then** this is the answer, and the question does not come.

---

### User Story 4 - Format Document with the same formatter (Priority: P2)

The developer formats a file without saving it and gets the same result as on save.

**Why this priority**: Two commands that format differently would undo each other.

**Independent Test**: With the folder's formatter on, run Format Document on a badly formatted file: its text equals what a save writes, the file is unsaved, and one Undo takes it back.

**Acceptance Scenarios**:

1. **Given** the folder's formatter is on, **When** the user runs Format Document on a file it is for, **Then** it is formatted by that formatter, also with no language server running.
2. **Given** it fails, **When** the user runs Format Document, **Then** nothing changes and a message gives the reason. The language server is not used in its place.
3. **Given** the formatter is off or not answered, **When** the user runs Format Document, **Then** it works as in `075`.

### Edge Cases

- **A folder that is not trusted**: no question and no formatter. Once trusted, the question comes with the next save.
- **Trust taken away**: the answer is forgotten, an open question closes and nothing runs. Trusted again, Coris asks again.
- **A question left open while things change** (answered in another window or in Settings, trust taken away, the folder removed from the workspace): a button of it runs nothing that is not allowed at that moment.
- **Save on a file without changes**, as with auto save on: it is formatted too, as in `075`.
- **Save All over several folders without an answer**: one question for each folder.
- **Another formatter's configuration appears later**, from a pull or an agent: a yes counts only for the formatters it named. For another one Coris asks, naming the new configuration, with "Use Biome" and "Keep As It Is"; until then, and after "Keep As It Is", the old one is used for the files it was used for. "Keep As It Is" is remembered.
- **The chosen formatter's configuration is removed**: nothing runs, and saving works as today. The answer is kept in case it comes back with another branch.
- **Several packages in one folder**: for each file the nearest configuration counts, from the file's folder up to the workspace folder. Each formatter runs only where its own configuration is nearest, once the user agreed to it. With two in the same place, the one picked runs. If the user agreed to both, each in another package, and never picked for this place, Coris asks which one; until then the one that was there before runs, and if neither was, none.
- **Ignore files above the configuration**, as `.prettierignore` at the top of a workspace of packages: they count, up to the workspace folder.
- **The program is in a parent folder**, as in a workspace of packages: the nearest one counts, from the file up to the workspace folder and no further.
- **A file reached by a link that leads out of the workspace folder**: no formatter runs.
- **A worktree of the folder**: the folder's answer counts there; the worktree's own configuration and installed program are used, and without one the reason is "not installed in this project".
- **The file was edited while the formatter ran**: the answer is dropped and the text as it now is gets saved, as in `075`.
- **A second save, Cancel, or closing the tab or window during the wait**: as in `075`; the file is written once and never lost, and the formatter is stopped.
- **Save All with many files**: only a few formatters run at a time. The 2 seconds count for each file from its own start, and all files are written within 10 seconds, those not reached as they are.
- **The formatter prints nothing for a file that is not empty, or text that is not UTF-8**: treated as a failure.
- **Windows line endings, a byte order mark**: the file keeps its own, whatever the formatter prints.
- **Files that are too large or read only**: as in `018` and `075`; no formatter runs.
- **The formatter writes files, or starts other programs**: Coris cannot prevent it; the question says that it is code from the repository.
- **Two windows with the same folder**: an answer given in one counts in both.

## Requirements *(mandatory)*

### Functional Requirements

**Finding the formatter**

- **FR-001**: Coris MUST recognise Prettier, Biome and oxfmt by the configuration files each of them documents, and Prettier also by its key in `package.json` or `package.yaml`. This MUST be done by reading names and, for these two, data; nothing of the repository MUST run for it (constitution III).
- **FR-002**: Only the program installed in the project MUST be used: the nearest `node_modules` from the file up to the workspace folder. Coris MUST NOT download one, and MUST NOT use one from the `PATH`.
- **FR-003**: For each file the nearest configuration MUST decide, as in the edge cases.

**The user's answer**

- **FR-004**: A formatter MUST run only in a trusted folder where the user agreed to that formatter, and only for a save or Format Document by the user. Opening a folder or a file MUST NOT run one.
- **FR-005**: The answer MUST be kept in Coris's database per folder, with the formatters it names. No settings layer and no file of a repository MUST give or change it.
- **FR-006**: The question MUST NOT delay a save, take the focus, or come more than once per opening of a folder. It MUST NOT show while a dialog, such as the question about trust, is open; the next save asks.
- **FR-007**: Taking trust away MUST forget the answer.

**Formatting**

- **FR-008**: The formatter MUST get the text of the editor and the file's path, and give back text; Coris alone MUST write the file. It MUST run without a shell, in the folder that holds the configuration, with the environment language servers get.
- **FR-009**: A run MUST end after 2 seconds, or 10 for Format Document, or when the user cancels, and leave no process of its own behind. No formatter MUST stay running between saves.
- **FR-010**: Whatever a formatter does, a save MUST write the file, either formatted or as the user left it, never partly.
- **FR-011**: A file the project tells its formatter to ignore MUST NOT be changed. This MUST hold for each of the three, also where the program itself formats such a file when given its text.
- **FR-012**: Where the user agreed to a project's formatter and it handles the file, the language server MUST NOT format that file, neither before nor after it nor when it fails.
- **FR-013**: "Not in This Project", an open question, and files the formatter does not handle MUST leave saving and Format Document as in `075`.
- **FR-014**: The change MUST be made in the editor as `075` makes it: only what differs, in one undo step.
- **FR-015**: A failure MUST be told as in User Story 2, with the formatter's name and the first line of its reason as plain text, cut to a length the plan sets.

**All of it**

- **FR-016**: The question, the row in Settings and the messages MUST work by keyboard and give names to screen readers.
- **FR-017**: Finding the formatter, deciding whether it may run, and running it MUST live in core crates and be tested without a window (constitution I, II).
- **FR-018**: Tests MUST prove that nothing runs before the answer, in a folder that is not trusted, after trust is taken away, on auto save, for a formatter the user did not agree to, and for a program outside the workspace folder, also through a link; and that a save is never lost when a formatter fails, hangs or prints nothing.
- **FR-019**: Window tests MUST cover the question with each answer, formatting on save and Save All, a failure with its message shown once, the row in Settings, and Format Document without a language server.
- **FR-020**: The same change MUST update `075` (its scope and the text under "Format on save"), `docs/ARCHITECTURE.md`, and the page of the site on the editor, if there is one.

### Key Entities

- **Formatter**: Prettier, Biome or oxfmt; the configuration that shows it, and its program in the project.
- **Answer**: a folder, and either no or the formatters the user agreed to and those they declined, with the one picked where two meet. Kept beside the folder's trust.
- **Run**: one file's text, the formatter, and its outcome: formatted, unchanged, ignored, not handled, or failed with a reason.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass.
- **SC-002**: In a project with one of the three formatters, a developer needs one click, once, for all later saves to be formatted.
- **SC-003**: For a fixed set of files with `\n` line ends, a file saved in Coris is the same, byte for byte, as after the project's own format command, for each of the three formatters, also for files that the project ignores.
- **SC-004**: In 100% of test runs with a formatter that fails, hangs or prints nothing, the user's text is on disk within 2.5 seconds of a save.
- **SC-005**: A save of a file of 500 lines, with a formatter that is on, is done within half a second on a developer's machine.
- **SC-006**: Between saves, no process of a formatter runs.
- **SC-007**: Opening and saving in a project whose files ask for formatting runs nothing until the user has agreed.

## Assumptions

- Tried on 2026-12-25 on Linux with Prettier 3.10.3, Biome 2.6.12 and oxfmt 0.84.0, on a file of one line: all three take text and a path and print the result, in 35 to 130 ms. The plan measures larger files.
- In the same trial, given the text of a file that the project ignores, Prettier and oxfmt gave it back unchanged, but Biome formatted it. The plan tried again: Biome leaves it alone too when it is given the real path, without symbolic links (`research.md`, R1).
- In the same trial, all three reported a syntax error, a kind of file they do not handle, and (Biome) a formatter that is turned off as failures. The plan tells the last two from the first, which alone gets a message (User Story 2, scenarios 3 and 6; `research.md`, R3).
- The question comes only for kinds of files known to belong to the formatter (`research.md`, R6), since nothing may run to find out. Kinds that a plugin adds are formatted after the yes, but do not bring the question.
- Projects that install packages without a `node_modules` folder (Yarn's Plug'n'Play) are not supported at first; they get "not installed in this project".
- Prettier and oxfmt need the Node.js of the user's machine. Coris does not bring one for them.
- User Stories 1 and 2 ship together; 3 must follow in the same release, since it is the way to change an answer; 4 can follow later.
