
# `check` is the definition of green, and `ci` is what a pull request owes. CI
# runs `ci-for` (check.yml), which chooses by event what to run, and
# `pr-body-check` on a pull request's body (local-review.yml). A gate added to
# `check` is picked up by every event; one added to `ci` only by a pull request
# and by `pre-push`, and a push to main is chosen in `ci-for`.

set shell := ["bash", "-euo", "pipefail", "-c"]

# The one place that says which whyshelf the specification checks are written
# against. The scripts take it as an argument and CI installs this version.
whyshelf_version := "0.5.0"

# The rsfx the Rust of the core is generated with (`rsfx-gen`, `rsfx-check`).
rsfx_version := "0.3.0"

default:
    @just --list

# What must hold of the tree while the work goes on; it needs the pinned whyshelf.
check: rust-fmt-check rust-clippy rust-test rust-doc deny spec-check spec-gate-test release-test

rust-fmt-check:
    cargo fmt --all -- --check

rust-clippy:
    cargo clippy --workspace --all-targets -- -D warnings

rust-test:
    cargo test --workspace

# The rustdoc is the documentation, so a warning in it (a broken link) fails.
# That of the program has its private modules: most of it is there.
rust-doc:
    RUSTDOCFLAGS="-D warnings" cargo doc -p tokenprobe-core --no-deps
    RUSTDOCFLAGS="-D warnings" cargo doc -p tokenprobe --no-deps --document-private-items

deny:
    cargo deny check

# The specification under books/ (.whyshelf/books.toml) is sound and in form.
# It needs the whyshelf of `whyshelf_version`, and is part of `check`.
spec-check:
    bash scripts/spec-gate.sh check {{whyshelf_version}}

# The behaviour of scripts/spec-gate.sh, run against stand-ins for `gh` and
# `whyshelf`: it needs neither, nor a network.
spec-gate-test:
    bash scripts/spec-gate-test.sh

# The behaviour of what makes, signs and installs a release, with releases and
# keys of its own: it needs no network and changes nothing of yours.
release-test:
    bash scripts/release-test.sh

# Signs the draft that release.yml made for a tag, and publishes it. It asks
# first. Only the maintainer runs it (CONTRIBUTING.md, "Releases").
release-sign version key:
    bash scripts/release-sign.sh {{quote(version)}} {{quote(key)}}

# What the branch owes the specification and the issues before it is handed
# over: each commit since the branch left origin/main names an open issue that
# has a milestone, and a document it names is approved. It reads the issues with
# `gh` and fails where `gh` is missing, never skipping.
spec-gate:
    bash scripts/spec-gate.sh branch {{whyshelf_version}}

# The same for the commits of a push to main, since the commit before the push.
spec-gate-pushed $before:
    bash scripts/spec-gate.sh pushed {{whyshelf_version}} "$before"

# Lints the shell scripts. It is run from `ci-for` only, because shellcheck is
# not asked of every setup; where it is missing this fails and does not skip.
script-lint:
    shellcheck scripts/*.sh

# Generates the Rust of the core from its rsfx files, once these are found to
# be sound.
rsfx-gen: _rsfx-made
    cp target/rsfx-work/lib.rs crates/tokenprobe-core/src/lib.rs

# The rsfx files of the core are sound, and the Rust of the crate is what comes
# of them. It changes no file of the repository. It is run from `ci-for` and by
# hand: `check` needs no rsfx.
rsfx-check: _rsfx-made
    #!/usr/bin/env bash
    set -euo pipefail
    if ! diff -u crates/tokenprobe-core/src/lib.rs target/rsfx-work/lib.rs; then
        echo "rsfx-check: crates/tokenprobe-core/src/lib.rs is not what its rsfx files give;" \
            "change those, never the Rust, and run 'just rsfx-gen'" >&2
        exit 1
    fi
    echo "rsfx-check: ok"

# Checks the rsfx files of the core, tries their properties, and makes the Rust
# from them beside the build, with the rsfx of `rsfx_version`, which it installs
# for this checkout alone.
_rsfx-made:
    #!/usr/bin/env bash
    set -euo pipefail
    cargo install rsfx --version {{rsfx_version}} --locked --root target/rsfx-tool
    rsfx=target/rsfx-tool/bin/rsfx
    core=crates/tokenprobe-core
    "$rsfx" --work-dir target/rsfx-work check "$core/rsfx/lib.rsfx"
    "$rsfx" --work-dir target/rsfx-work test "$core/rsfx/lib.rsfx"
    "$rsfx" emit-rust "$core/rsfx/lib.rsfx" > target/rsfx-work/lib.rs
    rustfmt --edition 2024 target/rsfx-work/lib.rs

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

# What a pull request must pass: `check` and the gate of the branch.
ci: check spec-gate

# What CI runs for an event, the one place that chooses. The event is the
# hosting service's name for it; `before` is the commit before a push.
ci-for $event $before="":
    #!/usr/bin/env bash
    set -euo pipefail
    # Both arrive as environment variables, not as text pasted into the script.
    case "$event" in
        pull_request)
            just script-lint rsfx-check ci
            ;;
        push)
            just script-lint rsfx-check check
            just spec-gate-pushed "$before"
            ;;
        workflow_dispatch)
            just script-lint rsfx-check check
            echo "ci-for: dispatch: the branch gate runs on a pull request and on a push" >&2
            ;;
        *)
            echo "ci-for: no choice is made for the event '$event'" >&2
            exit 1
            ;;
    esac

# The gate before a push: run it after the last commit, over the tree that is
# actually pushed.
pre-push: branch-check commit-msg-check ci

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

