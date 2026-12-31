#!/usr/bin/env bash
# The behaviour of scripts/spec-gate.sh, with no network and no real whyshelf:
# a scratch repository (and a clone of it, so that `origin/main` is there), and
# stubs of `gh` and `whyshelf` placed first on PATH that answer from files the
# cases write. Each case runs the script in the clone and checks the exit
# status and, where it matters, a word of what the script said on stderr.
# Run by `just spec-gate-test`, which `just check` includes.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
gate="$here/spec-gate.sh"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

work="$tmp/work"
export STUB_DIR="$tmp/stub"
export GH_REPO="owner/repo"
export PATH="$tmp/bin:$PATH"
export GIT_CONFIG_GLOBAL=/dev/null
export GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=test GIT_AUTHOR_EMAIL=test@example.invalid
export GIT_COMMITTER_NAME=test GIT_COMMITTER_EMAIL=test@example.invalid

mkdir -p "$tmp/bin" "$STUB_DIR"

cat >"$tmp/bin/gh" <<'STUB'
#!/usr/bin/env bash
# `gh api repos/<owner>/<name>/issues/<n>`: the file of that issue, or a failure.
echo "$*" >>"$STUB_DIR/gh.log"
[ "${1:-}" = "api" ] || exit 1
n="${2##*/}"
[ -f "$STUB_DIR/issue-$n.json" ] || exit 1
cat "$STUB_DIR/issue-$n.json"
STUB

cat >"$tmp/bin/whyshelf" <<'STUB'
#!/usr/bin/env bash
case "${1:-}" in
    --version) echo "whyshelf ${STUB_WS_VERSION:-0.5.0}" ;;
    check)
        echo '{"ok":true}'
        exit "${STUB_CHECK_RC:-0}"
        ;;
    fmt) exit "${STUB_FMT_RC:-0}" ;;
    gate)
        cat "$STUB_DIR/gate.json"
        exit "${STUB_GATE_RC:-0}"
        ;;
    status) cat "$STUB_DIR/status.json" ;;
    trace)
        shift
        [ "${1:-}" = "--" ] && shift
        [ -f "$STUB_DIR/trace-$1.json" ] || exit 1
        cat "$STUB_DIR/trace-$1.json"
        ;;
    *) exit 1 ;;
esac
STUB
chmod +x "$tmp/bin/gh" "$tmp/bin/whyshelf"

# --- what the stubs answer ---------------------------------------------------

gate_none() {
    printf '%s' '{"outcome":{"outcome":"passes"},"named":{"by":"none"},"text":"passes"}' >"$STUB_DIR/gate.json"
}

# gate_names KEY...: the documents `whyshelf gate` says the commits name.
gate_names() {
    local refs="" k
    for k; do
        refs="${refs:+$refs,}{\"ref\":\"$k\"}"
    done
    printf '{"outcome":{"outcome":"passes"},"named":{"by":"declared","key":"Whyshelf-Within","refs":[%s]},"text":"passes"}' "$refs" >"$STUB_DIR/gate.json"
}

# status_docs "<book:KEY> <declared> <standing>"...
status_docs() {
    local docs="" spec key declared standing
    for spec; do
        read -r key declared standing <<<"$spec"
        docs="${docs:+$docs,}{\"doc\":{\"key\":\"$key\"},\"declared\":\"$declared\",\"standing\":\"$standing\"}"
    done
    printf '{"docs":[%s]}' "$docs" >"$STUB_DIR/status.json"
}

# trace_of KEY ROOT [[FROM>]UPSTREAM[=MEANS]]...: what `whyshelf trace -- KEY`
# answers. An upstream entry has the document the link is of (ROOT unless
# given, and left out when FROM is empty), the link, its meaning (`depends`,
# `informs` or `replaces`, `depends` unless given) and the document it reaches.
trace_of() {
    local name="$1" root="$2" ups="" k means from of
    shift 2
    for k; do
        means="depends"
        from="$root"
        if [[ "$k" == *">"* ]]; then
            from="${k%%>*}"
            k="${k#*>}"
        fi
        if [[ "$k" == *=* ]]; then
            means="${k#*=}"
            k="${k%%=*}"
        fi
        of=""
        if [ -n "$from" ]; then
            of="\"from\":{\"key\":\"$from\"},"
        fi
        ups="${ups:+$ups,}{$of\"link\":\"link-$means\",\"means\":\"$means\",\"to\":{\"doc\":{\"key\":\"$k\"},\"state\":\"resolved\"}}"
    done
    printf '{"root":{"doc":{"key":"%s"}},"upstream":[%s]}' "$root" "$ups" >"$STUB_DIR/trace-$name.json"
}

# issue N STATE yes|no [pr]: the answer for the issue (milestone or none).
issue() {
    local n="$1" state="$2" milestone="null" extra=""
    if [ "$3" = "yes" ]; then
        milestone='{"title":"M1"}'
    fi
    if [ "${4:-}" = "pr" ]; then
        extra=',"pull_request":{"url":"x"}'
    fi
    printf '{"number":%s,"state":"%s","milestone":%s%s}' "$n" "$state" "$milestone" "$extra" >"$STUB_DIR/issue-$n.json"
}

# --- the repository ----------------------------------------------------------

git init -q -b main "$tmp/origin"
git -C "$tmp/origin" commit -q --allow-empty -m "base"
git -C "$tmp/origin" commit -q --allow-empty -m "second"
git clone -q "$tmp/origin" "$work"

# commit SUBJECT [PARAGRAPH]...
commit() {
    local subject="$1" p
    local args=(-q --allow-empty -m "$subject")
    shift
    for p; do
        args+=(-m "$p")
    done
    git -C "$work" commit "${args[@]}"
}

# --- the cases ---------------------------------------------------------------

cases=0
bad=0
rc=0

# A fresh branch from origin/main, and the answers of a good project: two
# approved documents, ADR-1 standing on ADR-2, and an open issue 1 with a
# milestone.
begin() {
    git -C "$work" checkout -q -B topic origin/main
    rm -f "$STUB_DIR"/*.json "$STUB_DIR/gh.log"
    unset STUB_WS_VERSION STUB_CHECK_RC STUB_FMT_RC STUB_GATE_RC
    gate_none
    status_docs "adr:ADR-1 approved fresh" "adr:ADR-2 approved fresh"
    trace_of ADR-1 adr:ADR-1 adr:ADR-2
    trace_of ADR-2 adr:ADR-2
    issue 1 open yes
}

run() {
    rc=0
    (cd "$work" && bash "$gate" "$@") >"$tmp/out" 2>"$tmp/err" || rc=$?
}

# expect WHAT WANT-STATUS [WORD-ON-STDERR]
expect() {
    local what="$1" want="$2" word="${3:-}"
    cases=$((cases + 1))
    if [ "$rc" -ne "$want" ]; then
        echo "FAIL $what: exit $rc, want $want" >&2
        sed 's/^/    /' "$tmp/err" >&2
        bad=$((bad + 1))
        return
    fi
    if [ -n "$word" ] && ! grep -qF -- "$word" "$tmp/err"; then
        echo "FAIL $what: stderr has no '$word'" >&2
        sed 's/^/    /' "$tmp/err" >&2
        bad=$((bad + 1))
    fi
}

# 1. A good commit: names an open issue with a milestone, names no document.
begin
commit "good" "Refs #1"
run branch 0.5.0
expect "1 good commit" 0 "no document named"
cases=$((cases + 1))
if ! grep -qF "repos/owner/repo/issues/1" "$STUB_DIR/gh.log"; then
    echo "FAIL 1 the issue was not read from GH_REPO" >&2
    bad=$((bad + 1))
fi

# 2. A commit that names no issue.
begin
commit "no issue"
run branch 0.5.0
expect "2 no Refs" 1 "names no issue"

# 3. An issue that may not be worked on.
begin
issue 1 closed yes
commit "closed" "Refs #1"
run branch 0.5.0
expect "3 closed issue" 1 "not open"

begin
issue 1 open no
commit "no milestone" "Refs #1"
run branch 0.5.0
expect "3 issue without milestone" 1 "no milestone"

begin
issue 3 open yes pr
commit "pull request" "Refs #3"
run branch 0.5.0
expect "3 pull request" 1 "pull request"

begin
commit "unreadable" "Refs #9"
run branch 0.5.0
expect "3 gh fails" 1 "could not read"

# 4. A Refs line that is not `Refs #<n>`.
begin
commit "two" "Refs #1, #2"
run branch 0.5.0
expect "4 two issues on a line" 1 "Refs #1, #2"

begin
commit "colon" "Refs: #1"
run branch 0.5.0
expect "4 colon" 1 "Refs: #1"

# 5. A named document must be approved, with what it stands on.
begin
gate_names ADR-1
status_docs "adr:ADR-1 pending none" "adr:ADR-2 approved fresh"
commit "pending" "Refs #1" "Whyshelf-Within: ADR-1"
run branch 0.5.0
expect "5 pending" 1 "approval owed"

begin
gate_names ADR-1
status_docs "adr:ADR-1 approved fresh" "adr:ADR-2 approved stale"
commit "stale upstream" "Refs #1" "Whyshelf-Within: ADR-1"
run branch 0.5.0
expect "5 upstream stale" 1 "approval owed"

begin
gate_names ADR-1
commit "approved" "Refs #1" "Whyshelf-Within: ADR-1"
run branch 0.5.0
expect "5 approved" 0

# A document the named one replaces is deprecated by that: it is not what the
# named one stands on, so it is not owed an approval.
begin
gate_names ADR-1
status_docs "adr:ADR-1 approved fresh" "adr:ADR-2 approved fresh" "adr:ADR-0 deprecated fresh"
trace_of ADR-1 adr:ADR-1 adr:ADR-2 adr:ADR-0=replaces
commit "replaces" "Refs #1" "Whyshelf-Within: ADR-1"
run branch 0.5.0
expect "5 replaced document is not owed" 0

begin
gate_names ADR-1
status_docs "adr:ADR-1 approved fresh" "adr:ADR-2 pending none" "adr:ADR-0 deprecated fresh"
trace_of ADR-1 adr:ADR-1 adr:ADR-2 adr:ADR-0=replaces
commit "replaces" "Refs #1" "Whyshelf-Within: ADR-1"
run branch 0.5.0
expect "5 replaces does not excuse a pending upstream" 1 "adr:ADR-2"

# Nor is what the replaced one stood on, however far up the replacing one is.
begin
gate_names ADR-1
status_docs "adr:ADR-1 approved fresh" "adr:ADR-2 approved fresh" "adr:ADR-0 deprecated fresh" "adr:ADR-9 retired fresh"
trace_of ADR-1 adr:ADR-1 adr:ADR-2 "adr:ADR-2>adr:ADR-0=replaces" "adr:ADR-0>adr:ADR-9"
commit "past replaced" "Refs #1" "Whyshelf-Within: ADR-1"
run branch 0.5.0
expect "5 what a replaced document stood on is not owed" 0

# It is owed when another way leads to it.
begin
gate_names ADR-1
status_docs "adr:ADR-1 approved fresh" "adr:ADR-2 approved fresh" "adr:ADR-0 deprecated fresh" "adr:ADR-9 retired fresh"
trace_of ADR-1 adr:ADR-1 adr:ADR-0=replaces "adr:ADR-0>adr:ADR-9" adr:ADR-2 "adr:ADR-2>adr:ADR-9"
commit "past replaced and not" "Refs #1" "Whyshelf-Within: ADR-1"
run branch 0.5.0
expect "5 what another way leads to is owed" 1 "adr:ADR-9"

# A document a link only informs of, such as one the named one amends, is not
# what its approval stands on: neither it nor what it stood on is owed.
begin
gate_names ADR-1
status_docs "adr:ADR-1 approved fresh" "adr:ADR-2 approved fresh" "adr:ADR-8 retired retired" "adr:ADR-9 retired retired"
trace_of ADR-1 adr:ADR-1 adr:ADR-2 adr:ADR-8=informs "adr:ADR-8>adr:ADR-9"
commit "amends" "Refs #1" "Whyshelf-Within: ADR-1"
run branch 0.5.0
expect "5 what a link informs of is not owed, nor what that stood on" 0

begin
gate_names ADR-1
status_docs "adr:ADR-1 approved fresh" "adr:ADR-2 approved fresh" "adr:ADR-8 approved fresh" "adr:ADR-9 pending none"
trace_of ADR-1 adr:ADR-1 adr:ADR-8=informs "adr:ADR-8>adr:ADR-9" adr:ADR-2 "adr:ADR-2>adr:ADR-9"
commit "amends and stands on" "Refs #1" "Whyshelf-Within: ADR-1"
run branch 0.5.0
expect "5 informs does not excuse what another way leads to" 1 "adr:ADR-9"

# A link of a meaning the gate does not know is walked, never left out.
begin
gate_names ADR-1
status_docs "adr:ADR-1 approved fresh" "adr:ADR-2 pending none"
trace_of ADR-1 adr:ADR-1 adr:ADR-2=other
commit "a meaning not known" "Refs #1" "Whyshelf-Within: ADR-1"
run branch 0.5.0
expect "5 link of a meaning not known" 1 "adr:ADR-2"

# An approval is asked of the whole way up, not of the first step.
begin
gate_names ADR-1
status_docs "adr:ADR-1 approved fresh" "adr:ADR-2 approved fresh" "adr:ADR-3 pending none"
trace_of ADR-1 adr:ADR-1 adr:ADR-2 "adr:ADR-2>adr:ADR-3" "adr:ADR-3>adr:ADR-1"
commit "far upstream" "Refs #1" "Whyshelf-Within: ADR-1"
run branch 0.5.0
expect "5 far upstream pending, in a ring" 1 "adr:ADR-3"

# A link that does not say whose it is cannot be walked, and is no pass.
begin
gate_names ADR-1
trace_of ADR-1 adr:ADR-1 ">adr:ADR-2"
commit "a link of none" "Refs #1" "Whyshelf-Within: ADR-1"
run branch 0.5.0
expect "5 link without its document" 1 "no readable documents"

# What `whyshelf gate` says of the documents named has to be readable.
begin
printf '%s' '{"outcome":{"outcome":"passes"},"text":"passes"}' >"$STUB_DIR/gate.json"
commit "no .named" "Refs #1"
run branch 0.5.0
expect "5 gate answer without .named" 1 "no readable list"

# 6. A trailer in the paragraph of the Refs line is not read by git.
begin
commit "same paragraph" $'Refs #1\nWhyshelf-Within: ADR-1'
run branch 0.5.0
expect "6 same paragraph" 1 "trailer"

# 7. An empty range.
begin
run branch 0.5.0
expect "7 empty range" 1 "no commit of its own"

# 8. A push to main: Refs and the place of the trailer, not the issue's state.
begin
issue 1 closed yes
commit "squash" "Refs #1"
: >"$STUB_DIR/gh.log"
run pushed 0.5.0 "$(git -C "$work" rev-parse origin/main)"
expect "8 push, closed issue" 0
cases=$((cases + 1))
if [ -s "$STUB_DIR/gh.log" ]; then
    echo "FAIL 8 a push read the state of an issue" >&2
    bad=$((bad + 1))
fi

begin
commit "squash" "no Refs here"
run pushed 0.5.0 "$(git -C "$work" rev-parse origin/main)"
expect "8 push without Refs" 1 "names no issue"

begin
commit "squash" "Refs #1"
run pushed 0.5.0 0000000000000000000000000000000000000000
expect "8 push, before is all zeros" 1 "range of the push"

begin
gate_names ADR-1
status_docs "adr:ADR-1 pending none" "adr:ADR-2 approved fresh"
commit "squash" "Refs #1" "Whyshelf-Within: ADR-1"
run pushed 0.5.0 "$(git -C "$work" rev-parse origin/main)"
expect "8 push, document pending" 1 "approval owed"

# 9. The version of whyshelf is the one the Justfile pins.
begin
STUB_WS_VERSION=0.4.0 run check 0.5.0
expect "9 wrong version" 1 "version"

begin
run check 0.5.0
expect "9 check" 0 ""

begin
STUB_CHECK_RC=1 run check 0.5.0
expect "9 check fails" 1 "whyshelf check failed"

begin
STUB_FMT_RC=1 run check 0.5.0
expect "9 not in form" 1 "not in form"

begin
commit "refused" "Refs #1"
STUB_GATE_RC=1 run branch 0.5.0
expect "9 gate refuses" 1 "whyshelf gate"

# 10. The checkout of a pull request is a merge commit made by the hosting
# service; the commits it carries are the ones checked.
begin
git -C "$work" checkout -q -B feat origin/main
commit "good" "Refs #1"
git -C "$work" checkout -q -B topic origin/main
git -C "$work" merge -q --no-ff -m "Merge feat" feat
run branch 0.5.0
expect "10 merge commit over a good commit" 0

begin
git -C "$work" checkout -q -B feat origin/main
commit "no issue"
git -C "$work" checkout -q -B topic origin/main
git -C "$work" merge -q --no-ff -m "Merge feat" feat
run branch 0.5.0
expect "10 merge commit over a commit without Refs" 1 "names no issue"

# 11. The key of a trailer is read without regard to case.
begin
commit "lower case" $'Refs #1\nwhyshelf-within: ADR-1'
run branch 0.5.0
expect "11 lower case, same paragraph" 1 "trailer"

# 12. A Refs line of the wrong form fails the run whatever commit follows or
# precedes it. The commit with the wrong line has a good line too, so the
# wrong line is the only thing that can fail the run.
begin
commit "wrong form" $'Refs #1\nRefs #1, #2'
commit "good" "Refs #1"
run branch 0.5.0
expect "12 wrong form, then good" 1 "Refs #1, #2"

begin
commit "good" "Refs #1"
commit "wrong form" $'Refs #1\nRefs #1, #2'
run branch 0.5.0
expect "12 good, then wrong form" 1 "Refs #1, #2"

# 13. A named document that whyshelf does not know, and one that is an option.
begin
gate_names ADR-9
commit "unknown" "Refs #1" "Whyshelf-Within: ADR-9"
run branch 0.5.0
expect "13 unknown document" 1 "does not know"

begin
gate_names -x
commit "option" "Refs #1" "Whyshelf-Within: -x"
run branch 0.5.0
expect "13 key that is an option" 1 "not the key"

# 14. A range of merge commits only has no commit of its own.
begin
merge_only="$(git -C "$work" commit-tree "origin/main^{tree}" -p origin/main -p origin/main~1 -m "Merge")"
git -C "$work" checkout -q -B topic "$merge_only"
run branch 0.5.0
expect "14 branch, merge commits only" 1 "no commit of its own"

run pushed 0.5.0 "$(git -C "$work" rev-parse origin/main)"
expect "14 push, merge commits only" 1 "no commit of its own"

# 15. A commit that names an issue does not cover the one after it, nor the
# one before it.
begin
commit "good" "Refs #1"
commit "no issue"
run branch 0.5.0
expect "15 good, then none" 1 "names no issue"

begin
commit "no issue"
commit "good" "Refs #1"
run branch 0.5.0
expect "15 none, then good" 1 "names no issue"

if [ "$bad" -ne 0 ]; then
    echo "spec-gate-test: $bad of $cases cases failed" >&2
    exit 1
fi
echo "spec-gate-test: ok ($cases cases)"
