# Contributing

## Commit messages

Coris follows [Conventional Commits 1.0](https://www.conventionalcommits.org/en/v1.0.0/).
The changelog and release notes are generated from commit subjects, so the
format is checked: locally by `.githooks/commit-msg`, and on every pull request
by CI.

```
<type>(<scope>)!: <subject>

<body: what changed and why, wrapped at 72>

<footer: BREAKING CHANGE: …, Refs: #123, Co-Authored-By: …>
```

**Subject**: imperative mood, lower-case first word, no trailing period, at
most 72 characters including the prefix. Spec numbers go at the end in
parentheses, e.g. `docs(spec): specify the git panel (004)`.

**Types**

| Type       | Use for                                             | Changelog section |
| ---------- | --------------------------------------------------- | ----------------- |
| `feat`     | a user-visible feature                              | Features          |
| `fix`      | a user-visible bug fix                              | Bug fixes         |
| `perf`     | a performance improvement                           | Performance       |
| `refactor` | code change with no change in behaviour             | Refactoring       |
| `docs`     | documentation and specs (`docs(spec)` for `specs/`) | Documentation / Specifications |
| `test`     | tests only                                          | Tests             |
| `build`    | Cargo, dependencies, toolchain                      | Build             |
| `ci`       | GitHub Actions workflows                            | CI                |
| `style`    | formatting only                                     | (hidden)          |
| `chore`    | anything else; `chore(release)` for version bumps   | Miscellaneous     |
| `revert`   | reverts an earlier commit                           | Reverts           |

**Scopes** (optional): a crate without its `coris_` prefix (`ui`, `settings`,
`git`, `agent`, `lsp`, `terminal`, `project`, `workspace`), or `app` for the
`coris` binary, `spec`, `design`, `deps`, `release`.

**Breaking changes**: add `!` after the type/scope and a `BREAKING CHANGE:`
footer that explains the migration.

Enable the local hook once per clone:

```sh
git config core.hooksPath .githooks
```

## Branches

- `main` is always releasable; CI must pass before merging.
- Work on short-lived branches named `<type>/<short-description>`, where
  `<type>` is one of the commit types above and `<short-description>` is
  lower-case kebab-case (`fix/title-bar-drag`, `refactor/theme-tokens`,
  `docs/design-screens`).
- A spec milestone uses the same form, with the spec's directory name as the
  description: `<type>/<NNN>-<slug>`, the type its main commits will have
  (`specs/004-git-panel/` is built on `feat/004-git-panel`). The number ties
  the branch to its spec, as the `(004)` at the end of commit subjects does.
  Branches created before this rule (`002-rebrand-coris`, `003-main-shell`)
  keep their names.
- Prefer rebasing onto `main` over merge commits; squash fix-up commits
  before merging so every commit on `main` follows the convention.

## Versioning and releases

Coris uses [Semantic Versioning](https://semver.org). Before 1.0, a minor
bump (`0.x.0`) may break things. Pre-releases carry a suffix:
`0.2.0-alpha.1`, `0.2.0-beta.1`, `0.2.0-rc.1`.

To cut a release (needs [git-cliff](https://git-cliff.org)):

```sh
scripts/release.sh 0.1.0-alpha.2   # bumps Cargo.toml, updates CHANGELOG.md, commits and tags
git push origin main v0.1.0-alpha.2
```

Pushing a `v*` tag runs `.github/workflows/release.yml`: it checks, builds
macOS (Apple silicon and Intel) and Linux archives, and publishes a GitHub
Release whose notes come from the changelog. Tags with a `-` suffix are marked
as pre-releases.

Before the draft is created, the build jobs install their own archive with
`assets/site/install.sh`: `scripts/check-install.sh` runs it on the Linux
tarball as a normal user in clean `ubuntu:24.04` and `fedora:43` containers,
and the macOS job runs it on the Apple silicon zip (spec `056`). A failure stops the
release.

The draft is published only once CI has passed on the tagged commit. CI jobs
that never got a runner are re-run for up to two hours. If CI failed or was
cancelled, the release stays a draft: re-run CI (or start it on
the tag: `gh workflow run ci.yml --ref v0.1.0-alpha.2`), then re-run the failed
`publish` job of the release.

After publishing, the release workflow starts `.github/workflows/pages.yml`
on `main`, which deploys the site (`site/`) and the install script
(`assets/site/install.sh`) to GitHub Pages, so
`https://shoaldev.github.io/coris/install.sh` and the docs only change with a
release. It can be run by hand (Actions › Pages › Run
workflow). Pages must use the source "GitHub Actions" (Settings › Pages).

## Site and docs

The home page and the docs are in `site/` (Node.js 22 or newer); each docs page
is an MDX file in `site/content/docs`. Describe only what a release has: planned
features go on the Planned page.

```sh
cd site
npm ci
npm run dev      # http://localhost:3000/coris/
npm run build    # the static site, in dist/client
```
