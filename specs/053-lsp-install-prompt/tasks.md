# Tasks: Offer a language server when a file needs one

**Input**: `specs/053-lsp-install-prompt/` (`spec.md`, `plan.md`, `research.md`, `data-model.md`,
`contracts/install.md`, `contracts/ui.md`, `quickstart.md`). Builds on `019-lsp` (already in the tree).

**Tests**: Within each task, write the tests first (constitution II).

- Core behaviour gets unit tests, or tests with fake `npm`/`node`/`go` scripts and the fake server.
- Interactive UI gets GPUI window tests.
- Research items are cited as R1–R12.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: can run in parallel (different files, no dependency on an unfinished task)
- **[Story]**: US1–US4 of `spec.md`

---

## Phase 1: Setup

- [X] T001 Create branch `feat/053-lsp-install-prompt` from `feat/019-lsp` (CONTRIBUTING.md, Branches). Check that `.specify/feature.json` points to `specs/053-lsp-install-prompt`.
- [X] T002 Pin `tar = "0.4"` in `[workspace.dependencies]` in `Cargo.toml`, with a comment that it is used only by `coris_lsp::install::node` (R3). Add it to `crates/coris_lsp/Cargo.toml` in the same change as T015, the task that first uses it (constitution VI).

---

## Phase 2: Foundational (every story needs it)

**⚠️ No story work starts before this phase is done.**

- [X] T003 [P] Catalogue in `crates/coris_lsp/src/defs.rs` (R1). Tests first, then code:
  - New `Package` with `name()`, `label()`, `source()` and `runtime()` (data-model.md `Package`).
  - `BuiltIn` gains the seven servers of data-model.md `BuiltIn`, all filled from one `const` table: name, language, `languageId`, extensions, file names and default arguments.
  - Add `BuiltIn::package()` and `ServerDef::package() -> Option<Package>`; declared servers have none.
  - Tests:
    - no two catalogue servers share an extension;
    - each server maps to its package;
    - `servers_for` finds the right server for `App.tsx`, `go.mod`, `x.pyi`, `a.jsonc`, `b.yml`, `c.htm` and `d.less`;
    - declared servers still come first;
    - `019`'s tests stay green.
- [X] T004 [P] Staging and records in `crates/coris_lsp/src/install.rs` (`contracts/install.md`, Data folder layout). Tests first, then code:
  - Move `019`'s GitHub `.gz` code (`Release`, `rust_analyzer_release`, `taplo_release`, `latest`, `install`, `download_path`, `download_progress`) unchanged into `crates/coris_lsp/src/install/github.rs`. Its tests move with it.
  - `install.rs` keeps:
    - `locate`;
    - `staging_dir(data, package, version)`, which gives `<version>.part`;
    - `finish(staging, record)`, which writes `installed.json` (data-model.md `Installed`, the install record) and renames the folder;
    - `installed(data, package)`, which returns the newest version folder that has a record, or `019`'s legacy rust-analyzer/taplo folder with the program and no record;
    - `remove_part_folders(data)`;
    - `uninstall(data, package)`.
  - Tests:
    - a `.part` folder never counts as installed;
    - a folder without a record does not count, except the legacy one;
    - cleanup removes only `*.part` folders;
    - the rename is atomic, and a target that already exists counts as success (R4).
- [X] T005 Remove downloads from the registry (R5, FR-004), in `crates/coris_lsp/src/lib.rs`, `crates/coris_lsp/src/registry.rs`, `crates/coris_lsp/src/testing.rs` and `crates/coris_lsp/tests/registry.rs`. Tests first, then code:
  - `ServerState::NotInstalled` replaces `Downloading` (data-model.md `ServerState`).
  - `Fetch` and `download` go away. A catalogue server with no program gives `NotInstalled` and makes no network call.
  - New `Registry::installed(package)` restarts the `NotInstalled` slots of that package in folders that are on and allowed.
  - New `Registry::removed(package)` stops the package's slots and marks them `NotInstalled`.
  - The fake launcher gets an option to count a server as installed only when its package's `installed.json` exists under the data folder (`testing.rs`).
  - Update every `coris_ui` match on `Downloading` (`crates/coris_ui/src/lsp_menu.rs`, `crates/coris_ui/src/lsp_settings_view.rs`, `crates/coris_ui/src/lsp.rs`) so that the workspace builds.
- [X] T006 Shared `Installer` in `crates/coris_lsp/src/installer.rs` (new, `mod` and re-export in `lib.rs`; R4). Tests first, then code:
  - `Installer::new(data_dir, env, source)`. Creating it runs `remove_part_folders`.
  - `presence`, `check` (on a thread, answered by `InstallEvent::Checked`), `install`, `uninstall` and `subscribe()` (data-model.md `Presence`, `InstallState`, `InstallEvent`).
  - At most one `Running` install per package: a second `install()` joins it.
  - Progress is sent every 250 ms. A failure leaves nothing in the data folder and gives `Failed(reason)`. `install()` after a failure retries.
  - `source` is `Real`, or under `test-support` a `Fake(Arc<dyn Fn(Package, &Path) -> Result<String, String>>)` that writes into the staging folder and returns a version.
  - The `Real` source handles only GitHub packages for now (`install/github.rs`). npm and Go come in US3.
  - Tests:
    - two threads install the same package and the fake runs once;
    - every subscriber gets `Installed`;
    - a failure followed by Retry succeeds;
    - `uninstall` sends `Removed` and deletes the folder;
    - `presence` is invalidated by an install or an uninstall.

**Checkpoint**: The registry never downloads on its own. An installer can install a GitHub package once,
and the waiting folders' servers start from that copy.

---

## Phase 3: User Story 1 — Opening a file offers its language server (P1) 🎯 MVP

**Goal**: Opening a file whose server is missing shows the offer. Install shows its progress in the same
notification, then the server starts if the folder is on, or the notification offers **Start for
<folder>**.

**Independent Test**: Use the fake installer source and the fake launcher. Open a `.rs` file in a
trusted folder that is off; the offer appears once. Install, and nothing starts. **Start for <folder>**
starts the server. Closing the offer instead means nothing more appears this run.

- [X] T007 [P] [US1] Offer rules in `crates/coris_lsp/src/offer.rs` (new, `mod` and re-export; R6). Tests first, then code:
  - `Offer` and `offer_for(path, defs, settings, presence, closed, installing)`: the seven rules of data-model.md `Offer`, in order.
  - One test per rule: downloads off; a declared server for the extension; no catalogue server; turned off everywhere; `path` set; found, installing or closed; and `Missing`, `NeedsGo` and `NoBuild` each giving their offer.
- [X] T008 [P] [US1] Keyed toasts in `crates/coris_ui/src/toast.rs` (R7). Tests first, then code:
  - `Toast::key(impl Into<SharedString>)`: showing a toast with a key that is already shown replaces it in place, keeping its position and id.
  - `Toast::stay()`: no countdown.
  - `Toast::life(Duration)`: its own countdown.
  - The element ids of a keyed toast are `<key>`, `<key>-action` and `<key>-dismiss` (`contracts/ui.md`).
  - Existing toasts behave as before.
  - Window tests:
    - replace in place;
    - a `stay` toast survives 10 s;
    - a 3 s toast leaves after 3 s;
    - × on a keyed toast runs its dismiss handler.
- [X] T009 [US1] Shared install state in the UI, in `crates/coris_ui/src/lsp_offer.rs` (new; `lsp.rs` was already 2,000 lines) and `crates/coris_ui/src/lsp.rs`:
  - `LspInstalls` `Global` holding the `Installer` (built with the login environment and `user_data_dir()`) and the closed offers (data-model.md, Closed offers).
  - Each `LspModel` subscribes in `LspModel::new`. The pump forwards `Installed` to `Registry::installed` and `Removed` to `Registry::removed`.
  - Under `cfg(any(test, feature = "visual-test"))`, a helper sets a fake installer source.
- [X] T010 [US1] The offer flow in `crates/coris_ui/src/lsp_offer.rs`, following the states and texts of `contracts/ui.md` (The offer notification):
  - `lsp_offer(path)` runs wherever a document is opened for the language server (`lsp_sync_docs`). It reads `offer_for`; when presence is unknown it calls `Installer::check`, and the `Checked` event calls it again.
  - `show_offer`: the keyed toast `lsp-offer-<package>`.
  - **Install** calls `Installer::install`, and the `Progress`, `Installed` and `Failed` events update the toast.
  - On `Installed`: if the file's folder is on or there is no folder, "<Language> installed" lasts 3 s. Otherwise it gets **Start for <folder>**, which calls `set_lsp_enabled(root, true)` with `019`'s trust warning.
  - **Retry** on failure.
  - × while offering adds the package to the closed offers. × while installing does not stop the install.
  - One toast per package, whatever the number of files opened (US1 scenario 8).
- [X] T011 [US1] Window tests in `crates/coris_ui/src/lsp_offer.rs`, using the fake installer and the fake launcher with the installed check:
  - US1 scenarios 1–8.
  - Opening a file returns before the presence check answers (FR-009). Use a fake source that blocks until the test releases it.
  - A file outside every folder gets the offer, and Install starts nothing.
  - A folder that is not trusted starts nothing after Install (SC-006).
  - No install happens without Install or Retry (SC-003): the fake source counts its calls.
  - With a presence check that answers at once, the offer toast is shown within 1 s of opening the file (SC-004).
- [X] T012 [US1] Rows for a missing server in the status bar menu, in `crates/coris_ui/src/lsp_menu.rs`, following `contracts/ui.md` (Status bar menu):
  - `<Language> not installed` with **Install**, which shows the offer again even when it was closed.
  - `Installing <Language>…`.
  - `Go needs the Go toolchain` when `go` is missing (data-model.md `Presence`, `NeedsGo`).
  - `<Language> has no build for this system` when no release matches this OS and architecture (data-model.md `Presence`, `NoBuild`; spec Edge Cases).
  - `<server> is not installed` with **Settings** when downloads are off.
  - A row is shown for a folder that has files of a known, uninstalled language (from `019`'s language scan), whether the folder is on or off (FR-011).
  - Window tests for each row and for Install bringing back a closed offer.

**Checkpoint**: MVP. rust-analyzer and taplo are offered and installed through the notification, and
`019`'s silent download is gone.

---

## Phase 4: User Story 2 — One install serves every folder (P1)

**Goal**: One copy serves every trusted folder that is on, in every window and after a restart. An
install that several folders wait for runs once and starts all of them.

**Independent Test**: Install from folder A. Turn on folder B in another window: no offer, no install
call, and the server starts from the same copy.

- [X] T013 [US2] Window tests in `crates/coris_ui/src/lsp.rs`, using two windows that share the `LspInstalls` global:
  - US2 scenarios 1–3 and 5–6.
  - The fake source counts one call when both windows are waiting.
  - Closing the folder that asked for the install leaves the install running, and its copy is kept.
  - After the `Installer` is rebuilt (a restart), the copy is still found and no offer appears.
- [X] T014 [US2] Updates per source in `crates/coris_lsp/src/registry.rs` and `crates/coris_lsp/src/install.rs` (R8, US2 scenario 4). Tests first, then code:
  - `update_later` works per package: the GitHub path is unchanged, and the npm and Go paths are added by T018. It runs only when `lsp.auto_download` is on and at most once a day (`check_due`).
  - A new version is installed beside the running one, and the older one is removed after the new one has started once.
  - Tests with a fake source: one update per day; nothing when downloads are off; the running version is never deleted.

---

## Phase 5: User Story 3 — Coris knows the common servers (P1)

**Goal**: TypeScript/JavaScript, Python, JSON, YAML, HTML/CSS and Go can be installed and run. Node.js
comes from the machine or from Coris's own download.

**Independent Test**: With fake `node`/`npm`/`go` scripts on a test `PATH` and a local Node.js
tarball, each language's Install lays out its folder, and the server starts with the right command
line.

- [X] T015 [P] [US3] Node.js runtime in `crates/coris_lsp/src/install/node.rs` (R3; `contracts/install.md`, Verification). Add `tar` to `crates/coris_lsp/Cargo.toml` here (T002). Tests first, then code:
  - `find(env, data_dir)` returns the machine's `node` 20 or newer with an `npm` beside it or on `PATH`; otherwise Coris's own Node.js (data-model.md `Runtime`).
  - The pinned Node.js 22.x LTS version, with SHA-256 digests per target copied from the release's `SHASUMS256.txt` when the task is done.
  - `install(data, release)` downloads with `coris_workspace::updates::asset`, checks the digest, and unpacks `.tar.gz` with `tar` and `flate2` into the staging folder, then `finish`.
  - Tests:
    - `node` v18 is refused and v20 accepted (fake script);
    - a missing `npm` falls back to Coris's Node.js;
    - a bad digest leaves nothing;
    - an archive entry with `..` or an absolute path is refused;
    - a local tarball built in the test unpacks and is found afterwards.
- [X] T016 [P] [US3] npm packages in `crates/coris_lsp/src/install/npm.rs` (R2, R9; `contracts/install.md`, Commands run). Tests first, then code:
  - `install(runtime, staging, packages)` runs exactly the `npm install` command line of the contract, with the staging folder as working directory and the login environment.
  - `latest(runtime, pkg)` runs `npm view <pkg> version`.
  - `bin_script(prefix, pkg, bin)` reads the bin path from the package's `package.json`.
  - Tests with a fake `npm` script that records its arguments and working directory and writes a `node_modules` layout:
    - the arguments include `--ignore-scripts`;
    - the working directory is never a workspace folder;
    - a failing `npm` gives its stderr as the reason.
- [X] T017 [P] [US3] Go in `crates/coris_lsp/src/install/go.rs` (R2). Tests first, then code:
  - `find_go(env)` runs `go version`.
  - `install(staging, version)` runs `go install golang.org/x/tools/gopls@<version>` with `GOBIN=<staging>` in the staging folder.
  - `latest()` runs `go list -m -json …@latest`.
  - Tests with a fake `go` script: arguments, `GOBIN` and working directory; a missing `go` gives `Presence::NeedsGo` (data-model.md `Presence`).
- [X] T018 [US3] Wire the npm and Go sources into `crates/coris_lsp/src/installer.rs`, `crates/coris_lsp/src/registry.rs` and `crates/coris_lsp/src/install.rs`:
  - `Installer` with the `Real` source dispatches on `Package::source()`. An npm package installs Coris's Node.js first when `node::find` finds none, and its progress reports the runtime download (`InstallState.step`, data-model.md).
  - Presence checks per source: `NoBuild` when no target matches, `NeedsGo`, and `Missing { runtime_missing }`.
  - `transport` starts npm servers as `node <script> --stdio`, and passes `initializationOptions.tsserver.path` for typescript-language-server (R9). It starts gopls from its folder.
  - `update_later` handles the npm and Go sources (T014).
  - Tests with fake tools from end to end: an install, then the registry's `transport` command line, for each of TypeScript, Pyright, JSON, YAML, HTML, CSS and Go.
  - JSON, HTML and CSS share one package folder: installing one makes the others found.
- [X] T019 [US3] Go and the runtime in the UI, in `crates/coris_ui/src/lsp.rs`:
  - The "Go language support needs Go…" toast, with no action (US3 scenario 4).
  - The progress detail line "Downloading Node.js · x of y MB", then "Installing packages…" (`contracts/ui.md`).
  - A file with no known server shows no offer (US3 scenario 3).
  - Window tests for each of these.

---

## Phase 6: User Story 4 — See and remove installed servers (P3)

**Goal**: Settings › Language servers lists what is installed, with its version, size and origin, and
can uninstall it or turn it off everywhere.

**Independent Test**: After a fake install, the Installed card shows the package. Uninstall removes
the folder, and opening a matching file offers it again.

- [X] T020 [P] [US4] Inventory in `crates/coris_lsp/src/install.rs` (R10). Tests first, then code:
  - `inventory(data, settings, env)` returns one row per package that is found (data-model.md `Installed.package`, `.version`, `.size_bytes`, `.origin`, `.path`).
  - The origin is `Coris`, `Path` or `Setting`, and the size is summed over the version folder.
  - `uninstall` also deletes Coris's Node.js when no npm package is left.
  - Tests: the size of a known tree; each origin; Node.js is kept while one npm package remains.
- [X] T021 [US4] The Installed card in `crates/coris_ui/src/lsp_settings_view.rs`, following `contracts/ui.md` (Settings › Language servers):
  - The inventory is computed on a thread.
  - **Uninstall** calls `Installer::uninstall`; the servers stop in every window through `Removed`.
  - **Turn off** / **Turn on** everywhere writes `lsp.servers.<name>.enabled` in the user's settings.
  - Window tests: the rows, Uninstall then the offer coming back, and turning a server off stopping its offers (US4 scenarios 1–3).

---

## Phase 7: Polish & cross-cutting

- [X] T022 [P] Visual check in `crates/coris_ui/src/visual.rs` and `crates/coris_ui/examples/shot.rs`:
  - Add `shot` views `lsp-offer=<file>`, which shows the offer with a fake installer, and `lsp-installed`, which shows Settings with the Installed card.
  - Compare them with the toasts of `Notifications.dc.html` and the page of `Settings.dc.html` @ `7c0beff`. Record any differences in the spec's Design reference.
  - Draft the request for an offer screen to `../shoal-design`, as `docs/DESIGN-SYNC.md` describes.
- [X] T023 [P] Update `docs/ARCHITECTURE.md`:
  - The Language servers section: catalogue and sources, the shared installer, the offer, and no download without Install.
  - The dependency table: `tar` in `coris_lsp::install::node`.
  - The `coris_lsp` modules in the crate table, and the M2 row mentioning `053`.
- [X] T024 [P] Add one line in `specs/019-lsp/spec.md` (Clarifications) saying that FR-022's automatic download is replaced by `053` FR-004.
- [X] T025 Finish:
  - Run the quality gates: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`.
  - Walk `quickstart.md` by hand on macOS and Linux, with a real network.
  - Set the spec's status.
  *Accepted as done by the user on 2026-12-25, without a recorded check*

---

## Dependencies

- Phase 1 comes before Phase 2. Phase 2 (T003–T006) comes before every story.
- In Phase 2, T003 and T004 can run in parallel. T005 needs T003, and T006 needs T004 and T005.
- **US1** (T007–T012) needs Phase 2. It is the MVP and works with the GitHub packages only.
- **US2** (T013–T014) needs US1's UI flow (T009–T010).
- **US3** (T015–T019) needs Phase 2 and T014 for its update hooks. T015, T016 and T017 can run in parallel; T018 needs all three, and T019 needs T018 and T010.
- **US4** (T020–T021) needs Phase 2 and T009.
- Polish comes after the stories it covers. T025 comes last.

## Parallel examples

- Phase 2: T003 (`defs.rs`) ‖ T004 (`install.rs`, `install/github.rs`).
- US1: T007 (`offer.rs`) ‖ T008 (`toast.rs`), then T009 → T010 → T011 → T012.
- US3: T015 (`install/node.rs`) ‖ T016 (`install/npm.rs`) ‖ T017 (`install/go.rs`), then T018 → T019.
- Polish: T022 ‖ T023 ‖ T024.

## Implementation strategy

1. **MVP**: Phases 1–3. The offer, Install, Start for <folder> and the menu rows, for rust-analyzer
   and taplo. FR-004 holds from here on, so `019`'s silent download is gone.
2. **US2**: shared across windows, plus updates.
3. **US3**: the new languages, which are the reason for the request. They ship with US2 in the same
   branch.
4. **US4**: housekeeping.
5. **Polish**, gates and the walk by hand.
