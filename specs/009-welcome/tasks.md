# Tasks: Welcome screen

**Input**: `specs/009-welcome/` (plan.md, research.md R1–R11, data-model.md, contracts/ui.md, quickstart.md)

**Tests**: required by the constitution (II) and SC-001, SC-002; listed with each story (research R11).

## Phase 1: Foundational (blocks every story)

- [X] T001 In `crates/coris_ui/src/theme.rs` add the `WELCOME_*` sizes and `TEXT_WELCOME_*` font sizes of research R4 (column 720, padding 40 × 24, gap 28, mark 52, lockup 34, title 26, button 36, recent row 52, agent row 40, agent name 110, card radius 8), reusing existing color tokens
- [X] T002 Add `crates/coris_ui/src/welcome.rs` (declared in `lib.rs`) with the view state of data-model.md (`Welcome.guide`, `Welcome.cloning`, `WelcomeRecent`, `WelcomeAgent`) and a `render(shell, cx)` that draws an empty `welcome` column; in `crates/coris_ui/src/lib.rs` `Render for Shell` swap the sidebars-and-center row for it while the welcome condition holds (`workspace.projects.is_empty()` and the center tab is not Settings, research R2), and register the workspace-bound handlers (New Session, terminals, Split, Find in Workspace, Show Graph, file/diff/merge actions) only when it does not, per contracts/ui.md "Actions and menus"
- [X] T003 In `crates/coris_ui/src/title_bar.rs` and `crates/coris_ui/src/status_bar.rs` add the welcome variants (research R3, contracts/ui.md): command center "No workspace open" in `muted` with no nav buttons or sidebar toggles; status bar "Ready" only, or "Cloning <name>…" when `Welcome.cloning` is set (data-model.md `Welcome.cloning`)

**Checkpoint**: an empty workspace shows the reduced bars and an empty column.

## Phase 2: User Story 1 - Start from an empty window (P1) 🎯 MVP

**Goal**: the welcome content of US1 at design size. **Independent test**: start with no workspace; the screen matches `Welcome.dc.html` at 1440×900 (bar mark excepted, R3).

- [X] T004 [US1] In `crates/coris_ui/src/welcome.rs` render `welcome-lockup` (`assets/brand/coris-mark.svg` at 52 + "coris" in the code font 34/600, −1.1 tracking, `foreground-bright`), `welcome-title` (heading 26/600 and the 14 `muted` line) and the actions row `welcome-open-folder` (on `primary`), `welcome-open-workspace`, `welcome-clone`, 36 high (research R4, contracts/ui.md); Open folder and Open workspace file call `Shell::open_folder_dialog` / `open_workspace_dialog`; Clone is wired in T013
- [X] T005 [P] [US1] In `crates/coris_ui/src/sample.rs` add `WELCOME_RECENT` and `WELCOME_AGENTS` (research R9: shop-platform `~/code/shop-platform.coris-workspace` · 3 folders with 2 running, billing-service, docs-site; Claude Code `claude` found, Codex `codex` found, Gemini CLI `gemini` not found with a guide)
- [X] T006 [US1] Add a `welcome` view to `crates/coris_ui/src/visual.rs` and `crates/coris_ui/examples/shot.rs` (usage line too): an empty workspace whose welcome rows come from `sample.rs` (T005), so the view takes its rows from a source the shell sets (real by default, sample in tests and the shot)
- [X] T007 [US1] Window tests in `crates/coris_ui/src/welcome.rs`: an empty workspace shows `welcome`, no sessions or right sidebar, command center "No workspace open", status "Ready"; the three buttons are present; Open Settings shows Settings and closing it returns to `welcome`; a non-empty workspace never shows `welcome`; New Session is not available on the welcome screen. US1.4 is already covered by `startup.rs` tests (`the_last_workspace_reopens_and_a_deleted_one_falls_through`, `welcome_opens_nothing`)

**Checkpoint**: US1 complete; `shot … welcome` renders the top of the design.

## Phase 3: User Story 2 - Open or reopen a workspace (P1)

**Goal**: recent list, opening, cloning. **Independent test**: Open folder, quit, start with Welcome: it is the first RECENT row; a click reopens it; Clone from a local bare repository opens the clone.

- [X] T008 [US2] In `crates/coris_ui/src/welcome.rs` build `WelcomeRecent` rows from `StateStore::recent(10)` (data-model.md `RecentWorkspace.path`, `RecentWorkspace.name`, `RecentWorkspace.folder_count`; `WelcomeRecent.detail` = `settings_view::short_path(path)` + " · 1 folder"/" · N folders"; `WelcomeRecent.running` = 0 from real data, research R9) and render `welcome-recent` with `welcome-recent-<n>` rows (52 high, name `foreground-bright` 500, detail in code font `muted`, both truncated) and the `welcome-recent-<n>-running` chip only when `WelcomeRecent.running` > 0; hidden when there are no recents
- [X] T009 [US2] In `crates/coris_ui/src/welcome.rs` add `fit_rows(available, fixed, row, len)` (research R5) and show only the rows that fit the window's height; unit test for tall, short and empty cases
- [X] T010 [US2] A click on `welcome-recent-<n>` calls `Shell::open_path_or_notify(&path)` (research R10); a missing path keeps the welcome screen with the existing warning and keeps the entry
- [X] T011 [P] [US2] Add `crates/coris_git/src/clone.rs` (declared and re-exported in `lib.rs`) with `repo_name_from_url` per data-model.md `coris_git.repo_name_from_url` rules, `clone_repository(git, url, dest)` per research R6 (refuse a non-empty existing `dest` with the new `GitError::DestinationExists(PathBuf)` "<dest> already exists and is not empty"; `git clone -- <url> <dest>` with no shell, stdin null, `GIT_TERMINAL_PROMPT=0`, in `dest`'s parent; non-zero exit → `GitError::Command`; missing git → `GitError::GitMissing`); tests: the URL table of research R11, a clone from a local bare repository opens with `Repository::open`, a non-empty destination is refused before git runs, a bad URL carries git's message
- [X] T012 [US2] In `crates/coris_ui/src/palette.rs` add `clone_mode` beside `recent_mode` (data-model.md `Palette.clone_mode`, research R6, contracts/ui.md "Palette clone prompt"): `show_clone`, placeholder "Repository URL", the `palette-clone-url` row while `repo_name_from_url` accepts the text else `palette-clone-hint`, Escape closes the palette and the footer's mode buttons leave the prompt, Enter closes the palette and asks the shell to choose a folder
- [X] T013 [US2] In `crates/coris_ui/src/workspace_actions.rs` add `clone_dialog(url)` (folder prompt "Clone here") and `clone_into(url, parent)`: sets `Welcome.cloning` (data-model.md) with the repository's name, runs `clone_repository` on the background executor, then `open_path_or_notify(parent/name)` or `dialog::failure` "Could not clone <name>" with the error, and clears `cloning`; `welcome-clone` opens the palette in clone mode and is disabled while `Welcome.cloning` is set
- [X] T014 [US2] Window tests in `crates/coris_ui/src/welcome.rs`: no recents hides `welcome-recent`; recents render newest first with the folder count; the chip shows only with sample `running` > 0; a recent row opens that folder and the main window shows; a deleted folder warns and stays; Clone repository opens the palette in clone mode, the URL row appears only for a valid URL, Enter asks for a folder (test platform's path prompt) and a clone from a local bare repository opens it; a non-empty destination shows the failure dialog and keeps `welcome`

**Checkpoint**: US1 and US2 complete; the app can be used from a cold start.

## Phase 4: User Story 3 - Check which agents are available (P2)

**Goal**: the agents card and in-app install guides. **Independent test**: with the sample data the card matches the design; Install guide shows the guide and Back returns.

- [X] T015 [P] [US3] Add `crates/coris_agent/guides/claude-code.md` and `crates/coris_agent/guides/codex.md` (how to install the CLI with the vendor's command and docs link, sign in through the CLI, Coris finds it on the login `PATH` without running it; no credentials) and `install_guide(id) -> Option<&'static str>` in `crates/coris_agent/src/lib.rs` (data-model.md `coris_agent.install_guide`, research R7); test: every built-in has a guide, an unknown id has none
- [X] T016 [US3] In `crates/coris_ui/src/welcome.rs` build `WelcomeAgent` rows from the `Agents` registry (data-model.md `AgentEntry.definition.cli`/`definition.acp` for `WelcomeAgent.command`, `AgentEntry.is_found()` for `WelcomeAgent.found`, `install_guide(id).is_some()` for `WelcomeAgent.guide`; research R8) and render `welcome-agents`: 40-high `welcome-agent-<id>` rows (name 110, command in code font `muted`, "Found" `success` / "Not found" `muted`), `welcome-agent-<id>-guide` "Install guide" in `primary` only when not found and `WelcomeAgent.guide`, and `welcome-agents-note`
- [X] T017 [US3] The guide page in `crates/coris_ui/src/welcome.rs` (research R7): clicking Install guide sets `Welcome.guide`; the column shows `welcome-guide` with `welcome-guide-back` and the guide through `TextView::markdown`; `http`/`https` links open with `cx.open_url`, others are ignored; Back clears `Welcome.guide` and calls `Agents::rebuild_registry()`
- [X] T018 [US3] Window tests in `crates/coris_ui/src/welcome.rs`: with the test registry (empty `PATH`) both built-ins read "Not found" with Install guide; a found agent reads "Found" with no link (a fake executable on `PATH`); a user agent without a guide shows no link; Install guide shows `welcome-guide` and Back returns to `welcome`; no agent process is started while the screen shows (SC-004)

**Checkpoint**: all stories complete.

## Phase 5: Polish

- [X] T019 [P] `docs/ARCHITECTURE.md`: the `git` CLI row gains clone; `coris_agent` holds bundled install guides; `coris_ui` has the welcome view
- [X] T020 [P] `specs/009-welcome/spec.md`: Status, and the Deviations table (title-bar mark, research R3; install guide page without a design, research R7; agents are the registry's built-ins, research R8)
- [X] T021 Run `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`
- [X] T022 Run `cargo run -p coris_ui --features visual-test --example shot -- /tmp /tmp/welcome.png welcome` and compare with `Welcome.dc.html` within 1 px (SC-002); walk `specs/009-welcome/quickstart.md` in the app
  *Accepted as done by the user on 2026-12-25, without a recorded check*

## Dependencies

- Phase 1 (T001 → T002 → T003) blocks every story.
- US1 (T004–T007) before US2 and US3, which share `welcome.rs` and its tests.
- US2: T011 (core) is independent of the UI and can start right after Phase 1; T012 and T013 need T011; T008 → T009 → T010.
- US3: T015 (core) is independent; T016 → T017 → T018.
- US2 and US3 touch different parts of `welcome.rs`; run them one after the other to avoid edit conflicts.
- Polish after all stories.

## Parallel opportunities

- T005 (sample data) beside T004.
- T011 (`coris_git` clone) and T015 (`coris_agent` guides) beside any UI task: separate crates.
- T019 and T020 beside each other.

```text
After Phase 1:  T004 ─┬─ T005 (P)          T011 (P, coris_git)    T015 (P, coris_agent)
                      └─ T006 → T007
```

## Implementation strategy

1. **MVP**: Phase 1 + US1. An empty start shows the welcome screen, and Open folder and Open workspace file already work through the existing dialogs.
2. **US2**: the recent list and clone. This makes a cold start useful.
3. **US3**: the agents card and the guides.
4. **Polish**: docs, deviations, gates and the visual check. Commit per story with the scope `ui` (or `git`/`agent` for the core tasks), ending `(009)`.
