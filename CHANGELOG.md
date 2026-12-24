# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

tokenprobe labels calls; it no longer adds them up or judges them. What it
writes is each call, with the account of a chart you manage, the piece of work
it is in and what each label rests on, and a reader of the lines does the rest.

### Added

- `tokenprobe classes --rules <FILE> --sorted` (or `--template <NAME>`): the
  calls as they were sorted, the JSON Lines `tokenprobe.sorted_entries` (version
  2). One line for each call, with its account, the row of the rules that gave
  it, its piece of work, its tokens and its reported cost; the header holds the
  chart with its accounts. No prompt text and no path is written.
- `tokenprobe chart` and `tokenprobe account`: charts of accounts, which calls
  are labelled with (REQ-41, ADR-147). An account has an id, a name, a
  description, a place in a tree and tags; it can be renamed, moved, merged,
  retired and restored, and what was labelled with it is still read. Every change
  is a version with its writer. tokenprobe provides one chart, `conventional`,
  used until another is chosen; `chart derive` copies it into one of your own,
  and `chart export` and `chart import` carry a chart between ledgers as a file.
- `tokenprobe work start <ID> [--label <WORD>]`, `work continue [<ID>]`,
  `work stop` and `work status`: name a piece of work with an id of your own (an
  issue key, a task name), in the scope of a worktree or of one session
  (ADR-106). A mark reaches the prompts submitted after it; one the scope cannot
  take is refused with exit code 2 and writes nothing.
- `tokenprobe work declare <ID> [--label <WORD>]` makes a piece of work known
  without a scope (ADR-110).
- `tokenprobe work place` puts a prompt, a call or a commit in a piece of work
  afterwards, or in none, or withdraws what was put (ADR-110, ADR-114): a fact
  kept as it is said, with its basis (`estimate`, with the `--method` that made
  it; `stated`; `test`), its writer, and an optional batch and key. The
  placements of a subject are one chain, and the last one holds. With `--stdin`,
  one JSON object a line is a batch, checked as a whole before any line is
  written.
- `tokenprobe work export` writes the JSON Lines `tokenprobe.works` (version 1):
  one line a piece of work, with its label and its marks, and one line a commit,
  with its link, its place and the tool calls that made it.
- `tokenprobe mcp`: a server of the Model Context Protocol over standard input
  and output, with the tools `work_start`, `work_continue`, `work_stop` and
  `work_status`, so that an agent marks the prompt it is working in (ADR-112).
- The line of each call of `export --format json` has `work`, the piece of work
  it is in or why it is in none, and `placed`, the route it was placed through
  (ADR-108, ADR-109): a call of a subagent's run is placed by the instruction it
  answers. The end line has `place_damaged_files`.
- `tokenprobe report` lists the prompts submitted with no call in the ledger
  (ADR-138).
- `tokenprobe hook` takes `UserPromptSubmit` and keeps the session id and the
  prompt id of each prompt submitted, with the work open then, never its text; it
  keeps the tie of each call of Bash, `Agent`, `SendMessage` and the marking tools
  to the prompt it was made in. `setup --print` shows the settings, and the
  registration of the server. Merge them again to have these.

### Changed

- `tokenprobe report` is the state of the intake (REQ-62): the calls read, what
  was found about them, and the records and files that could not be read. Its
  JSON is version 2.
- `tokenprobe links` lists every link with its strength, a record or an estimate,
  and leaves out none for it. Its JSON is version 5. `seen_at` and `made_at` are
  RFC 3339 in UTC, no longer nanoseconds in a string, here and in `correct`,
  whose JSON is version 2.
- `tokenprobe export --format json` is version 2: `occurred_at.value` is RFC 3339
  in UTC, no longer nanoseconds in a string. Both are strings, so check `v`.
  `export --format otel-genai` keeps its nanoseconds.
- `tokenprobe classes` needs one of `--sorted` and `--print`.
- A rules file is of format 2 (REQ-50): it names a chart, and each row of `rules`
  gives an account of it by its id. `kinds`, `kind_rules` and `share_rules` are
  gone, and a file of format 1 is refused with what to change; `direct` and
  `indirect` are tags of accounts now. `classes --template conventional --print`
  prints rules for the chart the ledger uses, with a row for the name of each of
  its accounts.
- A call whose purpose no event observed is `not_observed`, and is no longer put
  in `direct`. No account can have that name, nor `unclassified`.
- The JSON documents that write a time state its form in `conventions.time`.
- The format of the ledger rises to 2 when the first fact of a new kind is kept
  in it, and to 3 with the first chart of accounts made, imported or chosen. A
  build from before this change, 0.1.0 included, refuses such a ledger and reads
  none of it. To keep a ledger readable by 0.1.0, do not give it the new entries
  of `setup --print`, and do not make, import or choose a chart. Replace every
  tokenprobe that reads the ledger first, then the hook's settings, then import
  the transcripts again.
- `tokenprobe-core`: the types follow these changes. `app::label::label`,
  `app::correction::correct` and the methods of `infra::ledger::Ledger` for them
  return `app::kept::KeepOutcome`; the comparison of facts is one type,
  `domain::compare::Comparison`; `domain::call::Presence` is
  `domain::call::ObservedBy`; `Links::of` takes no policy of the evidence.

### Removed

- The commands `tokenprobe outcomes` and `tokenprobe measure`, the definition of
  an outcome with its templates, and the reading of GitHub (`--github`).
- The price table and `--prices` on every command, and every computed cost:
  `computed_cost` in `export --format json`, and the attributes
  `tokenprobe.cost.computed.*` and `tokenprobe.price_table.*` in `--format
  otel-genai`. The cost the provider reported stays on each call (REQ-44).
- The totals of `report` and `links` and their figures run by run, the shares of
  `links` and its `--estimates`, and the sums of `classes` by kind and share. The
  `total` of the tokens of one call is gone too: add its four members.
- `tokenprobe-core`: `domain::totals`, `domain::price`, `domain::outcome`,
  `domain::measure`, `infra::prices`, `infra::definition`, `infra::github` and
  what only they used; the kinds and the shares of `domain::classify`, whose
  rules give accounts of `domain::chart` now.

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

[Unreleased]: https://github.com/ynishi/tokenprobe/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/ynishi/tokenprobe/releases/tag/v0.1.0
