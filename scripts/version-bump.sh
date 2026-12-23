#!/usr/bin/env bash
set -euo pipefail

# Bump version in Cargo.toml, Cargo.lock and the VERSION file
NEW_VERSION="${1:?Usage: $0 <new-version>}"

if ! [[ "$NEW_VERSION" =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-[0-9A-Za-z.-]+)?$ ]]; then
    echo "error: '$NEW_VERSION' is not a semantic version (like 1.2.3 or 1.2.3-rc.1)" >&2
    exit 1
fi

cd "$(dirname "${BASH_SOURCE[0]}")/.."

# Update Cargo.toml version
sed -i "s/^version = \".*\"/version = \"$NEW_VERSION\"/" Cargo.toml

# Update the workspace's own entry in Cargo.lock, and nothing else
cargo update --workspace --offline --quiet

echo "$NEW_VERSION" > VERSION

echo "Bumped to $NEW_VERSION"
