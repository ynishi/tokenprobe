#!/bin/sh
# Installs a released tokenprobe on Linux and macOS, for this user alone.
#
#   sh install.sh             the latest release
#   sh install.sh <version>   that one, which can be older than the one in use
#   sh install.sh --look      installs nothing, and writes the latest version alone
#   sh install.sh --look <version>   the same, when the latest is later than that one, else nothing
#
#   release.txt, its signature ─> signed by a key below? ─> the version that was asked for?
#     ─> none was named: in use already, earlier, or refused before? ─> it ends
#     ─> the archive for this machine ─> as release.txt says? ─> it starts, and is that version?
#     ─> with $TOKENPROBE_LEDGER set: it reads that ledger (`listen --check`)?
#     ─> <data>/tokenprobe/versions/<version>/tokenprobe ─> <programs>/tokenprobe leads to it
#
# Whatever is not so ends it with the reason, and what was installed before stays in use. The
# versions before stay too; a directory of one that is not in use can be deleted. To undo all of it,
# delete the link and the directory `versions`; the ledger is beside that directory and not in it.
#
# A program that was signed, and does not start here or cannot read the ledger, is refused: why is
# kept in versions/.refused/<version>, and it is not fetched again unless it is named.
#
# A request names tokenprobe and the version in use, and nothing else of this machine or its user.
#
# The program holds this script, and runs it to update itself.
#
# <data> is $XDG_DATA_HOME, or .local/share in the home directory; <programs> is .local/bin there.
set -eu

# The keys that sign a release: the lines of release/allowed_signers.
signers() {
    cat <<'SIGNERS'
release@tokenprobe namespaces="tokenprobe-release" ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIKZ5vSbE6wfdl71dXWWs2F7CtpQMIDi1amA/y/Eeb1xG
release@tokenprobe namespaces="tokenprobe-release" ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIP3UOMVEH8nAFbEGDT2D9dNmpybov9T3jUPb/XKkk0pW
SIGNERS
}

say() { printf '%s\n' "install: $*"; }
fail() {
    printf '%s\n' "install: $*; nothing was changed" >&2
    exit 1
}
# Fails, and has this version left alone from now on unless it is named.
refuse() {
    { mkdir -p "$versions/.refused" && printf '%s\n' "$*" >"$versions/.refused/$version"; } ||
        fail "$*; and that it is refused could not be written down"
    fail "$*"
}
# How long a new program is waited for, in seconds.
patience=60
# Runs a program for that long at most, and leaves `$new/late` when it had to be ended. What watches
# it holds nothing of this script open, so that nobody waits for that.
within() {
    rm -f "$new/late"
    "$@" &
    started=$!
    (
        waited=0
        while kill -0 "$started" 2>/dev/null; do
            if [ "$waited" -ge "$patience" ]; then
                : >"$new/late"
                kill -9 "$started"
            fi
            sleep 1
            waited=$((waited + 1))
        done
    ) </dev/null >/dev/null 2>&1 &
    wait "$started"
}
# What the last line of a file says.
last_of() { awk 'NF { last = $0 } END { print last }' "$1"; }
# Fails for a new program that ended with this status, and refuses it when that is its own doing: one
# that was ended from outside, as when memory is short, is tried again.
unfit() {
    if [ -f "$new/late" ]; then refuse "$2 does not end"; fi
    if [ "$1" -gt 128 ]; then fail "$2 was ended by signal $(($1 - 128))"; fi
    refuse "$2 fails: $(last_of "$new/why")"
}
need() { command -v "$1" >/dev/null 2>&1 || fail "$1 is needed and is not here${2:+: $2}"; }

target() {
    case "$(uname -m)" in
        x86_64 | amd64) machine=x86_64 ;;
        aarch64 | arm64) machine=aarch64 ;;
        *) fail "there is no program for a machine of the kind $(uname -m)" ;;
    esac
    case "$(uname -s)" in
        Linux) echo "$machine-unknown-linux-gnu" ;;
        Darwin) echo "$machine-apple-darwin" ;;
        *) fail "there is no program for $(uname -s); \`cargo install --locked tokenprobe\` builds one" ;;
    esac
}

fetch() {
    # One that comes to a stop is given up, and does not hold those who wait for their turn.
    curl -fsSL --connect-timeout 30 --speed-limit 1000 --speed-time 60 -A "tokenprobe${before:+/$before}" --proto '=https,file' --proto-redir '=https' \
        -o "$2" "$1" || fail "$1 could not be fetched"
}

digest() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum <"$1" | cut -d ' ' -f 1
    else
        shasum -a 256 <"$1" | cut -d ' ' -f 1
    fi
}

is_version() { printf '%s\n' "$1" | grep -Eqx '[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?'; }

# Whether the first version is an earlier one than the second. One tried out before a release
# (1.2.0-rc.1) is earlier than the release.
is_earlier() {
    printf '%s %s\n' "$1" "$2" | awk '
        function earlier(x, y) { exit !(x < y) }
        {
            m = index($1, "-"); n = index($2, "-")
            split(m ? substr($1, 1, m - 1) : $1, a, ".")
            split(n ? substr($2, 1, n - 1) : $2, b, ".")
            for (i = 1; i <= 3; i++) if (a[i] + 0 != b[i] + 0) earlier(a[i] + 0, b[i] + 0)
            if (!m || !n) earlier(m ? 0 : 1, n ? 0 : 1)
            k = split(substr($1, m + 1), a, "."); l = split(substr($2, n + 1), b, ".")
            for (i = 1; i <= k && i <= l; i++) {
                x = a[i] ~ /^[0-9]+$/; y = b[i] ~ /^[0-9]+$/
                if (x && y && a[i] + 0 != b[i] + 0) earlier(a[i] + 0, b[i] + 0)
                if (x != y) earlier(y, x)
                if (!x && a[i] "" != b[i] "") earlier(a[i] "", b[i] "")
            }
            earlier(k, l)
        }'
}

main() {
    look=
    if [ "${1:-}" = --look ]; then
        look=yes
        shift
    fi
    [ $# -le 1 ] || fail "it takes one version at most"
    asked="${1:-}"
    asked="${asked#v}"
    [ -z "$asked" ] || is_version "$asked" || fail "$asked is no version"
    need curl
    need tar
    need ssh-keygen "it checks the signature, and comes with OpenSSH (openssh-client)"
    if ssh-keygen -Y verify </dev/null 2>&1 | grep -q 'option -- '; then
        fail "the ssh-keygen here is too old to check a signature; it takes OpenSSH 8.1 or later"
    fi
    command -v sha256sum >/dev/null 2>&1 || need shasum
    signers | grep -q '^[^#]' || { (fail "this installer holds no key yet, so no release can be checked") || exit 3; }
    target="$(target)"
    [ -n "${HOME:-}" ] || fail "HOME is not set"

    # A test takes the releases from a directory; what comes from there is checked the same.
    releases="${TOKENPROBE_RELEASES:-https://github.com/ynishi/tokenprobe/releases}"
    data="${XDG_DATA_HOME:-}"
    case "$data" in /*) ;; *) data="$HOME/.local/share" ;; esac
    versions="$data/tokenprobe/versions"
    link="$HOME/.local/bin/tokenprobe"
    before=
    if [ -n "$look" ]; then
        # The one that was named is the one in use, and nothing here is this script's to look at.
        before="$asked"
        asked=
    elif [ -L "$link" ]; then
        before="$(readlink "$link")"
        case "$before" in
            "$versions"/*/tokenprobe) before="${before#"$versions"/}" && before="${before%/tokenprobe}" ;;
            *) fail "$link leads to $before, which this did not install; move it away first" ;;
        esac
    elif [ -e "$link" ]; then
        fail "$link is there, and this did not install it; move it away first"
    fi

    if [ -n "$look" ]; then
        new="$(mktemp -d)"
        lead="$new/tokenprobe"
    else
        mkdir -p "$versions" "$HOME/.local/bin"
        # Beside where it goes, so that it is put there in one go.
        new="$(mktemp -d "$versions/.new.XXXXXX")"
        # Beside the link, for the same reason.
        lead="$HOME/.local/bin/.tokenprobe.$$"
    fi
    trap 'rm -rf "$new" "$lead"' EXIT
    # A pipe too: the program that runs this can end before it.
    trap 'exit 1' HUP INT PIPE TERM

    version="$asked"
    if [ -z "$version" ]; then
        fetch "$releases/latest/download/release.txt" "$new/latest"
        version="$(awk 'NR == 1 { print $2 }' "$new/latest")"
        is_version "$version" || fail "the latest release does not say its version"
    fi
    from="$releases/download/v$version"
    fetch "$from/release.txt" "$new/release.txt"
    fetch "$from/release.txt.sig" "$new/release.txt.sig"
    signers >"$new/signers"
    ssh-keygen -Y verify -f "$new/signers" -I release@tokenprobe -n tokenprobe-release \
        -s "$new/release.txt.sig" <"$new/release.txt" >/dev/null 2>&1 ||
        fail "the list of the release $version is not signed by a key of tokenprobe"
    signed="$(awk 'NR == 1 && $1 == "tokenprobe" { print $2 }' "$new/release.txt")"
    [ "$signed" = "$version" ] || fail "what is given out as $version was signed as ${signed:-no version}"
    if [ -n "$look" ]; then
        if [ -z "$before" ] || is_earlier "$before" "$version"; then printf '%s\n' "$version"; fi
        exit 0
    fi
    if [ -z "$asked" ] && [ "$version" = "$before" ] && [ -x "$link" ]; then
        say "$link is tokenprobe $version already, which is the latest"
        exit 0
    fi
    if [ -z "$asked" ] && [ -n "$before" ] && is_earlier "$version" "$before"; then
        fail "the latest release is said to be $version, and $before is in use; to go back to it, name it"
    fi
    if [ -z "$asked" ] && [ -f "$versions/.refused/$version" ]; then
        fail "$version was refused here before ($(cat "$versions/.refused/$version")); to try it again, name it"
    fi

    archive="tokenprobe-$version-$target.tar.gz"
    listed="$(awk -v name="$archive" 'NR > 1 && $2 == name { print $1 }' "$new/release.txt")"
    [ -n "$listed" ] || fail "the release $version holds no program for $target"
    fetch "$from/$archive" "$new/$archive"
    [ "$(digest "$new/$archive")" = "$listed" ] || fail "$archive is not the file that was signed"
    tar -xzf "$new/$archive" -C "$new" tokenprobe || fail "$archive cannot be taken apart"
    within "$new/tokenprobe" --version >"$new/said" 2>"$new/why" ||
        unfit $? "the program of $version, started to say its version,"
    said="$(cat "$new/said")"
    [ "$said" = "tokenprobe $version" ] || refuse "the program of $version says it is $said"
    if [ -n "${TOKENPROBE_LEDGER:-}" ]; then
        within "$new/tokenprobe" listen --check >/dev/null 2>"$new/why" || {
            status=$?
            late="$(ls "$new/late" 2>/dev/null || true)"
            # Then it is the ledger, or who holds it now, and nothing is wrong with the new one.
            [ -z "$before" ] || within "$link" listen --check >/dev/null 2>&1 ||
                fail "neither $version nor $before can go on with the ledger: $(last_of "$new/why")"
            [ -z "$late" ] || : >"$new/late"
            unfit "$status" "the program of $version, started to read the ledger,"
        }
    fi

    mkdir -p "$versions/$version"
    mv -f "$new/tokenprobe" "$versions/$version/tokenprobe"
    rm -f "$versions/.refused/$version"
    ln -s "$versions/$version/tokenprobe" "$lead"
    mv -f "$lead" "$link"
    say "$link is tokenprobe $version now${before:+; it was $before}"

    found="$(command -v tokenprobe || true)"
    if [ -z "$found" ]; then
        say "put $HOME/.local/bin on PATH to run it by its name"
    elif [ "$found" != "$link" ]; then
        say "another one is found first: $found"
    fi
    [ -n "$before" ] || say "\`tokenprobe setup install\` has Claude Code use it, after it asked you"
}

# The last line, so that nothing runs of a script that arrived in part.
main "$@"
