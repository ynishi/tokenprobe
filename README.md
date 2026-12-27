# tokenprobe

Label every call of agent work with one account and any tags, and write the rows

tokenprobe reads the records a coding agent keeps of its work into a ledger on
your machine, and treats each model call as one line of it. A call gets one
account of a chart you manage, and any number of tags. What comes out is a row
for each call, with its labels, its tokens and the cost the provider reported,
and another tool groups the rows and adds them up. tokenprobe adds nothing up
and judges nothing. Nothing is sent anywhere. It reads Claude Code only.

## Install

You need the version of Rust that `rust-toolchain.toml` names, which this project
is built and tested with (`rustup` installs it; an older one is not checked).

```sh
cargo install --locked tokenprobe
```

From a checkout of this repository: `cargo install --locked --path crates/tokenprobe`.
`tokenprobe --help` lists the commands.

## From nothing to labelled calls

- See what to set, and set it. The command changes nothing itself:

   ```sh
   tokenprobe setup
   ```

   It writes the variables that make Claude Code send its events to your machine,
   the command that receives them (`tokenprobe listen`), and the one that gives
   the agent the tool it labels its work with (`tokenprobe mcp`). The events are
   what says the cost of a call and what it was for; without them the tokens are
   still there, from the session records.

- Work in Claude Code as you always do. An agent that has the tool `label` puts
   an account and tags on what it is doing, while it does it. Say in your own
   instructions to it when to, for example with the tag `#issue:12` when it takes
   up an issue, and `#commit:a1b2` when it has made a commit.

- Read the session records into the ledger. Claude Code keeps them under
   `$HOME/.claude/projects/`, one directory for each project, named after the
   project's absolute path with every character other than a letter or a digit
   written as `-` (`ls $HOME/.claude/projects/` shows them):

   ```sh
   tokenprobe import $HOME/.claude/projects/<the directory of your project>
   ```

   Doing it again adds only what is new. The ledger is one file, which is only
   ever added to (`--ledger <FILE>`, `TOKENPROBE_LEDGER`, or the default of your
   platform).

- See what was taken in, what could not be read, and what is left without an
   account:

   ```sh
   tokenprobe report
   ```

- Write the rows, a JSON line for each call and for each tool call:

   ```sh
   tokenprobe rows
   ```

   `tokenprobe spans` writes the calls as spans of the OpenTelemetry GenAI
   conventions, for a tool that reads those.

## Accounts, tags and groups

A call has one account at most, so the sums by account make up the whole with
the rows that have none. It has any number of tags, so the sums by tag overlap.
A group is a name for some tags, made whenever you need it, and a change of it
relabels nothing:

```sh
tokenprobe group set release '#commit:a1b2' '#refactor'
```

The accounts are those of the chart tokenprobe provides (`feat`, `fix`,
`research` and others) until you make your own. Copy it, and change the copy as
your work needs:

```sh
tokenprobe chart list
tokenprobe chart copy mine
tokenprobe chart add design --under work --tag '#direct'
tokenprobe chart rename chore upkeep
tokenprobe chart name team
```

An account keeps its id through every rename, and is retired or merged, never
deleted, so a call labelled with it stays labelled. `chart export` and `chart
import` carry a chart to another ledger as a file, ids kept.

You can label afterwards as well: a call, a tool call, a prompt, a subagent or a
session.

```sh
tokenprobe label --by me --session <ID> --account research --tag '#refactor'
```

A label is changed by giving another, never by removing the first, and each row
says what gave it its account. Where no label gives one, the rules do
(`tokenprobe rules list`, and `rules set` for your own), by the model, the kind
of agent or what the call was for. A call that nothing covers says so and is in
no account.

A row holds no prompt text and no path of your machine. tokenprobe computes no
cost and ships no prices; the reported cost is not a bill.

The documentation of the code and the known limits is the crate documentation
(`cargo doc --open -p tokenprobe`).

## Crates

| crate | role |
|---|---|
| `tokenprobe` | The command: reads what Claude Code writes and sends, keeps the ledger file, and writes the rows. |
| `tokenprobe-core` | What a call, an account, a label and a row are, and the use cases on them. It touches no file, no clock and no network. |

The core is written in rsfx, a language that extends Rust, under
`crates/tokenprobe-core/rsfx`. The Rust made from it is in the repository, so
building needs only Rust.

## License

Licensed under either of [Apache License, Version 2.0](https://github.com/ynishi/tokenprobe/blob/main/LICENSE-APACHE) or [MIT license](https://github.com/ynishi/tokenprobe/blob/main/LICENSE-MIT) at your option.
