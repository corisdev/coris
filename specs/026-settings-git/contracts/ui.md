# UI contract: Git settings page

Layout, sizes, colors and labels come from `../shoal-design/coris/screens/SettingsGit.dc.html` @ `26e4c8c`. Rows reuse the anatomy and element ids of General (`014` contracts/ui.md): a row id `git-stashes` gives `general-row-git-stashes`, `general-switch-git-stashes`, `general-dot-…`, `general-from-…`, `general-reset-…`; dot at −8 px, title with origin in `subtle` 11.5, hint in `muted` 12, Reset chip, control at the right, 44 px rows.

## Page header

- Title "Git", text "How the Git Graph shows a repository, who commits in it, where it pushes, and how issues and pull requests are linked.", and a link "Open Git Graph" that opens the graph at the scope's folder (or the first repository at User/Workspace).
- Scope chips "Editing User Workspace <folders…>" as on General, sharing its selection.
- **Scope note**:
  - User: "Your defaults for every repository. The groups marked “per repository” need a folder."
  - Workspace: "Defaults for the folders of this workspace. The groups marked “per repository” need a folder."
  - Folder: "The repository in <folder>. A dot marks a setting changed here."

## GRAPH

| Row id | Title | Hint | Control | Key |
|---|---|---|---|---|
| `git-branches` | Initial branches | When the graph opens | chip "<label> ▾" → menu Show All / Current and main / Current only, current checked | `git.graph.branches` |
| `git-stashes` | Show stashes | Stashes appear as their own rows | switch with On/Off label | `git.graph.show_stashes` |
| `git-tags` | Show tags | Tag chips next to the commit they point at | switch | `git.graph.show_tags` |
| `git-reflog` | Include reflog-only commits | Not reachable from a branch or tag | switch | `git.graph.include_reflog_commits` |
| `git-firstp` | First parent only | Hides the commits a merge brought in | switch | `git.graph.first_parent_only` |

Origin label: "" at User or when set at the scope; "From Workspace" at a folder when the workspace sets it; else "From User".

## USER DETAILS · PER REPOSITORY

| Row id | Title | Sub | Control |
|---|---|---|---|
| `git-uname` | User name | `user.name` (mono) + origin | field; "Remove" chip when set locally |
| `git-uemail` | User email | `user.email` (mono) + origin | field; "Remove" chip when set locally |

Origin: dot + nothing when local; "· global" when inherited; field placeholder "Not set" when there is no value.

## SAVED AS

Mono 12 block, research R12. Example at folder `api`:

```text
// api/.coris/settings.json
"git": { "graph": {
  "branches": "current_and_main",
  "show_stashes": true,
  "show_tags": true,
  "include_reflog_commits": true,
  "first_parent_only": false
} }
# api/.git/config (written by Git)
[user]
    email = you@work.example
```

## REMOTES · PER REPOSITORY

- Header row: REMOTE / URL / ACTIONS.
- One row per remote (`git-remote-<name>`): name (mono) and note under it; `fetch <url>` and `push <url | same as fetch | no_push>` (masked, research R8); push "same as fetch" in `subtle`, `no_push` in `warning`.
- Actions, icon buttons with tooltips: `git-remote-<name>-fetch` "Fetch from this remote", `-prune` "Prune deleted remote branches", `-edit` "Edit remote", `-delete` "Delete remote".
- Footer: "Stored by Git in <folder>/.git/config" in `muted`, chip `git-remote-add` "Add remote".

**Dialogs**:

| Dialog | Fields | Buttons |
|---|---|---|
| Add remote | Name, Fetch URL, Push URL (placeholder "Same as fetch URL") | Cancel, Add remote (disabled while Name or Fetch URL is blank) |
| Edit remote <name> | same, prefilled with stored values | Cancel, Save |
| Delete remote <name>? | text: "Its remote-tracking branches are deleted too. The repository on the server is not touched." | Cancel, Delete (destructive) |

The dialog closes and the write runs through the git panel (trust check first); a git refusal opens the git panel's error dialog with git's output.

## ISSUE LINKING · PER REPOSITORY and PULL REQUEST CREATION · PER REPOSITORY

Drawn as the design with its default values, always disabled (0.45, no mouse events). Caption right side: "Not available yet" in `subtle`, tooltip "Issue linking comes with commit links" / "Pull requests come with the Create pull request action" (research R9).

## Locked and missing states (research R11)

- User/Workspace: the four per-repository captions get the 12 lock icon and "Pick a folder to edit" (`primary`, selects the first folder); cards at 0.45, no mouse events.
- Folder without a repository: the User details and Remotes cards hold "<folder> is not a Git repository." (`git-message-user`, `git-message-remotes`) in `muted`.
- First read: "Reading…" in `muted` inside the cards.

## Git Graph toolbar

- `graph-settings`: icon button after Refresh, gear icon 15 px, tooltip "Repository settings". Opens Settings → Git with the folder scope of the repository shown.

## Navigation and status bar

- `settings-nav-git` "Git" between Permissions and Appearance.
- Status bar while Git is active: left "Settings"; right "Saved to <file>" (User, Workspace) or "Saved to <folder>/.coris/settings.json and <folder>/.git/config" (folder). `~` for home.

## Shell methods (`coris_ui`)

| Method | Does |
|---|---|
| `open_git_settings(root: Option<PathBuf>)` | opens Settings at Git; `Some(root)` selects that folder scope |
| `git_page(cx) -> AnyElement` | draws the page |
| `read_git_page(cx)` | background read of identity and remotes for `GitPage::root` |
| `write_identity(field, Option<String>, cx)` | `set_identity` in the background, then re-read |
| `remote_action(name, RemoteOp, cx)` | Fetch / Prune in the background |
| `open_remote_dialog(Option<RemoteInfo>, window, cx)` / `confirm_delete_remote(name, window, cx)` | the dialogs |

## Visual contract

```sh
cargo run -p coris_ui --features visual-test --example shot -- <folder> /tmp/git.png git
```

Compared with `SettingsGit.dc.html` at 1440×900, folder scope: sizes within 1 px.
