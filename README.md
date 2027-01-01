# tokenprobe

Label every call of agent work with one account and any tags, and write the rows

tokenprobe reads the records a coding agent keeps of its work into a ledger on
your machine, and treats each model call as one line of it. A call gets one
account of a chart you manage, and any number of tags. What comes out is a row
for each call, with its labels, its tokens and the cost the provider reported,
and another tool groups the rows and adds them up. tokenprobe adds nothing up
and judges nothing. It reads Claude Code, the session records of
[Codex](#codex) and the events of the [Antigravity CLI](#antigravity-cli).

Which tool gets the rows, and which fields of them, is yours to choose
([below](#what-a-tool-is-handed)). `tokenprobe rows --help` lists every
field they hold, names of branches, worktrees and repositories among them.

## Install

On Linux and macOS the installer fetches the program for your machine. It installs
what is signed by a key of tokenprobe and nothing else, for your user alone, and it
needs `curl`, `tar` and `ssh-keygen`:

```sh
curl -fsSLO https://raw.githubusercontent.com/ynishi/tokenprobe/main/scripts/install.sh
sh install.sh
```

With `cargo` you need the version of Rust that `rust-toolchain.toml` names, which this
project is built and tested with (`rustup` installs it; an older one is not checked):

```sh
cargo install --locked tokenprobe
```

From a checkout of this repository: `cargo install --locked --path crates/tokenprobe`.
`tokenprobe --help` lists the commands.

### Updates

`tokenprobe listen` and `tokenprobe mcp` look for a later version when they start
and once a day while they run, in the background; `tokenprobe update` does so when
you run it. After you updated with `cargo`, `listen` does not wait for the day.

| installed by | what happens |
|---|---|
| the installer of tokenprobe (`scripts/install.sh`, on Linux and macOS) | the later version is fetched, checked and put in place |
| `cargo install tokenprobe` | `listen` and `update` name the later version and how to install it |
| a build from source | nothing is looked for |

A version is used only when its release is signed by a key of tokenprobe, and it
starts and can read your ledger. Else the one in use stays, `listen` says why, and
one that does not start or cannot read the ledger is not tried again by itself.
The versions before stay, and `sh install.sh <version>` goes back to one; turn the
updates off as well then, or the next look goes over to the latest again.

The connection is to the releases of tokenprobe on GitHub. The request names
tokenprobe and its version, and nothing of your ledger or of you; GitHub sees what
it sees of every download, such as the address it comes from. To turn off what is
done by itself, and to turn it on again:

```sh
tokenprobe update --off
tokenprobe update --on
```

tokenprobe does not update itself on Windows.

## From nothing to labelled calls

- See what to set. This command changes nothing:

   ```sh
   tokenprobe setup
   ```

   It writes the variables that make Claude Code send its events to your machine,
   the command that receives them (`tokenprobe listen`), the one that gives the
   agent the tool it labels its work with (`tokenprobe mcp`), the hooks that
   have the agent use it (`tokenprobe hook`), and those that send `listen` the
   directory each tool call runs in. The events are what says the cost
   of a call and what it was for; without them the tokens are still there, from
   the session records.

- Set it. All but `listen` can be put in for you:

   ```sh
   tokenprobe setup install
   ```

   It shows every change to the `settings.json` of Claude Code and to its MCP
   servers, and asks before it makes them (`--yes` does not ask). A copy of the
   file is left beside it when it is changed. A variable or an MCP server
   `tokenprobe` that is there and is not tokenprobe's to change stops it, and
   nothing is changed. `tokenprobe setup uninstall` takes out what was put in,
   after showing it too, and leaves what you changed since. You can also set by
   hand what `tokenprobe setup` writes. Run it again after an update: it adds what
   an earlier version did not put in.

   The agent may then use the tool `label` and the command `tokenprobe label` without
   asking, also in a run by a program (`claude -p`), and nothing else of tokenprobe.

   With the hooks, the agent is told at every message and at the start of every
   subagent which accounts there are and that the work has no label yet. Where a
   person is there, an agent that would stop while the message has no account is
   held once and asked for it; the next time it stops all the same. A message that
   you interrupt before it has its label is asked for at your next one, and when the
   agent stops after that; the last three messages are looked at. A program that runs
   Claude Code without hooks and tools can label its own calls (the crate
   documentation, "Calls no agent can label"). An
   agent that does not have the tool is told the command that gives the label. When
   `listen` does not run for this ledger, you are told so at your next message: `hook`
   asks the port of `listen` on this machine who is there, and says nothing of your
   work. Of what
   the hooks are given, `tokenprobe hook` reads no message, no result of a tool
   and no path; it keeps in the ledger, by their ids alone, which message a
   subagent was started for and where a label was given. Hooks are not offered on
   Windows yet.

   The hooks ask for an account. Tags you want beside it are yours to ask for, in the
   instructions the agent reads (the `CLAUDE.md` of your project). For example:

   ```markdown
   With the tokenprobe tool `label`, also give:

   - the tag `#issue:<number>`, when the work is for an issue;
   - the tag `#commit:<short hash>`, when you have made a commit.
   ```

- Run the receiver of the events, and leave it running:

   ```sh
   tokenprobe listen
   ```

   After an update there is nothing to start again: it goes over to the new program
   by itself, and loses no event it said it received. When the new one cannot
   take over, it goes on as it is, says why and tries it again later, at last once an
   hour. On Windows, start it again.

- Work in Claude Code as you always do. The agent puts an account and tags on
   what it is doing, while it does it. A label it gives holds for all the calls
   made for the message it is working on, those of the subagents it started
   included, and not for the messages before and after. Of several accounts given
   for one message the last holds; the tags add up. A subagent that labels its work
   labels its own calls and those of the subagents it started. With the hooks, and
   while `listen` runs, the label is on the rows without an import, also for the
   subagents: a call of one is taken for work on the message it was started for,
   as an estimate, until its session record is read and says it for sure
   (`way` in `serves`).

   What the session records alone say, such as the commit a tool call made, the
   skill of a call and what started a subagent, `listen` reads from the records of
   a session a moment after an event of it came. When it starts, it reads what was
   added while it did not run.

- Read into the ledger the session records that `listen` does not: those of before
   it first ran in a version that reads them, and those of another machine.
   Versions up to 0.4.1 do not read them, so do this once after an update from
   one, also when you did it before. Claude Code keeps them under
   `$HOME/.claude/projects/`, one directory for each project, named after the
   project's absolute path with every character other than a letter or a digit
   written as `-` (`ls $HOME/.claude/projects/` shows them):

   ```sh
   tokenprobe import $HOME/.claude/projects/<the directory of your project>
   ```

   Doing it again adds only what is new.

   The ledger is a directory of SQLite files, one for the calls, one for the
   labels, one for the charts and so on, so giving a label takes no longer when
   there are many calls. `--ledger <FILE>` or `TOKENPROBE_LEDGER` names it, or it is
   at the default of your platform: that of `ledger.jsonl` is `ledger.store` beside
   it. Up to 0.3.0 `ledger.jsonl` itself was the ledger. What it holds is taken in
   when a command needs it, and the file stays as it is; there is nothing to run.
   What `listen` receives is in a log of its own there first (`events.db`), and in
   the calls a moment later; a command that reads the calls takes it in before.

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

   The row of a tool call also has the commit the session record says the tool
   call made (`made`), by its hash. It is a fact and not a tag: a `null` there
   does not say that no commit was made.

   The row of a call has the `branch` and the `worktree` it was made in: names,
   and never a path. What was seen while the call was made counts first: the hooks
   send `listen` the directory, and it asks `git` which branch is checked out
   there, and nothing else. What was not seen is as the session record says, and
   the branch of a record can be the one the session was on before. `repo` is the
   repository of that directory, when your settings name it, or a file you give
   the import (`--repos`); see
   [below](#which-directory-is-which-repository).

   `skill` is the skill a call was made in, with the tool call that loaded it
   (`loaded_by`), and `run` names the subagent, with the tool call that started it
   (`started_by`). The row of a tool call says which call asked for it, so you can
   go up from each call and add up what one use of a skill or one subagent spent,
   with all that is below it. A skill you begin yourself has no such tool call: its
   calls are those of the prompt.

   What a call was for is in `work`, on the rows of calls and of tool calls, and
   as a tag that tokenprobe gives: `#worktree:<name>`, or `#branch:<name>` where
   no worktree is known, with `#repo:<name>` for its repository when you say which
   directory is which repository. It is told from what the tool calls worked on, then where
   the call was made, then what the other calls of the same prompt worked on, then
   the branch (`main` and `master` aside). It is an estimate. Where one step has
   several candidates, none is chosen and `work` lists them. Of the input of a
   tool call the names of the worktree and of the repository are kept, and no path
   and no command.

## Codex

tokenprobe reads the session records Codex keeps, below `CODEX_HOME`, else
`.codex` in your home directory. There is nothing to set for that: after an
update, the next start of `tokenprobe listen` takes in those that changed since
it began to follow records for your ledger. Older ones are read with
`tokenprobe import <the directory of the records>`.

It takes a version of Codex that writes the id of each response in its records;
of an earlier one no call is made, and how many records hold such responses is
said. The rows say which program made each call in `client`, those of Claude Code
too.

To have the agent label its work, the branch of a call on its row, and the rows
while a session is at work, set Codex as this says:

```sh
tokenprobe setup --for codex
```

It changes nothing: it writes the commands that register the MCP server
`tokenprobe mcp`, what lets the tool `label` be used without asking, five hooks
to add to `hooks.json`, and how to undo it. Codex runs the hooks once you have
trusted them there with `/hooks`, and asks again when one of them changes.
Without them the rows come with the next start of `listen`, or by an import, and
have no branch.

An older tokenprobe on the same ledger does not show the rows of Codex, nor those
of the Antigravity CLI.

## Antigravity CLI

```sh
tokenprobe setup --for antigravity
```

It changes nothing: it writes the variables that make the Antigravity CLI send
its events, the command that registers the MCP server `tokenprobe mcp`, what
lets the tool `label` be used without asking, two hooks for its `hooks.json`, and
how to undo it. Keep `tokenprobe listen` running: what is sent while it does not
run is lost, and nothing tells you so.

A row is written for each response, with its tokens, model, session and run. A
label the agent gives its own work is an estimate, and covers what it does until
it ends its turn. One it gives a subagent it names is a record.

With the hooks, a row also has the branch, worktree and repository of where its
response was made. The agent is told to label at the start of each turn, and so
is a subagent that has no account yet, and a label of a turn reaches the
subagents started in it, as an estimate: what a subagent does first serves the
turn it was started in. Which turn a further message to it was of is not
offered, so the calls of that later work take no label of a turn: the subagent
labels them, or is named. A run that lost a hook has no place. Where a row has no
value for something its agent does not offer, `not_offered` names it with why.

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

The account says what the work was meant to be when it was done. Add what you see
of it afterwards as tags. An account you give afterwards is an estimate: it holds
where none was given while the work happened, and is kept beside one that was. Put
an account that was given by mistake right with `--correct`:

```sh
tokenprobe label --by me --prompt <ID> --account fix --correct
```

A label is changed by giving another, never by removing the first, and each row
says what gave it its account. Where no label gives one, the rules do
(`tokenprobe rules list`, and `rules set` for your own), by the model, the kind
of agent or what the call was for. A call that nothing covers says so and is in
no account.

A row holds no text of a prompt, no command and no path of your machine: none of
these is kept in the ledger. Of what goes into a tool and comes out of it, ids,
hashes of commits, and names such as that of a worktree or a skill are kept, and
not the text. What you write yourself, such as a tag or the name of an account, stands there as you wrote it.

## Cost

The row of a call has its cost on several lines in `costs`, each on a ground of
its own:

| line | the amount |
|---|---|
| `reported` | what the provider reported for the call; it comes with the events `listen` receives |
| `list` | its tokens at Anthropic's public list prices of the day of the call, which come with tokenprobe |
| one you name | its tokens at the prices of a table you register |

The `list` line is for standard speed and global routing. Fast mode, a batch, a
region and fees that are not for tokens, such as that of a web search, are not in
it.

A line that cannot tell the amount of a call says why (`absent`), and is never
filled from another. Choose the line that answers your question, and do not add
one to another. None of them is a bill: what you pay under a subscription, say,
is on no call.

```sh
tokenprobe prices show list
tokenprobe prices set agreed prices.json
```

`show` writes a table in the form `set` reads.

## Which directory is which repository

A row names a repository only as you named it. Say it once in
`tokenprobe/settings.toml`, in the directory where your platform keeps the
settings of programs:

```toml
[[repos]]
repo = "acme/demo"
path = "/work/demo"
```

`listen` reads it at each hook and when it looks at a session record, so a
correction counts from the next one, and
`import` reads it when it starts. A file given to `import --repos`, a JSON list of
the same two members, takes its place for that import alone. No path is kept. An
earlier version of tokenprobe refuses settings that have these.

## What a tool is handed

`rows` and `spans` hand over every field until you say otherwise. What each tool
gets is a table of its own in `tokenprobe/settings.toml`, in the directory where
your platform keeps the settings of programs. On Linux that is the one
`XDG_CONFIG_HOME` names, else `.config` in your home directory; `tokenprobe fields`
says the whole path:

```toml
[export.default]
deny = ["worktree"]

[export.dashboard]
allow = ["call", "session", "at", "account", "cost*"]
```

| set | what is handed over |
|---|---|
| neither | every field |
| `deny` | every field but those it names |
| `allow` | the fields it names alone; an empty list is none |
| both | the fields `allow` names, without those `deny` names |

```sh
tokenprobe fields --for dashboard
tokenprobe rows --for dashboard
```

`fields` shows what would be handed over and which settings say so, and writes no row. Without `--for`, the
table `default` holds, so a tool that runs `tokenprobe rows` is limited without a
change of it.

A field that is left out is so wherever its value stands: without `worktree`, the
name is neither in `work` nor in the tag `#worktree:<name>` that tokenprobe makes of
it. A tag that you or an agent gave is of the field `tags`, whatever it says. The
first line of the rows names the fields that were left out (`left_out`), and so does
each span (`tokenprobe.left_out`). A name that is no field, or a destination that has
no table, is an error, and nothing is written. `spans` needs the field `at`.

This limits what tokenprobe writes out. A program that reads the files of the ledger
itself finds everything they hold.

The documentation of the code and the known limits is the crate documentation
(`cargo doc --open -p tokenprobe --document-private-items`).

## Crates

| crate | role |
|---|---|
| `tokenprobe` | The program: the commands, what is known of each agent (`adapters`), and how the ledger is kept (`store`). |
| `tokenprobe-core` | What a call, an account, a label and a row are, and the use cases on them. It touches no file, no clock and no network. |

The core is written in rsfx, a language that extends Rust, under
`crates/tokenprobe-core/rsfx`. The Rust made from it is in the repository, so
building needs only Rust.

## License

Licensed under either of [Apache License, Version 2.0](https://github.com/ynishi/tokenprobe/blob/main/LICENSE-APACHE) or [MIT license](https://github.com/ynishi/tokenprobe/blob/main/LICENSE-MIT) at your option.
