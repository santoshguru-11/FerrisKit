#!/bin/sh
# Usage: tag.sh go/v1.2.3, after build.sh. Tags a commit that also holds the built files, and leaves the branch as it was.
set -e
cd "$(dirname "$0")/.."
export GIT_INDEX_FILE="$(git rev-parse --absolute-git-dir)/go-package-index"
git read-tree HEAD
git add --force go/engine.wasm.gz go/LICENSE go/THIRD_PARTY_NOTICES.md
tree=$(git write-tree)
rm -f "$GIT_INDEX_FILE"
commit=$(git -c user.name="FerrisKit release" -c user.email="noreply@github.com" commit-tree "$tree" -p HEAD -m "Go package $1")
git tag "$1" "$commit"
