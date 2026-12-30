# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `tokenprobe hook`, run by the hooks of Claude Code, has the agent label every
  message and every subagent with an account: it names the accounts offered, and
  where a person is there an agent that would stop before its message has one is
  held once. `tokenprobe setup` writes the hooks, `tokenprobe setup install` puts
  them in with the variables and the MCP server after it has shown the changes and
  asked, and `tokenprobe setup uninstall` takes them out. A variable or an MCP
  server that is not tokenprobe's is neither overwritten nor taken out. Hooks are
  not offered on Windows yet. The tool `label` names the accounts offered, and no longer every
  account that can be given; it takes any of them as before.
- The row of a tool call says in `made` the commit the session record says the
  tool call made: its hash as the record gives it, and how it came about.
  `tokenprobe import` says how many are new and how many could not be used.
  Importing records again adds them for tool calls that were imported before. A
  tool call known by its commit alone has a row too, and takes labels.
- The row of a call says in `branch` and `worktree` where the session record says
  it was made: the name of the branch and that of the worktree, and no path.
  Importing records again adds them for calls that were imported before.
- The rows of calls and of tool calls say in `work` the piece of work they served,
  and tokenprobe gives it as the tag `#worktree:<name>`, or `#branch:<name>` where
  no worktree is known. It is an estimate, told from what the tool calls worked
  on, where the call was made, what the calls of the same prompt worked on, and
  the branch. When there are several candidates none is chosen. Of the input of a
  tool call the names of worktrees are kept, and no path and no command.
  `tokenprobe import` says how many are new, and importing records again adds
  them for calls that were imported before.
- `tokenprobe import --repos <FILE>` says which directory is which repository, and
  `work` names the repository of the piece of work in `repo`, beside the worktree or
  the branch and of the same place. Where no worktree and no branch is told, it names
  the repository alone. tokenprobe gives it as the tag `#repo:<name>`. No path is
  kept, and nothing of the file but the names. Importing records again with it adds
  the repositories for calls that were imported before.
- The row of a call says in `skill` the skill the session record says it was made
  in, and in `loaded_by` the tool call that loaded it, which tells one use of a
  skill from another. It is null for a skill that a person began. `run` says in
  `started_by` the tool call that started a subagent, on the rows of calls and of
  tool calls, and `repo` is the repository of the directory a call was made in, by
  the name the user gave it. Importing records again adds the skills for calls that
  were imported before.
- The row of a call has its cost in `costs`, on a line for each ground: `reported`
  by the provider, at the public `list` prices of the day of the call, and at each
  table you register with `tokenprobe prices set`. A line has the exact amount in
  USD (`usd`) or says why it has none (`absent`). `cost_lines` on the first line
  says the ground of each. `reported_cost` stays as it was.
- `tokenprobe prices list`, `show` and `set`.

### Changed

- A label an agent gives while `tokenprobe listen` runs is on the rows with no
  import: `listen` keeps which call asked for each tool call, as the events of the
  tool results say it, and says at the stop how many it tied and how many tool
  results tied nothing. Such a tool call has a row too, with `tool` null until the
  session record is imported. What started a subagent, and what a message that a
  finished tool call began goes on from, the session records alone say: a call that
  takes its label that way has it after the import. So does every label given with a
  version of the client whose events name no request.
- Programs of several versions can use one ledger. A line is written with version 1
  of the form again, and the version of a line that is read decides nothing. What
  a newer tokenprobe adds is a new kind of entry: an older one passes over it,
  keeps the rest of the line, and counts it in `report` and in `passed_over.unknown`
  on the last line of the rows. A member not known is ignored.
- One write can now be two lines: the kinds 0.3.0 knows, then the others. 0.3.0
  reads the first and says that the second cannot be read, though nothing it knows
  is lost. It still cannot open a ledger that holds a line of a later version of
  the form, which builds between the releases wrote.
- `tokenprobe chart take` refuses a file with a member it does not know, one inside
  a change too, which was ignored before.
- The README no longer says that nothing is sent anywhere: the rows are made to be
  handed to other tools, which can send them on. `tokenprobe rows --help` lists every
  field they hold. What is kept in the ledger is the same as before.

## [0.3.0] - 2026-12-27

### Added

- `tokenprobe report` names each input that could not be read, under its reason:
  whether it came as a record or an event, its size, when it was received and its
  SHA-256. Of a call left out for a value the ledger refuses, it gives no size,
  and the digest of its id. `tokenprobe import` says on standard error the file
  and the line of each line it could not read as a record; the ledger keeps no
  path.
- `rows` and `spans` say more of what each account and tag rests on: the id of
  what a label was put on, the tool call an agent gave it with for its work, and,
  for a tag of an account, who gave that account, when, and what it rests on. The
  spans also say when each tag was given.
- The README has instructions to copy into the `CLAUDE.md` of a project, that
  make an agent label its own work.

### Changed

- A call is no longer left off the rows as an input that could not be read when
  only a member that leads to its prompt cannot be used, in a session record or
  as the prompt id of an event. It is kept with its tokens, with no prompt or
  with the row saying that the way could not be told. `tokenprobe import` counts
  such calls on a line of their own, and `tokenprobe listen` counts them among
  what it says when it stops. A ledger that left such a call out gets it by
  running `tokenprobe import` on the record again; `tokenprobe report` goes on
  naming the input that was kept then.
- `tokenprobe-core`: what gave a label, `Source`, is a struct with a `Ground`, and
  `Placed::Given` has no strength beside it; `Came::Differs` is `Came::Again`; and
  `Imported` counts apart, as `again`, the calls held already from another record.

### Fixed

- A compaction in a subagent's record no longer ends the way from a call to the
  instruction it answers, when the record names the line the compaction followed.
  The calls after it serve a prompt, and take its labels. A ledger that imported
  such a record before is set right by running `tokenprobe import` on it again.
- `tokenprobe import` and `tokenprobe listen` no longer say that a call differs
  because another record holds it, such as the copy in the record of a fork.
  They count that apart, as held from another record or event, and say on a line
  of their own on how many of the calls they added what was received differs, in
  the sense `tokenprobe report` has for all calls. `tokenprobe listen` adds these
  up delivery by delivery, so a call can count more than once.
- `tokenprobe listen` closes a connection that sends a part of the headers of a
  request and then stops, and counts it; one with nothing to send stays open.
  The body of a delivery of metrics is now taken in before it is answered, within
  the same size and time as that of the logs.

## [0.2.0] - 2026-12-27

tokenprobe is written anew around one thing: each call is a line of a ledger, and
gets one account and any number of tags. It writes the lines; another tool groups
them and adds them up. **A ledger of the first release is not read**, and no
command, option or output format of it is kept as it was.
`scripts/migrate-ledger.py` in the repository writes the calls and the session
labels of such a ledger as a new one, and says what it leaves out.

### Added

- `tokenprobe rows`: a JSON line for each call, with its tokens, its reported
  cost, its account, its tags and its groups, then one for each tool call.
- `tokenprobe mcp`: a server of the Model Context Protocol with the tool `label`,
  with which an agent labels its own work while it works.
- `tokenprobe chart`: charts of accounts you manage. An account has an id, a name,
  a description, a place in a tree and tags; it can be renamed, moved, merged,
  retired and restored, and what was labelled with it is still read. A chart can
  be given another name, and is carried between ledgers as a file.
- `tokenprobe group`: a name for some tags, which can be changed at any time.
- `tokenprobe rules`: which account a call has where no label gives one, by its
  model, its kind of agent and what it was for.
- `tokenprobe spans`: the calls as spans of the OpenTelemetry GenAI conventions,
  with their labels, who gave each and how sure it is.
- `--version`.

### Changed

- The ledger is one file of JSON lines, no longer a directory. A damaged line is
  passed over, named and counted, and the labels after it hold.
- `tokenprobe label` puts one account and any tags on a call, a tool call, a
  prompt, a subagent or a session, and takes them back.
- `tokenprobe import` also ties a subagent and a tool call to the prompt they were
  made for, so a label on the prompt reaches the calls of its subagents.
- A call that `tokenprobe listen` and `tokenprobe import` both saw is one row, and
  the row says so.
- `tokenprobe setup` writes what to set with no option, and no hook.
- `tokenprobe report` is the state of the intake, as text. `tokenprobe import` and
  `tokenprobe listen` count what they passed over or refused, by its reason. A file
  that cannot be read no longer stops the import of the others; the command then
  ends with a failure.
- A new ledger can be read by its owner alone, where the platform has such modes.

### Removed

- The commands `hook`, `links`, `correct`, `reconcile`, `outcomes`, `measure`,
  `classes` and `export`; the price table and every computed cost; and every
  total. To follow a commit or an issue, put a tag on the work.
- The library of `tokenprobe`, which is the command alone now, with its feature
  `cli`. `tokenprobe-core` holds other types than before.

## [0.1.0] - 2026-12-16

The first release: a ledger of what agent work in Claude Code cost, traced to
the commits it produced and to what became of them, with every number carrying
its evidence.

### Added

- `tokenprobe import`: reads Claude Code session transcripts, subagents
  included, into a local ledger of facts.
- `tokenprobe listen` and `tokenprobe setup --print`: receive Claude Code's
  telemetry events on the loopback address; `setup` prints the settings to
  turn them and the hooks on, and changes nothing.
- `tokenprobe report`: calls, tokens and reported cost, in all and run by run;
  with `--prices`, the cost computed from a price table you write.
- `tokenprobe reconcile`: whether the calls received as events and the calls
  read from transcripts agree, and each one that does not, with why.
- `tokenprobe export`: the calls as JSON Lines, or as OpenTelemetry GenAI
  spans.
- `tokenprobe hook`: run by Claude Code before and after each Bash call; it
  keeps a mark and a commit sighting, so that the commits a run made are seen
  as they happen, and it never stops the agent.
- `tokenprobe links` and `tokenprobe correct`: which run made which commit, on
  what evidence, what is left unlinked and why; a correction is a new fact.
- `tokenprobe outcomes`: each linked commit judged yield, loss, pending or
  unknown under a definition you write or a template (`default-branch`, `tag`,
  `merged-pull-request`), and the cost split by those states; with `--rules`
  or `--rules-template`, also by the kind of work of each run.
- `tokenprobe classes` and `tokenprobe label`: each call put in a kind of work
  under versioned rules you write or the template `conventional`, without
  reading the content of the work.
- `tokenprobe measure`: the yield over the reported cost, offered only when the
  figures are within versioned bounds of trust, with every failing reason
  otherwise.
- `tokenprobe-core`: the domain, use cases and adapters behind the command, as
  a library; `tokenprobe` with `default-features = false` re-exports it.

[Unreleased]: https://github.com/ynishi/tokenprobe/compare/v0.3.0...HEAD
[0.3.0]: https://github.com/ynishi/tokenprobe/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/ynishi/tokenprobe/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/ynishi/tokenprobe/releases/tag/v0.1.0
