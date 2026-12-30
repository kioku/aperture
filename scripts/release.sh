#!/bin/bash
set -euo pipefail

# Release script - updates version, commits, tags, and pushes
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

# Check we're on main branch
BRANCH=$(git branch --show-current)
if [ "$BRANCH" != "main" ]; then
    echo "Release from main only." >&2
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

# Confirm
echo ""
echo "This will:"
echo "  1. Update Cargo.toml and Cargo.lock to version ${VERSION}"
echo "  2. Commit: 'chore: release v${VERSION}'"
echo "  3. Create tag: v${VERSION}"
echo "  4. Push commit and tag to origin"
echo ""
echo "CI will then handle: crates.io, binaries, GitHub release, Homebrew"
echo ""
echo -e "${YELLOW}Proceed? (y/n)${NC}"
read -r CONFIRM
if [[ $CONFIRM != "y" ]]; then
    echo "Aborted."
    exit 1
fi

# Update only the package version. Cargo must accept the existing resolution.
sed -i.bak '/^\[package\]$/,/^\[/s/^version = ".*"$/version = "'"${VERSION}"'"/' Cargo.toml
sed -i.bak '/^name = "aperture-cli"$/,/^\[/s/^version = ".*"$/version = "'"${VERSION}"'"/' Cargo.lock
rm -f Cargo.toml.bak Cargo.lock.bak
grep -Fxq "version = \"${VERSION}\"" Cargo.toml
cargo check --locked

# Commit
echo -e "${GREEN}Committing...${NC}"
git add Cargo.toml Cargo.lock
git commit -m "chore: release v${VERSION}"

# Tag
echo -e "${GREEN}Creating tag v${VERSION}...${NC}"
git tag "v${VERSION}"

# Push
echo -e "${GREEN}Pushing to origin...${NC}"
git push --atomic origin HEAD:refs/heads/main "refs/tags/v${VERSION}:refs/tags/v${VERSION}"

echo ""
echo -e "${GREEN}Done!${NC}"
echo ""
echo "CI is now running. Monitor progress at:"
echo "  https://github.com/kioku/aperture/actions"
echo ""
echo "Release will be available at:"
echo "  https://github.com/kioku/aperture/releases/tag/v${VERSION}"
