# Research: Git settings page

Decisions for `026-settings-git`, planned on 2026-12-13 against design `26e4c8c`. Between `26e4c8c` and `8ccec54` only the window chrome of `SettingsGit`, `Settings` and `SourceControl` changed (title bar, sessions sidebar), not the page or the toolbar gear. Each entry gives the decision, why, and what was rejected.

## R1. Where the per-folder settings live

- **Decision**: the Graph keys go into the existing layers of `007`: `~/.config/coris/settings.json`, the `settings` key of `.coris-workspace`, and `<folder>/.coris/settings.json`. The design's `~/.config/boron/settings.toml`, `.boron-workspace` and `<folder>/.boron/settings.toml` are names left from before the rebrand and from an earlier file format. The spec's "`<folder>/.coris/settings.toml`" is corrected to `.coris/settings.json` in the same change.
- **Rationale**: Coris has one settings format (JSON with comments) and one project folder (`.coris/`). A second file for Git alone would be a second store to read, watch and layer.
- **Alternatives**: a TOML file next to the JSON one. Rejected: two formats for the same layers.

## R2. New settings in the schema

- **Decision**: `coris_settings::Settings` gains `git: GitSettings { graph: GraphSettings }`:

  | Key | Type | Default | Layering |
  |---|---|---|---|
  | `git.graph.branches` | `"all"` \| `"current_and_main"` \| `"current"` | `"all"` | layered |
  | `git.graph.show_stashes` | bool | `true` | layered |
  | `git.graph.show_tags` | bool | `true` | layered |
  | `git.graph.include_reflog_commits` | bool | `false` | layered |
  | `git.graph.first_parent_only` | bool | `false` | layered |

  Nothing is added to `USER_ONLY`: these keys change only what the graph draws, never what runs. Issue linking and pull request creation get no keys in this change (R9).
- **Rationale**: the defaults are what the graph does today (`024` FR-001: stashes and tags on). `resolve_at`, `origin`, `remove` and `file` from `014` already give the dot, "From …" and Reset, so the core needs only the schema.
- **Alternatives**: a `git.graph.issue_linking` key now. Rejected: no control could act on it yet.

## R3. Initial branches

- **Decision**: `GraphOptions::filter` changes from `Option<String>` to `Vec<String>`; empty walks every branch, as `None` did. When the graph opens a repository (`graph_open_repo`), the folder's `git.graph.branches` picks the filter:
  - `all` → empty;
  - `current` → the current branch, or `HEAD` when detached;
  - `current_and_main` → the current branch and `Repository::default_branch()`, once when they are the same, the current branch alone when there is no default branch.

  The walker accepts `HEAD` as well as local and remote branch names. The toolbar's Branches list stays single-select: picking an entry sets the filter to that one name, "Show All" empties it. Its label is "Show All", the single name, or the names joined by ", ". A filter set from the toolbar is not written back to settings.
- **Rationale**: "Current and main" needs two tips, which `Option<String>` cannot hold. A `Vec` is the plain shape of "these branches"; a second optional field would be a special case. The setting is "When the graph opens" (design), so changing it does not reset a filter the user picked in the toolbar.
- **Alternatives**:
  - a multi-select Branches list now. Rejected: the toolbar is `005`/`024`'s; this spec only needs the setting.
  - re-applying the filter on every settings change. Rejected: it would undo the user's toolbar choice.

## R4. Reflog-only commits and first parent

- **Decision**: `GraphOptions` gains `reflog: bool` and `first_parent: bool`.
  - `reflog`: when the filter is empty, the walk also pushes each new id of HEAD's reflog (`git2::Repository::reflog("HEAD")`), so commits no branch or tag reaches (an amended or reset-away commit) appear. With a filter, it adds nothing.
  - `first_parent`: `Revwalk::simplify_first_parent()`, and each row keeps only its first parent, so the lanes draw a straight line. Stash rows are unchanged.
- **Rationale**: both are one call in `git2`; keeping them in the walker gives them tests against temporary repositories (constitution II).
- **Alternatives**: the reflogs of every branch. Rejected: HEAD's reflog already holds every commit the user had checked out, which is what "reflog-only" commits are in practice, and it is one read.

## R5. The graph follows the settings

- **Decision**:
  - The graph reads the settings of the workspace folder that holds the repository: `resolve(Some(folder_root))`.
  - `Shell::apply_settings_change` (the path every write and every hand edit takes) compares the folder's `show_stashes`, `show_tags`, `include_reflog_commits` and `first_parent_only` with the options of the graph on screen, and reloads it when one changed. The selection is kept, as on Refresh.
  - `branches` is read only when a repository opens in the graph (R3).
  - `GraphState::show_stashes`/`show_tags` keep their names and are filled from the settings; the comment "on until that page exists" goes.
- **Rationale**: scenario 2 asks for the reload. Going through `apply_settings_change` means a hand edit of the file behaves the same way.
- **Alternatives**: an observer on the store. Rejected: there is already one path for settings changes.

## R6. The page and its scope

- **Decision**:
  - `SettingsSection` gains `Git`, between `Permissions` and `Appearance`. The navigation reads General, Agents, Permissions, Git, Appearance, Keymap. Spec scenario 1 omits Agents, which exists since `007`; it is corrected. "Language servers" in the design belongs to another spec and is not added.
  - The page uses the scope chips and the `GeneralScope` state of General (`014` R4). The scope is shared by General and Git: the chips at the top of either page show the same selection. The row widgets of `general_view` (`general_row`, `switch_row`, `segmented`, `dropdown_chip`, `scope_row`, `general_section`) are made `pub(crate)` and reused; no new widget layer.
  - The Graph rows write through `write_general`/`reset_general`, so writing, Reset, the dot, "From User"/"From Workspace" and errors behave exactly as on General (FR-002).
  - Initial branches is a chip that opens a three-entry menu (Show All, Current and main, Current only), drawn like the Default agent menu (`014` R7).
- **Rationale**: the design draws the same chip row, the same row anatomy and the same rules. One scope means the gear (R10) leaves General pointing at the same folder too, which is what a user expects from "the scope I'm editing".
- **Alternatives**:
  - a separate `git_scope`. Rejected: two selections that look the same and differ silently.
  - copying the row widgets into a `git_view`. Rejected: duplicated drawing code.

## R7. User details

- **Decision**:
  - **Read** (through `git2`, in `coris_git`): `Repository::identity() -> Identity`, with `name` and `email`, each an `IdentityValue { value: Option<String>, local: bool }`. `local` is true when the value comes from the repository's own config (`ConfigLevel::Local` or `Worktree`); otherwise `value` is what Git would use from the global, XDG or system config.
  - **Write** (through the `git` CLI, FR-001): `set_identity(field, Some(v))` runs `git config user.<field> <v>`; `set_identity(field, None)` runs `git config --unset user.<field>`, and an unset of a missing key (exit 5) is success.
  - **Display**: a local value carries the dot and "Remove"; an inherited one reads "· global" (the design's words) in `subtle`; no value at all reads "Not set".
  - The value is a field. It writes on Enter and on blur when the text changed (`014` R6). Committing blank text is the same as Remove.
- **Rationale**: reads through `git2` and writes through `git`, as CLAUDE.md asks of `coris_git`. The `git` CLI resolves `includeIf` and worktree config exactly as a terminal would.
- **Alternatives**: writing `.git/config` with `git2::Config::set_str`. Rejected by FR-001.

## R8. Remotes

- **Decision**:
  - **Read** (`git2`): `Repository::remotes() -> Vec<RemoteInfo>`, with `name`, `fetch_url`, `push_url: Option<String>` (`None` when `pushurl` is unset, meaning "same as fetch") and `default: bool` (the remote the current branch's upstream is on, else `origin`).
  - **Write** (`git` CLI):
    - `add_remote(name, fetch, push)`: `git remote add <name> <fetch>`, then `git remote set-url --push <name> <push>` when a push URL is given;
    - `edit_remote(old, &RemoteEdit { name, fetch, push })`: `git remote rename` when the name changed, `git remote set-url` when the fetch URL changed, and `git remote set-url --push` or `git config --unset-all remote.<name>.pushurl` when the push URL changed;
    - `remove_remote(name)`: `git remote remove <name>`;
    - `fetch_remote(name)`: `git fetch <name>`;
    - `prune_remote(name)`: `git remote prune <name>`.
  - **Notes** beside the name: "default" for the default remote, "read only" when the push URL is `no_push` (drawn in `warning`), else none.
  - **URLs shown** in the table hide a password: `https://user:secret@host/x` reads `https://user:•••@host/x`. The edit dialog shows the URL as stored, because the user asked to edit it. Coris never logs a URL.
  - **Dialogs** (`dialog.rs`): "Add remote" and "Edit remote" have Name, Fetch URL and Push URL (placeholder "Same as fetch URL"). Name and Fetch URL must not be blank; anything else is left to `git`. The writes run as git panel calls, so an untrusted folder asks first and a refusal opens the git panel's error dialog. Delete uses the existing `Destructive` dialog: "Delete remote <name>?", "Its remote-tracking branches are deleted too. The repository on the server is not touched."
  - Fetch and Prune run in the background; their buttons show a spinner while running, and a failure is a warning notification, as Fetch in the graph (`023`).
  - After any write the page reads the remotes again, and the graph reloads when it shows that repository.
- **Rationale**: this is the remote management `024` FR-003 moved here. Masking keeps a token embedded in a URL off screenshots and screen shares (constitution IV in spirit; nothing is stored or sent).
- **Alternatives**: `git2::Repository::remote_set_url`. Rejected by FR-001.

## R9. Issue linking and pull request creation

- **Decision**: both groups are drawn as the design shows, with the values of the design's defaults (Off, `#(\d+)`, an empty URL, GitHub, the default remote, the default branch), disabled at 0.45 opacity. Their caption carries, in `subtle` at the right, "Not available yet" with the tooltip "Issue linking comes with commit links" and "Pull requests come with the Create pull request action". No keys are added and nothing is written.
- **Rationale**: FR-003 allows it. Wiring issue links touches the graph, the commit details and session summaries, and pull requests need a "Create pull request" action that no spec defines yet. Keys with no reader would be configuration nobody can use (simplicity).
- **Alternatives**: wiring Issue linking now with the pinned `regex`. Rejected: it would grow this spec into three views it does not own.

## R10. The gear in the Git Graph toolbar

- **Decision**: an icon button `graph-settings` at the right end of the toolbar, after Refresh, with the design's gear icon, the tooltip "Repository settings", and 15 px icon in a 26 px button like Find, Fetch and Refresh. It opens Settings at Git with `GeneralScope::Folder(folder_root)` for the folder holding the repository on screen.
- **Rationale**: scenario 4.
- **Alternatives**: none worth recording.

## R11. Per-repository groups at a wider scope and without a repository

- **Decision**:
  - At User or Workspace scope, USER DETAILS, REMOTES, ISSUE LINKING and PULL REQUEST CREATION are locked as in `014` R5: the 12 lock icon and "Pick a folder to edit" in `primary`, which selects the first folder of the workspace. The card is at 0.45 opacity and takes no mouse events. Its contents are those of the first folder that is a repository, as in the design; with none, the cards are empty.
  - At a folder that is not a Git repository (no `RepoBlock` for it in the git panel), the four groups show, instead of their card, one line: "<folder> is not a Git repository." Graph rows still write, because they apply when the folder becomes one.
  - The repository data (identity, remotes) are read on the background executor when the page opens, when the scope changes and after every write, and kept in `Shell::git_page`. While the first read runs, the cards show "Reading…".
- **Rationale**: the design's `locked` state; a folder without a repository is the edge case the design does not draw.

## R12. "Saved as" and the status bar

- **Decision**:
  - The SAVED AS card shows what the selected scope holds, in the files' own syntax, in `mono` 12:
    - the comment line `// <file of the scope>` (`~` for home; "unsaved workspace" when there is none);
    - the resolved `git.graph` table as JSON, keys in schema order;
    - at User or Workspace: `// Remotes, user details, issue linking and pull requests are saved per repository.`;
    - at a folder: `# <folder>/.git/config (written by Git)`, `[user]`, then `name = …` and `email = …` for the values set locally, or `# nothing set, global values apply`.
  - The status bar, while Git is active, reads "Saved to <file of the scope>", and at a folder "Saved to <folder>/.coris/settings.json and <folder>/.git/config", following `014`'s status line.
- **Rationale**: FR "Saved as shows where a value will be written", in the format Coris actually writes (R1).

## R13. Tests

- **Decision**:
  - `coris_settings`: the `git.graph` defaults, parsing each `branches` value, an unknown value rejecting the layer.
  - `coris_git`, against temporary repositories: a two-branch filter, `HEAD` as a filter, `reflog` showing a reset-away commit, `first_parent` hiding a merged branch's commits and giving single-parent rows; `identity` local vs global (with `GIT_CONFIG_GLOBAL` pointing at a temporary file); `set_identity` set and unset; `remotes` with and without a push URL; add, edit (rename, URLs, clearing the push URL), remove; `prune_remote` against a local bare "server"; URL masking.
  - `coris_ui` window tests: the navigation order; Graph rows write, reset and show their origin; changing First parent only reloads the graph; locked groups at User; "not a Git repository"; editing and removing the user name; add, edit and delete a remote through the dialogs; the gear opens Git at the folder; Issue linking and PR groups are disabled.
- **Rationale**: constitution II; temporary repositories match the existing `coris_git` tests.
