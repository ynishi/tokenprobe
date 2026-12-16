---
id: "01a23206-1cc7-777c-9625-e48e34b75e92"
key: "ADR-37"
chosen: "Both crates are published to crates.io as 0.1.0, `tokenprobe-core` first and `tokenprobe` after it, once a dry run of the publish passes for both from the commit to be released. The maintainer publishes and tags; nothing in the repository publishes on its own. A crate declares the Rust it is built and tested with (1.95; an older one is not checked), carries the licence texts, and leaves out the tests that read files outside its package"
kind: "decision"
materials: ["Decision of the maintainer, 2026-12-15: once the review before 0.1.0 is dealt with, the release is prepared", "Checked (2026-12-16, `cargo search tokenprobe`): no crate of either name is on crates.io", "Measured (2026-12-16, `cargo publish --workspace --dry-run` on Rust 1.95, on the commit of this decision): both crates packaged and built from their tarballs, `tokenprobe-core` first, and stopped before the upload", "Measured (2026-12-15): a first user's walk from install to `outcomes`, in the README, passed twice in a synthetic repository, once with git's defaults", "Review before 0.1.0 (2026-12-15): the findings that would be hard to change once users hold ledgers were fixed first (ADR-84, ADR-85)"]
rejected: ["Publishing from CI on a tag: a token of the registry would be kept as a secret of the repository for one maintainer who publishes by hand", "Publishing only the command: the library is the SDK other tools use, and the command depends on it by version"]
title: "The crates are published as 0.1.0 once a dry run passes for both, the core first, by the maintainer"
when: "After intake, ledger and reconciliation (ADR-20)"
---
## Decision

0.1.0 is published by the maintainer, `tokenprobe-core` before `tokenprobe`, from a commit whose dry run of the publish passed for both.

## Grounds

- The names are free, and the dry run shows both packages build from what is uploaded.
- There is something a user can install and run end to end, which is what this decision waited for.
