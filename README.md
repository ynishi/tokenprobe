# tokenprobe

Trace what agent work cost to what it produced, with every number carrying its evidence

tokenprobe reads the records a coding agent keeps of its work into a ledger on
your machine, links the commits the agent made to the run that made them, and
reports the cost against what came of each commit: kept on the default branch,
reverted, still pending. Nothing is sent anywhere, except to GitHub when you
give `--github`. Version 0.1.0 reads Claude Code only.

## Install

You need `git`, and Rust 1.95, the version this project is built and tested
with (`rustup` installs it; an older one is not checked).

```sh
cargo install --locked tokenprobe
```

From a checkout of this repository: `cargo install --locked --path crates/tokenprobe`.
`tokenprobe --help` lists the commands.

## From nothing to a report of cost against outcomes

1. Let tokenprobe see the commits the agent makes. Print the settings:

   ```sh
   tokenprobe setup --print
   ```

   Merge the `{"hooks": …}` part it prints into the Claude Code settings of
   your project (`.claude/settings.json` or `.claude/settings.local.json`), as
   the line above it says. The command changes nothing itself. The hook
   command it prints is the absolute path of the `tokenprobe` that ran
   `setup`, so that Claude Code can run it wherever it starts.

2. Work in Claude Code in that project as you always do, and let it commit
   with its Bash tool. Each commit it makes is kept in the ledger as it happens.

3. Read the session records into the ledger. Claude Code keeps them under
   `$HOME/.claude/projects/`, one directory for each project, named after the
   project's absolute path with every character other than a letter or a digit
   written as `-` (`ls $HOME/.claude/projects/` shows them):

   ```sh
   tokenprobe import $HOME/.claude/projects/<the directory of your project>
   ```

   The ledger is a directory with a `ledger.json` in it (`--ledger <DIR>`,
   `TOKENPROBE_LEDGER`, or the default of your platform). `import`, `listen` and
   the hooks make it; a command that only reads it, such as `report`, refuses a
   directory that is not a ledger, in one line that names it, and makes
   nothing.

4. See what was spent, in total and run by run:

   ```sh
   tokenprobe report
   ```

5. In the repository, see the spending against what came of each commit,
   under the template that counts a commit reachable from `main` as a yield:

   ```sh
   tokenprobe outcomes --template default-branch
   ```

   It names each commit's state (`yield`, `loss`, `pending`, `unknown`), what
   decided it, and splits the tokens and the cost by the state of the run that
   spent them.

   The templates name the branch `main`. When your default branch has another
   name, print the template, change `refs/heads/main` in it to your branch, and
   give the file instead; otherwise every commit is `unknown`:

   ```sh
   tokenprobe outcomes --template default-branch --print > definition.json
   tokenprobe outcomes --definition definition.json
   ```

To hand the sorted spending to another tool, ask for the entries themselves
instead of the totals. With rules (`--rules <FILE>` or `--rules-template`), the
command writes one JSON line for each call, with the kind and the share it was
put under, the state of its run and the commits counted as linked to it, and
the lines add up to the totals the same command prints:

```sh
tokenprobe outcomes --template default-branch --rules-template conventional --sorted
```

A call or a run whose place depends on something the ledger never saw, such as
the purpose of a call when no event reached it, or a commit sighting when the
hook did not run, is written `not_observed`; it is not counted as direct, and it
is not shown as 0. The lines hold no prompt text and no path of your machine.
`classes --sorted` does the same for the kinds and shares alone.

The session records carry the tokens of each call, not its cost. The cost
comes in one of two ways:

- The cost Claude Code reports for each call, which it sends in its events:
  run `tokenprobe listen` while you work, and start Claude Code from a shell
  with the `export` lines `setup --print` shows. Each call is then seen by two
  paths that check each other (`tokenprobe reconcile`), which `tokenprobe
  measure` needs before it reports a yield as a set.
- A cost computed from a price table you write: `--prices <FILE>` on `report`,
  `outcomes` and the other commands that give a cost. tokenprobe ships no
  prices.

A file of the ledger that cannot be read back is never skipped quietly: every
command that reads facts says how many such files it met, `damaged files: N`
with each one named, beside its figures. `measure` of the whole ledger will not
give a yield while any file or record could not be read, and `measure
--session` tells those that cannot be of the session beside it. Which tool call
started a subagent is not kept in 0.1.0.

The documentation of every command, every file format and the known limits is
the crate documentation (`cargo doc --open -p tokenprobe`, or
<https://docs.rs/tokenprobe>).

## Crates

| crate | role |
|---|---|
| `tokenprobe` | Umbrella: the name users depend on and the `tokenprobe` command (`cargo install tokenprobe`). Re-exports the core; the command and what only it needs are behind the default `cli` feature, so a library user writes `default-features = false`. |
| `tokenprobe-core` | Core (SDK): `domain` (pure rules and types), `app` (use cases and their ports), `infra` (adapters with real I/O). |

A server that someone hosts for others becomes a crate of its own,
`tokenprobe-server`, with its own binary, when it is needed.

The layer rules are in `arch-lint.toml` and run with `cargo test`. A crate or layer
that does not fit the project is deleted, together with its `arch-lint.toml` scope.

## License

Licensed under either of [Apache License, Version 2.0](https://github.com/ynishi/tokenprobe/blob/main/LICENSE-APACHE) or [MIT license](https://github.com/ynishi/tokenprobe/blob/main/LICENSE-MIT) at your option.
