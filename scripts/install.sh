#!/bin/sh
# Installs a released tokenprobe on Linux and macOS, for this user alone.
#
#   sh install.sh             the latest release
#   sh install.sh <version>   that one, which can be older than the one in use
#
#   release.txt, its signature ─> signed by a key below? ─> the version that was asked for?
#     ─> the archive for this machine ─> as release.txt says? ─> it starts, and is that version?
#     ─> <data>/tokenprobe/versions/<version>/tokenprobe ─> <programs>/tokenprobe leads to it
#
# Whatever is not so ends it with the reason, and what was installed before stays in use. The
# versions before stay too; a directory of one that is not in use can be deleted. To undo all of it,
# delete the link and the directory `versions`; the ledger is beside that directory and not in it.
#
# <data> is $XDG_DATA_HOME, or .local/share in the home directory; <programs> is .local/bin there.
set -eu

# The keys that sign a release: the lines of release/allowed_signers.
signers() {
    cat <<'SIGNERS'
SIGNERS
}

say() { printf '%s\n' "install: $*"; }
fail() {
    printf '%s\n' "install: $*; nothing was changed" >&2
    exit 1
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
    curl -fsSL --proto '=https,file' --proto-redir '=https' -o "$2" "$1" || fail "$1 could not be fetched"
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
    signers | grep -q '^[^#]' || fail "this installer holds no key yet, so no release can be checked"
    target="$(target)"
    [ -n "${HOME:-}" ] || fail "HOME is not set"

    # A test takes the releases from a directory; what comes from there is checked the same.
    releases="${TOKENPROBE_RELEASES:-https://github.com/ynishi/tokenprobe/releases}"
    data="${XDG_DATA_HOME:-}"
    case "$data" in /*) ;; *) data="$HOME/.local/share" ;; esac
    versions="$data/tokenprobe/versions"
    link="$HOME/.local/bin/tokenprobe"
    before=
    if [ -L "$link" ]; then
        before="$(readlink "$link")"
        case "$before" in
            "$versions"/*/tokenprobe) before="${before#"$versions"/}" && before="${before%/tokenprobe}" ;;
            *) fail "$link leads to $before, which this did not install; move it away first" ;;
        esac
    elif [ -e "$link" ]; then
        fail "$link is there, and this did not install it; move it away first"
    fi

    mkdir -p "$versions" "$HOME/.local/bin"
    # Beside where it goes, so that it is put there in one go.
    new="$(mktemp -d "$versions/.new.XXXXXX")"
    # Beside the link, for the same reason.
    lead="$HOME/.local/bin/.tokenprobe.$$"
    trap 'rm -rf "$new" "$lead"' EXIT
    trap 'exit 1' HUP INT TERM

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
    if [ -z "$asked" ] && [ -n "$before" ] && is_earlier "$version" "$before"; then
        fail "the latest release is said to be $version, and $before is in use; to go back to it, name it"
    fi

    archive="tokenprobe-$version-$target.tar.gz"
    listed="$(awk -v name="$archive" 'NR > 1 && $2 == name { print $1 }' "$new/release.txt")"
    [ -n "$listed" ] || fail "the release $version holds no program for $target"
    fetch "$from/$archive" "$new/$archive"
    [ "$(digest "$new/$archive")" = "$listed" ] || fail "$archive is not the file that was signed"
    tar -xzf "$new/$archive" -C "$new" tokenprobe || fail "$archive cannot be taken apart"
    said="$("$new/tokenprobe" --version)" || fail "the program does not start on this machine, whose C library may be older than the one it was built with; \`cargo install --locked tokenprobe\` builds one that does"
    [ "$said" = "tokenprobe $version" ] || fail "the program of $version says it is $said"

    mkdir -p "$versions/$version"
    mv -f "$new/tokenprobe" "$versions/$version/tokenprobe"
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
