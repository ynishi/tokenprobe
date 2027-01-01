# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.6.1] - 2027-01-02

### Fixed

- After an update, `listen` no longer names an older version as one that is there, and
  another as the one that runs. It says what came of a look for a new version only when
  that holds for its own version. After you updated with `cargo`, it looks itself then
  and does not wait for the day.

## [0.6.0] - 2027-01-02

### Added

- The events of the Antigravity CLI are received by `listen`: its calls with their tokens,
  models, sessions and subagents, and its tool calls. What it sends while `listen` does not
  run is lost. A row whose run cannot be told yet says so, and why.
- The tool `label` takes a label from the Antigravity CLI. It covers what the agent does
  until it ends its turn. One the agent gives its own work is an estimate, and one it gives
  a subagent it names is a record.
- `tokenprobe setup --for antigravity` writes what to set in it, and changes nothing. With
  the two hooks it writes, a row has the branch, worktree and repository of where its response
  was made, the agent is told to label at the start of each turn, and so is a subagent that
  has no account yet, and a label of a turn reaches the subagents started in it, as an
  estimate. A run of which a hook was lost has no place on its rows.
- A row of such a subagent says which tool call started it in `run.started_by`, with
  `run.started_by_strength`. What it does first serves the prompt it was started in, as an
  estimate, and `serves.way` says `form`. While what started it was not seen,
  `serves.stopped` says `start_not_seen`. Which prompt a later instruction to it served is
  not offered: those rows say `not_offered` in `serves.stopped`, take no label of a prompt,
  and their `work` does not rest on a prompt. A label of the subagent covers all it does.
- The rows of Codex and of the Antigravity CLI name in `not_offered` what their agent does
  not offer and the row has no value for, with why: `not_told`, `no_id` or `not_read`. The
  rows of Claude Code have no `not_offered`.
- The session records of Codex are read: its calls with their tokens, models, sessions,
  subagents and tool calls, and the worktree and repository they were made in. After the
  update the next start of `listen` takes in those that changed since it began to follow
  records for your ledger, with nothing to set; `import` reads the others.
- It takes a version of Codex that writes the id of each response in its records. Records
  of an earlier one give no call, and `import` and `listen` say how many there are.
- The rows have `client`, the program that made the call, on the rows of Claude Code too.
- The tool `label` takes a label from Codex, when `tokenprobe mcp` is registered as an MCP
  server there.
- An older tokenprobe on the same ledger does not show the rows of Codex and of the
  Antigravity CLI.
- `tokenprobe setup --for codex` writes what to set in Codex, and changes nothing. With its
  hooks set and trusted there, its agent is told to label each message and each subagent, its
  calls have their branch, and the rows come while a session is at work. `setup install` is
  not there for Codex.

### Changed

- Claude Code needs no new setup after an update from 0.5.0.
- Every span of `tokenprobe spans` has `tokenprobe.client`, and `gen_ai.provider.name` is
  that of its call and no longer always `anthropic`. `tokenprobe.run` can be `untold`.
- When a client hands the label tool an id of the tool call that is no text, the answer says so. It
  said that the client sent none.
- `listen` counts the `hooks that could not be read`, which it called hooks of a place.
- `tokenprobe-core`: a label is given with what it rests on, `Warrant`, and no longer with a
  `Strength`, which follows from it. `rows::write` asks the new port `Agents` what each
  agent offers, and the ports of the calls hold more than before.

## [0.5.0] - 2026-12-31

### Added

- The branch, the worktree and the repository of a call are seen while the work goes on,
  and are on the rows without an import. `setup install` adds hooks that send `listen`
  the directory before each tool call and at the stop of the session and of a subagent;
  `listen` asks `git` for the branch checked out there, and nothing else, and keeps names
  alone. Run `setup install` again after the update to have them.
- Which directory is which repository can be said in `settings.toml` (`[[repos]]`).
  `listen` reads it at each hook, and `import` when no `--repos` is given. An earlier
  version refuses settings that have these, and its `rows` and `spans` stop.
- What the session records alone say (the commit a tool call made, the skill of a call,
  what started a subagent, what a message that a notice began goes on from) is on the
  rows without an import. `listen` reads on in the records of a session after an event or
  a hook of it came, and at its start in those that changed while it did not run. `import`
  is for the records of before `listen` of this version first ran, and for those of another
  machine. Run it once after the update: what was written between your last import and the
  update is not read otherwise, unless the session goes on. The calls of a session that
  sends no events come into the ledger with the next start of `listen`, too.

### Changed

- Of a subagent of the type `fork`, `import` no longer says what its calls answer when its
  record does not hold the tool call that started it. It took the first message of the
  copied conversation for the one the subagent was started with.
- What was seen of the place while a call was made counts before what the session record
  says of it. The record fills what was not seen.
- A call that two records put on `main` and on another branch is no longer tagged with the
  other one: the row left the branch unsaid already.
- `import` without `--repos` stops before it reads a record when the settings cannot be
  used, or no directory for them can be told. It did not read them before.

### Fixed

- `listen` tries a program that was put in its place and failed its check again: after a
  minute, and then after twice as long each time, up to an hour. A check that failed for a
  reason that passes, such as another process that held the ledger for long, left the old
  program running until `listen` was started again.

## [0.4.1] - 2026-12-31

### Fixed

- Claude Code no longer shows it as a problem of the stop hook when an agent is held for
  a message without an account, and what it shows is short: of the messages before, one
  command and the ids it is run for.

## [0.4.0] - 2026-12-31

### Added

- `scripts/install.sh` installs the program of a release on Linux and macOS, for this user
  alone, and nothing that is not signed by a key of tokenprobe. Without Rust.
- Which fields a tool is handed can be chosen, for each destination, with a list to allow
  and one to deny in `settings.toml` (`[export.<name>]`). `tokenprobe rows` and
  `tokenprobe spans` take the destination with `--for`, else the one named `default`, and
  the output names the fields that were left out. A field is left out wherever its value
  stands, also in a tag tokenprobe made of it. `tokenprobe fields` shows what would be
  handed over. Without settings the output is as before.
- tokenprobe updates itself. `tokenprobe listen` and `tokenprobe mcp` look for a later
  version when they start and once a day, and `tokenprobe update` does when it is run. A
  program that the installer put in place goes over to the later version once that one is
  found to be signed, to start and to read the ledger; of one that `cargo` installed the
  later version is named; for a build from source nothing is looked for. The connection
  is to the releases on GitHub, and the request names tokenprobe and its version alone.
  `tokenprobe update --off` turns off what is done by itself. Not on Windows.
- `tokenprobe hook`, run by the hooks of Claude Code, has the agent label every
  message and every subagent with an account: it names the accounts offered, and
  where a person is there an agent that would stop before its message has one is
  held once. `tokenprobe setup` writes the hooks, `tokenprobe setup install` puts
  them in with the variables and the MCP server after it has shown the changes and
  asked, and `tokenprobe setup uninstall` takes them out. A variable or an MCP
  server that is not tokenprobe's is neither overwritten nor taken out. Hooks are
  not offered on Windows yet. The tool `label` names the accounts offered, and no longer every
  account that can be given; it takes any of them as before.
- `tokenprobe setup install` lets the agent use the tool `label` and the command
  `tokenprobe label` without asking, and `setup uninstall` takes that out again. A
  permission that was there before stays. Without it, an agent run by a program
  (`claude -p`) could not label its work.
- `tokenprobe hook` names the command that gives a label, for an agent without the MCP
  server; says at once when a label went to a subagent, or gave no account, and the
  message has none; and keeps where a subagent began, so that its calls take the
  account of their prompt, as an estimate, before any import.
- `tokenprobe hook` and `tokenprobe setup install` say when `listen` is not running for
  the ledger. `listen` answers `GET /v1/who` with the name of the program and a digest
  of the place of its store.
- `tokenprobe listen` goes over by itself to the program an update puts in its place, in
  the same process and at the same port. It checks the new one first, with
  `tokenprobe listen --check`, answers the requests it has, and refuses no connection
  meanwhile. When the new one cannot take over, it goes on and says why. On Windows it
  goes over at its next start. The `listen` that runs while this version is installed
  is older, and has to be started again once.
- `tokenprobe listen` uses a socket that a service manager hands to it (`LISTEN_FDS`), if
  it is at the loopback address.
- `tokenprobe import` reads the records of the subagents of a workflow, which it could
  not tell from others before.
- The row of a tool call says in `made` the commit the session record says the
  tool call made: its hash as the record gives it, and how it came about.
  `tokenprobe import` says how many are new and how many could not be used.
  Importing records again adds them for tool calls that were imported before.
- The row of a call says in `branch` and `worktree` where the session record says
  it was made: the name of the branch and that of the worktree, and no path.
  Importing records again adds them for calls that were imported before.
- The rows of calls and of tool calls say in `work` the piece of work they served,
  and tokenprobe gives it as the tag `#worktree:<name>`, or `#branch:<name>` where
  no worktree is known. It is an estimate, told from what the tool calls worked
  on, where the call was made, what the calls of the same prompt worked on, and
  the branch; `main` and `master` name no piece of work. When there are several
  candidates none is chosen. Of the input of a tool call the names of worktrees, and
  of the repositories you name, are kept, and no path and no command.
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
  skill from another. `loaded_by` is null for a skill that a person began, for the
  calls of a subagent that was started in the skill, and where the record does not
  lead to the tool call. `run` says in
  `started_by` the tool call that started a subagent, on the rows of calls and of
  tool calls, and `repo` is the repository of the directory a call was made in, by
  the name the user gave it. Importing records again adds the skills for calls that
  were imported before.
- The row of a call has its cost in `costs`, on a line for each ground: `reported`
  by the provider, at the public `list` prices of the day of the call, and at each
  table you register with `tokenprobe prices set`. A line has the exact amount in
  USD (`usd`) or says why it has none (`absent`). `cost_lines` on the first line
  says the ground of each. The `list` line is for standard speed and global routing.
  None of the lines is a bill, and they are not to be added to each other.
  `reported_cost` stays as it was.
- `tokenprobe prices list`, `show` and `set`.
- `tokenprobe label --correct` puts an account right that was given by mistake while the
  work happened. The rows say in `corrects` that a label did.
- `tokenprobe hook` asks for the account of a message that was interrupted before its
  label, at the next message of the session and at the stop after it. It looks at the
  last three messages.
- The documentation says which calls no agent can label, and how a program labels its
  own.

### Changed

- `tokenprobe --version` says of a build that is no release that it is none: `+dev` and
  the commit stand after the version, and `.changed` when files were changed since. The
  MCP server and the spans name the same version.
- The ledger is a directory of SQLite files, one for each kind of thing: charts,
  rules, labels, calls, subagents, prices and groups. That of `ledger.jsonl` is
  `ledger.store` beside it, so `--ledger` and what `setup` wrote go on to work.
  Giving a label opens the charts and the labels alone: it takes as long with a long
  ledger as with a short one, and waits for no import. A damaged file costs what it
  held and nothing else, and the message says what that is and what to do.
- There is nothing to run to move an older ledger. Each file takes its part of
  `ledger.jsonl` in when it is first used, and what an older tokenprobe that still
  runs adds there comes in too. The old file is never changed. An older tokenprobe
  does not see what this one keeps.
- `tokenprobe listen` does not hold the ledger in memory, and takes an earlier ledger in
  while it receives.
- `tokenprobe listen` puts what it receives into an append-only event log first, the
  database `events.db` in the ledger, and answers then. It takes it into the calls a
  moment later, so a delivery no longer waits for an import that writes them, and is not
  refused for it. `rows`, `spans`, `report` and `import` take in what waits before they
  read. `label` does so only before it names a call given with `--call` as one nothing
  told of yet. What was answered as received outlasts the end of the process; when the
  machine loses its power, the last few deliveries can be lost. At the stop it says what
  it received and what it took in apart, and how many deliveries still wait.
- `tokenprobe import` waits much longer than the other commands for a file of the ledger
  that another process holds, so that a busy disk seldom stops it.
- `tokenprobe listen` refuses a delivery while the clock of the machine cannot be read,
  and says so; the client can send it again. Before, its inputs that could not be read
  were kept with the time zero.
- `tokenprobe import` counts the records of the subagents of a workflow that are named
  for an id that cannot be used, and `tokenprobe hook` says on standard error which id
  of its input cannot be.
- An older ledger that cannot be looked at, or is no file, is said with its path and why,
  and is not taken for none.
- `tokenprobe rows` and `tokenprobe spans` write each line as it is made and hold no
  more than the calls of the sessions that hang together. The order of the rows is
  another: the calls of such sessions stand together, and their tool calls after
  them.
- The last line of the rows has no `passed_over.entries` any more. A version of a
  chart that follows a lost one is counted in `lines`, and `report` says why each
  line was passed over. `labels_waiting` counts the labels of every kind of subject.
- The lines of `tokenprobe spans` have no `tokenprobe.export.calls_without_time`,
  which is known only when all are written. It is said on standard error, as before.
- `serves` on the rows says in `way` what led to the prompt: the `records`, or the
  `start` of the subagent. While no record of a subagent is imported, its calls have
  the prompt it was started in, as an estimate, with the account and the tags of that
  prompt; before, they had none until the import.
- A subagent has the prompt of the call that started it, as the row of that call says
  it. Before, it could have another one when what was received of that call differed.
- A response that two sessions hold and no event tells of is of the session with the
  lesser id, whichever was imported first. The other is in `copied_in`, as before.
- `tokenprobe label` takes an id nothing told of yet, where it refused it before: the
  label waits for it. It names on standard error the calls (`--call`) it is so of,
  unless `--record` is given.
- A label an agent gives while `tokenprobe listen` runs is on the rows with no
  import: `listen` keeps which call asked for each tool call, as the events of the
  tool results say it, and says at the stop how many it tied and how many tool
  results tied nothing. Such a tool call has a row too, with `tool` null until the
  session record is imported. What a message that a finished tool call began goes on
  from, the session records alone say.
- Of an older ledger, an entry of a kind this tokenprobe does not know is passed over
  and counted, in `report` and in `passed_over.unknown` on the last line of the rows,
  and the rest of its line is used. The version of a line decides nothing.
- `tokenprobe chart import` refuses a file with a member it does not know, one inside
  a change too, which was ignored before.
- The README no longer says that nothing is sent anywhere: the rows are made to be
  handed to other tools, which can send them on. `tokenprobe rows --help` lists every
  field they hold. What is kept in the ledger is the same as before.
- An account given afterwards, without `--record`, no longer takes the place of one that
  was given while the work happened: it holds where there is none, and the command says
  when it does not hold. One that was put right that way before has to be given again with
  `--correct`. What came of the work is better added as tags.
- `tokenprobe report` no longer names an input that could not be read once and that an
  import read since.
- The rows and the spans have tags that tokenprobe gives, beside those of people,
  agents and rules, so sums by tag and groups can have more in them. `label --no-tag`
  and `no_tags` of the tool `label` take back those a person or an agent gave alone.
- `tokenprobe-core` holds the rules alone, and is another library than before. What
  reads the records and keeps the ledger is in the program now, and is no library for
  others.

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

[Unreleased]: https://github.com/ynishi/tokenprobe/compare/v0.6.1...HEAD
[0.6.1]: https://github.com/ynishi/tokenprobe/compare/v0.6.0...v0.6.1
[0.6.0]: https://github.com/ynishi/tokenprobe/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/ynishi/tokenprobe/compare/v0.4.1...v0.5.0
[0.4.1]: https://github.com/ynishi/tokenprobe/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/ynishi/tokenprobe/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/ynishi/tokenprobe/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/ynishi/tokenprobe/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/ynishi/tokenprobe/releases/tag/v0.1.0
