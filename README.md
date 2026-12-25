# tokenprobe

Label every call of agent work with its account and its piece of work, with the evidence for each label

tokenprobe reads the records a coding agent keeps of its work into a ledger on
your machine, gives each model call an account of a chart of accounts you manage
and the piece of work it was made for, links the commits the agent made to the run that made them, and
writes each call as a line with its labels, its tokens, the cost the provider
reported and what each label rests on. It adds nothing up and judges nothing:
that is for what reads the lines. Nothing is sent anywhere. It reads Claude Code
only.

## Install

You need `git`, and Rust 1.95, the version this project is built and tested
with (`rustup` installs it; an older one is not checked).

```sh
cargo install --locked tokenprobe
```

From a checkout of this repository: `cargo install --locked --path crates/tokenprobe`.
`tokenprobe --help` lists the commands.

## From nothing to labelled calls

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

4. See the state of the intake: how many calls were read, and which records and
   files could not be:

   ```sh
   tokenprobe report
   ```

5. Write the calls, one JSON line each, with the account and the piece of work
   of each:

   ```sh
   tokenprobe classes --template conventional --sorted
   ```

   The accounts are those of the chart tokenprobe provides (`feat`, `fix`,
   `research` and others), until you make your own. Copy it, and change the copy
   as your work needs:

   ```sh
   tokenprobe account list
   tokenprobe chart derive mine --use --writer me
   tokenprobe account add design --under work --tag direct --writer me
   tokenprobe account rename chore upkeep --writer me
   ```

   An account keeps its id through every rename, and is retired or merged, never
   deleted, so a call labelled with it stays labelled. `tokenprobe chart export`
   and `chart import` carry a chart to another ledger as a file, ids kept.

   `tokenprobe label --session <ID> <ACCOUNT>` labels a whole session with the
   name of an account. The other rules are yours to write: print the template,
   change it, and give the file instead.

   ```sh
   tokenprobe classes --template conventional --print > rules.json
   tokenprobe classes --rules rules.json --sorted
   ```

6. List which run made which commit, with the evidence of each link:

   ```sh
   tokenprobe links
   ```

A piece of work is named by you, or by the agent. `tokenprobe work start <ID>`
in a worktree puts the prompts submitted there from then on in that work;
`tokenprobe mcp`, which `setup --print` shows how to register, lets the agent
mark the prompt it is working in; and `tokenprobe work place` puts a prompt, a
call or a commit in a piece of work afterwards, with its basis. `tokenprobe work
export` writes the pieces of work and the commits as lines of their own.

What no rule takes is `unclassified`, and what depends on something the ledger
never saw, such as the purpose of a call when no event reached it, is
`not_observed`; neither is folded into an account. A call in no piece of work says
why. A label is corrected by adding a new one (`tokenprobe correct`, `label`,
`work place`), never by removing the first. The lines hold no prompt text and no
path of your machine.

The session records carry the tokens of each call, not its cost. The cost is the
one Claude Code reports for each call, which it sends in its events: run
`tokenprobe listen` while you work, and start Claude Code from a shell with the
`export` lines `setup --print` shows. Each call is then seen by two paths that
check each other (`tokenprobe reconcile`). tokenprobe computes no cost and ships
no prices; the reported cost is not a bill.

A file of the ledger that cannot be read back is never skipped quietly: every
command that reads facts says how many such files it met, `damaged files: N`
with each one named, or in the end line of its output.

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
