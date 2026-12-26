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
  └─────► coris_workspace (the update helper, before any UI)
                        coris_workspace ──► coris_settings
                        coris_lsp ───────► coris_settings, coris_workspace
                        coris_project
                        coris_git
                        coris_terminal
                        coris_agent ─────► coris_git
```

| Crate | Responsibility | GPUI |
|---|---|---|
| `coris` | Binary. Starts the app; answers `--version` and runs the update helper (`--update-helper`, `045`) before any UI code. | yes |
| `coris_ui` | App shell, dock, and every panel. Split per panel once it grows. | yes |
| `coris_settings` | Settings schema and the three layers: user, workspace, project; the user keymap file and its rows, conflicts and filters (`keymap`). | no |
| `coris_workspace` | Multi-folder workspace, the `.coris-workspace` file, session state, writing agent sessions beside the interface (`session_writer`, `070`), the command palette's matching, recents and Back/Forward history (`nav`), the application menus' table (`menu`) and the items of the editor's context menu (`editor_menu`, `084`), reading GitHub's release list, the install kind, and fetching, verifying and applying updates (`updates`, `045`); the cache of tool-listed tasks (`task_cache`, `033`); local history, the user's saves in a SQLite file of their own (`local_history`), and the Timeline view's merge of a file's commits, agent edits and saves (`timeline`, `034`); the `coris` command: its arguments, the socket to the running Coris, which window a request goes to, and the link that installs it (`command`, `058`). | no |
| `coris_project` | One folder: file tree, file watching, ignore rules, file contents, file listing and search; the list of what a search found (`results`), that list as text for an agent or the clipboard and as the rows of a tab (`listing`, `080`), and replacing it in files, with its Undo (`replace`, `072`); writing a change over several files, all or none (`change`), and the indentation a file uses (`indent`, `075`); the formatter a project brings, Prettier, Biome or oxfmt: finding it by its configuration, deciding whether it may run, one short run and the edits it makes (`formatter`, `086`); the line and selection edits the editor component lacks (`edit`, `018`, `068`); which files are pictures and the image view's zoom steps, Fit and placement (`media`, `050`); the tasks a folder defines, read from its files, `.vscode/tasks.json` among them with its variables, inputs and dependent tasks, and the runs of a task (`tasks`, `033`, `076`); the tests a folder has, the commands that run them and their results, read from the output (`testing`, `077`), and what runs after an agent's turn: which packages changed and which run is next (`testing::after_turn`, `082`); the problems in a task's output and the filter field of PROBLEMS (`problems`, `076`, `019`); a folder's `.coris/worktree.toml`, the setup of a new worktree and the ports of run commands (`worktree_config`, `worktree_setup`, `065`); the Mermaid diagrams of a Markdown text, drawn as SVG (`diagram`, `079`); what a folder brings for agents, read as data, and what of it the user allowed (`brings`, `091`). | no |
| `coris_lsp` | Language server processes, keyed by `(project root, server)`: the plan of each folder from its settings and trust, the stdio JSON-RPC client, documents synced in UTF-16, diagnostics and beside them the problems tasks reported (`076`), the rows of PROBLEMS (`problem_list`), requests (hover, definition, references, completion, symbols, rename, formatting, parameter hints), a server's quick fixes (`actions`), its changes to files in Coris's own terms (`change`), the text and places of a completion (`snippet`) and a call's signatures (`signature`, `075`), the tree of a function's callers (`calls`, `078`), the server catalogue and its packages (`defs`), finding, installing and updating them (`install` with `github`, `npm`, `node` and `go`), the shared installer (`installer`), the install offer rules (`offer`, `053`), and the fake server its tests run (`testing`, `019`). | no |
| `coris_git` | Status, diff, stage, commit, branches, commit-graph layout, the merge editor's model (`merge`), cloning a repository (`clone`), one file's history following renames and its text at a commit (`history`, `034`), session checkpoints of the working copy (`checkpoint`, `064`), worktrees attached to an existing branch, removed with their changes, and their changed files counted, and when a branch was merged (`065`); the rows of a text changed since a commit (`changed_rows`, `068`). | no |
| `coris_terminal` | PTY and terminal emulation; the links in the output (`links`), searching the screen and history (`find`), which terminals are shown together (`groups`) and typing a command at a shell's prompt (`071`); a screen without a program, for the output of background tasks (`Terminal::output`, `073`); a copy of a program's output for whoever reads it beside the screen (`tap`, `076`). | no |
| `coris_agent` | Agent registry, one ACP process per agent, transcripts, permission decisions (`permissions`), the review store (and one file's edits per turn, for the Timeline), following the agent (`follow`, `030`), line comments on diffs (`comments`, `030`), saved sessions and which of their parts a save holds (`saved`, `070`), background tasks with their output and what a question names of them (`tasks`, `073`), worktree naming, when a session deserves a system notification and which worktrees the merged-worktree sweep checks, the built-in agents' install guides (`guides/*.md`), the versions of the built-in agents' adapters: installed, offered and deleted (`adapters`, `061`), the attempts of one task and what Compare shows of each (`attempts`, `066`), the line about the tests that ran after a turn (`tests_line`, `082`), the parts of a split: who may propose one, its limits, the state of each part and when its results go (`split`, `090`), commit message and pull request drafts: the prompts, the reply cleanup and the state of a draft (`drafts`, `031`), the agent's plans: which choice is the most careful, their parts, what changed between two and the comments on them (`plan`, `069`). | no |

## Dependencies

Only dependencies in use are in `Cargo.toml`. The rest of this table is the
intended choice for each area, with the version current on 2026-12-11; each is
added by the milestone that first uses it.

| Area | Crate | Status |
|---|---|---|
| UI | `gpui-kit` 0.13 (pins and re-exports GPUI, `gpui-base`, `gpui-component`) | in use |
| Settings, files | `serde`, `serde_json` (with `preserve_order`); `jsonc-parser` 0.34 with `cst` and `serde`, only inside `coris_settings` (reads settings files with comments and trailing commas, and changes one key keeping the rest of the file) and `coris_project::tasks` (reads `package.json`, `composer.json`, `deno.json(c)`, `tasks.json`) | in use |
| Task sources | `toml` 1 with `preserve_order` (`Cargo.toml`, `.cargo/config.toml`, `pyproject.toml`; already built through GPUI) and `saphyr` 0.4 (`Taskfile.yml`, Compose files; `package.yaml` for `formatter`; both also for `brings`), only inside `coris_project`. `justfile` and `Makefile` are scanned line by line; nothing is evaluated | in use |
| UI tests | `gpui-kit` feature `test-support`, development only: headless windows for layout and interaction tests in `coris_ui` | in use |
| Tests | `tree-sitter` 0.27, `tree-sitter-rust` 0.24 and `tree-sitter-typescript` 0.23, only inside `coris_project::testing`: finds tests in source files without running anything; already built through GPUI's editor (`077`) | in use |
| File tree | `notify` 9 (non-recursive watches on the directories shown; one recursive watch per folder on macOS for its tests, `077`), `ignore` 0.4 (gitignore matching) | in use |
| Formatter | `similar` 2.7, only inside `coris_project::formatter`: what differs between the text and the formatted one; already built through GPUI's components (`086`) | in use |
| Explorer Delete | `trash` 5.4 with its default features, only inside `coris_project`: the context menu's Delete moves an entry to the system Trash (NSFileManager on macOS, so no AppleScript prompt; the freedesktop Trash on Linux), so it can be restored. Reveal in Finder / Open Containing Folder runs the system opener (`open -R`, `xdg-open`) with arguments, never through a shell | in use |
| Session state | `rusqlite` 0.44 with `bundled`: recent workspaces, layout, trusted folders and agent sessions, in WAL mode | in use |
| UI channel | `futures` 0.3: the watcher's events reach the window through an unbounded channel | in use |
| Text buffer | the `gpui-component` editor's own rope | M2 |
| LSP | `lsp-types` 0.97 (the version `gpui-component` uses), only inside `coris_lsp` and the editor hooks of `coris_ui` (the component's own types); own stdio client on threads, no async runtime. `flate2` 1, only inside `coris_lsp::install`: the `.gz` release assets of rust-analyzer and taplo, downloaded with the `curl` CLI and checked against their SHA-256 before they are unpacked (`019`). `tar` 0.4, only inside `coris_lsp::install::node`: the pinned Node.js `.tar.gz` that npm servers run on when the machine has none, unpacked after its SHA-256 check, refusing entries outside the staging folder (`053`). Both also in `coris_workspace::updates::apply`, for the Linux update tarball, after its signature and SHA-256 checks (`056`) | in use |
| Terminal | `portable-pty` 0.9 (PTY and child process), `alacritty_terminal` 0.26 (emulation only, no GPUI), `sysinfo` 0.31 (foreground program name), `nix` 0.28 (the account's login shell), `regex` 1 (the forms of a position in output, `071`) | in use |
| Git | `git2` 0.21 with `vendored-libgit2` and no default features (no network or TLS in-process) for reads; the `git` CLI for writes (stage, commit, discard; hooks run as in a terminal) and for fetch, pull, push, clone | in use |
| Git tests | `tempfile` 3, development only: temporary repositories for `coris_git`'s integration tests | in use |
| Agents | `agent-client-protocol` 5.9 with `unstable_protocol_v2` (version 2 of the protocol, for Claude Code, `073`), `unstable_session_fork` and `unstable_session_cursors` (fork a conversation at a message, `028`), `unstable_session_rewind` (cut a conversation before a message, `064`), `unstable_end_turn_token_usage` (the session's tokens in each prompt response, kept with the session's usage) and `unstable_quota` (the plan limits an agent reports, for the agents' usage in the sidebar), only inside `coris_agent::acp` (and its test fake); no async runtime: the driver thread uses `futures::executor` | in use |
| Attachments | `base64` 0.22, only inside `coris_agent`: images in prompts are sent as base64 | in use |
| Diagrams | `merman`, pinned to `=0.13.1`, no default features, only inside `coris_project::diagram`: turns Mermaid text into SVG with no browser or script. Never `layout-elk`, which is EPL-2.0. A new version must pass `tests/diagram_hostile.rs` first (`079`). `markdown` 1.0 finds the diagrams of a text (`diagram::blocks`) | in use |
| Plans | `markdown` 1.0, here only inside `coris_agent::plan`: splits an agent's plan into headings, paragraphs, steps and code blocks, with the parser and options of the text component, so nothing new is compiled (`069`); also the plain words of a sub-agent's folded answer (`049`) | in use |
| Local time | `jiff` 1.1: the system's time zone, for when a chat turn ended (`coris_ui`) | in use |
| Notifications | `notify-rust` 4.19 with its default features (pure-Rust D-Bus on Linux, the notification center on macOS), only in `coris_ui`: system notifications when a session asks for permission, finishes a turn or fails, each by its setting (Always, in the background, Never), with "Allow once" and "Open" where the system reports buttons (Linux) (`014`) | in use |
| Folder dialog | `rfd` 0.18 with its default features (NSOpenPanel on macOS, the desktop portal on Linux), only in `coris_ui::folder_dialog`: Open Folder and Add Folder to Workspace start beside the folder picked last (`067`); GPUI's own prompt, used for the other dialogs, takes no starting folder | in use |
| Updates | `semver` 1 (also in `coris_agent::adapters`, `061`), `minisign-verify` 0.3 and `sha2` 0.10 (also in `coris_project::brings`, `091`, for the marks), only inside `coris_workspace::updates`: release order, the minisign (ed25519) signature of a release's `SHA256SUMS.txt` against the key built in from `assets/update/coris.pub`, the asset's SHA-256. Requests and downloads are the `curl` CLI, so no HTTP or TLS stack is built in; with "Check for updates automatically" on, the release list is read 10 s after start and every 6 hours; a download starts only from the user's Update (`045`, `047`) | in use |

`gpui-kit` needs a recent stable Rust; the toolchain is pinned in
`rust-toolchain.toml`.

## Design

### Workspace

Several windows can be open (`036-multi-window`); each shows one workspace
(or the welcome screen) with its own `Shell`, sessions, terminals, editors and
layout. They share one `StateStore` (one SQLite connection, opened once in
`windows::AppState`; each window's `SessionWriter` has a second one to the same
database, only for agent sessions, see "Saved sessions"), the `Windows` registry (`coris_ui::windows`, which finds
the window already showing a workspace, so a workspace is never open twice) and
the agents' quota. The `open_window` table keeps the windows to reopen at start-up
(workspace key, path, which one was focused); it is written when the last window
closes and on Quit. A window's size, position and state (`WindowPlacement`,
`044-window-placement`) are kept in its workspace's layout, and the window
closed last in the `last_window` table (schema 5). The `update_state` table (schema 6, `045`) keeps the skipped, dismissed and failed update versions and the time of the last check. The `adapter_state` table (schema 10, `061`) keeps, per built-in agent, the last adapter check, the newest release it found and the version the user went back from. The `agent_options` table (schema 15, `085`) keeps, per agent, the models and options it reported last, for a draft whose agent has not answered. The `project_formatter` table (schema 16, `086`) keeps, per folder, the answer about its formatter; taking the folder's trust away deletes it in the same transaction. The `folder_contents` table (schema 20, `091`) keeps, per folder, a hash of each hook, server, program and rule the user allowed or declined, never its text, and goes with the trust in the same way. The `tests_after_turn` table (schema 19, `082`) keeps, per folder, whether its tests run after each turn, and goes with the trust in the same way. The `task_cache` table (schema 7, `033`) keeps, per folder and build tool, the tasks that tool listed on Refresh and the build file's modification time; `coris_ui` opens a window
there when a display still holds it. Local history (`034`) is a separate file, `local-history.sqlite3`, beside
`state.sqlite3`, with its own connection used off the UI thread. A window is one workspace: an ordered list of folders (projects), as in a
VS Code multi-root workspace. It is saved as a `*.coris-workspace` JSON file:

```json
{ "folders": [{ "path": "api" }, { "path": "/srv/web", "name": "Web" }], "settings": {} }
```

Adding or removing a folder rewrites the file's `folders` at once and leaves
the rest of the file as it is on disk, where Settings writes too
(`Workspace::write_folders`, `060-workspace-autosave`). Several folders without
a file are an **Untitled** workspace: Coris keeps it as a normal workspace file
in `workspaces/` of the user data directory, and that place is what makes it
Untitled. So it has a key, a layout, sessions and workspace settings like any
other, but no recent entry. `StateStore::copy_workspace` gives it what was kept
for the folder opened first, which keeps its own copy. Closing it or opening
something else in its window asks to save it as a file; Save As moves its state
there, and that or Don't save deletes the Untitled file
(`StateStore::forget_workspace`). Quit asks nothing. A start without a path
reopens every file still in `workspaces/`, whatever the start-up setting, so a
crash loses none.

Recent workspaces and per-workspace layout (open tabs and their editor
group, expanded entries, the split of the Chat tab with the session id in each
pane) are stored
in SQLite in the user data directory, not in the workspace file, so the file
can be committed and shared. Trusted folders are kept there too and never in a
settings layer, so a repository or a copied dotfile cannot declare a folder
trusted.

The center column holds up to three editor groups (`011-split-view` User
Story 4). Which tab is in which group, the focused group, the direction and
the sizes are `coris_workspace::groups::Groups`, generic over the tab type;
`coris_ui` renders each group with its own tab bar and forwards drops, menu
items and border drags to it.

With no folder open the window shows the welcome screen (`009-welcome`,
`coris_ui::welcome`) in place of the sidebars and the center: the recent list
from `StateStore::recent`, the agent registry's entries and the bundled
install guides (`coris_agent::install_guide`). Clone repository asks for the
URL in the palette, then a folder, and runs `coris_git::clone_repository`
(the `git` CLI, no prompt) before opening the clone like any folder.

Pictures (`050-media-preview`): a raster image (png, jpg, gif, webp, bmp,
ico, tiff) opens as a file tab whose buffer is empty and never saved; its
bytes are read and decoded off the UI thread into a GPUI `RenderImage`
(`coris_ui::image_view`), with no dependency beyond GPUI's own `image` and
`resvg`. An SVG is a text file shown rendered like Markdown: its buffer is
parsed with GPUI's SVG renderer and drawn at the zoom. A Markdown file preview
uses the base `TextView` with Coris's own style (VS Code's preview in One
Dark Pro); the chat keeps the component's.

Pictures of tools (`088-browser-check`): a picture in a tool call's answer is
kept with the call (`coris_agent::pictures`, saved with the session as it was
sent) when it is a PNG, JPEG, WebP or GIF within the limits; only its head is
read for that. Any other, and the oldest past the limit of a session, leave a
line. One that is given by an address is never loaded. `coris_ui::tool_pictures`
decodes those on screen off the UI thread, keeps the 16 used last for the
window, and holds their room before they are there. Codex sends the answer of an
MCP call in `rawOutput`, which `acp` reads when there is no `content`. The
protocol log, Copy transcript and Export have the picture's name in its place.

Diagrams (`079-markdown-diagrams`): a `mermaid` block in an agent's message, a
plan or a preview is drawn once it is closed, and so is a `.mmd` file.

- `coris_project::diagram::draw` checks the limits (50,000 bytes, 500 lines
  between boxes, 2 s), draws in the theme's colours and gives a safe SVG or a
  `Refusal` with the reason in words. `coris_ui` passes in the function that
  measures text. The SVG names no file and no address: GPUI's parser would
  open them.
- `coris_ui::diagrams` holds the app's one queue: two drawings at a time, each
  on a thread of its own, the 64 used last kept by text and look, so a new
  theme draws again. The source shows until the picture is ready; the lists
  then keep what the user reads in place.
- `coris_ui::diagram_tab` shows one diagram with the zoom of `image_view`,
  saves it as SVG and copies it as an image. It follows its text and keeps the
  last diagram when that is gone.
- Diagrams are never saved. Nothing is sent to an agent: "Ask the agent to fix
  it" fills the message box.

The release profile strips symbols and builds the `merman` crates for size, so
that the download grows by less than 5 MB.

### Command palette

The quick pick (`008-command-palette`) has three modes. Ctrl P (⌘P) opens
Files: sessions and files, with the prefixes `>` (commands), `%` (text in
files), `#` (sessions), `@` (symbols of the active file), `:` (a line of the
active file, `068`) and `?` (help).
Ctrl Shift P (⌘⇧P) opens it on `>`. Ctrl R opens Recent, the folders and
workspaces opened before. Ctrl K is free. The command center in the title bar
shows the open folder and opens the same quick pick, beside Back and Forward.
The logic is split by layer:

- `coris_workspace::palette` parses the query (`Mode`, `Scope`), scores names
  with an in-house subsequence matcher, ranks each group (best 50) and orders
  the recent items and the commands. Items arrive as plain strings and paths
  (`ItemKey`, `Candidate`), so the crate depends on no other core crate.
- `coris_workspace::nav` is the Back/Forward history: places (a file and
  line, or a session), at most 50, a jump of ten lines or more or a change of
  file starts a new place. It is cleared when the workspace changes.
- The state database keeps each workspace's ten most recent palette items
  (`palette_recent`, schema 3); an empty query shows them. Recent mode reads
  the existing `recent` table (`StateStore::recent`, `forget_recent`) and
  opens through `open_path_or_notify`, so unsaved tabs are asked about first.
- `coris_project::files::list_files` walks a folder on worker threads with
  the Search tab's ignore rules and hands paths over in batches.
- `coris_ui::palette` builds the candidates from the shell (sessions, the
  walked files, symbols, and a fixed table of commands whose bindings are
  read from the window keymap; an unavailable command is listed and says why
  when chosen), ranks on the background executor, keeps the highlight on its
  item when results change, and acts on the chosen item.
  The last finished walk of each folder is kept and shown at the next open
  while a new walk runs.

Symbols come only from running language servers; until `019-lsp` the group
is empty. Opening the quick pick starts nothing.

### Ignored files

- Files lists ignored entries dimmed, or not at all with `files.hide_ignored`.
  `coris_project::IgnoreRules` matches the rules. In a repository `coris_ui`
  asks it from the repository's root, with the exclude file of `coris_git`,
  and `GitRepository::tracked` takes tracked files out. `git2`'s own matcher
  is not used: it drops a nested `!` rule over a pattern of a parent folder.
- Search and Go to File skip ignored files by `search.use_ignore_files`,
  apart from Files, with the walk of the `ignore` crate. It goes by the
  patterns below the folder alone, tracked files too, as VS Code's search.

### Search and replace in files

Specs `010`, `055`, `072` and `080`.

- `coris_project::search` walks the folders on worker threads and hands over
  files with their matching lines. Each line carries a mark of its whole text
  and the number of its matches, as the text shown may be cut. A `Request` is
  what the user asked; its `Plan` says what is walked. The Search view and the
  results tabs both run one (`coris_ui::search::stream`).
- `coris_project::results::ResultList` is the list: folders, directories,
  files and matches as a list or a tree, folding, the selected row, Dismiss,
  the lines under a row, and what is left after a replacement. The Search view
  draws it.
- `coris_project::replace` changes only the listed lines that still read as
  they did (`apply`), and writes a file by rename (`replace_file`). `UndoText`
  keeps the replaced pieces and a mark of the text as it was left; a file that
  changed since is not put back.
- `coris_ui::replacing` runs one replacement or Undo at a time. Files open in
  a tab are changed through `Editors`, those with unsaved edits in the tab
  only. The others go from a queue to one background task, which holds the
  queue while it writes a file: a file opened meanwhile leaves the queue and is
  done in its tab. The last change can be undone until the workspace changes;
  a rename or a quick fix over several files fills the same record (`075`).
- `coris_project::listing::Listing` is a copy of a list, of results or of
  references. `message` gives the text for an agent: at most 16 KB, cut at a
  whole line, the lines of files in a fence nothing in them can close.
  `coris_ui::sending_results` puts it in the message box; only the user sends
  it.
- `coris_ui::results_tab` keeps a `Listing` in a center tab, with a search of
  its own at the top and the lines around the matches read in the background.
  It is not saved with the workspace.

### Menus

The application menus (`035-menu-bar`) are the operating system's on
macOS: the system menu bar, after a Coris menu. Linux and Windows show no
menus of their own, so there the title bar draws them (`043`,
`coris_ui::menu_bar`, as VS Code's custom title bar): the same `gpui::Menu`
list handed to the platform, each item enabled while its action has a
handler on the focus path, with the keymap's keys. The palette holds the
same commands everywhere.

- `coris_workspace::menu` is the table: the nine menus, each item a label,
  a GPUI action name as a string and the spec that owns it. `for_platform`
  moves About, Settings, Check for Updates and Quit into the Coris menu on
  macOS. `palette_entries` names each action once, "<Menu>: <Item>".
- `coris_ui::menus` declares one action per item (handler-less until its
  feature is built), turns the table into `gpui::Menu`s and holds the
  handlers. An item is enabled exactly when the shell registers its handler,
  so GPUI's action availability decides both the menu and the palette.
- `MenuState` (checks, recents, folders) is computed at each render of the
  shell; `set_menus` is called only when it changed.

The context menu of a file's text (`084`) is not part of that table:
`coris_workspace::editor_menu` turns a few facts (what the server offers, a
selection, read-only, in a repository) into groups of items, and
`coris_ui::editor_menu` gathers them from memory, so nothing is asked to open
it, and shows the component's `PopupMenu` in place of the system menu, which
cannot show keys. A window test keeps each command's name the same in this
menu, the menu bar, the palette and the Keymap page.

### Editor commands

The File, Edit, Selection and Go items that act on a file (`068-editor-commands`)
are split by layer:

- `coris_project::edit` holds the rules as pure functions over a text and its
  selections: comments, moving and copying lines, occurrences, brackets,
  expanding. One that changes the text returns one `Edit`: a single span, its
  new text and the selections after.
- `coris_ui::editor` applies it to the component's buffer as one undo step. The
  component does not bring several selections back, so each open file remembers
  the steps applied and sets the selections again after Undo and Redo.
- `coris_ui::edit_commands` holds the keys and registers each handler only while
  its item can act. The keys bind in the text of a file (`FileEditor`), not in
  other fields; the menu and the palette show them wherever the focus is.
- `coris_ui::find_bar` is the find bar of a file (`010` US5), in place of the
  component's panel. Matches and replacements come from the matcher of
  `coris_project::search`; the current match is the editor's selection. The
  merge editor's panes keep the component's panel.
- `coris_ui::syntax_tokens` colours brackets by depth and the uses of
  parameters and constants (`018` FR-027), over the tree-sitter colours of
  `coris_ui::syntax`: in the background, 100 ms after an edit, through the
  component's semantic token hook. No language server takes part.
- `coris_ui::line_changes` keeps the rows changed since the last commit, for
  Next and Previous Change and for the marks it paints right of the line
  numbers. They are compared in the background, as blame is; until then the
  marks move with the lines typed (`coris_git::shift_changes`).

### Settings

Three layers, the later overriding the earlier per key:

1. user: `~/.config/coris/settings.json`
2. workspace: the `settings` key of the workspace file
3. project: `<project>/.coris/settings.json`

User and project files are JSON with comments (`//`, `/* */`) and trailing
commas, as Zed and VS Code read theirs; a `null` value means not set. Writing a
setting edits the file's syntax tree, so only that key changes and comments,
key order and indentation stay; a file that does not parse, or a read-only one,
is not written. The workspace file is plain JSON, rewritten by Coris.

`lsp.expanded_folders` is read from the workspace layer only: the folders the
language servers panel shows expanded (`083`), written as their paths in
`folders`. It changes what the panel shows and nothing else.

`SettingsStore::resolve_at(scope)` gives the values that apply at one scope
(the user layer alone, user and workspace, or all three), `origin(scope, key)`
the most specific layer that sets a key there, and `remove(scope, key)` takes
a key out of one file the same way `write` sets it. Settings › General
(`014`) draws them as a dot, "From User" / "From Workspace" and Reset.
Sections `appearance`, `startup`, `terminal`, `agents`, `notifications` and
`updates` are user only: other layers' values are ignored and cannot be written.
Settings › Git (`026`) uses the same scopes and rows for `git.graph.*`
(initial branches, stashes, tags, reflog-only commits, first parent only),
which the Git Graph reads from the folder that holds the repository.
`git.pull_request.*` (provider, source, destination, destination branch;
`031`) is written only at a repository folder's scope, and
`chat.draft_agent` (the agent for drafts) is user only.
Settings › Permissions (`015`) writes `permissions` (mode, six actions, five
between sessions (`089`, `090`), command rules) at the same scopes, but it does not merge like other keys:
`coris_settings::SettingsStore::layer_value` hands each layer's raw value to
`coris_agent::permissions`, where rules from every layer add up, and the
workspace layer and an untrusted folder's layer can only make values stricter.

### Appearance

`appearance` (`016`) is read from the user layer only. It holds the theme, one of the 18 palettes of the One Dark
Pro extension by its VS Code name, and the switches `vivid`, `bold` and
`italic` for code. `coris_ui::theme` names each colour by its value in the
default theme, "One Dark Pro Mix"; `theme::color` gives that name's colour in
the theme in use, from `coris_ui::themes`: a table of what the extension defines,
and the design's rules for what it does not. So a view asks for
`color(theme::PANEL)` and never for a number of its own, which would stay the
same in every theme. A window applies the theme when its `appearance` changed,
at start, from Settings › Appearance, from the picker (⌘K ⌘T, which previews as
the highlight moves) or
when the file changes on disk. `Shell::recolor` then updates what keeps a
colour instead of asking at each draw: terminals (`Terminal::set_palette`),
the syntax colours of diffs, search marks and the merge editor's ticks. A new
part that stores a colour is added there.

It also holds both fonts and their sizes, ligatures, the density, the width of
the chat column and reduced motion. Tokens keep the design's numbers, drawn at 13
and Comfortable; a view asks `coris_ui::theme` for what they are now:

- `text(token)` for interface text and `code(token)` for code and paths, with
  `line` and `code_line` for a set line height. `text_size(size(...))` would
  not follow the setting.
- `height(token)` for a height with two values (`Dense`), and `room(height,
  token)` for a box of one line that is the same in both densities. Both grow
  when the text needs it.
- `chat_width()` for what is in the chat column. Documents (the plan tab, the
  Markdown preview) keep 960.

Family names come from the `Fonts` global. A font that is not installed is
replaced when drawing, not in the settings. `apply_theme` also puts reduced
motion in use for the component library; an animation of our own asks
`cx.reduce_motion()`. A view that keeps the measured heights of its rows is
added to `Shell::remeasure`.

`editor.font_size`, `terminal.font_size` and `chat.font_size` (General) win
where a layer sets them. Where none does, `SettingsStore` fills them from the
code size and, for the chat, the interface size plus 1; `origin` is then `None`
and General says "From Appearance".

### Keymap

The base keymap ("VS Code", the only one) is whatever the modules bind at
start: `coris_ui::keymap_view::init` runs last and keeps a snapshot of the
window's bindings. `~/.config/coris/keymap.json`, user only, holds the user's
differences as a JSON list of `{ keys, action, when }`, one entry per action,
`action` being the GPUI action name. Applying clears GPUI's bindings, adds the
snapshot without the actions the user rebinds, then the user's entries in file
order, so an equally specific user binding wins. It runs at start, after each
change on the Keymap page, and when the file changes on disk. Reading,
writing, resolving rows against the defaults, conflicts (same keys, context
empty, `Shell` or equal), filters, search and key caps live in
`coris_settings::keymap`; the catalogue of listed commands, recording (a key
interceptor, one second for a chord's second step) and the page live in
`coris_ui`.

### Language servers, per project

```jsonc
// ~/.config/coris/settings.json (`folders` is user only)
{
  "lsp": {
    "folders": {
      "/Users/me/src/api": {
        "servers": { "taplo": { "enabled": false } } // switch off one server here
      }
    },
    "servers": { "rust-analyzer": { "enabled": false } } // off in every folder
  }
}
```

Turning a folder's servers on is not saved: the switch is a set of folders in
the window's `LspModel`, so a folder starts off each time it is opened, also
after a restart or when another workspace brings it back. No setting turns
servers on. The switch of one server for one folder does last, in the user's
settings under the folder's path, never in the folder (`lsp.folders` is user
only).

`coris_lsp` keys servers by `(project root, server name)`. When settings change
it starts and stops servers immediately. The status bar shows the state and
offers the switch. A folder starts off, because a language server runs code
chosen by the repository.

Trust works as in Zed: a folder that is not trusted runs no server. Turning
servers on for such a folder asks first, and "Trust and turn on" trusts the
folder in the same SQLite records as tasks and agents; there is no separate
approval list. The plan of a folder (`plan::plan`) is computed from its switch,
its resolved settings and its trust; the registry starts the servers of every language the folder has files of as
soon as the folder is on (its scan), and a server stopped from the menu stays
stopped for the run.

- **Processes and threads.** One process per `(folder, server)`, started with
  the login environment read once off the foreground. Each has a reader and a
  writer thread; requests return futures with a timeout (10 s) that send
  `$/cancelRequest` when they give up. Events (state, progress, diagnostics,
  logs) go through one unbounded channel that the window folds in on the
  foreground, at most every 50 ms during a burst. A crash restarts the server
  once; a second within a minute leaves it failed with the stderr line.
- **Documents.** The registry keeps its own copy of each open file. Coris
  sends `didOpen` once per path (split views share it), then one changed span
  per edit (`document::diff`), in UTF-16 positions. Diagnostics are stored in
  UTF-8 ranges and moved with edits until the server publishes again.
  Definitions outside every folder open read only and are given to the folder
  whose server answered (`Registry::adopt`).
- **Problems of tasks (`076`).** The same store keeps what the runs of tasks
  reported (`Registry::begin_run`, `report`), so PROBLEMS, the marks in the
  code, F8 and the counts show both kinds, with servers on or off. A run's
  problems belong to the folder or worktree it ran in and go with the next run
  of its task, on "Clear Task Problems" or with the folder. One that a server
  tells too shows once, as the server's. Its range is found when its file
  opens, and moves with edits from then on.
- **Changes to files (`075`).** `coris_lsp::change` turns a server's edit into
  byte ranges per file, with the version or disk time they were made for, and
  refuses what creates, moves or deletes files. `coris_project::change` checks
  every file, writes all of them by rename or puts them all back; the two
  crates do not know each other, so `coris_ui::changing` maps one to the other
  and changes the open tabs in one turn. A server's own `workspace/applyEdit`
  gets through only while a command the user started runs on that server. A
  request that a server drops because files changed is sent again, unless the
  user typed since.
- **Code edits (`075`).** `coris_ui::code_actions` holds the light bulb, the
  Quick Fix menu and the card at a problem; `coris_ui::rename_symbol` the field
  over a name. `coris_ui::formatting` formats, and with `editor.format_on_save`
  lets Save wait up to 2 s for it: the waiting save belongs to the file, so
  whatever ends the wait writes the file as it is. The editor's indentation is
  read from each file (`coris_project::indent`). `Shell` holds one waiting
  request at a time, shown in the status bar after a second.
- **The project's formatter (`086`).** A save, or Format Document, in a trusted
  folder whose user agreed to a formatter asks that one first; the language
  server is asked only about a file the formatter does not handle, never after
  a failure. `coris_project::formatter::decide` alone approves a run, from the
  nearest configuration, the trust and the answer, and only what it approved
  can be prepared. A run is `node` with the script of the package installed in
  the folder, the text on its input, no shell, in a process group that ends
  with it: 2 s for a save, four at a time, 10 s for all of a save or for Format
  Document. Coris alone writes the file. `coris_ui::project_formatter` asks the
  question after a save, holds what the window remembers and draws the row in
  Settings.
- **Callers (`078`).** `coris_lsp::calls::CallTree` holds the levels of the
  tree; a level is asked for when its row opens, and dropping the tree cancels
  what is asked. The References tab shows either places or this tree.
- **Peek (`078`).** `coris_ui::peek` draws a definition or the uses of a
  symbol in a panel under the line it was asked from, one per tab; its places
  and the way back are `coris_project::references::Peek`. In a file the panel
  stands on blank rows of the editor (`SpacerProvider`), so text, undo and
  line numbers do not change. In a diff it is part of the row of its line, as
  comments are. It follows its line through edits and through a diff read
  again (`coris_git::line_now`), and closes when the line is gone.
- **Lent files (`078`).** A file that is in no tab is opened for the servers
  that already run with `Registry::lend`, and closed with `give_back`: the
  file of a diff for one question, the file in the panel while that is open. A
  lent file starts no server.
- **A place in a diff (`078`).** `DiffTab::place` is the character last
  clicked in a diff's code, by turn, file, side and line. The commands ask
  about it only when the new side is the file as it is now
  (`DiffKey::shows_file_now`, then `line_now`); otherwise the menu and a note
  say why (`editor_menu::diff_entries`, `Registry::standing`).
- **Install (`053`).** Nothing is downloaded without the user pressing
  Install. The catalogue (`defs`) maps nine servers to seven packages, each
  with a source: a GitHub `.gz` (rust-analyzer with its published SHA-256,
  taplo with built-in checksums), npm (`typescript-language-server`,
  `pyright`, `vscode-langservers-extracted`, `yaml-language-server`,
  installed with `--ignore-scripts`) or `go install` (gopls, built with the
  machine's Go). npm packages run on the machine's Node.js 20+, or on a
  pinned Node.js Coris downloads and checks against shipped SHA-256 digests.
  Each package is installed once per machine into
  `<data>/lsp/<package>/<version>/`, staged in `<version>.part` and
  renamed after `installed.json` is written. One `installer::Installer` per
  process runs at most one install per package and tells every window
  through `InstallEvent`s. Opening a file asks `offer::offer_for` whether to
  offer an install (a keyed toast); a missing program leaves the server
  `NotInstalled` until `Installed` arrives. A program on the `PATH` or set in
  `lsp.servers.<name>.path` is preferred. Coris's copies are checked for
  updates once a day in the background, and Settings › Language servers
  lists what is installed (`install::inventory`) with Uninstall.
- **Editor hooks.** `coris_ui::lsp` fills the `gpui-component` editor's
  providers: diagnostics (`DiagnosticSet`), the end-of-line message (inlay
  hints), definition with `show_document`, and its own line marks. The hover
  provider only tells where the mouse rests: the card is `code_actions`' own. The
  completion provider only tells that a trigger was typed: the component's
  list can show neither imports nor placeholders. `coris_ui::completion_menu`
  draws our own (one request per word start, narrowed locally), puts an item
  in with its extra edits as one undo step, and keeps its placeholders;
  `coris_ui::parameter_hints` draws the signature of a call (`075`). Focus
  stays in the text: `over_text` hands Enter, Tab, arrows and Escape to the
  list, then the hints, then the placeholders, then the editor.
- **Views.** The status bar item and its panel at the top of the window, the PROBLEMS panel, the path
  bar's symbols, the References tab (its list is
  `coris_project::references`; definitions, type definitions, implementations
  or references, or the callers of `078`), the "Go to" items of the editor's menu
  (`Registry::offers` says what the ready server offers), the palette's `@` and Settings › Language
  servers render the registry's state and forward actions.

### Source control

One section per repository in the workspace: staged, unstaged and untracked
changes; stage and unstage by file and by hunk; diff view (Unified and Split,
read with `git2`, hunks applied with `git apply`); commit; branch switch and
create (a refused switch offers Stash & Switch, Migrate Changes, Force Switch);
fetch, pull, push; stash, with an optional message asked in the picker's
field as VS Code's quick input does.
The Changes tab has no Repositories section (`024`): branches switch in the
branch picker, stashes and tags live in the Git Graph, and remotes are
managed in Settings → Git (`026`). There, per repository, `coris_git` reads
`user.name`, `user.email` (and whether the repository sets them) and the
remotes with `git2`, and writes them with `git config` and `git remote`;
fetch and prune run per remote. These writes go through the git panel, so the
trust check and error dialog are those of every other write. A password in a
remote URL is masked on screen.
Create Pull Request (`031`) pushes with `Repository::push_to`: reads compare
the remote-tracking ref through `git2` and skip the push when the remote
already holds the branch; otherwise `git push -u <remote>
refs/heads/<b>:refs/heads/<b>`, never forced, through the git panel. Then
`coris_git::compare_url` builds the GitHub or GitLab compare page with the
title and body (no user, password or token of the remote URL; a body past
8,000 bytes goes to the clipboard), and the browser opens it. Coris holds no
token of a provider.

**Pull request status (`074`).** `gh`, GitHub's own tool, is optional: with it
Coris reads how the pull request of a session's branch stands, with the login
`gh` has. Coris never asks `gh` for its token, and does not read one from the
environment. `coris_git::github` holds what is asked and when: `Gh` runs
`gh api` in a folder of Coris's own, without a shell, with the query on
standard input and 20 seconds at most; `place` finds a branch on GitHub from
git alone (`github.com` and `*.ghe.com`); `query` and `log` turn the answers
into Coris's own types, so no JSON of GitHub leaves the module; `Schedule` says
when something is read again (30 s while checks run and Coris is in use, else
5 minutes, longer after a failure). `gh` runs only for a branch that was pushed
to GitHub, and not at all with `git.pull_request.status` off, a user setting.
`coris_ui::github` is one reader for all windows, one request at a time for
each host. What is told in the chat and by a notification is decided in
`coris_agent::pull_request::told` and saved with the session, so nothing is told
twice. Logs and comments are read when the user asks for them and reach an agent
only in a message the user sends; they are marked there as other people's words.

Two switches do more, and only the user's press turns them on. "Merge when
ready" is GitHub's own auto-merge. `coris_git::github::merge` decides what the
row shows and what the dialog asks; a `Change`, the only thing Coris changes on
GitHub, has private fields and, but for turning it off, comes only from
`Question::press` with a pull request that was read after the press. Each names
the commit that was shown, so GitHub refuses another. Nothing is sent again when
an answer is lost: the next read tells. "Open Merge Editor" fetches the base and
merges it with `Repository::merge_keeping_conflicts` (`Op::MergeBase` of the git
panel). "Fix failing checks" sends the message of a failed check by itself:
`coris_agent::pull_request::Fixing` says when a try is due and when it is over
(three tries, the same error, no new commit, a stopped turn), and
`coris_ui::github::fixing` looks after each read and tick. It lives in memory, so
it is off after a start. Its messages go through the same door as the user's and
allow nothing by themselves.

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
A right-click on a branch chip opens the branch menu (`038`): checkout,
rename, delete (an unmerged branch asks again before `-D`), merge into the
current branch, rebase onto it, push (with `-u origin` when it has no
upstream), archive it with `git archive`, select it in the Branches list and
copy its name; a remote chip has no rename, delete or push, but deletes the
branch on its remote and pulls it into the current branch. The commit menu's Drop Commit replays the later commits on its
parent with `git rebase --onto`; a conflict is aborted.
The walk takes a list of branches (empty: all), HEAD's reflog and a
first-parent mode from the folder's `git.graph` settings; the toolbar's gear
opens Settings › Git at that folder (`026`).
The commit menu also opens an Interactive Rebase tab: the commits after the
chosen one, drawn newest first, each set to pick, reword, edit, squash, fixup or
drop, reordered by keyboard or drag. git runs the rebase without an editor:
Coris writes the todo and the messages into the git directory and uses them as
the sequence editor and `exec` amend lines. A stop shows the commit and why,
with Continue and Abort, and a branch already on a remote is flagged for a
force push with lease (`025`).

### Merge editor

Built by [`specs/032-merge-editor`](../specs/032-merge-editor/spec.md). A file
in Merge Changes opens in a center tab (`CenterTab::Merge`). `coris_git::merge`
reads the file's index stages and what left it in conflict (merge, rebase,
cherry-pick, revert, stash) with `git2`, and refuses binary, non-UTF-8 and
delete/modify files. It computes the conflicts as git does (two line diffs,
touching edits joined, git's zealous refinement and its 3-line joining), so the
conflicts match git's marker blocks. `MergeDoc` holds the Result: a decision
per conflict, typed edits, its own undo, the markers written by Save and the
base text written by Complete Merge, the shared rows that keep the panes level,
the runs Collapse Unchanged Regions folds, and the agent's prompt and reply.
Reopening a saved file line-diffs it against git's working file, so earlier
decisions come back as Manually Edited. History reads (a line's commit at a
side, the side's previous revision, blame at a commit) use `git2`; Complete
Merge stages through the git panel (`git add`), as every write.

In `coris_ui`, each pane is the editor's text view, padded with spacer rows so
a conflict takes the same rows everywhere; the panes share one scroll offset
(`synced_panes`, shared with Compare's view of a file, `066`).
The conflict boxes and their action rows are drawn over the spacer rows by an
overlay that reads where the editor laid its rows out in the same frame.
Resolve with the session's agent forks the session whose worktree or folder
holds the file, read only and hidden (`029`'s side fork), sends one prompt and
fills the Result from the reply; the fork is then closed and deleted.

### Agents

Built by [`specs/027-agent-sessions`](../specs/027-agent-sessions/spec.md).

- **Registry.** An agent is `{ id, name, acp command, cli command, env }`.
  Claude Code and Codex are built in (`coris_agent::builtin_agents`) with a
  pinned npm adapter each; users add others under `[agents]` in the user
  settings only. Commands are found by file checks: Coris's own install
  under `<data>/agents/<id>/<version>`, then the login `PATH`, then the pinned
  package through `npx`. Install runs the pinned `npm install` on the user's
  click.
- **Adapter updates (`061`).** The pin is the minimum and the way back, not the
  only version. `coris_agent::adapters` reads the `latest` tag of the npm
  registry with `curl`, and `coris_ui::adapter_updates`, one model for the whole
  app, asks once a day behind "Check for updates automatically" or on "Check
  now". A newer release is installed only after the user confirms its version:
  into a `.part` folder, switched in by a rename, used from the agent's next
  start. Only the active version is kept; one that a running process of any
  window started from is deleted when that process ends. "Use pinned version"
  installs the pin and declines the newer release. An adapter on `PATH` is
  shown with its version and never changed.
- **Installed Claude Code (`062`).** The adapter brings its own Claude Code.
  With `chat.installed_claude_code` on (user layer only, off by default),
  `coris_agent::use_installed_claude` puts the `claude` on the login `PATH`
  into the built-in's `env` as `CLAUDE_CODE_EXECUTABLE`; without one the
  adapter's own stays. A process whose program or `env` is no longer what the
  registry says is replaced when a session is opened and none of its sessions
  is at work (`AgentSessions::replace_outdated`); this also brings in a
  changed adapter version.
- **Login environment.** `coris_terminal::login_environment` asks the login
  shell once (in the home directory, 2 s limit) for `PATH` and the locale,
  so agents started from the Dock find `node` and their CLIs.
- **One process per agent.** Each agent's adapter runs once per window (two windows start two processes),
  speaking ACP on stdio; all its sessions share it. A driver thread per
  process owns the connection and the transcript, and sends
  `(change, entry)` events the UI mirrors, a batch per frame. A crash
  disconnects only that agent's sessions; the next message restarts the
  process and resumes them (`session/load`, else `session/resume`).
- **Two protocol versions (`073`).** `coris_agent::acp` speaks ACP version 1
  (`acp/v1.rs`) and version 2 (`acp/v2.rs`, a preview); `Conn` gives the driver
  the same types for both. Claude Code gets version 2, the only one that
  reports background work, and is started again with version 1 when it answers
  that it has no other. Codex stays on version 1 until recordings show that
  nothing else changes; agents the user added stay on it too, and neither
  shows tasks. Over version 2 a turn ends with the agent's `idle` state, not
  with the answer to the prompt. Coris announces version 2 with form and url
  elicitation, terminal sign-in, `session.rewind` and prompt suggestions, and
  over version 1 also `subagents` and `plan`. It never announces another client's
  extension: with one, the adapters leave out the output of Read calls and a
  sub-agent's type and Stop. `tests/acp_versions.rs` compares recordings of
  the same prompts over both versions.
- **Idle stop.** A process with no live turn for 30 minutes is stopped when its
  agent can load conversations. `IdleClock` also counts sessions with Remote
  Control on (`040`), background tasks, and sub-agents that go on in the
  background (`073`): while there is one, `idle_for` is zero, and the 30
  minutes start when the last ends. `replace_outdated` reads the same clock.
- **Models and options (`085`).** The agent's options for the model, effort,
  speed and the model's settings are `ConfigChoice`s by category; others are
  not shown. The driver sends choices one at a time, the model first, as each
  answer can change the others, and holds a message until the agent took them
  all. A refused choice sends nothing: `SessionEvent::ChoiceRefused` tells
  why and `SessionEvent::Unsent` gives the message back. Load, resume, Clear
  and forks apply the session's options again. A draft reads them from the
  session it opens early, else from the `agent_options` table.
- **Account (`085`).** An agent that reports its login over ACP
  (`auth/status`) has an `AccountState` in the `AgentAccount` global, shared by
  the windows and shown only in the usage panel. It is in memory only: the
  type has no `Serialize`, and its `Debug` prints no value. Log In… and Log
  Out… run the agent in Coris's own folder, never in one of the user's.
  `AgentProcess::logout` is called only by the button of the logout dialog,
  as it logs out the whole computer.
- **More folders (`085`).** A session has `SessionInfo::extra_folders` beside
  its own; every open request names all of them. The driver keeps the list per
  session (`Driver::folders`) and refuses a file outside of it, also through a
  link. A change waits for the turn and for background work, or ends that work
  when the user says so; the driver then opens the session again (`reopen`)
  and sends its options and mode again. A folder is added by the user only,
  and must be trusted; one that is gone or no longer trusted is left out, with
  a line. `Policy::add_folder` counts it as the workspace, and its own settings
  can only make the policy stricter. Checkpoints do not cover it.
- **Typed commands (`085`).** `coris_agent::own_control` tells which control
  of Coris a message means that is only `/model`, `/login`, `/logout` or the
  like, when the agent does not offer it. The composer and the draft then send
  nothing and offer that control.
- **Permissions.** The driver first decides each request with the session's
  `Policy` (`coris_agent::permissions`, `015`), built by `coris_ui` from the
  `permissions` settings of the folder and the trusted folders, and re-sent
  on every settings or trust change. Deny rules and actions set to Deny
  refuse it, a restricted folder refuses edits and commands, Allow rules
  (every command of a line must match; substitutions never do) and the mode
  over the actions allow it with the agent's `AllowOnce`. Anything else, or
  anything uncertain, waits for the user's choice among the agent's own
  options. Answers from the settings are recorded with their reason.
  A restricted folder's own agent settings are not read (`015` FR-017):
  `McpLaunch::restricted` gives Claude Code `settingSources: ["user"]` with
  each session, and `Spawn::trust` writes a word on each folder, trusted or
  untrusted, into Codex's `CODEX_CONFIG`. Codex learns them only when it
  starts, so `AgentSessions::process_for` replaces its process first, or opens
  nothing while that process is at work. A trust change lets go of the
  folder's idle sessions; their next message opens them again.
  "Allow always" adds Allow rules to the user's settings, pinned to the
  folder.
- **What a folder brings (`091`).** `coris_project::brings` reads the files
  that Claude Code, Codex and Coris itself take hooks, MCP servers, programs
  and rules from, and starts nothing. It lists the keys known to be harmless;
  every other key counts as something that runs. Each entry has a mark, a
  SHA-256 of its content and of the scripts it names; `judge` compares the
  marks with the answers in `folder_contents`. `Shell::ask_trust` is the one
  way to a question about trust: it shows the list, reads it again after the
  yes, and saves trust and marks together. `AgentSessions` looks again before
  each start and each message (`agent_sessions::review`): with something not
  answered a session opens as in a restricted folder and its messages are
  held; when the content changed, it is opened again first. The driver, which
  can open a session by itself, looks once more (`McpLaunch::brings`). In
  Claude Code a `ConfigChange` hook of Coris keeps a change from counting
  within a turn, and `ask` rules and `Policy::guarded` make every edit of such
  a file ask. Agents the user added and sessions in a terminal are not covered.
- **Plan review** (`069`). Coris announces the ACP `plan` capability (version 2 has none: plans always come). A plan
  arrives as a `switch_mode` permission request that holds it, as a
  `plan_update` of type `markdown`, or both: `Conversation` joins them in one
  `Entry::PlanReview`. `PermissionKind::Plan` is allowed by no rule and no
  mode; only the user answers it, on the plan's card. `coris_agent::plan`
  orders the agent's choices by how careful they are, numbers the plans of a
  round and compares two. A message sent instead of an answer goes to the
  head of the queue (`MessageQueue::push_next`) before the request is
  refused, so it is the next one the agent gets. The entry is saved with the
  transcript; the comments (`PlanComments`) are saved in the session's head,
  because the window's entries are a copy the driver replaces. The window
  draws the card (`plan_card`) and the tab with the comments (`plan_tab`).
- **Code review results** (`087`). Coris starts Claude Code's adapter with
  `CLAUDE_CODE_REPORT_FINDINGS=1` (`Spawn::environment`; the entry's own `env`
  wins), so `/code-review` hands its findings over as the data of a tool call.
  Only `acp` knows that call; `Conversation` puts one `Entry::CodeReview` in
  its place. Prose is never read for findings. The driver gives each finding
  its file, only inside the session's folders, and the lines around it, by
  which `findings::place` follows it while the code moves. The state of a
  finding is not stored but worked out (`findings::states`) from what the
  user dismissed, the queue, the turns that got findings and the review
  store, so that removing a queued message, rejecting a fix or restoring a
  checkpoint needs nothing more. A turn that was asked to fix compares the
  files of its findings before and after (`SessionEvent::FixEnded`): an edit
  Coris did not record is said as such, and no state says "solved". The
  dismissals and turns (`Findings`) are saved in the session's head. The
  window draws the card (`review_card`) and the marks beside the lines and
  the walk through them (`diff_comments`); where the lines are now is worked
  out off the UI thread (`agent_sessions::findings`).
- **Between sessions** (`089`). An agent lists, reads, messages, renames and
  archives the other sessions of its workspace, and suggests tasks, with tools
  of Coris's own MCP server. It runs over the ACP connection that is already
  open (`unstable_mcp_over_acp`; `mcp::own` answers `mcp/message`): no port, no
  token, no helper program. Each opening of a session gives it a new random
  `serverId`, kept in memory and out of the traffic log, and a call belongs to
  the session whose id it came to, whatever it says. A folder that is not
  trusted gets no tools. The agent's own question before one of these tools is
  answered with "allow once", which allows nothing: `between::Between` decides
  each call from the settings, the mode, what the user allowed for this window
  and the ten messages two sessions may send each other without a word of the
  user. While it asks, the agent's call stays open, so what the agent reads as
  the answer is what happened. The driver only carries calls
  (`SessionEvent::SessionCall`, `show_step`, `end_call`);
  `agent_sessions::between` does what was decided, and `session_messages` draws
  it. Each call is an `Entry::Session` in place of the agent's own report; a
  message in the other session is an `Entry::User` whose `from` names the
  sender, never the user's words, and goes to the agent with a line that says
  so. One that cannot be delivered stays in that session's queue with its
  reason (`QueuedMessage.kept`) until the user starts it. Archiving is measured
  twice (`Loss`), when the card opens and when the user presses. Claude Code's
  own messages between sessions would go around all this and are switched off
  in every session request. "Send to Session…" (`send_to_session`) needs none
  of it: it puts a quote with its source into another message box.
- **Splitting work** (`090`). `split_work` is one more tool of that server: an
  agent proposes 2 to 4 parts and starts nothing. `between::tools` checks what
  the agent wrote; `split::Draft` is the card with the user's edits, made once
  git was read (`agent_sessions::split`); its button gives the
  `split::Split`, which is saved in the lead's head, and one new session for
  each part (`SessionInfo.part`), in its own worktree from the commit the card
  named. The setup of `065` is approved once for all. The state of a part is
  never stored: `Split::state` works it out from its session, so a restart
  finds what is true. When no part works, waits or has yet to start,
  `Split::due` says once that the results go: the last answer of each part and
  its changes since that commit, measured off the UI thread, as one
  `Entry::User` whose `results` mark it as Coris's, in the lead's chat or its
  queue. "Stop All Parts" and a restart end that; then only the user sends
  them. `split_view` draws the card, the line over the message box and both
  messages; `sessions` puts the parts under their lead.
- **Questions and forms** (`040`). Coris announces ACP form and url
  elicitation, so the Claude adapter sends AskUserQuestion as a form. The
  `acp/question.rs` module turns `elicitation/create` into a
  `QuestionRequest` (questions with options, a plain MCP form, a link, or a
  form Coris cannot show) and the driver keeps the reply handle like a
  permission: the session is `NeedsApproval` until the user answers,
  dismisses, or the turn is cancelled (the request is then withdrawn). A read-only
  side chat declines at once. The card's choices live in `QuestionDraft` and
  `FormDraft` (core), and `coris_ui::question_card` only renders them.
- **Remote turns** (`040`). A turn another device starts (Remote Control)
  shows as `user_message_chunk` and agent updates outside any prompt. Over
  version 1 the
  driver opens a remote turn on the first such update (Running, a turn
  footer at the end) and closes it on the usage report or after a quiet
  time; over version 2 the agent says when work starts and ends (`073`).
  While Remote Control is on, the idle stop never ends the adapter. Whether
  it is on is read from the adapter's answer to `/remote-control`, or its
  notice when it starts with the session (`SessionEvent::RemoteControl`).
- **Hidden local commands** (`040`). `AgentProcess::hidden` sends one of the
  agent's local commands (`/context`) without a turn: the
  answer is gathered apart, never joins the conversation, and is refused
  during a turn or when the agent does not offer the command. The adapter
  says its answer twice; the capture keeps one copy. `transcript::context_report`
  reads it for the Context popover of the composer's ring (`048`), which
  runs it each time it opens.
- **Review after the write.** Agents write at once (through the editor's
  buffer when the file is open, else the disk). Every change is recorded in
  the session's review store, from `fs/write_text_file` or from snapshots of
  edit tool calls, and kept or rejected per hunk, file or turn. The editor
  marks the lines the selected session's agent added with a 3 px gutter
  bar: `ReviewStore::agent_lines` carries each turn's added rows through the
  later turns and the current text (`coris_git::diff_texts`), off the UI
  thread, and the bar's ranges follow edits until the next recompute.
- **Review diff (`030`).** `DiffKey::Review { root, session }` is a diff
  tab built from `ReviewStore::changes()`: every change of the session, by
  file then line, each with Keep and Reject, or its decision and Undo
  (`ReviewStore::undo`). Changes stay undecided across turns; only Clear
  Conversation keeps them all. A second write in the same turn keeps the
  Kept decision of a hunk whose lines did not change. The chat's bar under
  the last turn counts the undecided changes and opens the tab.
- **Line comments (`030`).** A diff takes comments when it has an owner: a
  Review tab's session, or for a Source Control diff the one chat session
  whose working directory is the repository (`coris_agent::owner_of`; none
  when two sessions share it). `coris_agent::Comments` keeps them per
  session, saved with it; "Send to <agent>" sends every draft as one
  ordinary message (each block: path and place, the quoted lines in a
  fence, the comment), queued during a turn. Sent comments stay greyed
  while their lines still read as quoted.
- **Following (`030`).** With following on (`SessionInfo::follow`, saved),
  each tool call's ACP location (`ToolCall::line`, else the first changed
  line) inside the session's folders becomes the session's latest place
  (`coris_agent::Follow`). At most every 250 ms the editor shows it in a
  preview tab of the group right of the chat (split once if needed), with
  the line marked and the focus left where it was. Only the selected
  session moves the editor; the user's own scroll, click or key in that
  editor pauses it, and the bar resumes or stops it. Following never
  changes what is sent to the agent.
- **Worktrees.** `coris_git` creates and removes worktrees through the `git`
  CLI after the folder's trust check; `coris_agent` only names the branch
  and the directory.
- **Saved sessions.** Transcripts and review stores are saved as JSON in the
  state database and listed at once on the next start, without contacting
  an agent. A session is stored in parts (`070`, schema 13): `session_head`,
  a row per entry in `session_entry`, a row per changed file and turn in
  `session_file` and a row per background task, with the last 200 lines of its
  output, in `session_task` (`073`, schema 14). `Conversation` and `ReviewStore` mark what changed;
  `coris_agent::SaveState` copies the marked parts in steps of about 1 ms,
  and the window's `SessionWriter` makes the JSON and writes it on the
  background executor, about a second after a change, also while a turn runs.
  Quitting, closing the window, opening another workspace and a workspace
  under a new name wait for the writer. A session of an earlier Coris stays
  one row in `agent_session` until it changes; the transaction that writes
  its head deletes that row. The database is in WAL mode: a killed Coris
  loses nothing committed. Only the main connection, at start, moves the log
  into the file.
- **Terminal.** Any agent's CLI can also run in an embedded terminal, for
  features only its own interface has. This also works when an adapter breaks.
  For a chat session, `coris_agent::cli_launch` decides what the Terminal tab
  starts: the CLI's `resume` command on the session's agent id, a fresh CLI,
  or a shell. On a resume the chat hands the session off: the driver closes
  it at the adapter when offered (`session/close`) and forgets it, and the
  composer locks. When the CLI ends, the chat loads the session again and
  appends only the turns after its own copy.
- **Links, find and split in the terminal (`071`).** `coris_terminal` reads
  what the text at a cell may name (`Terminal::link_candidates`, no disk);
  `resolve` then looks for it on the background executor, only while the key
  is held. Only `http` and `https` addresses and existing files and folders
  are links. The find bar counts on the background executor
  (`Finder::count`) with the matcher of `coris_project::search`; the current
  match is the terminal's selection. `TerminalGroups` holds which terminals
  share the view and their widths, for the window's life only. A command is
  typed only where `Terminal::at_prompt` holds, so no agent's CLI or other
  program receives it; Run Active File asks for the folder's trust as a task
  does.
- **Dialogs and toasts.** Spec `013`. Every dialog is built on one frame in
  `coris_ui/src/dialog.rs` (level, icon, default button with the focus ring,
  footer); a new dialog is a function there, not a new shape. Messages inside
  the window go through `coris_ui/src/toast.rs` (`toast::show`), never the
  component library's notification: at most three show, an error stays until
  dismissed, and they wait while a dialog is open. System notifications
  (below) are separate and unchanged.
- **Notifications.** `coris_agent::notice_for` decides from a session's old
  and new state, whether it is on screen and whether the window is active,
  when a system notification is sent: approval needed off screen, a turn
  that ends or fails in the background. The text names the agent and the
  folder, never the session's title or anything from the conversation.
- **Merged worktrees.** At start and after each refresh or fetch, the
  worktrees of sessions that are not in a turn are checked when their folder
  has `sessions.remove_after_merge` on: a worktree whose branch is merged into
  its base (`coris_git::Repository::is_merged`, read through `git2`) and that
  has no changes is removed through the `git` CLI; the branch is kept.
  When its pull request is merged (`074`), Archive treats a squashed branch as
  merged too, if git finds no commit the merge did not take (`left_over`).
- **Chat details (`028`).** Coris keeps a per-session message queue
  (`coris_agent::queue`): one message goes out per finished turn, and a
  stop pauses it. Steering goes through the agent's `_session/steering`
  request when it advertises it, and falls back to a prompt. Edit forks the
  session at the cursor the agent announced before a message
  (`session/fork`); Clear closes the agent session when offered and opens a
  new one for the same Coris session, after saving a read-only
  "(before clear)" copy. Compaction updates are mirrored with the context
  used before and after. A prompt is built from parts (`compose_prompt`):
  quotes, text, attachments and mentions, as embedded context or links
  according to the agent's prompt capabilities. Mentions are read at Send
  (`resolve_mention`); `coris_git::Repository::diff_to` gives the changes
  and `coris_terminal::Terminal::last_lines` a terminal's output.
  Transcript export (`transcript::to_markdown`) comes from Coris's own copy.
- **Side chat (`029`).** A question beside a session forks it at the
  latest position (`session/fork` without a cursor) and sets a mode that
  reads or asks (`SessionModes::side_mode`); with no such mode the side
  chat is not offered. The driver keeps the fork read only: Edit, Command
  and Other permission requests and `fs/write_text_file` are refused
  before the policy. The fork lives in `AgentSessions.side`, apart from the
  list, alerts and saved sessions; closing it closes and deletes the agent
  session (`session/close`, `session/delete` when offered). Keep moves it
  into the list as an ordinary session and lifts the read-only rule.
- **Drafts (`031`).** The commit box's sparkle, Git › Draft Commit
  Message and the Create Pull Request dialog draft text in a hidden session
  of the agent for drafts (`chat.draft_agent`, else the first installed chat
  agent). `AgentProcess::open_draft` opens it read only with the deny-all
  policy, so every permission request and file write is refused without a
  card, and chooses a mode that reads or asks (`SessionModes::side_mode`)
  before the prompt; with no such mode the draft fails. The prompt holds
  only the staged diff (or every change) and recent subjects, or the
  branch's commits since the merge base, their diff and the pull request
  template, each diff cut at about 16,000 bytes. The session lives in
  `AgentSessions.drafts`, apart from the list, history and saved sessions,
  and is closed (and deleted when offered) as soon as the draft ends or
  stops; nothing of it is saved. Text streams into the field; Coris never
  commits or pushes it by itself.
- **Sub-agents (`049`).** Coris announces ACP's draft `subagents` client
  capability (read in `acp.rs` only). The agent then reports each sub-agent
  as a child session: `subagent_update` on its parent (title, type, state,
  whether it can be cancelled alone) and `session_message` for its task and
  answer. The driver keeps `children` (child id → root session), filled even
  while a history replays unseen; a child's tool calls, messages,
  permission requests, questions and file requests go to its root, its
  calls marked with the child as their parent, and never start a turn. Each
  sub-agent is one tool call entry of the root's `Conversation` with a
  `Subagent` (kind, task, prompt, state, answer, messages). Stop sends
  `session/cancel` for the child alone when it can be, else cancels the
  turn. Adapters without the capability still mark calls with
  `_meta.claudeCode.parentToolUseId` (`037`), which gives the same model.
- **Background tasks (`073`).** What the agent leaves running comes from the
  `background` list of a version 2 session: a command, a monitor or another
  call, never read out of text. `coris_agent::tasks::TaskList`, one per
  session, holds each task's state, times and at most the last 1 MB of its
  output; the driver keeps a list without output, for the idle stop and for
  Stop. Stop sends `terminal/cancel` or `tool_call/cancel` for that task alone.
  Coris reads no output file: the agent sends the text. An end without a
  result is "Ended", never "Finished". End session, Clear and the like send
  `session/close`, since the process is shared and the work would go on; the
  questions before them name the tasks (`tasks::ending`). `background_tasks.rs`
  draws the card, the composer's chip and the list, redrawn for output at most
  ten times a second. `task_output.rs` is the read-only tab: a `TerminalPane`
  over `Terminal::output`, the emulator without a program, so links and find of
  `071` work while keys, pastes, replies and clipboard writes go nowhere. The
  protocol log holds a task's name and output by their length only, and a
  notification holds neither.
- **Turns the agent starts (`073`).** Work that starts over version 2 with no
  prompt of Coris open is a turn like any other, with an `Entry::SelfStarted`
  line: Running, the queue, Stop and the same `Policy`.
- **MCP servers (`051`).** `coris_agent::mcp` owns the model; ACP's
  `McpServer` stays in `acp.rs`. `mcp.servers` is read from the User,
  Workspace and Project layers and merged by name: the nearest level's
  entry wins, and a nearer `{ "name", "enabled": false }` turns an outer
  one off (`merge`). A server runs only when trusted: its `trust_key` (level,
  file, name, command and arguments or URL, environment and headers as
  written) lives in the SQLite `mcp_trust` table, never in a settings file,
  so any change asks again. Settings › MCP servers (`mcp_view.rs`) lists
  the tools by starting each trusted server alone (`probe`, on a background
  thread, with a timeout and a masked log); probes and logs are kept per
  window. On each settings, folder or trust change the shell computes each
  folder's `McpLaunch` (`launch`: enabled, trusted, every `${env:NAME}` set
  from the login environment, command found on the login `PATH`) and hands
  it to `AgentSessions`, which passes it on `session/new`, load, resume,
  fork and clear and records the list with the session (`SessionInfo.mcp`)
  to show "Servers changed". The driver drops HTTP and SSE servers the
  agent's `mcpCapabilities` do not accept; over version 2 of the protocol
  that is every SSE server (`073`). Unticked tools go to Claude Code
  as `_meta.claudeCode.options.disallowedTools`; for other agents the
  driver refuses a permission request for them before the `Policy`,
  matching `toolName` or the title forms `mcp__<server>__<tool>`,
  `<server>/<tool>`, `<server>.<tool>` and `<server>: <tool>` (research R3).
  Add server is a mode of the palette, as Clone Repository is.
  - **The browser (`088`).** Coris has no browser of its own: Add server's
    first type fills in Playwright's server, and `mcp::browser` holds what is
    particular to it: the request "Check in Browser" writes, which servers can
    be the browser, which options reach the user's own accounts, what a press
    of the check finds (`Offer`), and what a refused connection says. A server
    is the browser by the user's word only, kept by its `trust_key` in the
    SQLite `mcp_browser` table, so a changed command is a browser no more.
    `coris_ui::browser_check` puts the request into the message box, never
    sends it, and draws what stands over the box: the offer, a server that is
    not trusted or cannot start, an app that stopped or does not answer.
  - **In a session (`052`).** `/mcp` opens a popover over the composer
    (`mcp_popover.rs`, state in `SessionView.mcp`). Claude Code loads
    `<folder>/.mcp.json` and its own settings itself; Coris never reads,
    writes or approves them and never sees their tokens. The status comes
    from the agent: `mcp()` always asks the adapter for the raw
    `system/init` message (`_meta.claudeCode.emitRawSDKMessages`), which
    arrives as `_claude/sdkMessage` at the start of each turn and becomes
    `SessionEvent::McpInit` (servers, status, source, tools; not sent over
    version 2, `073`, so the tools are a number without names), and from a
    hidden `/mcp` (the hidden-command path of `040`, zero model tokens)
    whose Markdown gives the errors. Reconnect, Turn off and Turn on for
    this session are hidden `/mcp reconnect|disable|enable <name>`, run
    after a turn when one is live. Their titles are dropped
    (`hidden_only`) so a session is never named "/mcp". Sign-in is the
    adapter's URL elicitation "Authenticate with MCP server <name>":
    with the popover waiting (`PendingSignIn`) the request is accepted
    and opened at once and not drawn as a card; unrequested, it is the
    usual link card with sign-in texts. `elicitation/complete` reads the
    servers again. A failure the adapter reports in an agent message
    (`_meta.claudeCode.kind = mcpServerStatus`) is `SessionEvent::McpNotice`,
    not conversation text. An agent without `/mcp` lists what Coris
    passed, with no status. Parsing lives in `coris_agent::mcp::session`.
- **Suggested next message (`059`).** Coris declares ACP's unstable
  `session.promptSuggestions` client capability (text only) at `initialize`,
  but only when `chat.suggest_next` (user only, on by default) is on as the
  adapter process starts (`Spawn::suggestions`). Each `session/new`, load,
  resume, fork and Clear opened while the setting is off, and every side
  chat's fork, carries `_meta.claudeCode.options.promptSuggestions = false`,
  so Claude Code makes no extra request; the driver's flag follows the
  setting through `AgentProcess::set_suggestions`. `acp.rs` reads
  `prompt_suggestions_update` as the first suggestion made of text alone
  (an empty list, or none, withdraws it) and the driver forwards it as
  `SessionEvent::Suggestion`, dropped for child sessions and replays.
  `coris_agent::suggestion::NextMessage` holds it per session in
  `SessionView`, never in `SessionInfo`, so it is not saved or logged, and
  decides when it shows (empty composer, no live turn, no queue, no waiting
  request, setting on, not dismissed). Sending, a turn starting, Clear and
  turning the setting off end it. The composer draws it as one grey line
  with a Tab key; Tab (captured `IndentInline`) or a click inserts it as one
  undoable edit, and Esc dismisses it until the next one.
- **Checkpoints, rewind and fork (`064`).** Before each prompt of a chat
  session of the list in a git work tree, the driver saves a checkpoint on
  a helper thread (`coris_git::checkpoint::save`) and sends the prompt once
  it is done; a failure is a notice and the prompt still goes. A checkpoint
  is a commit on `refs/coris/checkpoints/<session id>` whose parents are the
  previous checkpoint and HEAD, its tree the working copy with untracked
  files and without ignored ones. It is written with `git2` into an index
  held in memory (loaded from `.git/index`, never written back), so no hook,
  filter or fsmonitor runs, and the user's index, HEAD, branch and stash
  stay as they were: a deliberate exception to "writes go through the git
  CLI", justified in `specs/064-checkpoints-fork/plan.md`. Restore writes
  only the files that differ between two checkpoint trees, never
  `git checkout`. The checkpoint's id is saved on the user entry.
  Coris declares ACP's `session.rewind`; cursors carrying the rewind
  capability go to `Entry::User.rewind_cursor` (not saved). Edit in place
  and Restore › Conversation send `AgentCommand::Cut`: the driver forks the
  conversation aside first when the agent can (kept for Undo and Fork it),
  sends `session/rewind` and folds the entries from the message on into one
  `Entry::Restore` (the Earlier attempt; `Change::Truncated` tells the UI).
  The next prompt ends Undo; Undo re-attaches to the fork aside with
  `session/load`/resume. Fork from here makes a branch and worktree at the
  checkpoint's HEAD, writes the checkpoint's tree onto it, then forks the
  agent's conversation at the cursor with the new cwd, or starts a new
  session whose first message carries Coris's summary of the transcript
  (`transcript::fork_summary`, `OutgoingMessage.context`). Forks keep
  `SessionInfo.parent` and are listed under it. The UI flow lives in
  `agent_sessions/checkpoints.rs`; deleting a session deletes its ref.
- **Worktree setup, Run and Archive (`065`).** `coris_project::worktree_config`
  reads a folder's `.coris/worktree.toml` (`[setup].copy`, `[setup].run`,
  `[run]`), copies paths that stay inside the folder, and gives `[run]`
  commands ports (from 8080, free and unique among running commands, kept
  per working copy and command). `coris_project::worktree_setup` holds the
  steps and runs a command through `/bin/sh -c` (`cmd /C` on Windows) with
  the login environment. Commands run only in a trusted folder and after
  the user approved that exact list, kept in the state database's
  `worktree_commands` table (never a settings layer); a changed list asks
  again. A session on a new worktree (or a fork's) holds its messages while
  `coris_ui::worktree_run` runs the steps off the UI thread and draws a card
  with Retry, Skip and Stop. Run starts a command in a task terminal named
  "Run" with `PORT` set; runs stop when the session ends, closes, is
  archived, or the window quits. While one runs, Coris opens and closes a
  connection to its port to know whether it listens (`port_answers`, `088`). The merge sweep records merged sessions,
  which offer Archive (stop runs, `git worktree remove`, `--force` only when
  the user ticks losing changes, `git branch -d`, then done). Reopen attaches
  a worktree to the session's branch again (`git worktree add <path>
  <branch>`) and sets it up; a reopened worktree is not swept again.
- **Parallel attempts and Compare (`066`).** New session's "+ agent" adds
  up to three more attempts of the task (New worktree only). Each attempt
  gets its own branch (`-b`, `-c`, `-d` after the typed one,
  `attempts::attempt_branches`) and worktree from the same base, its setup
  (`065`) and the same first message; one that fails to start does not stop
  the others and is listed in its group with the reason. `SessionInfo.attempt` (`AttemptOf`: group, letter, base
  commit) is saved with the session; the Sessions sidebar lists a group's
  attempts together under "▾ <title>". Compare (`coris_ui::compare_view`,
  `CenterTab::Compare`, one at a time) reads each worktree's changes since
  the base with `Repository::diff_to` off the UI thread, the last test run
  (the agent's own test command, a task run in the worktree, or a run of the
  Tests view there), the turns'
  time and the tokens the agent reported. It reads again, one read at a
  time, when an attempt's state changes or its agent edits a file. A file
  opens in `coris_ui::compare_file`: read-only base, A and B on the merge
  editor's panes (`coris_ui::synced_panes`), every chunk level
  (`MergeLayout::of_chunks`). Keep clears the kept session's `attempt`,
  archives the others through `065`'s archive steps (branches kept, a
  worktree with uncommitted changes kept) and opens the kept session's
  Review diff, or its worktree's changes when the review is empty. Nothing
  is merged.
- **Credentials.** Coris stores none. Each agent's CLI handles its own login;
  the protocol log is redacted and kept in memory only. The one exception
  (constitution 1.1.0) is an MCP server's secret, allowed only in the OS
  keychain; `051` uses `${env:NAME}` references and stores nothing.

### Tasks

Spec `033`. The Tasks view of the right sidebar lists what each workspace
folder already defines and runs it on the user's click.

- **Listing reads files only.** `coris_project::tasks::list_folder` parses
  `Cargo.toml` (and `.cargo/config.toml` aliases), `package.json`, `justfile`,
  `Makefile`, `Taskfile.yml`, Compose files, `deno.json`, `pyproject.toml`,
  `composer.json`, and finds Terraform directories (up to three levels deep,
  ignored paths skipped). It starts no program: a test lists a folder with
  stub tools on the `PATH` and checks none ran. Source files at a folder's
  root are listed again 300 ms after the watcher reports a change, and so are those in
  `.cargo` and `.vscode`.
- **Worktrees.** The linked worktrees the git panel lists after a folder
  follow it in the Tasks view too, each read from its own files and run in
  place, under the trust and the shell setting of the folder.
- **Tool-listed sources.** Gradle, Maven, Rake and Mix can only be listed by
  running the tool, which runs the folder's build scripts. That happens on
  Refresh only, in a trusted folder or after the "Trust and continue" dialog
  (`tasks::list_with_tool`: no shell, stdin closed, the login environment, a
  60 s limit, the wrapper script only when it is a file of the folder). The
  result is saved in `task_cache` and shown on later starts without running
  anything; a changed build file reads "May be out of date".
- **A run is a terminal.** Run opens a terminal tab with `<shell> -c
  <command>` in the source's directory; `tasks::RunList` tracks the running
  runs and the ten newest finished ones for the window's life. Stop
  interrupts the terminal's process group and kills it five seconds later
  (`coris_terminal::Terminal::interrupt`, `kill`). The first run in a folder
  that is not trusted asks; a task marked "asks first" (Terraform `apply`)
  is confirmed with its command and directory.
- **`tasks.json` (`076`).** `tasks::vscode_tasks` reads `.vscode/tasks.json`,
  the first source of a folder. What Coris cannot do disables a task with the
  reason; `runOn` is not looked at. `tasks::Values` fills in variables: a
  value that is not made of plain characters goes to the command in a variable
  of its environment (`CORIS_TASK_n`), never as text a shell reads, and is
  refused where the command hands its text to another interpreter (`sh -c`,
  `ssh`). Rows and messages show the command as the file has it.
  `coris_ui::task_prompt` asks for inputs; the answers live until the run
  starts.
- **Tasks that need others (`076`).** `tasks::Chain` is planned before
  anything runs, which finds circles and missing tasks, and says after each
  end what may start and what will not. `coris_ui::task_launch` does so; a
  terminal that starts later does not take the focus.
- **Problems (`076`).** Each run's terminal hands a copy of its bytes to a
  thread (`coris_terminal::output_tap`: 8 MB may wait, more is left out and
  the run's row says so), where `problems::Reader` reads lines with the
  task's matcher or, for a task that names none, the strict built-in forms
  of Rust, TypeScript, ESLint, GCC and Clang, and Go. Matchers have VS Code's
  format; a pattern the `regex` crate cannot run, which is linear in the
  text, is refused with the reason on the task's row. Updates reach the
  window through a channel of 16; the terminal waits for neither.
- **A failure reaches an agent only on the user's action.** "Run and send
  failures" sends `coris_agent::task_failure_message` (command, exit code,
  place, at most the last 200 lines and 16 KB) to the target session
  (`coris_agent::task_target`) through the queue; "Send to agent" only fills
  that session's composer. The output goes nowhere else.
- The Terminal menu's task items open the quick pick on "Run Task: …",
  "Show Running Task: …" and "Stop Task: …" commands the shell adds for the
  listed tasks and the running runs.

### Tests

Spec `077`. The Tests view of the right sidebar and marks in the editor run
one test or many, of Cargo, Vitest and Jest, and show each result.

- **Finding reads files only.** `coris_project::testing::list_tests` parses
  the source files that are not ignored, on four threads, and starts no
  program: a test checks it with stub tools on the `PATH`. Rust modules are
  followed from each target's root, so a test has the name Cargo gives it. A
  folder is read when the Tests view or a file that may hold tests is first
  opened. Tests that only a run tells of (macros, `it.each`) join the list
  then.
- **Following a folder.** `Watcher::watch_tree` follows every directory with
  files that are not ignored: one recursive watch on macOS, which allows few
  paths, and one watch for each directory elsewhere, so that `target/` and
  `node_modules/` cost nothing. A listing after a change parses again only
  the files that changed.
- **A run is a run of a task.** `testing::commands` gives the commands that
  run what was picked and nothing else; each gets a terminal and a row under
  RUNNING AND RECENT, asks for trust as a task does, and Stop ends it the
  same way. Names from the folder that are not made of plain characters go
  into the command through variables, as in `tasks.json`.
- **Results come from the output.** The thread that looks for problems also
  feeds `testing::Reader`. Cargo's text is read as it is; for Vitest and Jest
  a reporter of Coris, written to its data folder, prints each event as a
  terminal sequence that no terminal shows. What was read is compared with the
  tool's own sums, and a difference is told. `testing::Results` keeps them
  for the window's life, and marks them out of date when a file of the
  package changes. Test output is not logged or saved.
- **Marks in the editor.** The column of the agent bar is wider in files with
  tests; `coris_ui::test_marks` draws the bar, the marks and the text of
  failures over it. A result never moves the code.
- **A failure reaches an agent only on the user's action.** "Send failures"
  and "Send to agent" fill the message box of the target session with
  `coris_agent::test_failures_message` and send nothing.
- **After a turn (`082`).** Off until the user turns it on for a folder, in a
  dialog that names the commands. The choice is a row of the state database
  that goes with the folder's trust; no settings layer has it.
  `coris_ui::after_turn` holds the one `testing::Turns` of the app (a GPUI
  global), since at most one run that a turn caused goes on in all windows.
  When a turn starts in a working copy, its files are listed as the base; at
  the end they are listed again, and the difference gives the packages, so
  what a command wrote counts and what Git ignores does not. A new turn there
  stops the run and keeps the base. A run opens no tab and tells its state in
  one line of the transcript (`Entry::Tests`), which the agent never gets.

### Timeline

Spec `034`. The Timeline view of the right sidebar shows the history of the
active file (or the pinned one), newest first, from three sources merged in
`coris_workspace::timeline` (equal times: commits, agent edits, saves).

- **Git history reads, never runs.** `coris_git::Repository::file_log` walks
  the commits from HEAD with `git2`, 50 at a time; a commit is listed when the
  file differs from every parent's (a merge that kept one side is left out),
  and a commit that adds the file by a rename continues with the old path.
  `file_at` reads a blob raw. No `git` process, hook or filter runs; a test
  with failing hooks and filters checks it. The repository is the one that
  holds the file (`Repository::discover`), so worktrees, nested repositories
  and submodules answer for their own files.
- **Agent edits come from the review stores.** `ReviewStore::file_edits`
  gives one edit per turn with its first before and last after; the time is
  the turn's end. They live with their session and go when it is deleted.
- **Local history.** The user's saves and auto saves (not an agent's write
  through a buffer) are kept in `local-history.sqlite3`: path, time and text
  only, at most 50 per file and 30 days, none over 1 MiB, 256 MiB in all,
  the oldest dropped first. `LocalHistory::record_all` takes many saves in
  one transaction and prunes once, for Replace in Files.
- A click compares an entry with the one before it in the shown list (an
  agent edit, with its own before) in a `DiffKey::Texts` tab; Restore
  Contents replaces the buffer as one undoable edit and writes nothing. The
  filter is kept in the workspace layout.

### Updates

Specs `045` and `047`. The deciding and verifying live in
`coris_workspace::updates`; `coris_ui::update_model` holds the one
`UpdateModel` of the app (a GPUI global), and every window's title bar
(the Update button), banner and Settings › General render its
`UpdateState`.

- **Install kind.** `InstallKind::current()` decides once per start, from
  the running executable with links resolved, whether this install may
  replace itself: a macOS `.app` in a writable folder (`MacApp`) or a Linux
  `coris.app` folder (`<folder>/bin/coris`, the tarball's layout) whose
  parent is writable (`LinuxApp`, spec `056`). Everything else is `Announce`
  and only shows "Coris X is available · Release notes": a
  `managed-by-package-manager` file beside the binary (for a distribution's
  own package), a binary under `/usr`, a read-only or translocated location,
  a source build (which also never checks on its own).
- **Flow.** The model reads GitHub's release list with `curl` (10 s after
  start, then every 6 hours, while "Check for updates automatically" is on;
  any time on "Check now"), picks the newest release of the channel and
  offers it with the title bar's Update button. Only a press on Update
  downloads its asset, `SHA256SUMS.txt` and `SHA256SUMS.txt.minisig` into
  `<data>/update/download/`, verifies the signature, the signed comment
  `coris vV` and the hash, and moves the files to `<data>/update/ready/`
  with `ready.json` naming the install that owns them, then runs the
  "Restart to update" flow at once. Anything that fails is deleted; a kept ready folder is verified again at every start. The user's
  choices (24 h dismissal, skipped and failed versions, last check) are the
  `update_state` row of the state database.
- **Helper.** "Restart to update" (the quit flow, then mode `restart`) or a
  quit with an update ready (mode `quit`) stages the new app next to the old one,
  writes `pending.json` and starts a copy of the running binary as
  `coris --update-helper <pending.json>`. It waits for Coris to exit (end of
  file on its stdin), swaps the app under `swap.lock`, keeps the old one as
  `<target>.previous`, then starts the new one (`restart`) or asks it for
  `--version` (`quit`); a new version that fails at once is rolled back.
  `update-result.json` tells the next start what happened; leftovers of a
  cut-off swap are cleaned before the first check.
- **Keys.** The minisign (Ed25519) public key is `assets/update/coris.pub`,
  built into the app; the secret key is the repository secret
  `MINISIGN_SECRET_KEY`, used only by the release workflow, which signs
  `SHA256SUMS.txt`, creates a draft, checks it with
  `scripts/verify-release.sh` and publishes it once CI has passed on the
  tagged commit. Coris sends no
  credentials: the only requests are the release list and the asset downloads.
- **macOS identity.** Release builds are signed with a self-signed code
  signing certificate (secrets `MACOS_SIGNING_P12`, `MACOS_SIGNING_PASSWORD`)
  instead of ad hoc: macOS matches privacy permissions and App Management by
  the designated requirement, which for an ad hoc signature is the binary's
  hash and so changes with each update; with the certificate it is the bundle
  id plus the certificate and stays the same. It is not a Developer ID, so the
  first install still needs "Open Anyway". Local builds stay ad hoc.
- **Banner.** A banner (`banner.rs`, spec `013`) has a place: the window,
  a region or a panel; a panel banner is inset and has no ×. The window banner has an info variant with an action and a ×
  next to the warning one: "Coris X is ready to install · Restart to update",
  "Coris X is available · Release notes", and "Update to X failed" (warning).

### Linux install

Spec `056`, after Zed's install script. The only Linux release asset is
`coris-<v>-linux-x86_64.tar.gz`, one `coris.app/` folder (`bin/coris`, the
launcher entry, the icon, the license), built from one binary on the pinned
`ubuntu-24.04` runner, so it needs glibc 2.39 at most (Ubuntu 24.04+,
Debian 13+, Fedora 40+); `ubuntu-latest` would raise that floor with each
runner image.

- **Script.** `assets/site/install.sh` (POSIX `sh`) is served by GitHub Pages
  at `https://shoaldev.github.io/coris/install.sh`. It finds the newest
  release of `CORIS_CHANNEL` (`stable`, `preview`) with GitHub's API, checks
  the asset against `SHA256SUMS.txt` and the unpacked `--version`, then
  replaces `~/.local/coris.app` (Linux; with `~/.local/bin/coris` and a
  launcher entry whose `Exec=`/`Icon=` are full paths) or
  `/Applications/Coris.app` (macOS) through `<target>.previous`, the name the
  updater's helper uses. No root, no shell file edited. `CORIS_BUNDLE` points
  it at a local archive, for the release checks.
- **Updates.** A `LinuxApp` update unpacks the tarball with `tar`/`flate2`
  next to the folder, checks the single `coris.app` and `bin/coris
  --version`, and the helper swaps the whole folder (see Updates). The
  launcher entry lies outside it: at start `updates::rename_launcher` moves an
  entry with the app id used up to 0.1.0-alpha.23 to `dev.shoal.Coris`, whose
  icon the new folder holds.
- **Checks.** `scripts/check-install.sh` runs the script on the build's
  tarball as a normal user in clean `ubuntu:24.04` and `fedora:43`
  containers (the folder, the link, the entry, `coris --version`, a second
  run, a refused channel, a tampered file, nothing written outside the home);
  each macOS build job runs it on its zip. Either failing stops the release
  before the draft. CI runs `shellcheck` on both scripts.
- **Site.** `site/` holds the home page and the docs (`site/content/docs`):
  Fumadocs on TanStack Start, every page rendered to HTML at build time, no
  server. `.github/workflows/pages.yml`, started by the release workflow on
  `main` after publishing, builds it, adds `assets/site/install.sh`, deploys
  both and checks that the live script is the committed one. The AppImage, `.deb`, `.rpm` and the apt/dnf
  repository of specs `046` and `054` are gone.

### The `coris` command

One program is both the app and the command (`058`). `crates/coris/src/main.rs`
picks the role: `--app` and `--app-for-command` (hidden), or a start from the
Finder or the Dock, are the app; anything else is the command.

- `coris_workspace::command` holds everything without a window: `args` reads
  the arguments, `route` decides which window does what, `channel` is the
  socket, `link` the link on `PATH`.
- **At most one Coris per user data folder.** The app takes the lock
  `<user data folder>/run/lock` before it opens the database, and binds
  `run/coris.sock`; the folder has mode 0700, so only the user can connect. The
  lock goes with its process: a crash leaves nothing to clean. A debug build
  uses a data folder of its own (`coris-dev`, `Coris Dev`), so that `cargo run`
  works beside an installed Coris.
- A command that finds no running Coris starts the app in a process group of
  its own (`open -n` on macOS) and then sends its request as to any other. A
  source build becomes the app itself.
- One connection is one command, one JSON object per line. With `--wait` it
  stays open until the tabs are closed; either side sees the other end.
- `coris_ui::commanding` handles the requests one after another on the UI
  thread. While the user is asked whether to quit they are held: handled after
  Cancel, sent to the next Coris after a quit.
- Terminals and agents get `CORIS_EXE` and `CORIS_WINDOW`, and the program's
  folder on `PATH`: `coris` there acts on its own window with nothing
  installed. Agents also get `CORIS_AGENT`, and what they open takes no focus.
- `coris_ui::command_link` installs the link: `~/.local/bin/coris` on Linux,
  `/usr/local/bin/coris` on macOS, where `osascript` asks for the password that
  Coris never sees. The state is read from the files each time; only a link to
  a Coris is ever replaced, and only the one that starts this copy removed.

## Milestones

| | Scope | Done when |
|---|---|---|
| M0 | Workspace of crates with their boundaries, empty window, CI, docs | **done** |
| M1 | Multi-folder workspace, Files tab, layered settings, saved layout (Settings › General with its scopes **done**, `014-settings-general`; Settings › Git **done**, `026-settings-git`) | a folder opens and its tree can be browsed (**done**) |
| M2 | Editor: tabs, edit, save, highlighting, search, LSP with per-project switch (editor tabs, edit, save, highlighting **done**, `018-editor`; workspace search **done**, `010-search`; include/exclude patterns, Find in Folder on every folder and seeding from the editor **done**, `055-find-in-folder`; language servers built, `019-lsp`, with the walk-through on real rust-analyzer and taplo still to do; install offers and more languages built, `053-lsp-install-prompt`, walk-through still to do) | completion and diagnostics from rust-analyzer |
| M3 | Terminal: PTY, tabs, agent CLIs (**done**, `020-terminal`) | `claude` runs inside the app |
| M4 | Source control: status, diff, hunk staging, commit, branches, sync (**done**: status, stage, commit, sync on real repositories, `004-git-panel`; diff view, hunk staging, branch switch and create, `021-source-control-review`) | a full commit without leaving the app |
| M5 | Commit graph (**done**, `005-git-graph`: graph, action bar, repository selector and branch filter; tag, merge, reset, fetch and find from the graph, `023-graph-git-operations`; stashes and tags, `024-graph-stashes-tags`; interactive rebase, `025-interactive-rebase`; merge editor, `032-merge-editor`; branch menu and Drop Commit, `038-graph-branch-menu`) | smooth on a repository of 100,000 commits |
| M6 | Agents over ACP: chat, permissions, diff review, parallel sessions, worktrees (built, `027-agent-sessions`; two sessions side by side in a split, `011-split-view`; the side-by-side check with the real adapters is still to be walked through) | Claude Code and Codex run side by side |
| M7 | Command palette, keymap, themes, packaging for macOS and Linux (command palette **done**, `008-command-palette`; the file's and the workspace's symbols from `019-lsp`; keymap **done**, `017-settings-keymap`) | installable builds |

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
