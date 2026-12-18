# Implementation Plan: Offer a language server when a file needs one

**Branch**: `feat/053-lsp-install-prompt` | **Date**: 2026-12-18 | **Spec**: [spec.md](./spec.md)

**Research**: `research.md` · **Data model**: `data-model.md` · **Contracts**: `contracts/install.md`,
`contracts/ui.md` · **Check**: `quickstart.md`

## Summary

When a file opens whose language has a known server that is not installed, Coris shows one
notification offering to install it, as Athas does. Pressing Install downloads the server once for
the machine, into Coris's data folder, and turns nothing on. The server then runs only in folders
whose servers are on (`019`). A folder that is off gets **Start for <folder>** when the install ends.

The catalogue grows from rust-analyzer and taplo to seven packages (R1):

- typescript-language-server, pyright, vscode-langservers-extracted and yaml-language-server, all
  from npm (R2);
- gopls, through `go install`;
- the two GitHub servers already in `019`.

The npm packages run on the machine's Node.js 20+, or on a pinned Node.js that Coris downloads and
verifies with shipped digests (R3).

A process-wide `Installer` runs one install per package, stages each install and renames it into
place, and tells every window when it is done (R4). `Registry` no longer downloads anything. A
missing program becomes `NotInstalled` (R5). The offer is decided by a pure function in `coris_lsp`
(R6) and shown as a keyed toast that changes in place (R7).

Updates stay automatic and daily (R8). Settings › Language servers lists the installed packages with
their size and an Uninstall button (R10).

## Technical Context

**Language/Version**: Rust (pinned in `rust-toolchain.toml`)

**Primary Dependencies**:

- `tar` 0.4 is new in `[workspace.dependencies]`. It is used only in `coris_lsp::install::node` to
  unpack Node.js, together with the existing `flate2`.
- Existing dependencies: `serde_json`, `futures`, `coris_workspace` (download helpers `asset`,
  `progress`, `sha256_file`, `github_json`), and `gpui-kit` (UI only).
- External tools, all optional: `node`/`npm` and `go` from the login `PATH`; `curl`, which updates
  already require.

**Storage**: Files under `<data>/lsp/` (`contracts/install.md`). There is no new SQLite table and no
new settings key. The closed offers are kept in memory only.

**Testing**: `cargo test`. The tests use:

- fake `npm`, `node` and `go` scripts on a test `PATH` (unix), which lay out the expected files;
- a local Node.js `.tar.gz` built in the test, with its digest injected;
- an installer whose source is injectable (feature `test-support`), so that UI window tests reach
  each state: offer, installing, installed, failed, Start for <folder>, closed;
- the fake launcher of `019`, which gains an installed check against the data folder.

**Target Platform**: macOS and Linux, on x86-64 and arm64. Windows is not made harder: servers start
as `node <script>`, not through `.bin` shims; paths use `std::path`; there is no shell.

**Project Type**: desktop app (Cargo workspace).

**Performance Goals**:

- Opening a file does no blocking work for the offer. The presence check runs on a thread, and the
  offer shows within 1 s (SC-004).
- Typing and saving cost the same as without the feature.

**Constraints**:

- Nothing is downloaded or run without Install or Retry, except the daily updates of installed
  packages and the `--version` checks (FR-004, SC-003).
- Nothing is written into a folder (FR-007).
- No npm install scripts run.
- Untrusted folders run nothing (FR-006).

**Scale/Scope**: seven packages, one runtime, a handful of windows per process.

## Approach

### Core: `coris_lsp`

| Module | Change |
|---|---|
| `defs.rs` | `BuiltIn` becomes the catalogue (seven new entries, one `const` table); new `Package` with `name`, `label`, `source`, `runtime`; `ServerDef::package()` |
| `install.rs` | Generic part kept: `locate`, staging (`<version>.part` then rename), `installed.json`, `installed()` per package, `inventory()`, `remove_part_folders()`, `uninstall()`; `019`'s GitHub `.gz` code moves to `install/github.rs` unchanged |
| `install/node.rs` (new) | finds the machine's Node.js 20+ and npm; pinned Node.js release with shipped digests per target; download, verify, unpack (`tar` and `flate2`, no escaping entries) |
| `install/npm.rs` (new) | `npm install` into staging with the flags of `contracts/install.md`; `npm view` for updates; bin script from `package.json` |
| `install/go.rs` (new) | `go version`, `go install` with `GOBIN`, `go list -m -json` for updates |
| `installer.rs` (new) | `Installer`, shared and cloneable (`Arc<Mutex<…>>`): `presence(package)`, `check(package)`, `install(package)`, `uninstall(package)`, `subscribe() -> UnboundedReceiver<InstallEvent>`; one running install per package; progress every 250 ms; failure cleans up; source injectable under `test-support` |
| `offer.rs` (new) | `Offer`, `offer_for(...)`: the rules of data-model.md, pure |
| `registry.rs` | No download: `Fetch` and `download` go; a missing program gives `ServerState::NotInstalled`; `installed(package)` restarts the `NotInstalled` slots of folders that are on; `removed(package)` stops them; `transport` resolves npm and Go programs (R9); `update_later` per source (R8) |
| `lib.rs` | `ServerState::NotInstalled` replaces `Downloading`; re-exports |
| `testing.rs` | fake launcher option: a server counts as installed only when its package's `installed.json` exists in the data folder |

### UI: `coris_ui`

- `toast.rs`: keyed toasts (`Toast::key`, replaced in place), `Toast::stay()` and `Toast::life(d)`.
  The existing toasts are unchanged.
- `lsp.rs`:
  - an `LspInstalls` `Global` holding the `Installer` and the closed offers;
  - each `LspModel` subscribes to the installer and forwards `Installed`/`Removed` to its `Registry`;
  - `lsp_offer(path)`, called where documents are opened for the language server: it asks
    `offer_for` and, if presence is unknown, runs a check whose answer calls it again;
  - `show_offer`, `install_package`, `start_for_folder`: the toast states of `contracts/ui.md`.
- `lsp_menu.rs`: the rows of `contracts/ui.md` (`NotInstalled`, installing, needs Go, no build,
  downloads off) with Install or Settings.
- `lsp_settings_view.rs`: the **Installed** card (version, size computed on a thread, origin,
  Uninstall, and turning a server off or on everywhere).
- `visual.rs` / `examples/shot.rs`: views `lsp-offer=<file>` and `lsp-installed`.

### Docs

- `docs/ARCHITECTURE.md`, Language servers section:
  - the catalogue and its sources;
  - the shared installer;
  - the offer;
  - no download without Install.

  The dependency table gets `tar`, the crate table the new `coris_lsp` modules, and the M2 row
  mentions `053`.
- `specs/019-lsp/spec.md` gets one line under Clarifications saying that FR-022's
  automatic download is replaced by `053` FR-004. Its behaviour stays as shipped until `053` merges.

## Order of work (each step ends with its tests passing)

1. `defs.rs`: catalogue and `Package`. `install.rs`: staging, records and inventory; GitHub code
   moved to `install/github.rs`. Existing install tests stay green.
2. `install/node.rs`, `install/npm.rs`, `install/go.rs`, with fake tools and a local tarball.
3. `installer.rs`: one install per package, events, cleanup, uninstall, presence check.
4. `registry.rs`: `NotInstalled`, no download, restart on `Installed`, stop on `Removed`, npm and Go
   transport, updates per source.
5. `offer.rs` and its rule tests.
6. `toast.rs` keyed toasts; `lsp.rs` offer flow with window tests (US1, US2).
7. Status bar menu rows (FR-011); Settings Installed card and Uninstall (US4).
8. Visual check, `docs/ARCHITECTURE.md`, the `019` note, full gates, and the quickstart by hand.

## Constitution Check

- **I. Core crates do not depend on GPUI** ✅
  - The catalogue, presence, installs, uninstall, the offer rules and the inventory are in
    `coris_lsp`.
  - The UI only holds the shared installer in a `Global`, shows toasts and rows, and forwards
    actions.
- **II. Core logic is tested** ✅
  - Unit tests: offer rules; catalogue (no shared extension, each server's package); staging and
    record; `*.part` cleanup; Node digest check and unpacking that refuses escaping entries; npm and
    Go command lines.
  - Tests with fake tools: install, failure, retry, single install under concurrency, uninstall.
  - Registry tests: `NotInstalled`, start on `Installed`, stop on `Removed`.
  - Window tests: each toast state, Start for <folder>, close, menu rows, Settings card.
- **III. Repository code is untrusted** ✅
  - Opening a file runs nothing from the folder.
  - The presence check runs only `--version` of programs on the user's `PATH`, as in `019`.
  - Installs run in Coris's staging folder, with npm scripts disabled.
  - Install turns nothing on. Untrusted folders run nothing, and Start for <folder> goes through
    `019`'s trust warning.
- **IV. Coris holds no credentials** ✅ Coris reads, stores and logs none. npm and Go use their own
  configuration (R11).
- **V. External protocols stay behind our own types** ✅ No `lsp_types` in any new public API.
  `tsserver.path` is built inside `coris_lsp`.
- **VI. Simplicity** ✅
  - One new dependency (`tar`), used in this change and pinned.
  - No new crate or trait. The installer is one concrete type, and its test source is a
    `test-support` enum variant, as `Launcher::Fake`.
  - `install.rs` splits into three source modules because each is a different program to drive.
- **Platforms** ✅ `std::path`, no shell, and explicit `node <script>`.

Re-check after design: no change. Complexity Tracking is empty.

## Project Structure

### Documentation (this feature)

```text
specs/053-lsp-install-prompt/
├── spec.md
├── plan.md
├── research.md
├── data-model.md
├── quickstart.md
├── contracts/
│   ├── install.md
│   └── ui.md
├── checklists/requirements.md
└── tasks.md              # /speckit-tasks
```

### Source code

```text
Cargo.toml                                   tar in [workspace.dependencies]
crates/coris_lsp/Cargo.toml                  tar
crates/coris_lsp/src/defs.rs                 catalogue, Package
crates/coris_lsp/src/install.rs              staging, records, inventory, uninstall, cleanup
crates/coris_lsp/src/install/{github,node,npm,go}.rs
crates/coris_lsp/src/installer.rs            new: shared installer, events, presence
crates/coris_lsp/src/offer.rs                new: offer rules
crates/coris_lsp/src/{registry,lib,testing}.rs
crates/coris_lsp/tests/{install,registry}.rs
crates/coris_ui/src/toast.rs                 keyed, staying, timed toasts
crates/coris_ui/src/{lsp,lsp_menu,lsp_settings_view,visual}.rs
crates/coris_ui/examples/shot.rs
docs/ARCHITECTURE.md
specs/019-lsp/spec.md                        one line: FR-022 replaced by 053 FR-004
```

**Structure Decision**: the existing Cargo workspace; no new crate.

## Complexity Tracking

None.
