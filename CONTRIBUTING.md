# Contributing

Shared conventions for changes to this repository, for humans and coding agents
alike. The disclosure policy in [PUBLIC_DEVELOPMENT.md](PUBLIC_DEVELOPMENT.md)
outranks this file.

Three kinds of statement share this file, and the boundary between them is a
rule of its own. What the repository decides binds everyone who contributes:
never on `main`, the commit format, what a gate is and when it runs. What
installed tooling decides travels with the tool: a plugin's agents behave the
same in every repository that installs them, and this file does not restate
them. What one setup decides — which directory holds a second
checkout — binds nobody, and a file contributors read as policy does not state
it as policy. Where a recipe here fixes one of those choices, this file says so
as a fact about the recipe, next to the rule the recipe is serving. What belongs
to your own setup goes somewhere the tree does not track — for Claude Code, a
`CLAUDE*.md` of your own, which `.gitignore` keeps out of the tree.

## Issue conventions

### Labels

Four categories. Assign at least one when you open an issue.

| Label         | The change                                           |
| ------------- | ---------------------------------------------------- |
| `bug`         | behaviour contradicts what it promises               |
| `enhancement` | behaviour that does not exist yet                    |
| `refactor`    | behaviour unchanged                                  |
| `chore`       | production code untouched — CI, tests, tooling, docs |

### Milestones

The order of the work is the milestones of the hosting service. A milestone is
an outcome, not a period or a topic, and the milestones are worked in order:
the next one starts when the current one has no open issue left. What is not in
the current plan is in the milestone `Later`. To pick what to work on, take an
open issue of the earliest milestone that has one.

Every issue has a milestone, except an umbrella
([PUBLIC_DEVELOPMENT.md](PUBLIC_DEVELOPMENT.md#role-of-each-public-artifact)
describes it). An umbrella has no milestone, so `just spec-gate` refuses a
commit that names it.

What is found while working on an issue is not fixed on its branch. It becomes
an issue of its own, and what it blocks decides where it goes:

- it blocks the end of the current milestone: the current milestone;
- it blocks nothing there: a later milestone, or `Later`;
- it would change a requirement that is approved: stop, and hand it to the
  maintainer.

Close a milestone when it has no open issue, then start the next.

## Branches

Never work on `main`. One branch per issue, cut from `origin/main` after a fetch
and named `<type>/<slug>`, where `<type>` is `ci`, `fix`, `feat` or `docs`.

Whether that branch lives in a second worktree or in the checkout you already
have is your setup's decision. If the second checkout sits inside this tree, it
sits where `.gitignore` already covers, so the checkout containing it stays
clean.

Here a recipe makes that choice, and this is what it chooses:

```bash
just worktree-new <type> <slug>
```

That is `git fetch origin`, then a `git worktree add` of a new `<type>/<slug>`
branch cut from `origin/main` — one worktree per issue, in a directory
`.gitignore` covers (the `Justfile` names it) — then `just branch-check` to
verify the base before you build on it. Run it from the main checkout, and
remove the worktree once the branch is merged.

## Verification

A recipe is named here by when it runs and what it is for. The `Justfile` says
what it runs, and is the one place that does, along with the version of
whyshelf the specification checks are written against.

- `just check` is the definition of green: what must hold of the tree while the
  work goes on.
- `just spec-gate` is what the branch owes before it is handed over: what ties
  its commits to the issues and to the documents of the books. It reads the
  issues with `gh`, and fails where `gh` is missing rather than skipping.
- `just ci` is what a pull request must pass.
- `just pre-push` is run after the last commit, over the tree that is pushed.

CI runs, for each event, what `ci-for` in the `Justfile` chooses. Linting the
shell scripts (`script-lint`) and checking the core against its rsfx files
(`rsfx-check`) are run there and not by the recipes above, so that a setup
without shellcheck or rsfx can still use them. Both can be run by hand, and
`just rsfx-check` is after a change of the core.

Report what was actually run; "I did not verify X" is a usable report, a green
claim resting on a recipe nobody ran is not.

## Documentation

The specification is not documentation of the code and is kept apart from it:
what the project must do, what was decided and the words it uses are documents
under `books/`, declared in `.whyshelf/books.toml` and checked by
`just spec-check`. A decision that changes what the project must do is written
there.

A decision that the work stands on is written into the books before the work
starts. The rest of a design is written once per milestone, after the
implementation has passed: an approval stops holding when anything it stands on
is edited, so a design written whole in advance is approved again at every edit
of what it describes. Who approves is in [Approval](#approval), at the end of
this section.

The documentation of the code is the rustdoc, and nothing else: there is no `docs/`
directory, and a reader needs `cargo doc` and the code, no more. When two texts
disagree the code wins, and after that the doc comment: a comment contradicting
an issue is a finding about the issue. `just check` builds the docs with
warnings denied, so a broken link fails it.

What goes where:

- **Crate doc** of the command (`crates/tokenprobe/src/lib.rs`): what the
  project is, a glossary of its words, one worked
  example of use from start to end, a map of which crate and module holds which
  topic, a diagram of the layers and of the dependencies between the crates,
  and the sections Security (the trust boundary, what is read from the
  environment), Compatibility (what a version promises) and Limitations (what
  it does not do, and what is known not to work).
- **Module doc** (`//!` at the top of each module): what the module is for, a
  diagram of the flow through it (the write path and the read path when they
  differ), the invariants it keeps, and what each of its errors means and how
  to fix it.
- **Command line**: the help of each command (`tokenprobe <command> --help`),
  written beside its arguments in the code.
- **The core** (`crates/tokenprobe-core`) is written in rsfx, under `rsfx/`, and
  its comments are written there. `src/lib.rs` is made from it by `just rsfx-gen`
  and is never edited by hand; a change of the core holds both. `just rsfx-check`
  finds out whether they belong together, and CI runs it. Only these two recipes
  need rsfx, so `just check` runs without it.

The command is one package, so that users have one name for `cargo install`. A
daemon of the same user is a subcommand; a server that someone hosts for others
is a package of its own, `tokenprobe-server`, with its own binary.

Diagrams are ASCII in a ` ```text ` block, so they read the same in the
source and in `cargo doc`. Write about this project only: no state of a task in
progress, no names or details of other projects, no private context. Those go
in the issue or the commit message.

Four rules for writing that prose.

**State a rule once, where the thing it constrains is defined.** Everywhere
else, link to that statement and write only what this site adds — why it is an
instance of the rule, and what follows here. A second full statement is the copy
nobody edits the day the rule moves.

**Do not write the state of the tree where nothing maintains it.** "Not yet",
"neither has one", "the only caller" are true when written and go false in
silence. Keep the rule and cut the clause about today.

**A number describing a list belongs in the file holding the list, or nowhere.**
The list is the answer and the number is a copy of it. Point at the list
instead.

**A sentence recording that a rule changed stays.** It is a constraint written
in the past tense, and it is what stands between the next reader and undoing the
rule. The test is whether deleting it lets somebody repeat the mistake. If
deleting it costs nothing it is a report on how a change went, and that belongs
in the commit message.

A decision that outlives a single change is written in the doc of the code it
constrains, with the measurement that settled it.

### Approval

A document of the books is approved by the maintainer. An agent the maintainer
has put in charge of the plan as a whole may run the approval command in the
maintainer's name, and records itself with `--ran-by`, when the document is what
its issue and the decisions already made say. A document that changes or adds a
requirement is handed to the maintainer. The agent that implements a change, and
the agents it uses, do not approve.

The approval is recorded before the first commit of the branch, while its `HEAD`
is still `origin/main`. The record names the commit it was made at, and the
commits of a branch are not in the history of `main` after the squash: an approval
made after one of them names a commit `main` does not have.

The gate does not check who approved: a commit has the same author whoever
made it, and nothing in the record tells the one who implemented from the one
who ran the approval. It is kept by the `--ran-by` record and by the
`## Local review` of the pull request ([Pull requests](#pull-requests)), where
a reader can judge it.

## Preferred commit format

```text
<subject: what changed, one line>

<prose: the problem, why this fix and not the alternative, what it
cost. This is where the reasoning lives.>

Verified: <the recipes actually run, and their outcome>

Refs #<issue>
```

- `Refs #<issue>` is one issue to a line, and the whole line has that form:
  `Refs #54, #55` and `Refs: #54` are refused. The issue is open and has a
  milestone ([Milestones](#milestones)), and is not a pull request. A merge
  commit need not name an issue; the commits it carries do.
- A change that implements a document of the books names it after the `Refs`
  line, in a last paragraph of its own: `Whyshelf-Within: <doc>, <doc>`. Git
  reads a trailer only there, and a line that shares its paragraph with another
  is not read, so `just spec-gate` refuses it. The documents named, and what
  they stand on, are approved with the approval holding. A document one replaces,
  amends or is related to is not what it stands on.
- No AI attribution of any kind — no `Co-Authored-By`, no "Generated with", no
  `Signed-off-by`. `just commit-msg-check` looks for them.
- `cargo fmt` output and clippy fixes go in their own commits, separate from
  behaviour changes.
- Update `CHANGELOG.md` under `## [Unreleased]` as its own commit.
- Never commit working notes, another checkout, or local agent state; `.gitignore` names them. If a commit needs `git add -f`, stop:
  something is filed wrong.
- A pull request title reaches `main`'s merge commit, and GitHub reads a CI skip
  keyword there the same way it reads one in a message: the run is skipped, its
  checks stay _pending_ rather than failing, and nothing looks wrong. Write "the
  skip keyword" instead, or name the mechanism.

## Working with coding agents — the recommended pattern

What this repository tells an agent is `AGENTS.md`, at the root, in the open and
under the name other coding agents already read. What an agent session leaves
behind — personal instructions, local settings — is not tracked; `.gitignore`
takes it.

If you develop here with a coding agent, the loop that works is:

```text
issue of the earliest open milestone -> just worktree-new -> implement
      -> just check
      -> review locally, fix what it found
      -> commit
      -> git fetch origin -> just pre-push
      -> write the PR body to a file -> push, open the pull request
      -> the checks pass -> merge by squash
```

Review the change locally before it is committed, by a person or by an AI
agent — whichever you have, and not the session that wrote the change. Three
questions are worth asking of every diff: does it do what its issue asked, may
everything in it be published
([PUBLIC_DEVELOPMENT.md](PUBLIC_DEVELOPMENT.md#agent-publication-check)), and
are the comments beside the code still true. What the review found goes into
the pull request body ([Pull requests](#pull-requests)).

Who runs the commands that write to the remote — the push, the pull request,
the merge — is the maintainer's decision for each setup: a coding agent runs
them only where the maintainer has said so, and hands over the literal commands
otherwise. Releases, publishes to a registry and the repository's own settings
are performed by a human hand.

## Pull requests

1. `git fetch origin`, then `just pre-push` ([Verification](#verification)
   says what it is for). It writes to nothing remote, so being denied `git push`
   is no reason to skip it. Report the result.
2. **Write the PR body to a file** outside the tree, so that the command is
   `--body-file <path>` and what is read before posting is the bytes that are
   posted. Where the file lives is your setup's choice; that it is a file, and
   not a summary in the chat, is the rule. `just pr-body-check <path>` checks
   it before it is posted.
3. Push and open the pull request:

   ```bash
   git push -u origin <branch>
   gh pr create --base main --head <branch> \
     --title "<subject>" --body-file <path>
   ```

4. Merge by squash once every check has passed, with a commit message you
   wrote, in the [preferred format](#preferred-commit-format):

   ```bash
   gh pr merge <number> --squash \
     --subject "<subject> (#<number>)" --body-file <message-file>
   ```

   A squash leaves one commit on `main` per pull request, so a commit corrected
   on the branch does not reach `main` twice. The message is written by hand
   because `commit-msg-check` never sees it, and the hosting service's default
   squash message can add attribution lines. Copy the `Refs` line of the branch
   into it, and the `Whyshelf-Within` paragraph if the branch has one: the push
   to `main` is checked for them as the branch was, and CI fails without them.

The PR body records what changed, what was verified — or a statement that
it was not — and what it
deliberately does not cover, under the same disclosure policy as everything
else.

It also has a `## Local review` section: who or what reviewed the change, what
it was checked against, what the review found and what was done about each
finding — or, when nobody reviewed it, that nobody did. The `local-review`
workflow fails a pull request whose body has no such section with text in it.
The check sees that the record is there, not that the review was good; the
record is what a reader has to judge the review by (ADR-35 under `books/adr`
says why no approval is asked for).

## Releases

The maintainer makes a release; nothing here makes one by itself. The version
in `Cargo.toml` and `CHANGELOG.md` are changed by a pull request like any other,
and the crates are published as before
([ADR-37](books/adr/ADR-37.md)). The programs come after that:

1. Push the tag `v<version>`. `release.yml` builds the programs for Linux and
   macOS, writes `release.txt` (the version, the commit and the digest of each
   file), has GitHub attest where they were built, and makes a **draft**.
2. `just release-sign <version> <private key>`, in the checkout the tag was made
   in. It looks whether the draft is of the commit that this checkout has the tag
   at, and was built by that workflow from that tag, signs
   `release.txt`, asks, and publishes. Nothing is published before it.

`scripts/install.sh` installs what was signed and nothing else.
`just release-test` tries all of it with keys and releases of its own, and a
pull request that changes how a release is made builds every program, and
installs those the machines of GitHub are of the kind for: all but that for a
Mac with an Intel processor.

Turn on the immutable releases of GitHub for the repository, so that no file of
a published release can be changed.

The keys that sign are Ed25519 keys of OpenSSH, made with a passphrase
(`ssh-keygen -t ed25519`) and kept off every server, this repository's secrets
among them. Their public halves are lines of `release/allowed_signers`, and the
same lines stand in `scripts/install.sh`. There are two, and the second is kept
apart, for the day the first is lost. A program believes the keys it was built
with, so a new key has to be in a release that an old one signed.
