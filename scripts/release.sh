#!/usr/bin/env bash
# Open a "bump: version X.Y.Z" pull request for the next release (make release). GitHub tries the downloads on it
# (.github/workflows/app.yml), and merging it publishes them (release.yml).
#
# commitizen works out the version from the commits since the last tag, and updates Cargo.toml, Cargo.lock and
# CHANGELOG.md. main only takes pull requests, so nothing is tagged here. Needs uv, which runs commitizen, and gh.
set -euo pipefail
cd "$(dirname "$0")/.."

if [ -n "$(git status --porcelain)" ]; then
  echo "make release needs a clean working tree" >&2
  exit 1
fi
git switch main
git pull --ff-only --tags
uvx --from commitizen==4.21.0 cz bump --files-only --changelog --yes
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
git switch -c "release/v$version"
git add Cargo.toml Cargo.lock CHANGELOG.md
git commit -m "bump: version $version"
if [ "${1:-}" = --dry-run ]; then
  echo "Dry run: release/v$version is only here. To drop it: git switch main && git branch -D release/v$version"
  exit 0
fi
git push -u origin "release/v$version"
gh pr create --base main --title "bump: version $version" \
  --body "Release v$version. The downloads are tried here. Merging builds them again, then publishes them with the tag v$version."
