# Feature Specification: Offer a language server when a file needs one

**Feature Branch**: `feat/053-lsp-install-prompt` (CONTRIBUTING.md, Branches)

**Created**: 2026-12-18

**Status**: Implemented on 2026-12-18 (T001–T024; quality gates pass). The walk-through of `quickstart.md` on macOS and Linux with a real network is still to do (T025).

**Input**: User description: "Tôi muốn Coris tự phát hiện khi mở file, nếu chưa có lsp thì sẽ hỏi có tải không? Nếu tải về thì folder sau sẽ không phải tải đúng không?" (Coris should notice, when a file is opened, that no language server serves it and ask whether to download one; once downloaded, the next folder should not need to download it again.) Raised after turning servers on for a TypeScript folder showed "No language server", because `019-lsp` knows only rust-analyzer and taplo. Follow-up: "lần đầu cài Athas, nếu mở file .tsx mà chưa có lsp thì Athas sẽ suggest là bật đi, khi bật thì Athas sẽ tự cài lsp, mở folder khác thì sẽ không hiện nữa" (do it as Athas does).

**Design reference**: `shoaldev/shoal-design` @ `7c0beff`. No screen shows the offer yet. Related screens: `screens/Notifications.dc.html` (the notification the offer follows until a screen exists), `screens/Main.dc.html` (the status bar language server item and its menu, which lists `typescript-language-server` for `web` and `terraform-ls` for `infra`), `screens/Settings.dc.html` (Language servers page, which lists the same servers). A screen for the offer is to be requested in `../shoal-design` (`docs/DESIGN-SYNC.md`).

**Compared with the design** (`shot` views `lsp-offer=<file>` and `lsp-installed`, 2026-12-18): the offer uses the toast of `Notifications.dc.html` unchanged. Its one-line title ends in an ellipsis at the toast's width, so the question after "is not installed" is cut. The Installed card follows the Language servers page of `Settings.dc.html`. Its version (90 px) and size (70 px) columns have no design size.

**Design request (draft, for `../shoal-design`)**: an offer screen in `Notifications.dc.html` showing its states (offer, installing with a progress line, installed with **Start for <folder>**, failed with **Retry**, Go missing), and whether its text may wrap to two lines. Also an **Installed** card on the Language servers page of `Settings.dc.html` with the columns name, language, version, size and origin, and the actions **Uninstall** and **Turn off**/**Turn on**. The status bar menu rows for a missing server (`contracts/ui.md`) should be added too.

**Depends on**: `019-lsp` (servers per folder, the folder switch kept in the user's settings, the trust warning, downloads into Coris's data folder, Settings › Language servers).

## Scope

`019-lsp` downloads rust-analyzer and taplo the moment a folder that needs them turns servers on, without asking, and leaves every other language to servers the user declares by hand. Servers also stay off until each folder turns them on. A folder in another language shows "No language server" and the user has no hint of what to do. This feature suggests servers the way Athas does, while keeping `019`'s per-folder switch:

- Coris knows more servers than the two of `019`, for the languages listed in User Story 3.
- Opening a file whose language has a known server that is not installed shows one notification suggesting to install it.
- Install downloads the server once for the machine. It runs only in folders whose servers are turned on; another folder that needs it never downloads it again.
- Downloads of `019`'s built-in servers go through the same suggestion instead of starting silently.

What Coris takes from Athas (behaviour, not code):

| Athas | Here |
|---|---|
| "<Language> integration not installed. Install it to enable language support?" with Install, shown when a file needs it | User Story 1 |
| "Installing <Language>…", then "installed successfully" (fades after 3 s) or the error with Retry, in the same notification | User Story 1 |
| Closing the notification keeps it away for the rest of the session | User Story 1 |
| One install per machine, used by every project | User Story 2 |
| Installed languages run in every project | Not taken: a folder still turns its servers on (`019` User Story 1); the install is what is shared (User Story 2) |
| A catalogue of language servers, many fetched as packages with a bundled runtime | User Story 3 |

Not part of this feature:

| Left out | Where it goes |
|---|---|
| Installing servers through the system package manager (Homebrew, apt) | Not planned; Coris keeps its own copy, as in `019` |
| Servers for languages not in User Story 3's list | Declared by the user in settings, as in `019` User Story 7 |
| Formatters and linters shipped next to a server (prettier, eslint) | A later spec |
| Per-workspace or per-folder copies of a server | Not planned; one copy per machine is the point of this feature |
| Running servers in a folder that is not trusted | Never (constitution III); the folder is trusted through `019`'s warning |

## Clarifications

### Session 2026-12-18

- Q: Which languages ship? → A: TypeScript/JavaScript, Go, Python, JSON, YAML, HTML/CSS, besides `019`'s Rust and TOML (User Story 3).
- Q: Moving the folder switches to user settings: in `019` or here? → A: In `019`, before it ships: its switches live in the user's settings keyed by the folder, so this feature only relies on them.

- Q: Is the offer shown when a folder's servers are off, and what does accepting it do? → A: The offer is only a suggestion and depends on the file's language, not on the folder's switch. Install downloads the server once for the machine and turns nothing on: each folder still turns its servers on itself, as in `019`. A folder that is not trusted runs nothing until the user trusts it through `019`'s warning.
- Q: Is the offer per server or per package? → A: Per package (from analysis): one install may provide several servers (vscode-langservers-extracted gives JSON, HTML and CSS), so the offer, the install and the closed offers count packages, and the offer names the language of the file that was opened.
- Q: Is there a "Don't ask again"? → A: No, as in Athas. Closing the offer hides it for that package until Coris quits; turning the language off in Settings › Language servers, or `019`'s automatic downloads setting, stops offers for good.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Opening a file offers its language server (Priority: P1)

On a fresh install, the developer opens `src/App.tsx` in the trusted folder `web-checkout`. No TypeScript server is on the machine. A notification says "TypeScript language support is not installed. Install it to get errors, hover and completion?" with **Install**. They press it; the notification reads "Installing TypeScript…" with progress, then "TypeScript installed". Servers are already on for `web-checkout`, so the server starts and the file gets diagnostics, hover and completion. In `web-dashboard`, whose servers are off, the same install would end with "TypeScript installed · Start for web-dashboard".

**Why this priority**: It is the request. Without it a folder in any language but Rust or TOML looks broken.

**Independent Test**: With a test catalogue entry whose download is served locally, open a file of that language in a trusted folder whose servers are off: the offer appears once; Install downloads the server and starts nothing; Start for <folder> starts it; closing the offer instead shows nothing more until Coris restarts.

**Acceptance Scenarios**:

1. **Given** a known server for the file's language with no program (settings, `PATH`, or a copy Coris downloaded), and the language not turned off, **When** the user opens a file of that language in any folder, whether its servers are on or not, **Then** the offer appears naming the language, with Install and a close button.
2. **Given** the offer, **When** the user presses Install, **Then** the same notification shows "Installing <Language>…" with progress; the server is downloaded and checked as in `019` User Story 7 (official releases, checksum, never run when incomplete); on success it reads "<Language> installed".
3. **Given** a successful install, **When** the file's folder has servers on (and so is trusted), **Then** the server starts for it at once, as in `019` User Story 1, and the notification closes after 3 seconds.
4. **Given** a successful install, **When** the file's folder has servers off, **Then** nothing starts; the notification adds **Start for <folder>**, which is the same action as Start in the status bar menu (through `019`'s trust warning when the folder is not trusted). Closing it leaves the folder off.
5. **Given** a failed install (offline, checksum mismatch, disk full), **When** it fails, **Then** the notification reads "Couldn't install <Language>: <reason>" with **Retry**; nothing partly downloaded remains or runs.
6. **Given** the offer, **When** the user closes it, **Then** nothing is downloaded and no offer for that package appears again until Coris quits; the status bar menu row of the folder reads "<Language> not installed" with **Install**, which brings the offer back.
7. **Given** a program for the server already on `PATH` or set in settings, **When** the file is opened, **Then** no offer appears and that program is used, as in `019`.
8. **Given** several files of the same language opened at once (restoring a workspace), **When** the offer would appear, **Then** one notification per package is shown.

---

### User Story 2 - One install serves every folder (Priority: P1)

After installing TypeScript from `web-checkout`, the developer opens `api-carts`, another trusted folder, and a `.ts` file in it. The server starts at once: no offer, no download, no switch to turn on.

**Why this priority**: It is the second half of the request; downloading the same server per folder would waste time and disk.

**Independent Test**: Install a server from folder A, then turn servers on for trusted folder B of another workspace and open a matching file: no offer, no network request, the server starts from the same copy.

**Acceptance Scenarios**:

1. **Given** a language installed once, **When** any trusted folder of any workspace turns its servers on, **Then** that server starts from the same copy, without an offer or a download, also after Coris restarts.
2. **Given** a folder whose servers are off, **When** it has files of an installed language, **Then** nothing starts there and no offer is shown (the server is installed); the status bar menu shows the folder with Start, as in `019`.
3. **Given** a folder that is not trusted, **When** it has files of an installed language, **Then** nothing starts and the status bar menu shows "Not trusted" with Start, as in `019`.
4. **Given** an installed server, **When** a newer release is out, **Then** it is updated in the background as in `019` User Story 7 scenario 4, without asking.
5. **Given** two folders or windows that need the same server at the same moment, **When** Install is pressed, **Then** one download runs and every waiting folder starts the server when it finishes.
6. **Given** an install in progress, **When** the user closes the folder that asked for it, **Then** the install continues and the copy is kept.

---

### User Story 3 - Coris knows the common servers (Priority: P1)

The developer works in TypeScript, Go, Python and other common languages, and expects Coris to know a server for each without writing settings.

**Why this priority**: The offer is only as useful as the list of servers behind it.

**Independent Test**: For each language in the list, open a file of it: the offer names that language, and Install starts the expected server.

**Acceptance Scenarios**:

1. **Given** a file of a language in the list below, **When** no server is installed, **Then** the offer names that language.
2. **Given** a server that needs a runtime to run (for example Node.js for the TypeScript server), **When** a supported runtime is on the machine, **Then** it is used; **When** it is not, **Then** Install also downloads a runtime once for the machine into Coris's data folder, shared by every server that needs it, and the progress counts it.
3. **Given** a file whose language has no known server, **When** it is opened, **Then** no offer appears; the status bar menu still reads "No language server" for that folder.

Languages and servers known by this feature, besides `019`'s rust-analyzer (Rust) and taplo (TOML):

| Language | Files | Server | Needs |
|---|---|---|---|
| TypeScript, JavaScript | `.ts`, `.tsx`, `.mts`, `.cts`, `.js`, `.jsx`, `.mjs`, `.cjs` | typescript-language-server (with TypeScript) | Node.js |
| Go | `.go`, `go.mod`, `go.work` | gopls | the Go toolchain on the machine |
| Python | `.py`, `.pyi` | pyright | Node.js |
| JSON | `.json`, `.jsonc` | vscode-json-language-server | Node.js |
| YAML | `.yaml`, `.yml` | yaml-language-server | Node.js |
| HTML, CSS | `.html`, `.htm`, `.css`, `.scss`, `.less` | vscode-html-language-server, vscode-css-language-server | Node.js |

4. **Given** a Go file and no Go toolchain on the machine, **When** it is opened, **Then** the offer says Go must be installed first and has no Install button (gopls is built with the machine's Go; Coris does not download Go).

---

### User Story 4 - See and remove installed servers (Priority: P3)

The developer wants to know what Coris installed and how much space it takes, and to remove a language they no longer use.

**Why this priority**: Useful housekeeping, but nothing breaks without it.

**Independent Test**: After installing a language, Settings › Language servers lists it with its version and size; Uninstall deletes it, and opening a matching file offers it again.

**Acceptance Scenarios**:

1. **Given** installed servers, **When** the user opens Settings › Language servers, **Then** each shows its language, version, size on disk and "Installed by Coris"; a server found on `PATH` or set in settings shows that instead.
2. **Given** an installed server, **When** the user presses Uninstall, **Then** its running instances stop, its files (and a runtime no other server uses) are deleted, and the next matching file brings back the offer.
3. **Given** a server turned off for every folder in Settings › Language servers, **When** a file of it is opened, **Then** no offer appears and nothing starts. This reads only the server's own setting: a folder whose own switch turns that server back on still runs an installed copy, but its files bring no offer either.

---

### Edge Cases

- The platform or architecture has no release for the server: no offer; the status bar row reads "<Language> has no build for this system".
- Automatic downloads turned off (`019`'s setting): no offer is ever shown; the row reads "<server> is not installed" with the setting to change.
- A file served by a user-declared server: the declared one is used and no offer is shown.
- A file opened outside every folder of the workspace (a single file): the offer is shown and Install works, but no server starts for it (no folder to run in).
- Coris quits during an install: the partial download is removed at the next start, and the offer comes back when needed.
- A committed `.coris/settings.json` cannot turn a folder's servers on (`019`: the switches are kept in the user's settings).

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Coris MUST keep a list of known servers, each with the languages and files it serves, where its official releases come from per platform and architecture, how its download is verified, and any runtime it needs.
- **FR-002**: When a file is opened and a known server serves it but has no program (settings, `PATH`, or downloaded copy), Coris MUST show the offer, whatever the folder's switch, at most once per package per Coris run (a package is what one install downloads; it may provide several servers, as JSON, HTML and CSS share one), unless the language is turned off or automatic downloads are off.
- **FR-003**: The offer MUST name the language and have Install; installing MUST show progress, success or the error with Retry in the same notification.
- **FR-004**: Coris MUST NOT download a server or runtime without the user pressing Install or Retry. This replaces `019`'s silent download of rust-analyzer and taplo; updates of an installed server stay automatic.
- **FR-005**: Installing MUST NOT turn servers on for any folder; a server runs only in folders whose servers are on, as in `019`. After an install from a folder whose servers are off, the notification MUST offer Start for that folder.
- **FR-006**: A folder that is not trusted MUST run nothing (constitution III, `019` FR-026).
- **FR-007**: A downloaded server and runtime MUST be stored once per machine in Coris's data folder, never in a workspace or folder, and used by every folder that needs it.
- **FR-008**: Coris MUST run at most one install of a given package at a time and start its servers in every folder waiting for them when it finishes.
- **FR-009**: Opening a file MUST NOT wait on the check for a server or on the offer; typing and saving are never blocked (as `019` SC-007).
- **FR-010**: Settings › Language servers MUST show for each server whether it was installed by Coris, found on `PATH` or set in settings, its version and size, and let the user uninstall a copy Coris installed or turn the language off.
- **FR-011**: The status bar menu row of a folder that has files of a known, uninstalled language MUST say so and offer Install.

### Key Entities

- **Known server**: a server Coris can install: name, language, file types, release source per platform and architecture, verification, runtime needed.
- **Installed server**: one downloaded copy shared by the machine: version, location in Coris's data folder, size, origin, last update check (extends `019`'s entity of the same name).
- **Runtime**: a program some servers need to run (such as Node.js), downloaded once and shared when the machine has none.
- **Closed offer**: a server whose offer the user closed during this run; forgotten when Coris quits.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: On a fresh install, a developer opening a file in a listed language in a folder with servers on gets diagnostics after one click on Install; in a folder with servers off, after Install and Start for <folder>.
- **SC-002**: Turning servers on for a second trusted folder with files of an installed language starts its server with no offer and no network request, in 100% of test runs.
- **SC-003**: No byte is downloaded without the user pressing Install or Retry, in 100% of test runs (updates of an installed server excepted).
- **SC-004**: The offer appears within 1 second of opening the file, and opening, typing and saving the file take no longer than when no server is known.
- **SC-005**: Each package is offered at most once per Coris run, whatever the number of files and folders opened.
- **SC-006**: A folder that is not trusted, or whose servers are off, starts no server process after an install, in 100% of test runs.

## Assumptions

- The offer looks like the notifications of `Notifications.dc.html` until the design has a screen for it.
- Turning a server off for every folder in Settings › Language servers stops its offers for good; there is no separate "Don't ask again" (as Athas).
- A Coris run is one launch of the app; a closed offer comes back after a restart.
- Servers whose releases publish no checksum are pinned to versions whose digests Coris ships, as `019` does for taplo; packages fetched from a package registry are checked against the registry's published integrity digest.
