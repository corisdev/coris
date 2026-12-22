# Feature Specification: Agent drafts: commit message and pull request

**Feature Branch**: `feat/031-agent-drafts`

**Created**: 2026-12-13

**Status**: Draft

**Input**: Cards 5 (Draft the commit message) and 6 (Draft the pull request) of the AgentFlow board. Depends on `027-agent-sessions` (agent registry, adapter processes, sessions and worktrees), `004-git-panel` and `021-source-control-review` (the commit box, the trust check, the error dialog), `005-git-graph` and `023-graph-git-operations` (the commit menu), `026-settings-git` (Pull request creation), `007-settings` (the Agents section) and `008-command-palette`.

**Design reference**: `corisdev/coris-design` @ `dae88b2` Synced to `dae88b2` on 2026-12-14: `2a56330`, `10401d7` and `dae88b2` change only the shared chrome (no logo or menu labels in the title bar, the running and needs-you counts in the Sessions header, the language server item in the status bar), owned by `003`, `035`, `027` and `019`.

**Screens**: `screens/AgentFlow.dc.html` (cards 5, 6), plus `screens/SourceControl.dc.html` (commit box), `screens/Settings.dc.html` (Agents), `screens/SettingsGit.dc.html` (Pull request creation) and `screens/MenuBar.dc.html` (Git › Draft Commit Message, Create Pull Request…)

See `docs/DESIGN-SYNC.md` for how to update this spec when the design changes.

The design changelog says AgentFlow is not yet applied to the interactive screens (`Main`, `SourceControl`, Settings); until it is, the board's cards are the reference.

## Clarifications

- Q: How does "Create pull request" create the pull request once the branch is pushed? → A: Coris opens the provider's compare page in the browser with the title and body filled in, and the user submits it there. No tool and no credential is needed. The URL form is chosen by Settings › Git › Pull request creation › Provider. (Decided 2026-12-22; `gh pr create` was rejected as a new GitHub-only external tool.)
- Q: What is "Agent for drafts" before the user picks one? → A: The first installed chat agent of the registry in its order (Claude Code first), shown as "<agent> (default)". (Decided 2026-12-22.)

## Relation to other specs

- `004-git-panel` FR-014 ("Ask the agent to write the message": an ordinary visible turn in the selected session of that folder, from staged changes only) is replaced by User Story 1: a hidden read-only session of the agent for drafts, from staged changes or all changes. The button becomes the sparkle "Draft commit message"; 004 User Story 3 scenario 6 and FR-014 are superseded.
- `027-agent-sessions` FR-018 (no agent tokens on Coris's own behalf) still holds: a draft is spent only when the user presses the sparkle, Again or Create Pull Request, never on its own.
- `026-settings-git` FR-003 let Pull request creation be drawn disabled until this action exists; this spec wires it: Provider, Source, Destination and Destination branch are read by the dialog (User Story 2).
- `007-settings`: the Agents section gains the "Agent for drafts" setting (User Story 3).
- `coris_git` keeps its rule: reads (diffs, commits, refs, the template) through `git2`; the push through the `git` program, so hooks and credential helpers behave as in a terminal.

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Draft the commit message (Priority: P1)

The developer presses the sparkle in the commit box and gets a message in the style of the repository's recent commits, which they edit and commit themselves.

**Why this priority**: Every commit needs a message; this is the draft used most often.

**Independent Test**: In a repository with two staged files and the fake agent as agent for drafts, press the sparkle: text streams into the empty box, "Drafted by <agent> from 2 staged files" appears under it with Undo · Again, nothing is committed, no session appears in the sidebar.

**Acceptance Scenarios**:

1. **Given** a repository block in Source Control, **When** the commit box renders, **Then** a sparkle button "Draft commit message" sits at the end of the message field, in the `agent` color; it is disabled with a tooltip giving the reason when the repository has no changes, or no agent for drafts is installed.
2. **Given** staged changes, **When** the user presses the sparkle (or Git › Draft Commit Message, or the palette command of the same name), **Then** the agent for drafts receives the staged diff and the subjects of the repository's recent commits and is asked for a commit message in their style.
3. **Given** nothing staged, **When** the user presses the sparkle, **Then** the draft is made from all changes, and the line under the box reads "from <n> changed files".
4. **Given** a draft running, **When** the agent's reply streams, **Then** it replaces the box's text as it arrives; the sparkle shows Stop; the box stays editable.
5. **Given** a draft running, **When** the user types in the box or presses Stop, **Then** the draft stops and the text so far stays.
6. **Given** a finished draft, **When** the box renders, **Then** a line under it reads "Drafted by <agent> from <n> staged files" with "Undo · Again"; Undo puts back the text the box had before the draft; Again drafts once more, replacing the text.
7. **Given** a draft, **When** it is in the box, **Then** Coris does not commit; Commit stays as `004-git-panel` defines it (disabled while nothing is staged).
8. **Given** the agent fails, cannot start or returns nothing, **When** the draft ends, **Then** the box's previous text is back and the line under it gives the reason with Again.
9. **Given** the message is committed or the user clears the box, **When** this happens, **Then** the "Drafted by" line goes away.

---

### User Story 2 - Draft and create a pull request (Priority: P2)

From a branch, the developer opens a dialog with a drafted title and body, picks the base, edits, and creates the pull request; nothing leaves the machine before they press the button.

**Why this priority**: Closes the loop from an agent's worktree branch to review by others; less frequent than commits.

**Independent Test**: In a repository with a remote and a branch two commits ahead of `main`, choose Create Pull Request… on that branch: the dialog shows "<branch> into main ▾", a drafted title and body that follow the repository's PR template; Cancel leaves the remote untouched; Create pull request pushes the branch and opens the provider's compare page with the title and body filled in.

**Acceptance Scenarios**:

1. **Given** a local branch, **When** the user chooses "Create Pull Request…" from the Git Graph's branch menu of that local branch's chip (`038-graph-branch-menu`), from the "⋯" menu in the session header of a worktree session (its branch), from the command palette or from the menu bar's Git menu (the current branch of the selected repository), **Then** the dialog opens for that branch.
2. **Given** the dialog, **When** it renders, **Then** its top row shows the head branch, "into" and the base selector ("main ▾"); then a one-line title field and a multi-line body field; the footer holds Cancel and "Create pull request" (primary).
3. **Given** the base selector, **When** the dialog opens, **Then** it holds Settings › Git › Pull request creation › Destination branch; else, for a worktree session, its base branch; else the destination remote's default branch; else `main`; it lists the destination remote's branches.
4. **Given** the dialog opens, **When** the head has commits the base does not, **Then** the agent for drafts drafts the title and body from those commits and the diff of head against its merge base with the base, and the text streams into the fields, which stay editable.
5. **Given** the repository has a pull request template, **When** the body is drafted, **Then** the template's headings are the outline of the body.
6. **Given** the user changes the base, **When** they have not edited the title or body, **Then** the draft is made again for the new base; when they have, the text stays.
7. **Given** Cancel or Escape, **When** pressed, **Then** the dialog closes, a running draft stops, and nothing is pushed or opened.
8. **Given** "Create pull request" with a non-empty title, **When** pressed, **Then** the head branch is pushed to the Source remote of Settings › Git with the `git` program (a plain push setting the upstream, never forced) when the remote lacks it or is behind (no push when the remote branch already holds the head's commits), and then the provider's compare page is opened in the browser with the title, the body, the head and the base filled in.
9. **Given** the push or the creation fails, **When** git or the provider reports it, **Then** the error dialog of `013-dialogs` shows git's output under Details, and the pull request dialog stays open with its text.
10. **Given** success, **When** it ends, **Then** the dialog closes and a notice says what happened ("Pull request opened in the browser"); when the body would make the page's address longer than 8,000 bytes, it is left out of the address and put on the clipboard, and the notice says so.

---

### User Story 3 - Choose the agent for drafts (Priority: P2)

The developer chooses which agent writes drafts, for example a cheaper or faster one than the one they chat with.

**Why this priority**: Drafts work with the default; the choice tunes cost and style.

**Independent Test**: In Settings › Agents, set "Agent for drafts" to the fake agent; the next commit draft reads "Drafted by <fake agent>".

**Acceptance Scenarios**:

1. **Given** Settings › Agents, **When** it renders, **Then** under the agents table a row "Agent for drafts" with the description "Writes commit messages and pull requests. Runs read only." holds a selector of the installed chat agents.
2. **Given** a choice, **When** the user picks an agent, **Then** it is saved in the user settings and used by the next draft.
3. **Given** the chosen agent is no longer installed or no longer listed, **When** a draft is asked for, **Then** the sparkle and the dialog's draft say "<agent> is not installed" and point to Settings › Agents; the dialog's fields stay usable by hand.

### Edge Cases

- The head has no commits the base lacks: the dialog says "<head> has no commits that <base> does not have"; no draft runs and Create pull request is disabled.
- A detached HEAD or a repository without a remote: Create Pull Request… is disabled with the reason ("Not on a branch", "No remote to push to"), as menu items that do not apply are disabled, not hidden.
- A folder that is not trusted (`004-git-panel` FR-019): the first draft and the first push ask with the warning dialog before the agent starts or git runs.
- Diffs larger than about 16,000 bytes (the limit of `004-git-panel` FR-014): the agent receives the cut diff, the list of every changed file and a note that the diff was cut.
- A draft running when the user switches repository or closes Source Control: the draft continues for the repository it started in.
- Two drafts asked at once (commit box and dialog): each runs in its own hidden session of the same agent process.
- The agent asks for permission or to write a file during a draft: Coris refuses (Deny, write refused) without showing a card, since drafts are read only; it never allows on the user's behalf.
- The agent's reply wraps the message in a code block or adds a preamble: Coris keeps only the message (for the pull request, the first line as title and the rest as body).

## Requirements *(mandatory)*

### Functional Requirements

**Drafting**

- **FR-001**: A draft MUST run only on the user's action (sparkle, Again, Draft Commit Message, opening the pull request dialog or changing its base before any edit) and MUST run as a short session of the agent for drafts, hidden: not in the sidebar, the history or the title bar counters, not saved, ended as soon as the draft ends or is stopped.
- **FR-002**: A draft session MUST be read only: Coris MUST choose the agent's read-only mode when it offers one, MUST refuse every file write and deny every permission request from it, and MUST NOT approve anything on the user's behalf (constitution III).
- **FR-003**: A draft MUST send the agent only what it needs: for a commit, the staged diff (or all changes when nothing is staged) and the subjects of the repository's recent commits; for a pull request, the head's commits since the merge base, their diff and the repository's pull request template when present; the diff cut as in the Edge Cases.
- **FR-004**: Drafted text MUST stream into the field, stay editable, and never be committed, pushed or submitted by Coris without the user's press of Commit or Create pull request.
- **FR-005**: Undo MUST restore the commit box's text from before the draft; Again MUST draft anew.

**Pull request**

- **FR-006**: "Create Pull Request…" MUST be offered from the Git Graph's branch menu of a local branch, the session header of a worktree session, the command palette and the menu bar's Git menu, and MUST be disabled with a reason where it cannot apply.
- **FR-007**: The dialog MUST NOT push, fetch, open a browser or contact any provider before "Create pull request" is pressed.
- **FR-008**: The push MUST go through the `git` program as a plain push to the Source remote of Settings › Git, so hooks and the user's credential helper apply; it MUST never force.
- **FR-009**: Creating the pull request MUST follow Settings › Git › Pull request creation (Provider, Source, Destination, Destination branch) and open the provider's compare page in the browser (Clarifications).
- **FR-010**: Coris MUST NOT ask for, store, log or send any token or credential for git, the provider or the agent (constitution IV); authentication belongs to the user's git credential helper, SSH agent and the provider's own tools.

**Settings**

- **FR-011**: Settings › Agents MUST offer "Agent for drafts", listing the installed chat agents, saved in the user settings, defaulting to the first installed chat agent of the registry, shown as "<agent> (default)" (Clarifications).

**Boundaries**

- **FR-012**: Drafting and pull request creation logic MUST live in core crates (constitution I), tested against the scripted fake agent and temporary repositories with a local bare remote (constitution II); ACP and `git2` types MUST NOT leave their wrapper crates (constitution V).

### Key Entities

- **Draft**: kind (commit message, pull request), repository, agent, the text before it (for Undo), state (running, done, stopped, failed with a reason), the count of files or commits it was made from.
- **Pull request**: repository, head branch, base branch, source and destination (remote and repository), title, body.
- **Agent for drafts**: a user setting naming one agent of the registry.

## Out of scope

- Choosing a model or effort for drafts; the agent's default is used.
- Committing, amending or pushing from a draft; updating an existing pull request; listing or reviewing pull requests.
- Drafting other text (branch names, session titles, release notes).
- Signing commits; editing PR templates.

## Deviations from the design

| Where | Design | Spec | Why |
|---|---|---|---|
| Settings › Agents (card 5) | Named, not drawn | A row under the agents table with a selector | `Settings.dc.html` does not show the setting yet |
| Disabled "Create Pull Request…" (Edge Cases) | Menu items that do not apply are disabled with the reason | In the Git Graph's branch menu, disabled with the reason as tooltip; in the session "⋯" menu, the menu bar's Git menu and the palette, enabled, and choosing it shows the reason in a toast | The operating system's menu bar and the palette have no per-item reason, and an item's enabled state follows its action handler (`035`); the session header is drawn from session state alone, without the repository's remotes |
| Pull request dialog (card 6) | The fields alone: top row, title with a sparkle, body, footer | The fields inside the `013-dialogs` frame (an info badge and the title "Create pull request"); no sparkle in the title field; a line under the top row says what runs ("Drafting with <agent>…", "<head> has no commits…", the reason a draft is not possible) | Every dialog shares the `013` frame; the line replaces the sparkle as the draft's state |
| Remote branch chip in the Git Graph (Edge Cases) | Menu items that do not apply are disabled, not hidden | The item is not in a remote chip's menu | A remote chip's menu is `038`'s short list (checkout, merge, rebase, copy); a pull request starts from a local branch |

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace` pass; drafts are tested with the fake agent and pull requests against a local bare remote, without network access.
- **SC-002**: The first drafted words appear in the field within 1 second of the agent sending them.
- **SC-003**: In tests, no draft or dialog action changes the index, creates a commit, or reaches a remote before Commit or Create pull request is pressed.
- **SC-004**: A user goes from a staged change to a commit with a drafted message in under 20 seconds, excluding the agent's own time.
- **SC-005**: No credential appears in Coris's logs, saved state or the prompts sent to the agent, checked by a test with a credential helper and a token in the environment.

## Assumptions

- The pull request template is looked for, in this order, at `.github/pull_request_template.md`, `pull_request_template.md` and `docs/pull_request_template.md` (any letter case), then `.gitlab/merge_request_templates/Default.md`; with several templates in a folder, none is used.
- "Recent commits" are the last 20 commit subjects of the current branch.
- The hidden draft session shares the agent's adapter process with the agent's other sessions (027 FR-004); starting that process for a draft is the user's action.
- The menu bar (`035-menu-bar`) already declares Git › Draft Commit Message and Git › Create Pull Request… for this spec; this spec gives them their handlers.
- Provider offers GitHub and GitLab (GitHub Enterprise and self-hosted GitLab on the remote's own host); Bitbucket's new pull request page takes no title or body, so it is not offered.
- For a GitLab fork the page's address cannot name the destination project (that needs its numeric id from GitLab's API), so GitLab proposes the fork's parent as the target; the user changes it on that page when Destination is another project. For GitHub the Destination is always honored.
- Sample branches, titles and bodies on the board are illustrative.
