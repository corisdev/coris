# Contract: installing language servers

This document defines what Coris writes to disk, which commands it runs, and what it fetches over the
network when it installs a language server. It extends `specs/019-lsp/research.md` R7, and its
rules replace `019`'s automatic download (spec FR-004).

## Data folder layout

`<data>` is `coris_workspace::paths::user_data_dir()`. Everything installed lives under `<data>/lsp/`;
nothing is ever written to a workspace or folder (FR-007).

```text
<data>/lsp/
├── rust-analyzer/<version>/rust-analyzer              GitHub .gz, as 019
├── taplo/<version>/taplo                              GitHub .gz, pinned, as 019
├── typescript/<version>/node_modules/…                npm prefix
├── pyright/<version>/node_modules/…
├── vscode-langservers/<version>/node_modules/…
├── yaml/<version>/node_modules/…
├── gopls/<version>/gopls                              GOBIN
├── runtimes/node/<version>/{bin,lib}/…                only when the machine has no usable Node.js
└── <package>/checked                                  time of the last update check, as 019
```

Every version folder also holds an `installed.json` (data-model.md).

The rules for these folders:

- **Staging**: a version is installed into `<version>.part/`. `installed.json` is written last, and
  the folder is then renamed to `<version>/`.
- **Clean start**: when Coris starts, any `*.part` folder is removed.
- **Picking a version**: the newest version folder that has an `installed.json` is used. An older
  one is removed after the newer one has started once (`019`'s `remove_older`).
- **rust-analyzer and taplo**: `019` installed them without an `installed.json`. A folder of theirs
  that has the program and no record still counts as installed, so `019` users do not download
  them again.

## Commands run

Every command runs with the login environment (`019` R7). Its working directory is the staging folder,
never a workspace folder. Coris writes its output to the log of the server that asked for it, and does
not otherwise interpret it.

| When | Command |
|---|---|
| Find Node.js | `node --version` (must be `v20` or newer) on the login `PATH`; then `npm` beside it or on `PATH` |
| Install an npm package | `<npm> install --prefix <staging> --ignore-scripts --no-audit --no-fund --no-package-lock --omit=dev <pkg>@<version>…`, where `<npm>` is `npm`, or `<node> <runtime>/lib/node_modules/npm/bin/npm-cli.js` with Coris's Node.js |
| Latest npm version | `<npm> view <pkg> version` |
| Find Go | `go version` on the login `PATH` |
| Install gopls | `go install golang.org/x/tools/gopls@<version>` with `GOBIN=<staging>` |
| Latest gopls | `go list -m -json golang.org/x/tools/gopls@latest` |

No install script of any npm package runs (`--ignore-scripts`). No command is run before the user
presses Install or Retry (FR-004). The exceptions are the daily update checks of a package that is
already installed, and the `--version` checks.

## Verification

| What | How |
|---|---|
| rust-analyzer | GitHub release asset `digest` (`sha256:`), as `019` |
| taplo | SHA-256 digests shipped in Coris, as `019` |
| Node.js | SHA-256 digests shipped in Coris for the pinned version: `darwin-arm64`, `darwin-x64`, `linux-arm64`, `linux-x64` `.tar.gz` |
| npm packages | npm's own check against the registry's `dist.integrity` |
| gopls | Go's checksum database |

A download that fails verification is deleted and never run (spec US1 scenario 5). Unpacking refuses
any archive entry that would land outside the staging folder.

## Network

Coris connects only to these hosts:

- `api.github.com` and `github.com` (`019`);
- `nodejs.org`;
- the npm registry named in the user's npm configuration;
- the Go proxy and checksum database named in the user's Go configuration.

Nothing about the workspace is sent. Coris reads, stores and logs no credentials; any authentication
npm or Go perform is their own (constitution IV).

## Starting an installed server

| Source | Program and arguments |
|---|---|
| GitHub `.gz` | `<data>/lsp/<package>/<version>/<program>` plus the default arguments, as `019` |
| npm | `<node> <prefix>/node_modules/<pkg>/<bin from package.json> --stdio`. Node.js is found again at every start (machine first, then Coris's). For typescript-language-server, `initializationOptions.tsserver.path` is `<prefix>/node_modules/typescript/lib` |
| Go | `<data>/lsp/gopls/<version>/gopls` |

A program set in `lsp.servers.<name>.path`, or one found on `PATH` that answers `--version`, wins over
an installed copy, as in `019`.

## Settings

There are no new keys. The keys of `specs/019-lsp/contracts/settings.md` affect offers as follows:

- `lsp.auto_download: false`: no offer and no update check.
- `lsp.servers.<name>.enabled: false`: no offer for that server.
- `lsp.servers.<name>.path`: no offer for that server; the path is used.
- `lsp.servers.<name>.command` (a declared server) for the same files: no offer; the declared server
  answers.
