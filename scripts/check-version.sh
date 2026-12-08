#!/bin/sh
# Fails unless the given tag is exactly the version in Cargo.toml, such as
# 0.1.0 (no "v" in front), so every release is named the same way and
# never carries installers of another version.
set -eu
cd "$(dirname "$0")/.."

TAG=${1:?usage: check-version.sh <tag>}
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
if [ "$TAG" != "$VERSION" ]; then
    echo "::error::The tag $TAG must be exactly the version in Cargo.toml: $VERSION."
    exit 1
fi
echo "The tag $TAG matches the version in Cargo.toml."
