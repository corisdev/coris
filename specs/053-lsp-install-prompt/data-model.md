# Data model: Offer a language server when a file needs one

Types live in `coris_lsp`; none of them exposes an `lsp_types` type (constitution V). Extends the
entities of `specs/019-lsp/data-model.md`. `ServerDef`, `FolderPlan` and `ServerKey` are unchanged
unless noted here.

## Package (`defs.rs`)

Something Coris can install. Each package is installed once per machine.

| Package | Source | Servers it provides | Needs |
|---|---|---|---|
| `RustAnalyzer` | GitHub `.gz` | rust-analyzer | — |
| `Taplo` | GitHub `.gz` (pinned) | taplo | — |
| `TypeScript` | npm: `typescript-language-server`, `typescript` | typescript-language-server | Node.js |
| `Pyright` | npm: `pyright` | pyright | Node.js |
| `VscodeLangservers` | npm: `vscode-langservers-extracted` | vscode-json-language-server, vscode-html-language-server, vscode-css-language-server | Node.js |
| `Yaml` | npm: `yaml-language-server` | yaml-language-server | Node.js |
| `Gopls` | Go module `golang.org/x/tools/gopls` | gopls | Go toolchain |

Methods:

- `name()` gives the folder name under `<data>/lsp/`.
- `label()` gives the language named in the offer.
- `source()` gives the source, and `runtime()` gives the runtime the package needs, if any.

## BuiltIn (`defs.rs`, extended)

Becomes the catalogue of known servers: `019`'s two entries plus seven new ones. Each entry adds a
`package()`. Its other fields are filled from one `const` table: name, language label, `languageId`,
extensions, file names and default arguments.

| Server (settings name) | Language | Extensions / file names | Default args |
|---|---|---|---|
| typescript-language-server | TypeScript | `ts tsx mts cts js jsx mjs cjs` | `--stdio` |
| gopls | Go | `go`; `go.mod`, `go.work` | — |
| pyright | Python | `py pyi` | `--stdio` (bin `pyright-langserver`) |
| vscode-json-language-server | JSON | `json jsonc` | `--stdio` |
| yaml-language-server | YAML | `yaml yml` | `--stdio` |
| vscode-html-language-server | HTML | `html htm` | `--stdio` |
| vscode-css-language-server | CSS | `css scss less` | `--stdio` |

Validation: no two catalogue servers share an extension. A server the user declares for an extension
still answers first, and suppresses the offer (spec Edge Cases).

## Runtime (`install/node.rs`)

`Node`, the only runtime. It is either the machine's (`node` 20 or newer on the login `PATH`, with
`npm`) or Coris's own (`<data>/lsp/runtimes/node/<version>/`, pinned version, shipped digests per
target). `node::find(env, data_dir) -> Option<NodeRuntime { node, npm_cli, owned }>`.

## Presence (`installer.rs`)

What Coris knows about a package on this machine:

- `Found { program, version: Option<String>, origin: Origin }`. `Origin` is one of `Coris`, `Path`
  or `Setting`.
- `Missing { runtime_missing: bool }`. `runtime_missing` is true when the package is installed but no
  Node.js was found, so Install downloads only the runtime.
- `NoBuild`: no release for this OS and architecture.
- `NeedsGo`: no `go` on the login `PATH`.

Unknown until checked. A check runs on a thread and is invalidated by an install or uninstall of the
same package.

## InstallState and InstallEvent (`installer.rs`)

States of one package's install:

```text
Idle ──install()──▶ Running { step, done, total }
       ├──▶ Done { version }    (Presence := Found)
       └──▶ Failed { reason }  ──install() (Retry)──▶ Running
```

- `step` is `DownloadingRuntime`, `Downloading` or `InstallingPackages`.
- `done` and `total` are bytes, when they are known.

`InstallEvent`, sent to every subscriber (one per window):

- `Progress(Package, InstallState)`
- `Installed(Package)`
- `Failed(Package, String)`
- `Removed(Package)`
- `Checked(Package, Presence)`

Rule: at most one `Running` per package in the process (FR-008).

## Installed (`install.rs`, extended)

One row of the inventory (US4). Fields: `package`, `version`, `size_bytes`, `origin`, and `path`.

The install record `<data>/lsp/<package>/<version>/installed.json` holds:

```json
{ "package": "typescript", "version": "4.3.4", "packages": { "typescript": "5.9.3" }, "runtime": "machine" }
```

It is written last, before the `.part` folder is renamed. A version folder without it is not
installed.

## ServerState (`lib.rs`, changed)

- `Downloading { done, total }` is removed. Install progress belongs to the installer.
- `NotInstalled` is added. The folder is on and the server is allowed, but no program was found. The
  status bar menu and Settings show the package's `Presence` and install state for it.

## Offer (`offer.rs`)

The result of `offer_for(path, defs, settings, presence, closed, installing)`:

- `None`
- `Check(package)`: presence is not known yet; the UI asks the installer to check, then asks again
- `Install { package, language }`
- `NeedsGo`
- `NoBuild`

Rules, in order:

1. `None` when `lsp.auto_download` is false.
2. `None` when a declared server serves the file.
3. `None` when no catalogue server serves the file.
4. `None` when the server is turned off for every folder (`lsp.servers.<n>.enabled == false`).
5. `None` when the server has `lsp.servers.<n>.path` set.
6. `None` when the package is `Found`, is installing, or is in `closed`.
7. Otherwise, by `Presence`: unknown gives `Check`, `Missing` gives `Install`, `NeedsGo` gives `NeedsGo`, and `NoBuild`
   gives `NoBuild`.

`NoBuild` is not shown as a toast. Only the status bar menu row says it (spec Edge Cases).

## Closed offers (UI `Global`)

A `BTreeSet<Package>` of the offers the user closed this run. Each window reads it; nothing writes it
to disk.
