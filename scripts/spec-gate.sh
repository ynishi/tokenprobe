#!/usr/bin/env bash
# The checks that tie the specification, the issues and the commits together,
# in three modes. The Justfile calls it and passes the pinned whyshelf version
# (`whyshelf_version`); CONTRIBUTING.md ("Verification") says when each runs.
#
#   spec-gate.sh check  <version>           the books are sound and in form
#   spec-gate.sh branch <version>           the commits of the branch since it
#                                           left origin/main are tied to open
#                                           issues that have a milestone, and
#                                           to approved documents
#   spec-gate.sh pushed <version> <before>  the same for the commits pushed
#                                           since <before>, the state of the
#                                           issues apart (a merge closes them)
#
# The range of a mode is fixed by the mode: `branch` starts at the merge base
# with origin/main, `pushed` at the argument. Nothing in the environment makes
# a check smaller. `GH_REPO`, when set, is the repository whose issues are read;
# without it the repository is read from the URL of origin.
#
# Every failure is collected, printed on stderr with the prefix `spec-gate:`,
# and the exit status is 1 if there was one.
#
# How the functions are called. A function that can call `problem` is never
# called inside `$(...)`, a pipe or `< <(...)`: the `failed=1` it sets would be
# set in a subshell and never reach the shell that decides the exit status, and
# the run would pass without a word. A function that has a list to hand back
# fills a global array (`REFS`, `ALL_REFS`, `NAMED`, `CHAIN`) and the caller
# reads that array. A function that judges returns nothing: it calls `problem`.
set -euo pipefail

failed=0

# The issues one commit names (cleared at the entry of `refs_of`), the issues
# every checked commit names, the documents the commits name, and the documents
# one named document stands on.
REFS=()
ALL_REFS=()
NAMED=()
CHAIN=()

# The answers of `whyshelf gate` and `whyshelf status`, read once per run, and
# the repository whose issues are read.
GATE_JSON=""
STATUS_JSON=""
REPO_SLUG=""

problem() {
    echo "spec-gate: $*" >&2
    failed=1
}

finish() {
    if [ "$failed" -ne 0 ]; then
        exit 1
    fi
}

usage() {
    echo "usage: spec-gate.sh check|branch <whyshelf version>" >&2
    echo "       spec-gate.sh pushed <whyshelf version> <commit before the push>" >&2
    exit 2
}

# Print a command's JSON answer on stderr, one line.
show_json() {
    if ! printf '%s' "$1" | jq -c . >&2 2>/dev/null; then
        printf '%s\n' "$1" >&2
    fi
}

require_version() {
    local want="whyshelf $1" got
    got="$(whyshelf --version)" || {
        echo "spec-gate: whyshelf is not installed (want '$want')" >&2
        exit 1
    }
    if [ "$got" != "$want" ]; then
        problem "whyshelf version is '$got', the Justfile pins '$want'"
    fi
}

# The repository the issues are read from: `GH_REPO`, else the URL of origin
# (`git@host:owner/name.git`, `https://host/owner/name`). Sets `REPO_SLUG`.
repo_slug() {
    local url
    if [ -n "${GH_REPO:-}" ]; then
        REPO_SLUG="$GH_REPO"
        return
    fi
    url="$(git remote get-url origin)" || {
        echo "spec-gate: origin has no URL, and GH_REPO is not set; the issues cannot be read" >&2
        exit 1
    }
    url="${url%.git}"
    REPO_SLUG="$(printf '%s' "$url" | sed -E 's#^.*[:/]([^/:]+/[^/:]+)$#\1#')"
    if ! [[ "$REPO_SLUG" =~ ^[^/[:space:]]+/[^/[:space:]]+$ ]]; then
        echo "spec-gate: no owner/name in the URL of origin ('$url'); set GH_REPO" >&2
        exit 1
    fi
}

# The issues a commit names: every line of its message that is `Refs #<n>`,
# whole. `Refs #<n>` has no separator, so git does not read it as a trailer and
# this is the one place that reads it. A line that starts with `Refs` and is
# not of that form is a problem, never skipped. Fills `REFS` with the numbers of
# this commit alone.
refs_of() {
    local commit="$1" body line
    REFS=()
    body="$(git log -1 --format=%B "$commit")" || {
        problem "git log of $commit failed"
        return
    }
    while IFS= read -r line; do
        line="${line%$'\r'}"
        if [[ "$line" =~ ^Refs\ \#([1-9][0-9]*)$ ]]; then
            REFS+=("${BASH_REMATCH[1]}")
        elif [[ "$line" == Refs* ]]; then
            problem "commit $(git rev-parse --short "$commit") has the line '$line'; name one issue to a line, as 'Refs #<n>' and nothing else"
        fi
    done <<<"$body"
}

# The issue is one a branch may work on: it can be read, it is an issue and
# not a pull request, it is open, and it has a milestone.
check_issue() {
    local n="$1" json info is_pr state no_milestone
    if ! json="$(gh api "repos/${REPO_SLUG}/issues/${n}" 2>/dev/null)"; then
        problem "gh could not read #$n in $REPO_SLUG (is gh installed and authenticated?)"
        return
    fi
    info="$(printf '%s' "$json" | jq -r '[has("pull_request"), (.state // "none"), (.milestone == null)] | map(tostring) | join(" ")')" || {
        problem "the answer for #$n is not readable"
        return
    }
    read -r is_pr state no_milestone <<<"$info"
    if [ "$is_pr" = "true" ]; then
        problem "#$n is a pull request, not an issue"
        return
    fi
    if [ "$state" != "open" ]; then
        problem "#$n is $state, not open"
    fi
    if [ "$no_milestone" = "true" ]; then
        problem "#$n has no milestone"
    fi
}

# Every `Whyshelf-Within:` line of a message must be one that git reads as a
# trailer, or whyshelf never sees it. Git's trailer keys do not distinguish
# case, so neither does the count.
check_trailer_place() {
    local commit="$1" body written found
    body="$(git log -1 --format=%B "$commit")" || {
        problem "git log of $commit failed"
        return
    }
    written="$(printf '%s\n' "$body" | grep -ic '^Whyshelf-Within:' || true)"
    if [ "$written" -eq 0 ]; then
        return
    fi
    found="$(git log -1 --format='%(trailers:key=Whyshelf-Within,valueonly)' "$commit")" || {
        problem "git log of $commit failed"
        return
    }
    found="$(printf '%s\n' "$found" | grep -c '[^[:space:]]' || true)"
    if [ "$found" -lt "$written" ]; then
        problem "commit $(git rev-parse --short "$commit") has a Whyshelf-Within line that git does not read as a trailer; make it a paragraph of its own at the end of the message"
    fi
}

# The commits of a range, each tied to the issues it names. A merge commit is
# not one of them: it names no change of its own (the commit a pull request is
# checked out as is made by the hosting service and has no `Refs`; a merge of
# main into a branch is the same), and what it carries is checked in the
# commits it carries. The commits that remain are the only set checked, and an
# empty set is a problem. The second argument says whether the issues named are
# read from the hosting service.
check_commits() {
    local range="$1" with_state="$2" list commit n
    local commits=()
    ALL_REFS=()
    list="$(git rev-list --no-merges "$range")" || {
        problem "git rev-list of $range failed"
        return
    }
    while IFS= read -r commit; do
        if [ -n "$commit" ]; then
            commits+=("$commit")
        fi
    done <<<"$list"
    if [ "${#commits[@]}" -eq 0 ]; then
        problem "no commit of its own to check in $range"
        return
    fi
    for commit in "${commits[@]}"; do
        refs_of "$commit"
        if [ "${#REFS[@]}" -eq 0 ]; then
            problem "commit $(git rev-parse --short "$commit") names no issue; end its message with a line 'Refs #<n>'"
        else
            ALL_REFS+=("${REFS[@]}")
        fi
        check_trailer_place "$commit"
    done
    if [ "$with_state" = "yes" ] && [ "${#ALL_REFS[@]}" -gt 0 ]; then
        list="$(printf '%s\n' "${ALL_REFS[@]}" | sort -un)"
        while IFS= read -r n; do
            if [ -n "$n" ]; then
                check_issue "$n"
            fi
        done <<<"$list"
    fi
}

# `whyshelf gate` over the change since <rev>. Its answer is kept for
# `named_docs`; a refusal is a problem, with its text.
run_gate() {
    local rc=0
    GATE_JSON="$(whyshelf gate --since "$1")" || rc=$?
    if [ "$rc" -ne 0 ]; then
        problem "whyshelf gate --since $1 failed:"
        printf '%s' "$GATE_JSON" | jq -r '.text // .' >&2 || printf '%s\n' "$GATE_JSON" >&2
    fi
}

# The documents the commits name, as `whyshelf gate` read them. Fills `NAMED`.
# The trailer is read there and nowhere else.
named_docs() {
    local list doc
    NAMED=()
    # `by == "none"` is an answer of its own: nothing is named. Any other shape
    # without `.named.refs` as a list is an error, never an empty list.
    list="$(printf '%s' "$1" | jq -r '.named | if .by == "none" then empty elif (.refs | type) == "array" then .refs[].ref else error("no .named.refs") end')" || {
        problem "the answer of whyshelf gate has no readable list of named documents"
        return
    }
    while IFS= read -r doc; do
        if [ -n "$doc" ]; then
            NAMED+=("$doc")
        fi
    done <<<"$list"
}

# A named document, and every document it stands on, is approved and the
# approval holds. `STATUS_JSON` is the answer of `whyshelf status`.
check_approved() {
    local key="$1" trace keys k row
    local owed=()
    if [ -z "$key" ] || [[ "$key" == -* ]] || [[ "$key" =~ [[:space:]] ]]; then
        problem "'$key' is not the key of a document"
        return
    fi
    if ! printf '%s' "$STATUS_JSON" | jq -e --arg k "$key" 'any(.docs[]; (.doc.key | sub("^[^:]*:"; "")) == $k)' >/dev/null 2>&1; then
        problem "a commit names '$key', which whyshelf does not know"
        return
    fi
    trace="$(whyshelf trace -- "$key" 2>/dev/null)" || {
        problem "whyshelf trace $key failed"
        return
    }
    # What a document stands on is what its approval stands on. In whyshelf that
    # is neither a document it replaces nor one a link of it only informs of, as
    # `amends` does: these may be deprecated or retired while the approval holds.
    # The trace holds them, and what they stood on, so the links are walked from
    # the named one, and none that is a `replaces` or an `informs`. A document
    # another link leads to is in the chain all the same, and a link of a meaning
    # not known here is walked. So a pending document that a named one amends is
    # not told of here; it is when a commit names it.
    keys="$(printf '%s' "$trace" | jq -r '
        [.upstream[]? | select(.to.state == "resolved" and .means != "replaces" and .means != "informs")
            | {from: (.from.key // error("a link says not whose it is")), to: .to.doc.key}] as $links
        | {chain: [.root.doc.key], last: [.root.doc.key]}
        | until(.last == [];
            . as {$chain, $last}
            | ([$links[] | select(.from | IN($last[])) | .to] | unique | . - $chain) as $next
            | {chain: ($chain + $next), last: $next})
        | .chain | unique | .[]')" || {
        problem "whyshelf trace $key gave no readable documents"
        return
    }
    CHAIN=()
    while IFS= read -r k; do
        if [ -n "$k" ]; then
            CHAIN+=("$k")
        fi
    done <<<"$keys"
    if [ "${#CHAIN[@]}" -eq 0 ]; then
        problem "whyshelf trace $key named no document, not even $key"
        return
    fi
    for k in "${CHAIN[@]}"; do
        row="$(printf '%s' "$STATUS_JSON" | jq -r --arg k "$k" '.docs[] | select(.doc.key == $k) | "\(.declared) \(.standing)"')" || {
            problem "whyshelf status gave no readable state for $k"
            continue
        }
        if [ "$row" != "approved fresh" ]; then
            owed+=("$k (${row:-unknown})")
        fi
    done
    if [ "${#owed[@]}" -gt 0 ]; then
        problem "approval owed for '$key': ${owed[*]}"
    fi
}

# The documents the commits name, each approved. Naming none is allowed: only
# a change that implements a document names one.
check_named() {
    local doc
    named_docs "$GATE_JSON"
    if [ "${#NAMED[@]}" -eq 0 ]; then
        echo "spec-gate: no document named" >&2
        return
    fi
    if ! STATUS_JSON="$(whyshelf status)"; then
        problem "whyshelf status failed"
        return
    fi
    for doc in "${NAMED[@]}"; do
        check_approved "$doc"
    done
}

mode_check() {
    local out rc=0
    require_version "$1"

    out="$(whyshelf check)" || rc=$?
    if [ "$rc" -ne 0 ]; then
        problem "whyshelf check failed:"
        show_json "$out"
    fi

    rc=0
    whyshelf fmt --check >/dev/null || rc=$?
    if [ "$rc" -ne 0 ]; then
        problem "a document is not in form; run 'whyshelf fmt'"
    fi

    finish
    echo "spec-gate: check ok"
}

mode_branch() {
    local base
    require_version "$1"

    git rev-parse --verify --quiet origin/main >/dev/null || {
        echo "spec-gate: origin/main is not there; fetch it" >&2
        exit 1
    }
    base="$(git merge-base origin/main HEAD)" || {
        echo "spec-gate: no merge base of origin/main and HEAD" >&2
        exit 1
    }
    repo_slug

    run_gate "$base"
    check_commits "${base}..HEAD" yes
    check_named

    finish
    echo "spec-gate: branch ok"
}

mode_pushed() {
    local before="$2"
    require_version "$1"

    git rev-parse --verify --quiet "${before}^{commit}" >/dev/null || {
        echo "spec-gate: '$before' is not a commit here, so the range of the push is not known" >&2
        exit 1
    }

    run_gate "$before"
    check_commits "${before}..HEAD" no
    check_named

    finish
    echo "spec-gate: pushed ok"
}

[ "$#" -ge 2 ] || usage
case "$1" in
    check)
        [ "$#" -eq 2 ] || usage
        mode_check "$2"
        ;;
    branch)
        [ "$#" -eq 2 ] || usage
        mode_branch "$2"
        ;;
    pushed)
        [ "$#" -eq 3 ] || usage
        mode_pushed "$2" "$3"
        ;;
    *) usage ;;
esac
