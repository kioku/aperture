#!/usr/bin/env bash
# Called after a full-history checkout. Peel annotated and lightweight tags alike.
set -euo pipefail

version=${RELEASE_TAG:-${GITHUB_REF#refs/tags/}}
if [[ ! $version =~ ^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]]; then
    echo "::error::Use a release tag in vX.Y.Z format"
    exit 1
fi

revision=$(git rev-parse --verify "refs/tags/$version^{commit}")
[[ $revision == "$GITHUB_SHA" && $revision == "$(git rev-parse HEAD)" ]] || {
    echo "::error::Dispatch from the release revision matching the tag"
    exit 1
}
git merge-base --is-ancestor "$revision" refs/remotes/origin/main
manifest_version=$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml", "rb"))["package"]["version"])')
[[ $version == "v$manifest_version" ]] || {
    echo "::error::Tag and package version must match"
    exit 1
}
printf 'version=%s\nversion_num=%s\nrevision=%s\n' "$version" "$manifest_version" "$revision" >> "$GITHUB_OUTPUT"
