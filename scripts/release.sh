#!/bin/bash
set -euo pipefail

# Prepare a version bump, or tag an already reviewed main commit.
# CI handles: crates.io, binaries, GitHub release, Homebrew

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m' # No Color

# Get version from argument or prompt
VERSION="${1:-}"
if [ -z "$VERSION" ]; then
    echo -e "${YELLOW}Enter version (e.g., 0.1.8):${NC}"
    read -r VERSION
fi

# Validate version format
if ! [[ "$VERSION" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ ]]; then
    echo -e "${RED}Error: Invalid version format. Expected: X.Y.Z${NC}"
    exit 1
fi

# Check for uncommitted changes
status=$(git status --porcelain --untracked-files=normal)
if [[ -n "$status" ]]; then
    echo -e "${RED}Error: You have uncommitted changes. Please commit or stash them first.${NC}"
    exit 1
fi

if git show-ref --verify --quiet "refs/tags/v$VERSION"; then
    echo "Release tag already exists." >&2
    exit 1
fi

# Get current version
CURRENT_VERSION=$(grep '^version = ' Cargo.toml | head -1 | sed 's/version = "\(.*\)"/\1/')
echo -e "Current version: ${YELLOW}${CURRENT_VERSION}${NC}"
echo -e "New version:     ${GREEN}${VERSION}${NC}"

if [[ "$CURRENT_VERSION" != "$VERSION" ]]; then
    echo "Prepare Cargo.toml and Cargo.lock for review? (y/n)"
    read -r CONFIRM
    [[ "$CONFIRM" == y ]] || exit 1

    # Update only the package version. Cargo must accept the existing resolution.
    sed -i.bak '/^\[package\]$/,/^\[/s/^version = ".*"$/version = "'"${VERSION}"'"/' Cargo.toml
    sed -i.bak '/^name = "aperture-cli"$/,/^\[/s/^version = ".*"$/version = "'"${VERSION}"'"/' Cargo.lock
    rm -f Cargo.toml.bak Cargo.lock.bak
    grep -Fxq "version = \"${VERSION}\"" Cargo.toml
    cargo check --locked
    echo "Review and merge the version changes with the changelog."
    echo "After CI passes, rerun this helper from the verified main commit."
    exit 0
fi

# Never tag a freshly generated commit. Pin the reviewed revision through
# confirmation, tag creation and the single-ref push.
[[ $(git branch --show-current) == main ]] || {
    echo "Release from main only." >&2
    exit 1
}
revision=$(git rev-parse --verify HEAD)
remote=$(git ls-remote --exit-code origin refs/heads/main)
[[ "$revision" == "${remote%%[[:space:]]*}" ]] || {
    echo "Local HEAD must match origin/main." >&2
    exit 1
}
cargo check --locked
echo "Have review and CI passed for $revision? Push v$VERSION to start release? (y/n)"
read -r CONFIRM
[[ "$CONFIRM" == y ]] || exit 1
git tag "v$VERSION" "$revision"
git push origin "refs/tags/v$VERSION:refs/tags/v$VERSION"

echo ""
echo -e "${GREEN}Done!${NC}"
echo ""
echo "CI is now running. Monitor progress at:"
echo "  https://github.com/kioku/aperture/actions"
echo ""
echo "Release will be available at:"
echo "  https://github.com/kioku/aperture/releases/tag/v${VERSION}"
