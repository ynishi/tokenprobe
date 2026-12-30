#!/usr/bin/env bash
# Signs a draft release and publishes it. The maintainer runs it, with a key that is on no server:
#
#   just release-sign <version> <private key>
#
#   the draft ─> of the commit this checkout has the tag at? ─> built by release.yml for this tag?
#     ─> every file as release.txt says, and no other? ─> signed ─> the signature holds for
#     release/allowed_signers? ─> asked ─> published
#
# Whatever is not so ends it, and the draft stays a draft.
set -euo pipefail

repo="ynishi/tokenprobe"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
fail() { echo "release-sign: $*; nothing was published" >&2; exit 1; }

[ $# -eq 2 ] || fail "a version and the file of the private key are needed"
version="${1#v}" key="$2" tag="v${1#v}"
[ -f "$key" ] || fail "there is no key at $key"

work="$root/target/release-sign/$version"
rm -rf "$work"
mkdir -p "$work"

[ "$(gh release view "$tag" --repo "$repo" --json isDraft --jq .isDraft)" = true ] ||
    fail "$tag is no draft"
gh release download "$tag" --repo "$repo" --dir "$work"
cd "$work"
[ -f release.txt ] || fail "the draft holds no release.txt"
# One of an earlier try.
rm -f release.txt.sig

# By the tag of this checkout, and not by what GitHub says of it: who takes over the repository
# there can move the tag, and everything below would fit the other commit.
commit="$(git -C "$root" rev-parse --verify --quiet "refs/tags/$tag^{commit}")" ||
    fail "this checkout has no tag $tag"
[ "$(head -n 1 release.txt)" = "tokenprobe $version $commit" ] ||
    fail "release.txt is not of $version at $commit, where the tag of this checkout is"
bash "$root/scripts/release-list.sh" "$version" "$commit" . >listed
cmp -s listed release.txt || fail "the files are not those of release.txt"
rm listed
held="$(find . -type f ! -name release.txt | sed 's|^\./||' | sort)"
[ "$held" = "$(awk 'NR > 1 { print $2 }' release.txt | sort)" ] ||
    fail "the draft holds a file that release.txt does not name"
while read -r file; do
    gh attestation verify "$file" --repo "$repo" --source-ref "refs/tags/$tag" \
        --signer-workflow "$repo/.github/workflows/release.yml" >/dev/null ||
        fail "$file was not built by release.yml for $tag"
done <<<"$held"$'\n'"release.txt"

ssh-keygen -Y sign -f "$key" -n tokenprobe-release release.txt
ssh-keygen -Y verify -f "$root/release/allowed_signers" -I release@tokenprobe \
    -n tokenprobe-release -s release.txt.sig <release.txt >/dev/null ||
    fail "the key is not one of release/allowed_signers"

cat release.txt
printf 'Publish %s with these files? [y/N] ' "$tag"
read -r answer
[ "$answer" = y ] || fail "it was not agreed to"
gh release upload "$tag" release.txt.sig --repo "$repo" --clobber
gh release edit "$tag" --repo "$repo" --draft=false
