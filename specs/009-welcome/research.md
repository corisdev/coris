# Research: Welcome screen

Decisions taken while planning `009-welcome`. Each names what was chosen, why, and what was set
aside. The spec's open questions were settled on 2026-12-14 (spec › Clarifications).

## R1. What already exists

**Decision**: build on what `001`, `014`, `027` and `035` already ship, and add only the screen and
the clone path:

| Need | Already there |
|---|---|
| Open a folder or a workspace file | `startup::open_path`, `Shell::open_folder_dialog`, `open_workspace_dialog`, `open_path_or_notify` (asks about unsaved files, warns on failure) |
| Recent list | `StateStore::recent(limit)` / `touch_recent` / `forget_recent` (SQLite), `RecentWorkspace { key, path, name, folder_count, opened_at }` |
| US1.4 startup | `startup::reopen_last` honors `startup.open` (`Last`/`Welcome`), drops entries that no longer open, falls back to an empty `Workspace` |
| Agents found | `coris_agent::Registry` over `CommandLookup` (file checks only, FR-009), rebuilt in `Agents::rebuild_registry` when the login environment arrives |
| Path written with `~` | `settings_view::short_path` |

**Missing**: the `Shell` renders the sidebars and center even when `workspace.projects` is empty;
there is no welcome view, no clone in `coris_git`, no install guides, and Help › Welcome (tagged
`009-welcome`) has no handler.

**Why**: Part A and Part B can land together: the real stores exist, so sample data is needed only
for the visual check (R9).

## R2. Where the welcome screen lives

**Decision**: a new view module `crates/coris_ui/src/welcome.rs` rendered by the `Shell` in place of
the sidebars-and-center row while `self.workspace.projects.is_empty()` (the *welcome condition*).
The title bar and status bar stay, in reduced forms (R3). It is not a center tab and not a window of
its own.

**Why**: opening from the welcome screen must reuse `open_workspace` (layout restore, settings
layers, unsaved-files flow), which lives on the `Shell`; a second window or root view would duplicate
that wiring. The palette overlay (needed by R6) is already a `Shell` child.

**Alternatives**: a separate root view swapped in `main.rs` (two places own the workspace); a
`CenterTab::Welcome` (the spec says there are no sidebars, and a tab could be closed or split).

**While the welcome condition holds**: actions that need a workspace (New Session, terminals,
split, Find in Workspace, Show Graph, file and diff actions) are not registered, so their menu items
and palette commands are disabled as `035` R2 already does for unregistered handlers. Open Folder…,
Open Workspace from File…, Open Recent, the palette, Settings, About and Quit stay. Opening Settings
shows the Settings screen as the body (`CenterTab::Settings`); closing it returns to the welcome
screen. So the body is the welcome screen when the condition holds **and** the center tab is not
Settings.

## R3. Title bar and status bar on the welcome screen

**Decision**: `title_bar::render` takes the welcome condition and then draws only the command center
text "No workspace open" in `muted` (no back/forward, no sidebar toggles). `status_bar::render` draws
only "Ready" on the left.

**Deviation**: `Welcome.dc.html` (unchanged since `c6021cd`) still shows the Coris mark in the title
bar, but design commit `10401d7` ("Remove the logo from the title bar") removed it from every other
screen and the code followed (`agent_sessions.rs` test "The title bar has no workspace chip, counters
or mark any more"). The title bar stays mark-free; recorded in the spec's Deviations table.

**Why**: one title bar across screens; the welcome file was simply not touched by that design pass.

## R4. Layout and sizes

**Decision**: the column follows `Welcome.dc.html`: `max_w(720)`, `w_full`, padding 40 × 24, gap 28,
centered in a row that clips. New `theme.rs` constants: `WELCOME_MAX_WIDTH = 720`,
`WELCOME_PAD_Y = 40`, `WELCOME_PAD_X = 24`, `WELCOME_GAP = 28`, `WELCOME_LOCKUP_MARK = 52`,
`TEXT_WELCOME_LOCKUP = 34`, `TEXT_WELCOME_TITLE = 26`, `WELCOME_BUTTON_HEIGHT = 36`,
`WELCOME_RECENT_ROW = 52`, `WELCOME_AGENT_ROW = 40`, `WELCOME_AGENT_NAME_WIDTH = 110`, card radius 8,
section label 11/600 with 0.06em tracking (existing section-label constants reused where they match).
Colors are existing tokens (`FOREGROUND_BRIGHT`, `MUTED`, `PRIMARY`, `SUCCESS`, `AGENT`, `PANEL`,
`BORDER`, the chip tokens of the sessions sidebar).

The lockup is `assets/brand/coris-mark.svg` at 52 plus the text "coris" in the code font at 34/600,
letter-spacing −1.1, as the design draws it (the lockup SVG is not used: the design sets the word as
text in the code font).

Long names and paths use `truncate()` on a `min_w_0` column (edge case: ellipsis, no wrap).

## R5. How many recent rows

**Decision**: read `StateStore::recent(10)` (the limit of File › Open Recent, `035` R6:
"at most 10"), then show as many as fit: `fit_rows(available, fixed, row) = clamp((available − fixed) /
row, 1, len)`, where `available` is the window's content height and `fixed` the height of everything
else in the column (lockup, heading, buttons, labels, agents card and note, gaps, padding), all from
theme constants. The list is hidden when empty (edge case). A pure function with unit tests in
`welcome.rs`.

**Why**: the spec says the list shows "the most recent ones that fit" and older ones are not shown; a
scrolling list or a clipped row would contradict that.

**Alternatives**: a fixed count of 3 as in the design (wastes space on tall windows); scrolling the
column (the design never scrolls).

## R6. Clone repository (Q1 → B)

**Decision**, as VS Code's *Git: Clone*:

1. Clone repository opens the command palette in a new **clone prompt** (`Palette::show_clone`, like
   `show_recent`): placeholder "Repository URL", no list but one row "Clone from URL <text>" while
   the text is a URL `coris_git::repo_name_from_url` accepts, and a muted hint row otherwise.
2. Enter closes the palette and opens the system folder dialog (`PathPromptOptions { directories:
   true, prompt: Some("Clone here") }`).
3. The repository is cloned into `<chosen>/<name>` on the background executor by
   `coris_git::clone_repository(git, url, dest)`; the status bar reads "Cloning <name>…" meanwhile
   and the welcome buttons stay usable. Only one clone at a time: Clone repository is disabled while
   one runs.
4. Success: `open_path_or_notify(dest)` (one-folder workspace, recent list updated by `adopt`).
   Failure: `dialog::failure` with git's message; the welcome screen stays.

`coris_git` gains a module `clone.rs` with free functions, not `Repository` methods (there is no repository yet):

- `repo_name_from_url(url) -> Option<String>`: last path segment of `https://…/a/b(.git)`,
  `ssh://…`, `git@host:a/b.git`, a local path or `file://`; `.git` and trailing `/` dropped; `None`
  for blank text, text starting with `-`, or a name that is empty, `.` or `..`.
- `clone_repository(git: &Path, url: &str, dest: &Path) -> Result<(), GitError>`: refuses when
  `dest` exists and is not an empty directory (`GitError::DestinationExists`); runs
  `git clone -- <url> <dest>` with no shell, stdin null and `GIT_TERMINAL_PROMPT=0`, as `run_git`
  does, in `dest`'s parent; non-zero exit → `GitError::Command(stderr)`.

**Why**: the user chose the VS Code flow; it needs no new dialog design. Network operations go
through the `git` CLI (`CLAUDE.md`), so the credential helper and SSH agent are used and Coris asks
for and stores nothing (FR-008). `--` keeps a URL from being read as an option. `git clone` runs no
code from the remote repository: a fresh clone has no active hooks, and filters or templates come
only from the user's own git config; git's default protocol policy already refuses `ext::` (FR-007).

**Alternatives**: a form dialog after `dialog::remote_form` (Q1 → A, not chosen); `git2` clone (no
credential helpers or SSH agent as a terminal has; network in-process, which `docs/ARCHITECTURE.md`
excludes).

**Palette state**: `clone_mode: bool` beside the existing `recent_mode` in `crates/coris_ui/src/
palette.rs`; Escape closes the palette; the footer's mode buttons leave the prompt. `Mode` in
`coris_workspace::palette` does not change (the prompt has no items to search).

## R7. Install guide (Q2 → B)

**Decision**: guides are Markdown files bundled with the built-in agents:
`crates/coris_agent/guides/claude-code.md` and `codex.md`, exposed as
`coris_agent::install_guide(id: &str) -> Option<&'static str>` (`include_str!`). Each says how to
install the agent's CLI (the vendor's install command and a link to its docs), that it signs in
through its own CLI, and that Coris finds it on the login `PATH` without running it.

Clicking "Install guide" sets the welcome view's `guide: Option<String>` (agent id); the column then
shows a "← Back" link and the guide rendered with `gpui_kit::component::text::TextView::markdown`
(as the editor's Markdown preview does). Links whose scheme is `http`/`https` open with
`cx.open_url`; others are ignored. Back clears `guide` and calls `Agents::rebuild_registry()` so an
agent installed meanwhile shows "Found" (file checks only).

Agents without a guide (user-defined in settings) show no link.

**Why**: the user chose an in-app page; built-in agents are the only ones Coris knows how to install;
text belongs with the agent definitions in the core crate, the view only renders it.

**Deviation**: the guide page has no design; recorded in the spec's Deviations table.

**Alternatives**: a center tab (no tabs on the welcome screen); fetching guides from the web (network
for static text).

## R8. Agents card data

**Decision**: one row per `Registry::entries()` (built-ins, then user agents): name, command = the
`cli` program, or the `acp` program when there is no `cli`; "Found" when `entry.is_found()`, the same
rule the New session dialog uses. The registry is the one `Agents` already holds; the welcome view
reads it.

**Why**: one source of truth with `027`; detection is file checks only (FR-009, SC-004 as reworded).
The login shell (`coris_terminal::login_environment`, `027` R13) runs once in the home directory and
is not a program from a workspace folder; before it answers, the registry uses the process `PATH`
and may briefly show "Not found", then updates.

**Note**: the design lists Gemini CLI; Coris has no such built-in. The rows are what the registry
holds (spec assumption: sample agents are illustrative).

## R9. Running-agents chip and sample data

**Decision**: `WelcomeRecent { …, running: u32 }`. Real data fills `running` with 0: Coris has one
window and no session runs without its workspace's window (spec assumption: "if neither happens, the
chip does not show"). The chip renders when `running > 0`; window tests and the visual check fill it
from `sample.rs` (`WELCOME_RECENT`, `WELCOME_AGENTS`: shop-platform with 2 running, billing-service,
docs-site; Claude Code, Codex found, Gemini CLI not found).

The `shot` example gains a `welcome` view that opens an empty workspace with the sample rows, for
SC-002.

**Why**: no data source exists yet; inventing cross-window session tracking is out of scope.

## R10. Opening from the screen

**Decision**: buttons call `open_folder_dialog`, `open_workspace_dialog` and R6; a recent row calls
`open_path_or_notify(&recent.path)`. A missing path (US2.7) gets the existing warning notification
"… no longer exists" from `open_path` and the welcome screen stays; the entry is kept (removing
entries is out of scope).

File › Open Recent › already lists the same recents and opens them (`035`, `OpenRecentEntry`);
nothing changes there. Help › Welcome is left
disabled: the spec defines no behavior for it while a workspace is open (closing the workspace is
`001`'s Close Folder, not implemented yet). Proposed as a follow-up rather than guessed here.

**Why**: FR-005 and FR-007 hold through code that already runs nothing from the folder (test
`opening_a_repository_runs_nothing_from_it`).

## R11. Tests (constitution II)

- `coris_git`: `repo_name_from_url` table test (https, ssh, scp-like, trailing slash, `.git`,
  `file://`, local path, blank, `-x`, `..`); `clone_repository` against a local bare repository in a
  temp dir (clones, opens with `Repository::open`), into an existing non-empty directory (refused),
  from a missing URL (error carries git's message).
- `coris_agent`: every built-in has a guide; unknown id → `None`.
- `coris_ui` window tests in `welcome.rs`: empty workspace shows `welcome` and no sidebars, title
  "No workspace open", status "Ready"; no recents hides RECENT; a recent row opens that folder and
  the main window shows; a missing recent warns and stays; the chip shows only with `running > 0`;
  Not found shows Install guide only with a guide, clicking it shows the guide and Back returns;
  Clone repository opens the palette in clone mode, Enter with a URL asks for a folder (the test
  platform's path prompt), and a clone from a local bare repository opens it; Settings opens and
  returns to the welcome screen; `fit_rows` unit test.
