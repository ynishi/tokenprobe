
# `check` is the definition of green. CI runs it (check.yml), and
# `pr-body-check` on a pull request's body (local-review.yml); a gate added to
# `check` is picked up there without a second edit.

set shell := ["bash", "-euo", "pipefail", "-c"]

default:
    @just --list

# Everything a change owes before it is pushed.
check: rust-fmt-check rust-clippy rust-test rust-doc deny

rust-fmt-check:
    cargo fmt --all -- --check

rust-clippy:
    cargo clippy --workspace --all-targets -- -D warnings

rust-test:
    cargo test --workspace

# The rustdoc is the documentation, so a warning in it (a broken link) fails.
rust-doc:
    RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps

deny:
    cargo deny check

# The specification under books/ (.whyshelf/books.toml). Not part of `check`:
# it needs the `whyshelf` command, which `check` does not ask for.
spec-check:
    whyshelf check > /dev/null
    @echo "spec-check: ok"

# One worktree per issue, cut from a freshly fetched origin/main.
worktree-new type slug:
    git fetch origin
    git worktree add .worktrees/{{slug}} -b {{type}}/{{slug}} origin/main
    cd .worktrees/{{slug}} && just branch-check

# Refuses main, and a branch that does not contain origin/main.
branch-check:
    #!/usr/bin/env bash
    set -euo pipefail
    branch="$(git rev-parse --abbrev-ref HEAD)"
    if [ "$branch" = "main" ]; then
        echo "branch-check: on main; cut a branch with 'just worktree-new'" >&2
        exit 1
    fi
    if git rev-parse --verify --quiet origin/main >/dev/null; then
        git merge-base --is-ancestor origin/main HEAD || {
            echo "branch-check: $branch does not contain origin/main; rebase or recut" >&2
            exit 1
        }
    fi
    echo "branch-check: $branch ok"

# Commit messages on this branch carry no AI attribution (CONTRIBUTING.md).
commit-msg-check:
    #!/usr/bin/env bash
    set -euo pipefail
    range="origin/main..HEAD"
    git rev-parse --verify --quiet origin/main >/dev/null || range="HEAD"
    if git log --format=%B "$range" | grep -inE '^(co-authored-by|signed-off-by):|generated with'; then
        echo "commit-msg-check: attribution lines found in $range" >&2
        exit 1
    fi
    echo "commit-msg-check: $range ok"

# The gate before a push: run it after the last commit, over the tree that is
# actually pushed.
pre-push: branch-check commit-msg-check check

# A pull request body records its local review (CONTRIBUTING.md, "Pull
# requests"): a `## Local review` heading with text under it. It checks that the
# record is there, not that the review was good.
pr-body-check $file:
    #!/usr/bin/env bash
    set -euo pipefail
    # The path reaches the script as the environment variable `file`, not as
    # text pasted into it. A body edited on the hosting service has CRLF line
    # ends.
    text="$(awk '
        { sub(/\r$/, "") }
        /^## / { in_section = ($0 ~ /^## Local review[[:space:]]*$/); next }
        in_section && NF { print }
    ' "$file")"
    if [ -z "$text" ]; then
        echo "pr-body-check: no '## Local review' section with text in $file" >&2
        exit 1
    fi
    echo "pr-body-check: ok"

