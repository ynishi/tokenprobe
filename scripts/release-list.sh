#!/usr/bin/env bash
# Writes what a release holds: the list that is signed.
#
#   release-list.sh <version> <commit> <directory of the archives>
#
#   tokenprobe <version> <commit>
#   <sha256>  <file>              a line for each archive
#
# The version is in it, so that an old program cannot be given out as a new one.
set -euo pipefail

[ $# -eq 3 ] || { echo "release-list: a version, a commit and a directory are needed" >&2; exit 2; }
version="$1" commit="$2"
cd "$3"

sum() { if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi; }

echo "tokenprobe $version $commit"
for archive in tokenprobe-"$version"-*.tar.gz; do
    [ -f "$archive" ] || { echo "release-list: no archive of $version is in $3" >&2; exit 1; }
    sum "$archive" | awk '{ print $1 "  " $2 }'
done
