#!/usr/bin/env bash
# Builds the program of a release for one target, and makes its archive:
#
#   release-build.sh <target> <directory>
#
# The version is that of the workspace. For a tag, the tag has to name the same.
set -euo pipefail

[ $# -eq 2 ] || { echo "release-build: a target and a directory are needed" >&2; exit 2; }
target="$1"
cd "$(dirname "${BASH_SOURCE[0]}")/.."
version="$(awk -F '"' '/^version = "/ { print $2; exit }' Cargo.toml)"
if [ "${GITHUB_REF_TYPE:-}" = tag ] && [ "$GITHUB_REF_NAME" != "v$version" ]; then
    echo "release-build: the tag $GITHUB_REF_NAME is not v$version" >&2
    exit 1
fi

mkdir -p "$2"
TOKENPROBE_RELEASE="$version" cargo build --release --locked --package tokenprobe --target "$target"
archive="$2/tokenprobe-$version-$target.tar.gz"
# Without this macOS puts a file of its own beside each.
COPYFILE_DISABLE=1 tar -czf "$archive" -C "target/$target/release" tokenprobe -C "$PWD" LICENSE-APACHE LICENSE-MIT README.md
echo "$archive"
