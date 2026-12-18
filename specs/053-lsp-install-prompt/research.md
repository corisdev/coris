# Research: Offer a language server when a file needs one

Each entry: **Decision**, **Rationale**, **Alternatives considered**. Builds on `specs/019-lsp/research.md`
(R5 server definitions, R7 install), which this feature extends rather than repeats.

## R1 The catalogue: packages, not servers

**Decision**: `coris_lsp::defs::BuiltIn` (rust-analyzer, taplo) becomes the catalogue of known servers,
and a new `Package` names what is installed. Most servers have their own package. The exception is
`vscode-langservers-extracted`, whose one install provides three servers: JSON, HTML and CSS. The
catalogue is a `const` table in `defs.rs`. Each entry holds:

- the server name, as the settings name it (`lsp.servers.<name>`);
- the language label;
- the file extensions and file names;
- the package;
- the `languageId`;
- the default arguments.

The offer, the install, the inventory and Uninstall all work per package. The settings switches, the
plans and the started processes stay per server, as in `019`.

**Rationale**: The spec's list (User Story 3) has seven languages but only six things to install.
Offering, installing or uninstalling HTML separately from CSS would download the same package twice,
or remove a package another server still uses.

**Alternatives considered**:

- One package per server, duplicating vscode-langservers. This is wasteful and two copies would
  drift apart.
- A data file such as Zed's extension manifests. It is a second format for six entries
  (constitution VI).

## R2 How each package is installed

**Decision**: Each package has one of three sources.

| Source | Packages | Install | Verified by |
|---|---|---|---|
| GitHub release, `.gz` | rust-analyzer, taplo | as `019` (`install::install`) | GitHub's published `sha256` digest; for taplo, the digests Coris ships |
| npm | typescript-language-server + typescript, pyright, vscode-langservers-extracted, yaml-language-server | `npm install --prefix <staging> --ignore-scripts --no-audit --no-fund --no-package-lock --omit=dev <pkg>@<version>…`; working directory: the staging folder | npm checks each tarball against the registry's `dist.integrity` (sha512) |
| Go module | gopls | `go install golang.org/x/tools/gopls@<version>` with `GOBIN=<staging>`; working directory: the staging folder | Go's checksum database (`sum.golang.org`) |

Versions come from the source's "latest" at install time:

- GitHub: `releases/latest`.
- npm: `npm view <pkg> version`.
- Go: `go list -m -json golang.org/x/tools/gopls@latest`.

The versions are written in the install's `installed.json` (data-model.md).

**Rationale**:

- These are the official channels of each project. Zed and Athas fetch the same packages the same
  way.
- `--ignore-scripts` keeps npm from running any package's install script. None of these packages
  needs one.
- Running in the staging folder, never in a workspace folder, means no project's `.npmrc`, `go.mod`
  or `toolchain` line affects the install (constitution III).

**Alternatives considered**:

- Bundling the servers inside Coris: hundreds of MB, and they would go stale.
- Downloading npm tarballs ourselves: that means resolving dependency trees, which is npm's job.
- System package managers: out of scope (spec, "Not part of this feature").

## R3 The Node.js runtime

**Decision**: Coris looks for Node.js in two places.

1. A `node` on the login `PATH`, version 20 or newer, with an `npm` next to it or on `PATH`. If it is
   found, it is used both to install and to run the servers.
2. Otherwise, Coris's own Node.js: a pinned 22.x LTS version from `nodejs.org/dist`. It is the
   `.tar.gz` for `darwin`/`linux` on `x64`/`arm64`, checked against SHA-256 digests that Coris ships
   (copied from that release's `SHASUMS256.txt`, as `019` does for taplo).

Coris's Node is unpacked with the `tar` crate (new, pinned, used only in `coris_lsp::install`) over
`flate2`. It goes to `<data>/lsp/runtimes/node/<version>/`. npm is then run as
`<node> <node>/lib/node_modules/npm/bin/npm-cli.js …`, so no shebang or `PATH` lookup is involved.

The runtime is re-checked at every server start. A machine Node that later disappears makes the
server "not installed" again, and the offer brings back Install. That Install downloads only the
runtime.

**Rationale**:

- User Story 3, scenario 2: use the machine's runtime when it is supported; otherwise download one
  for the whole machine.
- Pinning Node with shipped digests avoids trusting a checksum file fetched from the same server as
  the download.
- The `tar` crate refuses entries that escape the target folder. A `tar` command differs between
  GNU and BSD and is a weaker guarantee.

**Alternatives considered**:

- Always downloading Node: it ignores a working runtime the user already has (spec).
- `.tar.xz`: it needs an xz decoder dependency. `.tar.gz` is published for every target listed.
- Using the `tar` command line: rejected above.

## R4 One install per machine, shared by windows

**Decision**: A new `coris_lsp::installer::Installer` is shared by the whole process. The UI keeps one
in a GPUI `Global`, and each window's `LspModel` subscribes to it. The installer:

- runs at most one install per package, on a thread (FR-008). A second `install(package)` while one
  is running only joins it.
- installs into `<data>/lsp/<package>/<version>.part/`, writes `installed.json` last, then renames
  the folder to `<version>/`. Only a renamed folder counts as installed, so nothing incomplete is
  ever run (spec US1 scenario 5).
- removes leftover `*.part` folders when it is created (spec: Coris quits during an install).
- sends `InstallEvent`s (progress, done, failed, removed) to every subscriber. Each window's
  `Registry` then starts the servers of its folders that are on and were waiting for that package
  (spec US2 scenario 5).
- keeps a `Presence` per package: found, not installed, no build, needs Go. It is filled by a check
  on a thread and invalidated by its own installs and uninstalls.

**Rationale**: Windows share the process, so one installer gives FR-008 and US2 scenario 5 without a
lock file. Because the rename is atomic, a second Coris process that installs the same package at the
same moment only makes one rename fail. That failure counts as success when the target already
exists.

**Alternatives considered**:

- An installer per window: two windows would download the same package twice.
- A lock file: two processes at the same moment are rare, and the atomic rename already keeps the
  result correct.

## R5 No download without Install (FR-004)

**Decision**: `Registry` no longer downloads anything. When a catalogue server's program cannot be
found, its slot goes to the new `ServerState::NotInstalled` instead of `Downloading`; `Downloading`
is removed. Install progress lives in the installer, not in a slot. The `Fetch` helper and the
`download` function of `registry.rs` move into the installer, which reports progress per package.
The background update after a start stays automatic (spec US2 scenario 4), and is extended to npm and
Go packages (R8).

**Rationale**: FR-004 and SC-003. A slot can wait for an install that another window or folder
started. That only works if the slot does not own the download.

**Alternatives considered**: keeping `019`'s silent download for rust-analyzer and taplo. Rejected:
the spec replaces it (FR-004).

## R6 Deciding the offer

**Decision**: A pure function, `coris_lsp::offer::offer_for(path, defs, settings, presence, closed,
installing) -> Offer`, decides what to show. It is unit-tested. `Offer` is one of:

- `None`;
- `Install { package, language }`;
- `NeedsGo`;
- `NoBuild`.

There is no offer when:

- `lsp.auto_download` is false;
- the file's server is turned off for every folder (`lsp.servers.<n>.enabled: false` with no folder
  switch of its own; see the note below);
- a declared server serves the file;
- the server has a `path` set;
- the package is found, being installed, or its offer was closed this run.

The UI calls it when a document opens. If the package's presence is not known yet, the UI asks the
installer to check it on a thread and calls `offer_for` again when the answer arrives. Opening a file
never waits (FR-009, SC-004). The closed offers are a set of packages kept in the UI's `Global` next
to the installer. They are forgotten when Coris quits.

Note: "turned off for every folder" reads only the server's user setting, not whether a folder turned
it on. A folder's own switch decides where the server runs, not whether Coris suggests it.

**Rationale**:

- Keeping the logic in a core crate keeps the view thin and testable (constitution I, II).
- Presence checks can spawn `--version` (up to 5 s, per `019` R7). They must never block the open.

**Alternatives considered**: checking presence on the main thread with a cache. The first check could
still take seconds.

## R7 The notification

**Decision**: The offer is a toast from `toast.rs`, as `Notifications.dc.html` shows them, until the
design has its own screen. `toast.rs` gains:

- **Keyed toasts**: `Toast::key(...)`. A toast with a key replaces the one with the same key in
  place, keeping its position. This is how "Install" turns into "Installing…", then into "installed"
  or the error with Retry.
- **`Toast::stay()`**: no countdown. Used for the offer and while installing.
- **`Toast::life(Duration)`**: "<Language> installed" leaves after 3 seconds (spec US1 scenario 3).

| State | Text | Action | Leaves |
|---|---|---|---|
| Offer | "TypeScript language support is not installed. Install it to get errors, hover and completion?" | Install | when closed (×) |
| Go missing | "Go language support needs Go. Install Go, then reopen the file." | none | when closed |
| Installing | "Installing TypeScript…" with a detail line ("Downloading Node.js · 12 of 30 MB", "Installing packages…") | none | when done |
| Installed, folder on or no folder | "TypeScript installed" | none | after 3 s |
| Installed, folder off | "TypeScript installed" | Start for <folder> | when closed |
| Failed | "Couldn't install TypeScript" with the reason as detail | Retry | when closed |

Closing the toast while it offers Install adds the package to the closed offers. Closing it while it
installs does not stop the install (US2 scenario 6). "Start for <folder>" runs `set_lsp_enabled`
(`019`), so a folder that is not trusted still gets `019`'s warning dialog.

**Rationale**: The toast already has one action, a close button and a stack that stays visible over
dialogs. One action covers every state above. In-place replacement is the only missing behaviour, and
the offer is its first use.

**Alternatives considered**:

- A window banner: the design keeps one per place, and it is meant for a state that lasts, such as
  an update ready to install.
- A dialog: the offer is a suggestion (Clarifications 2026-12-18) and must not block.

## R8 Updates

**Decision**: These checks run as in `019` (`check_due`, `mark_checked`, `remove_older`): at most
once a day, after a downloaded copy starts, on a thread, without asking.

| Source | Update check |
|---|---|
| GitHub (rust-analyzer) | unchanged |
| npm | `npm view <pkg> version` for the main package; installs a new version folder if it differs |
| Go | `go list -m -json …@latest`; installs if newer |
| taplo, Node.js | pinned; they change only with Coris |

**Rationale**: Spec US2 scenario 4, using `019`'s mechanism.

**Alternatives considered**: no updates for npm and Go packages. Rejected: the spec asks for them.

## R9 Starting npm and Go servers

**Decision**: An npm server runs as `<node> <prefix>/node_modules/<pkg>/<bin script> --stdio`. The
bin script is read from the package's `package.json` `bin` field at start, so the server does not
depend on the `node_modules/.bin` links or on shebangs.

typescript-language-server gets `initializationOptions.tsserver.path` pointing at the `typescript`
installed beside it. Without it, the server only finds a TypeScript that the project itself
installed.

gopls runs as `<data>/lsp/gopls/<version>/gopls`.

The `Program::BuiltIn` arm of `transport` resolves `(program, args)` per source.

**Rationale**: It is explicit and works the same on every platform. It also avoids `.cmd` shims on
Windows (constitution: do not make Windows harder).

**Alternatives considered**: running `node_modules/.bin/<name>`. These are symlinks or shims; they
depend on `PATH` holding `node`, and on Windows they are `.cmd` files.

## R10 What is installed (US4)

**Decision**: `install::inventory(data_dir) -> Vec<Installed>` lists, for each package:

- its version;
- its size on disk;
- whether Coris installed it or found it (on `PATH`, or set in settings).

The size is the sum of the files of the version folder and is computed on a thread.

`installer.uninstall(package)` works in three steps:

1. Sends `Removed`, so that each window stops that package's servers and marks them `NotInstalled`.
2. Deletes `<data>/lsp/<package>/`.
3. Deletes Coris's Node.js when no installed npm package is left.

**Rationale**: FR-010 and US4.

**Alternatives considered**: recording sizes at install time. Updates and manual changes would make
them wrong.

## R11 What leaves the machine

**Decision**: The only network traffic is the install and update requests to:

- GitHub;
- `nodejs.org`;
- the npm registry that the user's npm configuration names;
- Go's module proxy and checksum database, as the user's Go configuration names them.

Nothing about the workspace is sent. Commands run with the login environment (`019` R7) in the
staging folder.

npm and Go read the user's own configuration (proxy, mirror, registry token). As with git's
credential helpers, any authentication is the tool's own: Coris reads, stores and logs none of it
(constitution IV).

**Rationale**: Corporate mirrors and proxies must keep working, and Coris must not handle credentials.

**Alternatives considered**: forcing the public registries with an empty npm config. It breaks users
behind a mirror and gains no privacy.

## R12 Zed and Athas

**Decision**: The plan follows each tool where it fits Coris's constraints.

- **Athas** (as described in the spec): the offer, its texts and its states, closing for the
  session, and one install per machine.
- **Zed**: npm through a Node.js runtime that Zed manages, using the system Node when it is recent
  enough; gopls through `go install`; and `tsserver.path` for typescript-language-server.

Coris departs from both in four ways:

- it keeps the per-folder switch (`019`);
- it requires a press of Install, where Zed installs automatically;
- it adds `--ignore-scripts`;
- it ships the digests of a pinned Node.js.

**Rationale**: The spec asks for the behaviour of Athas, and the mechanics follow Zed.
