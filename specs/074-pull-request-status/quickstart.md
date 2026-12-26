# Quickstart: Pull request status

## Core

```sh
cargo test -p coris_git github
cargo test -p coris_agent pull_request
```

A stand-in for `gh`, `crates/coris_git/tests/fixtures/gh`, writes down what it is asked and answers from files. No network, no login.

| Proves | Where |
|---|---|
| The commands of `contracts/gh.md` and no other; environment, folder, 20 s; no token in any argument (FR-001 to FR-003) | `coris_git` |
| Each row of "Reading the answer"; an unknown word; a login that sees only one of two repositories | `coris_git` |
| Fork, parent, other people's branch of the same name, several pull requests (US1.7) | `coris_git` |
| Each mark; more than 100 checks; a required check that never reported | `coris_git` |
| The end of a log: colours, times, later steps, one line of 1 MB | `coris_git` |
| The table of `Schedule`; ten sessions for an hour stay under 500 points (SC-003) | `coris_git` |
| The two tables of "The switch" (FR-021) | `coris_git` |
| The table of `Fixing` (FR-012); what is told, once (US4.1 to 4.3) | `coris_agent` |

## Window

`cargo test -p coris_ui github` covers each "Independent Test" of the spec, both dialogs by keyboard with the focus on Cancel (FR-021), that Cancel sends nothing, and that without `gh` nothing is started (SC-005).

## With GitHub, reading only

```sh
CORIS_GH_REPO=<owner/name> CORIS_GH_BRANCHES=<a,b> \
  cargo test -p coris_git --test github_live -- --ignored --nocapture
```

Finds and reads the pull requests of these branches of a public repository with your own `gh`. It changes nothing.

## By hand

In a repository made for this, since 5 to 8 change it:

1. A pull request with one failing and one passing check: chip, popover, "Add to message", Enter.
2. Two comments; one to the agent; the place opens the file.
3. "Fix failing checks" on, a check that the agent can fix; one that it cannot.
4. `gh auth logout`, then a network that is off.
5. A required check that takes minutes: "Merge when ready" on; close Coris; it merges; start Coris.
6. The same, but let the check pass while the dialog is open: it asks again with "now" and nothing is merged.
7. "Merge Now…", with a push from elsewhere while the dialog is open: nothing is merged.
8. Turn it on in the browser and off again; convert to a draft; turn auto-merge off in the repository.

## Screenshots

`cargo run -p coris_ui --features visual-test --example shot -- <folder> <out.png> pull[=<view>]` against cards 1 to 14 of `screens/PullRequest.dc.html`.
