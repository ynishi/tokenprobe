# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- The domain of the ledger's first stage in `tokenprobe-core`: observations of
  calls, the calls worked out from them, totals that carry what they rest on,
  and reconciliation of the two paths a call is received by.
- The ledger as files in `tokenprobe-core`: observations stored one JSON
  document each under one directory, the intake that stores a fact once and
  keeps a differing one apart, and the read side that builds calls from what
  is stored.
- Import of Claude Code session transcripts into the ledger, subagent
  transcripts included: one fact per response, the prompt id found through the
  transcript's parent links, and input that cannot be read recorded without
  its bytes.
- The `tokenprobe` command with `import` and `report`: import session
  transcripts into a ledger and report its calls, tokens and reported cost,
  in all and per run, as text or as JSON.
- Reading of Claude Code telemetry events in `tokenprobe-core`: one body of
  the log export becomes one fact per call event, with the cost the provider
  reports kept exactly; events that are not about a call are counted, and
  nothing that identifies a person or holds content is kept.
- `tokenprobe listen`: receives Claude Code telemetry events on the loopback
  address and stores them in the ledger.
- `tokenprobe setup --print`: shows the environment variables that make
  Claude Code send its events to the listener, and how to undo them. It
  changes nothing.
- `tokenprobe reconcile`: says whether the calls received as events and the
  calls read from transcripts agree, lists each call that does not with its
  reasons, and exits with 1 when a call does not agree.
- Pricing in the domain of `tokenprobe-core`: a price table as a value, the
  computed cost of a call or the reason it is unpriced, and totals that carry
  the computed cost with the table it came from.
- `tokenprobe report --prices <FILE>`: reads a price table the user wrote and
  reports the computed cost of the calls, in all and per run, exactly and with
  the table it came from; calls that cannot be priced are counted by reason.
  In the JSON output `cost.computed` then has the state `computed` and no
  reason, and the totals and each run gain a `computed_cost` member. Without
  the option the output is unchanged. tokenprobe ships no prices.
- `tokenprobe export --format json`: writes the calls of the ledger as JSON
  Lines, a header line, one line per call and an end line. A call's line has
  its values, the reason for each value that is absent, its computed cost
  with the table it came from when `--prices` is given, and the marks it
  carries. The ledger's path is not written.
- `tokenprobe export --format otel-genai`: writes each call as one inference
  span under the OpenTelemetry GenAI conventions (semantic-conventions-genai
  v0.1.0, stability Development), one line of the OTLP JSON file form each.
  Input tokens are converted to include cache, as the conventions ask, and
  the conversion, the conventions' version and the ledger's own input are on
  every line. A call with no time is counted, not exported, and the count is
  written on every line and on standard error.
- Commits in the domain of `tokenprobe-core`: object, commit and short hashes,
  what a repository answered for a short hash and the one rule that resolves
  it, an entry of a journal of HEAD, and the run a hook names with the rule
  that matches it to a run of the ledger. No command changes.
- The position in a journal of HEAD in the domain of `tokenprobe-core`: what
  each worktree's journal held before a tool call, and the one rule that says,
  for each journal after it, the entries added since, that the position was
  lost, or why nothing was read. No command changes.
- Links in the domain of `tokenprobe-core`: what a commit sighting claims and
  the evidence each claim rests on, the one rule that says a record from an
  estimate, the entries added to a journal with their places, the comparison of
  two sightings and of two marks, and the entry that only moved HEAD, which
  adds no commit. No command changes.
- The rule of links in the domain of `tokenprobe-core`: the links worked out
  from commit sightings and the calls of a ledger, the reason a commit is left
  unlinked, whether estimates count, the share linked, the replacements of one
  commit by another and where following them ends, and what could not be read,
  told from what was read and held nothing: sightings that read no journal,
  journals by why they gave a call no span, and printed short hashes that name
  no commit, by reason. A journal that had a position and is found gone, turned
  off or unreadable gives the call no span. No command changes.
- The hooks before and after a tool call in `tokenprobe-core`, as ports and use
  cases: a repository, a store of marks and a store of commit sightings, the
  value a hook's reader hands over, the hook before a call that keeps the mark
  of each journal of HEAD, the hook after it that keeps a commit sighting, an
  input that cannot be read recorded without its bytes, and the sightings read
  back as the links take them. A sighting is kept when the call's output named
  a short hash, when an entry was added to a journal, or, for a call with the
  id of its tool call, when something that could hide a commit could not be
  told: no mark found, a mark taken in another repository, a repository that
  could not be read, a journal that had a position kept and gave the call no
  span, or a journal whose state could not be told. A call in no repository
  keeps none. A mark of another repository and a repository that could not be
  read are counted once per sighting, apart from the journals. No command
  changes.
- The marks and commit sightings of the hooks as files in the ledger, in
  `tokenprobe-core`: a mark is named by its key and a sighting by its identity,
  each is written once, and a later one that differs is kept whole beside the
  first. Read back, each goes through the checks of the domain, and a file that
  lacks a member, has one it does not know, is of another version, lists its
  journals out of order or is under another name is reported as unreadable and
  never skipped. A mark or a sighting set apart for a key or an identity that
  has no first one writes nothing and is refused. No command changes.
- The repository of a hook read with `git`, in `tokenprobe-core`
  (`infra::git::GitRepositories`): whether a directory is in a repository, told
  from any other failure of git; the mark of each worktree's journal of `HEAD`
  and what each holds after a call, with the amends and the moves of `HEAD` told
  from the other entries by the words of the journal; and the objects a short
  hash may name, each beginning with it. A hook waits for git for 3 seconds in
  all. A repository whose references are not stored as files gives journals that
  cannot be read, and a repository whose object names are not 40 hexadecimal
  characters is not read. No command changes.
- `tokenprobe hook`: takes in one input of a hook of Claude Code, read from
  standard input, before and after a Bash call. It keeps a mark before the call
  and a commit sighting after it, records an input it cannot read without its
  bytes, writes nothing on standard output and exits with 0 whatever happens, so
  that it never stops the agent; what went wrong is one line on standard error.
  The reader of the input and `Ledger::hook` are in `tokenprobe-core`; the names
  of the members of the input come from the provider's documentation and have not
  been checked against a real input, and nothing it keeps holds a command, an
  output, a path, a branch name, a subject or an author.
- `tokenprobe links`: lists which run made which commit, on what evidence, and
  what is left unlinked and why; reports the share linked by record, by
  estimate and not linked, and the cost of runs with and without a link, which
  add up to `report`'s. Records only unless `--estimates`.
- `tokenprobe correct`: records that a run made a commit, or that it did not, as
  a new fact that follows the last correction of the commit; nothing is
  removed. `tokenprobe links` counts after the corrections, marks a link a
  correction made or checked, and shows each commit's corrections and the
  judgement they replaced.
- `tokenprobe outcomes`: judges each linked commit yield, loss, pending or
  unknown under an outcome definition you write or a template it ships, with
  what decided it and when, and splits the cost of the runs by those states,
  runs whose commits differ in state apart; the parts add up to `report`'s.
  Evidence is read from the local repository with git, and from GitHub through
  your own `gh` only with `--github`.
- `tokenprobe classes`: puts each call in a kind of work and in direct or
  indirect under versioned rules you write or a template it ships, reading no
  content of the work, and splits the cost by each, with what no rule covers
  apart as unclassified; the parts add up to `report`'s. It also shows the
  label of each session and the lists the call kinds were read with.
- `tokenprobe label`: gives a session a word for its kind of work, which the
  rules can name; the last label of a session counts and none is removed.
- `tokenprobe outcomes --classes`: also counts the commits of each state by the
  kind of work of their run, and gives the tokens and cost of each kind in each
  state, so the yield of a kind can be read.
- `tokenprobe measure`: judges first whether the figures can be trusted (the
  two paths agree, nothing is absent or unreadable, a commit is judged, and at
  most a tenth rests on an estimate or is not settled), and only then reports
  the yield over the reported cost as a set, with the yields over tokens, the
  baseline (none kept), the spread over sessions and the counts. When the
  figures cannot be trusted it gives the reasons, no yield, and exit code 1.

### Changed

- Importing a session record keeps the type each subagent was started as, from
  its meta file, with each of its calls. A record imported by an earlier build
  sets its subagents' calls apart as differing when it is imported again.

- `tokenprobe setup --print` also shows the settings of the hooks to add to a
  settings file of Claude Code, as JSON, and how to remove them; with `--json`,
  the members `hook_settings` and `remove_hooks`. It still changes nothing.
- The documentation of `tokenprobe hook` states what was measured end to end
  with Claude Code v2.1.346: the names of the hook input's members, the hook a
  failed Bash call reaches, that a hook which runs past its `timeout` lets the
  call go on, the time a hook takes, and that two calls running at once leave
  each other's commits unlinked. A hook waits for git at most 3 seconds and
  holds at most 16 MiB of its input; the settings that `setup --print` shows
  give it 10 seconds.
- Opening a ledger no longer removes the temporary files an interrupted write
  left. A hook opens the ledger in every process it runs in, and an open that
  removed the temporary file of another process's write failed that write. Such
  a file is never read and stops no later write; it keeps its room on the disk
  until it is removed from outside the ledger. A stray or damaged entry in the
  ledger's directory is no longer found by opening: the command that reads it
  reports it, naming it.
- The temporary file of every write of the ledger has a name that is new to that
  write, and a file of that name that is already there is left as it is. A fact
  was written through a temporary file named by the id of the observation, and a
  differing record through one named by its id that another writer of the record
  was taken to be using; a file of that name that a crash had left made the write
  of the record report success without writing it. Writers of one document at
  once still end with one file and no error.
- A response that a fork wrote again in the new session's transcript is one
  call with a mark, `copied`, that names the other sessions; it is a note and
  no longer makes `reconcile` answer that a call does not agree.
- `--session` on `report`, `export` and `reconcile` selects the calls whose
  own session it is, after the calls are put together from the whole ledger.
  With a call's event in the ledger, the result no longer depends on the
  order in which transcripts were imported.
- `reconcile`: a call that carries a mark of a disagreement is counted as in
  disagreement whichever paths hold it. The members that count the calls are
  renamed with their meaning: `event_only` to `missing_from_record`,
  `transcript_only` to `missing_from_events`, `both_with_findings` to
  `in_disagreement`, `agreement` to `comparable_agreement`, and the list
  `disagreeing` to `not_agreeing`; `agreeing_marked` and the list `noted` are
  new, and each listed call says where it stands.
- `reconcile`: a call that only the events hold and whose kind the session
  record does not carry (in Claude Code 2.1.334: the session's title, a
  subagent's summary, compaction) is counted as `outside_record` and listed
  with its kind under `noted`; it no longer makes the answer "no", and it is
  left out of the calls the agreement is counted over. A call of any other
  kind that only the events hold is still missing from the record. The output
  names what read the kinds (`kind_sources`), and each listed call has its
  `kind`.
- `serde_json` is at 1.0.157 in the lock file, past RUSTSEC-2026-0649 and
  RUSTSEC-2026-0650. Both are about a `serde_json::Value` or `Map` built from
  outside input; the command reads its input into typed structures and builds
  neither, so the update changes what an advisory check reports, not what the
  command does.

### Fixed

- The report kept the main runs of different sessions as one run. Each entry
  per run now names its session, and the runs of different sessions are apart.
- A line Claude Code writes in a session transcript for a request the API
  refused, marked as an API error and stating no tokens, was read as a call,
  and reconciliation counted it as missing from the events. It is an error
  response now: `import` counts it under `lines_not_about_a_call` as
  `error_responses`, and it is no call. A line so marked that states tokens is
  an unreadable input.
