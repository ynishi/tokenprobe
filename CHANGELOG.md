# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `measure` under a definition of unit `work` measures by piece of work
  (REQ-28, ADR-119). It refuses a session, bundles the calls into pieces of
  work as `outcomes` does, and judges under bounds `work-1`: at most one
  tenth each of the calls outside any piece of work, the calls with no
  prompt id, the cost in the tie of an estimate and the cost not settled by
  piece of work. A trusted measure gives the yield and the spread on the tie
  of record, the range beside the pieces of work of part yield, and each
  piece of work's figures by tie. The figures are written in
  `checks_by_work` and `measure_by_work`, and `checks` and `measure` are
  null; no version is raised. Under the unit `run` the output is as before.

- A definition whose `estimates` is `excluded` says what it passed over
  (ADR-117): `outcomes` under the unit `work` writes, in `work`,
  `estimates_passed_over` with the commits (linked, and with no link) and
  the calls that a placement of basis `estimate` would have put in another
  piece of work, or in or out of one, and its text says so in one line,
  naming `"estimates": "counted"`, when there is any; the end line of `work
  export` gives the commits. Only the piece of work is compared: a tie or a
  reason that differs alone is not counted. No state, part, tie or share
  moves, and the member is null under `counted`.

- The top of the text of `outcomes` says when a definition that excludes
  estimates passed anything over (ADR-118): right after `estimates: excluded
  (records only)`, one line with no figure names the line of the section of
  work that counts it and `work.estimates_passed_over`. The counts stay where
  they were; the JSON, the section of work, `counted`, the unit `run` and a
  ledger with nothing passed over read as before.

- `measure` says when the events hold no call of the range (ADR-115): the
  reason `paths_disagree` then has `events: "none_received"`, and its text
  says that no call of the range was received as an event (none was listened
  to, or every one was lost), pointing to `reconcile` and to `report` for the
  figures of the transcripts. The kind, its `calls`, `checks`, the bounds and
  the exit code are unchanged, and the measure is still not offered; a range
  the events hold some call of reads as before. No version is raised.

- A commit can be put in a piece of work afterwards (ADR-114). `work place`
  takes a commit by its full hash (`{"commit":"<hash>"}` on a line, or
  `--commit HASH`), only when the repository the evidence is read from
  (`--repository`, the current directory by default) has it when the
  placement is received; otherwise the line is refused as
  `commit_not_in_repository`, or as `repository_unreadable` with git's
  reason. The rest of a placement (its basis and method, writer, key, batch,
  chain and withdraw) is that of a prompt's or a call's. A commit its makers
  put in a piece of work stays there; when its makers put it outside, for any
  reason, or when no counted link places it, the last placement of the commit
  decides, read under the definition's switch of estimates. Under a
  definition of unit `work`, a commit placed with no link is judged by the
  rows and counts in the part of its piece of work, apart from the counts of
  the linked commits. A commit's line in `tokenprobe.works` and `outcomes`
  writes `by` (`makers` or `placement`), `over` (the makers' reason a
  placement decided over), `beside` (`agrees`, `differs` or `broken`, for a
  placement beside a piece of work its makers gave) and the placement it
  writes under `late`; `link` and `run` are null for a commit with no link.
  `commits_by_place` counts the commits a commit's own placement put in no
  work under `placed` (`placed_none` by basis, `placement_broken`), apart
  from those its makers put there under `outside`. At its top, `outcomes`
  writes `judged` (`linked` and `placed`, how many commits were judged of
  each, never added), and beside `states` and `unknown_reasons`, which keep
  the linked commits, `placed_states` and `placed_unknown_reasons` for the
  commits placed with no link; the three placed members are null under the
  unit `run`, where no placement is read. The text writes `commits judged:`
  before the states, and, under the unit `work`, `unknown by reason (placed
  with no link):` after the reasons. A line of
  `work place --stdin` refused as `repository_unreadable` carries git's
  reason in `detail`; the output of one commit placement has `session`
  null. No figure of a call moves: `report --by work`, the unit `run`, `links` and
  `export` read no commit placement.

- An agent marks work inside the prompt it is working in (ADR-112).
  `tokenprobe mcp` is a server of the Model Context Protocol over standard
  input and output with the tools `work_start`, `work_continue`, `work_stop`,
  `work_status` and `work_say`, whose words and checks are those of the
  `work` commands; a mark's scope is its session unless `scope` `worktree` is
  asked. The hook of `PreToolUse` also runs before the three tools that mark
  and `work_say` (`mcp__tokenprobe__<tool>`): it keeps the call's tie with the
  tool `work_mark` (and the worktree of the call's working directory, asked of
  git once) or `work_say`, and, named by the id of the tool call alone, the
  session it was made in, a new kind of the ledger (`work_tool_calls`, with
  `work_tool_call_disputes`). The server takes the id of the tool call from
  the call's `_meta`, reads those records, and writes nothing, with the
  reason, when they are missing, disputed, unreadable or of another tool. A
  mark or a statement a tool makes carries `tool_call` (its id and run) in
  the ledger and in the `--json` output of the `work` commands; one without
  it is a command's. A mark a
  tool makes is in its scope's chain, and also puts in its work, as a whole,
  the prompt its tool call reaches by the route of ADR-109: every call of
  that prompt, those before the mark and those of its subagents included.
  When the stamp and the marks of tools name different work the prompt is
  outside with `marks_disagree` (or `sources_disagree` for a stamp that
  disagrees); when the stamp did not decide, the prompt keeps its reason and
  `report --by work` lists the work the marks named in `findings.held_back`.
  A line writes `work.by` `tool_mark` and the marks that reach its prompt in
  `placed.marks`; a group's `record.by` gains `tool_mark`; each item of
  `findings.disagreements` gains `reason`, and a source `tool_mark` with the
  keys of the marks in `marks`; `findings.tool_marks_unplaced` counts the
  marks whose tool call reached no prompt, per reason, of the whole ledger. A
  tool's mark found under the name another writer's mark took is refused as
  recorded at once, and the agent calls the tool again. `setup --print` adds
  the registration of the server under the name `tokenprobe` and the four
  tools to the matcher of `PreToolUse`.
- What came of a piece of work (ADR-111). A linked commit is placed in the
  piece of work of the tool calls that made it: the claims of its link as
  strong as the link that rest on an entry added in the call's span. A commit
  only printed by a call is not placed by it; a commit is outside any work
  with `linked_by_correction`, `maker_not_in_span`, `makers_disagree` or the
  reason of the one place its makers reached. A definition of format 2
  declares its `unit`, `run` or `work`; format 1 is read as before, with the
  unit `run`. The templates `work-merged-pull-request`, `work-default-branch`
  and `work-tag` are of unit `work`. Under the unit `work`, `outcomes` writes
  `work`: each piece of work's part (`yield`, `loss`, `pending`, `unknown`,
  `mixed`, `no_link`, `not_observed`) with its calls in the ties `record` and
  `estimate`, the calls outside by reason, and the commits by place; each
  commit gets `work` and `counted`. Under `estimates` `excluded` a work
  placement of basis `estimate` decides nothing for a commit, a commit
  sighting or a call of the range: each is read at the last placement of
  another basis in its chain, so a `stated` placement an estimate follows
  still acts, or at the place under them (the stamp and the route); under
  `counted` it acts, and the commit's tie says it is an estimate's. So a
  commit placed in a piece of work is counted, and under `excluded` the calls
  of a piece of work's part can differ from its group of `report --by work`;
  the ties of each piece of work in `work.works` are read as the parts are,
  so its rows add up to each part.
  `outcomes --session` is refused under the unit `work`, with `--rules` and
  `--sorted` too, and the core's reading of the outcomes and of the classed
  outcomes refuses one session under the unit `work` itself. Every document of
  `outcomes` adds `definition.unit`; the lines of `outcomes --sorted` add
  `work_outcome` (`null` under the unit `run`; the part, and in a piece of
  work the `tie` the judgement read, which under `excluded` can differ from
  the line's `work`), and its header `unit` in
  `definition` and the convention of `work_outcome`. A commit made by a call
  whose journal could not be read is claimed from its output alone and is
  outside any work with `maker_not_in_span`; a piece of work that made no
  commit and kept no sighting is `not_observed`, never 0. Under a definition
  of format 1 the output is what it was but for the members added. No `v` is
  raised.
- `tokenprobe work say ID done|dropped` keeps a statement of a piece of work
  (ADR-111), one chain per work: the same word again is already kept, the
  other word is added after it, and work no start or declaration made known is
  refused. `work status` writes the last statement of the work it names
  (`stated`), and its `damaged_files` counts the statement files that could
  not be read after the others. No part and no definition reads a statement.
  The work statement is a new kind of fact of the ledger's format 2.
- `tokenprobe work export [--definition FILE | --template NAME]` writes the
  JSON lines `tokenprobe.works` (version 1): a header with the definition and
  its unit, one line a piece of work (label, whether open, marks, statements,
  the commits placed in it by tie, its part), one line a linked commit (its
  link, its place and tie, the tool calls that made it, whether it counts,
  its state) and an end line with the counts and the files that could not be
  read: `place_damaged_files`, those a place is decided from, as an export
  names them, and `work_damaged_files`, those a piece of work is read from, as
  `work.damaged_files` of `report --by work` names them, with the statement
  files after them. A definition of unit `run` is refused (exit code 2,
  nothing written): a piece of work has a part only under the unit `work`.
  Without a definition the links are read under records only and each part
  and state is `not_judged`. The times, the cost and the count of calls
  of a piece of work are not repeated: the lines of `export --format json` and
  `outcomes --sorted` carry the id of each call's work.
- `tokenprobe work place` puts a prompt or a call in a piece of work
  afterwards, or in none, or withdraws what was put (ADR-110): a work
  placement, a fact received and kept as it is said, named with its basis
  (`estimate`, with the `--method` that made it; `stated`; `test`), its
  writer, an optional batch and an optional key, and the time it was received.
  tokenprobe compares no time: a tool that ties calls to work by their times
  sends what it computed. A placement changes no stamp and no record of the
  route; the placements of a subject are one chain, and the last one holds,
  over the placements of a prompt and over the stamp. One placement is given by
  options; with `--stdin`, one JSON object a line is a batch, checked as a whole
  before any line is written, whose output says what each line came to
  (`kept`, `already`, `refused` with the reason, `not_checked`, `not_written`)
  and whether it was written in all, in none or in part, with exit code 0 only
  for all. The same send again under the same key is already kept, another send
  under that key is refused, and a send that stopped between its key and its
  placement is written again only if no placement of its subject came in
  between (`key_chain_moved`), so a tool run again never overwrites what a
  person stated. Placements that are not one chain stop no command: the calls
  they would place are outside any work under `placement_broken`.
- `tokenprobe work declare <ID> [--label <WORD>]` makes a piece of work known
  without a scope, for placements to name: it opens and closes nothing, gives
  the work its label and lists it among the work with no call; a continue still
  names only work a start made known. `tokenprobe work status` shows the
  label a declaration gave, and its `damaged_files` counts the declaration
  files that could not be read after the mark files. The work placement, the
  key of a work placement and the work declaration are three new kinds of fact
  of the ledger's format 2.
- The line of each call of `tokenprobe export --format json`,
  `tokenprobe classes --sorted` and `tokenprobe outcomes --sorted` says how its
  place was decided: `work` gains `tie` (`record` or `estimate`), `by` (`stamp`
  or `placement`) and, for a placement, `basis`; a call a placement put in no
  work is `placed_none` with its basis, and one whose placements are not one
  chain `placement_broken` with the kind of subject; `placed` gains `late`, the
  placement that holds (its subject, method, writer, batch, key and the time
  it was received) or how its chain is broken, with `base`, the place without
  placements. `place_damaged_files` counts the work placement files that could
  not be read as well. `tokenprobe report --by work`: `work.outside` gains
  `placed_none` and `placement_broken`, each with calls, prompts and runs;
  `work.damaged_files` counts the work placement and work declaration files.
  No `v` is raised.
- A call of a subagent's run is placed in the piece of work of the instruction
  it answers (ADR-109): the prompt of the tool call that started its run, or of
  the main run's tool call that sent it a later instruction, found by ids alone.
  `tokenprobe import` reads from a subagent's transcript the tool call that
  started its run (`toolUseId` and `parentAgentId` of its metadata), the
  instruction each call answers (by the parent links within the file), and the
  line of each call of `Agent` and `SendMessage`; `tokenprobe hook` keeps, before
  a call of Bash, `Agent` or `SendMessage`, the tool call's tie: its run, the
  tool, the addressee of a message and the prompt id its input carries. These
  are eight new kinds of fact of the ledger's format 2: the tool call tie, the
  transcript's tool use, the run start and the call's instruction, each with
  its dispute.
- The line of each call of `tokenprobe export --format json`,
  `tokenprobe classes --sorted` and `tokenprobe outcomes --sorted` writes, after
  `work`, `placed`: the runs its route went up (`start`, with the tool call that
  started the run, or `copied`), where the route ended (`own_prompt`,
  `no_prompt`, `tool_call`, `instruction` or `stopped`), the prompt it reached,
  and the tool call that named that prompt, the tool calls that sent the
  instruction, or where the route stopped. The headers say so in
  `conventions.placed`. `place_damaged_files` counts the files of the new kinds
  that could not be read as well. No `v` is raised.
- `tokenprobe report --by work`: `work.outside` gains `run_reasons` and `runs`,
  the calls of a subagent's run whose route reached no prompt and their runs, for
  each of 18 reasons (`run_start_not_seen`, …, `instruction_opening_not_unique`),
  0 included; with `reasons` they add up to the calls outside any work.
- The ledger's format is documented with the kinds of each format, the order of
  a change (replace the tokenprobe that reads the ledger first, since the first
  fact of format 2 raises the ledger to it; then the hook's settings; then
  import the transcripts again), and the rule that a later format that changes
  the form of a kind comes with a migration script.
- `tokenprobe export --format json`, `tokenprobe classes --sorted` and
  `tokenprobe outcomes --sorted` write, on the line of each call after `prompt`,
  `work`: the part of `report --by work` the call is summed in (`groups` with
  the id of its piece of work, `outside` with the reason its prompt is in none,
  or `no_prompt` with the path that carried no prompt id), so the calls of a
  piece of work are handed over one by one, and the lines of each part add up to
  that part of `report --by work`. The headers say so in `conventions.work`. The
  end lines gain `place_damaged_files`, the prompt and stamp files of the
  ledger that could not be read, whose calls are among the lines, with a
  notice of their own on standard error: the calls of a prompt whose stamp
  file cannot be read are outside any work, and a prompt file that cannot be
  read only turns a prompt with no readable stamp from `stamp_missing` to
  `submission_not_seen`; `damaged_files` is unchanged. The work marks are not
  read for these lines, so marks that cannot be read do not stop them. The
  versions are not raised (both stay 2). `export --format otel-genai` is
  unchanged (ADR-108).
- `tokenprobe label --json`, `tokenprobe measure --json` and
  `tokenprobe outcomes --json` state the form of their times in
  `conventions.time`, the sentence of `export`, the sorted entries, `links` and
  `correct`. Their times are unchanged (RFC 3339 in UTC: `made_at` of a label,
  `judged_at`). The versions are not raised (`label` and `measure` stay 1,
  `outcomes` 2): only a member is added, and a reader that ignores members it
  does not know stays correct. Every JSON document of tokenprobe's own form that
  writes a time now says its form in the document.
- `tokenprobe classes --sorted` and `tokenprobe outcomes --sorted` (with
  `--rules` or `--rules-template`): the sorted entries as JSON Lines, the
  document `tokenprobe.sorted_entries`. One line for each call, with the kind and
  the share it was put under, the kind of its run, the outcome part of its run,
  its tokens and its cost, in RFC 3339 time. The lines add up, place by place,
  to the totals the same command prints. No prompt text and no path is written.
  The lines of `outcomes --sorted` name, in `outcome.links`, the commits counted
  as linked to their run, as `links` names them (`no_link` or `not_observed`
  when the run has none), so that the spending of a commit is taken from them.
  The document is version 2.
- `tokenprobe work start <ID> [--label <WORD>]`, `work continue [<ID>]`,
  `work stop` and `work status`: name a piece of work with an id of your own (an
  issue key, a task name), so that the calls made for it are one unit whatever
  the sessions they were made in. A mark applies to a scope: the worktree of the
  directory the command runs in, which is the default, or one session with
  `--session [<ID>]`. A scope has one piece of work open; a mark that the scope
  cannot take (a stop with nothing open, a continue of work no start declared, a
  start of a known id with another label) is refused with exit code 2 and writes
  nothing.
- `tokenprobe hook`, on `UserPromptSubmit`, also writes the stamp of the prompt:
  the piece of work open when it was submitted, read from the scope of its
  session, from the scope of the worktree of its working directory, and from the
  variable `TOKENPROBE_WORK` of the agent's environment. When they name
  different work the prompt is in none and the disagreement is kept; what could
  not be read is kept as an undecided stamp. A stamp is written once, so a mark
  reaches the prompts submitted after it and no earlier one. For this the hook
  reads the working directory of the input and starts `git` once, to ask for the
  top directory of the worktree; it keeps the SHA-256 of that path as the name
  of the worktree, and no path.
- `tokenprobe report --by work`: the calls bundled by the piece of work their
  prompt was stamped with. Each piece of work with a call is one block with its
  label, its prompts, its sessions and its figures; the calls of prompts in no
  work are one block, with the count of calls and of prompts for each reason
  (`stamped_none`, `sources_disagree`, `stamp_undecided`, `stamp_missing`,
  `submission_not_seen`); the calls that carry no prompt id are a block of their
  own, their work not observed. The prompts whose sources disagree, the work
  open now and the work started with no call are listed; work with no call is
  never a block of cost 0. The three blocks add up to the totals in every
  figure. No call is put in a piece of work by its time. The JSON stays version
  1 and adds `work` after `runs` and `conventions` last, only under this option.
  `outcomes`, `measure`, `links`, `classes` and the sorted entries still bundle
  by run.
- The work mark and the prompt stamp are kinds of the ledger's format 2, as the
  prompt submission is: `work_marks/v1` and `stamps/v1`. The first of any of the
  three written raises the marker to 2.
- `tokenprobe hook` takes the event `UserPromptSubmit`, and keeps one record for
  each prompt submitted: the session id and the prompt id, which name the prompt
  together, and nothing else. The text of the prompt, the working directory and
  the path of the transcript are not kept. An input of that event
  that carries no prompt id is recorded as unreadable input, as any other input
  that cannot be read is, and is counted in `unreadable records`.
- `tokenprobe setup --print` names four events, not three: its entries for
  `PreToolUse`, `PostToolUse` and `PostToolUseFailure` are as they were, and an
  entry for `UserPromptSubmit` is added, with no matcher (the event is of no
  tool). Settings you merged before keep working, and keep no prompt
  submission: merge the new entry to have them. The sentence that opens the
  settings now says what merging them gives: "To let `tokenprobe hook` see the
  commits of Bash calls and keep the ids of each prompt submitted, merge this
  into a Claude Code settings file", where it said only that the hook sees the
  commits of Bash calls.
- `tokenprobe report --by prompt` (`--by run` is the default and is the report
  as before, byte for byte): the calls bundled by the prompt they answered, each
  prompt with its figures and whether its submission was seen, the calls that
  carry no prompt id as one block with the reason they have none, and the
  prompts submitted with no call in the ledger. A prompt that has a call and no
  submission is `not_seen`, which is not saying it did not happen; when the ledger
  holds no readable submission, which prompts had no call is `not_observed`, and
  not an empty list. The prompts and the calls outside add up to the totals in
  every figure. The JSON stays version 1 and adds `prompts` after `runs`, and
  `conventions` (its `time`) last, only under this option; the text replaces the
  run blocks by the prompt section, where the JSON keeps `runs`. Prompt files
  that cannot be read are under `prompts.damaged_files`, and are not counted in
  the `damaged_files` of the heading. The other commands (`outcomes`, `measure`,
  `links`, `classes` and the sorted entries) still bundle by run.
- `tokenprobe-core` (the public API of the library):
  - `domain::prompt`: `PromptRef`, `PromptSubmission` (with `SubmissionField`),
    `Submissions`, `Submitted`, `OutsidePrompt`, `PromptGroup`, `PromptSlot`,
    `SeenWithoutCalls` and `Prompts`, which decides in one place the prompt of
    every call, why a call has none, and which prompts were submitted with no
    call; `Prompts` holds the calls it was made from, and `Prompts::split` sums
    them with `Totals::split_calls` keyed by prompt, so the figures of the
    prompts and of the calls outside add up to the whole.
  - `app::ports::SubmissionStore` (kept submissions: `put_submission` and
    `submissions`), implemented by `FileLedger`, which now implements eight
    ports; `app::ports::hook::SubmissionInput`; `HookPorts::submissions`;
    `HookOutcome::Submitted` and `HookRead::Submitted`.
  - `infra::ledger::Ledger::read_submissions`: the submissions kept and the
    prompt files that could not be read.
  - `infra::wire_names::{submitted, outside_prompt, seen_without_calls}`: the
    words of the axis of prompts.
  - `domain::classed`: `ClassedOutcomes`, the outcomes of a range with the same
    range's calls sorted under rules, and `KindStates` and `UnitKind`, the
    judged commits and the figures of the calls by kind of work.
  - `domain::sorted`: `SortedEntries` and `SortedEntry`, the calls as they were
    sorted, one entry for each call, read from the map the totals are made from.
    `SortedEntries::of_outcomes` gives each entry a `RunOutcome`.
  - `domain::outcome::RunOutcome` and `JudgedRun`: what became of a run, its
    commits and its part read from one value.
  - `domain::link_account::UnlinkedRun`: the place of a run with no counted
    link, `Sighted` (its session has a commit sighting) or `NotObserved`.
    `RunPart` and `OutcomePart` hold it as `Unlinked(UnlinkedRun)`, so the
    account of links and the account of outcomes give one value for one place.
  - `Purpose`, `Truth` and `AxisPlace`: what a call's purpose is, whether a
    condition holds, fails or rests on what no event observed, and the place a
    call has on one axis, with the row that gave it.
  - `LinkAccount::run_part` and `Split::run_part`: the part of one run, read from
    the split itself (none for a run with no call in the range).
  - `KeptSightings::has_session`: whether a commit sighting of a session is kept.
  - `NonEmpty::first`: the first element, which always exists.
  - `domain::measure::unsettled_parts`: the parts whose runs a measure counts
    as not settled (ADR-82), in the order of `OutcomePart::ALL`.
  - `app::kept`: `KeepOutcome<T>` and `Kept`, what keeping a record of a chain
    once came to; `infra::wire_names::kept`, the names `new` and `already`.
  - `infra::wire_names::stop`: the name of where following stopped, the name
    `followed` gives the end and `unknown_reason` gives the reason it makes.
  - `domain::classify::NotAKind`, the places of the axis of kinds that are not a
    kind, with their names (ADR-100), and `KindPlace`; `KindSlot::place`,
    `RunKind::place` and `UnitKind::place`;
    `RunPlace::ALL`.
  - `domain::classed::UnitKind::all`.
  - `domain::link::correction::{Settles, MadeLink, MadeBy, Unmade}` and
    `Settled::settles`: what a commit comes to after the corrections, and what
    made its link (ADR-79); `domain::link::correction::run_words`.
  - `domain::outcome::ConditionKind` and `Condition::kind`;
    `PullRequestState::ALL`; `EvidencePolicy::ALL`.
  - `infra::wire_names::{kind_place, kind_slot, run_kind_of, unit_kind, made_by,
    row_evidence}`.

### Changed

- The opening instruction of a subagent's run whose file holds no copy of the
  starting tool call is a user line, not a compact summary, whose parent links
  pass only attachment lines up to a line with no parent (ADR-113). A run whose
  file begins with attachment lines above its opening instruction was outside
  any work with `instruction_not_reached`, and is placed through its start.
- `place_damaged_files` also counts the work mark files that could not be
  read, since whether a tool made one cannot be read (ADR-112); the marks of
  tools are read each file by itself, so a chain of marks that is not one
  still stops no line.
- `tokenprobe report --by work` writes the calls, figures and findings of each
  piece of work in two ties that are never added into one figure (ADR-110;
  REQ-4, REQ-11): `record`, the calls the stamp and the route put in it, or a
  placement of basis `stated` or `test`, with each of the three apart in `by`;
  and `estimate`, the calls a placement of basis `estimate` put in it. They
  were members of the group itself; no member adds the two. A group's
  `prompts` counts only the prompts its calls' routes reached, and a prompt
  part of whose calls are placed elsewhere is counted in each part, so prompts
  are not added up across parts. In text, a group has a block `by record` and
  a block `by estimate`. The work a declaration made known is listed with the
  work with no call, and its label is the group's label.
- Where a call of a subagent's run is placed on the axis of work (ADR-109): it
  is never placed by the prompt id it carries, which is the last prompt of the
  main session when its line was written. A call after the result of a tool,
  with no new instruction, moves to the work of the prompt of the tool call
  that started its run; a call that answers a later instruction of the main run
  is in the work of the prompt that sent it; a call that answers a message from
  another subagent, or follows a compact summary of its transcript, is outside
  any work (`instruction_from_run`, `instruction_not_reached`); a call whose
  run's start was not read, as every subagent's call of a ledger whose
  transcripts were not imported, is outside any work (`run_start_not_seen`):
  import the transcripts again to place them. A subagent's call with no prompt
  id leaves `no_prompt`, which holds only calls placed as calls of a main run
  (a call of a main run, or a response of a main run copied into a subagent's
  transcript, whose `placed.steps` hold `copied`), and a response of a starting
  run copied into a subagent's transcript is placed as the starting run's call.
- `tokenprobe setup --print`: the matcher of `PreToolUse` is
  `Bash|Agent|SendMessage`, so the hook also runs before the tools that start a
  subagent and send a message to one; it runs no git for them. Its text says so,
  and the order of the change: replace tokenprobe, then the hook's settings,
  then import the transcripts again.
- The format of the ledger rises to 2 when the first prompt submission is kept
  in it (`ledger.json` holds `{"v":2}` from then on). A ledger that no
  submission was written into stays at 1, and every build reads it; a ledger of
  2 is read by this build and by later ones. A build from before this change,
  0.1.0 included, refuses a ledger of 2 as one of a later version, with the
  message that says to use a newer build, and reads none of it, the calls it
  holds included. The format is never lowered, so a ledger a submission was kept
  in stays out of reach of such a build. To keep a ledger readable by 0.1.0, do
  not give it the `UserPromptSubmit` entry of `setup --print`.
- The reason given for a marker (`ledger.json`) that names no format, `{"v":0}`,
  is worded with the word format and says the range this build reads: "format 0
  is not known; this build reads formats 1 to 2", where it said "version 0 is
  not known; this build reads version 1".
- The JSON of `classes` and `outcomes` is version 2, and that of `links` is
  version 5 (the times of `links` changed too, then the words of its parts, then
  the word for whether estimates count: the bullets on `links --json` below say
  how). A call whose purpose no event observed, and a run with no counted link
  in a session the ledger holds no commit sighting of, are put in a place of
  their own, `not_observed`, and are no longer counted as `direct`, `no_link`,
  or `without_link`, the word `links` wrote for `no_link` until version 4.
  `direct` and `no_link` keep their names and mean less than they did, so a
  reader that ignores members it does not know must read them again. The text
  of the three commands says when a place is not observed.
- `tokenprobe export --format json` is version 2 (`v` of its header). The time
  of a call, `occurred_at.value`, is RFC 3339 in UTC
  (`YYYY-MM-DDTHH:MM:SS[.fraction]Z`), the text the sorted entries write for the
  same call, and is no longer the nanoseconds since the Unix epoch in a string.
  Both are strings, so a reader of version 1 reads version 2 without an error
  and gets the wrong time. The header states the form in `conventions.time`.
  A reader of version 1 must:
  - check that `v` is 2;
  - read `occurred_at.value` as an RFC 3339 time, not as an integer;
  - to get the nanoseconds back, parse the text: the seconds since the epoch
    times 10^9, plus the fraction written out to 9 digits. Nothing is lost:
    every nanosecond is in the fraction, which is written only when there is
    one;
  - not order times by comparing their texts: fractions differ in length, so
    `…:00Z` sorts after `…:00.5Z`. Parse them first.

  `tokenprobe export --format otel-genai` is unchanged: its times are still the
  nanoseconds in a string.
- The times of `tokenprobe links --json` changed at its version 3 (it is
  version 5: see the next bullets), and `tokenprobe correct --json` is version 2
  (`v`). The time an unidentified sighting was seen (`seen_at`) and the time a
  correction was made (`made_at`, in `links` and in `correct`) are RFC 3339 in
  UTC (`YYYY-MM-DDTHH:MM:SS[.fraction]Z`), the form of `export` and the sorted
  entries. They are no longer nanoseconds since the Unix epoch in a string. Both
  documents state the form in `conventions.time`. Both forms are strings, so a
  reader of the earlier version reads the new one without an error and gets a
  wrong time. A reader must:
  - check `v` (5 for `links`, 2 for `correct`);
  - read `seen_at` and `made_at` as RFC 3339 times, not as integers;
  - to get the count, take the seconds since the epoch times 10^9 plus the
    fraction written out to 9 digits (nothing is lost);
  - not order times by their text.

  The text of `links` now writes `seen at` of an unidentified sighting as a
  moment, not a count of nanoseconds. The text of `correct` is unchanged.
- `tokenprobe links --json` writes its parts and the part of each run with the
  words `outcomes` and the sorted entries write for the same places (ADR-96; it
  is version 5: see the next bullet): `parts.with_link` is `parts.linked`,
  `parts.without_link` is `parts.no_link`, and the `part` of a run is `linked`
  or `no_link` where it was `with_link` or `without_link`. `not_observed` is
  unchanged. A reader of an earlier version must check that `v` is 5 and read
  the new names: a reader that ignores a member it does not know loses a part,
  and its parts no longer add up to `totals`. With the same `--session` and
  with `--estimates` given exactly when the definition counts estimates, the
  runs in `no_link` and `not_observed` are the runs `outcomes` puts in its
  parts of those names, and the runs in `linked` are those it puts in a state
  or `mixed`. The text of `links` and every other document are unchanged.
- `tokenprobe links --json` is version 5 (`v`). Whether estimates count is
  written `estimates`, as `outcomes`, the sorted entries, `measure` and the
  definition file write it (ADR-99): the member `evidence` is `estimates`, at
  the same place, and its values `records_only` and `with_estimates` are
  `excluded` and `counted`. A reader of an earlier version must check that `v`
  is 5 and read `estimates`: a reader that ignores a member it does not know
  loses the switch. The `evidence` of each link and claim is unchanged, as is
  the text of `links` and every other document.
- Rules file: `not_observed` is a reserved name, as `unclassified`, `mixed` and
  `no_calls` are. A rules file with a kind of that name is refused when it is
  read; give the kind another name.
- `tokenprobe-core` (the public API of the library):
  - `ClassAccount::of` takes `Calls` by value; `ClassAccount` gains `totals()`
    and `calls()`, and `by_kind` and `by_share` gain a `NotObserved` place.
  - `CallTraits::purpose` is a `Purpose`, and `Condition::holds` returns a
    `Truth`.
  - `KindSlot` and `ShareSlot` gain a `NotObserved` variant, so an exhaustive
    `match` needs a new arm.
  - `RunPart::WithoutLink` is `RunPart::Unlinked(UnlinkedRun::Sighted)`, and
    `OutcomePart::NoLink` is `OutcomePart::Unlinked(UnlinkedRun::Sighted)`. Both
    gain the place `Unlinked(UnlinkedRun::NotObserved)`, so an exhaustive
    `match` needs a new arm.
  - `infra::wire_names::unlinked_run` is added: the one name of the place of a
    run with no counted link, written by `run_part`, `outcome_part` and
    `run_links`. `run_part` writes `linked` for `RunPart::WithLink` and
    `no_link` for `RunPart::Unlinked(UnlinkedRun::Sighted)` (ADR-96).
  - `ReadClasses::calls` is `ReadClasses::account().calls()`.
    `ReadClassedOutcomes::{classes, calls, states}` are replaced by `classed()`,
    which gives a `ClassedOutcomes`.
  - `KindStates::of` is `pub(crate)`, and `KindStates` and `UnitKind` move to
    `domain::classed`.
  - `OutcomeAccount::part_of` returns an `Option`: none for a run with no call
    in the range, which it no longer reads as
    `OutcomePart::Unlinked(UnlinkedRun::Sighted)`.
  - `app::label::label`, `app::correction::correct`,
    `infra::ledger::Ledger::label` and `Ledger::correct` return
    `app::kept::KeepOutcome<KeptLabel>` and `KeepOutcome<KeptCorrection>`: the
    record kept, and whether it was kept new or already kept (`Kept`). The
    output of `tokenprobe label` and `tokenprobe correct` does not change, and
    no version is raised.
  - `domain::link::replacement::Followed` has two variants: `Stands`, and
    `Stopped { stop, through }` for following that stopped short of a commit
    that stands. Where and why it stopped is the new `Stop`: `Forked { at,
    first, rest }`, `Uncounted { at, next }` or `Returns { at }`, with
    `Stop::at`. A `match` on `Followed::Forked`, `Uncounted` or `Returns`
    becomes a match on `Followed::Stopped { stop: Stop::… , .. }`.
  - `domain::outcome::NotFollowed` is removed: `Basis::NotFollowed` holds the
    `Stop`, with what it carries in `Followed` (the afters of a fork, the
    replacement not counted).
  - The comparison of facts, marks and sightings is one generic type,
    `domain::compare::Comparison<F>`, in place of `observation::Comparison`,
    `link::sighting::MarkComparison` and `SightingComparison`; its `Differs`
    holds a `Differences<F>`, read with `as_slice()`. `MarkOutcome` and
    `SightingOutcome` hold `Receipt(Receipt<F>)` in place of `Stored`, `Same`
    and `Differs`, and the receipt is `Receipt::Stored` or
    `Receipt::Found(Comparison<F>)` (ADR-97). Nothing a command writes
    changes.
  - `domain::call::Presence` is `domain::call::ObservedBy`, and
    `Call::presence()` is `Call::observed_by()`. The member `presence` the
    documents write is unchanged.
  - `Purpose::Stated` holds a `&KindLabel`, and `ConditionParts::purpose` is an
    `Option<KindLabel>`.
  - `LabelRefused`, `ClassRulesError::DuplicateKind` and
    `ClassRulesError::UnlistedKind` hold a `SessionId`, `LabelText` or
    `KindName` where they held a `String`. Their messages are unchanged.
  - `ClassRules::new` refuses a kind named `unclassified`, `not_observed`,
    `mixed` or `no_calls` (`ClassRulesError::ReservedKind`, ADR-100), as the
    rules file always did. `ClassRulesError` is not `#[non_exhaustive]`, so an
    exhaustive `match` on it needs a new arm.
  - `domain::link::correction::Decision::Confirmed` holds the rule's `Link`, in
    `link`, where it held a `Judgement`, in `judgement`: a correction checks
    only a link. A `match` on `Decision::Confirmed { judgement, .. }` becomes
    one on `Decision::Confirmed { link, .. }`.
  - `infra::wire_names::UNCLASSIFIED` and `NOT_OBSERVED` are the names of
    `domain::classify::NotAKind` (same bytes).
  - `infra::wire_names::condition_kind` reads `Condition::kind`.
  - `HookPorts` has a field `submissions`, so a `HookPorts { .. }` written out
    needs it; `HookOutcome` and `HookRead` have a variant `Submitted`, so an
    exhaustive `match` on either needs a new arm.
  - The format of a ledger `FileLedger` opens may now be 2: it raises the
    marker under a lock when it keeps the first submission, and a build that
    knows only 1 refuses such a ledger with `StoreError::NewerLedger`.

### Removed

- `tokenprobe-core`: `app::label::LabelOutcome` and
  `app::correction::CorrectOutcome`, replaced by `app::kept::KeepOutcome`.
- `tokenprobe-core`: `infra::wire_names::evidence_policy` (`estimates_switch`
  names the switch everywhere); `infra::wire_names::MADE_BY_SIGHTINGS` and
  `MADE_BY_CORRECTION` (`made_by` names what made a link);
  `infra::wire_names::MIXED` and `NO_CALLS` (`NotAKind::name`).

### Fixed

- The text of `tokenprobe measure` names every part whose cost it counts as not
  settled: unknown, mixed, no link and not observed. It named three and left
  out not observed, whose cost was in the figure. The list is now made from the
  same set the figure sums, so the two cannot differ. The JSON and the figures
  are unchanged.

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
