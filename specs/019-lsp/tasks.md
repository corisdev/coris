# Tasks: Language Servers

**Input**: `specs/019-lsp/` (`spec.md`, `plan.md`, `research.md`, `data-model.md`,
`contracts/settings.md`, `contracts/language-server-protocol.md`, `quickstart.md`). Tests first
within each task (Constitution II): core behaviour gets unit or fake-server tests, interactive UI
gets GPUI window tests. Research items are cited as R1–R14.

## Phase 1: Setup

- [X] T001 Pin `lsp-types = "0.97"` (same version as `gpui-component`, check `Cargo.lock`) in `[workspace.dependencies]` with a comment naming where it is used (R1); `flate2` is pinned by T031, the change that first uses it (VI), in `Cargo.toml`
- [X] T002 `coris_lsp` manifest: dependencies `coris_settings`, `coris_workspace`, `lsp-types`, `serde`, `serde_json`, `futures`, `thiserror` (`flate2` added by T031); feature `test-support`; `[[bin]] coris-fake-lsp` (`src/bin/coris-fake-lsp.rs`, `required-features = ["test-support"]`) and `[[test]]` entries as `crates/coris_agent/Cargo.toml` has them; `tempfile` as dev-dependency; in `crates/coris_lsp/Cargo.toml`
- [X] T003 `coris_ui` depends on `coris_lsp` (and `lsp-types` for the component's provider types only, R1) in `crates/coris_ui/Cargo.toml`

## Phase 2: Foundational (every story needs it)

### Settings and shared helpers

- [X] T004 [P] Tests then code: `LspSettings` gains `auto_download` (default true) and per-server `path`, `args`, `command`, `extensions`, `file_names` (`contracts/settings.md`); `lsp.auto_download` added to `USER_ONLY`; invalid entries reported like other invalid settings and ignored; layering tests (project overrides workspace overrides user; `auto_download` from a project layer ignored); in `crates/coris_settings/src/lib.rs` and `crates/coris_settings/src/layers.rs`
- [X] T005 [P] Re-export the download helpers from `coris_workspace::updates` (`asset`, `progress`, `sha256_file`, and a new `github_json` that `release_list` now uses) for `coris_lsp::install`, instead of moving them to a new module (smaller change); existing update tests still pass; in `crates/coris_workspace/src/updates.rs` and `crates/coris_workspace/src/updates/fetch.rs` (R7)

### Core: `coris_lsp`

- [X] T006 Remove the `LspRegistry` trait and its test (VI); module skeleton `defs`, `plan`, `rpc`, `server`, `document`, `convert`, `registry`, `diagnostics`, `symbols`, `completion`, `install` with the crate doc describing them; in `crates/coris_lsp/src/lib.rs`
- [X] T007 [P] Tests then code: `ServerDef` (data-model.md `ServerDef.name`, `.extensions`, `.file_names`, `.program`, `.language`), built-ins rust-analyzer (`rs`, Rust) and taplo (`toml`, TOML), declared servers from `LspSettings` (an entry with `command` declares; without, it must name a built-in, else it is reported and ignored), `servers_for(path)` by extension or file name, declared before built-in; in `crates/coris_lsp/src/defs.rs` (R5)
- [X] T008 [P] Tests then code: `plan(folder, &LspSettings, trusted) -> FolderPlan` (data-model.md `FolderPlan.state`, `FolderPlan.servers`): `NotTrusted` whenever not trusted whatever the settings, `Off` when `lsp.enabled` is false, `On` otherwise, servers with `enabled: false` listed as off; in `crates/coris_lsp/src/plan.rs` (R6)
- [X] T009 [P] Tests then code: `Content-Length` framing (read headers, body by length, partial reads, a missing or bad header is an error), JSON-RPC requests with integer ids, responses matched to pending requests (`"result": null` kept apart from a missing result), notifications, `$/cancelRequest` when a pending request is dropped; in `crates/coris_lsp/src/rpc.rs` (R3)
- [X] T010 [P] Tests then code: `Document` (data-model.md `Document`, `Edit.range` before the edit, `DocId.version` increasing per change): text plus line starts, `apply(&[Edit])`, byte offset ↔ UTF-16 `(line, character)` both ways with clamping (multi-byte and astral characters, CRLF, end of file); in `crates/coris_lsp/src/document.rs` (R4)
- [X] T011 [P] Tests then code: `Diagnostic` and `Severity` (data-model.md `Diagnostic.range`, `.line`, `.column`, `.severity`, `.source`, `.code`, `.server`), `shift_ranges(&mut [Range<usize>], &[Edit])` (moves ranges through inserts and deletes, drops a range whose text was deleted), a store keyed path → server with a per-file generation, merged at read time; in `crates/coris_lsp/src/diagnostics.rs` (R2, R9, R14)
- [X] T012 Private conversions `lsp_types` ↔ Coris types for diagnostics, locations, hover, completion items, symbols, workspace symbols, through `Document` for positions; no `lsp_types` in any `pub` signature (a test in `crates/coris_lsp/tests/boundary.rs` greps the public API as `crates/coris_agent/tests/boundary.rs` does); in `crates/coris_lsp/src/convert.rs`
- [X] T013 Fake server (`coris_lsp::testing`, run in process by `Launcher::Fake` or as the binary with `--script <file>`): a script of replies, answers `initialize` with chosen capabilities (incremental or full sync, trigger characters), records every message it receives in a shared `Recorder`, can publish diagnostics, send `$/progress`, write stderr, exit or crash on cue, hang on a request; in `crates/coris_lsp/src/bin/coris-fake-lsp.rs`
- [X] T014 Tests (fake server) then code: `ServerProcess` spawns the program with arguments, folder as working directory and the given environment, no shell; writer, reader and stderr threads; `initialize` as `contracts/language-server-protocol.md` (UTF-16 only, `snippetSupport: false`, no `initializationOptions`), messages queued until `initialize` answers and then serialized for the capabilities (R3); `workspace/configuration` → nulls, `registerCapability` accepted, `applyEdit` and `showDocument` refused; stderr: last 40 lines and an `exit_reason`; log capped at 2,000 entries; `shutdown`, `exit`, kill after 2 s; `Drop` kills the child; in `crates/coris_lsp/src/server.rs`, tested through the registry in `crates/coris_lsp/tests/registry.rs`
- [X] T015 Tests (fake server) then code: `Registry` (data-model.md `Registry`, `LspEvent`, `ServerState`): `new(env)` with the login environment; `apply(folder, FolderPlan)` starts nothing until a matching document opens, stops servers within 2 s when the plan turns off or not trusted; `remove_folder`; `open`/`edit`/`save`/`close` routed to the servers of the innermost folder (R5), one document per path for split views (open counted, `didClose` on the last close); incremental `didChange` or full per capabilities; `files_changed` → `didChangeWatchedFiles`; `publishDiagnostics` stored (outside-folder files ignored) and emitted; `$/progress` throttled to 100 ms; `state(key)`; a crash restarts once with documents re-opened, a second crash within 60 s gives `Failed` with the reason; `stop`/`start`/`restart` per key; requests time out after 10 s with "<server> did not answer" and are dropped when the document version moved; in `crates/coris_lsp/src/registry.rs` and `crates/coris_lsp/tests/registry.rs`
- [X] T016 Tests then code: program lookup without download — `lsp.servers.<name>.path`, else the login `PATH` (`split_paths`, no shell) accepted only if `<program> --version` exits 0 within 5 s, else the newest verified copy under `<data>/lsp/<server>/<version>/`; "<server> is not installed" when none and downloads are off or not yet built; in `crates/coris_lsp/src/install.rs` (R7)

### UI glue

- [X] T017 One `Registry` per window built with `coris_terminal::login_environment()`; `refresh_lsp` called from `refresh_policies` (settings, folder add/remove, trust changes, `refresh_trust`) computing a `FolderPlan` per workspace folder with `is_trusted` and applying it; event pump with `cx.spawn` as `AgentSessions::pump`; registry dropped with the window; in `crates/coris_ui/src/lsp.rs` (new, `mod lsp` in `crates/coris_ui/src/lib.rs`) and `crates/coris_ui/src/permissions_view.rs`
- [X] T018 Document sync: each change of a buffer (`EditorsEvent::Edited`, and every open, close or reload through `EditorsEvent::Changed`) hands the path's text to `Registry::sync`, which sends the one differing span (R4: simpler than `InputEditsEvent`, and right for twins and `set_value`); save → `didSave`; close → `close`; files changed on disk and not open → `files_changed`; refused files never sent; window test with a fake server recording what it received after typing, saving, reloading and closing; in `crates/coris_ui/src/lsp.rs` and `crates/coris_ui/src/editor.rs`

**Checkpoint**: with a trusted folder and `lsp.enabled` written by hand, opening a `.rs` file starts the fake server and keeps it in step; untrusted, nothing starts.

## Phase 3: User Story 1 - Turn language servers on for a folder (P1) 🎯 MVP

**Goal**: the folder switch, its warning, and the language server item and menu in the status bar.
**Independent test**: spec US1 Independent Test, with rust-analyzer on `PATH` (or a `path` setting).

- [X] T019 [US1] Window tests: no process for an off folder or an untrusted one whatever its settings (SC-001, SC-012); Start for a trusted folder turns it on in the user's settings and the item shows starting then running; Start for an untrusted folder shows the dialog, Cancel writes nothing, "Trust and turn on" trusts the folder (Settings › Permissions lists it) and starts the server; losing trust stops it within 2 s; Stop turns it off; crash → restart once → second crash → Failed with reason and Restart; in `crates/coris_ui/src/lsp_menu.rs` tests
- [X] T020 [P] [US1] Warning dialog `trust_lsp`: "Turn on language servers for <folder>?", the programs and arguments the plan would run (data-model.md `FolderPlan.servers`), "Only do this for folders you trust.", Cancel (default) and "Trust and turn on"; no "Trust this folder" checkbox (Deviations); built on the `trust` helper like `trust_mcp`; in `crates/coris_ui/src/dialog.rs`
- [X] T021 [US1] Folder switch in one place: `set_lsp_enabled(folder, on)` — off writes `lsp.enabled = false`; on for a trusted folder writes `true`; on for an untrusted one opens T020 and, on confirm, `set_trusted` then writes `true` unless already on; errors toast as `after_general_write`; `apply_settings_change`; in `crates/coris_ui/src/lsp.rs`
- [X] T022 [US1] Status bar item replacing `sample::LSP_STATUS`: lightning 14 px and running count, `success`/`muted`/`warning`/`danger` by state (data-model.md `ServerState`), spinner with "Starting <server>…", "Downloading <server>…" or the progress text, tooltip "N language servers running in <workspace>"; press toggles the menu; in `crates/coris_ui/src/status_bar.rs` and `crates/coris_ui/src/lsp_menu.rs` (new)
- [X] T023 [US1] Menu (US1 s10–s14): 380 wide, `elevated`, `border`, radius 8, above the status bar right-aligned, heading "LANGUAGE SERVERS · <workspace>"; per folder a 28-high row (name 600, language `muted`, "N of M running" / " · 1 starting" / "Stopped" / "Not trusted" / "No language server", Stop/Start button 20 high with tooltip) and 26-high server rows (dot, name, state, "›"); server submenu 210 wide (state line "Running · 4 min" / "Starting…" / "Stopped" / "Failed: <reason>", View Logs, Restart Server, Stop/Start Server — session only, Start on a stopped folder goes through T021); Restart All, Stop All; "Language Server Settings…" (opens User Story 9's page, or Settings until then); Escape and outside click close; window tests for each row state; in `crates/coris_ui/src/lsp_menu.rs`
- [X] T024 [US1] View Logs: read-only editor tab "<server> (<folder>) log" with stderr and protocol log (capped as T014), following new lines; in `crates/coris_ui/src/lsp_menu.rs` and `crates/coris_ui/src/editor.rs`
- [X] T025 [P] [US1] Palette commands "Language servers: turn on for <folder>", "… turn off for <folder>", "… restart for <folder>" per workspace folder, through T021 and `Registry::restart`; in `crates/coris_ui/src/palette.rs` and `crates/coris_ui/src/menus.rs`

**Checkpoint**: US1 complete; quickstart steps 1–3 (without download) and 10 pass.

## Phase 4: User Story 2 - See problems in the file (P1)

**Goal**: diagnostics drawn in the editor, moving with edits; counts; F8.
**Independent test**: spec US2 Independent Test with the fake server publishing diagnostics, then by hand with rust-analyzer.

- [X] T026 [US2] Window tests: diagnostics from the fake server appear as underline, error tint and bar, gutter mark and end-of-line message; typing above and inside them moves them and deletes one whose text is removed; a new publish replaces them; counts follow the active file's folder; F8 / Shift F8 wrap; in `crates/coris_ui/src/lsp.rs` tests
- [X] T027 [US2] Per document: keep the last diagnostics (data-model.md `Diagnostic.range`, `Diagnostic.severity`), the registry shifts them with `shift_ranges` on each sync (R4), push them into `diagnostics_mut()` after every `InputEvent::Change` and on each `LspEvent::Diagnostics` (the component resets them on every edit, R2); only the documents whose generation changed are redrawn; in `crates/coris_ui/src/lsp.rs`
- [X] T028 [US2] Line decorations (error tint and left bar via `with_background`, severity gutter mark via `with_gutter_icon`, icons added to `crates/coris_ui/src/icons`) and an `InlayHintProvider` giving each line's most severe message and source at the line end, cut with "…"; if the hint colour cannot follow the severity, record it in the spec's Deviations; in `crates/coris_ui/src/lsp.rs` (R2)
- [X] T029 [US2] Status bar counts from `coris_lsp` (errors after a `danger` dot, warnings after a `warning` triangle, 0 and 0 when off) replacing `sample::PROBLEMS`; in `crates/coris_ui/src/status_bar.rs`
- [X] T030 [P] [US2] `NextProblem` / `PreviousProblem` on F8 / Shift F8 in the editor context, wrapping, scrolling into view; menu handlers registered; Keymap catalogue entries; in `crates/coris_ui/src/lsp.rs`, `crates/coris_ui/src/menus.rs` and `crates/coris_ui/src/keymap_view.rs`

## Phase 5: User Story 7 - Servers fetched, kept current, or declared (P1)

**Goal**: rust-analyzer and taplo downloaded and verified when missing; declared servers run.
**Independent test**: spec US7 Independent Test; automated with fake releases on disk.

- [X] T031 [P] [US7] Tests then code: `Release` (data-model.md `Release.version`, `.asset_url`, `.size`, `.sha256`): rust-analyzer from the GitHub `releases/latest` JSON (asset `rust-analyzer-<arch>-<apple-darwin|unknown-linux-gnu>.gz`, `digest` `sha256:` required, else no release); taplo 0.10.0 with the four SHA-256 values built in (compute them once from the release assets; a test checks 64 hex characters for every supported target); unsupported platform → "not available for this platform"; in `crates/coris_lsp/src/install.rs` (R7)
- [X] T032 [US7] Tests then code: `install(release)` downloads with `coris_workspace::updates::asset` into `<data>/lsp/<server>/<version>/`, checks `sha256_file` against the release (mismatch deletes and fails, SC-010), decompresses with `flate2` to `<program>.part`, sets mode 755 (Unix), renames; nothing partial is ever returned; daily check (`<data>/lsp/<server>/checked`), newer copy used at next start, older version folders removed after the new one started once; tests use `file://` URLs to fake releases in a temp dir; in `crates/coris_lsp/src/install.rs` and `crates/coris_lsp/tests/install.rs`
- [X] T033 [US7] Registry uses install: a missing built-in in a folder that is on goes `Downloading { done, total }` (progress from the `.part` size every 250 ms) → `Starting`; download only after the plan is `On` and `auto_download` is true; failure → `Failed` with reason and `retry: true`, Retry in the submenu; update check in the background after a start; in `crates/coris_lsp/src/registry.rs`
- [X] T034 [US7] Declared servers: start for matching files like built-ins, never downloaded; both declared and built-in get the document, diagnostics merged, hover/definition/symbols/completion ask the declared one first; the dialog names their program and arguments; fake-server tests with two servers on one file; in `crates/coris_lsp/src/registry.rs` and `crates/coris_lsp/tests/registry.rs`

**Checkpoint**: all P1 stories; quickstart steps 1–4 and 10 pass on a machine without rust-analyzer.

## Phase 6: User Story 3 - The PROBLEMS panel (P2)

**Goal**: one list of the folder's problems under the editor.
**Independent test**: spec US3 Independent Test.

- [X] T035 [P] [US3] Tests then code: `problems::rows(folder)` sorted errors first, then path, then position, with files not open; `counts(folder)`; in `crates/coris_lsp/src/diagnostics.rs` (data-model.md "Problem row")
- [X] T036 [US3] Window tests: counts toggle the panel; rows and order; click and Enter open the file at the diagnostic; off folder text with "Turn on for <folder>" (through T021); "No problems in <folder>."; rebuilt at most every 50 ms during a burst; in `crates/coris_ui/src/problems.rs` tests
- [X] T037 [US3] PROBLEMS panel under the center column as `Main.dc.html` (heading "PROBLEMS · <count>" at `theme::PROBLEMS_HEADING_HEIGHT`, rows with severity mark, message, "<file> <line>:<column> · <source>" with the file left out for the active file); `ShowProblems` menu handler; in `crates/coris_ui/src/problems.rs` (new), `crates/coris_ui/src/groups_view.rs` and `crates/coris_ui/src/menus.rs`
- [X] T038 [US3] "Send to agent" (FR-029, R12): a `FileRange` mention of the line plus " <message> (<source>)" appended to the composer of the session in the Chat tab (or the New session draft), focused, not sent; window test; in `crates/coris_ui/src/problems.rs` and `crates/coris_ui/src/mention_menu.rs`

## Phase 7: User Story 4 - Hover for types and docs (P2)

**Goal**: the component's hover popover fed by the server, with diagnostics first.
**Independent test**: spec US4 Independent Test.

- [X] T039 [US4] Tests then code: `Registry::hover` → `HoverInfo` (data-model.md `HoverInfo.blocks`, `.range`), `None` for an empty answer; in `crates/coris_lsp/src/registry.rs`
- [X] T040 [US4] `HoverProvider` adapter: diagnostics at the offset (full messages) first, then the server's blocks as markdown with fenced code in the file's language; nothing when both are empty; "Show hover" bound to Cmd K Cmd I / Ctrl K Ctrl I and listed in the Keymap catalogue; window test with the fake server (popover shows, none for an empty answer, none for a stale version); in `crates/coris_ui/src/lsp.rs` and `crates/coris_ui/src/keymap_view.rs`

## Phase 8: User Story 5 - Go to definition and find references (P2)

**Goal**: F12, Cmd/Ctrl click, Shift F12, history, read-only external files.
**Independent test**: spec US5 Independent Test.

- [X] T041 [US5] Tests then code: `Registry::definition` and `references` → `Vec<Location>` (data-model.md `Location.path`, `.range`, `.line`, `.read_only`), `read_only` for paths outside every workspace folder; in `crates/coris_lsp/src/registry.rs`
- [X] T042 [US5] `DefinitionProvider` keeping the full result per offset and a `show_document` handler: one target opens the file at the range (returns `true`), several go to the Search tab "Definitions of <name>"; `GoToDefinition` on F12 does the same; "No definition found for <name>" message; jumps through `nav_sync`/`record_place`; in `crates/coris_ui/src/lsp.rs` and `crates/coris_ui/src/palette.rs`
- [X] T043 [US5] `SearchPanel::show_references(title, rows)` filling the existing structures (line text from the open buffer or the file, the name highlighted); `GoToReferences` on Shift F12 → "References to <name>"; "No references found for <name>"; in `crates/coris_ui/src/search.rs` and `crates/coris_ui/src/lsp.rs`
- [X] T044 [US5] Read-only tabs: `OpenDoc` read-only flag, `set_readonly(true)`, "read only" in the path bar, the folder's settings not read, the answering server given the document; refused files show the refusal instead; in `crates/coris_ui/src/editor.rs` and `crates/coris_ui/src/editing.rs`
- [X] T045 [US5] Window tests: F12 across files and Go Back; Cmd/Ctrl click; several targets listed; references list and click; definition into a file outside the folders opens read only and typing does nothing; Keymap catalogue entries for F12 and Shift F12; in `crates/coris_ui/src/lsp.rs` tests and `crates/coris_ui/src/keymap_view.rs`

## Phase 9: User Story 8 - Completion as you type (P2)

**Goal**: the component's completion menu fed by the server, filtered locally, plain-text insert.
**Independent test**: spec US8 Independent Test.

- [X] T046 [P] [US8] Tests then code: `CompletionList` and `CompletionItem` (data-model.md `CompletionItem.label`, `.kind`, `.detail`, `.documentation`, `.replace`, `.insert`, `.sort_text`, `.filter_text`; `CompletionList.word_start`, `.incomplete`), local filter and rank with `coris_workspace::palette::score_text` on `filter_text`, ties by `sort_text`; 1,000 items filtered in under 16 ms in a test (SC-011); in `crates/coris_lsp/src/completion.rs`
- [X] T047 [US8] `CompletionProvider` adapter: `is_completion_trigger` from the server's trigger characters and word characters; real `CompletionContext` (R2); cached list per word start, re-requested only when the word start moves or a server's list was incomplete (per server); items as plain text with their replace range; docs as markdown; Ctrl Space bound to `ShowCompletions` and catalogued; window tests: menu on ".", narrowing without a new request, Enter inserts and one undo removes it, Esc closes, a stale answer dropped; in `crates/coris_ui/src/lsp.rs` and `crates/coris_ui/src/keymap_view.rs`

## Phase 10: User Story 6 - The symbol at the cursor (P3)

**Goal**: path bar ends with the enclosing symbols.
**Independent test**: spec US6 Independent Test.

- [X] T048 [P] [US6] Tests then code: `Symbol` (data-model.md `Symbol.name`, `.kind`, `.range`, `.selection`, `.children`), flat symbol lists turned into a tree by range, `symbol_chain(&[Symbol], offset)`; `Registry::document_symbols`; in `crates/coris_lsp/src/symbols.rs`
- [X] T049 [US6] Symbols fetched after open and 500 ms after the last edit; path bar crumbs after the file name (innermost `foreground-bright`, others `muted`), clicking one moves the cursor; nothing when off or outside every symbol; window test; in `crates/coris_ui/src/editor.rs` and `crates/coris_ui/src/lsp.rs`

## Phase 11: User Story 9 - Settings › Language servers (P3)

**Goal**: the Settings page of `Settings.dc.html`.
**Independent test**: spec US9 Independent Test.

- [X] T050 [US9] Window tests: nav order (MCP servers, Language servers, Permissions); folder rows and switch through T021 (dialog when untrusted); server cards for folders that are on with Restart, Turn off, Turn on writing `lsp.servers.<name>.enabled` and lasting across a reload of the store; JSON preview following changes; invalid file shows the error and the switch writes nothing; "Language Server Settings…" in the status bar menu opens the page; in `crates/coris_ui/src/lsp_settings_view.rs` tests
- [X] T051 [US9] `SettingsSection::LanguageServers` (enum, `ALL`, `label`, `settings_body` arm) and the page (US9 s2–s7 sizes and colours; folder language from data-model.md `ServerDef.language`; preview of the folder last switched, else the first); in `crates/coris_ui/src/settings_view.rs` and `crates/coris_ui/src/lsp_settings_view.rs` (new)

## Phase 12: User Story 10 - Symbols in the palette (P3)

**Goal**: `@`, the SYMBOLS group and "Go to Symbol in Workspace…" filled from servers.
**Independent test**: spec US10 Independent Test.

- [X] T052 [P] [US10] Tests then code: `Registry::workspace_symbols(query)` over every running server of the window's folders, deduplicated, newest query only (data-model.md `WorkspaceSymbol.name`, `.kind`, `.location`); in `crates/coris_lsp/src/registry.rs` and `crates/coris_lsp/src/symbols.rs`
- [X] T053 [US10] Fill `palette_symbols` from the active document's symbols (kind, name, path, line) for `@` and the unprefixed SYMBOLS group; the workspace symbol mode for `GoToSymbolInWorkspace` bound to Cmd T / Ctrl T and catalogued; empty-state texts; jumps recorded; window tests; in `crates/coris_ui/src/palette.rs`, `crates/coris_ui/src/menus.rs` and `crates/coris_ui/src/keymap_view.rs`

## Phase 13: Polish

- [X] T054 Edge cases from the spec not yet covered by a test: nested folders served once, two folders → two processes, closing a workspace or removing a folder stops its servers, a server that hangs never blocks typing or saving (SC-007), messages for files outside the folder ignored; in `crates/coris_lsp/tests/registry.rs` and `crates/coris_ui/src/lsp.rs` tests
- [X] T055 [P] Performance checks: per-keystroke UI work in a 1 MiB file with a running fake server under 5 ms (SC-003); diagnostics shown within 100 ms of arrival (SC-004); in `crates/coris_ui/src/lsp.rs` tests
- [X] T056 [P] Remove `sample::LSP_STATUS`, `sample::PROBLEMS` and the symbol samples once unused (tests that used them move to fake-server data); in `crates/coris_ui/src/sample.rs`
- [X] T057 [P] `docs/ARCHITECTURE.md`: Language servers section (process model and threads, UTF-16 sync, trust as Zed, install and checksums, settings keys, the component hooks and their gaps), dependency table (`lsp-types`, `flate2` in use), crate graph (`coris_lsp` → `coris_workspace`, `coris_ui` → `coris_lsp`), M2 and M7 milestone notes
- [X] T058 Visual: `shot` example views with servers on (diagnostics, PROBLEMS, status bar menu) and Settings › Language servers in `crates/coris_ui/examples/shot.rs` and `crates/coris_ui/src/visual.rs`; compare with `Main.dc.html` and `Settings.dc.html` @ `7c0beff` (SC-008); record differences in the spec's Deviations
- [X] T059 Quality gates (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`); walk `quickstart.md` by hand on macOS and Linux with real rust-analyzer and taplo; set `docs/ARCHITECTURE.md` and the spec's status
  *Accepted as done by the user on 2026-12-25, without a recorded check*

## Phase 14: Folder switches in the user's settings (amended 2026-12-18)

**Goal**: Clarifications 2026-12-18 — a folder's switches are kept in the user's settings under its path; nothing is written inside a folder; a folder's own file cannot turn its servers on.

- [X] T060 Tests then code: `LspSettings.folders: BTreeMap<String, LspFolderSettings { enabled, servers }>` replacing the top-level `enabled`; `"lsp.folders"` added to `USER_ONLY`; `SettingsStore::write_lsp_switch` writes the whole `lsp.folders` object so a folder path with dots stays one key; tests: workspace and project layers that set `lsp.folders` or `lsp.enabled` are ignored, a path with dots round-trips, comments kept; in `crates/coris_settings/src/lib.rs`, `crates/coris_settings/src/layers.rs` and `crates/coris_settings/src/write.rs`
- [X] T061 `plan(folder, …)` reads the folder's entry (`On` needs `folders.<folder>.enabled`; a server is off when `servers.<n>.enabled` is false at the top level or under the folder); update plan and registry tests; in `crates/coris_lsp/src/plan.rs`, `crates/coris_lsp/src/defs.rs` and `crates/coris_lsp/tests/registry.rs`
- [X] T062 Every switch (status bar Start/Stop, PROBLEMS link, palette, the trust dialog's "Trust and turn on", Settings folder switch and server Turn on / Turn off) writes `Scope::User` under the folder; the Settings preview shows the folder's entry headed by the user file's path; the error row reads the user file; window tests: turning a folder on leaves its `.coris/settings.json` absent or unchanged, a committed `.coris/settings.json` with `lsp.enabled` or `lsp.folders` starts nothing in a trusted folder (US1 s1a); in `crates/coris_ui/src/lsp.rs` and `crates/coris_ui/src/lsp_settings_view.rs`

## Dependencies

- Setup (T001–T003) before everything.
- Foundational: T004 ∥ T005; T006 before T007–T016; T007 ∥ T008 ∥ T009 ∥ T010 ∥ T011; T012 after T010–T011; T013 before T014; T014 before T015; T016 after T007. T017 after T008, T015; T018 after T017.
- US1 (T019–T025) after Phase 2. US2 after Phase 2 (needs a running server, so after US1 to test by hand). US7 after US1 (states and menu show downloads).
- P2 stories: US3 after US2 (counts, diagnostics); US4, US5, US8 each only after Phase 2 and US1.
- P3 stories: US6 after Phase 2; US9 after US1 (T021, menu link); US10 after US6 (T048).
- Polish after the stories it checks.
- Phase 14: T060 before T061 before T062; before T058 and T059.

## Parallel opportunities

- Phase 2 core modules T007–T011 are separate files.
- After US1: US2 (`lsp.rs` diagnostics, `status_bar.rs`) ∥ US7 (`install.rs`, `registry.rs`) — different crates.
- Core halves can run ahead of their UI: T035, T039, T041, T046, T048, T052 ∥ each other (different files).
- US9 (`lsp_settings_view.rs`) ∥ US4/US5/US8 (`lsp.rs`, `search.rs`) once US1 is in.
- T056 ∥ T057 ∥ T055 at the end.

## Implementation strategy

- **MVP**: Setup, Foundational, US1 — servers start only when a trusted folder is turned on, with the status bar item, menu and warning; nothing runs on open (Constitution III proven first).
- **M2 exit**: add US2 and US7 (diagnostics from a downloaded rust-analyzer), then US8 (completion).
- Then US3, US4, US5 (reading and moving through code), then US6, US9, US10 and Polish.
- Commit per phase on `feat/019-lsp` (`feat(lsp): … (019)`).

## Language server menu: search and folding (US1 s15, s16, 2026-12-23)

- [X] T063 [US1] Folder search field, folding per folder and for all of them, focus given back on close; window test `the_menu_searches_and_folds_its_folders`; in `crates/coris_ui/src/lsp_menu.rs`

## References tab (US5 s3, s4, s8 to s12, 2026-12-23)

- [X] T064 [US5] Core: the list by file, its selection, stepping, dismissing and the nearest word, in `crates/coris_project/src/references.rs` with unit tests
- [X] T065 [US5] The tab in `crates/coris_ui/src/references.rs`, its icon in `right_sidebar.rs`, "Reference K of N", F4 in `searching.rs`; references leave `search.rs`; window tests in `crates/coris_ui/src/lsp.rs`; the `references` view of the screenshot example

## The folder's switch is not saved (US1 s2, s2a, 2026-12-24)

- [X] T066 [US1] `plan` takes the switch; `lsp.folders.<path>.enabled` goes from `coris_settings`; unit tests in `crates/coris_lsp/src/plan.rs`, `crates/coris_settings/src/write.rs`
- [X] T067 [US1] The window keeps the switch and forgets it with the folder or the workspace, in `crates/coris_ui/src/lsp.rs`; window tests `a_folder_opened_again_starts_off`, `a_switch_in_the_settings_file_turns_nothing_on`
- [X] T068 [US9] The Settings preview shows server switches only, in `crates/coris_ui/src/lsp_settings_view.rs`
