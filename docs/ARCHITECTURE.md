# Architecture

Coris is an agent development environment (ADE): a desktop app for running and
supervising AI coding agents (Claude Code, Codex and others) across the
folders of a workspace, with the tools a person needs to review what the
agents do: a file explorer, a code editor with per-project language servers,
source control and a commit graph.

Rules that every change must keep are in
[`.specify/memory/constitution.md`](../.specify/memory/constitution.md).

## Crates

Logic and UI are separate. Core crates hold the logic and do not depend on
GPUI, so they are tested without a window. `coris_ui` holds thin views over them.

```
coris ──► coris_ui ──► (core crates, as panels are built)
                        coris_workspace ──► coris_settings
                        coris_lsp ───────► coris_settings
                        coris_project
                        coris_git
                        coris_terminal
                        coris_agent
```

| Crate | Responsibility | GPUI |
|---|---|---|
| `coris` | Binary. Starts the app. | yes |
| `coris_ui` | App shell, dock, and every panel. Split per panel once it grows. | yes |
| `coris_settings` | Settings schema and the three layers: user, workspace, project. | no |
| `coris_workspace` | Multi-folder workspace, the `.coris-workspace` file, session state. | no |
| `coris_project` | One folder: file tree, file watching, ignore rules, file contents. | no |
| `coris_lsp` | Language server processes, keyed by `(project root, server)`. | no |
| `coris_git` | Status, diff, stage, commit, branches, commit-graph layout. | no |
| `coris_terminal` | PTY and terminal emulation. | no |
| `coris_agent` | Agent registry, ACP sessions, permission decisions, worktrees. | no |

## Dependencies

Only dependencies in use are in `Cargo.toml`. The rest of this table is the
intended choice for each area, with the version current on 2026-12-11; each is
added by the milestone that first uses it.

| Area | Crate | Status |
|---|---|---|
| UI | `gpui-kit` 0.13 (pins and re-exports GPUI, `gpui-base`, `gpui-component`) | in use |
| Settings, files | `serde`, `toml`, `serde_json` (with `preserve_order`); `toml_edit` 0.25 to change one key and keep comments | in use |
| UI tests | `gpui-kit` feature `test-support`, development only: headless windows for layout and interaction tests in `coris_ui` | in use |
| File tree | `notify` 9 (non-recursive watches on the directories shown), `ignore` 0.4 (gitignore matching) | in use |
| Session state | `rusqlite` 0.44 with `bundled`: recent workspaces, layout and trusted folders | in use |
| UI channel | `futures` 0.3: the watcher's events reach the window through an unbounded channel | in use |
| Text buffer | the `gpui-component` editor's own rope | M2 |
| LSP | `lsp-types` 0.97 (the version `gpui-component` uses), own stdio client | M2 |
| Terminal | `portable-pty` 0.9 (PTY and child process), `alacritty_terminal` 0.26 (emulation only, no GPUI), `sysinfo` 0.31 (foreground program name), `nix` 0.28 (the account's login shell) | in use |
| Git | `git2` 0.21 with `vendored-libgit2` and no default features (no network or TLS in-process) for reads; the `git` CLI for writes (stage, commit, discard; hooks run as in a terminal) and for fetch, pull, push | in use |
| Git tests | `tempfile` 3, development only: temporary repositories for `coris_git`'s integration tests | in use |
| Agents | `agent-client-protocol` 5 | M6 |

`gpui-kit` needs a recent stable Rust; the toolchain is pinned in
`rust-toolchain.toml`.

## Design

### Workspace

One window shows one workspace: an ordered list of folders (projects), as in a
VS Code multi-root workspace. It is saved as a `*.coris-workspace` JSON file:

```json
{ "folders": [{ "path": "api" }, { "path": "/srv/web", "name": "Web" }], "settings": {} }
```

Recent workspaces and per-workspace layout (open tabs, expanded entries, split) are stored
in SQLite in the user data directory, not in the workspace file, so the file
can be committed and shared. Trusted folders are kept there too and never in a
settings layer, so a repository or a copied dotfile cannot declare a folder
trusted.

### Settings

Three layers, the later overriding the earlier per key:

1. user: `~/.config/coris/settings.toml`
2. workspace: the `settings` key of the workspace file
3. project: `<project>/.coris/settings.toml`

### Language servers, per project

```toml
[lsp]
enabled = true                 # master switch for this project

[lsp.servers.rust-analyzer]
enabled = false                # switch off one server
```

`coris_lsp` keys servers by `(project root, server name)`. When settings change
it starts and stops servers immediately. The status bar shows the state and
offers the switch. The master switch defaults to off, because a language
server runs code chosen by the repository.

### Source control

One section per repository in the workspace: staged, unstaged and untracked
changes; stage and unstage by file and by hunk; diff view (Unified and Split,
read with `git2`, hunks applied with `git apply`); commit; branch switch and
create (a refused switch offers Stash & Switch, Migrate Changes, Force Switch);
fetch, pull, push; stash, with an optional message asked in the picker's
field as VS Code's quick input does.
The Changes tab has no Repositories section (`024`): branches switch in the
branch picker, stashes and tags live in the Git Graph, and remotes move to
Settings → Git (`026`).

### Commit graph

`coris_git` walks commits in topological order and assigns each a lane. This is
a pure function with unit tests. The UI draws rows in a virtualized list and
loads history in pages, so large repositories stay responsive. Selecting a
commit shows its details and its changes against the first parent (the diff
view of `021`, read-only); the action bar offers checkout, cherry-pick, revert
and branch. The commit menu also adds a tag, merges a commit into the current
branch (a conflict is aborted, so the repository is unchanged) and resets the
current branch in soft, mixed or hard mode (`023`). The toolbar fetches every
remote and finds commits by message, author or hash among the loaded rows.
Stashes are rows right above their base, on a grey lane with a hollow dot;
their index and untracked commits never become rows. Tags carry a tag icon.
The toolbar's Repo, Branches, Stashes and Tags lists filter as you type and
jump to an entry's commit, loading pages or widening to Show All when needed;
the stash menu applies, pops, drops (after a confirmation) and creates a
branch from a stash (`024`).
The commit menu also opens an Interactive Rebase tab: the commits after the
chosen one, oldest first, each set to pick, reword, edit, squash, fixup or
drop, reordered by keyboard or drag. git runs the rebase without an editor:
Coris writes the todo and the messages into the git directory and uses them as
the sequence editor and `exec` amend lines. A stop shows the commit and why,
with Continue and Abort, and a branch already on a remote is flagged for a
force push with lease (`025`).
The 3-way merge view is a separate spec.

### Agents

- **Registry.** An agent is `{ id, name, acp command, cli command, env }`.
  Claude Code and Codex are built in (`coris_agent::builtin_agents`); users add
  others in settings.
- **ACP sessions.** The agent's ACP adapter runs as a subprocess speaking
  JSON-RPC on stdio. The chat panel streams messages and tool calls, asks the
  user for permission decisions, and shows proposed edits as diffs to accept
  or reject. Several sessions run in parallel, each bound to one project.
- **Terminal.** Any agent's CLI can also run in an embedded terminal, for
  features only its own interface has. This also works when an adapter breaks.
- **Isolation.** A session can run in its own `git worktree`, so parallel
  agents do not overwrite each other's work.
- **Credentials.** Coris stores none. Each agent's CLI handles its own login.

## Milestones

| | Scope | Done when |
|---|---|---|
| M0 | Workspace of crates with their boundaries, empty window, CI, docs | **done** |
| M1 | Multi-folder workspace, Files tab, layered settings, saved layout | a folder opens and its tree can be browsed (**done**) |
| M2 | Editor: tabs, edit, save, highlighting, search, LSP with per-project switch (editor tabs, edit, save, highlighting **done**, `018-editor`; workspace search **done**, `010-search`; LSP open) | completion and diagnostics from rust-analyzer |
| M3 | Terminal: PTY, tabs, agent CLIs (**done**, `020-terminal`) | `claude` runs inside the app |
| M4 | Source control: status, diff, hunk staging, commit, branches, sync (**done**: status, stage, commit, sync on real repositories, `004-git-panel`; diff view, hunk staging, branch switch and create, `021-source-control-review`) | a full commit without leaving the app |
| M5 | Commit graph (**done**, `005-git-graph`: graph, action bar, repository selector and branch filter; 3-way merge split off) | smooth on a repository of 100,000 commits |
| M6 | Agents over ACP: chat, permissions, diff review, parallel sessions, worktrees | Claude Code and Codex run side by side |
| M7 | Command palette, keymap, themes, packaging for macOS and Linux | installable builds |

The terminal comes before ACP because it gives a working agent at the lowest
cost. Each milestone is specified under `specs/` before it is built; M1 is
[`specs/001-app-shell/spec.md`](../specs/001-app-shell/spec.md).

## Risks

- **GPUI and gpui-kit are pre-1.0.** Versions are pinned and upgraded on
  purpose; the core/UI split limits how much an upgrade touches.
- **The `gpui-component` editor is less complete than a mature editor.**
  Accepted, since agents are the focus; reassessed in M2.
- **ACP and its adapters are still moving.** ACP types stay inside
  `coris_agent`; the terminal is the fallback.
