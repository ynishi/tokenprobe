//! Trace what agent work cost to what it produced, with every number carrying its evidence
//!
//! The umbrella crate: the one name users depend on, and the
//! `tokenprobe` command (`src/main.rs`, behind the default `cli`
//! feature). The code lives in `tokenprobe-core`; this crate re-exports
//! it. A library user writes `default-features = false` to leave out what only
//! the command needs. Its doc is the front page of the project's
//! documentation.
//!
//! tokenprobe keeps a ledger of what coding agents spent: every model call, with
//! the prompt, the run and the session it belongs to, and the things the work
//! left behind. It links the two by records taken while the work happens, not
//! by guesses made afterwards, and marks a guess as one where it has to make
//! it. What counts as an outcome is a definition the user writes; tokenprobe
//! applies it to the facts and reports each figure together with what it rests
//! on.
//!
//! # Specification
//!
//! What the project must do, what was decided and the words it gives a meaning
//! of its own are documents under `books/` (requirements, decisions and the
//! glossary), declared in `.whyshelf/books.toml`. This documentation describes
//! the code; it does not restate them.
//!
//! # Layers
//!
//! ```text
//! tokenprobe (lib, and the command with `cli`) ──> tokenprobe-core
//!
//! tokenprobe-core:   infra ──> app ──> domain
//! ```
//!
//! `domain` holds the ledger's types and the rules over them, `app` the use
//! cases and the ports they need, `infra` the ledger's file store, which keeps
//! the observations as files in one local directory
//! (`infra::fact_store::files`), with the id source and the
//! clock it needs (`infra::ledger::open` opens it), and the adapter that reads
//! Claude Code's session records into it (`infra::claude_code`, used through
//! `infra::ledger::Ledger::import_transcripts`), and the events it exports
//! (`infra::claude_code::decode`, used through
//! `infra::ledger::Ledger::receive_events`), and the input of its hooks
//! (`infra::claude_code::read_hook`, used through
//! `infra::ledger::Ledger::hook`) and the settings that name them
//! (`infra::claude_code::hook_settings`), and the repository a hook runs in,
//! read with git (`infra::git::GitRepositories`), and the price table a user writes
//! (`infra::prices::read`, which makes the table the domain prices calls with,
//! and `infra::rfc3339`, the one place a date or a time is read from text), and
//! the outcome definition a user writes, with the templates tokenprobe ships
//! (`infra::definition`), and the evidence of an outcome that GitHub holds, read
//! through `gh` when the user turns it on (`infra::github`), and the rules of
//! classification a user writes, with their template (`infra::classes`), and
//! the translation of calls into the spans of the OpenTelemetry GenAI
//! conventions (`infra::otel_genai::export`), with the names under which the
//! core's kinds are written to the outside (`infra::wire_names`).
//!
//! # Command line
//!
//! ```text
//! tokenprobe [--ledger <DIR>] [--json] <COMMAND>
//! ```
//!
//! `--ledger` and `--json` apply to every command and may be given before or
//! after the command's name (`setup` has no ledger and ignores `--ledger`;
//! `export` is always JSON and ignores `--json`, as do `classes --sorted` and
//! `outcomes --sorted`, which write the lines of calls; `hook` prints nothing and
//! ignores `--json`; `outcomes --template <NAME> --print` and `classes --template
//! <NAME> --print` open no ledger, ignore `--ledger`, `--json` and the values
//! of the other options (the parser still checks them), and print the
//! template's JSON; the settings that `setup` shows put
//! `--ledger` after `hook`, see its section). The parser's definition (`src/cli/args.rs`) is
//! the description of the arguments, and `tokenprobe --help` prints it; this
//! section adds what the help cannot say.
//!
//! ## Where the ledger lives
//!
//! The ledger is one directory. Its location is decided in this order, and the
//! first rule that applies wins:
//!
//! 1. `--ledger <DIR>`.
//! 2. The environment variable `TOKENPROBE_LEDGER`, when it is set and not
//!    empty.
//! 3. The default of the platform: on Windows `%APPDATA%\tokenprobe\ledger`; on
//!    macOS `$HOME/Library/Application Support/tokenprobe/ledger`; on every
//!    other platform `$XDG_DATA_HOME/tokenprobe/ledger` when that variable is
//!    set, not empty and absolute, else `$HOME/.local/share/tokenprobe/ledger`.
//!    `APPDATA` and `HOME` are used only when they are set, not empty and
//!    absolute.
//!
//! A variable that is set and empty counts as not set. A relative `--ledger`
//! or `TOKENPROBE_LEDGER` is used as given, relative to the directory the
//! command runs in; a relative variable of the default is treated as not set.
//! When no rule gives a location the command stops and says to pass
//! `--ledger`; it never falls back to a relative or a temporary directory. A
//! location that is not valid Unicode is refused before anything is opened,
//! whichever rule gave it. Every command that uses a ledger, `hook` apart, which
//! prints nothing, says where it is and which rule decided it (`argument`,
//! `environment` or `default`). A hook runs in the directory the agent works in, so
//! a relative path given to it is relative to that one: give `hook` an absolute
//! path.
//!
//! A ledger is a directory with the marker `ledger.json` in it, `{"v":1}`, or
//! `{"v":2}` once a fact of format 2 has been kept, which a command
//! that writes (`import`, `listen`, `hook`, `correct`, `label`) writes when it
//! makes the ledger. The marker is raised to 2 by the first write of a fact of a
//! later format, under a lock, and is never lowered: a ledger that no such fact
//! was written into stays 1, and every build reads it, while a build that knows
//! only format 1 refuses a ledger of 2.
//!
//! | format | kinds of fact |
//! |--------|---------------|
//! | 1 | the observations and those that differed from them, the unreadable inputs, the head marks, the commit sightings, the corrections and the labels |
//! | 2 | the prompt submission, the prompt stamp and the work mark (ADR-101, ADR-106); the tool call tie and its dispute, the transcript's tool use and its dispute, the run start and its dispute, and the call's instruction and its dispute (ADR-109); the work placement, the key of a work placement and the work declaration (ADR-110); the work statement (ADR-111) |
//!
//! The first fact of format 2 raises the ledger to format 2, and a build that
//! knows only format 1 refuses to read the ledger from then on. A change of
//! format is made in this order:
//!
//! 1. Replace every tokenprobe that reads the ledger with this build.
//! 2. Change the hook's settings (see `setup --print`).
//! 3. Import the transcripts of the earlier records again: the new facts are
//!    added, and a call already there is counted as the same.
//!
//! No file of the ledger is rewritten by a raise, so this one needs no
//! migration script. A later format that changes the form of a kind already
//! there comes with a migration script.
//!
//! `import`, `listen` and `hook` create the
//! directory when it does not exist, and `correct`, `label` and the marks,
//! declarations and placements of `work` need a ledger that is already there. A command that only reads (`report`, `reconcile`,
//! `links`, `outcomes`, `measure`, `classes`, `export`) lays nothing out and
//! makes nothing: it refuses a directory that is not a ledger, one line that
//! names the directory and says it is not a ledger, with exit code 2, and the
//! directory is left as it was. A directory that does not exist is not a
//! ledger, and neither is one that holds nothing: the first `import` makes it
//! one. A ledger made by a later version than the program, which has a marker
//! with a version this program does not know, is refused too, and the message
//! says to use a newer build, rather than read as if it were this layout.
//!
//! Every file the user names (`--prices`, `--definition`, `--rules`) is read
//! before the ledger is opened, by every command, so that a file that is wrong
//! is refused first and touches no ledger. A usage error (a choice of
//! `--definition` and `--template` that is neither or both) is the parser's, and
//! comes before anything is read.
//!
//! ## Damaged files
//!
//! A file of the ledger that cannot be read back (cut short, or not what it
//! should be) is not an error of the command that reads it, and is not skipped
//! quietly: it costs the fact it held, and every command that reads facts shows
//! how many such files it met, beside its figures and next to the count of
//! unreadable inputs (ADR-85). In text it is one line, `damaged files: N`,
//! followed by one line for each file, indented, with its path relative to the
//! ledger and the reason; in JSON it is one member of the same shape in every
//! document that has it:
//!
//! ```text
//! "damaged_files":{"count":1,"files":[{"path":"facts/v1/event/ab/….json","reason":"…"}]}
//! ```
//!
//! `count` is the number of files and `files` lists each by `path` (relative to
//! the ledger directory) and `reason` (what could not be done with it, as text
//! for a person). An entry the layout does not allow (a stray file that is not
//! a fact) is not a damaged file but an error that names it, and files the
//! operating system leaves in a directory (`.DS_Store`, `._*`, `Thumbs.db`) are
//! passed over. `report`, `reconcile`, `links`, `outcomes`, `measure`,
//! `classes` have the member, `export` has it in its end line (and tells the
//! count on standard error too), and `import` and the commands that write one
//! record have none.
//!
//! ## `import <PATH>`
//!
//! Reads the session transcripts of Claude Code at `PATH` (one `.jsonl` file,
//! or a directory searched for them, subagents' files included) into the
//! ledger. Claude Code writes its session records under `$HOME/.claude/projects/`,
//! one directory for each project, named after the project's absolute path with
//! every character other than a letter or a digit written as `-`; `PATH` may be
//! such a directory or one
//! `.jsonl` file of it. A call already in the ledger is kept once, so importing the same
//! transcripts again stores nothing new; a call that arrives with different
//! values than the one stored is set apart and counted as `differing`, and the
//! one received first is used (see [`infra::claude_code`]).
//!
//! ```text
//! $ tokenprobe --ledger ledger import sessions/my-project
//! ledger: ledger (from argument)
//! stored: 4
//! already there: 0
//! differing: 0
//! unreadable inputs met: 0
//! unreadable records in the ledger: 0
//! last lines without a line break, left for a later import: 0
//! files gone before they were read: 0
//! facts without a prompt id: 0
//! lines not about a call: 3 of other kinds, 0 without a call key, 0 error responses, 0 repeated
//! ```
//!
//! With `--json` the output is one document, `ImportOutput` in
//! `src/cli/output.rs`:
//!
//! ```text
//! {"v":1,"ledger":{"path":"ledger","from":"argument"},
//!  "stored":4,"already_there":0,"differing":0,
//!  "unreadable":0,"unreadable_records":0,
//!  "incomplete_lines":0,"files_gone":0,"facts_without_prompt":0,
//!  "lines_not_about_a_call":{"other_kinds":3,"without_call_key":0,"error_responses":0,"repeated":0}}
//! ```
//!
//! | member | meaning |
//! |--------|---------|
//! | `v` | the version of the document, 1 (see Compatibility) |
//! | `ledger` | where the ledger is (`path`) and which rule decided it (`from`) |
//! | `stored` | calls read in this import that were new |
//! | `already_there` | calls read in this import that the ledger already held, the same, and differences received again that the ledger had set apart before |
//! | `differing` | calls read in this import that differ from the one stored, and were set apart now |
//! | `unreadable` | inputs met in this import that could not be read, a repeated input counted each time |
//! | `unreadable_records` | records of unreadable input the ledger holds now, one per distinct input |
//! | `incomplete_lines` | transcript files whose last line has no line break after it: the line may be a piece of a line still being written, so it is skipped and read whole by a later import; it is not an unreadable input (ADR-84) |
//! | `files_gone` | transcript files that were listed and were gone when they were read (a session removed while the import ran); they are counted apart, and are not unreadable inputs (ADR-84) |
//! | `facts_without_prompt` | facts read by this import, repeats of stored ones included, whose prompt id could not be found; not the same number as the `without_prompt` of the report, which counts calls |
//! | `lines_not_about_a_call` | lines that yielded no call: `other_kinds` (a user line, say), `without_call_key` (a response with no request id or no usage), `error_responses` (a response line the source states answers a request that failed and used no tokens) and `repeated` (a response line that repeats an earlier one) |
//!
//! ## `report [--session <ID>] [--prices <FILE>] [--by run|prompt|work]`
//!
//! Reports what the ledger holds, for every session or for the one given. The
//! report puts every figure beside what it rests on: how many calls were
//! added into it and how many were left out because the record does not carry
//! the value (a call without a value is never added as zero). With `--session`
//! only the calls of that session are in the report: the calls are put together
//! from the whole ledger first, and a call is in the range of the session it
//! has, which is the session its event names when it has an event (ADR-57), and
//! not of every session an observation of it names. So the same call, with the
//! same marks, is in the whole report and in the report of its session, and in
//! no other. A call whose event and whose record name different sessions, and
//! which is not a copy, is in the range of the event's session only, with a
//! `fields_differ` finding. For a call with an event, a response copied into
//! several sessions is read the same whatever order the records were imported
//! in (see Limitations for what the order still decides). An id the ledger holds
//! no call of gives a report of 0 calls, and an id the ledger refuses (see
//! [`domain::ids::SessionId`]) is an error. With `--prices` the report also
//! computes a cost from a price table you wrote (see "With a price table"
//! below); without it the output is as described here and no cost is computed.
//! `--by run` is the default and is the report described here; `--by prompt`
//! adds the figures of each prompt (see "By prompt" below), and `--by work`
//! those of each piece of work (see "By work").
//!
//! ```text
//! $ tokenprobe --ledger ledger report
//! ledger: ledger (from argument)
//! session: all
//! calls: 4
//! tokens input: 1111
//! tokens output: 2222
//! tokens cache read: 3333
//! tokens cache write: 4444
//! tokens total: 11110 (4 calls counted, 0 not counted)
//! cache write split: 5 minutes 1667, 1 hour 2777 (4 calls counted, 0 not counted)
//! reported cost: none counted (0 calls counted, 4 not counted)
//! computed cost: not computed (no price table)
//! notice: Neither the reported cost nor a computed cost is a bill.
//! findings: no findings
//! calls without a prompt id: 0
//! unreadable records: 0
//! damaged files: 0
//! run: main (session e1000000-0000-4000-8000-000000000000)
//!   calls: 1
//!   tokens input: 1
//!   tokens output: 2
//!   tokens cache read: 3
//!   tokens cache write: 4
//!   tokens total: 10 (1 call counted, 0 not counted)
//!   cache write split: 5 minutes 2, 1 hour 2 (1 call counted, 0 not counted)
//!   reported cost: none counted (0 calls counted, 1 not counted)
//! run: agent a0123456789abcdef, started by main (session e1000000-0000-4000-8000-000000000000)
//!   …
//! ```
//!
//! A figure that counted no call is one line, `none counted`, and its `value`
//! in the JSON output is `null`; it is never shown as zero. The findings of a
//! run are printed under it when any is not zero. Each block is one
//! [`domain::observation::Run`], and its first line names the session and the
//! run in it.
//!
//! With `--json` the output is one document, `ReportOutput` in
//! `src/cli/output.rs`; `<figures>` stands for the three members `tokens`,
//! `cache_write_split` and `reported_cost`, and `<findings>` for the counts
//! of `findings`:
//!
//! ```text
//! {"v":1,"ledger":{"path":"ledger","from":"argument"},"session":null,
//!  "calls":4,
//!  "totals":{<figures>},
//!  "runs":[{"session":"e1000000-0000-4000-8000-000000000000","run":{"kind":"main"},"calls":1,<figures>,"findings":{<findings>}},
//!          {"session":"e1000000-0000-4000-8000-000000000000","run":{"kind":"agent","id":"…","parent":{"kind":"main"}},"calls":2,<figures>,"findings":{<findings>}}],
//!  "findings":{"tokens_differ":0,"split_differs":0,"several_transcript_observations":0,
//!              "fields_differ":0,"split_mismatch":0,"differing_received":0,"copied":0},
//!  "without_prompt":0,"unreadable_records":0,"damaged_files":{"count":0,"files":[]},
//!  "cost":{"computed":{"state":"not_computed","reason":"no price table"},
//!          "notice":"Neither the reported cost nor a computed cost is a bill."}}
//!
//! <figures> =
//!  "tokens":{"value":{"input":0,"output":0,"cache_read":0,"cache_write":0,"total":0},"counted":0,"absent":0},
//!  "cache_write_split":{"value":{"five_minutes":0,"one_hour":0},"counted":0,"absent":0},
//!  "reported_cost":{"value":{"currency":"usd","amount":"0"},"counted":0,"absent":0}
//! ```
//!
//! | member | meaning |
//! |--------|---------|
//! | `v` | the version of the document, 1 (see Compatibility) |
//! | `ledger` | where the ledger is (`path`) and which rule decided it (`from`) |
//! | `session` | the session asked for, or `null` for all |
//! | `calls` | the calls in the report |
//! | `totals` | the figures over every call in the report |
//! | `runs` | one entry per run that has a call, in the order of the core's per-run map (by session id, as text, then by place): the `session` the run belongs to, the run's place in it (`run`: `kind` `main`, or `agent` with its `id` and its `parent`, which is `main` or an agent), `calls` that ran in exactly that run, its figures and its `findings`; the runs' figures add up to `totals`. An entry of `runs` is named by its `session` and its `run` together; `run` alone repeats across sessions, since every session has a main run, and is not a key |
//! | `tokens`, `cache_write_split`, `reported_cost` | a `value` (the sum over the calls counted, `null` when `counted` is 0), `counted` (calls added into it) and `absent` (calls whose value is absent, not added); the split is a figure of its own and is not folded into `tokens`; `amount` is a decimal string exactly as summed, never a float |
//! | `findings` | how many calls carry each kind of finding; a finding marks a figure and never removes one |
//! | `without_prompt` | calls whose prompt id is absent |
//! | `unreadable_records` | records of unreadable input the ledger holds (for the whole ledger, whatever the session) |
//! | `damaged_files` | the files of the ledger that could not be read, `count` and `files` of `path` and `reason` (see "Damaged files"); the facts they held are not in the report |
//! | `cost` | `computed` says whether a cost was computed (`state`: `not_computed`, and then `reason` says why, or `computed`, and then there is no `reason`), and `notice` is the sentence every report carries |
//!
//! Counts are JSON integers. On a report of an empty ledger `calls` is 0 and
//! `runs` is empty.
//!
//! ### With a price table
//!
//! `--prices <FILE>` names a price table (see "The price table file" below) and
//! makes the report compute a cost from it, for every call, with the totals of
//! the whole report and of each run. (`export` takes the same option and prices
//! the same way, call by call.) One run of the command uses one table. The
//! computed cost is an estimate worked out from prices you wrote; it is kept
//! apart from the reported cost and never added to it, and neither is a bill.
//!
//! A call is priced at the entry of its model whose period holds the time of the
//! call (the period includes its first moment and not its last), with each kind
//! of token at its price. Cache writes are priced by lifetime (5 minutes and 1
//! hour) when the call has cache writes and the entry prices the two lifetimes
//! differently; when the two prices are equal, the split does not matter. A
//! call that cannot be priced is counted as not counted, never as 0, and is
//! counted under the first reason that applies, in this order:
//!
//! | `unpriced` member | the call is not priced because |
//! |-------------------|--------------------------------|
//! | `tokens_absent` | its tokens are absent (as in the `tokens` figure) |
//! | `time_absent` | the time it happened is absent |
//! | `model_not_in_table` | the table has no entry for its model; a model matches when its name equals the entry's, exactly |
//! | `not_in_effect` | the table has entries for its model, and no period holds its time |
//! | `split_absent` | its cache writes have to be priced by lifetime and the split is absent |
//! | `split_mismatch` | its cache writes have to be priced by lifetime and the split does not add up to them (it carries the `split_mismatch` finding) |
//!
//! A computed cost is exact: prices are decimals, never floats, and nothing is
//! rounded, in the text as well. A call of which the two paths give different
//! tokens is priced from the event's tokens, as the other figures are, and keeps
//! its finding. With `--prices` a report adds a `computed_cost` to `totals` and
//! to each entry of `runs`, after the three figures and, in a run, before its
//! `findings`:
//!
//! ```text
//! "totals":{<figures>,"computed_cost":<computed>},
//! "runs":[{"session":…,"run":…,"calls":1,<figures>,"computed_cost":<computed>,"findings":{<findings>}}, …],
//! …
//! "cost":{"computed":{"state":"computed"},
//!         "notice":"Neither the reported cost nor a computed cost is a bill."}
//!
//! <computed> =
//!  {"table":{"version":"example-2026-12","date":"2026-12-01","currency":"usd","sha256":"<64 hex digits>"},
//!   "value":{"currency":"usd","amount":"0.0521925"},"counted":4,"absent":0,
//!   "unpriced":{"tokens_absent":0,"time_absent":0,"model_not_in_table":0,
//!               "not_in_effect":0,"split_absent":0,"split_mismatch":0}}
//! ```
//!
//! | member | meaning |
//! |--------|---------|
//! | `computed_cost` | the computed cost of the scope, in `totals` and in each entry of `runs`; it is not written when no table was given, and the output is then what it is without the option |
//! | `table` | the table the cost was computed from, in each `computed_cost` and not only once: its `version` and `date` as the file gives them, its `currency` and the `sha256` of the file's bytes, which tells two files with one version apart |
//! | `value` | the sum of the costs of the calls that were priced, in the table's currency, as a decimal string; `null` when no call was priced |
//! | `counted`, `absent` | calls priced, and calls left out; they add up to the calls of the scope |
//! | `unpriced` | how many calls were left out for each reason above; they add up to `absent` |
//!
//! The computed costs of the runs add up to that of the whole report: `value`,
//! `counted`, `absent` and each reason. In the text the cost of the report is
//! the line `computed cost:` after the reported cost, the table is named once in
//! the line `price table:` after it, and each run has a `computed cost:` line
//! after its reported cost:
//!
//! ```text
//! $ tokenprobe --ledger ledger report --prices prices.json
//! …
//! reported cost: none counted (0 calls counted, 4 not counted)
//! computed cost: 0.0521925 usd (4 calls counted, 0 not counted)
//! price table: example-2026-12 of 2026-12-01, usd, sha256 <64 hex digits>
//! notice: Neither the reported cost nor a computed cost is a bill.
//! …
//! run: main (session e1000000-0000-4000-8000-000000000000)
//!   …
//!   reported cost: none counted (0 calls counted, 1 not counted)
//!   computed cost: 0.0000225 usd (1 call counted, 0 not counted)
//! …
//! computed cost: none counted (0 calls counted, 2 not counted: model not in table 2)
//! ```
//!
//! The last line shows a scope where no call could be priced: a reason is listed
//! only when some call has it. A table that cannot be used (it cannot be read,
//! or is not valid) is an error, exit code 2, and nothing is computed from part
//! of it.
//!
//! ### By prompt
//!
//! `--by prompt` bundles the calls of the range by the prompt they answered
//! (REQ-40, ADR-101): a prompt is named by its session and its prompt id
//! together (TERM-2). The heading of the report is the same as without the
//! option, line for line, and so is `totals`; what the option adds is the
//! prompt section. The calls are put into prompts by the core and not by this
//! command: a call is in the prompt its session and its prompt id name, and a
//! call that has no prompt id is outside every prompt, whatever its time, its
//! run or the calls beside it. A sub-agent's call is in the prompt of the
//! session whose prompt it carries, as the call of the main run is.
//!
//! ```text
//! $ tokenprobe --ledger ledger report --by prompt
//! ledger: ledger (from argument)
//! session: all
//! calls: 7
//! …
//! damaged files: 0
//! prompt submissions: 2 in range; damaged prompt files: 0, of the whole ledger
//! by prompt: 2 prompts with calls
//! prompt c7000000-0000-4000-8000-0000000000b1 (session c7000000-0000-4000-8000-000000000000)  submission: seen  first call: 2026-12-02T04:00:01Z
//!   calls: 2
//!   tokens input: 11
//!   …
//! prompt c7000000-0000-4000-8000-0000000000b2 (session c7000000-0000-4000-8000-000000000000)  submission: seen  first call: 2026-12-02T04:01:01Z
//!   calls: 2
//!   …
//! outside any prompt: event_carried_none 1, transcript_carried_none 1, event_carried_none_transcript_not_read 1
//!   calls: 3
//!   …
//! submitted with no call in the ledger: observed, 0 of the submissions seen (damaged prompt files: 0)
//! ```
//!
//! With `--by prompt` the JSON keeps the member `runs`, while the text replaces
//! the run blocks by the prompt section. The JSON adds the member `prompts`
//! after `runs`, and the member `conventions` last, and its `v` stays 1 (see
//! Compatibility); a report without the option writes neither. `<figures>`
//! and `<findings>` are those of the table above (with `--prices`, the
//! `computed_cost` too, before the `findings`):
//!
//! ```text
//! "prompts":{"submissions":{"in_range":2},
//!            "damaged_files":{"count":0,"files":[]},
//!            "groups":[{"session":"c7000000-0000-4000-8000-000000000000","prompt":"c7000000-0000-4000-8000-0000000000b1",
//!                       "submission":"seen","first_call_at":"2026-12-02T04:00:01Z",
//!                       "calls":2,<figures>,"findings":{<findings>}}, …],
//!            "outside":{"reasons":{"event_carried_none":1,"transcript_carried_none":1,
//!                                  "event_carried_none_transcript_not_read":1},
//!                       "calls":3,<figures>,"findings":{<findings>}},
//!            "seen_without_calls":{"state":"observed","damaged_files":0,"prompts":[]}},
//! "conventions":{"time":"…"}
//! ```
//!
//! | member | meaning |
//! |--------|---------|
//! | `prompts.submissions.in_range` | the readable prompt submissions the ledger holds for the range: those of the session asked for, or all of them |
//! | `prompts.damaged_files` | the prompt files of the whole ledger that could not be read, `count` and `files` of `path` and `reason`, whatever the session; they are not added to the `damaged_files` of the heading (the member `damaged_files` of the document), which counts the other files of the ledger as before, and a prompt in such a file is neither seen nor listed |
//! | `prompts.groups` | each prompt that has a call in the range, ordered by `session`, as text, then by `first_call_at` (a prompt with no call that carries a time last), then by `prompt`, as text; the time orders and places no call. An entry has the `session` and `prompt` that name it, `submission` (`seen`, or `not_seen` when the ledger holds no submission of it: not seen is not saying that it did not happen), `first_call_at` (the time of its earliest call, RFC 3339 in UTC, `null` when no call of it carries a time), `calls`, its figures and its `findings` |
//! | `prompts.outside` | the calls that carry no prompt id, with one set of figures for all of them. `reasons` has a member for each reason, `0` included, and they add up to `calls`: `event_carried_none` (the call was seen by the event only, and the event carried no prompt id), `transcript_carried_none` (seen by the record only, and the record carried none) and `event_carried_none_transcript_not_read` (seen by both, the event carried none, and the record's is not read, so it is outside even when the record has one) |
//! | `prompts.seen_without_calls` | the prompts submitted that no call of the range answered. `state` is `observed` when the ledger holds a readable submission for the range, and then `prompts` lists them (`session` and `prompt`) and `damaged_files` is the count of prompt files that could not be read, so the list may lack a prompt that was in one; `state` is `not_observed` when it holds none, and then `prompts` is `null`: no list is not an empty list, and the report does not say that no prompt lacked a call. A ledger no prompt submission was written into (a format 1 ledger) is that case |
//! | `conventions.time` | the form of every moment of the document (`first_call_at`), the sentence the `conventions` of `export` and `outcomes` write |
//!
//! The groups and the calls outside add up to the report in every figure,
//! `computed_cost` included: the `calls` of the groups and of `outside` add up
//! to `calls`, and each figure of them to that of `totals` (an absent value and
//! a call not priced counted with it). A call is in one prompt only: a response
//! copied into several sessions is one call, in the range of the session its
//! event names, and so in one prompt. With `--session` only the submissions of
//! that session are read.
//!
//! A prompt submission is told by the hook only for an input of `UserPromptSubmit`
//! that carries its session id and a prompt id; one that carries no prompt id is
//! a record of unreadable input, counted in `unreadable_records` as every other
//! one, and its prompt is not seen. The ids of the hook and of the record were
//! found to name the same prompt only in the conditions they were measured in
//! (see Limitations).
//!
//! ### By work
//!
//! `--by work` bundles the calls of the range by the piece of work their prompt
//! was in (REQ-40, ADR-106, ADR-109, ADR-110): the work you name with `work` (see below),
//! or with the variable `TOKENPROBE_WORK`. The heading is the same as without
//! the option, and what the option adds is the work section. A call reaches its
//! work by ids alone. A call of the main run: its session and its prompt id name
//! the stamp the hook wrote when the prompt was submitted, and the stamp names
//! the work. A call of a subagent's run: the instruction it answers, read from
//! its transcript, leads to a prompt of the main run. The run's opening
//! instruction (told by ids and shape: in a file holding a copy of the starting
//! tool call, the line of that tool call's result; in another, a user line, not a
//! compact summary, whose parent links pass only attachment lines up to a line
//! with no parent, ADR-113)
//! leads, through the run's start in its transcript's metadata, to
//! the tool call that started the run, and that tool call's records name its
//! prompt; a later instruction the main run sent carries the prompt it was sent
//! in, confirmed by the main run's tool call that sent it. A nested run follows
//! the same steps to the main run. The prompt id a subagent's call carries is
//! never used for its place: it is the last prompt of the main session when the
//! line was written, not the one that instructed the run. No time is compared,
//! so a call is never put in a piece of work because of when it happened, and a
//! mark of the `work` command never reaches a prompt submitted before it. The
//! route of each call is on its line (`placed`, see `export`).
//!
//! A mark an agent makes through the tools of `tokenprobe mcp` (see below;
//! ADR-112) is also tied to the prompt it is working in, by the id of its tool
//! call: the hook keeps the record of that tool call, and the mark reaches, as
//! a whole, the prompt the tool call's route reaches, the same route a call
//! takes. Every call of that prompt is in the work, those made before the mark
//! and those of the subagents the prompt started included, by `tool_mark`;
//! a stop names no work. The prompt's place without placements is decided once
//! from its stamp and the marks of tools that reach it: one piece of work
//! named, the prompt is in it (`stamp` when the stamp alone named it,
//! `tool_mark` otherwise); different work named, it is in none, for
//! `marks_disagree`, or `sources_disagree` when the stamp itself disagrees; a
//! stamp that did not decide, or none, keeps its reason, and the work the marks
//! named is held back (`findings.held_back`), since a source that was not read
//! may have named other work. The stamp is never changed.
//!
//! A prompt or a call can also be put in a piece of work afterwards, or in
//! none, by a work placement (`work place`, see below; ADR-110). The place of a
//! call is the last placement of the call, else the last placement of the
//! prompt its route reached, else that prompt's place by its stamp and the
//! marks of tools that reach it; the stamp, the marks and the route
//! are not changed, and the line writes the place without placements beside
//! the one that holds (`placed.late.base`). A placement made by comparing times
//! has the basis `estimate`, and is never added into one figure with the
//! rest: each group writes its calls and figures in two ties, `record` and
//! `estimate` (REQ-4, REQ-11).
//!
//! ```text
//! $ tokenprobe --ledger ledger report --by work
//! ledger: ledger (from argument)
//! session: all
//! calls: 7
//! …
//! damaged files: 0
//! damaged files a place or a piece of work is read from: 0, of the whole ledger
//! by work: 1 piece of work with calls
//! work issue-12 "fix"  prompts: 1  sessions: 1  first call: 2026-12-02T04:00:01Z
//!   by record (stamp, tool_mark, stated, test): calls: 2
//!     tokens input: 11
//!     …
//!     stamp: calls: 2
//!     tool_mark: calls: 0
//!     stated: calls: 0
//!     test: calls: 0
//!   by estimate, never added to the record: calls: 0
//!     tokens input: 0
//!     …
//! outside any work: calls by reason: stamped_none 2, sources_disagree 0, marks_disagree 0, stamp_undecided 0, stamp_missing 0, submission_not_seen 0
//!   prompts by reason: stamped_none 1, sources_disagree 0, marks_disagree 0, stamp_undecided 0, stamp_missing 0, submission_not_seen 0
//!   calls of a subagent's run whose route reached no prompt, by reason: run_start_not_seen 1, run_start_not_carried 0, …, instruction_opening_not_unique 0
//!   runs by reason: run_start_not_seen 1, run_start_not_carried 0, …, instruction_opening_not_unique 0
//!   placed in no work by a work placement, by basis: calls: estimate 0, stated 0, test 0; prompts: estimate 0, stated 0, test 0; runs: estimate 0, stated 0, test 0
//!   work placements not one chain, by subject: calls: prompt 0, call 0; prompts: prompt 0, call 0; runs: prompt 0, call 0
//!   calls: 3
//!   …
//! no prompt id: calls placed as calls of a main run; the work of these calls is not observed
//!   calls: 2
//!   …
//! prompts whose sources disagree: 0
//! prompts whose stamp did not decide, with work a tool's mark named held back: 0
//! marks of tokenprobe's tools whose tool call reached no prompt, of the whole ledger, by reason: run_start_not_seen 0, …, instruction_opening_not_unique 0
//! work open now, of the whole ledger: 0
//! work started or declared with no call in range: 0
//! ```
//!
//! The JSON keeps `runs` and adds the member `work` after it, and `conventions`
//! last; its `v` stays 1.
//!
//! | member | meaning |
//! |--------|---------|
//! | `work.groups` | each piece of work that has a call in the range, ordered by `first_call_at` (one with no time last), then by `work`. An entry has `work` (the id), `label` (`null` when no start and no declaration gave one), `open` (whether a scope has it open now), `prompts` (how many prompts the routes of its calls in the range reached: a subagent's call counts the prompt its route reached, not the one it carries, and a call whose route reached no prompt, placed by a placement of the call, adds none), `sessions` (their session ids: a piece of work may span sessions), `first_call_at`, and its calls and figures in two ties that are never added into one figure (REQ-4, REQ-11; ADR-110): `record`, the calls the stamp and the route, a mark of tokenprobe's tools (ADR-112), or a placement of basis `stated` or `test` put in it, with `calls`, its figures, its `findings`, and `by`, the same for each of `stamp`, `tool_mark`, `stated` and `test`, which add up to `record`; and `estimate`, the calls a placement of basis `estimate` put in it, with `calls`, its figures and its `findings`. Both are always written, a tie with no call included. There is no member that adds the two: a reader that adds them knows the sum holds an estimate. A placement of basis `test` is summed in `record`, and is read apart in `record.by.test`. A prompt part of whose calls are placed in another piece of work, or outside, is among the `prompts` of each part it has a call in, so the prompts of groups are not added up, across groups or with `outside`; the calls and figures are |
//! | `work.outside` | the calls outside any piece of work, with one set of figures for all of them. `reasons` counts the calls whose route reached a prompt that is in no piece of work, and `prompts` those prompts, each with a member for every reason, `0` included: `stamped_none` (the stamp found no work open and no variable), `sources_disagree` (the sources named different work: the prompt is in none, and no source is ranked above another), `marks_disagree` (the stamp and the marks of tokenprobe's tools that reach the prompt named different work, or the marks did among themselves: the prompt is in none, whole, ADR-112), `stamp_undecided` (the hook took the prompt and could not read the work marks, the worktree or the variable), `stamp_missing` (the submission was kept and no readable stamp names the prompt) and `submission_not_seen` (no hook ran for the prompt, or what it wrote cannot be read: not seen is not saying that it had no work). `run_reasons` counts the calls of a subagent's run whose route reached no prompt, and `runs` their runs (a session and an agent id), each with a member for every reason of the route, `0` included (ADR-109): at the start of a run, `run_start_not_seen` (no start of the run was read: its transcript was not imported, or a nested run's parent was not), `run_start_not_carried` (the run's metadata names no tool call), `run_start_disputed` (starts that differ were read), `run_start_loops` (the starts lead back to a run already passed); at a tool call, `tool_call_not_seen` (no record of the tool call), `tie_disputed` and `tool_use_disputed` (records of it that differ), `tool_call_run_disagrees` (a record of it names another run), `tool_call_prompt_not_carried` and `tool_call_prompt_unreadable` (its records name no prompt, or one that is not an id), `tool_call_prompts_disagree` (its two records name different prompts, and neither is chosen); at an instruction, `instruction_not_seen` (the run's start was read and the call's instruction was not), `instruction_disputed`, `instruction_prompt_not_carried` (a later instruction of the main run whose line carries no prompt id), `instruction_not_confirmed` (no tool call of the main run made in that prompt sent a message to the run), `instruction_from_run` (a message from another subagent: the run that sent it is on the line), `instruction_not_reached` (the parent links end before an instruction: at a compact summary, a line with no parent, a parent not in the file, an origin of a kind not known, or an origin of an instruction's kind on a line not of its shape) and `instruction_opening_not_unique` (the file holds more than one line of the shape of the run's opening instruction, and none is chosen). `placed_none` counts the calls a work placement put in no piece of work, per basis (`estimate`, `stated`, `test`), and `placement_broken` the calls whose place the work placements of a subject would decide and that are not one chain, per kind of subject (`prompt`, `call`): the placements branch, one follows a placement that is not there, or a file under the subject's name cannot be read (ADR-110). Each has `calls`, `prompts`, the prompts the routes of those calls reached, and `runs`, the runs (a session and an agent id, or the main run) of those calls whose route reached no prompt, counted in place of a prompt, every word present, `0` included. The calls of `reasons`, `run_reasons`, `placed_none.calls` and `placement_broken.calls` add up to `calls`; their prompts and runs are not added up, since the calls of one prompt can be in several of them |
//! | `work.no_prompt` | the calls placed as calls of a main run that carry no prompt id (among those `prompts.outside` counts under `--by prompt`, which counts a subagent's call with no prompt id as well): a call of a main run, or a response of a main run copied into a subagent's file, whose `placed.steps` hold `copied` and whose place is that of the main run's call. Their prompt is not known, so their work is not observed. They are never put in a piece of work by their time or their session. Another call of a subagent's run is never here: its place does not read the prompt id it carries |
//! | `work.findings.disagreements` | the prompts a call of the range outside any work reached, whose sources named different work: `session`, `prompt`, `reason` (`sources_disagree` or `marks_disagree`), and `named`, each piece of work with what named it in `from` (`variable`, `session_scope`, `worktree_scope`, and `tool_mark` for a mark of tokenprobe's tools) and, when a mark of a tool named it, the keys of those marks in `marks`. A prompt a work placement put in work, or that no call of the range reached, is not listed, so the list and `outside.prompts` speak of the same prompts |
//! | `work.findings.held_back` | the prompts a call of the range outside any work reached, whose stamp did not decide (`stamp_undecided`, `stamp_missing`, `submission_not_seen`) while a mark of tokenprobe's tools that reaches them named work: written as `disagreements` are. The prompt keeps the stamp's reason, since a source that was not read may have named other work (ADR-112) |
//! | `work.findings.tool_marks_unplaced` | the marks of tokenprobe's tools, of the whole ledger, whose tool call's route reached no prompt, counted per reason of the route, every reason present, `0` included (the words of `outside.run_reasons`). A mark is not a call, so the range does not narrow it. A mark made inside a subagent reaches its prompt once the subagent's transcript is imported, and is `tool_call_not_seen` until then |
//! | `work.findings.open_work` | every scope of the whole ledger that has work open now: `scope` (`kind` `session` or `worktree`, and `id`: the session id, or the 64 characters that name the worktree), `work` and `label` |
//! | `work.findings.work_without_calls` | the work a start or a work declaration of the whole ledger declared that has no call in the range. It is never a group: work with no call is not work of cost 0 |
//! | `work.damaged_files` | the files of the whole ledger that could not be read, `count` and `files` of `path` and `reason`: first those a place is decided from, as `place_damaged_files` of an export names them (the prompt files, the stamp files, the files of the records of the route, the work placement files and the work mark files, since whether one of tokenprobe's tools made a mark cannot be read: ADR-112), then the work mark files left out of their scope's chain because they follow one that cannot be read, then the work declaration files. A work declaration file that cannot be read leaves its work undeclared: it has no label from it and is not among `work_without_calls`, and a placement into it is refused, until the file is restored; it changes no line's place. A prompt whose stamp is in one is counted under `stamp_missing`, or `submission_not_seen` when its submission cannot be read either; a submission in one changes only a prompt with no readable stamp, from `stamp_missing` to `submission_not_seen`, and a prompt whose stamp is read stays where the stamp puts it: when this count is not 0, those two reasons may be a file to restore and not a hook to install. A work mark file that cannot be read leaves every later stamp `stamp_undecided`, and `work` adds no mark, until it is restored or moved out |
//!
//! The two ties of the groups, the calls outside and the calls with no prompt id
//! add up to the report in every figure, `computed_cost` included: the three
//! parts of REQ-11, by record, by estimate and not linked. A placement changes
//! no value of a call, so the report's heading is the same with placements or
//! without. A piece of work is one unit whatever the sessions and the days its
//! prompts were submitted in.
//!
//! ## The price table file
//!
//! A price table is a JSON file you write, of the prices of the models you use;
//! the project ships none and states no price. Its form, with an example, every
//! member, every check and every error, is defined in the module doc of
//! [`infra::prices`] and nowhere else.
//!
//! ## Files
//!
//! The files tokenprobe reads or writes, and where each is described:
//!
//! | file | who writes it | described in |
//! |------|---------------|--------------|
//! | the price table | you | [`infra::prices`] |
//! | the outcome definition | you, or a template tokenprobe ships | [`infra::definition`] |
//! | the rules of classification | you, or a template tokenprobe ships | [`infra::classes`] |
//! | the ledger's directory | tokenprobe | [`infra::fact_store::files`] |
//! | the session records and the events of Claude Code, which are read | Claude Code | [`infra::claude_code`] |
//! | the settings of the hooks | you, from what `setup --print` shows | the section `setup --print` below |
//! | the export forms | tokenprobe, on standard output | the section `export` below |
//!
//! ## `reconcile [--session <ID>]`
//!
//! Matches the calls the two paths received, the events of the provider and the
//! session records, by request id, and lists the calls they do not agree about,
//! each with its reason, and apart those they agree about with something to tell
//! and those the record does not carry. Where a call stands is the core's
//! ([`domain::call::Call::standing`]), from the findings it carries, the paths
//! that saw it and, for a call only the events saw, its kind, and the member of
//! the output that counts it is named below. Which way a kind of finding points,
//! toward a disagreement or as a note, is declared once, by
//! [`domain::call::FindingKind::bearing`]; `copied` is the note. The counts, the
//! ratio and the answer are the core's ([`domain::reconcile::Reconciliation`]),
//! as the rules of `src/cli/mod.rs` say. A finding that points to a disagreement
//! decides before the paths and the kind do: a call that only the events saw,
//! with a split that does not add up, or that only the records saw, with several
//! observations, is `in_disagreement`, not `missing_from_record`,
//! `outside_record` or `missing_from_events`. `--session` and the handling of an
//! id the ledger refuses are those of `report`.
//!
//! ```text
//! $ tokenprobe --ledger ledger reconcile
//! ledger: ledger (from argument)
//! session: all
//! call kinds read by: claude-code-events <the version of tokenprobe> (measured with claude-code 2.1.334)
//! calls: 6
//! agreeing: 3
//! agreeing with marks: 1
//! outside the record: 1
//! missing from the record: 0
//! missing from the events: 0
//! in disagreement: 1
//! agreement of comparable calls: 4 of 5
//! findings:
//!   event and transcript tokens differ: 1
//!   the same response is in another session's record: 1
//! unreadable records: 0
//! damaged files: 0
//! calls that do not agree:
//! call: req_ee0200000000000000000001
//!   session: e1000000-0000-4000-8000-000000000000
//!   run: main
//!   seen by: event and transcript
//!   standing: in disagreement
//!   kind: not stated
//!   reason: event and transcript tokens differ: event input 5, output 2, cache read 3, cache write 4, total 14; transcript input 1, output 2, cache read 3, cache write 4, total 10
//! calls noted:
//! call: req_ee0200000000000000000003
//!   session: e1000000-0000-4000-8000-000000000000
//!   run: main
//!   seen by: event and transcript
//!   standing: agreeing with marks
//!   kind: not stated
//!   note: copied into the record of session f2000000-0000-4000-8000-000000000000; the event names the session it came from
//! call: req_ee0200000000000000000005
//!   session: e1000000-0000-4000-8000-000000000000
//!   run: main
//!   seen by: event only
//!   standing: outside the record
//!   kind: compact (not carried by the record)
//! $ echo $?
//! 1
//! ```
//!
//! With `--json` the output is one document, `ReconcileOutput` in
//! `src/cli/output.rs`; `<findings>` stands for the counts of the `findings` of
//! `report`, the same members:
//!
//! ```text
//! {"v":1,"ledger":{"path":"ledger","from":"argument"},"session":null,
//!  "kind_sources":[{"adapter":{"name":"claude-code-events","version":"<the version of tokenprobe>"},
//!                   "measured_with":"claude-code 2.1.334"}],
//!  "calls":6,"agreeing":3,"agreeing_marked":1,"outside_record":1,
//!  "missing_from_record":0,"missing_from_events":0,"in_disagreement":1,
//!  "comparable":5,"comparable_agreement":{"numerator":4,"denominator":5},
//!  "findings":{<findings>},
//!  "unreadable_records":0,"damaged_files":{"count":0,"files":[]},
//!  "not_agreeing":[{"request_id":"req_ee0200000000000000000001",
//!                  "session":"e1000000-0000-4000-8000-000000000000",
//!                  "run":{"kind":"main"},"presence":"both","standing":"in_disagreement",
//!                  "kind":{"state":"not_stated"},"tokens_absent":null,
//!                  "reasons":[{"kind":"tokens_differ",
//!                    "event":{"input":5,"output":2,"cache_read":3,"cache_write":4,"total":14},
//!                    "transcript":{"input":1,"output":2,"cache_read":3,"cache_write":4,"total":10}}]}],
//!  "noted":[{"request_id":"req_ee0200000000000000000003",
//!            "session":"e1000000-0000-4000-8000-000000000000",
//!            "run":{"kind":"main"},"presence":"both","standing":"agreeing_marked",
//!            "kind":{"state":"not_stated"},"tokens_absent":null,
//!            "reasons":[{"kind":"copied","direction":"from_event",
//!                        "sessions":["f2000000-0000-4000-8000-000000000000"]}]},
//!           {"request_id":"req_ee0200000000000000000005",
//!            "session":"e1000000-0000-4000-8000-000000000000",
//!            "run":{"kind":"main"},"presence":"event_only","standing":"outside_record",
//!            "kind":{"state":"unrecorded","label":"compact"},"tokens_absent":null,
//!            "reasons":[]}]}
//! ```
//!
//! | member | meaning |
//! |--------|---------|
//! | `v` | the version of the document, 1 (see Compatibility) |
//! | `ledger` | where the ledger is (`path`) and which rule decided it (`from`) |
//! | `session` | the session asked for, or `null` for all |
//! | `kind_sources` | what the kinds of the calls were read with, a list with one entry for each list of kinds used: the `adapter` (its `name` and `version`) that read them and `measured_with`, the provider and the version its list was measured with (see "Calls the record does not carry"); present when the ledger holds no call too |
//! | `calls` | the calls in the range; it is `agreeing + agreeing_marked + outside_record + missing_from_record + missing_from_events + in_disagreement`, every call being in exactly one of them |
//! | `agreeing` | calls both paths observed with nothing found |
//! | `agreeing_marked` | calls both paths observed that carry only notes (a `copied` mark), which do not count against the agreement |
//! | `outside_record` | calls only the events observed, of a kind the record does not carry, with no finding that points to a disagreement; they answer yes and are not compared |
//! | `missing_from_record` | calls only the events observed, of any other kind (a kind that is not listed, and no kind, included), with no finding that points to a disagreement |
//! | `missing_from_events` | calls only the session records observed, with no finding that points to a disagreement |
//! | `in_disagreement` | calls with a finding that points to a disagreement, whichever paths observed them |
//! | `comparable` | the calls both paths can be asked about: `calls` less `outside_record` |
//! | `comparable_agreement` | `agreeing + agreeing_marked` over `comparable` as the two numbers, `numerator` and `denominator`, never as a quotient; `null` when `comparable` is 0, the text says `no calls` |
//! | `findings` | how many calls carry each kind of finding, the calls seen by one path only included; the same members as the `findings` of `report`, with `copied` besides |
//! | `unreadable_records` | records of unreadable input the ledger holds (for the whole ledger, whatever the session) |
//! | `damaged_files` | the files of the ledger that could not be read, as in `report` (see "Damaged files"); the calls they held are not in the range, so a call that only a damaged file held shows as missing from that path |
//! | `not_agreeing` | every call whose standing answers no (`in_disagreement`, `missing_from_record`, `missing_from_events`), in the order of its run (by `session`, as text, then by place, as the `runs` of `report`) and within a run by `request_id`; empty when all agree |
//! | `noted` | every call that answers yes and has something to tell (`agreeing_marked` and `outside_record`), in the same order; empty when there is none |
//!
//! An entry of `not_agreeing` or of `noted` has the call's `request_id`, its
//! `session` and its `run` (written as an entry of the `runs` of `report` writes
//! them), its `presence` (`event_only`, `transcript_only` or `both`: which paths
//! observed it; the `record` of `missing_from_record` is the session record,
//! the path `transcript_only` names), its `standing` (the name of the
//! member that counts it), its `kind`, `tokens_absent` and its `reasons`, in the
//! order of their kinds. The `kind` is an object whose `state` is `no_event` (no
//! event observed the call, so no kind was stated), `not_stated` (the event
//! states no kind), `unrecorded` (the event states a kind that the list names
//! as not written in the record) or `unlisted` (the event states a kind the
//! list does not name); the last two have a `label`, the provider's own word
//! for the kind, as it wrote it. `tokens_absent` is `null` when the
//! call has tokens, and otherwise says why it has none (`not_carried`, or
//! `ambiguous_transcript` when several transcript observations disagree and no
//! event chose between them); the tokens themselves are in `report`. A reason is
//! an object, not a count as in `findings`: its `kind` is a member name of
//! `findings`, with the values the core's finding carries and none it does not.
//! `tokens_differ` and `split_differs` have the `event` and the `transcript`
//! values (tokens as in `report`, with their `total`; a split with
//! `five_minutes` and `one_hour`), `several_transcript_observations` has the
//! `count` of the transcript observations, `fields_differ` has the `fields` that
//! differ (`session`, `run` or `model`), `copied` has the `direction` and the
//! other `sessions` (below), and `split_mismatch` and `differing_received` have
//! no more. In the text a reason that points to a disagreement is a `reason:`
//! line and one that is only a note is a `note:` line.
//!
//! ### A response written in the records of several sessions
//!
//! A fork writes, in the record of the new session, the lines of the responses
//! made before the fork, with the same message id and request id, under the new
//! session and another prompt (as measured with Claude Code v2.1.334; ADR-56).
//! Records of one request that differ in nothing but the session, or in the
//! session and the prompt, are one response: the call is counted once, and
//! carries the mark `copied` that names the other sessions, which does not count
//! against the agreement. Two records of one session that differ in the prompt
//! only are not a copy; that, and a difference in any other field, is
//! `differing_received`.
//!
//! `copied` has a `direction`. `from_event` says the response came from the
//! session of the call, which is the session the call's event names, and was
//! copied into the `sessions` the mark lists. `unknown` says only that the same
//! response is also in the records of the `sessions` listed: the call has no
//! event, or its event names a session that none of the records holding the
//! response is in. In the second case the difference between the event's session
//! and the records' is marked as any difference between the paths is
//! (`fields_differ`, `session`), so the call is in disagreement. The session of a
//! call is the event's when it has one, so a call is in the range of one session
//! only (see `--session` of `report`).
//!
//! ### Calls the record does not carry
//!
//! The provider makes calls the user did not ask for and says on the event of
//! each what it was for (its `query_source`). Some of them are not written in
//! the session record, so a call that only the events saw is not always a call
//! the record is missing (ADR-55). The adapter of the provider reads the kind
//! from what the ledger keeps of each event whenever the ledger is read, with one
//! list of the kinds that were measured as not written in the record, the
//! calls the provider makes for the upkeep of a session. The list is declared
//! once, in [`infra::claude_code`], whose module doc gives its values and the
//! version of the provider it was measured with. Nothing of a kind is stored, so a corrected
//! list applies to a ledger already written, and `kind_sources` says which list a
//! result was read with.
//!
//! - A call that only the events saw, of a kind on that list, with no finding
//!   that points to a disagreement, is `outside_record`: it is reported apart, in
//!   `noted`, with its `kind`; it is no disagreement and no missing call, and it
//!   is not one of the `comparable` calls, so it is not in the denominator of
//!   `comparable_agreement`. A range of such calls only has no ratio and answers
//!   yes. A finding that points to a disagreement on such a call still makes
//!   the answer no.
//! - Any other value of `query_source`, and an event without one, is counted as a
//!   kind the record carries: a call only the events saw is `missing_from_record`
//!   and the answer is no, with the kind in the entry, so a kind the list has
//!   not seen is looked at and not hidden (REQ-27). The list names only what was
//!   measured as absent from the record; it does not name the values that were
//!   seen carried by both paths.
//! - A call that both paths observed is compared whatever its kind, with no
//!   mark: a call of a listed kind that the record also holds is a sign that the
//!   list is out of date, and `kind_sources` says which list it was.
//! - A call outside the record is in every total of `report` and in `export`:
//!   it was made and it cost. Neither names the kind, which is what `reconcile`
//!   reports.
//!
//! A call in an input that could not be read appears on neither path, so it is
//! in no count above; `unreadable_records` says how many records of unreadable
//! input the ledger holds, as in `report`. It does not change the exit code: when
//! it is not 0, an exit 0 means that every call that could be read agrees.
//!
//! ## `links [--session <ID>] [--estimates] [--prices <FILE>]`
//!
//! Lists which run made which commit and on what evidence, which commits are
//! left unlinked and why, how much of the commits is linked, what could not be
//! read, and the tokens and cost of the runs with a link and of the runs without
//! one. A link is drawn from the commit sightings a hook keeps in the ledger
//! (see Limitations for what writes them), never from the transcripts, and rests
//! on a claim made by a sighting: a commit named in the output of a call, or
//! added to a journal of HEAD during it, or both. The `strength` of a claim is
//! that of its evidence alone, before any span is compared: a claim that is both
//! is a record and every other claim is an estimate (ADR-61). That an entry is
//! also held by another call's span is not in a claim's `strength`: the reason
//! `spans_overlap` says it, and leaves the commit unlinked. By default only a
//! record counts (ADR-11); `--estimates` counts an estimate too, and the output
//! says which it counted, in `estimates`. The directory must be a ledger, as for `report`;
//! `--prices` is that of `report`, and the table is read before the ledger is
//! opened, where `report` reads it after: a table that is wrong is refused with
//! no ledger touched.
//!
//! The links are worked out over every call, every sighting and every correction
//! of the ledger. The rule works each commit out first, from the sightings alone,
//! and the corrections of the commit (see `correct`) decide after it (ADR-79):
//! when they say a run made the commit and the rule links it to that run, the
//! rule's link stands, marked as checked; when they say a run made it and the
//! rule links it elsewhere or not at all, the commit is linked to that run as an
//! estimate, which counts only with `--estimates` and is not made when the run
//! matches two or more runs of the ledger; when they say the run the rule linked
//! it to did not make it, and none says another did, it is not linked, under
//! every policy. What the rule had judged is kept in `replaced`, which changes
//! with the policy and with the sightings the ledger receives later, as the rule
//! does.
//!
//! `--session` keeps the commits that a sighting of that session claims, and
//! those that a correction naming a run of that session decides, with what the
//! whole ledger decided of them (ADR-77, ADR-79): a commit that another session
//! also claims, or whose entry another session's span holds, is not linked in
//! the range of the session either. The calls split into the runs with and
//! without a link are the calls of the session (ADR-57). A commit that two
//! sessions claim is in the range of both, so the shares of the sessions do not
//! add up to the share of the whole ledger (see Limitations).
//!
//! A run has a link when a commit that counts is linked to it, whatever else it
//! claimed: all the cost of the run is in the part `linked`. A run with no
//! such link is in `no_link` when the ledger holds a commit sighting of its
//! session (the hook was there to see a commit, and none was counted for the
//! run: it made none, or only claimed what does not count), and in
//! `not_observed` when it holds none: whether the run made a commit was never
//! observed, and it is not counted as a run that made none. The sighting that
//! tells is any sighting of the session in the whole ledger, whatever it names
//! and whatever the `--session` and the evidence asked for. The three parts add
//! up to the whole range, call by call, in everything `report`
//! sums, and `totals` is what `report` gives for the same ledger, the same
//! `--session` and the same `--prices`: its `calls`, `without_prompt`, `totals`
//! and `findings`.
//!
//! The words of `links` that are about runs are `parts.linked`, `parts.no_link`,
//! `parts.not_observed` and a run's `part`; those about commits are `links[]`,
//! `unlinked[]`, `share.unlinked` and `linked_without_calls`, so `linked` and
//! `unlinked` appear for both, and they do not name the same things. The three
//! words of a run are the words `outcomes` and the sorted entries write for the
//! same places (ADR-96): with the same `--session` and with `--estimates` given
//! exactly when the definition counts estimates, the runs in `no_link` and in
//! `not_observed` are those `outcomes` puts in its parts of those names, and the
//! runs in `linked` are those it puts in a state or in `mixed` and whose sorted
//! entries say `kind: linked`.
//!
//! ```text
//! $ tokenprobe --ledger ledger links
//! ledger: ledger (from argument)
//! session: all
//! evidence: records only
//! commits: 2
//! linked by record: 1 of 2
//! linked by estimate: 0 of 2
//! not linked: 1 of 2
//! link: <40 hex digits> to main (session e1000000-0000-4000-8000-000000000000): record, named in the output and added to a journal
//!   claim: call toolu_01 (session e1000000-0000-4000-8000-000000000000): record, named in the output and added to a journal
//!   now: stands
//! not linked: <40 hex digits>: it rests on an estimate, and estimates do not count
//!   would be linked to: agent a0123456789abcdef, started by main (session e1000000-0000-4000-8000-000000000000)
//!   claims of agent a0123456789abcdef (session e1000000-0000-4000-8000-000000000000):
//!     claim: call toolu_02 (session e1000000-0000-4000-8000-000000000000): estimate, named in the output, and added to no journal
//!   now: stands
//! links to runs with no calls: 0
//! short hashes that name no commit: not found 0, several 0, not a commit 0, unanswered 0
//! sightings that read no journal: no id of the call 0, no mark 1, a mark of another repository 0, repository not read 0
//! journals read: 1
//! journals that gave no span: lost (too short) 0, lost (entry differs) 0, worktree gone 0, turned off now 0, unreadable now 0, no position (turned off) 0, no position (no entries) 0, no position (unreadable) 0, no mark (on) 0, no mark (unreadable) 0
//! calls: 4
//! tokens input: 1111
//! …
//! findings: no findings
//! calls without a prompt id: 0
//! runs with a link (records only):
//!   calls: 1
//!   …
//! runs without a link (records only):
//!   calls: 3
//!   …
//! runs not observed (records only):
//!   calls: 0
//!   …
//! computed cost: not computed (no price table)
//! notice: Neither the reported cost nor a computed cost is a bill.
//! unreadable records: 0
//! damaged files: 0
//! run: main (session e1000000-0000-4000-8000-000000000000): with a link
//!   calls: 1
//!   …
//! ```
//!
//! A count by reason (`short hashes`, `journals that gave no span`) names every
//! reason, 0 included: a 0 is a count that was made and found none, and what
//! could not be counted at all is not among them. A ratio is its two numbers (`1
//! of 2`), and over no commit the text says `0 (no commit)`.
//!
//! A commit that has corrections has, after its claims, a line for each of them
//! and, when a correction replaced the rule's judgement, a line for what it
//! replaced; a part of the share says how many of its commits a correction
//! decided. The times are written in UTC:
//!
//! ```text
//! linked by estimate: 1 of 5 (1 by a correction)
//! link: <40 hex digits> to agent a1 (session s1): made by a correction at 2023-11-14T22:13:20Z, an estimate
//!   correction: a correction at 2023-11-14T22:13:20Z says agent a1 (session s1) made it
//!   replaced: linked to main (session s1) by record, named in the output and added to a journal
//!   now: stands
//! link: <40 hex digits> to main (session s1): record, named in the output and added to a journal; checked by a correction at 2023-11-14T22:13:21Z
//!   …
//! not linked: <40 hex digits>: a correction at 2023-11-14T22:13:22Z says agent a1 (session s1) made it, an estimate not counted (records only)
//! not linked: <40 hex digits>: a correction at 2023-11-14T22:13:23Z says main (session s1) did not make it; the link to it is removed
//! corrections of commits no sighting claims: 0
//! ```
//!
//! With `--json` the output is one document, `LinksOutput` in
//! `src/cli/output/links.rs`; `<figures>` and `<findings>` are those of
//! `report`, and the other forms are below:
//!
//! ```text
//! {"v":5,"ledger":{"path":"ledger","from":"argument"},"session":null,
//!  "estimates":"excluded",
//!  "conventions":{"time":"RFC 3339 in UTC: YYYY-MM-DDTHH:MM:SS[.fraction]Z, the fraction of up to 9 digits written only when there is one"},
//!  "share":{"commits":2,
//!           "record":{"count":1,"ratio":{"numerator":1,"denominator":2},"by_correction":0},
//!           "estimate":{"count":0,"ratio":{"numerator":0,"denominator":2},"by_correction":0},
//!           "unlinked":{"count":1,"ratio":{"numerator":1,"denominator":2},"by_correction":0}},
//!  "links":[{"commit":"<40 hex digits>","made_by":"sightings",
//!            "run":<run>,"evidence":"named_and_added","strength":"record",
//!            "claims":[<claim>],"corrections":[],"correction":null,"replaced":null,
//!            "now":<now>}],
//!  "unlinked":[{"commit":"<40 hex digits>","reason":"estimate_not_counted",
//!               "run":<run>,"claims":[<run claims>],"corrections":[],"correction":null,
//!               "replaced":null,"now":<now>}],
//!  "linked_without_calls":0,
//!  "corrections_of_unclaimed_commits":0,
//!  "short_hashes":{"not_found":0,"several":0,"not_a_commit":0,"unanswered":0},
//!  "readings":{"no_call_id":0,"no_mark":1,"mark_elsewhere":0,"repository_unread":0,
//!              "journals_read":1,
//!              "journals_unread":{"lost_too_short":0,"lost_entry_differs":0,
//!                "worktree_gone":0,"off_now":0,"unreadable_now":0,"no_position_off":0,
//!                "no_position_no_entries":0,"no_position_unreadable":0,
//!                "unmarked_on":0,"unmarked_unreadable":0}},
//!  "totals":{"calls":4,"without_prompt":0,<figures>,"findings":{<findings>}},
//!  "parts":{"linked":{"calls":1,"without_prompt":0,<figures>,"findings":{<findings>}},
//!           "no_link":{"calls":3,"without_prompt":0,<figures>,"findings":{<findings>}},
//!           "not_observed":{"calls":0,"without_prompt":0,<figures>,"findings":{<findings>}}},
//!  "runs":[{"session":"e1000000-0000-4000-8000-000000000000","run":{"kind":"main"},
//!           "part":"linked","calls":1,"without_prompt":0,<figures>,"findings":{<findings>}}, …],
//!  "unreadable_records":0,"damaged_files":{"count":0,"files":[]},
//!  "cost":{"computed":{"state":"not_computed","reason":"no price table"},
//!          "notice":"Neither the reported cost nor a computed cost is a bill."}}
//!
//! <run>        = {"in_ledger":true,"session":"…","kind":"main"}
//!              | {"in_ledger":true,"session":"…","kind":"agent","id":"…","parent":{"kind":"main"}}
//!              | {"in_ledger":false,"session":"…","kind":"main"}
//!              | {"in_ledger":false,"session":"…","kind":"agent","id":"…"}
//! <claim>      = {"sighting":<sighting>,"evidence":"named_and_added","strength":"record",
//!                 "entries":[{"journal":"<64 hex digits>","place":4}],"differing":[]}
//! <sighting>   = {"session":"…","call":"toolu_01"}
//!              | {"session":"…","run":{"kind":"main"},"seen_at":"2026-01-01T00:00:00Z"}
//! <run claims> = {"session":"…","run":{"kind":"main"},"claims":[<claim>, …]}
//! <now>        = {"state":"stands","commit":"<40 hex digits>","through":[<replacement>, …]}
//!              | {"state":"forked","at":"…","afters":["…","…"],"through":[…]}
//!              | {"state":"uncounted","at":"…","next":<replacement>,"through":[…]}
//!              | {"state":"returns","at":"…","through":[…]}
//! <replacement> = {"before":"…","after":"…","strength":"record"}
//! <correction> = {"key":"<64 hex digits>","after":"<64 hex digits>" | null,
//!                 "commit":"<40 hex digits>","session":"…",
//!                 "run":{"kind":"main"} | {"kind":"agent","id":"…"},
//!                 "says":"made" | "not_made","made_at":"2026-01-01T00:00:00Z"}
//! <rule item>  = what the rule judged, as the item of `links` or of `unlinked` it
//!                would be, without `commit`, `corrections`, `correction`,
//!                `replaced` and `now`: for a link `made_by`, `run`, `evidence`,
//!                `strength` and `claims`; for a commit not linked `reason`, the
//!                members of the reason and `claims`
//! ```
//!
//! The members are written in the order shown, and `unlinked` has, after
//! `reason` and before `claims`, the members of its reason (below).
//!
//! | member | meaning |
//! |--------|---------|
//! | `v` | the version of the document, 5 (see Compatibility) |
//! | `ledger` | where the ledger is (`path`) and which rule decided it (`from`) |
//! | `session` | the session asked for, or `null` for all |
//! | `estimates` | whether an estimate counted for the links, the share, where replacements lead and the parts: `excluded`, or `counted` when `--estimates` was given; the word the definition file, `outcomes`, `measure` and the sorted entries write. It is the one place that says it |
//! | `conventions` | what the times mean: `time` says how a time is written, the sentence of the header of `export` and of the sorted entries |
//! | `share` | over the commits that sightings claim, each commit once (ADR-73), each counted by what decides it after the corrections: `commits` is how many, and `record`, `estimate` and `unlinked` each give a `count`, a `ratio` of the two numbers `numerator` and `denominator`, `null` when `commits` is 0, and `by_correction`, how many of the part's commits a correction decided (a commit a correction left the rule's link of, checked, is not among them). Where the rule's link is an estimate, a `made` that names the same run counts by the policy: with `--estimates` it checks the rule's link (not counted here), by default the rule's estimate does not count and the correction decides the commit (`correction_not_counted`, counted here). Under `excluded` no commit is linked by estimate. A short hash that names no commit is not a commit and is in `short_hashes`, and a correction of a commit no sighting claims is in no part and is in `corrections_of_unclaimed_commits` |
//! | `links` | each commit linked to a run, in the order of the commits: its `commit` (40 hexadecimal digits), `made_by`, the `run`, the `evidence` and `strength` the link rests on, the `claims` of that run on it, the `corrections` of the commit, the `correction` that decided or checked it, what it `replaced`, and `now` |
//! | `made_by` | what the link was drawn from: `sightings` for a link the rule made, whether or not a correction checked it, and `correction` for a link a correction made. Its values may grow (a link of another origin has another value), and a reader that does not know a value reads the link as not drawn from a sighting (see Compatibility) |
//! | `run` | the run: whether the ledger has calls of it (`in_ledger`), its `session` and its place: `kind` (`main` or `agent`) and, for an agent, its `id` and, when `in_ledger`, its `parent`. A run the ledger has no calls of is a link kept and told apart (ADR-65), and counted in `linked_without_calls`; it has no `parent`, which the hook does not carry |
//! | `evidence` (of a link or a claim) | `named_and_added` (named in the output and added to a journal), `named_only`, `added_only` (added, not named) or `added_in_failed_call`; its `strength` is `record` for `named_and_added` and `estimate` for the others. A link rests on the strongest of its claims. A link a correction made has the `evidence` `correction`, and its `strength` is `estimate`: a correction is made after the work (REQ-11) |
//! | `claims` of a link | every claim of the run on the commit, in the order of the sightings: the `sighting` that made it (by its call, or, when the hook gave no id of the call, by the run and the time it was seen, RFC 3339 in UTC), its `evidence` and `strength`, the `entries` it rests on (the journal by the digest of its worktree's path, never the path, and the place of the entry), and `differing`: the fields (`run`, `call`, `end`, `span`) in which a later sighting of the same call differed from the first, `[]` when none did (ADR-43). A link a correction made has `[]`, a correction being no claim; the claims of the rule are in `replaced` |
//! | `unlinked` | each commit that is not linked, with its `reason` and, in `claims`, the claims of each run on it, run by run (`run claims`: the `session` and `run` the hook named, `kind` and, for an agent, `id`, and its `claims`, as above). A claim that only names the commit is among them, with its evidence. When a correction decided the commit, `claims` are those of the rule's judgement it replaced, and `replaced.claims` says the same |
//! | `reason` | `correction_run_ambiguous`: the corrections say a run made the commit, and that run matches two or more runs of the ledger, which `ledger_runs` lists (`kind`, `id`, `parent`). `correction_not_counted`: they say a run made it, the link would be an estimate and estimates do not count; `run` is the run it would be linked to. When the rule's own link is an estimate to the same run, a `made` of that run is this reason by default and a check of the rule's link with `--estimates`: the policy changes who decides the commit. `removed_by_correction`: they say the run the rule linked it to did not make it, and none says another did; `run` is the run of the link that was removed, and this holds under every policy. `spans_overlap`: an entry that makes the commit is in the spans of two or more calls (ADR-61), and `entries` lists each such entry (its `journal` and `place`) with the `sightings` that hold it, by name; they are the holders of the entry, and not every claimant, which `claims` lists. `several_runs`: two or more runs claim it, whatever the evidence; no more members. `run_ambiguous`: one run claims it and it matches two or more runs of the ledger, which `ledger_runs` lists (`kind`, `id`, `parent`). `estimate_not_counted`: it rests on an estimate and estimates do not count; `run` is the run it would be linked to, written as the `run` of a link is. The reasons are tried in this order, and each means that the ones before it did not hold; the last four mean also that no correction decided the commit |
//! | `run` of `estimate_not_counted`, `correction_not_counted` and `removed_by_correction`, and of an entry of their `claims` | two runs that are not the same value: the `run` of the reason is the run the commit would be linked to (or was, for `removed_by_correction`), written as the `run` of a link (`in_ledger`, `session`, `kind`, `id`, and `parent` of a run the ledger has), and the `run` of each entry of `claims` is the run the hook named, a `kind` and, for an agent, an `id`, as in `run claims` |
//! | `corrections` | the corrections of the commit, in the order of their chain, each a `<correction>`: its `key`, the key of the correction it follows (`after`, `null` for the first), the `commit`, the `session` and `run` it speaks of (as a hook names a run), what it `says` (`made` or `not_made`) and `made_at`, RFC 3339 in UTC, as `conventions.time` says. `[]` when the commit has none. The time is data: it is not the order of the corrections, which is their chain |
//! | `correction` | the correction that decided the commit, or checked what the rule said of it, as a `<correction>`; `null` when none did. A correction that says a run made the commit, where the rule links it to that run, checks the rule's link: `made_by` stays `sightings` and the evidence stays what the sightings gave; `correction` says it was checked |
//! | `replaced` | what the rule had judged and a correction replaced, as the item of `links` or of `unlinked` it was, a `<rule item>`; `null` when no correction replaced a judgement. It is worked out when the ledger is read, so it changes with `--estimates` and with the sightings the ledger receives later |
//! | `corrections_of_unclaimed_commits` | how many corrections there are of commits no sighting claims. They are in no share (ADR-73). With `--session`, those that name a run of that session |
//! | `now` | where following the replacements from the commit ends (ADR-62, ADR-16): `stands` at `commit`, which is the commit itself when nothing replaced it, with the `through` replacements followed; `forked` at a commit with two or more afters, listed in `afters`, whatever their strength; `uncounted`, when the one after is an estimate and estimates do not count, with that replacement as `next`; `returns` when the chain came back to a commit already passed. Each replacement is a `before`, an `after` and the `strength` of the evidence of the after. Under `excluded` only a record is followed |
//! | `linked_without_calls` | commits linked to a run that the ledger has no calls of (ADR-65); they are in no part, since there is no call to put in one |
//! | `short_hashes` | the printed short hashes that name no commit, by why: `not_found`, `several` (two or more objects), `not_a_commit` (a tree, a blob or a tag), `unanswered` (the repository could not be asked or its answer could not be read); each sighting's short hash counts once, so one printed by two calls counts twice (ADR-73) |
//! | `readings` | what the sightings could not read (ADR-72, ADR-75): `no_call_id`, `no_mark`, `mark_elsewhere` and `repository_unread` count the sightings that read no journal, each under its reason; `journals_read` counts the journals read, with entries added or none, and `journals_unread` the journals that gave no span, by why, every reason named. A commit made in a journal that could not be read is missing without being counted as missing, which is why these are reported (REQ-31). With `--session` they are the counts of that session's sightings |
//! | `totals` | the figures over every call of the range, as `report` gives them: `calls`, `without_prompt`, the three figures, `computed_cost` with `--prices` and `findings` |
//! | `parts` | `linked`, `no_link` and `not_observed`: the same members for the calls of the runs with a link, of the runs without one, and of the runs whose session has no commit sighting in the ledger. The three add up to `totals` in everything it holds: `calls`, `without_prompt`, the tokens, the split, the reported cost, the computed cost (its value, `counted`, `absent` and each reason) and each finding |
//! | `runs` | each run that has a call, in the order of the runs of `report`: its `session`, `run` (as in `report`), the `part` it is in, and its figures, as an entry of `report` has them with `without_prompt`; the part is the core's, and the figures of the runs of a part add up to that part |
//! | `unreadable_records`, `damaged_files`, `cost` | as in `report`. A sighting file or a correction file that cannot be read back is a damaged file, and the sighting or the correction it held is not counted: `links` goes on and its exit code is as without it, and the file is named beside the figures |
//!
//! `--session` of an id the ledger holds no sighting of gives no link and no
//! commit, but for the commits that a correction naming a run of that session
//! decides, and the calls of the session in `no_link` when the ledger holds
//! a sighting of it, in `not_observed` when it holds none. A ledger with no
//! sighting at all gives `commits` 0, every ratio `null` and every run in
//! `not_observed`.
//!
//! ## `outcomes --definition <FILE> | --template <NAME> [--print] [--session <ID>] [--prices <FILE>] [--repository <DIR>] [--github <OWNER/NAME>] [--rules <FILE> | --rules-template <NAME>] [--sorted]`
//!
//! Judges each commit linked to a run under an outcome definition, one of four
//! states (`yield`, `loss`, `pending`, `unknown`), with what decided it and when
//! (REQ-20, REQ-27), and splits the calls of the range by the state of their
//! run (REQ-13). The definition is a file you write, or a template tokenprobe
//! ships (`--template`); its form, its kinds of evidence and the templates are
//! described in [`infra::definition`]. One of `--definition` and `--template`
//! is required, and not both: the parser refuses anything else as a usage error
//! (exit code 2). `--template <NAME> --print` prints a template to start from,
//! and opens no ledger.
//!
//! The definition declares the unit its figures are counted over (ADR-111): a
//! definition of format 1, and one of format 2 that says `"unit": "run"`, counts
//! by run, as this section says first; one of format 2 that says
//! `"unit": "work"` (the templates whose name begins with `work-`) also counts
//! by piece of work, as "Under the unit `work`" below says. The commits are
//! judged the same under both: two definitions that differ only in their unit
//! give each commit the same state.
//!
//! The links are worked out as `links` works them out, under the definition's
//! `estimates` (`excluded` is `links` without `--estimates`), and each linked
//! commit is followed through its replacements to the commit that stands now.
//! A commit that cannot be followed (a fork, a replacement not counted, a chain
//! that comes back), or that the repository does not have, is `unknown` before
//! any row is read. Then the rows are read in order and the first that holds
//! gives the state; a row whose evidence cannot be read, or whose adapter is off,
//! gives `unknown` and ends the reading; under `excluded` a row only an estimate
//! would make hold gives `unknown`; no row holding gives `otherwise`. Nothing
//! judged is kept: the same facts under a changed definition give changed states
//! (REQ-17).
//!
//! The evidence is read from the local repository `--repository` (the current
//! directory without it), with `git`, and from GitHub only with `--github`
//! (below, under Security). A run whose linked commits are all in one state
//! carries its calls in that state; a run whose commits differ in state carries
//! them in `mixed`, not split, since nothing says which commit a call's tokens
//! went to; a run with no linked commit carries them in `no_link`, when the
//! ledger holds a commit sighting of its session, and in `not_observed` when it
//! holds none: whether the run made a commit was not observed, and it is not
//! counted as a run that made none (the sighting that tells is any sighting of
//! the session in the whole ledger, as in `links`). The seven parts add up to
//! `totals`, which are those of `report` for the same range. With the same
//! `--session` and the definition's `estimates` the same as `--estimates` in
//! `links`, the runs in `no_link` and in `not_observed` are those `links` puts
//! in its parts of those names, and the runs in a state or in `mixed` are those
//! `links` puts in `linked` (ADR-96).
//!
//! ```text
//! $ tokenprobe --ledger ledger outcomes --template default-branch
//! ledger: ledger (from argument)
//! session: all
//! definition: default-branch version 1 (2026-12-13, sha256 <64 hex digits>)
//! unit: run
//! estimates: excluded (records only)
//! judged at: 2026-12-13T10:00:00Z
//! github: off (nothing sent)
//! commits judged: 2 linked
//! yield: 1
//! loss: 0
//! pending: 1
//! unknown: 0
//! unknown by reason: none
//! commit <40 hex digits>: yield, linked to main (session <id>) by a record
//!   decided by: row (row 1)
//!   row 0: reverted on refs/heads/main: does not hold
//!   row 1: reachable from refs/heads/main: holds, on record
//! ...
//! ```
//!
//! With `--json` it is one object (`v` 2), `OutcomesOutput` in
//! `src/cli/output/outcomes.rs`; `<figures>` and `<findings>` are those of
//! `report`, and a `<scope>` is `{"calls":…,"without_prompt":…,<figures>,
//! "findings":{<findings>}}` as `totals` of `links` is. The members are written
//! in the order of this table:
//!
//! | member | meaning |
//! |--------|---------|
//! | `v` | the version of the document, 2 (see Compatibility) |
//! | `ledger` | where the ledger is (`path`) and which rule decided it (`from`) |
//! | `session` | the session asked for, or `null` for all |
//! | `definition` | the definition judged under: `id`, `version`, `date`, `sha256` (the digest of its text) and `unit` (`run` or `work`; `run` for a definition of format 1) |
//! | `estimates` | the definition's switch: `excluded` (records only) or `counted` |
//! | `judged_at` | the time of the judgement, RFC 3339 in UTC, as `conventions.time` says |
//! | `github` | the `OWNER/NAME` asked of with `--github`, `null` when off (nothing is sent) |
//! | `conventions` | what the times mean: `time` says how a time is written, the sentence of the header of `export`, of the sorted entries, of `links` and of `correct` |
//! | `judged` | how many commits were judged: `linked`, the commits the sightings claim (the commits of the share of REQ-11), and `placed`, the commits a work placement places with no counted link (`null` under the unit `run`, where no placement is read; 0 included under the unit `work`). The two are never added into one figure: a sum would mix the commits tied by a link with those tied by a placement afterwards, and ties by record with ties by estimate, and could not say so (ADR-114). `states` adds up to `linked` and `placed_states` to `placed` |
//! | `states` | how many of the linked commits (the commits of the share, as `judged.linked`) are in each state: `yield`, `loss`, `pending`, `unknown`, every state written, 0 included. A link by record and a link by estimate are counted alike; the strength is each commit's `link` and the share's |
//! | `placed_states` | how many of the commits placed with no link are in each state, every state written, 0 included; `null` under the unit `run`. Each judged commit is counted in exactly one of `states` and `placed_states` |
//! | `unknown_reasons` | how many of the linked commits are `unknown` for each reason there is at least one of: `forked`, `uncounted`, `returns`, `not_in_repository`, `evidence_unreadable`, `adapter_off`, `estimate_excluded`, `defined`; `{}` when none is unknown. They add up to `unknown` of `states` |
//! | `placed_unknown_reasons` | the same for the commits placed with no link, adding up to `unknown` of `placed_states`; `null` under the unit `run` |
//! | `shadowed_rows` | each row an earlier row covers, `row` and `by` (the row that holds wherever it does): it never gives its own state, but can still end the reading as `unknown`, as an exact ref under an earlier prefix row does when the ref is missing |
//! | `commits` | each commit linked to a run, judged, and under the unit `work` each commit placed with no link (its `link` and `run` `null`, ADR-114), in the order of the commits: its `commit`; its `run` (`session`, `run` and `calls` true, or, for a run the ledger has no calls of, `seen` and `calls` false); `link` (`record` or `estimate`, the strength of the link); `followed` (where following the replacements ended: `stands`, `forked`, `uncounted` or `returns`); `now` (the commit that stands now, `null` when it cannot be followed); `state`; `basis`; `rows`, each row read, in order; `work`, its place on the axis of work (`null` under the unit `run`; below); and `counted`, whether it counts in the part of its piece of work (`null` under the unit `run`) |
//! | `basis` | what decided the state: `kind` (`not_followed`, with `stopped` (`forked`, `uncounted` or `returns`: the `followed` of the commit) and `at`; `not_in_repository`, with `at`; `presence_unreadable`, with `at` and `reason`; `row`, with `row`; `evidence_unreadable`, with `row` and `reason`; `adapter_off` and `estimate_excluded`, with `row`; or `otherwise`) |
//! | `rows` (of a commit) | each row read: its `row` (the index in the definition), its `condition` (`evidence` `reachable` with `ref` or `ref_prefix`, `reverted` with `ref`, or `pull_request` with `state`), its `answer` (`holds`, `does_not_hold`, `unreadable` or `off`) and, when it holds, the `strength` of what it holds on (`record` or `estimate`) or, when unreadable, its `reason` |
//! | `totals` | a `<scope>` over every call of the range: what `report` gives for the same range and `--prices` |
//! | `parts` | the calls of each part by the state of their run: `yield`, `loss`, `pending`, `unknown`, `mixed` (a run whose commits differ in state), `no_link` (a run with no linked commit, in a session the ledger holds a commit sighting of) and `not_observed` (a run with no linked commit, in a session the ledger holds no commit sighting of), each a `<scope>`; the seven add up to `totals` |
//! | `runs` | each run that has a call, in the order of the runs of `report`: its `session`, `run`, the `part` it is in and its `<scope>` members; the runs of a part add up to that part |
//! | `work` | `null` under the unit `run`; under the unit `work`, what came of each piece of work: `parts`, `works`, `commits_by_place` and `estimates_passed_over` (below) |
//! | `kinds` | `null` without `--rules` or `--rules-template`; with one, `rules` (`id`, `version`, `date`, `sha256`), `by_kind` and `calls_by_kind` (below) |
//! | `unreadable_records` | records of unreadable input the ledger holds, as in `report` |
//! | `damaged_files` | the files of the ledger that could not be read, as in `report` (see "Damaged files"); with `--rules` it counts the label files too |
//! | `cost` | as in `report` |
//!
//! Figures under definitions of another `id`, `version` or `sha256` are not to be
//! put against each other (REQ-32). The exit code is 0 whatever is found.
//!
//! With `--rules <FILE>` or `--rules-template <NAME>`, rules of
//! classification as `classes` reads them (`--rules` is the option `classes`
//! has; the template is `--rules-template`, since `--template` is the
//! definition's; the two are not given together), the ledger is read once for
//! the judgement and the classification together, and `outcomes` also counts
//! the commits
//! of each state by the kind of work of their run (REQ-26): each kind the rules
//! list, `unclassified`, `mixed` for a run whose calls are of several kinds, and
//! `no_calls` for a commit whose run has no call in the range. The counts of all
//! kinds add up to `states`; `placed_states` is not in them, since a commit
//! placed with no link has no run and so no kind. It also splits the calls of each kind of work
//! (each kind the rules list, then `unclassified` and `not_observed`, the place
//! of a call whose kind a row could not be read against, see `classes`; a call
//! has one kind, so there is no `mixed` here) by the outcome part of their run, with the tokens
//! and cost of each, so that the outcome yield of a kind (REQ-26) is its
//! `yield` part, under the definition the output names. The parts of a kind add
//! up to that kind's calls in `classes` for the same range and rules, and all
//! the kinds' parts add up to `parts`. The text writes them after the counts,
//! under `calls by kind and by the state of their run:`, each kind's parts
//! labelled as `parts` is. In the JSON it is `kinds`, `null` without the option:
//! `rules` (`id`, `version`, `date`, `sha256`), `by_kind`, a count of each state
//! for each kind, and `calls_by_kind`, for each kind an object with one member
//! for each part (`yield`, `loss`, `pending`, `unknown`, `mixed`, `no_link`,
//! `not_observed`), each the figures of those calls written as in `links`.
//! With `--sorted` the calls themselves are written, one line each, with the
//! part of their run and the commits it is linked to (see "`--sorted`").
//!
//! ### Under the unit `work`
//!
//! A definition of unit `work` tells what came of each piece of work (REQ-40,
//! ADR-111), beside the parts of the runs, which are written as they are under
//! the unit `run`. A piece of work spans sessions, so `--session` is refused
//! with it, as a usage error (exit code 2), before the ledger is opened, with
//! `--rules` and `--sorted` as without them: the core's reading of the
//! outcomes and of the classed outcomes refuses one session under the unit
//! `work` itself, before it reads anything.
//!
//! - **The place of a commit.** A linked commit is in the piece of work of the
//!   tool calls that made it. A tool call made it when a claim of the commit's
//!   link is as strong as the link (ADR-61) and rests on an entry added to a
//!   journal in the call's span: the evidence `named_and_added`, `added_only` or
//!   `added_in_failed_call`, as `links` names it. A claim that rests on the
//!   output alone (`named_only`) made nothing: a call that prints a hash, as
//!   `git log` does, did not make the commit. Each such tool call is placed as
//!   the place of every call is (see `report --by work`), by its session, its
//!   id and the run of the link: through the route to the prompt it was made in,
//!   or to the instruction its subagent's run answers (ADR-109), reading the
//!   work placements of that prompt and never a placement of a call (ADR-110).
//!   The commit is in a piece of work when every tool call that made it is in
//!   that one, with the tie `estimate` when any of them is placed by a work
//!   placement of basis `estimate`, and `record` otherwise. Else it is in none,
//!   with a reason: `linked_by_correction` (a correction made the link, which
//!   has no claim), `maker_not_in_span` (every claim as strong as the link
//!   rests on the output alone: a hook input with no tool call id, or a call
//!   whose journal could not be read), `makers_disagree` (the tool calls that
//!   made it are in different places), or the reason of the one place its
//!   makers reached, by the word a line's `work` gives it (`run_start_not_seen`,
//!   `placed_none`, say). No commit is placed by a time, a session or an order.
//! - **The commits counted.** The definition's one switch `estimates` decides
//!   what is counted by what it lets through. Under `excluded` the links are
//!   records only, and a work placement of basis `estimate` decides nothing:
//!   the place of each tool call that made a commit, of each commit sighting
//!   and of each call of the range is read without it, at the last placement
//!   of another basis in its chain (a withdraw among them; the call's own
//!   before its prompt's), or at the place under them (the stamp and the
//!   route) when there is none. A placement of basis `stated` or `test` still
//!   acts, also when an estimate follows it. Under `counted` the placement
//!   acts, and the commit's tie says it is an estimate's. So a commit placed
//!   in a piece of work counts in its part, whichever the switch. There is no
//!   switch of its own for the basis `test`, which is summed in `record` and
//!   read apart on each line.
//! - **The part of a piece of work.** The state of its counted commits when
//!   they share one (`yield`, `loss`, `pending`, `unknown`); `mixed` when they
//!   are in two or more; `no_link` when none is placed and the ledger keeps a
//!   commit sighting of a tool call placed in it (a Bash call that printed a
//!   hash, added an entry or met a journal it could not read: something was
//!   looked for, and no commit was placed), also when that sighting's commit
//!   is linked but placed outside every piece of work (`makers_disagree`,
//!   `maker_not_in_span`); and `not_observed` otherwise. A
//!   Bash call that saw nothing keeps no sighting (ADR-75), so a piece of work
//!   that made no commit is `not_observed`, not 0 and not `loss`: nothing says
//!   that it made none. `unknown` is only the state of the commits, and
//!   `estimate_excluded` only the reason of a commit's `unknown`. A statement
//!   of `work say` is never read into a part.
//! - **The cost.** Each call carries the part of the piece of work its place is
//!   in, read under the switch as its commits are, in the tie of that place,
//!   and is never split among the commits. Under `counted` that is the place
//!   `report --by work` sums; under `excluded` a call a placement of basis
//!   `estimate` put in a piece of work is read where its commits are, so its
//!   cost is in the part of the piece of work the commit it made counts in. A
//!   call in no piece of work is under its reason. The parts in their two ties
//!   and the calls in no work add up to `totals`, and the two ties are never
//!   added into one figure (ADR-110). The ties of each piece of work in
//!   `work.works` are counted with the same reading, so the rows of a part
//!   add up to it in each tie; under `counted` they are also those of its
//!   group in `report --by work` for the same range and `--prices`, and under
//!   `excluded` they can differ from that group.
//!
//! In the JSON, `work` is `{"parts":…,"works":[…],"commits_by_place":…,
//! "estimates_passed_over":…}`:
//!
//! | member of `work` | meaning |
//! |------------------|---------|
//! | `parts` | the calls of each part of work, every part written, `yield`, `loss`, `pending`, `unknown`, `mixed`, `no_link` and `not_observed`, each `{"record":<scope>,"estimate":<scope>}`; then `outside` and `no_prompt`, the calls in no piece of work by the `part` a line's `work` gives them, each an object with a `<scope>` for each reason there is a call of, named by the `reason` a line's `work` writes for the same place (see `--format json`; `{}` when there is none) |
//! | `works` | each piece of work a call or a commit of the range is placed in, as `parts` reads the places, and each group of `report --by work` for the same range, in the order of the ids: `work`, its id; `part`; and `record` and `estimate`, the `<scope>` of its calls in each tie, counted as `parts` counts them. The rows of a part, each tie apart, add up to that part of `parts` |
//! | `commits_by_place` | `groups`, how many commits are placed in a piece of work; `outside`, how many its makers put in none, for each reason of the makers there is one of (`{}` when none is); and `placed`, how many their own work placement put in none, never added into `outside`: `placed_none`, by basis (`estimate`, `stated`, `test`, each written, 0 included), and `placement_broken`, those whose own placements are not one chain |
//! | `estimates_passed_over` | `null` under a definition whose `estimates` is `counted`; under `excluded`, what a work placement of basis `estimate` would have placed otherwise had the definition counted estimates (ADR-117): `{"commits":{"linked":<n>,"unlinked":<m>},"calls":<scope>}`, the linked commits, the commits with no counted link (those a reader of transcripts sends, which are on no line under `excluded`) and the calls of the range whose place, read with estimates counted, is in another piece of work, or in one where the switch leaves it in none, or the reverse. A place that keeps its piece of work, whatever its tie, and one in none under both readings, whatever the reasons, is not counted. Every member is written, 0 included. The counts are beside the judgement: no state, part, tie or count of `commits_by_place` moves for them, and they are added into no figure. A link only an estimate would make is not counted here: `links` names each such commit (`estimate_not_counted`, `correction_not_counted`) |
//!
//! The `work` of a commit in `commits` is `{"part":"groups","work":"<id>",
//! "tie":"record" | "estimate"}`, or `{"part":"outside","reason":"<reason>"}`;
//! `link`, beside it, is the strength of the link, and the two are not one
//! figure: a commit linked by a record can be placed by an estimate. The text
//! writes the place of each commit under its rows (`in work issue-12 by
//! record`, with `, not counted` when it does not count), and, after the
//! totals and before the parts of the runs, the parts of work under `work
//! parts (each tie apart, never added into one figure):`, each piece of work
//! as `work <id>: <part>` with its two ties, and the line `commits placed in a
//! piece of work: <n>; in none: <reason> <n>, …; by its own work placement:
//! placed_none (<basis>) <n>, placement_broken (commit) <n>`; after it, when
//! anything was passed over, `passed over by estimates excluded: commits
//! linked <n>, with no link <m>; calls <k>; a definition with "estimates":
//! "counted" counts them`, with the figures of those calls under it. The top
//! of the text also says so, right after `estimates: excluded (records only)`,
//! with no figure: `estimates passed over: counted on the line "passed over by
//! estimates excluded" below the work parts (work.estimates_passed_over)`
//! (ADR-118); under `counted`, under the unit
//! `run`, and when nothing was passed over, the top has no such line. Before the
//! counts of the states, `commits judged: <n> linked, <m> placed with no
//! link` gives `judged` (under the unit `run`, `commits judged: <n> linked`);
//! after them, a line `<state> (placed with no link): <n>` for each state
//! gives `placed_states`, and after `unknown by reason`, `unknown by reason
//! (placed with no link):` gives `placed_unknown_reasons`, written as
//! `unknown by reason` is. The placed lines are written under the unit `work`
//! only.
//!
//! ## `measure --definition <FILE> | --template <NAME> [--session <ID>] [--repository <DIR>] [--github <OWNER/NAME>]`
//!
//! Judges first whether the figures of the range can be trusted, and only
//! when they can, reports the yield as a set (REQ-28, REQ-29). The commits are
//! judged as `outcomes` judges them, under the same definition, repository and
//! `--github`; no price table is read, because the yield is over the cost the
//! provider reported (ADR-26). A definition to start from is printed with
//! `outcomes --template <NAME> --print`.
//!
//! The checks come first, and the output always holds them: the calls of the
//! range, the calls the two paths disagree on (what `reconcile` answers no
//! for, ADR-30) and the share of comparable calls that agree, the calls with no
//! token count and with no reported cost, the unreadable records, the commits
//! judged and how many of them are linked on an estimate, and the reported cost
//! of the range with the part of it in runs not settled (`unknown`, `mixed`,
//! `no_link` and `not_observed`: a run no commit is linked to is not settled,
//! whether a sighting of its session was seen or not; the text names the same
//! four, `no_link` and `not_observed` written with a space). The figures are trusted under the bounds of version 1 when no
//! call is one the paths disagree on, nothing is absent or unreadable, a commit
//! is judged, and at most one tenth of the commits judged rest on an estimate
//! and of the reported cost is not settled: one tenth is the most what the
//! checks cannot vouch for may move a yield. When they are not, `measure` says
//! each reason (`no_calls`, `paths_disagree`, `tokens_absent`, `cost_absent`,
//! `unreadable_records`, `nothing_judged`, `estimate_links`, `no_cost`,
//! `unsettled`) and gives no yield, and the exit code is 1. The reasons are
//! listed together: a range with no call and unreadable records says both
//! `no_calls` and `unreadable_records`. `paths_disagree` of a range whose calls
//! the events hold none of says so in `events` (ADR-115): none was listened to,
//! or every one was lost; the calls and tokens of the transcripts are read in
//! `report`. The checks of classification (the share
//! of calls unclassified, the agreement of classification, the version of the
//! rules) are outside the bounds of version 1: `measure` takes no rules and
//! gives no yield by kind (ADR-84).
//!
//! What withholds a measure for being unreadable is what the range could have
//! held (ADR-84). A measure of the whole ledger is withheld by every unreadable
//! record and every damaged file of the ledger, since any of them could have held
//! a call. A measure of one session (`--session`) is withheld only by the
//! unreadable records that name that session; the unreadable records that name
//! no session, and the damaged files, could have held a call of any session, so
//! they are told beside the measure, separately, and do not withhold it. The
//! checks give the two counts apart (`unreadable_records` and
//! `unreadable_beside`), and the text says in each line what the count does.
//!
//! The set is the yield over the reported cost (the reported cost of the runs
//! whose commits are a `yield` over that of the range), the yield over the four
//! kinds of tokens summed and over output tokens beside it, since cache reads
//! dominate the count of tokens and are priced far lower (ADR-26), the
//! baseline, which is none kept (ADR-25: there are not yet enough linked
//! sessions of real work under one definition to tell a level from its spread),
//! the spread over sessions (the lowest and highest yield of a session over its
//! reported cost), and the counts of commits, sessions and calls it rests on.
//! A share is written as its two numbers, exactly, and a share over nothing has
//! no value (REQ-31). Figures under definitions of another `id`, `version` or
//! `sha256` are not to be put against each other (REQ-32).
//!
//! The above is the measure of a definition of unit `run`, which bundles the
//! calls by run. Under a definition of unit `work` (ADR-111), `measure`
//! measures by piece of work (ADR-119), over the whole ledger only:
//! `--session` is refused before anything of the ledger is read, with exit
//! code 2, since a piece of work spans sessions. The commits are placed in
//! pieces of work and judged as `outcomes` places and judges them under the
//! same definition, the commits placed with no link included and counted
//! apart; a file `place_damaged_files` counts (ADR-109, ADR-112) that could
//! not be read withholds the measure, counted with the unreadable records, and
//! a work mark cut from its chain or a work declaration file that could not be
//! read, which decide no place, is told beside it. The checks are those of the range above, with the
//! linked commits and those on an estimate, the commits placed with no link
//! and those tied by an estimate, the calls outside any piece of work and with
//! no prompt id, the reported cost tied to a piece of work by an estimate, and
//! the reported cost not settled by work (tied by record to a piece of work
//! whose part is `unknown`, `mixed`, `no_link` or `not_observed`, or outside
//! any piece of work); the calls and the cost in pieces of work open now, the
//! work marks cut from their chain and the declaration files told beside, and
//! what a definition that
//! excludes estimates passed over are written with no bound. The figures are
//! trusted under the bounds `work-1` when nothing of the range fails as above,
//! a commit is judged (linked or placed), and at most one tenth of the linked
//! commits are on an estimate, of the placed commits tied by one, of the calls
//! are outside any piece of work, of the calls have no prompt id, of the
//! reported cost is tied by an estimate and of the reported cost is not settled
//! by work; the reasons are those of the range in the words above, with
//! `nothing_judged` when no commit is linked or placed, and `estimate_placed`,
//! `outside_work`, `no_prompt_id`, `estimate_ties` and `unsettled_work`. The
//! cost not settled by run (`unsettled`) is not a check of this unit. The set
//! is read on the record tie only, since record and estimate are never added
//! into one figure (ADR-110): the yield over the reported cost tied by record
//! to pieces of work of part `yield`, the same over tokens, the tokens and the
//! reported cost of the range beside the number of every piece of work of
//! part `yield`, with a call or not (never divided), the spread over those
//! with a call tied by record (those with none counted apart, never as 0),
//! and each piece of work with a call: its part, whether it is open now, and
//! its calls, tokens and cost in each tie apart (the estimate tie not counted
//! under a definition that excludes estimates). No baseline is kept.
//!
//! ```text
//! $ tokenprobe --ledger ledger measure --template default-branch
//! ledger: ledger (from argument)
//! session: all
//! definition: default-branch version 1 (2026-12-13, sha256 <64 hex digits>)
//! estimates: excluded (records only)
//! judged at: 2026-12-14T10:00:00Z
//! github: off (nothing sent)
//! bounds: version 1: ...
//! checks:
//!   calls: 76
//!   calls the two paths disagree on: 0
//! ...
//! trusted: yes
//! yield over the reported cost: 0.4995 (0.025814 of 0.05168)
//! ...
//! ```
//!
//! With `--json` it is one object (`v` 1), `MeasureOutput` in
//! `src/cli/output/measure.rs`. A share is written as its two numbers and
//! nothing else, `numerator` and `denominator`, as `reconcile` and `links`
//! write a share of counts: the two numbers are the figure, and no quotient is
//! made of them. A share of counts has two JSON integers, a share of costs two
//! decimals, each a JSON text exactly as summed. A share over nothing is
//! `null`. The text says the quotient beside the two numbers, to read; it is made
//! there only.
//!
//! | member | meaning |
//! |--------|---------|
//! | `v` | the version of the document, 1 (see Compatibility) |
//! | `ledger` | where the ledger is (`path`) and which rule decided it (`from`) |
//! | `session` | the session asked for, or `null` for all |
//! | `definition`, `estimates`, `judged_at`, `github`, `conventions` | as in `outcomes` |
//! | `bounds` | what the figures are trusted under: its `version` (`1` under a definition of unit `run`, `work-1` under one of unit `work`, which tells the two forms of the document apart) and `share_at_most`, a share of counts (1 of 10 as `numerator` 1 and `denominator` 10): the most each share the bounds limit may be |
//! | `checks` | `null` under a definition of unit `work`, whose checks are in `checks_by_work`. Otherwise what the measurement shows: `calls` in the range; `disagreeing` (calls the two paths disagree on); `agreement` (a share of counts: the comparable calls that agree, `null` when none can be compared); `tokens_absent` and `cost_absent` (calls with no token count and with no reported cost); `unreadable_records` (the unreadable records that withhold a measure of the range: of the whole ledger every one and every damaged file, of a session its own); `unreadable_beside` (those that are told beside it and do not withhold it: of a session the records of no session and the damaged files, and 0 for the whole ledger); `commits_judged` (the linked commits judged, `judged.linked` of `outcomes`: `measure` under the unit `run` judges no commit placed with no link); `estimate_links` (of them linked on an estimate); `cost` (the reported cost of the range, a decimal text); `unsettled_cost` (the part of it in runs not settled: `unknown`, `mixed`, `no_link` and `not_observed`, a decimal text) |
//! | `checks_by_work` | written only under a definition of unit `work`: what the measurement shows by piece of work. `calls`, `disagreeing`, `agreement`, `tokens_absent`, `cost_absent`, `unreadable_records` (every unreadable record and damaged file, the files `place_damaged_files` counts (ADR-109, ADR-112) that could not be read among them), `unreadable_beside` (0: the whole ledger), `commits_judged` and `estimate_links` and `cost` as in `checks`; `commits_placed` (the commits placed with no link judged, `judged.placed` of `outcomes`, never added to `commits_judged`) and `estimate_placed` (of them tied by an estimate); `calls_outside_work` (outside any piece of work for a reason other than a missing prompt id) and `calls_no_prompt`; `estimate_tie_cost` (the reported cost tied to a piece of work by an estimate, a decimal text; `null` when the definition excludes estimates, which counts none); `unsettled_work_cost` (the reported cost not settled by work, a decimal text); `calls_in_open_work` and `cost_in_open_work` (in pieces of work open now, with no bound); `work_damaged_files` (work marks cut from their chain and work declaration files that could not be read, told beside, with no bound); `estimates_passed_over` (`commits_linked`, `commits_unlinked` and `calls` a definition that excludes estimates passed over, with no bound; `null` when it counts them) |
//! | `damaged_files` | the files of the ledger that could not be read, as in `report` (see "Damaged files"): their `count` and the files; whether they withhold the measure or are told beside it is in `checks` (`checks_by_work`) |
//! | `trusted` | whether the figures can be trusted; `false` gives exit code 1 |
//! | `reasons` | why they cannot, empty when trusted: each reason has a `kind` (`no_calls`, `paths_disagree`, `tokens_absent`, `cost_absent`, `unreadable_records`, `nothing_judged`, `estimate_links`, `no_cost`, `unsettled`) and what was found: `calls` (`paths_disagree`, `tokens_absent`, `cost_absent`), `count` (`unreadable_records`), `links` and `judged` (`estimate_links`) or `share` (`unsettled`, a share of costs: the reported cost not settled over the reported cost of the range); the others have no more members. `paths_disagree` also has `events` (`none_received`; its values may grow) only when the events hold no call of the range. Several reasons are listed together, in this order of kinds. Under a definition of unit `work` the kinds are, in this order, `no_calls`, `paths_disagree`, `tokens_absent`, `cost_absent`, `unreadable_records`, `nothing_judged` (no commit linked or placed), `estimate_links`, `estimate_placed` (`placed` and `judged`), `outside_work` and `no_prompt_id` (`calls` and `of`, the calls of the range), `no_cost`, `estimate_ties` and `unsettled_work` (`share`, a share of costs over the reported cost of the range); `unsettled` is not among them |
//! | `measure` | `null` when the figures cannot be trusted, and always under a definition of unit `work`, whose measure is in `measure_by_work`. Otherwise: `yield` (a share of costs, the reported cost of the runs whose commits are a `yield` over the reported cost of the range), `four_summed` and `output_only` (shares of counts, the same over the four kinds of tokens summed and over output tokens; `null` when no call of the range has the token), `baseline` (`not_kept`), `spread` (over the sessions: `sessions_with_share`, `sessions_without_share`, and `lowest` and `highest`, shares of costs, `null` when no session has a reported cost) and `counts` (`commits`, `sessions` and `calls` it rests on) |
//! | `measure_by_work` | written only under a definition of unit `work`: `null` when the figures cannot be trusted. Otherwise, each read on the record tie: `yield` (a share of costs, the reported cost tied by record to pieces of work of part `yield` over the reported cost of the range), `four_summed` and `output_only` (shares of counts, the same over tokens), `baseline` (`not_kept`), `per_yielded_work` (`tokens` and `cost` of the range, and `works`, every piece of work of part `yield`, whether or not a call of the range is tied to it and by either tie, never divided; `null` when there is none), `spread` (over the pieces of work of part `yield` with a call tied by record: `works`, how many they are, `works_without_record_call`, the pieces of work of part `yield` with none, which have no figure to spread and are not among the lowest and highest, and `lowest_cost`, `highest_cost`, `lowest_tokens` and `highest_tokens` tied by record, `null` when no piece of work of part `yield` has a call tied by record), `works` (each piece of work with a call: `work`, `part` as `outcomes` names it, `open`, and `record` and `estimate`, each with `calls`, `tokens` and `cost`; `estimate` is `null` when the definition excludes estimates, which counts none) and `counts` (`commits_linked`, `commits_placed`, `works` and `calls`) |
//! | `currency` | the currency of the reported cost, `usd` |
//! | `notice` | the sentence every measure carries: the reported cost is not a bill |
//!
//! Under a definition of unit `run` the members `checks_by_work` and
//! `measure_by_work` are not written, so its document is the one written
//! before; `v` stays 1 (ADR-93): a reader that does not know the two members
//! ignores them, and no member a release carried changes its meaning or type.
//!
//! ## `label --session <ID> <LABEL>`
//!
//! Gives a session a word for its kind of work, such as `fix` or `research`,
//! which a rule of `classes` can name (REQ-22). The session is named by the
//! option `--session`, as `correct` names it, and the word is the one argument.
//! A label is a new fact that follows the last label of the session, which is the
//! one the session has;
//! nothing is changed or removed. The session must be one the ledger has a call
//! of, and the word follows the rules of an id. The ledger must be there already
//! (see "Where the ledger lives"), and the session and the word are checked
//! before it is opened. Labels are kept as corrections
//! are (see [`infra::fact_store::files`]): one chain for each
//! session, and two commands that label one session at once are told `already`
//! when they say the same and are refused otherwise.
//!
//! ```text
//! $ tokenprobe --ledger ledger label --session sess_01 fix
//! ledger: ledger (from argument)
//! label kept: the session sess_01 is labelled fix
//! made at: 2026-12-13T10:00:00Z
//! ```
//!
//! With `--json` the output is one document, `LabelOutput` in
//! `src/cli/output/classes.rs`: `{"v":1,"ledger":…,"kept":"new" | "already",
//! "conventions":{"time":"RFC 3339 in UTC: …"},"label":{"key","session","label",
//! "follows","made_at"}}`, `follows` being the key of the label it follows, or
//! `null` for the first, and `made_at` the time the label was made, RFC 3339 in
//! UTC, as `conventions.time` says.
//!
//! ## `work start <ID> [--label <WORD>] | continue [<ID>] | stop | status | declare <ID> | place | say <ID> done|dropped | export`
//!
//! ```text
//! tokenprobe work start <ID> [--label <WORD>] [--session [<ID>] | --worktree]
//! tokenprobe work continue [<ID>]            [--session [<ID>] | --worktree]
//! tokenprobe work stop                       [--session [<ID>] | --worktree]
//! tokenprobe work status                     [--session [<ID>] | --worktree]
//! tokenprobe work declare <ID> [--label <WORD>]
//! tokenprobe work place --writer <NAME> [--batch <ID>] [--key <KEY>]
//!     --session <ID> (--prompt <ID> | --call <REQUEST_ID>)
//!     (--work <ID> | --none | --withdraw) --basis estimate|stated|test [--method <ID>]
//! tokenprobe work place --stdin --writer <NAME> [--batch <ID>]
//! tokenprobe work say <ID> done|dropped
//! tokenprobe work export [--definition <FILE> | --template <NAME>] [--repository <DIR>] [--github <OWNER/NAME>]
//! ```
//!
//! Names a piece of work, so that the calls made for it are bundled into one
//! unit and reported together by `report --by work` (REQ-40, ADR-106). The id
//! is yours: an issue key, a task name. A piece of work is not a session and
//! not a run: it holds the prompts submitted while it was open in their scope,
//! over as many sessions and days as that takes, and a session may hold several.
//!
//! - A mark applies to a **scope**: a worktree (the prompts of every session
//!   submitted in it), which is the scope of the directory the command runs in
//!   when no option is given, or one session, with `--session <ID>`. `--session`
//!   without an id takes the session the variable `CLAUDE_CODE_SESSION_ID` names
//!   and is refused where it is not set (the variable was seen in the environment
//!   of the agent's hooks; whether a command the agent runs through its shell
//!   sees it was not observed). A scope has one piece of work
//!   open: `start` closes the one that was open, `stop` closes it, and `continue`
//!   opens the one named again, or without an id the one the last `stop` closed.
//!   The marks of a scope are one chain, kept as labels are.
//! - **A mark reaches the prompts submitted after it.** The hook of
//!   `setup --print` stamps each prompt, when it is submitted, with the work
//!   open in the scope of its session and in the scope of its worktree, and with
//!   the work the variable `TOKENPROBE_WORK` of the agent's environment names.
//!   A prompt already submitted keeps its stamp: a mark this command makes
//!   while a prompt runs starts with the next one, even when the agent runs it
//!   through its shell. Without the hook no prompt is stamped, and every call is
//!   outside any work, as `submission_not_seen`.
//! - **An agent marks the prompt it is working in through the tools of
//!   `tokenprobe mcp`** (below; ADR-112), not through this command: a mark a
//!   tool makes is in the same chain of its scope, and also reaches, as a
//!   whole, the prompt the tool call was made in.
//! - When the sources name different work for one prompt (the worktree has one
//!   open and the session another, say), the prompt is in neither, and
//!   `report --by work` lists it. No source is ranked above another.
//! - A work has one label, the one its `start` or its `work declare` gave: a
//!   `start` of an id a start or a declaration made known, with another label,
//!   is refused. A `stop` with nothing open, a `continue` of an id no `start`
//!   declared (a declaration does not count), and a `continue` without an id
//!   when the scope's last mark is not a `stop`, are refused. A refused mark
//!   writes nothing and exits with 2.
//! - A prompt already submitted, or a call whose route reached no prompt, is
//!   put in a piece of work afterwards with `work place` (below), never by a
//!   mark of this command.
//!
//! ```text
//! $ tokenprobe --ledger ledger work start issue-12 --label fix
//! ledger: ledger (from argument)
//! work mark kept: the work issue-12 is started in worktree 3f2a9c0b1d4e
//! label: fix
//! made at: 2026-12-17T10:00:00Z
//! reaches: the prompts of the scope submitted after this mark; a prompt already submitted keeps its stamp
//! ```
//!
//! With `--json` the output of `start`, `continue` and `stop` is one document,
//! `WorkOutput` in `src/cli/output/work.rs`: `{"v":1,"ledger":…,"kept":"new" |
//! "already","conventions":{"time":…},"mark":{"key","scope":{"kind","id"},
//! "says":"start" | "continue" | "stop","work","label","made_at","made_in",
//! "tool_call"},"closed","reaches":"prompts_submitted_after"}`. `work` is
//! `null` for a stop, `label` when the start gave none, `made_in` when the
//! environment named no session, `tool_call` for a mark of the `work` command
//! (for a mark of one of `tokenprobe mcp`'s tools it is `{"call","run"}`, the
//! id of the tool call and `"main"` or `{"agent":<id>}`, and `made_in` is that
//! call's session), and `closed` when the mark closed no work. A worktree is written as
//! the 64 characters of the SHA-256 of the path of its top directory; the path
//! is not kept. `status` writes `WorkStatusOutput`: `{"v":1,"ledger":…,"scope",
//! "open","last_stopped","stated","marks","open_scopes":[{"scope","work","label"}],
//! "damaged_files"}`, `open` and `last_stopped` being `{"work","label"}` or
//! `null`. `stated` is the last work statement (see `work say`) of the work in
//! `open`, else of the one in `last_stopped`: `{"work","last"}`, `last` being
//! `{"says","made_at"}`, `null` when the work has no statement, or `"broken"`
//! when its statements are not one chain; `stated` is `null` when the scope
//! names neither, and the text writes it as `last statement of <ID>: …`.
//! `damaged_files` counts the work mark files, then the work declaration
//! files, then the work statement files, that could not be read, `count` and
//! `files` of `path` and `reason`; a piece of work whose declaration file is
//! one shows no label from it.
//!
//! ### `work declare <ID> [--label <WORD>]`
//!
//! Makes a piece of work known without a scope (a work declaration, ADR-110):
//! it opens and closes nothing, stamps no prompt and decides no place. It
//! does three things only: the work becomes one `work place` can put prompts
//! and calls in, it gets the label given, and it is listed among
//! `work_without_calls` of `report --by work` while it has no call in range. A
//! `continue` does not read it: work only declared cannot be continued. A
//! piece of work is declared once: the same declaration again, with the same
//! label or with none both times, is already kept and writes nothing; one with
//! another label, or the declaration of an id a `start` made known with another
//! label, is refused, writes nothing and exits with 2. With `--json` the output
//! is `WorkDeclareOutput`: `{"v":1,"ledger":…,"kept":"new" | "already",
//! "conventions":{"time":…},"work","label","declared_at"}`.
//!
//! ```text
//! $ tokenprobe --ledger ledger work declare issue-12 --label fix
//! ledger: ledger (from argument)
//! work declaration kept: the work issue-12 is declared; it opens and closes nothing
//! label: fix
//! declared at: 2026-12-17T10:00:00Z
//! ```
//!
//! ### `work place`
//!
//! Puts a prompt or a call in a piece of work afterwards, or in none, or
//! withdraws what was put (a work placement, ADR-110). It is a fact received
//! and kept as it is said: tokenprobe compares no time and computes no
//! estimate. A tool that ties calls to work by their times computes the
//! estimate and sends it here, naming its method. A placement changes no stamp
//! and no record of the route: the line of a call writes both the place that
//! holds and the place without placements.
//!
//! - **Subject.** `--session` with `--prompt <ID>` names a prompt, and every
//!   call whose route reaches it (a call of the main run by its prompt id, a
//!   call of a subagent's run through the instruction it answers). `--session`
//!   with `--call <REQUEST_ID>` names one call, which is how a call whose route
//!   reached no prompt (`run_start_not_seen`, say, or `no_prompt`) is placed.
//!   The session must be the call's: a response copied into the records of
//!   another session is the same call, and a placement sent with the other
//!   session is refused (`call_session_differs`). A subject the ledger does not
//!   hold is refused (`unknown_prompt`, `unknown_call`).
//! - **What it says.** `--work <ID>`, a piece of work a `start` or a
//!   `work declare` made known (else `undeclared`); `--none`, in no piece of
//!   work; or `--withdraw`, back to the place without placements. A withdraw
//!   with nothing to withdraw is refused (`nothing_to_withdraw`), and a withdraw
//!   after a withdraw is already kept, whatever its writer or basis.
//! - **Basis.** `--basis estimate` (a tie made by comparing times; `--method
//!   <ID>`, the id of the method that made it, is required, else
//!   `method_missing`), `stated` (said by a person or an agent) or `test`
//!   (put in to check the tool). The basis decides the tie of a group a call
//!   is summed in: `estimate` is summed in `estimate`, the others in `record`.
//!   No basis ranks above another.
//! - **Writer, batch and key.** `--writer <NAME>`, required, names whoever sends
//!   the placements, and `--batch <ID>` names a send; both are kept with each
//!   placement and written on the line. `--key <KEY>` is the sender's name for
//!   one send, over the whole ledger: the same send again under the same key
//!   (the same subject, saying, basis, method and writer) is already kept and
//!   writes nothing, and another send under it is refused (`key_differs`). A
//!   placement without a key is a new fact each time it is sent, so sending the
//!   same input again adds it again: give a key to what a tool may send twice.
//!   A key also keeps the last placement of the subject when the send was
//!   checked: when a send stopped after its key was written and before its
//!   placement was, sending it again writes the placement only if no placement
//!   of the subject was received since, and is refused (`key_chain_moved`) if
//!   one was, so a tool that runs again never overwrites what a person stated
//!   in between.
//! - **Order.** The placements of a subject are one chain, and the last one
//!   holds; the time a placement was received (`placed_at`) is data only. The
//!   place of a call is the last placement of the call, else the last
//!   placement of the prompt its route reached, else that prompt's stamp. A
//!   subject whose placements branch, follow one that is not there, or have a
//!   file under the subject's name that cannot be read, is not one chain: a new
//!   placement of it is refused (`chain_broken`), its calls are outside any
//!   work under `placement_broken`, and the file is counted in
//!   `place_damaged_files`. No command stops for it. An entry under a
//!   subject's directory that is not a document (a directory, say) is not
//!   such a file but an entry the layout does not allow, and stops the command
//!   that reads the placements, as for every kind of fact (see "Damaged
//!   files", ADR-85).
//!
//! One placement is written as one line of text, or with `--json` as
//! `WorkPlaceOutput`: `{"v":1,"ledger":…,"result":"kept" | "already",
//! "subject":"prompt" | "call" | "commit","session","id","says":"work" |
//! "none" | "withdraw","work","basis","method","writer","key","batch"}`, `id`
//! being the prompt id, the request id or the commit's full hash, `session`
//! `null` for a commit, which is of no session, and `work` `null` unless it
//! says a piece of work. A placement that is refused writes nothing and exits with 2, the
//! message saying why, as a refused mark does.
//!
//! ```text
//! $ tokenprobe --ledger ledger work place --writer me --session e1000000-0000-4000-8000-000000000000 --prompt p1 --work issue-12 --basis stated
//! ledger: ledger (from argument)
//! kept: the prompt p1 of the session e1000000-0000-4000-8000-000000000000 is placed in the work issue-12
//! basis: stated
//! writer: me
//! ```
//!
//! With `--stdin` every line of standard input is one placement, as one JSON
//! object; `--writer` and `--batch` hold for all of them, and `key` is given
//! per line:
//!
//! ```text
//! {"prompt":{"session":"S","prompt":"P"},"says":{"work":"issue-12"},"basis":"estimate","method":"window/1","key":"K1"}
//! {"call":{"session":"S","request":"R"},"says":"none","basis":"stated"}
//! {"prompt":{"session":"S","prompt":"P"},"says":"withdraw","basis":"stated"}
//! ```
//!
//! The lines are checked as a whole, each on what the lines before it leave
//! (the last placement of a subject, the keys used), before any is written: if
//! one line is refused, none is written. If all pass they are written in order,
//! and writing stops at a line refused as it is written (another sender wrote
//! between the check and the write) or at a store that fails; the lines after
//! it are not written. The output is JSON lines whatever `--json` says: first
//! `{"v":1,"batch":…,"writer":…}`, then one line per input line,
//! `{"line":<n, from 1>,"result":"kept" | "already" | "refused" | "not_checked"
//! | "not_written","reason":<why it was refused> | null,"detail":<git's reason>
//! | null}`, `detail` holding what git answered for `repository_unreadable` and
//! `null` for every other line, and last
//! `{"kept":n,"already":n,"refused":n,"not_checked":n,"not_written":n,"written":"all"
//! | "none" | "part"}`. When a line is refused in the check, every line still
//! says what it came to: a line that passed is `not_written`, one already kept
//! `already`, and one whose subject or key a refused line before it also names
//! is `not_checked`, since what it rests on cannot be told. `written` is `all`
//! when every line was kept or already kept, `none` when no line was written,
//! and `part` when writing stopped after some lines were written: the result
//! of each line says which. The exit code is 0 for `all` and 1 otherwise, with
//! what stopped the writing, if anything did, on standard error. Sending the
//! same input with keys again is already kept for what was written, writes
//! what was not, or is refused with `key_chain_moved` where a placement was
//! received in between. A batch is withdrawn by sending a withdraw for each of
//! its subjects. Input that is not a placement (a line that is not JSON, a
//! value that is not an id) is refused before the ledger is opened, with exit
//! code 2, and nothing is written. An empty standard input is a send of no
//! line: nothing is written, the last line says `written` `all`, and the exit
//! code is 0.
//!
//! ### `work say <ID> done|dropped`
//!
//! Says that a piece of work is done or dropped (a work statement, ADR-111).
//! It is a fact kept as it is said, after the last statement of the same work,
//! which stays: the statements of a piece of work are one chain, and the last
//! one is what was last said. It is what was said, not what came of the work:
//! no part of `outcomes`, no definition and no `report` reads it; `work
//! status` and `work export` write it beside the work. The work must be one a
//! `start` or a `work declare` made known, else the statement is refused. A
//! statement that says what the last one says is already kept and writes
//! nothing; one that says the other word is added to the chain, so `done` and
//! then `dropped` leaves `dropped` as the last. A piece of work whose
//! statements are not one chain (a statement file of it cannot be read, or two
//! follow the same one) takes no new statement. A refused statement writes
//! nothing and exits with 2, the message saying why. With `--json` the output
//! is `WorkSayOutput`: `{"v":1,"ledger":…,"kept":"new" | "already",
//! "conventions":{"time":…},"statement":{"key","work","says":"done" |
//! "dropped","after","made_at","made_in","tool_call"}}`, `after` being the key
//! of the statement it follows (`null` for the first), `made_in` the session
//! the agent's environment named (`null` when it named none), and `tool_call`
//! `null`, or, for a statement the tool `work_say` kept, the tool call that
//! made it, written as a mark's is, with `made_in` its session; for `already`
//! it is the last statement, which says the same, whoever made it.
//!
//! ```text
//! $ tokenprobe --ledger ledger work say issue-12 done
//! ledger: ledger (from argument)
//! work statement kept: the work issue-12 is said to be done
//! made at: 2026-12-18T10:00:00Z
//! a statement is what was said, kept beside the work: no outcome and no definition reads it
//! ```
//!
//! ### `work export [--definition <FILE> | --template <NAME>] [--repository <DIR>] [--github <OWNER/NAME>]`
//!
//! Writes every piece of work and every linked commit of the whole ledger as
//! data, the document `tokenprobe.works`, for another tool to read and to join
//! its own judgement to by the id of the work (REQ-40, ADR-111). It is JSON
//! Lines, written to standard output: a header, one line a piece of work, one
//! line a linked commit, and an end line; the global `--json` changes nothing.
//! It reads only, and needs a directory that is a ledger.
//!
//! With `--definition` or `--template` of the unit `work`, the commits are
//! judged as `outcomes` judges them, the links under the definition's
//! `estimates`, and each piece of work gets its part as "Under the unit `work`"
//! of `outcomes` says; `--repository` and `--github` are those of `outcomes`.
//! A definition of the unit `run` is refused (exit code 2, nothing written),
//! before the ledger is opened: the part of a piece of work is defined only
//! under the unit `work` (ADR-111), and a run's outcome is not a piece of
//! work's. Without one
//! nothing is judged: the links are those of `links` without `--estimates`
//! (records only, as a template counts them), `counted` is `null`, and every
//! part and every state is `not_judged`; a commit is placed with the work
//! placements of every basis acting, and its line's `tie` says when an
//! estimate placed it. Nothing a line of a call gives is
//! written again: the times, the cost and the count of calls of a piece of
//! work are the lines of `export --format json` or `outcomes --sorted` of that
//! `work`, summed.
//!
//! ```text
//! {"v":1,"kind":"header","format":"tokenprobe.works","ledger":{"from":"argument"},
//!  "definition":{"id":"work-default-branch","version":"1","date":"2026-12-18","sha256":"<64 hex digits>",
//!                "unit":"work","estimates":"excluded"},
//!  "conventions":{"time":"RFC 3339 in UTC: …","work":"work: the id of a piece of work, …",
//!                 "tie":"tie: record when …","outcome":"outcome.part of a piece of work: …"}}
//! {"kind":"work","work":"issue-12","label":"fix","open":false,
//!  "marks":[{"scope":{"kind":"worktree","id":"<64 hex digits>"},"says":"start","made_at":"2026-12-17T10:00:00Z"},
//!           {"scope":{"kind":"worktree","id":"<64 hex digits>"},"says":"stop","made_at":"2026-12-17T12:00:00Z"}],
//!  "stated":{"says":"done","made_at":"2026-12-18T10:00:00Z"},
//!  "statements":[{"says":"done","made_at":"2026-12-18T10:00:00Z"}],
//!  "commits":{"record":1,"estimate":0},"outcome":{"part":"yield"}}
//! {"kind":"commit","commit":"<40 hex digits>","link":"record",
//!  "work":{"part":"groups","work":"issue-12","tie":"record"},
//!  "made_by":[{"session":"e1000000-0000-4000-8000-000000000000","tool_call":"toolu_ex01",
//!              "run":{"kind":"main"},"evidence":"named_and_added"}],
//!  "counted":true,"state":"yield"}
//! {"kind":"end","works":1,"commits":1,"commits_by_place":{"groups":{"record":1,"estimate":0},"outside":{},
//!   "placed":{"placed_none":{"estimate":0,"stated":0,"test":0},"placement_broken":0}},
//!  "estimates_passed_over":{"commits":{"linked":0,"unlinked":0}},
//!  "damaged_files":{"count":0,"files":[]},"place_damaged_files":{"count":0,"files":[]},
//!  "work_damaged_files":{"count":0,"files":[]}}
//! ```
//!
//! Each line is shown on several lines here, and written on one, its members in
//! the order shown (`WorksHeader`, `WorkLine`, `CommitLine` and `WorksEnd` in
//! `src/cli/output/works.rs`):
//!
//! | line and member | meaning |
//! |-----------------|---------|
//! | `kind` | what the line is: `header` first, `work` for each piece of work, `commit` for each linked commit, `end` last |
//! | `v` (header) | the version of the whole document, 1 (see Compatibility) |
//! | `format` (header) | `tokenprobe.works` |
//! | `ledger` (header) | the rule that decided where the ledger was (`from`); its path is never written |
//! | `definition` (header) | `null` without one; else its `id`, `version`, `date`, `sha256`, `unit` and `estimates` (`excluded` or `counted`) |
//! | `conventions` (header) | what the members mean: `time`, as in every document; `work`, the id of a piece of work; `tie`, the tie of a commit's place and its link; `outcome`, the part of a piece of work and the place of a commit |
//! | `work` (work) | the id of the piece of work: the same value as the `work` of a line of `export --format json` and of `outcomes --sorted`, of a group of `report --by work`, of `work status` and of `outcomes`' `work.works`. Every piece of work a `start` or a `work declare` made known, a call is placed in or a commit is placed in has one line, in the order of the ids, whether or not a call or a commit is placed in it |
//! | `label` | the word its `start` or its declaration gave it, `null` when none |
//! | `open` | whether a scope has it open now |
//! | `marks` | each work mark that opens it or closes it, in every scope, in the order of the scopes and of each chain: `scope` (`kind`, `worktree` or `session`, and `id`), `says` (`start`, `continue` or `stop`) and `made_at` |
//! | `stated` | the last work statement: `{"says","made_at"}`, `null` when it has none, or `"broken"` when its statements are not one chain |
//! | `statements` | every statement of its chain, in order, `says` and `made_at`; none when they are not one chain |
//! | `commits` (work) | how many linked commits are placed in it, by the tie of their place: `record` and `estimate` |
//! | `outcome` | `{"part":<its part>}`: a state, `mixed`, `no_link` or `not_observed` with a definition, `not_judged` without one. A statement is never read into it |
//! | `commit` | the commit by its full hash, as `links` writes it |
//! | `link` | the strength of its link to its run, `record` or `estimate` (ADR-61) |
//! | `work` (commit) | its place, as `commits[].work` of `outcomes` writes it: `{"part":"groups","work","tie"}` or `{"part":"outside","reason"}` |
//! | `made_by` | the tool calls that made it (see "Under the unit `work`" of `outcomes`): each its `session`, `tool_call` (its id, never `null`), `run` (the run of the link, as a hook names it: `kind` `main`, or `agent` with `id`) and `evidence` (`named_and_added`, `added_only` or `added_in_failed_call`); empty for `linked_by_correction` and `maker_not_in_span` |
//! | `counted` | whether it counts in the part of its piece of work; `false` when it is in none; `null` without a definition |
//! | `state` | its state (`yield`, `loss`, `pending`, `unknown`), `not_judged` without a definition |
//! | `works`, `commits` (end) | how many lines of each kind the document holds |
//! | `commits_by_place` (end) | `groups`, the commits placed in a piece of work by tie (`record`, `estimate`); `outside`, those their makers put in none, by the makers' reason; and `placed`, those their own work placement put in none (`placed_none` by basis, `placement_broken`), never added into `outside`; they add up to `commits` |
//! | `estimates_passed_over` (end) | `null` without a definition and under one whose `estimates` is `counted`; under `excluded`, `{"commits":{"linked":<n>,"unlinked":<m>}}`, the commits as `work.estimates_passed_over` of `outcomes` counts them (ADR-117). The calls are not written here: a line of a call gives them |
//! | `damaged_files` (end) | the files of the calls, the commit sightings and the corrections that could not be read, as in `report` |
//! | `place_damaged_files` (end) | the files a place is decided from that could not be read, as `place_damaged_files` of an export names them (see `--format json`), the work mark files among them (ADR-112). The work declaration and statement files are not among them: a declaration and a statement decide no place (ADR-110) |
//! | `work_damaged_files` (end) | the files a piece of work is read from that could not be read, as `work.damaged_files` of `report --by work` names them: those of `place_damaged_files` first, the work mark files that cannot be read among them, then the work mark files left out of their scope's chain after one that cannot be read, the work declaration files and, read here too, the work statement files. A statement file that cannot be read breaks the chain of the work it is filed under (`stated` is `"broken"`) |
//!
//! A reader that finds no end line was given a cut document. The command says
//! on standard error how many files were damaged, when any were; the exit code
//! is 0 whatever the document holds. The lines hold no path, no prompt and no
//! text of a message: a piece of work is its id and its label, a scope a
//! worktree's digest or a session id (see Security).
//!
//! ## `classes --rules <FILE> | --template <NAME> [--print] [--session <ID>] [--prices <FILE>] [--sorted]`
//!
//! Puts each call of the range in a kind of work and in `direct` or `indirect`,
//! under rules of classification you write or a template tokenprobe ships, and
//! splits the calls by each (REQ-22, REQ-23). The rules read what the ledger
//! holds that is not content of the work: where the run sits, the type of the
//! agent, the model, what the call's event says it was for, and the session's
//! label; their form and the template are described in
//! [`infra::classes`]. A call no rule of an axis covers is
//! `unclassified` on that axis, counted apart and never folded into a kind
//! (REQ-25). A call that a row could not be read against is in a place of its
//! own, `not_observed`, on that axis, and is neither unclassified nor `direct`:
//! what a call was made for is in its event alone, so a call that no event
//! observed (a call the records of a session hold, and no event) is not told by
//! a row that reads it, and the row is not read for it. Without the events, then,
//! a rule of the template that reads the purpose cannot give the call `indirect`,
//! and the call is `not_observed` rather than `direct`; the same holds for a kind
//! of a rule that reads the purpose. Nothing classified is kept: the same calls
//! under changed rules give a changed classification. One of `--rules` and
//! `--template` is required, and not both: the parser refuses anything else as a
//! usage error (exit code 2). `--template <NAME> --print` prints a template to
//! start from, and opens no ledger. `--sorted` writes the calls themselves
//! instead of their sums (see "`--sorted`" below); it does not go with `--print`.
//!
//! ```text
//! $ tokenprobe --ledger ledger classes --template conventional
//! ledger: ledger (from argument)
//! session: all
//! rules: conventional version 1 (2026-12-13, sha256 <64 hex digits>)
//! calls: 12
//! ...
//! kind fix:
//!   calls: 5
//! ...
//! kind unclassified:
//!   calls: 4
//! ...
//! kind not_observed:
//!   calls: 0
//! ...
//! share direct:
//! ...
//! share not_observed:
//!   calls: 0
//! ...
//! run: main (session <id>): fix
//! ```
//!
//! When a call is in a `not_observed` place the text adds the line `not observed:
//! the purpose of a call, which only its event carries (tokenprobe setup --print
//! shows how to send the events)`, and says it only then.
//!
//! With `--json` it is one object (`v` 2), `ClassesOutput` in
//! `src/cli/output/classes.rs`; a `<scope>` is `{"calls":…,"without_prompt":…,
//! <figures>,"findings":{<findings>}}`, as `totals` of `links` is:
//!
//! | member | meaning |
//! |--------|---------|
//! | `v` | the version of the document, 2 (see Compatibility) |
//! | `ledger` | where the ledger is (`path`) and which rule decided it (`from`) |
//! | `session` | the session asked for, or `null` for all |
//! | `rules` | the rules classified under: `id`, `version`, `date` and `sha256` (the digest of their text) |
//! | `kind_sources` | what the kinds of the calls were read with, as `reconcile` writes it |
//! | `totals` | a `<scope>` over every call of the range: what `report` gives for the same range and `--prices` |
//! | `kinds` | each kind in the order of the rules, then `unclassified` and `not_observed`: its `kind` and its `<scope>` members; the kinds add up to `totals`. `not_observed` is written with its figures, 0 included |
//! | `shares` | the calls of each share, `direct`, `indirect`, `unclassified` and `not_observed`, each a `<scope>`; they add up to `totals` |
//! | `runs` | each run that has a call, in the order of the runs of `report`: its `session`, `run` and `kind` (`mixed` for a run whose calls were observed in two places or more of the kinds, and `not_observed` for a run in which a call is not observed and at most one place was observed in the others) |
//! | `labels` | an object of the label each session with a call in the range has now (the one the rules read), by the session's id; `{}` when none has one |
//! | `unreadable_records` | records of unreadable input the ledger holds, as in `report` |
//! | `damaged_files` | the files of the ledger that could not be read, as in `report` (see "Damaged files"); the label files are among them, and a label a file could not give is not counted |
//! | `cost` | as in `report` |
//!
//! The text writes the kind sources after the rules, as `call kinds read by:`
//! lines, and each label last, as `label: the session <id> is labelled <label>`.
//! Figures under rules of another `id`, `version` or `sha256` are not to be put
//! against each other.
//!
//! ## `--sorted`
//!
//! `classes --sorted` and `outcomes --rules <FILE> --sorted` (`--rules-template
//! <NAME>` does as well) write the calls themselves, each with the place the
//! rules gave it, where `classes` and `outcomes` write the sums of the places
//! (REQ-22, REQ-23, REQ-26; ADR-88, ADR-89, ADR-91). The place of each call and
//! the figures the other output gives are one value of the core, so the lines add
//! up to them: the lines of a place on an axis are the calls of its `<scope>` in
//! `classes`, and the lines of a part of the outcomes are the calls of that part
//! in `outcomes`, for the same ledger, `--session` and rules. The lines of
//! `outcomes` also name the commits their run is linked to, so that the spending
//! of a commit is taken from them without joining them to `links`. The document is
//! the one of an export: JSON Lines, the header, the lines of the calls in the
//! order of their request ids, and the end line, written to standard output as
//! they are made. The global `--json` changes nothing. `--sorted` takes the
//! other options of the command as they are: the rules (and for `outcomes` the
//! definition, `--repository`, `--github` and `--prices`), `--session`, the
//! ledger. A usage error (exit code 2), as for any other option the parser
//! refuses: `--sorted` with `--print`, and `outcomes --sorted` without
//! `--rules` or `--rules-template`, since the lines are the places of the rules.
//! `outcomes --sorted --session` under a definition of unit `work` is refused
//! as `outcomes --session` is (exit code 2).
//! It reads only, as the command does, and needs a directory that is a ledger
//! (see "Where the ledger lives"); what is wrong with the rules, the definition
//! or the price table is told before the ledger is opened.
//!
//! ```text
//! $ tokenprobe --ledger ledger outcomes --template default-branch --rules-template conventional --sorted
//! {"v":2,"kind":"header","format":"tokenprobe.sorted_entries",…}
//! {"kind":"sorted_entry","request_id":"req_ex01",…}
//! {"kind":"sorted_entry","request_id":"req_ex02",…}
//! {"kind":"end","entries":2,"unreadable_records":0,"damaged_files":{"count":0,"files":[]},"place_damaged_files":{"count":0,"files":[]}}
//! ```
//!
//! The lines, written as `ExportHeader` and `ExportCall` write theirs but for the
//! members added, as `SortedHeader`, `SortedEntryLine` and `SortedEnd` in
//! `src/cli/output/sorted.rs` (each line is shown on several lines here, and
//! written on one):
//!
//! ```text
//! {"v":2,"kind":"header","format":"tokenprobe.sorted_entries",
//!  "ledger":{"from":"argument"},"session":null,
//!  "rules":{"id":"conventional","version":"1","date":"2026-12-13","sha256":"<64 hex digits>"},
//!  "kind_sources":[{"adapter":{"name":"…","version":"…"},"measured_with":"…"}],
//!  "definition":{"id":"default-branch","version":"1","date":"2026-12-13","sha256":"<64 hex digits>",
//!                "unit":"run","estimates":"excluded","judged_at":"2026-12-13T10:00:00Z","github":null},
//!  "conventions":{"input":"excludes cache reads and cache writes",
//!                 "time":"RFC 3339 in UTC: …","work":"the part of report --by work …",
//!                 "placed":"the route the call was placed through: …",
//!                 "not_observed":"class: …; outcome: …","links":"outcome.links: …",
//!                 "work_outcome":"work_outcome: null under a definition of unit run; …"},
//!  "cost":{"computed":{"state":"not_computed","reason":"no price table"},
//!          "notice":"Neither the reported cost nor a computed cost is a bill."}}
//! {"kind":"sorted_entry","request_id":"req_ex01","session":"e1000000-0000-4000-8000-000000000000",
//!  "run":{"kind":"main"},"agent_types":[],
//!  "prompt":{"value":"p1","absent_reason":null},"work":{"part":"groups","work":"issue-12","tie":"record","by":"stamp"},
//!  "placed":{"steps":[],"end":"own_prompt","prompt":"p1","reached_through":null,"prompt_from":null,
//!            "instructed_by":null,"stopped_at":null,"marks":[],"late":null},
//!  "model":"example-model-small",
//!  "occurred_at":{"value":"2026-12-13T10:00:00Z","absent_reason":null},"presence":"both",
//!  "class":{"kind":"fix","kind_row":1,"share":"direct","share_row":3,"run_kind":"fix"},
//!  "outcome":{"part":"yield","links":{"kind":"linked","commits":["<40 hex digits>"]}},"work_outcome":null,
//!  "tokens":{…},"cache_write_split":{…},"reported_cost":{…},"computed_cost":{…},"marks":[]}
//! {"kind":"sorted_entry","request_id":"req_ex02","session":"e1000000-0000-4000-8000-000000000000",
//!  "run":{"kind":"agent","id":"a1","parent":{"kind":"main"}},"agent_types":["Explore"],
//!  "prompt":{"value":"p2","absent_reason":null},"work":{"part":"groups","work":"issue-12","tie":"record","by":"stamp"},
//!  "placed":{"steps":[{"step":"start","run":"a1","started_by":"toolu_ex01","started_in":{"kind":"main"}}],
//!            "end":"tool_call","prompt":"p1","reached_through":"toolu_ex01","prompt_from":"both",
//!            "instructed_by":null,"stopped_at":null,"marks":[],"late":null},
//!  "model":"example-model-other",
//!  "occurred_at":{"value":null,"absent_reason":"not_carried"},"presence":"transcript_only",
//!  "class":{"kind":"research","kind_row":8,"share":"not_observed","share_row":null,"run_kind":"mixed"},
//!  "outcome":{"part":"not_observed","links":{"kind":"not_observed"}},"work_outcome":null,
//!  "tokens":{…},"cache_write_split":{…},"reported_cost":{…},"computed_cost":{…},"marks":[]}
//! {"kind":"end","entries":2,"unreadable_records":0,"damaged_files":{"count":0,"files":[]},
//!  "place_damaged_files":{"count":0,"files":[]}}
//! ```
//!
//! The members are written in the order shown, and the document has its own
//! version, 2, in the header only (see Compatibility):
//!
//! | line and member | meaning |
//! |-----------------|---------|
//! | `kind` | what the line is: `header` first, `sorted_entry` for each call, `end` last |
//! | `v` (header) | the version of the whole document, 2 |
//! | `format` (header) | the form of the lines, `tokenprobe.sorted_entries` |
//! | `ledger` (header) | the rule that decided where the ledger was (`from`: `argument`, `environment` or `default`); its path is never written |
//! | `session` (header) | the session asked for, or `null` for all |
//! | `rules` (header) | the rules the calls were sorted under: `id`, `version`, `date` and `sha256` |
//! | `kind_sources` (header) | what the kinds of the calls were read with, as `reconcile` writes it |
//! | `definition` (header) | `null` from `classes`. From `outcomes`, the definition the parts of the runs were judged under (`id`, `version`, `date`, `sha256`), its `unit` (`run` or `work`), the switch `estimates` (`excluded` or `counted`), `judged_at` (the time of the judgement, RFC 3339 in UTC) and the `github` asked of, `null` when off |
//! | `conventions` (header) | what the members mean: `input`, `time`, `work` and `placed` are those of an export, the same sentences, written first; `not_observed` says what the place `not_observed` is on each axis; `links` says what `outcome.links` holds and how the lines of several commits add up; `work_outcome` says what `work_outcome` holds |
//! | `cost` (header) | as in an export: whether a cost is computed, and the notice |
//! | `request_id`, `session`, `run`, `model`, `prompt`, `work`, `placed`, `occurred_at`, `presence`, `tokens`, `cache_write_split`, `reported_cost`, `computed_cost`, `marks` | the call, as an export writes it (see `--format json`), its time, its work and its route included: the same text for the same call. The lines of a part of `work` add up to that part of `report --by work` |
//! | `agent_types` | the types of the agent the call's observations name (such as `Explore`, which a rule's `agent` reads): none for a call of the main run, one, or more than one when the observations do not agree (a rule that reads `agent` covers no such call) |
//! | `class` | where the call is on each axis, the row that gave it and the kind of its run, all as the core holds them |
//! | `kind` (of `class`) | the kind of work: a kind the rules list, `unclassified` (no row covers the call) or `not_observed` (a row read the purpose of the call, and no event observed it) |
//! | `kind_row` | the index in `kind_rules` of the row that gave the kind; `null` when the kind is `unclassified` or `not_observed`, no row having given it |
//! | `share`, `share_row` | the same for the share: `direct`, `indirect`, `unclassified` or `not_observed`, and the index in `share_rules` |
//! | `run_kind` | the kind of the call's run, as `runs` of `classes` writes it: a kind, `unclassified`, `mixed` or `not_observed` |
//! | `outcome` | from `outcomes` only, and left out of the lines of `classes`: `part`, the outcome part of the call's run, as `parts` of `outcomes` names them (`yield`, `loss`, `pending`, `unknown`, `mixed`, `no_link`, `not_observed`), and `links` |
//! | `links` (of `outcome`) | the commits counted as linked to the call's run, under the switch of estimates of the definition. `kind` is `linked`, with `commits`, each commit by its full hash as `links` writes it in `links[].commit`, in the order of the hashes and never empty; `no_link`, when no commit is counted and the ledger holds a commit sighting of the run's session; or `not_observed`, when none is counted and it holds none, as `part` says. The last two have no `commits`: a run with no counted link is not an empty list. A call is under every commit its run is linked to, and its tokens are not split among them, so the lines of one commit are the calls of the runs linked to it, and lines summed over several commits count a run linked to more than one of them once for each. A commit whose claim the definition does not count is not named: `links` lists it among the commits not linked. The state of a commit is not written here: the `part` is its state when the commits of the run share one and `mixed` otherwise, and `outcomes` writes the state of each commit |
//! | `work_outcome` | from `outcomes` only, after `outcome` (ADR-111): `null` under a definition of unit `run`; under the unit `work`, what came of the piece of work the call's place is in, `{"part":<the part of that piece of work>,"tie":<"record" or "estimate">}` (`yield`, `loss`, `pending`, `unknown`, `mixed`, `no_link`, `not_observed`; see "Under the unit `work`" of `outcomes`), or, for a call in no piece of work, `{"part":"outside","reason"}` or `{"part":"no_prompt","reason"}`, with the reason of that place. The place is the one the judgement read, under the definition's `estimates`; the line's `work` is read with every placement acting, so under `excluded` the two can differ (an estimate's placement moves `work` and not `work_outcome`). The lines of a part of work, each `work_outcome.tie` apart, add up to that part of `work.parts` of `outcomes`, and the lines of a reason to its `<scope>` there |
//! | `entries` (end) | how many lines of calls the document holds, as the core counts the calls |
//! | `unreadable_records`, `damaged_files` (end) | what could not be read, as in `report`: a reader that finds no end line was given a cut document, and one that finds a damaged file knows the calls it held are not among the lines. The command also says on standard error how many files were damaged, when any were; the exit code is 0 as without them |
//! | `place_damaged_files` (end) | the files of the whole ledger a place is decided from that could not be read, as in an export (see `--format json`): the prompt files and the stamp files, and the files of the tool call ties, the transcript's tool uses, the run starts, the calls' instructions and the disputes of each of those four (ADR-109), the work placement files (ADR-110), and the work mark files and the work tool call files with their disputes (ADR-112). The calls of their prompts are among the lines; those of a prompt whose stamp file is one are outside any work, a prompt file changes only a prompt with no readable stamp, from `stamp_missing` to `submission_not_seen`, a route that needed a record of the other kinds that cannot be read stops with the reason of a record not seen (`tool_call_not_seen`, `run_start_not_seen`, `instruction_not_seen`), and the calls of the subject a work placement file is filed under are outside any work under `placement_broken`. The work declaration files are not among them: a declaration decides no place |
//!
//! The lines hold no path of the ledger or of a repository, and no text of a
//! prompt or of a message: a prompt is its id, and a piece of work its id, as in
//! an export (see Security).
//!
//! ## `correct made|not-made <HASH> --session <ID> [--agent <ID>]`
//!
//! Records that a run made a commit (`made`), or that it did not (`not-made`),
//! as a correction of what `links` says (REQ-14). A correction is a new fact: it
//! follows the last correction of the commit, and nothing the ledger holds is
//! changed or removed, so a correction is never undone but by another one. The
//! commit is named by its full hash (40 lowercase hexadecimal digits) and the run
//! by the session and, for an agent's, the agent id; without `--agent` it is the
//! main run of the session. The ledger must be there already (see "Where the
//! ledger lives"), and the hash and the ids are checked before it is opened.
//!
//! ```text
//! $ tokenprobe --ledger ledger correct made <40 hex digits> --session sess_01 --agent agent_01
//! ledger: ledger (from argument)
//! correction kept: agent agent_01 of session sess_01 made <40 hex digits>
//! made at: 2023-11-14T22:13:20Z
//! ```
//!
//! With `--json` it prints one document, `CorrectOutput` in
//! `src/cli/output/correct.rs`, in the form of `links` for a correction:
//!
//! ```text
//! {"v":2,"ledger":{"path":"ledger","from":"argument"},"kept":"new" | "already",
//!  "conventions":{"time":"RFC 3339 in UTC: …"},"correction":<correction>}
//! ```
//!
//! `kept` is `new` for a correction that was written, and `already` when another
//! command wrote the same correction after the same one first (see below); the
//! `correction` is then the one that was kept, with its own `key` and `made_at`.
//!
//! What the ledger accepts, by the first reason that holds, and what it says
//! when it does not (exit code 2, nothing written):
//!
//! 1. no sighting of the ledger claims a commit of this name: it has no link to
//!    correct (the hash may be a commit no hook saw made, or not a commit);
//! 2. neither a call nor a sighting of the ledger names the run;
//! 3. `not-made`, when no sighting of the run claims the commit and the
//!    corrections of the commit, as they stand now, do not say that the run made
//!    it: there is no link to remove.
//!
//! Whether the commit is linked to the run is not asked when the correction is
//! made: it is decided when the ledger is read, by the one rule for an agent id
//! that matches two runs (REQ-12), so a run that is two runs of the ledger is
//! accepted and left unlinked by `links` (`correction_run_ambiguous`).
//!
//! What a correction does to `links` is told above, by `reason`, `correction` and
//! `replaced`: `made` links the commit to the run as an estimate, which counts
//! only with `--estimates`, unless the rule already links it to that run, which
//! it then leaves as it is, checked. `not-made` removes the link the rule made to
//! that run, under every policy, and adds none. Under the default, which counts a
//! record only, a correction corrects by removing what is wrong; the right run
//! counts where estimates count. A commit's corrections are taken in their
//! order: a later `made` takes the place of an earlier one, so the run of the
//! last `made` is the one that made the commit; a `not-made` of that run takes
//! it back, which leaves the rule's judgement (but for the rule's own link to
//! that run, if it has one, which is removed), and the `made` it took the place
//! of does not come back; and a `not-made` of another run leaves the one that
//! made it standing, and says only that the rule's link to that other run, if
//! there is one, is not to stand.
//!
//! The corrections of a commit are one chain, which is their order, and the time
//! is not: a correction is named by its commit and the correction it follows, so
//! only one correction can follow another (see
//! [`infra::fact_store::files`] for the file, the name and an
//! example of each form). When two commands correct the same commit at once, the
//! file system lets one write the correction; the other, when it says the same,
//! is told `already`, and when it says otherwise is refused, with what the first
//! says in the message, and is to be run again, which then follows the first. The
//! same words twice in a row are two corrections, which decide as one does.
//!
//! A correction file that cannot be read is a damaged file (see "Damaged
//! files"): `links` goes on without the correction it held, and names the file
//! beside its figures. The corrections that follow it in its chain are left out
//! with it, each named beside the figures as a damaged file whose reason says it
//! follows a correction that cannot be read (ADR-85). Corrections that follow
//! one that is not kept and is in no file, which is what a lost file leaves
//! behind, are not one chain, and stop `links` and
//! `correct` with exit code 2 until they are mended: the message names the files
//! to move out of the ledger (or the correction they follow, to restore from a
//! backup), after which the corrections are recorded again (see Limitations).
//!
//! ## `export --format <FORMAT> [--session <ID>] [--prices <FILE>]`
//!
//! Writes the calls of the ledger, for every session or for the one given, for
//! another tool to read, as lines of JSON. `--format` is required and names the
//! form of the lines: `json`, the ledger's own form, or `otel-genai`, the spans
//! of the OpenTelemetry GenAI conventions. A value the parser does not list
//! (`tokenprobe export --help`) is a usage error. `--session` and `--prices` are
//! those of `report`: with `--prices` each call carries what the table made of
//! it (see "With a price table" above), and the table is read before anything is
//! written. The global `--json` changes nothing, since an export is always JSON.
//! As `report` does, `export` reads only, and needs a directory that is a ledger
//! (see "Where the ledger lives").
//!
//! ### `--format json`
//!
//! A line that says what the lines are, one line for each call, and a line that
//! counts them.
//!
//! ```text
//! $ tokenprobe --ledger ledger export --format json --prices prices.json
//! {"v":2,"kind":"header",…}
//! {"kind":"call",…,"request_id":"req_ex01",…}
//! {"kind":"call",…,"request_id":"req_ex02",…}
//! {"kind":"end","calls":2,"damaged_files":{"count":0,"files":[]},"place_damaged_files":{"count":0,"files":[]}}
//! ```
//!
//! Each line is one JSON value, and the lines, not their parts, are the unit a
//! tool reads: `jq -c` or any reader of lines takes them as they come. The
//! lines are written as they are made, one call at a time, and the output as a
//! whole is never held in memory by the command. The document is the header, the
//! lines of the calls in the order of their request ids, and the end:
//!
//! ```text
//! {"v":2,"kind":"header","format":"tokenprobe.calls","ledger":{"from":"argument"},"session":null,
//!  "conventions":{"input":"excludes cache reads and cache writes",
//!                 "time":"RFC 3339 in UTC: YYYY-MM-DDTHH:MM:SS[.fraction]Z, the fraction of up to 9 digits written only when there is one",
//!                 "work":"the part of report --by work the call is summed in, …",
//!                 "placed":"the route the call was placed through: …"},
//!  "cost":{"computed":{"state":"computed"},
//!          "notice":"Neither the reported cost nor a computed cost is a bill."}}
//! {"kind":"call","request_id":"req_ex01","session":"e1000000-0000-4000-8000-000000000000",
//!  "run":{"kind":"main"},"model":"example-model-small",
//!  "occurred_at":{"value":"2026-01-01T00:00:00Z","absent_reason":null},
//!  "prompt":{"value":"p1","absent_reason":null},"work":{"part":"groups","work":"issue-12","tie":"record","by":"stamp"},
//!  "placed":{"steps":[],"end":"own_prompt","prompt":"p1","reached_through":null,"prompt_from":null,
//!            "instructed_by":null,"stopped_at":null,"marks":[],"late":null},
//!  "presence":"both",
//!  "tokens":{"value":{"input":10,"output":20,"cache_read":300,"cache_write":40,"total":370},"absent_reason":null},
//!  "cache_write_split":{"value":{"five_minutes":40,"one_hour":0},"absent_reason":null},
//!  "reported_cost":{"value":{"currency":"usd","amount":"0.000123"},"absent_reason":null},
//!  "computed_cost":{"state":"priced","table":<table>,"value":{"currency":"usd","amount":"0.00021"}},
//!  "marks":[]}
//! {"kind":"call","request_id":"req_ex02","session":"e1000000-0000-4000-8000-000000000000",
//!  "run":{"kind":"agent","id":"a1","parent":{"kind":"main"}},"model":"example-model-other",
//!  "occurred_at":{"value":null,"absent_reason":"not_carried"},
//!  "prompt":{"value":"p2","absent_reason":null},
//!  "work":{"part":"outside","reason":"run_start_not_seen"},
//!  "placed":{"steps":[],"end":"stopped","prompt":null,"reached_through":null,"prompt_from":null,
//!            "instructed_by":null,"stopped_at":{"at":"start","id":"a1"}},
//!  "presence":"transcript_only",
//!  "tokens":{"value":{"input":1,"output":2,"cache_read":3,"cache_write":0,"total":6},"absent_reason":null},
//!  "cache_write_split":{"value":null,"absent_reason":"not_carried"},
//!  "reported_cost":{"value":null,"absent_reason":"not_carried"},
//!  "computed_cost":{"state":"unpriced","table":<table>,"reason":"time_absent","cause":"not_carried"},
//!  "marks":[]}
//! {"kind":"end","calls":2,"damaged_files":{"count":0,"files":[]},
//!  "place_damaged_files":{"count":0,"files":[]}}
//!
//! <table> = {"version":"example-2026-12","date":"2026-12-01","currency":"usd","sha256":"<64 hex digits>"}
//! ```
//!
//! Each line is shown here on several lines to be read; it is written on one.
//! The members are written in the order shown. `ExportHeader`, `ExportCall` and
//! `ExportEnd` in `src/cli/output.rs` are the types of the three kinds of line,
//! and what this section says of the members is their one description:
//!
//! | line and member | meaning |
//! |-----------------|---------|
//! | `kind` | what the line is: `header` first, `call` for each call, `end` last |
//! | `v` (header) | the version of the whole document, 2: it is in the header only, and a line of a call has none (see Compatibility) |
//! | `format` (header) | the form of the lines, `tokenprobe.calls` |
//! | `ledger` (header) | where the ledger was, as the rule that decided it only (`from`: `argument`, `environment` or `default`); its path is never written |
//! | `session` (header) | the session asked for, or `null` for all |
//! | `conventions` (header) | what the numbers and the times of every call mean: `input` excludes the cache reads and the cache writes, which are `cache_read` and `cache_write`, so a tool that wants the input including the cache adds them (REQ-5); `time` says how a time is written, `work` what the `work` of a call says, and `placed` what its `placed` says, the sentences the header of `classes --sorted` and `outcomes --sorted` carries too |
//! | `cost` (header) | `computed` says whether a cost is computed for the calls (`state`: `computed`, or `not_computed` with a `reason`, as in `report`), and `notice` is the sentence every report carries |
//! | `request_id`, `session`, `model` | the call's request id, its session and the model it used |
//! | `run` | the call's run, written as the `run` of an entry of the `runs` of `report`: `kind` `main`, or `agent` with its `id` and its `parent` |
//! | `occurred_at`, `prompt`, `tokens`, `cache_write_split`, `reported_cost` | a value of the call that may be absent, written as a pair: `value` and `absent_reason`. When the value is there, `absent_reason` is `null`. When it is not, `value` is `null` and `absent_reason` says why (`not_carried`, or `ambiguous_transcript` when several transcript observations disagree and no event chose between them); it is never written as 0 or left out. `occurred_at` is the time, RFC 3339 in UTC (`YYYY-MM-DDTHH:MM:SS[.fraction]Z`), as `conventions.time` of the header says, and the text `classes --sorted` and `outcomes --sorted` write for the same call; the fraction, of up to 9 digits and written only when there is one, holds every nanosecond the ledger has, and a time is read as a moment and not ordered as text, since two times whose fractions differ in length do not sort as their texts do (`…:00Z` sorts after `…:00.5Z`); `tokens` and `cache_write_split` are written as in `report` (`tokens` with its `total`) and `reported_cost` as there, from the provider's report only |
//! | `work` | the piece of work the call is placed in, or why it is in none (REQ-40, ADR-101, ADR-106, ADR-108, ADR-109, ADR-110, ADR-112): the last work placement of the call, else the last work placement of the prompt its route reached, else that prompt's place by its stamp and the marks of tokenprobe's tools that reach it; a call of the main run reaches its prompt by its own prompt id, a call of a subagent's run by the instruction it answers, and a response of the main run copied into a subagent's file as the main run's call (see `report --by work`). `part` is the part of `report --by work` the call is summed in, by the name of that part. `groups`, with `work`, the id of the piece of work (the `work` of an entry of `work.groups`), `tie`, the tie of the group the call is summed in (`record` or `estimate`), `by`, what put it there (`stamp`, the stamp and the route; `tool_mark`, a mark of tokenprobe's tools that reaches the prompt, the stamp naming the same work or none; or `placement`), and for a placement its `basis` (`estimate`, summed in `estimate`; `stated` or `test`, summed in `record`): `{"part":"groups","work":"issue-12","tie":"record","by":"stamp"}`, `{"part":"groups","work":"issue-12","tie":"estimate","by":"placement","basis":"estimate"}`; `outside`, with `reason`, why the prompt its route reached is in no piece of work, one of the `reasons` of `work.outside` (`stamped_none`, `sources_disagree`, `marks_disagree`, `stamp_undecided`, `stamp_missing`, `submission_not_seen`), or why the route of a call of a subagent's run reached no prompt, one of its `run_reasons` (`run_start_not_seen`, …, `instruction_opening_not_unique`), or `placed_none` with the `basis` of the placement that put the call in no work, or `placement_broken` with the `subject` (`prompt` or `call`) whose placements are not one chain; or `no_prompt`, for a call placed as a call of the main run (a call of the main run, or a copied response of the main run, whose `placed.steps` hold `copied`), with `reason`, the path that carried no prompt id (`event_carried_none`, `transcript_carried_none`, `event_carried_none_transcript_not_read`, as `report --by prompt` names them): the work of such a call is not observed, and it is never put in a piece of work by its time or its session. The place is decided from the prompt submissions, the prompt stamps, the records of tool calls, the starts of runs, the instructions of calls, the work placements and the marks of tokenprobe's tools of the whole ledger, each mark file read by itself, whatever `--session` says, and not from whether the work marks make one chain nor from the work declarations, so a chain of marks that is not one and declarations that cannot be read do not stop an export, and neither do placements that are not one chain. It is the place `report --by work` sums: for the same ledger and `--session`, the lines of each part, and of each tie of a group, add up to that part, in every figure. A line writes the id of the work and how its place was decided, never its label, its scope or a path; `report --by work` and `work status` write those |
//! | `placed` | the route the call was placed through (ADR-109), read from the same place as `work`. `steps`, the runs the route went up from the call's own run: `{"step":"start","run","started_by","started_in"}` when the run answered its opening instruction (the tool call that started it and the run that tool call was made in, written as `run.parent` is), or `{"step":"copied","run","starter"}` when the call is a response of the starting run copied into the run's file; empty for a call of the main run. `end`, where the route ended: `own_prompt` (a call placed as a call of the main run, by its prompt id: a call of the main run, or a response of the main run copied into a subagent's file, whose `steps` hold `copied`), `no_prompt` (such a call with none), `tool_call` (the tool call of the main run `reached_through`, whose records named the prompt: `prompt_from` `hook`, `transcript` or `both`), `instruction` (a later instruction of the main run, sent by its tool calls `instructed_by`) or `stopped` (`stopped_at`: `at` `start`, `tool_call` or `instruction`, and `id`, the agent id of the run or the id of the tool call the route stopped at, or for `instruction_from_run` the agent id of the run that sent the message; the reason is `work.reason`, or `late.base.reason` when a work placement holds). `prompt`, the prompt the route reached; for a subagent's call it may differ from the line's `prompt`, the id the call carried. `marks`, the marks of tokenprobe's tools that reach that prompt (ADR-112), each `{"call","says","work"}`: the id of the tool call that made it, `start`, `continue` or `stop`, and the work it names (`null` for a stop); `[]` when none does or the route reached no prompt. `late`, the work placements that hold over the place (ADR-110), `null` when none does: `{"subject","method","writer","batch","key","placed_at","base"}` for the placement that holds, `subject` being `call` when the call's own placement holds and `prompt` when the placement of the prompt its route reached does, `placed_at` the time it was received, and `method`, `batch` and `key` `null` when it has none; or `{"subject","broken","base"}` when the placements of that subject are not one chain, `broken` saying how: `branch` (two follow one placement), `unreached` (one follows a placement that is not there) or `unread` (a file under the subject's name cannot be read). `base` is the place without placements, written as `work` is: a call put in a piece of work afterwards still says why it was outside, and one moved from the work of its stamp still says that work. A member that does not apply to the `end` is `null`. From a line you go from the `work` to the `session`, to `placed.prompt`, to the tool call (`placed.reached_through` or `placed.instructed_by`), to the runs of `placed.steps`, to the `run` and its `request_id`, and to its tokens and cost |
//! | `presence` | which paths observed the call: `event_only`, `transcript_only` or `both` |
//! | `computed_cost` | what the price table made of the call; see below |
//! | `marks` | what was found about the call, in the order of the kinds: a list of the same form as the `reasons` of an entry of `reconcile` (each with its `kind` and the values the finding carries, both paths' values included); empty when nothing was found. It is not the `findings` of `report`, which counts calls by kind. A mark marks a value of the call and never removes one. A response written in the records of several sessions is one call, with the mark `copied` and its `direction` and `sessions` (see `reconcile`); a mark that is only a note does not mean the call's values are not sure |
//! | `calls` (end) | how many lines of calls the document holds, as the core counts the calls |
//! | `damaged_files` (end) | the files of the ledger that could not be read, as in `report` (see "Damaged files"): the facts they held are not among the calls. It is in the end line, which a reader checks, and `export` also says on standard error how many files were damaged, when any were, for both formats, and the exit code is 0 as without them |
//! | `place_damaged_files` (end) | the files of the whole ledger a place is decided from that could not be read, whatever `--session` says, `count` and `files` of `path` and `reason`, as `work.damaged_files` of `report --by work` names them without the work mark files left out of their chain and the work declaration files: the prompt files and the stamp files, the files of the tool call ties, the transcript's tool uses, the run starts, the calls' instructions and the disputes of each of those four (ADR-109), the work placement files (ADR-110), and the work mark files and the work tool call files with their disputes (ADR-112). A work mark file that cannot be read is counted here because whether one of tokenprobe's tools made it cannot be read; the readable marks of tools still place their prompts. A work placement file is filed under the name of its subject, so the subject whose file cannot be read is known: its placements are not one chain, and the calls it would place are outside any work under `placement_broken`, a prompt the ledger knows only as the end of a route included. A record of those four kinds that cannot be read is not seen, so a route that needed it stops with the reason of a record not seen (`tool_call_not_seen`, `run_start_not_seen`, `instruction_not_seen`). Unlike the files of `damaged_files`, the calls of their prompts are among the lines. A stamp file that cannot be read leaves its prompt with no stamp: the calls of that prompt are outside any work, under `stamp_missing`, or `submission_not_seen` when the prompt's file cannot be read either. A prompt file that cannot be read changes only a prompt with no readable stamp, from `stamp_missing` to `submission_not_seen`: a prompt whose stamp is read stays where the stamp puts it, in a piece of work or outside. They are not added to `damaged_files`. `export --format json` says on standard error how many there were, when any were, in a notice of its own; the exit code is 0 as without them |
//!
//! `computed_cost` has a `state`, and the members that go with it:
//!
//! | `state` | members | meaning |
//! |---------|---------|---------|
//! | `priced` | `table`, `value` | the call's cost computed from the table, as `currency` and an `amount` written exactly as `report` writes it, never rounded |
//! | `unpriced` | `table`, `reason`, and `cause` for some reasons | the table could not price the call, for the first of the reasons in the table of `unpriced` above that applies. `cause` is there when the reason rests on a value that is absent (`tokens_absent`, `time_absent`, `split_absent`) and says why that value is absent, as `absent_reason` does. No `value`: the call's cost is not 0 |
//! | `not_computed` | none | no table was given, so nothing was computed; this is not `unpriced`, and the header says so too |
//!
//! `table` is the table the cost came from, in the form `report` writes it,
//! with every call that has one; it is the same for every call of an export. A
//! call of which the two paths give different tokens is priced from the values
//! the call uses, as in `report`, and carries its mark.
//!
//! The end line is written last, after every call. A reader that finds no end
//! line was not given a whole export: the command stopped on an error (the
//! message is on standard error and the code is 2, a closed pipe included) or
//! the output was cut. The lines already written stay as they are. What an
//! export contains, and what it does not, is told under "Security" below.
//!
//! A tool that wants the totals takes them from `report`, or adds the calls: an
//! export carries the counted unit and what each value of it rests on, and no
//! total.
//!
//! ### `--format otel-genai`
//!
//! Writes each call that has a time as one inference span of the OpenTelemetry
//! GenAI conventions (REQ-39, ADR-52), in the form of the OpenTelemetry file
//! exporter for OTLP's JSON: one line is one trace of one resource, one scope and
//! the one span of a call. It has no header line and no end line. This section
//! is the one description of the form; the module doc of [`infra::otel_genai`] is
//! about the code that writes it.
//!
//! ```text
//! $ tokenprobe --ledger ledger export --format otel-genai --prices prices.json
//! {"resourceSpans":[{"resource":…,"scopeSpans":[{"scope":…,"spans":[{…}]}]}]}
//! {"resourceSpans":[{"resource":…,"scopeSpans":[{"scope":…,"spans":[{…}]}]}]}
//! ```
//!
//! A line, shown here on several lines to be read (it is written on one). The
//! call is made up: 10 input, 20 output, 300 cache reads and 40 cache writes,
//! with a reported cost and a price table:
//!
//! ```text
//! {"resourceSpans":[{
//!   "resource":{"attributes":[{"key":"service.name","value":{"stringValue":"tokenprobe"}}]},
//!   "scopeSpans":[{
//!     "scope":{"name":"tokenprobe","version":"<the version of tokenprobe>","attributes":[
//!       {"key":"tokenprobe.semconv.genai","value":{"stringValue":"0.1.0"}},
//!       {"key":"tokenprobe.conversion.gen_ai.usage.input_tokens",
//!        "value":{"stringValue":"input + cache_read + cache_write; the ledger's input excludes cache"}},
//!       {"key":"tokenprobe.span.time",
//!        "value":{"stringValue":"start and end are the time the call happened; the duration is not known"}},
//!       {"key":"tokenprobe.export.calls_without_time","value":{"intValue":"0"}}]},
//!     "spans":[{
//!       "traceId":"<32 hex digits>","spanId":"<16 hex digits>",
//!       "name":"chat example-model-small","kind":3,
//!       "startTimeUnixNano":"1767225600000000000","endTimeUnixNano":"1767225600000000000",
//!       "attributes":[
//!         {"key":"gen_ai.operation.name","value":{"stringValue":"chat"}},
//!         {"key":"gen_ai.provider.name","value":{"stringValue":"anthropic"}},
//!         {"key":"gen_ai.response.model","value":{"stringValue":"example-model-small"}},
//!         {"key":"gen_ai.conversation.id","value":{"stringValue":"e1000000-0000-4000-8000-000000000000"}},
//!         {"key":"gen_ai.usage.input_tokens","value":{"intValue":"350"}},
//!         {"key":"gen_ai.usage.output_tokens","value":{"intValue":"20"}},
//!         {"key":"gen_ai.usage.cache_read.input_tokens","value":{"intValue":"300"}},
//!         {"key":"gen_ai.usage.cache_write.input_tokens","value":{"intValue":"40"}},
//!         {"key":"tokenprobe.usage.input_tokens_excluding_cache","value":{"intValue":"10"}},
//!         {"key":"tokenprobe.request_id","value":{"stringValue":"req_ex01"}},
//!         {"key":"tokenprobe.run.kind","value":{"stringValue":"main"}},
//!         {"key":"tokenprobe.prompt.id","value":{"stringValue":"p1"}},
//!         {"key":"tokenprobe.presence","value":{"stringValue":"both"}},
//!         {"key":"tokenprobe.marks","value":{"arrayValue":{"values":[]}}},
//!         {"key":"tokenprobe.cache_write.five_minutes","value":{"intValue":"40"}},
//!         {"key":"tokenprobe.cache_write.one_hour","value":{"intValue":"0"}},
//!         {"key":"tokenprobe.cost.reported.amount","value":{"stringValue":"0.000123"}},
//!         {"key":"tokenprobe.cost.reported.currency","value":{"stringValue":"usd"}},
//!         {"key":"tokenprobe.cost.computed.state","value":{"stringValue":"priced"}},
//!         {"key":"tokenprobe.cost.computed.amount","value":{"stringValue":"0.00021"}},
//!         {"key":"tokenprobe.price_table.version","value":{"stringValue":"example-2026-12"}},
//!         {"key":"tokenprobe.price_table.date","value":{"stringValue":"2026-12-01"}},
//!         {"key":"tokenprobe.price_table.currency","value":{"stringValue":"usd"}},
//!         {"key":"tokenprobe.price_table.sha256","value":{"stringValue":"<64 hex digits>"}}]}]}]}]}
//! ```
//!
//! The form of a line is OTLP's JSON: the members are in lower camel case, an id
//! is in lower-case hexadecimal, a 64-bit integer (a time, a count) is a decimal
//! string, and the kind of a span is the integer 3, a client's. A span is not
//! nested in another: the session and the run of a call are attributes of its
//! span. The members of a line besides its attributes are these (the attributes
//! of the scope are the next table):
//!
//! | member | meaning |
//! |--------|---------|
//! | `resource` | the one attribute `service.name`, `tokenprobe` |
//! | `scope` | its `name`, `tokenprobe`, its `version`, the version of tokenprobe that wrote the line, and its attributes |
//! | `traceId` | 16 bytes: the first 16 of the SHA-256 of the text `tokenprobe trace`, a line break and the session id, so that the calls of one session are one trace (ADR-54) |
//! | `spanId` | 8 bytes: the first 8 of the SHA-256 of the text `tokenprobe span`, a line break and the request id (ADR-54) |
//! | `name` | `chat` and the call's model: the name the conventions suggest, made of the operation and the model, with the model that answered, as the ledger records it |
//! | `kind` | 3 |
//! | `startTimeUnixNano`, `endTimeUnixNano` | both are the time the call happened, as the nanoseconds since the Unix epoch in a string: the ledger knows when a call happened and not how long it took, so a span has no length (ADR-53). A call that happened before 1970 cannot be written, and is an error |
//!
//! Neither id is random, so the same ledger exported again gives the same ids. An
//! id that would come out as all zero bytes, which OTLP does not accept, has its
//! last byte set to 1.
//!
//! The attributes of the scope are written on every line, and are what a reader
//! needs to read the line right:
//!
//! | attribute | meaning |
//! |-----------|---------|
//! | `tokenprobe.semconv.genai` | the version of the GenAI conventions the line follows, `0.1.0` (see Compatibility) |
//! | `tokenprobe.conversion.gen_ai.usage.input_tokens` | how `gen_ai.usage.input_tokens` is made from the ledger's input: `input + cache_read + cache_write`. The ledger's input excludes cache (REQ-5), and the conventions' includes it |
//! | `tokenprobe.span.time` | what the time of a span is: start and end are the time the call happened, and the duration is not known |
//! | `tokenprobe.export.calls_without_time` | how many calls were not made spans, for having no time (below); the same number on every line |
//!
//! The attributes of a span. Those that start with `gen_ai.` are the
//! conventions' names; every other name is under `tokenprobe.`, because the
//! conventions do not name it, a cost included (ADR-52):
//!
//! | attribute | value |
//! |-----------|-------|
//! | `gen_ai.operation.name` | `chat` |
//! | `gen_ai.provider.name` | `anthropic`, the conventions' value for that provider: every call of the ledger comes from one provider's records |
//! | `gen_ai.response.model` | the call's model as the ledger records it, which was read from the response; it is not written as the request's model |
//! | `gen_ai.conversation.id` | the call's session id, as the ledger holds it |
//! | `gen_ai.usage.input_tokens` | the ledger's input plus the cache reads plus the cache writes, added with checked arithmetic; a sum that does not fit 64 bits is an error. Not written when the call's tokens are absent |
//! | `gen_ai.usage.output_tokens` | the output. Not written when the tokens are absent |
//! | `gen_ai.usage.cache_read.input_tokens`, `gen_ai.usage.cache_write.input_tokens` | the cache reads and the cache writes, as they are: they are included in `gen_ai.usage.input_tokens`, and are not added to it again. Not written when 0, as the conventions ask, nor when the tokens are absent |
//! | `tokenprobe.usage.input_tokens_excluding_cache` | the ledger's own input, which excludes cache; written whenever the tokens are there, 0 included |
//! | `tokenprobe.tokens.absent` | why the tokens are absent (`not_carried`, or `ambiguous_transcript`), when they are: no usage attribute is written for them, and none is 0 |
//! | `tokenprobe.request_id` | the call's request id; it is not written as `gen_ai.response.id`, which is the id of a completion |
//! | `tokenprobe.run.kind`, `tokenprobe.run.agent_id` | the call's run: `main`, or `agent` with the agent's id. The kind and the id are two attributes, so an agent whose id is `main` is still told from the main run |
//! | `tokenprobe.run.parent.kind`, `tokenprobe.run.parent.agent_id` | for an agent's run, the kind of the run that started it, `main` or `agent`, and, when an agent started it, that agent's id |
//! | `tokenprobe.prompt.id`, `tokenprobe.prompt.absent` | the prompt id, or why it is absent |
//! | `tokenprobe.presence` | which paths observed the call: `event_only`, `transcript_only` or `both` |
//! | `tokenprobe.marks` | an array of the kinds of mark the call carries, in the order of the kinds, by the names `findings` uses in `report`; empty when nothing was found. Only the kinds are written: the values a mark carries (both paths' tokens, say) are not, and are in the `marks` of `--format json` |
//! | `tokenprobe.cache_write.five_minutes`, `tokenprobe.cache_write.one_hour`, `tokenprobe.cache_write.split_absent` | the cache writes by lifetime, or why the split is absent |
//! | `tokenprobe.cost.reported.amount`, `tokenprobe.cost.reported.currency`, `tokenprobe.cost.reported.absent` | the cost the provider reported, as a decimal string, with its currency, or why it is absent |
//! | `tokenprobe.cost.computed.state` | `priced`, `unpriced` or `not_computed`, as the `state` of `computed_cost` in the JSON form says |
//! | `tokenprobe.cost.computed.amount` | for a call that is priced, the computed cost as a decimal string, never rounded, in the currency of the table (`tokenprobe.price_table.currency`) |
//! | `tokenprobe.cost.computed.unpriced`, `tokenprobe.cost.computed.unpriced_cause` | for a call that is unpriced, the reason, by the names of the `unpriced` of `report`, and, for the reasons that rest on a value that is absent, why it is absent |
//! | `tokenprobe.price_table.version`, `tokenprobe.price_table.date`, `tokenprobe.price_table.currency`, `tokenprobe.price_table.sha256` | the table a computed cost, or an unpriced call, came from, as `table` of the JSON form writes it: its version, date, currency and the SHA-256 of its file (ADR-47). Written for every call when a table was given, a call that could not be priced included, and for none when no table was given |
//!
//! A call with no time is not a span: a time of 0 would be read as a real moment
//! (REQ-4, ADR-53). It is counted instead. The number is the attribute
//! `tokenprobe.export.calls_without_time` of every line, and, when it is not 0,
//! the command writes one line on standard error after the output, such as
//!
//! ```text
//! tokenprobe: notice: 2 calls have no time and were not exported as spans; export --format json carries them
//! ```
//!
//! The exit code stays 0. The JSON form carries every call, the ones with no time
//! included.
//!
//! The conventions are those of semantic-conventions-genai, version 0.1.0; the
//! attributes of GenAI in it all have the stability Development, and the names
//! and rules were read from their sources on 2026-12-02, which ADR-52 lists. The
//! names are those of semantic-conventions-genai, not those of the older
//! semantic-conventions, whose `gen_ai.` names are deprecated. The form has no
//! `v` of its own: it is OTLP's file exporter form, and the version of the
//! conventions is the attribute of the scope above (see Compatibility).
//!
//! ## `listen [--port <PORT>]`
//!
//! Waits for the events Claude Code exports and keeps the calls in them in the
//! ledger, as they arrive. It listens at `127.0.0.1` and at no other address;
//! the port is `PORT`, 4318 (the standard port of OTLP over HTTP) when not
//! given, and `--port 0` lets the system choose a free one. As soon as it
//! listens it prints one line with the address, flushed, so that a caller can
//! read the port that was chosen:
//!
//! ```text
//! $ tokenprobe --ledger ledger listen --port 0
//! listening: http://127.0.0.1:41873
//! ```
//!
//! Both paths first take the same checks, in this order, and a request that
//! fails one is refused before its body is read:
//!
//! | check | refused with |
//! |-------|--------------|
//! | the request has an `Origin` header (a page of a browser sent it) | 403 |
//! | `Host` is not `127.0.0.1:<port>` or `localhost:<port>`, the port being the one listened on (a rebound name) | 403 |
//! | `Content-Type` is not `application/json` (parameters allowed) | 415 |
//! | there is a `Content-Encoding` other than `identity`; nothing is decompressed | 415 |
//!
//! | request that passed | answer |
//! |---------------------|--------|
//! | `POST /v1/logs` | the body is received into the ledger as the events of one delivery: 200 and `{}`. An event that cannot be read is recorded as unreadable by the core, without its bytes, and is still 200. 503 (an empty body) when the ledger cannot take the delivery, which the exporter sends again |
//! | `POST /v1/logs` with a body longer than 4 MiB, or one that cannot be read | 413, or 400 |
//! | `POST /v1/metrics` | 200 and `{}`; the body is not read (so there is no limit on it), since metrics are not used, and an unanswered export is sent again |
//! | any other path or method | 404 or 405 |
//!
//! Sending the same body again stores nothing new. It stops on Ctrl-C (SIGINT)
//! or, on Unix, SIGTERM: it stops taking requests, waits for the ones it has, prints what
//! it received while it ran and exits with 0. A second signal, or 10 seconds
//! after the first, ends the wait and cuts the connections still open (the
//! output says so). With `--json` the line that says where it listens and the
//! output at the stop are one JSON document each, a line each (`ListeningOutput`
//! and `StoppedOutput` in `src/cli/output.rs`):
//!
//! ```text
//! {"v":1,"listening":"http://127.0.0.1:41873"}
//! {"v":1,"ledger":{"path":"ledger","from":"argument"},
//!  "bodies":2,"failed":0,"refused":0,"stored":3,"already_there":3,"differing":0,
//!  "events_not_about_a_call":{"other_kinds":12,"without_call_key":0},"unreadable":0,
//!  "last_error":null,"cut_short":false}
//! ```
//!
//! | member | meaning |
//! |--------|---------|
//! | `v` | the version of the document, 1 (see Compatibility) |
//! | `listening` | the address that is listened on, as the provider's endpoint setting writes it |
//! | `ledger` | where the ledger is (`path`) and which rule decided it (`from`) |
//! | `bodies` | deliveries of `/v1/logs` the ledger took in |
//! | `failed` | deliveries of `/v1/logs` the ledger could not take (answered 503) |
//! | `refused` | requests refused, `/v1/logs` and `/v1/metrics` together: by a check above, by the limit on the body, or because the body could not be read |
//! | `stored`, `already_there`, `differing` | calls in the deliveries taken in that were new, the same as stored, or different from what is stored and set apart; the same counts as of `import` |
//! | `events_not_about_a_call` | events that yielded no call: `other_kinds` (a startup or a prompt, say) and `without_call_key` (an event of a call with no request id or no usage) |
//! | `unreadable` | inputs met in the deliveries taken in that could not be read, a repeated input counted each time |
//! | `last_error` | the last error of the ledger as one line, as the errors of the other commands are printed, or `null`; it is never in an answer |
//! | `cut_short` | whether the wait for open connections was ended by a second signal or by the deadline |
//!
//! ## `hook`
//!
//! ```text
//! tokenprobe [--ledger <DIR>] hook
//! ```
//!
//! Takes in one input of a hook of Claude Code, read from standard input. It is
//! called by the hooks that `setup --print` shows, and is not a command for a
//! person. Before a call of Bash, of the tool that starts a subagent (`Agent`) or
//! of the tool that sends a message to one (`SendMessage`), it keeps the tool
//! call's tie (ADR-109): the session id, the agent id, the id of the tool call,
//! the tool, for a message the agent id it is addressed to (`tool_input.to`, the
//! one member of the tool's input it reads), and the prompt id the input carries,
//! that it carries none, or the word `unreadable` for one that is not an id, which
//! does not make the input unreadable; the tie is what places the tool call, and
//! through it the calls of the subagent it started or instructed, in the prompt it
//! was made in. Before a Bash call it also keeps a mark of where the journals of
//! `HEAD` are; before the other two it opens no repository and runs no git.
//! Before a call of the three tools of `tokenprobe mcp` that mark work
//! (`mcp__tokenprobe__work_start`, `…work_continue`, `…work_stop`) and of
//! `mcp__tokenprobe__work_say`, it keeps the tool call's tie in the same way,
//! with the tool `work_mark`, which names the one of the three called
//! (`start`, `continue` or `stop`), or `work_say`, and, named by the id of the tool
//! call alone, the session it was made in (the work tool call), which is how the
//! server finds the tie (ADR-112). Before the three that mark it asks git once
//! for the top of the worktree of the working directory, as for a prompt
//! submitted, and keeps it on the tie as a stamp names it (`in`), or that the
//! directory is in no worktree, or that it could not be told (no `cwd`, or git
//! missing or refusing); before `work_say` it opens no repository. It reads no
//! argument of these tools and keeps no path; a work tool call received again
//! is the one kept, and a second of the same id that names another session is
//! a dispute, after which the tools write nothing for that id.
//! After a Bash call it keeps a commit sighting when the call named a short hash, added an
//! entry to a journal, or left something that could hide a commit (ADR-75); when a
//! prompt is submitted (`UserPromptSubmit`) it keeps that prompt's session id and
//! prompt id (ADR-101), and then the stamp of the prompt: the piece of work it is
//! in, read from the work marks, from the worktree of the working directory and
//! from the variable `TOKENPROBE_WORK` (ADR-106). The working directory is read
//! to ask git, once, for the top of its worktree, and is not kept; the text of
//! the prompt and the transcript path are not read; and an input it cannot read is recorded as
//! unreadable, without its bytes (ADR-42). A call of another tool, and another
//! event, leave nothing. A tie of a tool call received again is the one kept; a
//! second tie of the same tool call that differs is kept apart as a dispute, and
//! the tool call is then placed nowhere (`tie_disputed`). An `agent_id` before a
//! tool call that is not an id leaves the run unknown: no tie is kept and no
//! unreadable record is written, and the mark of a Bash call is written all the
//! same (ADR-109).
//!
//! A `UserPromptSubmit` input without `prompt_id` (or with one that is not a text
//! or not an id, or without `session_id`) is an input that cannot be read, kept as
//! every such input is: an unreadable record whose reason names the member
//! (``"`prompt_id` is missing"``), counted by `report` as `unreadable records`,
//! with the one line on standard error that says so. So a hook that ran and found
//! no id is told apart from a hook that was not installed, which adds none. A
//! prompt submitted again is the one kept: one file, and nothing said.
//!
//! What the hook cannot read does not stop the stamp: work marks that cannot be
//! read, a worktree that cannot be told (git is missing or refuses, or the input
//! has no `cwd`) and a variable that is not an id each make the stamp
//! `undecided`, which is written, so that a hook that ran and could not decide
//! is told apart from no hook. A prompt submitted again keeps its first stamp.
//!
//! A submission kept in a ledger of format 1 raises the ledger's format to 2
//! (ADR-101), under a lock that is taken for the raise alone, before the file is
//! written; a ledger a work mark was written into is at 2 already. A lock that is refused (by the file system, say) writes nothing,
//! neither the format nor the submission: one line on standard error says that the
//! input could not be taken in, and the prompt stays not seen. A build that knows
//! only format 1 refuses a ledger of format 2, and its hook says so on standard
//! error and exits with 0.
//!
//! The input is read from standard input only, and `hook` has no file argument:
//! that is how Claude Code passes it, and the only caller has no file to give.
//! Nothing is read from the command line.
//!
//! - **It exits with 0 whatever happens, and writes nothing on standard output.** A
//!   hook that exits with 2 blocks the tool call it hooks, so `hook` never does: an
//!   input that cannot be read, a ledger that cannot be opened, a repository that
//!   cannot be asked, a defect, and a usage error of `hook` itself (an argument
//!   that is wrong after `hook`) all end with 0. The only things it prints on
//!   standard output are the help and the version, which `hook --help` and
//!   `--version` print on standard output as every command does, because a person
//!   asked; the settings `setup --print` shows never pass them.
//! - What went wrong is one line on standard error, `tokenprobe: notice:
//!   <sentence>`, and a call that went well says nothing. A line says that the
//!   input was recorded as unreadable (and that `report` counts it), that the ledger
//!   could not be found or opened, that the input could not be taken in (a store, the
//!   clock, the repository before the call, or the raise of the ledger's format for a
//!   prompt submitted), that the repository could not be asked
//!   after the call (the first problem, and how many more there were), that a
//!   defect stopped it, or that the arguments of `hook` are not understood and the
//!   input was not taken in. A line may hold what git said, which can hold a path;
//!   it is shown and not kept.
//! - The input is read to its end whichever way the command ends. At most 16 MiB
//!   of it is held; a longer one is recorded as unreadable, by the digest and
//!   size of all of it.
//! - The directory of the ledger is created when it does not exist, as `import`
//!   and `listen` do, and the location is decided by the rules above. A relative
//!   `--ledger` is relative to the directory Claude Code runs the command in, so
//!   the settings should give an absolute path.
//! - `--json` changes nothing: nothing is printed.
//! - A usage error of `hook` is known by reading the arguments again with the
//!   parser's own definition and finding that the command named is `hook`. A
//!   `--ledger` after `hook` is read as the option it is, and a wrong one
//!   (`tokenprobe hook --ledgr /x`) is a usage error of `hook`: one line, exit 0.
//!   An error before the name of `hook` that hides it (`tokenprobe --ledgr /x
//!   hook`, `tokenprobe --ledger hook`) is the parser's usage error, with exit
//!   code 2: see Limitations.
//!
//! What `hook` reads of the input and what it keeps is under Security, and the
//! names of the members and of the events are those of `infra::claude_code`.
//!
//! ## `mcp`
//!
//! ```text
//! tokenprobe [--ledger <DIR>] mcp
//! ```
//!
//! A server of the Model Context Protocol over standard input and output that
//! gives an agent tokenprobe's tools to mark work with (REQ-40, ADR-112). It is
//! started by the agent, as `setup --print` registers it, and is not a command
//! for a person. It reads one JSON-RPC message a line, answers each request
//! with one line on standard output, and writes nothing else there; it runs
//! until standard input ends. It answers `initialize` (with the version of the
//! protocol the client asks when it speaks it — 2025-11-25, 2025-06-18,
//! 2025-03-26 or 2024-11-05 — and 2025-11-25 otherwise), `ping`, `tools/list`
//! and `tools/call`; a notification and a response the client sends are not
//! answered, another method is the error `-32601`, a line that is not JSON
//! `-32700`, and parameters of the wrong form `-32602`, an argument a tool
//! does not take (one the table below does not name for it) among them. The ledger is opened for each call of a tool, as the
//! `work` commands open it: it must exist.
//!
//! | tool | arguments | what it does |
//! |------|-----------|--------------|
//! | `work_start` | `id`, `label` (optional), `scope` (`session`, the default, or `worktree`) | starts work, as `work start` does |
//! | `work_continue` | `id` (optional), `scope` | continues work, as `work continue` does |
//! | `work_stop` | `scope` | stops work, as `work stop` does |
//! | `work_status` | none | the work open now in every scope, with the scope's name; writes nothing |
//! | `work_say` | `id`, `says` (`done` or `dropped`) | keeps a statement, as `work say` does |
//!
//! A mark or a statement a tool makes is tied to its tool call. The server
//! takes the id of the tool call from the call's `_meta`
//! (`claudecode/toolUseId`), and nothing else from the agent: the session, the
//! run and, for `scope` `worktree`, the worktree are those the hook kept
//! before the call (see `hook`). It reads neither its environment nor its
//! working directory, so a server that outlives a session, or was started in
//! another directory, marks the session and the worktree of the call. A mark
//! of a tool is in its scope's chain like a mark of `work`, so it reaches the
//! prompts submitted after it; it also puts in its work, as a whole, the prompt
//! the tool call was made in (by the route of `report --by work`): every call
//! of that prompt, those before the mark and those of the subagents it
//! started included. A tool called inside a subagent reaches the prompt of the
//! main run that instructed the subagent.
//!
//! The answer is the text of the `work` command, with the tool call it is tied
//! to, and for a call of the main run the prompt id its tie carried. What the
//! tool could not do is a result with `isError` and a sentence that begins
//! with its word, and writes nothing:
//!
//! - `no_tool_call`: the call carried no id of its tool call.
//! - `work_id`, `work_label`: the id of the work, or the label, is not one
//!   the `work` commands take.
//! - `not_tied`: the hook kept no record of the tool call. The hook of
//!   `setup --print` is not installed, or the server is registered under
//!   another name than `tokenprobe`, or the hook had not ended when the server
//!   received the call, or the hook's input named a run whose agent id is not
//!   an id, for which the hook keeps neither the tie nor the record of the call.
//! - `call_id_in_sessions`: records of the same id name two sessions.
//! - `tie_disputed`: the tie of the tool call differs from a second one.
//! - `tie_unread`: a file that may hold the record of the tool call cannot be
//!   read: its work tool call or its tie, or a dispute file of their kinds,
//!   which may be of this call. The sentence names the file, below the
//!   ledger: restore it, or move it out of the ledger, and call the tool
//!   again.
//! - `other_tool`: the tie is of another tool than the one called; a tie of
//!   `work_start` does not let `work_stop` or `work_continue` write.
//! - `worktree_not_tied`: `scope` `worktree` was asked and the hook found no
//!   worktree for the call (`not_in_worktree`, `unreadable`).
//! - `recorded_at_once`: another writer (another tool call, or a `work`
//!   command) wrote a mark in the same place first. Call the tool again: the
//!   new call follows that mark. A tool call whose mark is kept writes none
//!   again, and is answered `already`.
//! - What the `work` commands refuse, in their words.
//!
//! A statement found that says the same is `already`, whoever wrote it, and the
//! answer says whether this tool call wrote it and who did.
//!
//! ## `setup --print [--port <PORT>]`
//!
//! Shows what to set so that Claude Code sends its events to `listen` and runs
//! `hook`, and how to undo it. It changes nothing, and has no option that would:
//! `--print` is required, and `setup` without it is a usage error. The shell lines
//! to set are `export` lines, the lines to undo them `unset` lines, and the
//! explanations are comments, so that part of the text is valid shell. The part
//! about the hooks is not shell: it is the JSON to merge into a settings file of
//! Claude Code, which the text says in the line before it. `PORT` is the port of
//! `listen` (4318 when not given, the same default) and is part of the endpoint; it
//! does not change the settings of the hooks.
//!
//! The settings name four events: the hook before a tool call (`PreToolUse`),
//! with a matcher of seven names (a Bash call, the tool that starts a subagent,
//! the tool that sends a message to one, and the four tools of `tokenprobe mcp`
//! whose calls it keeps), the two hooks after a Bash
//! call (`PostToolUse` and `PostToolUseFailure`), each with the matcher `Bash`,
//! and the hook of a prompt submitted (`UserPromptSubmit`), which is of no tool
//! and has no matcher. Each has the command `<path> hook` and a timeout of 10 seconds, so that
//! a hook that stops does not hold the agent for the 10 minutes that is Claude
//! Code's default. They are made by the adapter of Claude Code, which alone knows
//! their words, and are the whole `{"hooks": …}` of what is to be added.
//!
//! The `<path>` is the absolute path of the program that ran `setup` (the path
//! the operating system gives for the running executable, with links resolved),
//! so that the hook runs wherever Claude Code is started, and not only where
//! `tokenprobe` is on the `PATH`. A path that holds a character a shell reads is
//! written in single quotes. When the path cannot be worked out, or is not text,
//! the command is `tokenprobe hook`, and one line on standard error says so
//! (`tokenprobe: notice: …`): write the absolute path of tokenprobe there
//! instead. The examples below show `/usr/local/bin/tokenprobe` for the path.
//!
//! ```text
//! $ tokenprobe setup --print
//! # This command changes nothing: setting these is up to you. If you had set any of them before, restore its earlier value instead of using unset.
//! # To send Claude Code's events to `tokenprobe listen`, run these in the shell that starts it:
//! export CLAUDE_CODE_ENABLE_TELEMETRY=1
//! export OTEL_LOGS_EXPORTER=otlp
//! export OTEL_EXPORTER_OTLP_PROTOCOL=http/json
//! export OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:4318
//! # To undo it, run these in the same shell:
//! unset CLAUDE_CODE_ENABLE_TELEMETRY
//! unset OTEL_LOGS_EXPORTER
//! unset OTEL_EXPORTER_OTLP_PROTOCOL
//! unset OTEL_EXPORTER_OTLP_ENDPOINT
//! # To let `/usr/local/bin/tokenprobe hook` see the commits of Bash calls and keep the ids of each prompt submitted and of the prompt each call of Bash, Agent, SendMessage and tokenprobe's tools was made in, merge this into a Claude Code settings file: under "hooks", add each event's entry to the list of that event, beside the entries already there.
//! {
//!   "hooks": {
//!     "PreToolUse": [
//!       {
//!         "matcher": "Bash|Agent|SendMessage|mcp__tokenprobe__work_start|mcp__tokenprobe__work_continue|mcp__tokenprobe__work_stop|mcp__tokenprobe__work_say",
//!         "hooks": [
//!           {
//!             "type": "command",
//!             "command": "/usr/local/bin/tokenprobe hook",
//!             "timeout": 10
//!           }
//!         ]
//!       }
//!     ],
//!     "PostToolUse": [ … the same entry … ],
//!     "PostToolUseFailure": [ … the same entry … ],
//!     "UserPromptSubmit": [
//!       {
//!         "hooks": [
//!           {
//!             "type": "command",
//!             "command": "/usr/local/bin/tokenprobe hook",
//!             "timeout": 10
//!           }
//!         ]
//!       }
//!     ]
//!   }
//! }
//! # To remove them, delete from each of the lists of the events (PreToolUse, PostToolUse, PostToolUseFailure, UserPromptSubmit) under "hooks" the entry whose command is `/usr/local/bin/tokenprobe hook`, and keep the others.
//! # To let an agent mark work inside the prompt it is working in, register the server of `tokenprobe mcp` under the name `tokenprobe`, as a server of its own and not inside a plugin, so that its tools have the names the hooks above match: merge this into the `.mcp.json` of a project, beside the servers already there, or run the command after it.
//! {
//!   "mcpServers": {
//!     "tokenprobe": {
//!       "args": [
//!         "mcp"
//!       ],
//!       "command": "/usr/local/bin/tokenprobe"
//!     }
//!   }
//! }
//! claude mcp add --scope user tokenprobe -- /usr/local/bin/tokenprobe mcp
//! # For another ledger than the default, make the command `/usr/local/bin/tokenprobe hook --ledger <absolute path>`, with the option after `hook`, or set TOKENPROBE_LEDGER where Claude Code starts.
//! # When you change from an earlier tokenprobe: first replace every tokenprobe that reads the ledger, then these settings, then import the transcripts again.
//! ```
//!
//! With `--json` the output is one document, `SetupOutput` in
//! `src/cli/output.rs`:
//!
//! ```text
//! {"v":1,"variables":[{"name":"CLAUDE_CODE_ENABLE_TELEMETRY","value":"1"},…],
//!  "export":["export CLAUDE_CODE_ENABLE_TELEMETRY=1",…],
//!  "unset":["unset CLAUDE_CODE_ENABLE_TELEMETRY",…],
//!  "notice":"This command changes nothing: …restore its earlier value instead of using unset.",
//!  "hook_settings":{"hooks":{"PreToolUse":[{"matcher":"Bash|Agent|SendMessage|mcp__tokenprobe__work_start|…|mcp__tokenprobe__work_say","hooks":[{"type":"command","command":"/usr/local/bin/tokenprobe hook","timeout":10}]}],…}},
//!  "remove_hooks":"To remove them, delete from each of the lists of the events (PreToolUse, PostToolUse, PostToolUseFailure, UserPromptSubmit) under \"hooks\" the entry whose command is `/usr/local/bin/tokenprobe hook`, and keep the others.",
//!  "mcp_servers":{"mcpServers":{"tokenprobe":{"args":["mcp"],"command":"/usr/local/bin/tokenprobe"}}},
//!  "mcp_add":"claude mcp add --scope user tokenprobe -- /usr/local/bin/tokenprobe mcp"}
//! ```
//!
//! `mcp_servers` registers the server of `tokenprobe mcp` (below): the same
//! program as the hook's command, with the argument `mcp`, under the name
//! `tokenprobe`, from which the names of its tools are made
//! (`mcp__tokenprobe__<tool>`), the names the matcher of `PreToolUse` holds.
//! In a file of servers the program and its arguments are apart, so the path is
//! written as it is; `mcp_add` is the command of Claude Code that registers the
//! same server for every project of the user. A server registered under another
//! name, or bundled in a plugin (whose tools are named after the plugin), has
//! tools the matcher does not hold: the hook does not keep their calls, and the
//! tools refuse to write (`not_tied`).
//!
//! `variables` are the settings in order, each with its `name` and `value`;
//! `export` and `unset` are the shell lines made from them. Only the settings
//! that receiving needs are shown: the metrics exporter is not set.
//! `hook_settings` is the fragment of the settings file whole: where the file has
//! no `hooks` it is the value to write, and where it has, each event's entry is
//! added to the list of that event, beside the entries already there, as the text
//! says. `remove_hooks` is the sentence of the text that says how to take the
//! entries out again.
//!
//! ## Output
//!
//! Standard output holds the result, and nothing else: text for a person, or
//! with `--json` exactly one JSON document followed by a line break, except for
//! `listen`, which prints two (the line that says where it listens, and the
//! totals when it stops), a line each, and `export`, `classes --sorted` and
//! `outcomes --sorted`, which print one JSON line for each line of their
//! document whatever `--json` says. The text
//! has no colour and no layout that depends on the width of the terminal. `hook`
//! prints nothing on standard output at all, except what `--help` and `--version`
//! print.
//!
//! Every JSON document that writes a time says in `conventions.time` how a time
//! is written, with the same sentence: a document of one object among its
//! members, and `export --format json`, `classes --sorted` and
//! `outcomes --sorted` in their header. `export --format otel-genai` is not a
//! document of tokenprobe's own form and does not.
//!
//! Standard error holds the error, when there is one, and a notice:
//! `export --format otel-genai` writes the line
//! `tokenprobe: notice: <sentence>` after its output when it left out calls that
//! have no time (see its section above), and `export`, in either format, writes
//! one when files of the ledger could not be read (see "Damaged files"), as do
//! `classes --sorted` and `outcomes --sorted`, in the same words (what the files
//! held is "not in the output", for it is not an export alone); `setup`
//! writes one when it could not work out the path of the program. A notice is
//! not an error: it does not
//! change the exit code, and standard output is whole. `hook` says what went
//! wrong the same way, with no notice or one, and exits with 0 (see its section
//! above); a usage error of `hook` is one such line too.
//!
//! A usage error (a wrong argument, or no command) is the argument parser's
//! own text on standard error, which is several lines, except that of `hook`,
//! which is one line. Every other error is one
//! line, `tokenprobe: <message>`, on standard error, with the causes after the
//! message separated by `: `. In both cases standard output stays empty, with
//! `--json` too. `--help` and `--version` print on standard output.
//!
//! ## Exit codes
//!
//! | code | meaning |
//! |------|---------|
//! | 0 | the command did what it was asked, and where it asks a question the answer is yes: a report of an empty ledger is 0, so is a `links` whatever it finds (it asks no question: a commit left unlinked, or a run with no link, is no answer of no), so is an `outcomes` whatever it finds (it asks no question either: a commit judged `loss`, or `unknown` because its evidence could not be read, is no answer of no), so is a `measure` whose figures can be trusted and that gives the measure, so is a `reconcile` in which every call that can be compared agrees (a range with no call included; a call that agrees with a note only, `agreeing_marked`, agrees; a call only the events saw, of a kind the record does not carry, `outside_record`, is not asked to agree and does not change the answer, a session of nothing else included), so is a `listen` that was stopped by a signal, and so is an `export` that wrote its end line, whatever it holds: `export` asks no question, and neither a call that could not be priced nor a call left out of `--format otel-genai` for having no time changes its code; so is a `classes` whatever it finds (a call left unclassified or not observed is no answer of no), and so are `classes --sorted`, `outcomes --sorted` and `work export` that wrote their end line, a `work say` that recorded a statement or found the same one already the last, and a `label` that recorded a label or found the same one already kept; and so is a `hook` whatever happens, an input it could not read, a ledger it could not open and a wrong argument after its name included, because a hook that exits with 2 stops the tool call it hooks; and so is a `correct` that recorded a correction, or found the same one already kept by another command |
//! | 1 | the command answered no: `reconcile` found a call with a finding that points to a disagreement, or one that only one path observed and the other should have (`in_disagreement`, `missing_from_record`, `missing_from_events`): a call only the events saw is one the record should have unless its kind is one the record does not carry, so an event of a kind that is not listed, or with no kind, answers no; or `measure` found that the figures cannot be trusted, and gives the reasons and no measure. It is an answer, not a failure: the whole output is on standard output and standard error is empty. `work place --stdin` exits with 1 too when not every line was kept or already kept (`written` is `none` or `part`): each line's result is on standard output, and what stopped the writing, when something did, is on standard error |
//! | 2 | the command could not, which `hook` never says after its name: the arguments are wrong (the parser's usage error, `setup` without `--print` included, `outcomes`, `measure` or `classes` given neither or both of its two ways to name a definition or rules, `--sorted` given with `--print`, `outcomes --sorted` given no rules, `outcomes --session` given a definition of unit `work`, `measure --session` given a definition of unit `work` (refused by the core before it reads anything of the ledger), `work export` given a definition of unit `run`, and one before the name of `hook` that hides it), the ledger's location cannot be worked out, `report`, `reconcile`, `links`, `outcomes`, `measure`, `correct`, `label`, `classes` or `export` is given a directory that is not a ledger (one line that names it and says so, and nothing is created in it), or a ledger of a later version than the program reads, a `label` is refused (the ledger has no call of the session, or another command recorded another label at the same time) or wrote the label and could not read it back, the session or the word given to `label` is not valid, a mark of `work` is refused (the scope has nothing open to stop or nothing stopped to continue, no start declared the work, the work has another label, the directory is in no worktree, no session is named, a work mark file cannot be read, or another command marked the scope at the same time: nothing is written) or was written and could not be read back, a `work declare` is refused (another label) or was written and could not be read back, a `work say` is refused (no start or declaration made the work known, its statements are not one chain, or another command made a statement of it at the same time: nothing is written) or was written and could not be read back, a `work place` of one placement is refused (the message says why: the words of `work place` above) or was accepted and could not be written, what `work place` is given is not a placement (a value that is not an id, a missing option, a line of standard input that is not one), or what it checks against cannot be read, the id or the label given to `work` is not valid, the rules given to `classes --rules` or `outcomes --rules` cannot be read or are not valid, labels follow one that is not kept and is in no file, the ledger cannot be opened or read (a stray or foreign entry in it, two commit sightings of one identity, and corrections that follow one that is not kept and is in no file; a file that cannot be read back is not this: it is a damaged file, and the command goes on), a `correct` is refused (no sighting claims the commit, nothing in the ledger names the run, there is no link to remove, or another command recorded another correction at the same time: nothing is written, and the message says why), a `correct` that wrote the correction and could not read the corrections again to show it (a file that cannot be read, corrections that are not one chain, or the correction gone: the message begins `the correction is recorded`, where the others about a correction that could not be made begin `the correction is not recorded`, and running the command again adds the same correction to the chain once more, so look at `links` first), the hash given to `correct` is not 40 lowercase hexadecimal digits or an id it is given is not valid, the path given to `import` cannot be imported, the price table given to `report --prices`, `links --prices`, `outcomes --prices`, `classes --prices` or `export --prices` cannot be read or is not valid, the definition given to `outcomes --definition`, `measure --definition` or `work export --definition` cannot be read or is not valid, the text given to `outcomes --github`, `measure --github` or `work export --github` is not `OWNER/NAME`, the outcomes or the measure cannot be worked out (what `links` reads cannot be read, the clock that gives the time of the judgement fails, the unreadable records cannot be counted, or, for `measure`, a sum of the measure does not fit; evidence that cannot be read is not this: the commit is `unknown`, and for `outcomes` the code is 0, where for `measure` the cost of its run, or under the unit `work` of its piece of work, counts toward the cost not settled, and the code is 1 when that is above the bounds), `listen` cannot listen on the port or fails to serve, a total, a computed cost or the input converted for `--format otel-genai` does not fit (a price or a count of a size no real table has), a call happened before 1970 and `--format otel-genai` cannot give it a time, or the output cannot be written (a closed pipe included) |
//!
//! What was stored before a failure stays, and the same `import` can be run
//! again once the cause is fixed.
//!
//! ## Compatibility
//!
//! The `v` member of each JSON document is its version: 1, but for the documents
//! of `classes`, `outcomes`, `export --format json`, `correct` and the sorted
//! entries of `classes` and `outcomes`, whose version is 2, and `links`, whose
//! version is 5; `tokenprobe.works` of `work export` is 1. A member may be added without raising `v` only when a reader
//! that ignores members it does not know stays correct. A member's meaning or
//! type changes only with `v` raised. The text output is for a person and
//! carries no such promise: read the JSON.
//!
//! The version of `classes`, `outcomes` and `links` was raised from 1 to 2
//! because a place was added that the figures of 1 did not have, and a reader of
//! 1 that adds up the places it knows does not get the whole: `shares` and
//! `kinds` of `classes` gain `not_observed` (and a run's `kind` may be
//! `not_observed`), `parts` of `outcomes` gains `not_observed` (and so does each
//! kind's `calls_by_kind`, and a run's `part`), and `parts` of `links` gains
//! `not_observed` (and a run's `part`). The calls that 1 put in `direct` because
//! no event said what they were for, and in `no_link` or `without_link` because
//! no sighting of their session exists, are in `not_observed` in 2. A call that
//! an event observed, and a run of a session a sighting was seen in, are where
//! they were. No other document changed its version for that reason.
//!
//! The version of `export --format json` was raised from 1 to 2 for another
//! reason: the meaning of a member changed. `occurred_at.value` of a call was the
//! nanoseconds since the Unix epoch in a string, and is RFC 3339 in UTC (ADR-90).
//! Both are strings, so a reader of 1 that is given 2 reads it without an error
//! and misreads it, and only `v` tells them apart. To get the nanoseconds of 1
//! back, parse the text: the seconds since the epoch times 10^9, plus the
//! fraction written out to 9 digits. `export --format otel-genai` is not changed:
//! its times are still the nanoseconds in a string.
//!
//! The version of `links` was raised from 2 to 3 and that of `correct` from 1 to
//! 2 for the reason `export` was: `seen_at` and `made_at` were nanoseconds in a
//! string and are RFC 3339 in UTC (ADR-92). A reader of the earlier version reads
//! either string without an error, and only `v` tells them apart. To get the
//! count back, parse the text.
//!
//! The version of `links` was raised from 3 to 4 because two members and two
//! values were renamed, so that one place of a run has one word in every
//! document (ADR-96): `parts.with_link` is `parts.linked`, `parts.without_link`
//! is `parts.no_link`, and a run's `part` is `linked` or `no_link` where it was
//! `with_link` or `without_link`. `not_observed` is as it was. A reader of 3 that
//! ignores a member it does not know would lose a part, and its parts would no
//! longer add up to `totals`. Read the new names. `outcomes` and the sorted
//! entries already wrote these words and are not changed.
//!
//! `label`, `measure` and `outcomes` gained `conventions` (its `time`) without
//! raising `v` (ADR-93): their times were RFC 3339 in UTC already, no member
//! changed its meaning or type, and a reader that ignores the member stays
//! correct. The rule above, that a member is added without raising `v` only when
//! such a reader stays correct, does not forbid this addition, and ADR-93 decides
//! that the condition is enough for a member added only to state what already
//! held, which changes the meaning, the type and the text of no member;
//! `outcomes` stays 2 by that decision, though no release carried 2.
//!
//! `paths_disagree` of `measure` gained `events` without raising `v` (ADR-93,
//! ADR-115): it states that the events hold no call of the range, which held
//! already, and no member changed. A reader that ignores the member, or meets
//! a value of it that it does not know, reads `paths_disagree` and its `calls`
//! as before and stays correct.
//!
//! `work` of `outcomes` and the end line of `tokenprobe.works` gained
//! `estimates_passed_over` without raising `v` (ADR-117): a reader that
//! ignores it stays correct, since no other member moves for it.
//!
//! The document of `classes --sorted` and `outcomes --sorted` is one document,
//! as the stream of `export` is, made of all its lines: its version, 2, is the
//! `v` of the header line, and it is its own: a change of `export` does not
//! raise it. A line is read by its `kind`; a reader that ignores a member it
//! does not know stays correct, and the meaning or the type of a member changes
//! only with `v` raised. That `outcome` is on the lines of `outcomes` and on
//! none of `classes` is part of the form, not a member that comes and goes.
//! Version 2 only adds members, `outcome.links` on the lines of `outcomes` and
//! `conventions.links` in the header, so a reader of 1 that ignores the members
//! it does not know stays correct; `v` is raised to mark that the lines
//! changed. The header of `classes --sorted` reads 2 as well, with its lines
//! unchanged. Version 1 was in no release. The raise was made because the issue
//! asked that the version mark that the lines changed (ADR-91); adding a member
//! does not by itself raise `v` (ADR-93).
//!
//! The stream of `export` is one document, made of all its lines, and its version, 2,
//! is the `v` of the header line; a line of a call or the end has none, and a
//! line is read by its `kind`. The promise about members is the same as for the
//! other documents: a reader that ignores a member of a line it does not know
//! stays correct, and the meaning or the type of a member changes only with `v`
//! raised.
//!
//! In `links`, `made_by` of a link is a member whose values may grow: `sightings`
//! says the link was drawn from a commit sighting, `correction` that a
//! correction made it, and a link of another origin has another value. A reader
//! that does not know a value reads the link as not drawn from a sighting, and
//! stays correct, so a value added later does not raise `v`. That a later
//! change of the evidence moves a commit from one judgement to another, or a run
//! from one part to the other, is a change in what was found, and not in what a
//! member means. `reason` of a commit that is not linked is a chain of which
//! each reason means that the ones before it did not hold, so a value is not
//! added to it as one is to `made_by`: a new reason raises `v`.
//!
//! `report --by prompt` adds `prompts` after `runs` and `conventions` last, and
//! only under that option: without it the document has neither. Its `v` stays 1,
//! since the members state what the ledger held, and a reader that ignores them
//! stays correct (ADR-93, ADR-101). `report --by work` adds `work` after `runs`
//! and `conventions` last in the same way (ADR-106).
//!
//! The lines of a call of `export --format json` and of the sorted entries gained
//! `work` after `prompt`, their headers `conventions.work` and their end lines
//! `place_damaged_files`, without raising `v` (ADR-93, ADR-108): both stay 2. A
//! reader that ignores the new members stays correct, and no member changed its
//! meaning, its type or its text: `damaged_files` still names the files whose
//! facts are not among the lines, and the prompt and stamp files, whose calls
//! are among them, are apart in `place_damaged_files`.
//!
//! The same lines gained `placed` after `work`, and their headers
//! `conventions.placed`; `work.outside` of `report --by work` gained
//! `run_reasons` and `runs`; none raises `v` (ADR-93, ADR-109). `work` still
//! names the part of `report --by work` the call is summed in, and
//! `place_damaged_files` the files a place is decided from that could not be
//! read, now of the records of tool calls, the run starts and the instructions as
//! well. What changed is where a call of a subagent's run is placed (ADR-109),
//! none of which was in a release:
//!
//! - It is placed by the instruction it answers, never by the prompt id it
//!   carries. A call after the result of a tool with no new instruction moves
//!   from the work of the prompt id it carries to the work of the prompt of the
//!   tool call that started its run. A call that answers a later instruction of
//!   the main run is in the work of the prompt that sent it.
//! - A call that answers a message from another subagent, and a call after a
//!   compact summary of its transcript, were in the work of the prompt id they
//!   carry, and are outside any work, under `instruction_from_run` and
//!   `instruction_not_reached`.
//! - A call whose run's start was not read is outside any work under
//!   `run_start_not_seen`: so is every subagent's call of a ledger whose
//!   transcripts were not imported, which was in the work of the prompt id it
//!   carries. Importing the transcripts again, the last step of a change of
//!   format (see "Where the ledger lives"), adds the starts, the instructions and
//!   the records of the tool calls, and the calls are placed; a subagent whose
//!   transcript is gone stays `run_start_not_seen`.
//! - A subagent's call with no prompt id was in `no_prompt` and is placed by its
//!   route; `no_prompt` holds only calls placed as calls of a main run: a call of
//!   a main run, or a response of a main run copied into a subagent's file (its
//!   `placed.steps` hold `copied`).
//! - A response of the run that started a subagent, copied into the subagent's
//!   transcript, is placed as a call of the run that started it.
//! - The hook's settings add `Agent` and `SendMessage` to the matcher of
//!   `PreToolUse` (see `setup --print`).
//!
//! The work placements (ADR-110) change the same members again, and raise no
//! `v` either, since none of them was in a release: no released reader reads
//! them, and the next release is the first to write this form. The `work` of a
//! line in a group gains `tie` and `by`, and `basis` for a placement; `work`
//! gains the reasons `placed_none` (with `basis`) and `placement_broken` (with
//! `subject`); `placed` gains `late`. In `report --by work`, the calls,
//! figures and findings of a group move from the group into its two ties,
//! `record` (with `by`) and `estimate`, and no member adds the two;
//! `work.outside` gains `placed_none` and `placement_broken`; a group's
//! `prompts` counts only the prompts the routes of its calls reached;
//! `work_without_calls` and a group's `label` read the work declarations as
//! well; `work.damaged_files` counts the work placement files and the work
//! declaration files, and `place_damaged_files` the work placement files. A
//! ledger with no placement writes what it wrote before, but for the figures
//! of a group being under `record`, and `tie`, `by` and `late` on the lines.
//! `work place` and `work declare` are new commands.
//!
//! With the tools of `tokenprobe mcp` (ADR-112), none of which was in a
//! release and none of which raises `v` (ADR-93): a line's `placed` gains
//! `marks` before `late`, and `work.by` the word `tool_mark`; a group's
//! `record.by` gains `tool_mark`; `work.outside.reasons` and `prompts` gain
//! `marks_disagree`; each item of `work.findings.disagreements` gains `reason`,
//! and its `named` the word `tool_mark` in `from` with the keys in `marks`;
//! `work.findings` gains `held_back` and `tool_marks_unplaced`; a mark and a
//! statement gain `tool_call`; `place_damaged_files` counts the work mark files
//! that cannot be read. The ledger gains the kinds `work_tool_calls` and
//! `work_tool_call_disputes` of format 2, and a tie the tools `work_mark`
//! (with the one of `start`, `continue` and `stop` called) and `work_say`; a
//! mark or a statement file without `tool_call` is a command's, as every one
//! written before is. A ledger in which no tool marked writes what
//! it wrote before, but for those members.
//!
//! What came of a piece of work (ADR-111) adds members and raises no `v`
//! (ADR-93). `outcomes` gains `unit` in `definition`, `work` after `runs`, and
//! `work` and `counted` on each commit; the lines of `outcomes --sorted` gain
//! `work_outcome` after `outcome`, and their header `unit` in `definition` and
//! `conventions.work_outcome`; `work status` gains `stated`, and its
//! `damaged_files` counts the work statement files after the others. Under a
//! definition of format 1, or of format 2 and unit `run`, `unit` is `run` and
//! the others are `null`, and every member that was there is what it was, so a
//! reader that ignores the new members stays correct: `outcomes` and the
//! sorted entries stay 2, and `work status` 1. The text of `outcomes` gains the
//! line `unit:`. A definition file of version 1 is read as before; version 2
//! adds `unit`, written always (see [`infra::definition`]). `work say` and
//! `work export` are new commands, and the work statement a new kind of fact of
//! the ledger's format 2. `tokenprobe.works`, the document of `work export`, is
//! one document made of all its lines, as the sorted entries are: its version,
//! 1, is the `v` of the header line, and it is its own. A line is read by its
//! `kind`; a reader that ignores a member it does not know stays correct, and
//! the meaning or the type of a member changes only with `v` raised.
//!
//! The ledger is marked with the version of its format: `ledger.json` holds
//! `{"v":1}`, or `{"v":2}` from the first fact of format 2 kept in it (a prompt
//! submission, a prompt stamp, a work mark, a work declaration, a work
//! placement and its key or a work statement, which `work` writes, a tie of a tool
//! call, which `hook` writes, or a tool use, a run start or an instruction of a
//! call, which `import` writes from a transcript), which
//! only a first write of a fact of format 2 raises, under a lock, and nothing
//! lowers (ADR-101). A program refuses a ledger whose marker names a later
//! version than it reads, and a reading command refuses a directory without the
//! marker (ADR-85). A build from before the prompt submissions reads only format
//! 1, so it refuses a ledger of 2 as one of a later version, and a ledger
//! that nothing of format 2 was written into is read by both.
//!
//! `export --format otel-genai` has no `v`: its lines are not a document of
//! tokenprobe's, but the form of the OpenTelemetry file exporter for OTLP's JSON,
//! with the names and rules of the GenAI conventions of the version that the
//! attribute `tokenprobe.semconv.genai` of each line's scope names. The
//! attributes of GenAI are all of stability Development, so a version of the
//! conventions can rename or drop one; a line follows another version only when
//! that attribute says so. An attribute under `tokenprobe.` may be added, which
//! a reader that looks attributes up by name does not see. A line has no version
//! of its own to raise, so the meaning or the type of an attribute under
//! `tokenprobe.` is not changed: a change of meaning is a new name.
//!
//! # Security
//!
//! The command reads four environment variables, in one place: `TOKENPROBE_LEDGER`,
//! `XDG_DATA_HOME`, `HOME` and `APPDATA`, only to decide where the ledger is.
//! It reads the transcripts at the path given to `import`, the price table at
//! the path given to `report --prices`, `links --prices`, `outcomes --prices`,
//! `classes --prices` or `export --prices` (and nowhere else: no
//! environment variable or setting names a table), the rules of classification
//! at the path given to `classes --rules` or `outcomes --rules`, and reads and
//! writes the files of the ledger's directory; it makes no outgoing network
//! connection, sends nothing anywhere and checks for no update (REQ-35), but
//! for `outcomes --github` and `measure --github`, below. The
//! one thing it opens is the listener of `listen`, at `127.0.0.1`, which no
//! option can change: nothing outside the machine can reach it.
//!
//! `outcomes` and `measure` read the definition at the path given to
//! `--definition`, read the evidence the same way, and each
//! starts the `git` found on the `PATH` in the directory given to
//! `--repository`, which reads that repository and writes nothing: whether it has
//! a commit, whether a ref reaches it, and the full hashes of commits whose
//! message names it as reverted. It reads no message, author or path into what
//! it prints, with one exception: the reason of an `unknown` (`basis.reason`,
//! `rows[].reason`) may quote the first line of git's or gh's error, which can
//! hold a path. That line is printed, never kept. Only with `--github OWNER/NAME` does anything leave the machine: it
//! starts your own `gh` (its login, its host) for two kinds of read request, the
//! repository `OWNER/NAME` once and, for each commit a `pull_request` row reads,
//! that commit's full hash. Without `--github` no process of `gh` is started and
//! no connection is attempted.
//!
//! `hook` reads the JSON that Claude Code writes on its standard input, and of it
//! only the members that `infra::claude_code` lists as read: the event, the tool,
//! the session, the working directory, the ids of the tool call and of the agent,
//! the prompt id (`prompt_id`, of a `UserPromptSubmit` input and of a
//! `PreToolUse` input of `Bash`, `Agent` or `SendMessage`), the agent id a
//! `SendMessage` call is addressed to (`tool_input.to`, the one member of a
//! tool's input it reads), and the short hashes of git's summary lines in the
//! output of a Bash call, which are found and the output dropped. It does not
//! read `transcript_path`, `scratchpad_dir`, any other member of `tool_input`
//! (the command and the subagent's prompt included), `error` or `prompt` (the
//! text of a prompt), and a `UserPromptSubmit` input is read for its session, its
//! prompt id and its working directory alone, so the tool is not read from it.
//! For a prompt submitted it also reads the variable `TOKENPROBE_WORK`, which
//! names the work the prompt is in, and starts `git` once in the working
//! directory to ask for the top of its worktree (ADR-106). Before a call of
//! `Agent` or `SendMessage` it opens no repository and starts no `git`. It starts the
//! `git` found on the `PATH`, in the working directory the input names, with the
//! environment it was started with, to read the repository the call ran in (the
//! variables that would send git to another repository, or change what it prints,
//! are removed: see `infra::git`); the variables named above are the only ones
//! the command itself reads, and git's process inherits the rest. What it keeps is what ADR-64 lists: the session id, the
//! agent id, the tool call's id, the short hashes, what the repository answered for
//! them, the digest and position of each journal of `HEAD`, the entries a call
//! added (their values and whether an entry amended another), and the times; and,
//! of a prompt submitted, its session id and its prompt id (ADR-101) and, in its
//! stamp, the id of the work it is in and which sources named it (ADR-106); and,
//! of a tool call's tie, its session id, agent id and tool call id, the word of
//! its tool, the agent id it was addressed to, and its prompt id or a word that
//! says there is none or that it is not an id (ADR-109). A
//! work mark, which `work` writes, holds the id and the label you gave, its
//! scope (a session id, or the SHA-256 of the path of the top of a worktree),
//! the time, and the session the command ran in. It
//! keeps no command, no output, no branch name, no subject, no author, no text of a
//! prompt and no path, the working directory included. A line on standard error may hold what git said,
//! which can hold a path: it is shown and not kept.
//!
//! Inside the machine the listener is open to any process, and a page of a
//! browser is a process that can make a request to it: a form or a `no-cors`
//! request needs no permission, and a name that the page controls can be made to
//! point at `127.0.0.1`. So both of its paths refuse a request that has an
//! `Origin` (a browser sends one from a page) or a `Host` that is not its own
//! address and port, and take only `application/json` with no compression. The
//! exporter of the provider sets none of these and passes; a page cannot make a
//! request that does. What a process that is not a browser sends is what that
//! process wrote, and is received as such. `setup` only prints; it sets nothing
//! and reads nothing.
//!
//! A price table is written by the user and is never stored in the ledger. What
//! of it reaches an output is, with each computed cost, its `version`, its `date`,
//! its currency and the SHA-256 of its file's bytes; its path and its prices do
//! not. An error about a table names its path and may quote the part of the file
//! that is wrong, which is the user's own text.
//!
//! `export` is written to be handed to other tools, and what it holds is what the
//! ledger holds of each call: the session id, the request id, the agent ids of
//! the run and of its parent, the prompt id, the model name, the token counts,
//! the cost the provider reported, the computed cost with its table's reference,
//! and the marks with the values they carry. An id is as the provider wrote it
//! and says nothing of what was asked, and a model name is the provider's. It
//! does not hold the text of a prompt or of an answer, the input or output of a
//! tool, or the path of a file the work touched, none of which the ledger keeps
//! (see below), and it does not hold the ledger's own path, which may hold a user
//! name: the header says by which rule the ledger was found and not where. The
//! form `otel-genai` holds the same, with the marks as their kinds only: the
//! session id is the conversation id of each span, and the trace id and the span
//! id are digests of the session id and of the request id. It holds no header, so
//! it does not say where the ledger was, and no path of the price table, which is
//! not written by either form.
//!
//! `classes --sorted` and `outcomes --sorted` write what an export writes of each
//! call, and with it the place the rules gave the call, the rows that gave it
//! (indexes into the rules the user wrote), the kind of its run, the types of the
//! agent its observations name and, from `outcomes`, the outcome part of its run,
//! the full hashes of the commits it is linked to (as `links` writes them) and
//! the definition judged under. The ledger is named by the rule that found
//! it and its path is not written; no path of a repository is, no text of a
//! prompt or a message, no ref and no name or address of a
//! repository (`github` is the `OWNER/NAME` the user gave, as `outcomes` echoes
//! it). The rules and the definition are named by their `id`, `version`, `date`
//! and the digest of their text, not by the path they were read from. Reading
//! them starts no process beyond those `outcomes` starts (`git`, and `gh` with
//! `--github`), and sends nothing anywhere.
//!
//! A transcript path given by the user can appear in an error message (naming
//! the file that could not be read) and is not stored: the ledger keeps what the
//! records say about calls, and for a line that cannot be read only its digest,
//! its size and why it was refused, never its bytes. The ledger keeps no prompt
//! text, no tool input or output and no file path of the work.
//!
//! # Limitations
//!
//! - Only `report --by prompt`, `report --by work`, `outcomes` and `measure`
//!   under a definition of unit `work` and `work export` bundle the calls or
//!   the commits by prompt or by piece of work. `links`, `classes`, `outcomes`
//!   and `measure` under a definition of unit `run`, and the sorted entries
//!   still bundle by run; `measure` under the unit `run` is spread over
//!   sessions, and a label gives one kind to a whole session. The lines of
//!   `outcomes --sorted` under the unit `work` say what came of the piece of
//!   work of each call beside the part of its run. These are open in ADR-107.
//! - A commit is placed in a piece of work only by the tool calls that made it,
//!   which the hook tells by the entries added to a journal in the call's span.
//!   A commit made by a call whose journal could not be read, or whose hook
//!   input carried no tool call id, is claimed from its output alone, which
//!   does not say that the call made it: it is outside any work with
//!   `maker_not_in_span` (ADR-111). A commit is never placed by the placement
//!   of a call, since the record of a tool call keeps no request id, nor named
//!   in a placement itself. That a piece of work made no commit is never said:
//!   a Bash call that saw nothing keeps nothing, so such work is `not_observed`.
//!   A statement of `work say` is kept as said and checked against nothing.
//! - A mark of the `work` command reaches only the prompts submitted after it,
//!   and only where the hook runs: a mark it makes while a prompt runs, by a
//!   person or by the agent through its shell, starts with the next prompt, and
//!   places no prompt that was submitted before. Only a mark of the tools of
//!   `tokenprobe mcp` reaches the prompt it was made in (ADR-112). A prompt
//!   submitted before, or one call, is placed afterwards only by `work place`,
//!   with its basis (ADR-110). A work has an id and a label and nothing more:
//!   no attributes, no parent, and no time stated for a mark. These are open in
//!   ADR-107.
//! - A mark of a tool reaches its prompt as a whole: when one prompt marks two
//!   pieces of work (a switch inside it, or two subagents it started that mark
//!   different work), the whole prompt is outside, `marks_disagree`; its calls
//!   are placed one by one afterwards with `work place`. A mark made inside a
//!   subagent reaches its prompt only once the subagent's transcript is imported
//!   (until then `tool_marks_unplaced` counts it, `tool_call_not_seen`). When
//!   the stamp of the prompt did not decide, a mark of a tool does not place it
//!   (`findings.held_back`).
//! - A mark of a tool needs the hook's record of its tool call. When the hook
//!   is not installed, the server is not registered as `tokenprobe`, or the
//!   hook had not ended when the server received the call, the tool writes
//!   nothing and says so (`not_tied`). Two writers that mark the same scope at
//!   once: a tool's mark is refused (`recorded_at_once`) and the agent calls the
//!   tool again; nothing is written again for it on its behalf. Not observed:
//!   the interactive mode of Claude Code, a call of the tools inside a subagent,
//!   whether the id of a tool call is unique across sessions, and that the hook
//!   ends before the server receives the call (ADR-112).
//! - A worktree is named by the path git gives for its top directory, so a
//!   worktree that is moved is another scope: work open in it stays open under
//!   the old name, which `report --by work` lists as open, and reaches no prompt
//!   submitted in the new place. The hook asks git with `--path-format=absolute`,
//!   which git has from version 2.31; with an older git the worktree cannot be
//!   told, every stamp is `stamp_undecided`, and `work` without `--session` is
//!   refused.
//! - A prompt submission is told only for an input of `UserPromptSubmit` that
//!   carries a prompt id, so a prompt of which the hook was not run, or whose
//!   input carried none, is `not_seen`, which is not saying it did not happen.
//!   The prompt ids of the hook and of the record were found to name the same
//!   prompt only in the conditions they were measured in: one version of the
//!   provider's tool, run non-interactively. Interactive use, slash commands,
//!   a cleared, compacted or forked session, other versions of the tool, and
//!   what opens a turn after a sub-agent that ran in the background were not
//!   measured, and the report does not say a prompt there is the same.
//! - The type of an agent is read from the meta file of its record
//!   (`agentType`) and kept with each of its calls. A record imported by an
//!   earlier build has it not, so importing it again sets its agents' calls
//!   apart as differing in their attributes: the first fact stays, the type is
//!   read from the one set apart, and those calls carry the finding of an
//!   observation that differs until the ledger is imported anew. An event names every agent the user defined
//!   `custom`, which tells no agent apart and is read as no name.
//! - Classification reads no content of the work, so a call no rule covers by
//!   its run, agent, model, purpose or label stays unclassified: in this
//!   project's own records, the type of the agent alone left most calls
//!   unclassified, and a label on the session is what covers the main run and
//!   the agents of the general types. A run whose calls are of several kinds is
//!   `mixed` when its commits are counted by kind, not split.
//! - 0.1.0 classifies by rules only (see [`infra::classes`]): a rule reads the
//!   run, the agent, the model, the purpose of the call and the label of the
//!   session. There is no classification by a model reading the content of the
//!   work, none by the stages of a workflow, and none by command, path or prompt.
//!   A label belongs to a whole session, not to a part of it. The `purpose` of a
//!   call is read from its event only, so a call that no event observed (every
//!   call of a ledger made from the session records alone) is not told by a row
//!   that reads it: it is `not_observed` on that axis, and not `direct` nor
//!   unclassified. Under the template `conventional`, whose indirect rows all
//!   name a purpose, such a call is `not_observed` as to its share, and a ledger
//!   made from the session records alone has no `direct` call and no `indirect`
//!   one. Send the events (see `setup --print`) to have them. A kind that the
//!   template gives by the label of a session or the type of an agent does not
//!   read the purpose, and is given as before. One template ships,
//!   `conventional`. `measure` gives no yield for each kind of work; the split by
//!   kind is in `outcomes --rules`.
//! - A call is told as being made for a purpose from the event of the call. An
//!   event that carries no purpose (no `query_source`) is an observed event that
//!   says nothing of one, and a row that reads the purpose does not hold for its
//!   call: the call is not `not_observed`, it goes on to the next row. The share
//!   of a call is therefore as good as the events received: one received later
//!   moves the call from `not_observed` to the place its purpose gives.
//! - The report carries the cost the provider reported, summed exactly, and,
//!   when it is given a price table, a cost computed from it. Neither is a
//!   bill; the computed cost is an estimate that is as good as the table.
//! - No price is shipped: the table is the user's to write and keep right, and
//!   the project states nothing about what any model costs. A model's entry is
//!   found by its name being equal to the model's name, with no alias and no
//!   prefix, so a model named another way is unpriced, with the reason.
//! - A computed cost is never rounded. A price with more digits after the point
//!   than the limit (20 per million tokens) is refused, and a sum or a product
//!   too large for the decimal type makes the report fail with exit code 2.
//! - A call that both paths observed is priced by the event's time (ADR-51), and
//!   a difference in time is not marked: a call whose two paths give times on
//!   either side of the end of a period is priced in the event's period, without
//!   a mark.
//! - The ledger keeps one file per fact, and every command that reads the calls
//!   reads all of them (ADR-39). The time grows in step with the number of
//!   files, about 19 microseconds each: measured on a release build with the
//!   files cached by the system, `report`, `reconcile` and `links` each took
//!   about 0.07 seconds at 2,000 calls observed by both paths (4,000 files) and
//!   about 1.9 seconds at 50,000 calls (100,000 files, 69 MB). That size is the
//!   limit of this release; a larger ledger is read, more slowly. A cold cache
//!   and a ledger holding many link facts were not measured. Writing a fact
//!   syncs its file to the disk, about 4 milliseconds a file, so taking in many
//!   sessions at once takes minutes: 50,000 calls took about 3.6 to 3.7 minutes
//!   by each path.
//! - The calls `export` writes are read from the ledger whole first, as
//!   `report`'s are. The spans of
//!   `--format otel-genai` are also made whole before the first line is written,
//!   so that the number of calls left out is known; they are held in memory with
//!   the calls.
//! - `export --format otel-genai` does not make a span of a call that has no
//!   time, and gives a span no length: start and end are the time of the call.
//!   Whether a receiver takes a span of no length, which the trace definition
//!   allows, has not been checked, nor have the years of the releases of the
//!   conventions it follows (the pages do not give them). Every attribute of the
//!   conventions is of stability Development, and the OpenTelemetry file exporter
//!   is too.
//! - `export --format otel-genai` names one provider, `anthropic`, for every
//!   call, as the ledger reads one provider's records only. It writes no
//!   attribute of the conventions' for a cost, which they do not have: the
//!   costs are under `tokenprobe.`. Whether a standard cost attribute, once the
//!   conventions have one, replaces them is for ADR-33, which is open. It sets
//!   no request model, since the ledger's model is read from the response.
//! - A call that happened before 1970 has no time a span can hold, and stops
//!   `export --format otel-genai` with an error that names the call by its
//!   request id, instead of being counted among the calls with no time.
//! - The bytes of an input that could not be read are not kept, and there is
//!   no option to keep them; the ledger holds its digest, size and reason.
//! - The cost of a run that has no link is a cost per run: `links` does not give
//!   the cost of a commit that is left unlinked, and does not share the cost of
//!   the work between commits. A run with a link in `linked` has all its
//!   cost there, even when it also claimed commits that are not linked, and a
//!   run that made no commit is in `no_link` when the ledger holds a
//!   commit sighting of its session, and in `not_observed` when it holds none.
//! - The share of a session is not part of the share of the whole ledger: a
//!   commit that two sessions claim is in the range of both and is counted in
//!   the share of each (ADR-77), so the shares of the sessions do not add up to
//!   the share of the whole ledger.
//! - `links` reads the commit sightings that `tokenprobe hook` keeps, so it
//!   finds a commit only in a ledger the hooks of Claude Code (see `setup
//!   --print`) have written to: over a ledger that only `import` and `listen`
//!   wrote, it has no commit, every ratio is `null` and every run is in
//!   `not_observed`. That a session has a sighting is read from the sightings
//!   alone: a hook that ran and sighted no commit leaves none, so a session in
//!   which the hook ran and no commit was made is `not_observed` too, as one in
//!   which it never ran (the marks of a hook that sighted nothing are not read).
//! - Only a commit made in a Bash call of the agent is seen, because the hooks
//!   are those of Bash calls. A commit made by another tool, by a person, in an
//!   IDE or by CI is not sighted, so it cannot be linked to a run.
//! - The evidence of an outcome is read from a local git repository and, with
//!   `--github`, from GitHub through `gh`, and from nothing else: no other
//!   hosting service, no result of CI and no push (what the provider's events
//!   carry for a push is open, ADR-29). The templates name `refs/heads/main` as
//!   the default branch, so a repository whose default branch has another name
//!   needs a definition of your own.
//! - A commit sighting is not written with the version of the reader that made
//!   it, and `links` does not say which reader a link was drawn by. This falls
//!   short of REQ-27 and ADR-68, which ask that every figure say what it rests
//!   on down to the reader; carrying the version through the port of sightings
//!   is a change of its own, and is the open question of ADR-87.
//! - Which tool call of a run started a subagent is read from the subagent's
//!   transcript (its run start, ADR-109) and places the subagent's calls in a
//!   piece of work, on each line's `placed`. The figures of a run do not say it:
//!   a run is still told by its agent id and its `parent`, and no cost is
//!   attributed to a call that started an agent (ADR-86).
//! - Some calls of a subagent's run are outside any work because no record ties
//!   them to a prompt (ADR-109, open in ADR-107): a call that answers a message
//!   from another subagent (`instruction_from_run`: the line names the sender,
//!   and no observed id names the tool call that sent it), a call after a compact
//!   summary of the transcript (`instruction_not_reached`: the summary names no
//!   line before it), and every call of a run whose transcript was not imported
//!   (`run_start_not_seen`: no hook input was seen to name a run's start). The
//!   `parent` written in a line's `run` is still the main run when an event
//!   carries none, though the place follows the parent the run's start names.
//!   That the hook's `prompt_id` before `Agent` and `SendMessage` follows the
//!   transcript's, that the two records of a tool call ever disagree, and the
//!   interactive mode, were not observed; a disagreement is shown, not settled.
//! - The before of an amend that is known only from a transcript is not
//!   followed, so `now` follows only the replacements the journals of HEAD show
//!   (ADR-22, ADR-62).
//! - A link a person makes with `correct made` is an estimate (REQ-11, ADR-79),
//!   so under the default, which counts a record only, it is not counted: the
//!   correction that counts there is `not-made`, which removes a wrong link under
//!   every policy. `--estimates` counts the right run too.
//! - What a correction replaced is worked out when `links` reads the ledger, and
//!   changes with the policy and with the sightings received later: it is not
//!   kept in the correction.
//! - Only a commit that a sighting of the ledger claims can be corrected, and
//!   only to a run the ledger knows. A commit no hook saw made cannot be linked
//!   by a correction, and neither can a replacement (an amend) be corrected.
//! - Two commands that correct one commit at once: the second, when it says
//!   otherwise than the first, is refused, and is to be run again, which follows
//!   the first (it may then be refused for another reason, such as there being
//!   no link left to remove). One that says the same is told `already`.
//! - A correction that is written and then cannot be read back (the corrections
//!   cannot be read again to show it) is told as recorded, with exit code 2; the
//!   same command run again would add the same correction to the chain once
//!   more, so `links` is to be looked at first.
//! - A correction is never removed or changed. To take one back is another
//!   correction. A correction file that cannot be read is a damaged file: the
//!   correction it held is not counted, nor are those that follow it in its
//!   chain, and `links` names the files beside its figures. Corrections that
//!   follow one that is not kept and is in no file stop `links` and
//!   `correct` for the whole ledger, with exit code 2: move the files the
//!   message names out of the ledger, or restore the correction they follow from
//!   a backup, and record the corrections again.
//! - A damaged file costs the fact it held, and the figures do not say which
//!   fact that was: a report with damaged files is of the calls that could be
//!   read. A `measure` of the whole ledger is withheld by a damaged file, and one
//!   of a session is not (it is told beside it), since the file might have held
//!   a call of any session (ADR-84, ADR-85).
//! - A correction keeps the name and version of the command that made it and no
//!   name of a person, and no sentence of why (ADR-64, ADR-78).
//! - This build reads one provider, Claude Code: its session records, its OTLP
//!   log events over HTTP with JSON at `/v1/logs` (no gRPC, no protobuf, no
//!   compression; its metrics are not read), and the input of its hooks of Bash
//!   calls and of a prompt submitted. No other coding agent is read, and neither
//!   is a direct use of a model's API outside Claude Code. Which adapters come
//!   next is open (ADR-32).
//! - CI builds and tests on Linux only (`.github/workflows/check.yml`); macOS and
//!   Windows are not checked. SIGTERM stops `listen` on Unix only, where Windows
//!   has Ctrl-C alone. The ledger syncs the directory a file was written in on
//!   Unix only, so elsewhere a file just written has less protection against a
//!   crash of the machine.
//! - The list of kinds the record does not carry (see "Calls the record does not
//!   carry") is what was measured with Claude Code v2.1.334, in the cases
//!   measured, which did not include the values of the calls an interactive
//!   session's own turns make. Another version may write one of these calls in
//!   the record, or make a kind of call the list does not name; a call only the
//!   events saw, of a kind the list does not name, is counted as missing from the
//!   record, and `reconcile` answers no until the list is corrected. A call of a
//!   listed kind that both paths hold is compared as any call is, and is not
//!   marked.
//! - A ledger made from the session records alone does not hold the calls the
//!   record does not carry, so its `report` has neither their tokens nor their
//!   cost: the provider's events are the only path that sees them.
//! - `listen` takes JSON bodies only, uncompressed, over HTTP/1.1, and no
//!   address but the loopback one. It has no authentication: what keeps others
//!   out is the loopback address and the checks of the request, and any
//!   process on the machine that is not a browser page can still send events.
//! - Nothing is written to the settings of Claude Code or the shell: `setup`
//!   only prints, the settings of the hooks as well.
//! - The names of the members of a hook's input, and of its events, are those the
//!   inputs of Claude Code v2.1.346 carried, as measured (ADR-64). If a later
//!   version names one the reader needs otherwise, every input is recorded as
//!   unreadable, and `hook` exits with 0 all the same.
//! - A hook adds its own time to every call of `Agent` and `SendMessage`, the
//!   time to write one file of a tie, and runs no git for them.
//! - A hook adds its own time to every Bash call. Run directly, the release build
//!   took, at the median, about 47 ms before a call in a repository, and after it
//!   about 44 ms when the output named no commit, about 68 ms when it named one,
//!   and about 72 ms when the call made a commit (121 ms at most); about 12 ms
//!   outside a repository (ADR-64). What Claude Code takes to start the hook comes
//!   on top, and a busy machine makes all of it longer, since each hook starts
//!   several `git` processes.
//! - An entry added to a journal of HEAD while another Bash call of the same
//!   repository is between its two hooks lies in the spans of both calls, and its
//!   commit is linked to neither (ADR-61); an entry that only moved HEAD is not
//!   counted (ADR-70). This holds whatever worktree each call works in, because a
//!   call's span covers the journals of every worktree of its repository, and so
//!   two subagents committing at once leave both their commits unlinked.
//! - The exit code 0 of `hook` holds for an error after its name. An error before
//!   it that hides it (`tokenprobe --ledgr /x hook`, `tokenprobe --ledger hook`)
//!   is the parser's usage error with exit code 2, which stops the tool call the
//!   hook hooks; the text of `setup --print` says to put `--ledger` after `hook`
//!   for that reason. A `tokenprobe` that does not know `hook` (an older
//!   one, left on the `PATH` after the settings were written) gives the same
//!   usage error: remove the settings before going back to such a version. Nor
//!   does the promise cover the writing of the help: `hook --help` run where
//!   standard output is closed exits with 2, as every command does.
//! - What a hook waits for is bounded in two ways only: git by its deadline
//!   (`infra::git::GitRepositories::DEFAULT_BUDGET`), and the rest (reading the
//!   input, writing the ledger) by the `timeout` of the settings, which Claude
//!   Code enforces: it ends a hook that runs past it, and the tool call goes on,
//!   as measured for PreToolUse with Claude Code v2.1.346 (ADR-64). A hook that is
//!   killed by it leaves what it had written, and its input is lost.
//! - A hook whose settings give no `--ledger` and where `TOKENPROBE_LEDGER` is
//!   not set creates the default ledger on its first call, and says nothing about
//!   it.
//! - A panic outside what `hook` guards (reading the arguments, writing a line to
//!   standard error) ends the process with the exit code of a panic, 101, and a
//!   build with `panic = "abort"` aborts on any panic, so neither keeps the
//!   promise of exit 0 which holds for a build that unwinds.
//! - The output of a call that failed is not read (ADR-61, ADR-76): a commit made
//!   in a call that failed is drawn from the journals only, and is an estimate.
//! - What the order of the imports decides, the observation received first
//!   being the fact (ADR-43): (a) in a call with no event (a ledger made from
//!   the session records alone), the session and the prompt of the call are
//!   those of the record imported first, so which session a response written in
//!   the records of several sessions (what a fork writes) belongs to follows the
//!   order (and, within one import, the order of the names of the files); (b)
//!   the values of a different observation of one call that is not a copy;
//!   (c) in a call with no event that has records of two message ids, only one
//!   of them copied, whether the session of the copied one differs from the
//!   call's is marked by the order (the call is in disagreement either way). A
//!   call with an event is read the same whatever the order, for what a copy
//!   says. The record does not say which session a fork came from, and no
//!   direction is claimed without an event; it has not been measured whether it
//!   holds a field that does.
//! - A sum of the token counts of a finding that does not fit in 64 bits gives
//!   no answer: `reconcile` fails with exit 2 instead of printing it.
//! - Facts in a ledger are never removed, so a fact stored under an earlier
//!   reading of the adapter stays. A response line that is counted as an error
//!   response and was stored as a call by an earlier version stays in that
//!   ledger, and `report` and `reconcile` keep counting it as a call;
//!   `reconcile` counts it as missing from the events. To read the records
//!   again, import them into a new ledger. A new ledger holds only what is
//!   imported into it: the events received by `listen` cannot be carried over.
//! - A line is marked as an API error as measured with Claude Code v2.1.334;
//!   another version may mark it another way.
#![warn(missing_docs)]

pub use tokenprobe_core::*;
