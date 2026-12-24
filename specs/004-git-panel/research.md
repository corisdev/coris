# Research: Git panel in the Changes tab

Sources: `spec.md` (with the 2026-12-11 clarifications), `../shoal-design` at `c6021cd` (read from `origin/main`)
(`screens/Main.dc.html`, `screens/SourceControl.dc.html`), `crates/coris_git` and `crates/coris_ui`
at `3b79722`, `docs/ARCHITECTURE.md`, `gpui-component` 0.13 sources.

The spec has no open [NEEDS CLARIFICATION]; the three it had are answered in its Clarifications
section. The Technical Context had no unknowns left after the decisions below.

## R1. One interface for sample and real repositories

- **Decision**: The panel calls only `coris_git::Repository`. Part A implements it in
  `coris_ui::sample_repo::SampleRepository` (in memory, seeded from `sample.rs`); Part B in
  `coris_git::GitRepository`. The trait gains `stage_all`, `discard`, `refs`, `sync` and returns a
  `RepoStatus` (head plus changes) instead of a bare list. `graph` is removed from the trait: it
  has no implementation and belongs to `005-git-graph`, which adds it back with its first use.
- **Rationale**: Part B then changes which object is created, not the panel. The trait already
  exists; the sample gives it its second concrete use (constitution VI).
- **Alternatives**: a view model fed by plain data with callbacks (rejected: two code paths for
  stage and commit); making `SampleRepository` a `coris_git` test double (rejected: sample content
  must come from `coris_ui::sample`, FR-007).

## R2. git2 for reads, the git CLI for every write

- **Decision**: Reads use `git2` 0.21 with `default-features = false, features =
  ["vendored-libgit2"]`: status, head, refs, and the check that the index differs from HEAD.
  Every write runs the `git` executable as a child process (`std::process::Command`, no shell,
  `current_dir` = repository root, paths after `--`, `GIT_TERMINAL_PROMPT=0`):

  | Operation | Command |
  |---|---|
  | stage | `git add -A -- <path>` (also stages a deletion) |
  | unstage | `git restore --staged -- <path>`; with no commit yet, `git rm --cached -- <path>` |
  | stage all | `git add -A --pathspec-from-file=- --pathspec-file-nul` with every non-conflicted changed path on stdin, so conflicted files stay unresolved |
  | discard | tracked: `git restore -- <path>` (working tree back to the index); untracked: `git clean -f -- <path>` |
  | commit | `git commit -F -` with the message on stdin |
  | sync | `git pull --no-rebase --no-edit`, then `git push` only if the pull exits 0 and the index has no conflicts (FR-017). `--no-rebase` makes divergent branches merge whatever `pull.rebase` and `pull.ff` say: without it git 2.33 and later refuse to pull divergent branches when neither is set, and a rebase would leave the repository mid-rebase. `--no-edit` keeps git from opening an editor for the merge message. **Superseded 2026-12-13 (not built yet, T059, T060)**: when `branch.<name>.rebase` or `pull.rebase` asks for a rebase, `git pull --rebase --no-edit`; otherwise `git pull --no-rebase --no-edit` as before, so an unset configuration still merges instead of failing. A rebase stopped on conflicts no longer leaves Coris stuck: `025-interactive-rebase` continues or aborts it. Other settings (`rebase.autoStash`, `merge.ff`, `pull.ff`) apply as in a terminal |

  A command that exits non-zero becomes `GitError::Command` with its stderr and stdout, trimmed,
  so a hook's message reaches the user. A missing `git` executable is `GitError::GitMissing`.
- **Rationale**: The `git` CLI runs hooks (`pre-commit`, `commit-msg`, `prepare-commit-msg`,
  `post-commit`, `post-merge`, `pre-push`), filters, LFS, `core.autocrlf`, commit signing and the
  credential helper exactly as the user's terminal and VS Code do; VS Code's Git extension also
  runs the CLI for every operation. libgit2, behind `git2`, is a separate implementation that runs
  no hook and only partly supports filters and signing, so writing through it would let a commit
  skip checks the repository relies on. Reads stay on `git2` because they are frequent (every
  refresh), need no hooks, and avoid parsing porcelain output. This follows `docs/ARCHITECTURE.md`
  as updated in this feature: "`git2` 0.21 for reads; the `git` CLI for writes (stage, commit, discard; hooks run as in a terminal) and for fetch, pull, push".
- **Hooks and constitution III**: hooks are code from the repository. They run only when the user
  presses Stage, Commit, Discard or Sync, never on opening a folder or refreshing; in a folder that is not
  trusted, the first of them opens the warning dialog of `013-dialogs` and runs only after "Trust
  and continue", which saves the folder as trusted in the user's data through the trusted folders
  of `015-settings-permissions` (spec FR-019). Writes check trust in `coris_ui` before calling the
  `Repository`; `coris_git` itself does not know about trust.
- **Slow or failing hooks**: the call runs off the UI thread (R3); the block is busy until it ends.
  A rejected commit leaves the message and the staging untouched (FR-012), and the block shows the
  output.
- **Signing**: with `commit.gpgsign` set, git starts the user's signing program; a GUI pinentry
  works as in VS Code, a terminal-only pinentry fails and the error is shown. Coris stores no
  passphrase (constitution IV).
- **Alternatives**: `git2` for writes plus running hook scripts by hand (rejected: must re-create
  git's hook lookup, `core.hooksPath`, arguments and environment, and still misses filters and
  signing); everything through the CLI, reads included (rejected: parsing porcelain on every
  refresh, slower on large repositories); `gix` (rejected: not the architecture's choice).

## R3. Git work off the UI thread

- **Decision**: `GitRepository` holds only the root path (and the name of the `git` program, so a test can point it at a missing one) and opens `git2::Repository` per call, so
  it is `Send + Sync + Clone`; writes start a `git` process per call. `GitPanel` runs each call with `cx.background_spawn` and applies
  the result with `this.update`. While a call runs, the block shows its rows as they were; a
  second stage on the same file waits for the first. `SampleRepository` answers synchronously
  through the same path, so window tests see the same flow.
- **Rationale**: a status on a large repository can take hundreds of milliseconds; the window
  must keep drawing (spec performance goal, SC-005).
- **Alternatives**: one long-lived `git2::Repository` per block behind a mutex (rejected: not
  `Sync`, and stale index caches after outside changes).

## R4. Rows and scrolling

- **Decision**: Each block's rows are produced by `coris_git::rules::rows(changes, view)` as a
  flat list (group headers, directory rows, file rows) and drawn in `gpui_kit`'s `uniform_list`
  for the changes area, which lays out only visible rows (row height 22, headers 26 are drawn in
  the same list with a fixed height per row kind). The ref panel uses the same approach.
- **Rationale**: hundreds of changed files (spec edge case) must not lay out hundreds of elements.
- **Alternatives**: plain `div` children (fine for the sample, rejected for Part B scale).

## R5. Discard confirmation and the commit field

- **Decision**: Discard opens the destructive dialog and git failures open the error dialog of
  `Dialogs.dc.html` (design `c6021cd`), built on `gpui-component`'s dialog
  (`WindowExt::open_alert_dialog`, available because the window root is `gpui_base::Root`) and
  styled as `013-dialogs` specifies: 440 wide (520 with details open), radius 12, padding 18, a
  32 px level icon, title 15/600, buttons 28 high. Destructive: title "Discard changes in 1 file?", file names in the code font, "… go back to the last commit. This can't be undone.",
  Cancel focused and default, a `DANGER` button "Discard 1 file". Error: what failed and what to
  do next, git's output in a collapsible Details block with Copy, Close, and a next step when git
  names one ("Pull and retry" for a rejected push). If `013-dialogs` is implemented first, its
  dialog module is used; otherwise this feature adds `crates/coris_ui/src/dialog.rs` with these two
  levels, following `013-dialogs`' contract, and `013-dialogs` extends it. The
  commit field is an `InputState` per repository block, created when the block first expands, so
  drafts survive collapsing. Ctrl+Enter is a key binding in the `GitPanel` context dispatching a
  `Commit` action for the focused block.
- **Rationale**: the design now draws both dialogs; the components exist in the pinned library;
  no new dependency. Showing failures in a dialog instead of a line in the block follows the
  design's rule "Say what failed and what to do next. Raw output goes in a collapsible block".

## R6. Testing against real repositories

- **Decision**: `crates/coris_git/tests/repository.rs` creates repositories in `tempfile::TempDir`
  with `git2` (init, write files, commit) and checks each operation: status groups, stage and
  unstage (including on a repository with no commit yet), stage all, discard of a modified and of
  an untracked file, commit (message, staged files only), refs of each kind, detached HEAD. Sync is
  tested with a bare repository in a second temp dir as `origin`. Hooks are tested by writing an
  executable `pre-commit` that exits 1 with a message: the commit fails, the message is in the
  error, and the staging is unchanged. Writes need the `git` executable, so the tests require it
  on `PATH` and fail with a clear message when it is missing (CI images have it). `tempfile` is a dev-dependency pinned in
  `[workspace.dependencies]`.
- **Rationale**: constitution II asks for tests of every core behavior; temp directories keep them
  hermetic. The test sets `GIT_CONFIG_NOSYSTEM=1` and a temporary `HOME` so the user's config does
  not change results.
- **Alternatives**: hand-rolled temp dirs under `std::env::temp_dir()` (rejected: cleanup on panic).

## R7. Agent branches and the message button before M6

- **Decision**: `RefEntry` has no agent flag; `coris_ui` marks a branch as the agent's from a
  `HashSet` of branch names it is given. Part A fills it from `sample.rs`; until `coris_agent`
  keeps session records (M6, FR-015) real repositories pass an empty set. "Ask the agent to write
  the message" renders and does nothing until M6 (FR-014).
- **Rationale**: FR-015 forbids guessing from names; the only honest source does not exist yet.
- **Update (2026-12-13, T053)**: FR-015 and the set were removed; the dot left with the
  Repositories section in `024`. The button asks the selected session of the folder in a visible
  chat turn with the staged diff and fills the field from its answer (FR-014).

## R8. Design details checked against the markup

| Item | Value in the design | Token or constant |
|---|---|---|
| Repository header | 26 high, padding 0 6 | `ROW_HEIGHT`, `SPACE_6` |
| Group and file rows | 22 high | `ROW_HEIGHT_COMPACT` |
| Group header inset | 20 | new `GIT_GROUP_INSET` |
| File inset, list and root files | 34 | `CHANGE_ROW_INSET` |
| File inset under a directory | 50 | new `GIT_NESTED_INSET` |
| Commit field | 28 high, radius 4, `sunken`, `border-strong` | `CONTROL_HEIGHT`, `RADIUS_CHIP` |
| Commit button | 26 high, radius 4, `primary`, text `panel`, split ▾ 26 wide | `FIELD_HEIGHT` |
| Count badge | 16 high, min 18 wide, radius 8, `border-strong`, text 11 | `BADGE_SIZE`, `BADGE_MIN_WIDTH` |
| Icon buttons | 22 square, radius 4 | new `ICON_BUTTON_SIZE_SMALL` |
| Ref panel | 312 high, header 32, tab 32 square, underline 2 | new `REF_PANEL_HEIGHT`, `REF_TAB_SIZE`; `INDICATOR_THICKNESS` |
| Ref item inset | 30; empty line inset 49 | new `REF_ITEM_INSET`, `REF_EMPTY_INSET` |
| Ref heading | 11, weight 600, upper case, `muted` (letter spacing not available, as in 003) | `TEXT_XS` |

The commit button's disabled look is not in the design; it uses the same colors at reduced
opacity and is recorded as a deviation.
