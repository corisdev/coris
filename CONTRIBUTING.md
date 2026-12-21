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

After publishing, the release workflow starts
`.github/workflows/package-repository.yml` on `main`, which rebuilds the apt
and dnf repository on GitHub Pages from the published releases (spec `054`).
It can be run by hand (Actions › Package repository › Run workflow) to
rebuild the site; a run builds the whole site, so a re-run is safe.

The Linux packages and the repository are signed with one OpenPGP key. Set it
up once, on a trusted machine:

```sh
gpg --batch --passphrase '' --quick-gen-key 'Coris Packages' rsa4096 sign never
gpg --armor --export <fingerprint> > assets/linux/coris-archive-keyring.asc   # commit this
gpg --armor --export-secret-keys <fingerprint>   # paste as the secret PACKAGE_SIGNING_KEY
```

then keep the private key offline and turn on Pages with the source
"GitHub Actions" (Settings › Pages). Without the secret, or while the public
key file reads `UNSET`, the Linux build fails before any release is created.

To replace the key: add the new public key to
`assets/linux/coris-archive-keyring.asc` (the file may hold several) and
release, so installs receive both keys; switch `PACKAGE_SIGNING_KEY` to the
new key in a later release; then remove the old public key.
