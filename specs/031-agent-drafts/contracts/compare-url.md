# Contract: push and the provider's new pull request page

## Push (`Repository::push_to`)

1. Coris resolves `refs/heads/<head>` and `refs/remotes/<source>/<head>` through `git2`.
2. When both exist and the remote one points to the same commit or a descendant of it, the result
   is `UpToDate` and git is not run.
3. Otherwise Coris runs `git push -u <source> refs/heads/<head>:refs/heads/<head>`. It runs in
   the repository root with no shell and with `GIT_TERMINAL_PROMPT=0`. The user's credential
   helper and SSH agent apply. Coris never adds `--force` or `--force-with-lease`.
4. When git exits with a non-zero status, the result is `GitError::Command(output)`. The UI shows
   `dialog::failure` with the output under Details. The pull request dialog stays open and no
   page is opened.

## URL (`coris_git::compare_url`)

The host and path come from the remote's fetch URL, in any of these forms:

- `https://[user[:pass]@]host[:port]/path(.git)`
- `ssh://[user@]host[:port]/path(.git)`
- `user@host:path(.git)`

User info, a password or token, and the port are never copied into the result. Local paths and
`file://` URLs are refused with "<remote> is not on GitHub or GitLab".

`owner/repo` is the path without `.git`. GitLab may have nested groups (`group/sub/repo`).

Each value is percent-encoded, keeping only the unreserved characters `A–Z a–z 0–9 - . _ ~`. In
GitHub's compare path the `/` of a branch name stays as it is.

| Provider | URL |
|---|---|
| GitHub | `https://<dest host>/<dest owner>/<dest repo>/compare/<base>...<head ref>?expand=1&title=<title>&body=<body>`, where `<head ref>` = `<head>` if the source and destination paths are equal, else `<source owner>:<head>` |
| GitLab (for a fork the target is GitLab's default, the fork's parent: spec Assumptions) | `https://<source host>/<source path>/-/merge_requests/new?merge_request%5Bsource_branch%5D=<head>&merge_request%5Btarget_branch%5D=<base>&merge_request%5Btitle%5D=<title>&merge_request%5Bdescription%5D=<body>` |

**Length.** When the URL with the body is longer than 8,000 bytes, the body parameter is left
out and `body_in_url` is `false`. The UI then puts the body on the clipboard before it opens the
page.

## Notices (US2.10)

| Case | Toast |
|---|---|
| Opened, with the body in the URL | "Pull request opened in the browser" |
| Opened, with the body on the clipboard | "Pull request opened in the browser. The body is on the clipboard; paste it there." |
| The URL cannot be built (local or unknown remote) | checked before the push: error dialog "Cannot create the pull request" with the reason; nothing is pushed and the dialog stays open |
