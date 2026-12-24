# Quickstart: Agent drafts (031)

## Automated checks

Run these from the repository root. None of them need network access.

```sh
cargo test -p coris_settings      # chat.draft_agent (user only), git.pull_request keys and defaults
cargo test -p coris_git           # recent_subjects, commit_draft_input, pull_request_source,
                                  # template lookup, push_to against a local bare remote, compare_url
cargo test -p coris_agent         # drafts::* rules and prompts, open_draft read only + plan mode,
                                  # Policy::deny_all, credential test (SC-005)
cargo test -p coris_ui            # window tests: sparkle, Undo/Again, Stop, dialog, settings rows
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

What the tests must show, mapped to the spec:

| Check | Where | Spec |
|---|---|---|
| Two staged files and the fake agent: text streams into the empty box, the line reads "Drafted by Fake from 2 staged files", HEAD and the index are unchanged, the sidebar lists no new session | `coris_ui` git panel window test | US1 Independent Test, SC-003 |
| Nothing staged: the line reads "from 3 changed files" | `coris_ui` | US1.3 |
| Typing during a draft stops it and keeps the text; Stop does the same | `coris_ui` | US1.5 |
| Undo restores the earlier text; Again replaces it | `coris_ui`, plus `CommitDraft` unit tests | US1.6 |
| The fake replies empty, or exits: the earlier text is back and the reason is shown with Again | `coris_ui`, `CommitDraft` | US1.8 |
| The fake's `Write` step is refused, and so is its permission request; no card appears | `coris_agent` driver test | FR-002 |
| `session/set_mode:plan` is called before `session/prompt` | `coris_agent` driver test (`Script::calls`) | FR-002 |
| Branch two commits ahead of `main` with a local bare remote: the dialog shows "feature into main", the drafted title and body use the template's headings, Cancel leaves the bare remote without the branch | `coris_ui` dialog window test | US2 Independent Test, FR-007 |
| Create pull request pushes to the bare remote (checked with `git2`) and opens the GitHub compare URL (recorded by the test platform) | `coris_ui` | US2.8, US2.10 |
| Changing the base before an edit drafts again; after an edit it does not | `PullRequestForm` unit test, `coris_ui` | US2.6 |
| A diverged remote branch: the error dialog shows git's output and the dialog stays open | `coris_git`, `coris_ui` | US2.9 |
| A credential helper and `GH_TOKEN` in the environment, and a token in an https remote URL: neither appears in the prompt, the URL, the protocol log or the saved state | `coris_agent`, `coris_git` | SC-005 |
| Settings › Agents: "Agent for drafts" set to Fake writes `chat.draft_agent` to the user file; the next draft reads "Drafted by Fake" | `coris_ui` | US3 |

## Manual walk-through

Do this once with the real adapters, then compare the screens with
`../shoal-design/coris/screens/AgentFlow.dc.html` (cards 5 and 6).

1. `cargo run -p coris`, then open a trusted repository that has a GitHub remote.
2. Stage two files and press the sparkle in the commit box:
   - the message streams into the box in the repository's commit style;
   - "Drafted by Claude Code from 2 staged files · Undo · Again" appears under the box;
   - nothing is committed;
   - the sessions sidebar is unchanged.
3. Press Again, then Undo. Then type during a draft: it stops.
4. Settings › Agents: pick Codex as the agent for drafts, then press the sparkle again. The line
   reads "Drafted by Codex".
5. Make a branch with two commits. In the Git Graph, right-click its chip and choose Create Pull
   Request…:
   - the base is `main`;
   - the title and body are drafted;
   - Escape closes the dialog and pushes nothing (check with `git ls-remote`).
6. Open the dialog again and press Create pull request. The branch is pushed and the browser
   opens GitHub's compare page with the title and body filled in. Do not submit it unless you
   mean to.
7. Repeat step 6 from a worktree session's "⋯" menu. The base is the session's base branch.
8. Time one pass from a staged change to a commit with a drafted message, leaving out the
   agent's own time (sparkle, read, Commit): it takes under 20 seconds (SC-004).
9. Open the same repository as an untrusted folder. The first sparkle asks with the trust warning
   before the agent starts.
