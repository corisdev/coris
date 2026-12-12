#!/usr/bin/env bash
# Prepares a release: bumps the workspace version, regenerates CHANGELOG.md,
# commits and tags. Pushing is left to you.
# Usage: scripts/release.sh <version>   e.g. 0.1.0-alpha.2
set -euo pipefail

version=${1:?usage: release.sh <version>}
version=${version#v}
tag="v$version"

cd "$(git rev-parse --show-toplevel)"

if [[ -n $(git status --porcelain) ]]; then
  echo "Working tree is not clean." >&2
  exit 1
fi
if git rev-parse -q --verify "refs/tags/$tag" >/dev/null; then
  echo "Tag $tag already exists." >&2
  exit 1
fi
command -v git-cliff >/dev/null || { echo "git-cliff is required: brew install git-cliff" >&2; exit 1; }

# Bump [workspace.package] version (the first `version =` line in Cargo.toml).
perl -0pi -e "s/^version = \".*?\"/version = \"$version\"/m" Cargo.toml
grep -q "^version = \"$version\"" Cargo.toml || { echo "Could not bump Cargo.toml." >&2; exit 1; }
cargo update --workspace --quiet

git-cliff --tag "$tag" --output CHANGELOG.md

git add Cargo.toml Cargo.lock CHANGELOG.md
git commit --quiet -m "chore(release): $tag"
git tag -a "$tag" -m "Coris $tag"
echo "Tagged $tag. Push with: git push origin HEAD $tag"
