# tokenprobe — pointers for coding agents

- What the project is and promises, and the crate layout: [README.md](README.md)
- The specification — what the project must do (`books/requirement`), what
  was decided and what is still open (`books/adr`), and its words
  (`books/term`): documents declared in
  [.whyshelf/books.toml](.whyshelf/books.toml). `whyshelf status` lists them,
  `whyshelf get <KEY>` shows one, and `just spec-check` checks them. A change
  to behaviour names the requirement it serves; a decision is written as a
  document there, not in a comment. Who approves a document:
  [CONTRIBUTING.md](CONTRIBUTING.md#approval).
- What to work on next: an open issue of the earliest open milestone of the
  hosting service ([CONTRIBUTING.md](CONTRIBUTING.md#milestones)).
- Disclosure policy — read before anything ships:
  [PUBLIC_DEVELOPMENT.md](PUBLIC_DEVELOPMENT.md)
- Issue, branch, commit and PR conventions:
  [CONTRIBUTING.md](CONTRIBUTING.md)
- Security reports: [SECURITY.md](SECURITY.md)
- Documentation lives in RustDoc only (`cargo doc`), with no `docs/`
  directory: concepts, design, flow diagrams, configuration and file formats,
  command usage and known limits are in the crate and module docs. Code
  documentation outranks stale issue text.
  [CONTRIBUTING.md](CONTRIBUTING.md#documentation) says what goes where.
- Never work on `main`; one branch per issue, cut from `origin/main` after a
  fetch. `just worktree-new <type> <slug>` from the main checkout does that and
  runs `just branch-check`.
- `just check` is green while you work, and `just pre-push` before you hand the
  change over. [CONTRIBUTING.md](CONTRIBUTING.md#verification) says what each
  is for, and the `Justfile` what it runs.
- Review a change locally before it is committed, and record the review in the
  PR body. [CONTRIBUTING.md](CONTRIBUTING.md#pull-requests) says what the record
  holds and what checks it;
  [the agent pattern](CONTRIBUTING.md#working-with-coding-agents--the-recommended-pattern)
  lists the questions a review answers and says who runs the push and the
  merge.
