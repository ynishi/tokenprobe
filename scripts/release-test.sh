#!/usr/bin/env bash
# The behaviour of what makes, signs and installs a release, with no network, no key of the
# maintainer and nothing of the user's: a home, releases and keys of its own, and a stand-in for `gh`.
#
#   release-test.sh              with a program that only says its version
#   release-test.sh <archive>    with the program of a release, as release.yml built it
#
# Run by `just release-test`, which `just check` includes.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
export HOME="$tmp/home"
unset XDG_DATA_HOME TOKENPROBE_LEDGER
mkdir -p "$HOME"
link="$HOME/.local/bin/tokenprobe"
versions="$HOME/.local/share/tokenprobe/versions"
bad=0 cases=0

# The machine's own target, as the installer names it.
case "$(uname -m)" in x86_64 | amd64) target=x86_64 ;; *) target=aarch64 ;; esac
case "$(uname -s)" in Darwin) target=$target-apple-darwin ;; *) target=$target-unknown-linux-gnu ;; esac

wrong() { echo "release-test: $*" >&2; bad=$((bad + 1)); }

# A program that says it is this version.
stand_in() {
    printf '#!/bin/sh\necho "tokenprobe %s"\n' "$2" >"$1"
    chmod 755 "$1"
}

key() { ssh-keygen -q -t ed25519 -N '' -C '' -f "$tmp/$1"; }
key ours
key other
signer="release@tokenprobe namespaces=\"tokenprobe-release\" $(cut -d ' ' -f 1,2 "$tmp/ours.pub")"

# The installer, with the key of the test in the place of what it holds.
awk -v signer="$signer" '
    /^SIGNERS$/ { inside = 0 }
    !inside { print }
    /<<.SIGNERS.$/ { inside = 1; print signer }
' "$here/install.sh" >"$tmp/install.sh"

sign() { ssh-keygen -q -Y sign -f "$tmp/$1" -n "${3:-tokenprobe-release}" "$2" 2>/dev/null; }

# Puts a release of a version there, signed. A third argument is the archive to give out.
release() {
    local dir="$tmp/releases/download/v$1" name="tokenprobe-$1-$target.tar.gz"
    rm -rf "$dir"
    mkdir -p "$dir" "$tmp/releases/latest/download"
    if [ -n "${2:-}" ]; then
        cp "$2" "$dir/$name"
    else
        stand_in "$tmp/tokenprobe" "${3:-$1}"
        tar -czf "$dir/$name" -C "$tmp" tokenprobe
    fi
    bash "$here/release-list.sh" "$1" "${commit:-0123456789abcdef}" "$dir" >"$tmp/list"
    mv "$tmp/list" "$dir/release.txt"
    sign ours "$dir/release.txt"
    cp "$dir/release.txt" "$dir/release.txt.sig" "$tmp/releases/latest/download/"
}

# What the installer finds its tools by.
searched="$PATH"
install() {
    env PATH="$searched" TOKENPROBE_RELEASES="file://$tmp/releases" sh "$tmp/install.sh" "$@" >"$tmp/out" 2>&1
}

# In use, and nothing left over of a try.
in_use() {
    [ "$("$link" --version)" = "tokenprobe $1" ] || wrong "$2: $("$link" --version) is in use, not $1"
    [ -z "$(find "$versions" -maxdepth 1 -name '.new.*')" ] || wrong "$2: files of the try are left"
}

works() {
    cases=$((cases + 1))
    local what="$1" version="$2"
    shift 2
    install "$@" || wrong "$what: it failed: $(cat "$tmp/out")"
    in_use "$version" "$what"
}

# It ends with this reason, and what was in use is in use.
stops() {
    cases=$((cases + 1))
    local what="$1" version="$2" why="$3"
    shift 3
    if install "$@"; then wrong "$what: it was installed"; fi
    grep -q "$why" "$tmp/out" || wrong "$what: another reason: $(cat "$tmp/out")"
    in_use "$version" "$what"
}

# It says this and no more, and installs nothing.
looks() {
    cases=$((cases + 1))
    local what="$1" version="$2" says="$3"
    shift 3
    install --look "$@" || wrong "$what: it failed: $(cat "$tmp/out")"
    [ "$(cat "$tmp/out")" = "$says" ] || wrong "$what: it says $(cat "$tmp/out")"
    in_use "$version" "$what"
}

if [ $# -gt 0 ]; then
    [ $# -eq 1 ] || { echo "release-test: one archive at a time" >&2; exit 2; }
    name="$(basename "$1" .tar.gz)"
    case "$name" in
        *-"$target") ;;
        *)
            echo "release-test: $name is not for this machine ($target), and was not run"
            exit 0
            ;;
    esac
    version="${name#tokenprobe-}"
    version="${version%-"$target"}"
    release "$version" "$1"
    works "the program of the release" "$version"
    # It carries SQLite with it, and starts with nothing else there.
    "$link" --ledger "$tmp/ledger.jsonl" label --help >/dev/null || wrong "a command does not start"
    [ "$bad" -eq 0 ] || exit 1
    echo "release-test: $name installs and starts"
    exit 0
fi

# What is held twice is the same.
cases=$((cases + 1))
in_installer="$(awk '/^SIGNERS$/ { inside = 0 } inside { print } /<<.SIGNERS.$/ { inside = 1 }' "$here/install.sh")"
in_file="$(grep -v '^#' "$here/../release/allowed_signers" || true)"
[ "$in_installer" = "$in_file" ] || wrong "scripts/install.sh and release/allowed_signers hold different keys"

release 1.2.0
works "the first" 1.2.0
[ "$(readlink "$link")" = "$versions/1.2.0/tokenprobe" ] || wrong "the link leads elsewhere"
works "the same again" 1.2.0
release 1.10.0
works "the latest" 1.10.0
[ -x "$versions/1.2.0/tokenprobe" ] || wrong "the version before is gone"
archive="$tmp/releases/download/v1.10.0/tokenprobe-1.10.0-$target.tar.gz"
mv "$archive" "$tmp/away"
works "the latest again, with no archive to fetch" 1.10.0
mv "$tmp/away" "$archive"
works "an older one that is named" 1.2.0 1.2.0
works "one named as its tag" 1.10.0 v1.10.0

release 1.10.0-rc.1
stops "one tried out before the release in use" 1.10.0 "to go back to it, name it"
release 1.11.0-rc.2
works "one tried out before the next release" 1.11.0-rc.2
release 1.11.0-rc.10
works "a later one of these" 1.11.0-rc.10
release 1.11.0-rc.9
stops "an earlier one of these" 1.11.0-rc.10 "to go back to it, name it"
works "the release before them, named" 1.10.0 1.10.0

cp "$tmp/releases/download/v1.2.0/"release.txt* "$tmp/releases/latest/download/"
stops "an older one given out as the latest" 1.10.0 "to go back to it, name it"

at="$tmp/releases/download/v1.11.0"
release 1.11.0
echo more >>"$at/tokenprobe-1.11.0-$target.tar.gz"
stops "a changed archive" 1.10.0 "is not the file that was signed"
release 1.11.0
sed -i.before 's/^[0-9a-f]\{64\}/'"$(printf '0%.0s' $(seq 64))"'/' "$at/release.txt"
stops "a changed list" 1.10.0 "is not signed by a key"
release 1.11.0
rm "$at/release.txt.sig"
sign other "$at/release.txt"
stops "a list signed by another key" 1.10.0 "is not signed by a key"
release 1.11.0
rm "$at/release.txt.sig"
sign ours "$at/release.txt" another-use
stops "a signature made for something else" 1.10.0 "is not signed by a key"
release 1.11.0
rm "$at/release.txt.sig"
stops "a list with no signature" 1.10.0 "could not be fetched"
release 1.11.0
cp "$tmp/releases/download/v1.2.0/"* "$at/"
stops "an old release under a new name" 1.10.0 "was signed as 1.2.0" 1.11.0
release 1.11.0 "" 1.2.0
stops "a program that is another version" 1.10.0 "says it is tokenprobe 1.2.0"
stops "a version that is not there" 1.10.0 "could not be fetched" 9.9.9
stops "what is no version" 1.10.0 "is no version" ../1.2.0

# One that starts and cannot read the ledger.
cat >"$tmp/tokenprobe" <<'PROGRAM'
#!/bin/sh
case "$*" in
    "listen --check") echo "tokenprobe: $TOKENPROBE_LEDGER is not for me" >&2 && exit 1 ;;
    *) echo "tokenprobe 1.12.0" ;;
esac
PROGRAM
chmod 755 "$tmp/tokenprobe"
tar -czf "$tmp/unread.tar.gz" -C "$tmp" tokenprobe
release 1.12.0 "$tmp/unread.tar.gz"
export TOKENPROBE_LEDGER="$tmp/ledger.jsonl"

# One that does not end, and one that is ended from outside. The first is left alone from then on, and
# the second is tried again.
sed -i.before 's/^patience=.*/patience=2/' "$tmp/install.sh"
grep -q '^patience=2$' "$tmp/install.sh" || wrong "the time a program is waited for was not set"
programs() {
    printf '#!/bin/sh\n%s\n' "$1" >"$tmp/tokenprobe"
    chmod 755 "$tmp/tokenprobe"
    tar -czf "$tmp/of_ours.tar.gz" -C "$tmp" tokenprobe
    release "$2" "$tmp/of_ours.tar.gz"
}
programs 'while :; do sleep 1; done' 1.11.1
stops "a program that does not end" 1.10.0 "does not end"
stops "the same again" 1.10.0 "was refused here before"
programs 'case "$*" in "listen --check") while :; do sleep 1; done ;; esac; echo tokenprobe 1.11.2' 1.11.2
stops "a program that does not end with the ledger" 1.10.0 "does not end"
programs 'kill -9 $$' 1.11.3
stops "a program that is ended" 1.10.0 "was ended by signal 9"
stops "the same again, which is tried" 1.10.0 "was ended by signal 9"
tar -xzf "$tmp/unread.tar.gz" -C "$tmp"
release 1.12.0 "$tmp/unread.tar.gz"

# While the one in use cannot either, that is no fault of the later one: it is tried again.
sed 's/1\.12\.0/1.10.0/' "$tmp/tokenprobe" >"$tmp/unread"
chmod 755 "$tmp/unread"
mv "$versions/1.10.0/tokenprobe" "$tmp/read"
mv "$tmp/unread" "$versions/1.10.0/tokenprobe"
stops "a ledger that no program can read" 1.10.0 "neither 1.12.0 nor 1.10.0 can"
mv -f "$tmp/read" "$versions/1.10.0/tokenprobe"
stops "a program that cannot read the ledger" 1.10.0 "ledger.jsonl is not for me"
rm "$tmp/releases/download/v1.12.0/tokenprobe-1.12.0-$target.tar.gz"
stops "the same again, which is not fetched" 1.10.0 "was refused here before"
unset TOKENPROBE_LEDGER
release 1.12.0
works "one refused before, named" 1.12.0 1.12.0
works "the one before it, named" 1.10.0 1.10.0

looks "what the latest is" 1.10.0 1.12.0
looks "one later than an earlier one" 1.10.0 1.12.0 1.10.0
looks "one later than the latest" 1.10.0 "" 1.12.0
rm "$tmp/releases/download/v1.12.0/release.txt.sig"
sign other "$tmp/releases/download/v1.12.0/release.txt"
stops "a look at a list signed by another key" 1.10.0 "is not signed by a key" --look

cases=$((cases + 1))
if TOKENPROBE_RELEASES="file://$tmp/releases" sh "$here/install.sh" >"$tmp/out" 2>&1 && [ -z "$in_file" ]; then
    wrong "an installer with no key installs"
fi
in_use 1.10.0 "an installer with no key"

# A machine without `ssh-keygen`, and one with an old one.
mkdir -p "$tmp/few" "$tmp/old"
for tool in sh cat find grep awk uname mkdir mktemp rm readlink cut ln mv tar gzip curl sha256sum shasum; do
    if at_path="$(command -v "$tool")"; then ln -s "$at_path" "$tmp/few/$tool"; fi
done
printf '#!/bin/sh\necho "ssh-keygen: unknown option -- Y" >&2\nexit 1\n' >"$tmp/old/ssh-keygen"
chmod 755 "$tmp/old/ssh-keygen"
release 1.11.0
searched="$tmp/few"
stops "no ssh-keygen" 1.10.0 "ssh-keygen is needed"
searched="$tmp/old:$PATH"
stops "an old ssh-keygen" 1.10.0 "is too old"
searched="$PATH"

mv "$link" "$tmp/kept"
stand_in "$link" 0.0.1
stops "a program that something else put there" 0.0.1 "this did not install it"
rm "$link"
mv "$tmp/kept" "$link"

# The signing, with a stand-in for `gh` that answers from a draft.
mkdir -p "$tmp/bin" "$tmp/checkout/scripts" "$tmp/checkout/release"
cp "$here/release-sign.sh" "$here/release-list.sh" "$tmp/checkout/scripts/"
printf '%s\n' "$signer" >"$tmp/checkout/release/allowed_signers"
cat >"$tmp/bin/gh" <<'STUB'
#!/usr/bin/env bash
case "$1 $2" in
    "release view") cat "$STUB/is_draft" ;;
    "release download") while [ "$1" != --dir ]; do shift; done; cp "$STUB"/draft/* "$2/" ;;
    "attestation verify")
        asked=" $* "
        [[ $asked == *" --repo ynishi/tokenprobe "* ]] &&
            [[ $asked == *" --source-ref refs/tags/v2.0.0 "* ]] &&
            [[ $asked == *" --signer-workflow ynishi/tokenprobe/.github/workflows/release.yml "* ]] &&
            [ ! -f "$STUB/built_elsewhere" ]
        ;;
    "release upload" | "release edit") echo "$2" >>"$STUB/done" ;;
    *) exit 1 ;;
esac
STUB
chmod 755 "$tmp/bin/gh"
export STUB="$tmp/stub"
in_checkout() {
    git -C "$tmp/checkout" -c user.name=test -c user.email=test@example.invalid \
        -c commit.gpgsign=false -c tag.gpgsign=false "$@"
}
in_checkout init --quiet
in_checkout commit --quiet --allow-empty --message one
in_checkout tag v2.0.0
commit="$(in_checkout rev-parse HEAD)"

draft() {
    rm -rf "$STUB"
    mkdir -p "$STUB/draft"
    echo true >"$STUB/is_draft"
    release 2.0.0
    cp "$tmp/releases/download/v2.0.0/"*.tar.gz "$tmp/releases/download/v2.0.0/release.txt" "$STUB/draft/"
}

signing() {
    printf '%s\n' "$1" | PATH="$tmp/bin:$PATH" bash "$tmp/checkout/scripts/release-sign.sh" 2.0.0 "$tmp/$2" >"$tmp/out" 2>&1
}

refused() {
    cases=$((cases + 1))
    if signing "$3" "$4"; then wrong "$1: it was published"; fi
    grep -q "$2" "$tmp/out" || wrong "$1: another reason: $(cat "$tmp/out")"
    [ ! -f "$STUB/done" ] || wrong "$1: something was sent"
}

draft
cases=$((cases + 1))
signing y ours || wrong "a draft is not published: $(cat "$tmp/out")"
[ "$(tr '\n' ' ' <"$STUB/done")" = "upload edit " ] || wrong "the signature does not go before the release"
draft
refused "an answer that is no yes" "was not agreed to" n ours
refused "a key that is not known" "is not one of" y other
echo false >"$STUB/is_draft"
refused "what is published" "is no draft" y ours
draft
touch "$STUB/built_elsewhere"
refused "what was built elsewhere" "was not built by" y ours
draft
echo more >>"$STUB/draft/tokenprobe-2.0.0-$target.tar.gz"
refused "a file that was changed" "are not those of" y ours
draft
echo more >"$STUB/draft/more.txt"
refused "a file more" "does not name" y ours
draft
in_checkout commit --quiet --allow-empty --message two
in_checkout tag --force v2.0.0 >/dev/null
refused "a tag that was moved" "where the tag of this checkout is" y ours
in_checkout tag --delete v2.0.0 >/dev/null
refused "a tag this checkout does not have" "has no tag v2.0.0" y ours

[ "$bad" -eq 0 ] || { echo "release-test: $bad of what was looked at is wrong" >&2; exit 1; }
echo "release-test: $cases cases ok"
