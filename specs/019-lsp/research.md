# Research: Language Servers (019)

Findings from reading `gpui-base` / `gpui-component` 0.13 (the editor Coris uses), the Coris
crates, and the rust-analyzer and taplo releases (2026-12-17). Each item: Decision, Rationale,
Alternatives.

## R1. Use the editor component's LSP hooks, feed them from `coris_lsp`

**Decision**: The File tab's `EditorState` (gpui-base `InputBaseState<EditorMode>`) already has
`lsp_mut() -> &mut Lsp` with `completion_provider`, `hover_provider`, `definition_provider` and
`show_document`, plus `diagnostics_mut() -> Option<&mut DiagnosticSet>` with a wavy underline by
severity and a markdown popover on hover. Coris implements those provider traits in `coris_ui`
(they take GPUI types) as thin adapters that call `coris_lsp` and convert its own types to
`lsp_types` values the component wants. `coris_lsp` owns the processes, the protocol and every
decision.

**Rationale**: The component draws the underline, hover popover, Cmd/Ctrl-click link, completion
menu and docs panel; rewriting them would be most of the work. The provider traits require
`lsp_types` in `coris_ui`, but only as the component's input types (the component re-exports
them); no `lsp_types` value crosses a core crate's public API (constitution V).

**Alternatives**: Own overlays for hover and completion: duplicate of the component, rejected.
Exposing `lsp_types` from `coris_lsp`: forbidden by V.

## R2. What the component does not do, and how the spec follows

| Gap (component 0.13) | Decision |
|---|---|
| Every edit calls `diagnostics.reset()`, clearing all diagnostics | `coris_ui` keeps each document's last diagnostics (byte ranges), shifts them through each edit with `coris_lsp::shift_ranges` (pure, tested) and pushes them back after `InputEvent::Change`. Spec US2 s4 holds. |
| No gutter mark, no end-of-line message | Gutter mark and error tint: a `LineDecorationCollection` (`with_background`, `with_gutter_icon`), as `AgentRows` does. End-of-line message: an `InlayHintProvider` that returns one hint per line, at the line end, with the most severe message and the source. Risk: inlay hints use the component's hint colour, not the severity colour; accepted and recorded in Deviations if it cannot be styled. |
| Hover delay is a fixed 150 ms | Spec changed from 300 ms to 150 ms. |
| Hover shows diagnostics in a separate popover | The `HoverProvider` prepends the diagnostics at the offset to the server's answer, so one popover shows both (US4 s3). |
| Cmd-click and `GoToDefinition` use `locations.first()`; another file only through `show_document` | `DefinitionProvider` keeps the full result for the offset; the `show_document` handler looks it up: one target opens the file (returns `true`), several are listed in the Search tab as "Definitions of <name>" (R11, as Athas; Zed opens a multibuffer tab). F12 is Coris's own action that does the same. |
| Completion: no client filtering, no snippets, `additional_text_edits` ignored, `resolve` never called | The provider caches the server's list for the word start and filters it locally with the palette's matcher (`coris_workspace::palette`) on later keystrokes, asking the server again only when the word start or the trigger changes. Servers are told `snippetSupport: false`; extra edits and placeholders move to a later spec (spec changed). |
| Completion context is always `TRIGGER_CHARACTER` with the typed word | The provider rebuilds the real context: `TRIGGER_CHARACTER` only when the typed text is one of the server's trigger characters, else `INVOKED`. |
| Offsets are UTF-8 bytes; the component's `Position` columns are chars | Coris's own types carry byte offsets. `coris_lsp` speaks UTF-16 only (as Zed and Athas: one conversion path, every server supports it) and converts on its own thread with its copy of each document (R4). |
| `set_value` emits no edit events | Reloads already use `set_value`/`replace_all`; the glue sends a full-text change after them (the version bumps). |
| No document symbols, references, outline, read-only tab flag in Coris | Coris asks `textDocument/documentSymbol`, `references`, `workspace/symbol` itself. `set_readonly` exists on the component; Coris adds a read-only flag to `OpenDoc`. |

## R3. Process and protocol: own stdio client in `coris_lsp`

**Decision**: One `ServerProcess` per `(folder, server)`: `std::process::Command` with piped
stdio (no shell), the folder as working directory, the environment Coris started with. Three
named threads as in `coris_agent::process` (writer, reader, stderr), but framed with
`Content-Length` headers. A dispatcher thread owns the server's state (documents, pending
requests, capabilities) and receives commands over a `futures::channel::mpsc` channel;
answers go back through `futures::channel::oneshot`, events (state, progress, diagnostics, log
lines) through one unbounded channel per window, pumped by the UI as `AgentSessions::pump` does.
Request ids are integers; `$/cancelRequest` is sent when a waiting request is dropped (both Zed and
Athas). Messages sent before `initialize` answers wait in a queue and are serialized once the
server's capabilities are known (Athas `Gate`), so `didOpen` never waits on the UI. The last 40
stderr lines are kept; a failure's reason is the last line that reads like an error, not a
backtrace (Athas `exit_reason`). `$/progress` updates reach the UI at most every 100 ms (Zed). The
log kept for View Logs is capped at 2,000 entries (Zed). Timeout 10 s
for requests the user waits for (FR-016). Shutdown: `shutdown` then `exit`, kill after 2 s
(SC-002); `Drop` of the registry kills every child (FR-017).

**Rationale**: Matches the threading pattern Coris already uses; no async runtime;
`docs/ARCHITECTURE.md` names "own stdio client".

**Alternatives**: `async-lsp`/`tower-lsp` client: pulls in tokio. `lsp-server` crate: a server-side
crate whose `Connection` works as a client too, but it uses crossbeam and its own message types
over `lsp_types`; the framing is ~60 lines, not worth a dependency.

## R4. Document sync: incremental, from the changed span

**Decision** (revised while implementing): on each change of a buffer, and on every open, close or
reload, the glue hands the path's text to `Registry::sync`. That compares it with its own
`Document` copy (a `String` plus line starts), finds the one differing span (common start and end,
on character boundaries), converts it to UTF-16 against the text before the edit and sends
`didChange` incremental (or full when the server only offers full sync). Coris's work on the UI
thread per keystroke is one copy and one comparison of the text, about a millisecond for 1 MiB
(SC-003); the editor already does as much for split views.

**Rationale**: The first plan built edits from `InputEditsEvent`, but `set_value` (reloads) emits
none, and split views (`sync_twins`) re-emit each edit in their twins, so every path needed its own
special case. Comparing texts is one rule for typing, reloads, agents' writes and twins.

Split views of one file (`sync_twins`) share one document: one `didOpen` per path, `didClose` when
the last view closes (Athas shares one `Arc<Document>`).

**Alternatives**: `ropey` in `coris_lsp` (already in the lock through gpui-base, `2.0.0-beta.1`): a
beta dependency for line lookup a `Vec<usize>` of line starts does well enough.

## R5. Which folder serves a file; which servers a folder runs

**Decision**: A file is served by the innermost workspace folder that holds it (FR-005). The
servers for it are those whose definition matches its extension or file name: built-ins
(rust-analyzer: `rs`; taplo: `toml`) and declared servers. A server starts lazily, the first time a
matching file is open in a folder whose plan allows it (US1 s4). Two servers for one file both get
the document; diagnostics are merged; hover, definition, symbols and completion ask the declared
server first, then the built-in (US7 s7).

## R6. Trust (as Zed)

**Decision**: `coris_lsp::plan(folder, &LspSettings, trusted: bool) -> FolderPlan` is pure. A
folder that is not trusted (`StateStore::is_trusted`, which also holds for a trusted parent) gets
`FolderSwitch::NotTrusted` and no server, whatever any layer says. Turning servers on for it shows
the warning dialog; "Trust and turn on" calls the existing `set_trusted` (the path Settings ›
Permissions uses), then turns the folder on (`lsp.folders.<folder>.enabled = true` in the user's settings) if it is not already on. The Shell recomputes
plans in `refresh_lsp`, called from `refresh_policies` (settings, folder and trust changes, and
`refresh_trust` when the window becomes active), as `refresh_mcp` is; a folder that loses trust has
its servers stopped there.

**Rationale**: Constitution III with the least code: no new table, no approval key, no per-layer
origin tracking. Zed does the same (`project/src/trusted_worktrees.rs`: language servers and
project settings wait until the worktree is trusted). The user chose it on 2026-12-17.

**Alternatives**: A per-folder approval of the programs, kept in a `lsp_approval` table (first
version of this plan): runs servers without trusting the folder for agents, git and tasks, but adds
a table, keys and origin tracking; rejected for the simpler rule. Store "trusted" in settings:
forbidden.

## R7. Finding and downloading programs

**Decision**: Order (FR-021): `lsp.servers.<name>.path` → program of that name on the login
environment's `PATH` (search with `std::env::split_paths`, no shell), accepted only if
`<program> --version` exits 0 within 5 s — `~/.cargo/bin/rust-analyzer` is often a rustup proxy
with no component installed (Zed checks `rustup which` and `--help` for the same reason) → newest verified copy in
`<data>/lsp/<server>/<version>/` → download (only if `lsp.auto_download`, user-only, default true).

- **rust-analyzer**: GitHub release `latest` (`api.github.com/repos/rust-lang/rust-analyzer/releases/latest`),
  asset `rust-analyzer-<arch>-<apple-darwin|unknown-linux-gnu>.gz`; each asset's `digest`
  (`sha256:…`) is the published checksum. Version = the tag (a date, e.g. `2026-12-14`).
- **taplo**: release `0.10.0` (2025-05-23), assets `taplo-<darwin|linux>-<aarch64|x86_64>.gz`,
  `digest: null`. Coris ships the four SHA-256 values in `coris_lsp` (computed once when the task is
  done, checked by a test that they are 64 hex characters for every supported target). No update
  check for taplo; a new version comes with a Coris release.
- Fetch with `curl` via `coris_workspace`'s existing download helper (`updates::fetch::asset`, to
  `<file>.part`, renamed when complete); SHA-256 of the `.gz` with `verify::sha256_file`; then
  decompress with `flate2` to `<name>.part`, `chmod 755`, rename. Only a renamed, verified file is
  ever run. Progress: the UI polls the `.part` size against the asset size every 250 ms.
- Update check: at most once a day per server, after a start, in the background; the new copy is
  used at the next start; older version folders are removed after it starts once (US7 s4). Time of
  the last check: a file `<data>/lsp/<server>/checked` (no state database needed).

**Rationale**: Reuses the `curl` approach (no HTTP/TLS stack, `045`); the helpers get a second use,
so `coris_workspace::updates` re-exports them (`asset`, `progress`, `sha256_file`, and
`github_json`, which `release_list` now uses too); moving them to a new module was a bigger change
for no gain. `coris_lsp` gains a
dependency on `coris_workspace` (no cycle: `coris_workspace` depends only on `coris_settings`).

**Alternatives**: A pure-Rust HTTP client: a new TLS stack, rejected as in `045`. `gzip -dc`: a
CLI that Windows lacks; `flate2` is already in the lock (through GPUI) and pure Rust — new pinned
dependency `flate2 = "1"` used only inside `coris_lsp::install`.

## R8. Settings keys (JSON, `contracts/settings.md`)

**Amended 2026-12-18**: the folder switches moved to the user layer as
`lsp.folders.<folder path>.enabled` and `lsp.folders.<folder path>.servers.<name>.enabled`
(`lsp.folders` user only); the top-level `lsp.enabled` is gone, and `lsp.servers.<name>.enabled`
stays as an off switch for every folder. Reason: turning servers on must not write into the
repository, and a repository's committed settings must not turn its own servers on.

**Decision**: `lsp.enabled` (exists), `lsp.servers.<name>.enabled` (exists), new:
`lsp.servers.<name>.path`, `lsp.servers.<name>.args`, and for a declared server
`lsp.servers.<name>.command`, `.args`, `.extensions`, `.file_names`; `lsp.auto_download`
(user only, added to `USER_ONLY`). A server entry with `command` is declared; without, it must name
a built-in. Invalid entries are reported like other invalid settings and ignored.

**Rationale**: One table for built-in and declared servers, as Zed's `lsp.<name>`; keys stay under
`lsp.servers` that `docs/ARCHITECTURE.md` already shows.

## R9. Diagnostics outside open files, the PROBLEMS panel, counts

**Decision**: `coris_lsp` keeps the latest `publishDiagnostics` per URI per server (in the encoding
of the server, converted to byte ranges against the document if open, else against the file read
from disk on the server thread when the panel needs positions; line/column of the panel come from
the server's line and a converted column). The UI holds a `Problems` model per window (counts for
the active folder, sorted rows); sorting and counting are core functions (`coris_lsp::problems`).
The panel is a new bottom region of the center column (no bottom panel exists today;
`theme::PROBLEMS_HEADING_HEIGHT` is left from the design work).

## R10. Symbols: path bar and palette

**Decision**: `textDocument/documentSymbol` (hierarchical when offered) after open and 500 ms after
the last edit; `coris_lsp::symbol_chain(&[Symbol], offset) -> Vec<&Symbol>` gives the path bar's
chain. The palette's `@` group is filled from the same symbols (`Shell.palette_symbols`, which only
tests fill today). "Go to Symbol in Workspace…" (`menu::GoToSymbolInWorkspace`, owner `019-lsp`)
gets Ctrl T / Cmd T and a palette mode that sends `workspace/symbol` per running server, the newest
query only. Jumps call `nav_sync` / `record_place` as `palette.rs` does.

## R11. References

**Decision**: `textDocument/references` (with declaration). The result is grouped per file with
the line text read from the open buffer or the file, and shown through a new
`SearchPanel::show_references(title, Vec<FolderRows>)` that fills the existing structures, so rows,
clicks and `open_match` are reused.

## R12. Send to agent

**Decision**: Reuse `paste_as_range` (`mention_menu.rs`): a `FileRange` mention of the problem's
line plus " <message> (<source>)" appended to the composer of the session in the Chat tab
(`task_target`-like choice as `send_run_to_agent` makes), or to the New session draft
(`open_new_session`), focused, not sent.

## R13. Keys

F8 / Shift F8 (`NextProblem`/`PreviousProblem`, menu actions exist), F12 (`GoToDefinition`),
Shift F12 (`GoToReferences`), Cmd K Cmd I / Ctrl K Ctrl I (`ShowHover` of the component), Ctrl
Space (`ShowCompletions`), Cmd T / Ctrl T (`GoToSymbolInWorkspace`); each is added to the Keymap
catalogue (`keymap_view.rs` `CATALOGUE`, group Editor), whose test requires it to be bound.

## R14. Compared with Zed and Athas (sources read 2026-12-17: Zed `d4b102c`, Athas `33d6bc2`)

Athas is also a GPUI app but has its own editor (no gpui-component), `lsp-types` 0.95 and a
thread-based client (`crates/lsp_client`); Zed runs its client on GPUI executors
(`crates/lsp`, `project/src/lsp_store.rs`).

| Topic | Zed | Athas | Coris (this plan) |
|---|---|---|---|
| Client | own, `Content-Length`, async tasks | own, threads + `futures` channels | as Athas (R3) |
| Startup queue | — | `Gate` queues until `initialize` | taken (R3) |
| Request timeout | one setting, 120 s default | none (ad hoc 0.7–3 s) | 10 s for requests the user waits on |
| Crash | logged, restart by hand | slot removed, restarted on next need; failed starts retried 5/15/45 s | one automatic restart, then Failed (spec US1 s8) |
| Idle servers | kept | stopped after ~2 min with no open document | kept: the PROBLEMS panel lists files not open (US3) |
| Position encoding | UTF-16 only | UTF-16 only | UTF-16 only (changed from "UTF-8 first") |
| didChange | incremental, no debounce | incremental, fallback full | same |
| Diagnostics storage | per server, anchors; merged at read | per path → server, generations; shifted through edits | per path → server, merged at read, shifted through edits, per-file generation so an update for one file never redraws another |
| Diagnostics view | multibuffer, debounced 50/30 ms | panel with filters | PROBLEMS panel (design), rebuilt at most every 50 ms |
| End-of-line message / gutter | optional inline / none | none / gutter marker | both (design) |
| Hover | ~300 ms, request at half the delay, diagnostic in the same hover | 300 ms, diagnostics merged | component's 150 ms, diagnostics merged (R2) |
| Several definitions | multibuffer tab "Definitions for X" | references panel "Definitions of X" | Search tab "Definitions of X" (spec changed from a popup list) |
| Completion | local fuzzy filter, re-query on `isIncomplete` per server, resolve visible items, snippets, extra edits | local filter, re-query on `isIncomplete` (50 ms debounce), resolve, snippets, extra edits | local filter, re-query when the word start moves or a server's list was incomplete (per server); plain text only (R2) — snippets and extra edits are the gap to close in the later spec |
| Outline / breadcrumbs | tree-sitter by default, LSP optional | LSP `documentSymbol`, 400 ms after change | LSP `documentSymbol`, 500 ms after the last edit (palette symbols come only from servers, `008`) |
| Binaries | settings path → user-installed (`rustup which`, PATH, `--help`) → downloaded → download; GitHub digest checked; old versions removed; check once per session | PATH + common GUI-missing folders → managed dir; no checksums on servers | settings path → login `PATH` with `--version` check → downloaded → download; digest checked (taplo pinned); daily check; old versions removed |
| taplo | not built in (extension) | via extension manifests | built in (the design shows it), pinned 0.10.0 |
| Environment | login shell environment | adds common folders to PATH | login environment (as agents, `051`) |
| Trust | `trusted_worktrees`: no server and no project settings until the folder is trusted | none | as Zed: no server until the folder is trusted; the dialog's confirm trusts it (R6) |
| Status | activity indicator (progress, downloading, failed → stderr), LSP button with restart/stop, log view (2,000 entries) | status dropdown with restart/stop; progress tracked but not shown | status bar item and menu (design), progress throttled 100 ms, View Logs capped at 2,000 |

Kept out, though both have them: code actions and quick fixes, semantic tokens, inlay hints from
servers, call hierarchy, pull diagnostics, dynamic registration (Zed: 1.4k lines) — the spec reads
code; each costs code without serving a story here.
