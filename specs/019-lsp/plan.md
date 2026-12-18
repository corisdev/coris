# Implementation Plan: Language Servers

**Branch**: `feat/019-lsp` | **Date**: 2026-12-17 | **Spec**: [spec.md](./spec.md)

**Research**: `research.md` · **Data model**: `data-model.md` · **Contracts**:
`contracts/settings.md`, `contracts/language-server-protocol.md` · **Check**: `quickstart.md`

## Summary

Language servers start per folder, only when the folder's settings turn them on and only in a
trusted folder, as Zed does: the warning dialog's "Trust and turn on" trusts the folder (R6). `coris_lsp`
becomes a real crate: an own `Content-Length` stdio client per `(folder, server)` on threads, as
`coris_agent` runs agents and as Athas does (R3, R14), its own copy of each open document with
incremental sync and UTF-16 conversion (R4), per-folder plans, program lookup and verified downloads of
rust-analyzer and taplo (R7), and pure helpers for diagnostics, problems, symbols and completion
filtering. `coris_ui` plugs those into the editor component's existing LSP hooks (completion,
hover, definition, `show_document`, diagnostics, line decorations, inlay hints; R1–R2) and adds the
status bar item and menu, the PROBLEMS panel, the warning dialog, references in the Search tab,
the path bar symbol, palette symbols and Settings › Language servers.

Zed and Athas were read for each choice (research R14); the plan takes the lighter of the two
where they differ, and keeps the gaps of the editor component explicit. Planning found what the
component cannot do; the spec was corrected in the same step (spec
Clarifications, "from planning"): completion inserts plain text only, hover waits 150 ms, the
Files chips are gone since `037`, taplo publishes no checksums, several definitions are listed in
the Search tab, servers get the login environment.

## Technical Context

**Language/Version**: Rust (pinned in `rust-toolchain.toml`)

**Primary Dependencies**: `lsp-types` 0.97 (new in `[workspace.dependencies]`, already in the lock
through `gpui-component`; used in `coris_lsp`, and in `coris_ui` only as the component's provider
input types), `flate2` 1 (new, already in the lock; only `coris_lsp::install`), `serde_json`,
`futures`, `thiserror`, `gpui-kit` (UI only). `coris_lsp` gains `coris_workspace` (download helpers,
data dir); `coris_ui` gains `coris_lsp`.

**Storage**: no new table (trust uses the existing trusted folders); programs under `<data>/lsp/<server>/<version>/`;
settings keys of `contracts/settings.md`.

**Testing**: `cargo test`; `coris-fake-lsp` bin (feature `test-support`) for registry and protocol
tests; fake releases on disk for install tests; GPUI window tests for menu, dialog, panel, keys,
Settings page, palette, references, Send to agent.

**Target Platform**: macOS and Linux (x86-64, arm64). Windows not made harder: `std::path`,
`split_paths`, no shell, `curl` already required by updates.

**Project Type**: desktop app (Cargo workspace).

**Performance Goals**: ≤ 5 ms Coris work per keystroke in a 1 MiB file with a server running
(SC-003): the UI only builds an `Edit` and sends it; diagnostics shown ≤ 100 ms after arrival
(SC-004); local completion filtering < 16 ms for 1,000 items (SC-011).

**Constraints**: nothing executed on open (III); no server outlives Coris; no data leaves the
machine except the release request and download (FR-019); protocol types stay in `coris_lsp` (V).

**Scale/Scope**: a few folders per window, two built-in servers plus declared ones, files up to
5 MiB.

## Approach

### Core: `coris_lsp` (replaces today's stub)

| Module | Holds |
|---|---|
| `defs.rs` | `ServerDef`, built-ins (rust-analyzer, taplo), declared servers from settings, `servers_for(path)` |
| `plan.rs` | `FolderPlan`, `plan()` (R6) — pure, unit-tested for on/off/disabled server/not trusted |
| `rpc.rs` | `Content-Length` framing, JSON-RPC ids, pending requests, cancel (R3) |
| `server.rs` | `ServerProcess`: spawn, threads, initialize, capabilities, shutdown/kill, crash restart rule, stderr log |
| `document.rs` | `Document`, `Edit`, encoding conversion (R4) |
| `convert.rs` | `lsp_types` ↔ Coris types (private) |
| `registry.rs` | `Registry` (concrete; the `LspRegistry` trait goes, VI; built with the login environment), routing files to the innermost folder, one document per path for split views, merging two servers per file, events channel |
| `diagnostics.rs` | `Diagnostic`, `Severity`, `shift_ranges`, `problems` sort/counts |
| `symbols.rs` | `Symbol`, `symbol_chain`, `WorkspaceSymbol` |
| `completion.rs` | `CompletionItem`, `CompletionList`, local filter and rank (uses the matcher of `coris_workspace::palette`) |
| `install.rs` | `find_program` (settings path, `PATH`, installed), `Release` (GitHub digest for rust-analyzer, built-in digests for taplo 0.10.0), download/verify/decompress, daily check, cleanup (R7) |
| `src/bin/coris-fake-lsp.rs` | scripted fake server for tests |

### Core: other crates

- `coris_settings`: `LspSettings` gains `auto_download` and per-server `path`, `args`, `command`,
  `extensions`, `file_names`; `lsp.auto_download` added to `USER_ONLY`; tests for parsing and
  layering.
- `coris_workspace`: `updates` re-exports its download helpers (`asset`, `progress`,
  `sha256_file`, and `github_json`, now shared with `release_list`).

### UI: `coris_ui`

- `lsp.rs` (new): the Shell's `Registry` per window; `refresh_lsp` (from `refresh_policies`, next to
  `refresh_mcp`) builds `LaunchInput`s and applies plans; event pump (`cx.spawn`, as
  `AgentSessions::pump`); document sync from `EditorsEvent::Edited`, `Changed` and `Saved`
  (each path's text to `Registry::sync`, R4); provider adapters (`CompletionProvider`, `HoverProvider`, `DefinitionProvider`,
  `InlayHintProvider` for end-of-line messages, `show_document` handler); line decorations for
  tint and gutter marks; read-only tabs (`set_readonly`) for files outside the folders.
- `lsp_menu.rs` (new): status bar item (replaces `sample::LSP_STATUS`) and the 380-wide menu with
  per-folder rows, per-server submenu, Restart/Stop All, "Language Server Settings…"; View Logs
  opens a read-only tab with the server log.
- `problems.rs` (new): PROBLEMS panel under the center column, toggled from the status bar counts
  (which now count real diagnostics instead of `sample::PROBLEMS`), rows, empty and off states,
  "Turn on for …", "Send to agent" (R12).
- `dialog.rs`: `trust_lsp` warning naming the programs (the `trust` helper as `trust_mcp`).
- `lsp_settings_view.rs` (new): Settings › Language servers page; `SettingsSection::LanguageServers`
  between MCP servers and Permissions.
- `editor.rs`: path bar symbol chain after the file name; read-only label; F8/Shift F8.
- `search.rs`: `show_references(title, rows)`; `palette.rs`: fill `palette_symbols` from document
  symbols, the workspace symbol mode for `GoToSymbolInWorkspace`, jumps through `record_place`.
- `menus.rs` / keymap catalogue: handlers and bindings of R13 (`ShowProblems`, `NextProblem`,
  `PreviousProblem`, `GoToDefinition`, `GoToReferences`, `GoToSymbolInWorkspace`; `FormatDocument`
  stays disabled), palette commands "Language servers: turn on/off/restart for <folder>".
- `sample.rs`: remove `LSP_STATUS`, `PROBLEMS` and the symbol sample once unused.

### Docs

`docs/ARCHITECTURE.md`: Language servers section (process model, sync, trust, install, keys),
dependency table (`lsp-types`, `flate2` in use; `coris_lsp` depends on `coris_workspace`), crate
graph, M2/M7 milestones marked done.

## Order of work (each step ends with its tests passing)

1. Settings keys, `download` move.
2. `coris_lsp`: defs, plan, rpc, document, fake server, server process, registry (state only).
3. Status bar item and menu, warning dialog, `refresh_lsp`, palette on/off/restart commands,
   Settings page (US1, US9) — servers start and stop with no editor features yet.
4. Install: find, download, verify, update (US7).
5. Document sync and diagnostics in the editor, counts, F8 (US2); PROBLEMS panel (US3).
6. Hover (US4); definition, references, read-only tabs, history (US5).
7. Symbols: path bar (US6), palette (US10); completion (US8).
8. ARCHITECTURE, visual check against `7c0beff`, full gates.

## Constitution Check

- **I** (core without GPUI): processes, protocol, plans, install, diagnostics,
  symbols and completion filtering are in `coris_lsp`, `coris_settings` and `coris_workspace`;
  `coris_ui` adapts them to the component and renders. ✅
- **II** (tests): unit tests for every pure module; fake-server tests for start, sync, requests,
  crash/restart, shutdown; install tests with local fake releases and a bad checksum; window tests for each interactive story. ✅
- **III** (untrusted code): default off; nothing starts on open; a folder that is not trusted runs no
  server (as Zed); only the dialog's explicit "Trust and turn on" trusts it, through the existing
  records; downloads only after a folder is turned on; a download
  is never run before its checksum matches. ✅
- **IV** (no credentials): none involved; logs stay local; the release request sends nothing about
  the user or workspace. ✅
- **V** (protocol types): `lsp_types` is private to `coris_lsp`'s API. `coris_ui` names
  `lsp_types` only to satisfy `gpui-component`'s provider traits, converting from `coris_lsp`'s own
  types; `coris_ui` is not a core crate and exposes none of them. ✅
- **VI** (simplicity): the `LspRegistry` trait is removed (one implementation). Two new pinned
  dependencies, both used in this change and already in the lock. Download helpers move to a shared
  module because they gain a second user. No new crate. ✅

Re-check after design: no change. Complexity Tracking empty.

## Project Structure

### Documentation (this feature)

```text
specs/019-lsp/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── settings.md
│   └── language-server-protocol.md
├── checklists/requirements.md
└── tasks.md              # /speckit-tasks
```

### Source code

```text
Cargo.toml                                  lsp-types, flate2 in [workspace.dependencies]
crates/coris_settings/src/lib.rs            LspSettings keys, USER_ONLY
crates/coris_workspace/src/updates.rs       re-export asset, github_json, progress, sha256_file
crates/coris_workspace/src/updates/fetch.rs github_json (shared with release_list)
crates/coris_lsp/Cargo.toml                 deps, test-support feature, coris-fake-lsp bin
crates/coris_lsp/src/{lib,defs,plan,rpc,server,document,convert,registry,
                     diagnostics,symbols,completion,install}.rs
crates/coris_lsp/src/bin/coris-fake-lsp.rs
crates/coris_lsp/tests/{registry,install}.rs
crates/coris_ui/src/lsp.rs                  new: shell glue, providers, document sync
crates/coris_ui/src/lsp_menu.rs             new: status bar item and menu
crates/coris_ui/src/problems.rs             new: PROBLEMS panel
crates/coris_ui/src/lsp_settings_view.rs    new: Settings › Language servers
crates/coris_ui/src/{editor,editing,status_bar,dialog,search,palette,menus,
                     keymap_view,settings_view,lib,sample}.rs
docs/ARCHITECTURE.md
```

**Structure Decision**: existing Cargo workspace; no new crate.

## Complexity Tracking

None.
