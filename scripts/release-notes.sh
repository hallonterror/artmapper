#!/bin/sh
# Prints the CHANGELOG.md section for a version, such as 0.2.0, to use as
# its release notes. Fails if the changelog has no section for it, so a
# release can't go out without one.
set -eu
cd "$(dirname "$0")/.."
VERSION=${1:?usage: release-notes.sh <version>}
NOTES=$(awk -v version="$VERSION" '
    /^## \[/ { inside = index($0, "## [" version "]") == 1; next }
    /^\[[^]]+\]: / { next }
    inside { print }
' CHANGELOG.md | sed '/./,$!d')
if [ -z "$NOTES" ]; then
    echo "::error::CHANGELOG.md has no section for $VERSION. Add one before tagging." >&2
    exit 1
fi
printf '%s\n' "$NOTES"
