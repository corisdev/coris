# Research: Agent drafts (031)

Each entry gives the decision, the reason and the alternatives weighed. The spec's two open questions
were answered on 2026-12-22 and are written into its Clarifications. Nothing is left open.

## R1. A draft is a fresh hidden session, opened by the driver as read only

**Decision.** `AgentProcess::open_draft(session, workdir)` opens a new agent session
(`session/new`, not a fork) in the repository's folder. In one step the driver then:

- marks the session `read_only`;
- opens it without prompt suggestions (`_meta.claudeCode.options.promptSuggestions = false`, as a
  side chat's fork does, `059`);
- applies `SessionModes::side_mode()` as soon as the agent reports its modes, before the queued
  prompt goes out.

`Set(id)` sends `session/set_mode`. `Keep` and `Unavailable` keep the current mode, because the
driver's read-only rules (R2) hold in every mode. The UI sends `prompt` right after `open_draft`,
and the driver's existing `queued_prompt` holds it until the session is open and the mode is set.
When the draft ends or is stopped, the UI calls `close_side` (cancel, then `session/close` and
`session/delete` when the agent offers them). It also adds the agent session id to
`hidden_forks`, so the agent's own history never lists it in Coris.

**Why.** Drafts have no source session, so the side chat's and the resolver's `fork_side` does not
apply. Choosing the mode in the driver keeps the rule in a core crate (constitution I). The rule
can then be tested with the driver `Harness` and the fake agent's `modes`.

**Alternatives.**

- Forking the selected session: this sends the whole conversation and costs tokens, and it fails
  when no session exists.
- Choosing the mode in `coris_ui` after `SessionEvent::Modes`: this splits one rule across two
  crates.
- Refusing to draft when no read-only mode exists: the driver already refuses every write, so
  this would only remove the feature for agents without such a mode.

## R2. Read only, with no card: a deny-all policy

**Decision.** For a draft session the driver already refuses `fs/write_text_file` and Edit, Command
and Other permission requests, and declines questions (`029`). Read and Fetch requests would still
reach the session's `Policy` and could wait for a card. A draft therefore gets
`Policy::deny_all()`, a new constructor in `coris_agent::permissions` with every action at Deny.
The UI never calls `send_policy` for a draft, so the folder's policy cannot replace it. The refusal
text `READ_ONLY_REASON` becomes "Refused: this session is read only", which fits side chats and
drafts alike.

**Why.** The edge case requires that the agent's requests are refused without a card. Everything
the agent needs is already in the prompt (FR-003), so refusing reads costs nothing. Refusing is
never an approval made for the user (constitution III).

**Alternatives.**

- Letting reads through under the folder's policy: this can show a card for a hidden session.
  It also lets the agent read files outside the diff, which is more than FR-003 sends.

## R3. Where draft state lives

**Decision.** A new core module, `coris_agent::drafts`, holds:

- the inputs and prompts (`CommitInput`, `PullRequestInput`, `commit_prompt`,
  `pull_request_prompt`);
- the reply clean-up (`clean_commit`, `split_pull_request`);
- the state of one commit-box draft (`CommitDraft`: the text before, the text so far, the state,
  Undo, user edit);
- the pull request form's rule for drafting again (`PullRequestForm`);
- the choice of agent (`draft_agent`).

`coris_ui` keeps one `CommitDraft` per repository block in `GitPanel`, and one form per open pull
request dialog. `AgentSessions` runs the sessions (`drafts: Vec<DraftRun>`, beside `resolvers`)
and emits `DraftText { tag, text }` while the reply streams and `DraftEnded { tag, outcome }` at
the end.

The existing `commit_message_prompt`, `commit_message_reply`, `Shell::ask_for_message`,
`take_asked_message` and `AskForMessage` are replaced by this path and are removed (004 FR-014 is
superseded).

**Why.** Undo, stop on edit and "draft again only if untouched" are rules, so they belong in a core
crate and get unit tests. The session plumbing follows the resolver, which already runs one-shot
hidden turns and reports a tagged reply.

**Alternatives.**

- Keeping the visible-turn ask beside the new path: two features would do the same thing.

## R4. Streaming text and the clean-up of the reply

**Decision.** Each time the reply grows, `DraftRun` joins the session's `Entry::Agent` text. The UI
then shows `drafts::streaming(text)`. This drops a leading code fence line (```` ``` ```` or
```` ```text ````) and a trailing fence, and keeps the rest as it is. When the turn ends:

- **Commit.** `clean_commit(text)` returns the content of the first fenced block when there is
  one. Otherwise it drops a first line that ends in ":" and is followed by a blank line (a
  preamble such as "Here is the message:"). It trims the result. An empty result is a failure:
  "<agent> returned no message".
- **Pull request.** `split_pull_request(text)` cleans the reply the same way. It then takes the
  first non-empty line as the title, without a leading `#`, `Title:` or surrounding quotes. The
  body is the rest without its leading blank lines.

The prompts ask for the bare text in plain words (see `contracts/draft-prompts.md`), so this
clean-up is only a safety net.

**Why.** The first words must reach the field within 1 s (SC-002). One frame-batched event per
update meets that. Removing a preamble during the stream would make text jump, so that is done
once, at the end.

**Alternatives.**

- Showing nothing until the end: this breaks US1.4 and SC-002.

## R5. What the agent receives (FR-003) and where it is read

**Decision.** `coris_git` gains read-only helpers, all through `git2`:

- `Repository::recent_subjects(n)`: a revwalk from HEAD, up to 20 subjects. It returns an empty
  list on an unborn HEAD.
- `Repository::commit_draft_input(limit) -> CommitDraftSource`:
  - With something staged: the staged diff of each staged path.
  - With nothing staged: staged, unstaged and untracked changes, compared with the HEAD tree (or
    the empty tree on an unborn HEAD).
  - It returns the patch cut by `patch_text(…, 16_000)` (`MESSAGE_DIFF_LIMIT`), every changed
    path, whether the patch was cut (the marker `patch_text` appends) and whether the source was
    staged or all changes.
- `Repository::pull_request_source(head, base, limit) -> PullRequestSource`:
  - The merge base of `refs/heads/<head>` and the base ref, where the base is
    `<destination remote>/<branch>` when that ref exists and the local branch otherwise.
  - The head's commits from the merge base, oldest first, each with its summary and body,
    capped at 100 with a "and N more" note.
  - The diff of head against the merge base, cut the same way, and every changed path.
  - The pull request template read from the head commit's tree (R6).

`coris_agent::drafts` turns these into prompts. It never reads git itself; `coris_agent` already
depends on `coris_git`, and only plain structs cross between them (constitution V).

**Why.** Reading from `git2` keeps the `coris_git` rule (reads through the library). Reading the
template and the diff from the head's tree, not the working folder, makes Create Pull Request…
correct for a branch that is not checked out (from the graph or a worktree session).

**Alternatives.**

- `diff_to("HEAD")` for all changes: it fails on an unborn HEAD.
- Running `git log` and `git diff`: these are reads, which go through `git2` in this crate.

## R6. Pull request template lookup

**Decision.** `coris_git::pull_request_template(tree)` looks for blobs in the head commit's tree,
in the spec's order, comparing names without regard to letter case:

1. `.github/pull_request_template.md`
2. `pull_request_template.md`
3. `docs/pull_request_template.md`
4. `.gitlab/merge_request_templates/Default.md`

A `PULL_REQUEST_TEMPLATE/` folder containing several files gives no template (spec Assumptions).
The template is sent as text, capped at 4,000 bytes.

## R7. Creating the pull request: the compare page in the browser

**Decision (clarified 2026-12-22).** After the push, Coris opens the provider's page for a new pull
request with the fields filled in, using `cx.open_url`. `coris_git::compare_url(CompareRequest)`
builds the URL. It sits beside `remote_file_url`, which already parses remote URLs: ssh, scp and
https, with userinfo dropped.

- **GitHub** (and GitHub Enterprise, on the remote's own host):
  `https://<host>/<dest owner>/<dest repo>/compare/<base>...<head ref>?expand=1&title=<t>&body=<b>`.
  `<head ref>` is `<head>` when source and destination are the same repository, and
  `<source owner>:<head>` for a fork.
- **GitLab** (and self-hosted GitLab): the source project's
  `https://<host>/<source path>/-/merge_requests/new?merge_request[source_branch]=<head>&merge_request[target_branch]=<base>&merge_request[title]=<t>&merge_request[description]=<b>`.
  For a fork, GitLab picks the target project itself. Its id cannot be known without the API.

Each query value is percent-encoded with a small `encode_query`, written beside the existing
`encode_segment`. No new dependency is added.

**Long bodies.** When the full URL would be longer than 8,000 bytes, the body is left out of the
URL. The UI then copies the body to the clipboard, and the notice reads "Pull request opened in
the browser. The body is on the clipboard; paste it there." The title is always in the URL.

**Why.** This needs no tool, no login and no credential (FR-010). The user submits the pull request
in the provider's own page. 8,000 bytes is below the request-line limits of GitHub's and GitLab's
front ends.

**Alternatives.**

- `gh pr create`: GitHub only, a new external tool, rejected in the clarification.
- The providers' REST APIs: these need a token, which constitution IV forbids.
- Bitbucket: its new pull request page takes no title or body in the URL, so it is not offered.

## R8. Settings › Git › Pull request creation: where its values live

**Decision.** There are four keys under `git.pull_request` in the settings file of the repository's
folder (the project layer), written at that folder's scope only. At User and Workspace scope the
group stays locked with "Pick a folder to edit", as the design draws it.

| Key | Type | Default (`null`) |
|---|---|---|
| `provider` | `"github"` \| `"gitlab"` | from the destination remote's host: a host containing "gitlab" gives GitLab, any other host GitHub (the same test as `remote_file_url`) |
| `source` | remote name | the repository's default remote (`RemoteInfo.default`) |
| `destination` | remote name | the same as `source` |
| `destination_branch` | branch name | empty: the dialog's order of US2.3 applies |

The rows become real selectors: Provider (GitHub, GitLab), Source and Destination (the
repository's remotes, each showing the owner and repository name read from its URL) and
Destination branch (a text field). The "Not available yet" caption and its tooltip go away.

A name that no longer matches a remote falls back to the default and is shown with "(missing)".

**Why.** The design's "Saved to <folder>/.coris/settings.toml and <folder>/.git/config" puts
Coris's own per-repository values in the folder's settings file. `.git/config` stays for git's
own keys (user, remotes).

The values only name remotes that already exist in the repository. Nothing runs or is sent until
the user presses Create pull request, and an untrusted folder asks first (R10). A value
committed in the repository therefore cannot act on its own.

**Alternatives.**

- `coris.*` keys in `.git/config`: hidden from the settings layers, scopes and Reset.
- User settings: the values are per repository.

## R9. Agent for drafts: `chat.draft_agent`, user only

**Decision.** `ChatSettings::draft_agent: Option<String>` (key `chat.draft_agent`) is added to
`USER_ONLY`. A key under `agents` would not work, because `SettingsStore::agents()` reads every
`agents.<id>` as an agent definition. `drafts::draft_agent(&Registry, Option<&str>)` returns one
of:

- `Ok(id)`: the set agent when it is installed as a chat agent (`AgentEntry::acp()` is `Some`).
  When no agent is set, the first installed chat agent in registry order (Claude Code first).
- `Err(NotInstalled(name))`: the set agent is missing or not a chat agent. The sparkle and the
  dialog say "<agent> is not installed" and link to Settings › Agents.
- `Err(NoAgent)`: no chat agent is installed. The sparkle is disabled with "Install an agent in
  Settings › Agents".

Settings › Agents draws a row "Agent for drafts" under the agents table, with the description
"Writes commit messages and pull requests. Runs read only." It uses the dropdown pattern of
General's Default agent (`agent_control`). The unset choice is labelled "<first agent> (default)".
Picking it again removes the key.

## R10. Trust, and what runs when

**Decision.**

- **Draft in an untrusted folder.** `SourceBlock.trusted` is false, so the sparkle, Again and
  Draft Commit Message first show `dialog::trust_git`. Confirming emits `TrustFolder` and then
  starts the draft. Cancel starts nothing. Opening the pull request dialog checks first in the
  same way, before its draft.
- **Push.** It goes through the git panel's existing write path (`GitPanel::run` with a new
  `GitOp::PushTo { branch, remote }`), so the trust check and `dialog::failure` (with git's output
  under Details) are the same as for every other push.
- **Starting the adapter.** Starting the adapter process for a draft counts as the user's action
  (spec Assumptions). `ensure_process` is the same as for chat.

## R11. Push before the pull request

**Decision.** `Repository::push_to(remote, branch) -> Result<Pushed, GitError>` is a new method,
because `push_branch` hard-codes `origin`.

1. It compares `refs/heads/<branch>` with `refs/remotes/<remote>/<branch>` through `git2`.
2. When they are equal, or the remote branch already contains the local one
   (`graph_descendant_of`), it returns `Pushed::UpToDate` without running git. The pull request
   then compares what the remote holds, which includes the head's commits.
3. Otherwise (the remote lacks the branch, is behind, or has diverged) it runs `git push -u <remote> refs/heads/<b>:refs/heads/<b>` through `run_git_env`
   (no shell, `GIT_TERMINAL_PROMPT=0`). It never forces.

A remote branch that has diverged makes git refuse. That refusal is shown in the error dialog,
the pull request dialog stays open (US2.9) and the compare page is not opened.

The comparison uses the last fetched state of the remote branch. Coris does not fetch before
the press (FR-007). The push then fails or succeeds according to the remote's real state.

## R12. Entry points and their disabled reasons

**Decision.** One core function, `drafts::pull_request_target(head: &Head, has_remote: bool) -> Result<String, &'static str>`,
gives the branch or one of two reasons:

- `"Not on a branch"`: detached HEAD or an unborn branch.
- `"No remote to push to"`: the repository has no remote.

The entry points use it as follows:

- **Git Graph.** The branch menu of a local branch chip (`graph_branch_menu`, `038`) gets "Create
  Pull Request…", after Push Branch. `038` added that menu after this spec was written, so the
  spec's deviation row is updated (see the plan's Spec adjustments). Remote chips do not get the
  item.
- **Session header.** The "⋯" menu of a worktree session (`session_menu::Item::CreatePullRequest`)
  uses the session's branch and offers the worktree's `base` as the base.
- **Menu bar and palette.** `menu::DraftCommitMessage` and `menu::CreatePullRequest` are already
  declared for `031` (`coris_workspace::menu`). The shell registers their handlers, so both items
  are enabled. The palette lists them automatically as "Git: Draft Commit Message" and "Git:
  Create Pull Request…".
  - They act on the selected repository's current branch.
  - When the target is not applicable, the handler shows the reason as a toast, because the
    system menu bar and the palette have no per-item reason tooltip. This is recorded in the
    spec's Deviations table.
- **Disabled items in Coris's own menus.** The graph's branch menu and the session's "⋯" menu
  draw a target that is not applicable as a disabled item with the reason as tooltip, like
  `title_menu::disabled_because`. A branch chip or a worktree session always has a branch, so in
  practice only "No remote to push to" shows there.

## R13. Base branch order (US2.3)

**Decision.** `drafts::initial_base(setting, worktree_base, remote_default) -> String` returns the
first of these that is set:

1. Settings › Git › Pull request creation › Destination branch;
2. the worktree session's base;
3. the destination remote's default branch (the private `refs::default_branch(repo, remote)` is
   made public as `Repository::remote_default_branch(remote)`);
4. otherwise `main`.

The selector lists the destination remote's branches from `branch_choices()`, filtered to that
remote, without the head itself.

**"No commits ahead"** is the case where the head's commits from the merge base are empty. It
shows the edge case's message, runs no draft and disables Create pull request.

## R14. Testing without network

**Decision.**

- **`coris_git` integration tests.** These use `tempfile` repositories with a local bare remote
  (`git init --bare`) for `push_to`: first push, up to date and diverged. They also cover
  `pull_request_source` (merge base, commits, template from the head's tree, letter case,
  several templates), `commit_draft_input` (staged, all changes, unborn HEAD, cut) and
  `recent_subjects`.
- **`compare_url` unit tests.** Each provider, a fork, ssh, scp and https remotes, a token in the
  remote URL (it never appears in the result, SC-005), encoding, and the 8,000-byte fallback.
- **`coris_agent` driver tests.** These use the fake agent with `modes` and a `Write` step:
  `open_draft` sets the plan mode before the prompt, refuses the write and the permission and
  shows no pending request, and makes no prompt suggestions.
- **`coris_agent::drafts` unit tests.** Prompts (diff cut note, file list, template headings,
  no remote URLs), clean-up, `CommitDraft` transitions, `PullRequestForm`, `draft_agent`,
  `initial_base` and `pull_request_target`.
- **SC-005.** A test runs a draft and a push with a credential helper script and `GH_TOKEN` in
  the environment. It asserts that neither value appears in the prompt, the compare URL, the
  protocol log or the saved state.
- **`coris_ui` GPUI window tests.** These use `Starter::Fake`: the sparkle (stream, Stop, typing
  stops it, Undo, Again, failure, the hidden session not in the sidebar), the dialog (open,
  draft, change base before and after an edit, Escape, Create against a bare remote with
  `open_url` recorded) and Settings › Agents.
