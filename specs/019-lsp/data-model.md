# Data model: Language Servers (019)

Coris's own types. Every type below except those marked *UI* lives in `coris_lsp` and uses no
`lsp_types` in its public API (constitution V). Offsets are UTF-8 byte offsets into the document
text, the unit the editor component uses.

## Definitions and plans

**ServerDef** — what a server is.
- `name: String` (settings name, `rust-analyzer`)
- `extensions: Vec<String>`, `file_names: Vec<String>` — files it serves
- `program: Program` — `BuiltIn(BuiltIn)` (where releases come from) or `Declared { command, args }`
- `language: String` — label for Settings and the menu (`Rust`, `TOML`, or the declared name)
- Built-ins: `rust-analyzer` (`rs`, Rust), `taplo` (`toml`, TOML). A settings entry with `command`
  declares a server; one without must name a built-in.

**FolderPlan** — output of `plan(folder, &LspSettings, on: bool, trusted: bool)` (pure).
- `state: FolderSwitch` — `Off`, `On`, `NotTrusted`
- `servers: Vec<PlannedServer { def: ServerDef, enabled: bool }>` — every server the folder would
  run (shown in the menu and Settings, and named by the warning dialog with program and arguments)
- Rules (R6): `NotTrusted` whenever `trusted` is false, whatever the settings; then nothing starts.
  `On` needs the switch `on`, which the window keeps while the folder is open and saves nowhere; servers with `enabled: false` (top level, or under the folder's entry) are listed as off.

## Running servers

**ServerKey** (exists) — `{ project_root: PathBuf, server: String }`.

**ServerState** (replaces the existing enum)
- `Off` — folder off, or the server disabled in settings
- `Stopped` — stopped by the user for this run (menu Stop Server), not written to settings
- `Downloading { done: u64, total: u64 }`
- `Starting { progress: Option<String> }` — progress text from `$/progress` ("indexing 34/120")
- `Running { since: Instant, progress: Option<String> }`
- `Failed { reason: String, retry: bool }`
- Transitions: `Off → (Downloading →) Starting → Running`; `Running → Failed` on exit;
  a crash restarts once (`Running → Starting`), a second crash within 60 s gives `Failed`;
  `* → Off` within 2 s of the setting changing; `Failed → Starting` only on Restart/Retry.

**Registry** (concrete struct; the `LspRegistry` trait is removed: one implementation, VI)
- `apply(folder, FolderPlan)`, `remove_folder(folder)`, `open(doc)`, `edit(doc, edits)`,
  `save(doc)`, `close(doc)`, `files_changed(Vec<FileChange>)`, `restart(key)`, `stop(key)`,
  `start(key)`, requests (`hover`, `definition`, `references`, `completion`, `document_symbols`,
  `workspace_symbols`), `state(key)`, `events() -> UnboundedReceiver<LspEvent>`; drops kill every
  child.

**LspEvent** — `State(ServerKey, ServerState)`, `Diagnostics { path, version: Option<i32>,
items: Vec<Diagnostic> }`, `Log(ServerKey, String)`.

## Documents

**DocId** — `{ path: PathBuf }` (absolute); `version: i32` increases per change.

**Edit** — `{ range: Range<usize> /* before the edit */, text: String }`.

**Document** (internal) — `text: String`, `line_starts: Vec<usize>`, `version`; converts byte offsets
to/from UTF-16 positions.

## Results

**Diagnostic** — `range: Range<usize>`, `line: u32`, `column: u32` (1-based for the panel),
`severity: Severity { Error, Warning, Information, Hint }`, `message`, `source: Option<String>`,
`code: Option<String>`, `server: ServerKey`.
`shift_ranges(&mut [Range<usize>], &[Edit])` moves ranges through edits and drops those whose text
was deleted (US2 s4).

**Problem row** (`problems::rows`) — diagnostics of one folder sorted by severity, then path, then
position; `counts(folder) -> (errors, warnings)`.

**Location** — `{ path: PathBuf, range: Range<usize>, line: u32 }`; `read_only` when outside every
workspace folder (US5 s6).

**HoverInfo** — `blocks: Vec<HoverBlock { Code { language, text } | Markdown(String) }>`,
`range: Option<Range<usize>>`.

**CompletionItem** — `label`, `kind: String` (short label: `fn`, `field`, …), `detail`,
`documentation: Option<String>` (markdown), `replace: Range<usize>`, `insert: String` (plain text),
`sort_text`, `filter_text`. `CompletionList { items, word_start: usize, incomplete: bool }`.

**Symbol** — `name`, `kind: String`, `range: Range<usize>`, `selection: Range<usize>`,
`children: Vec<Symbol>`; `symbol_chain(&[Symbol], offset) -> Vec<&Symbol>`.
**WorkspaceSymbol** — `name`, `kind`, `location: Location`.

## Installed programs

**Installed** — `<data>/lsp/<server>/<version>/<program>` (verified, executable) and
`<data>/lsp/<server>/checked` (time of last update check). Partial files end in `.part` and are
never run.

**Release** — `{ version, asset_url, size, sha256 }` from GitHub (rust-analyzer) or built in
(taplo 0.10.0).

## Stored state

None new. Trust is the existing trusted folder records (`StateStore::is_trusted`, `set_trusted`).

## UI state (*UI*, `coris_ui`)

- Per open document: the last diagnostics (shifted on each edit, pushed to the component's
  `DiagnosticSet`, line decorations and end-of-line hints), symbols, cached completion list.
- Per window: `Problems` panel open/closed and selection; status bar menu open and submenu;
  the definition targets list; Settings page's preview folder.
