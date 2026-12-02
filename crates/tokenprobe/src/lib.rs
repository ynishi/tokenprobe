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
//! the observations as files in one local directory, with the id source and the
//! clock it needs (`infra::ledger::open` opens it), and the adapter that reads
//! Claude Code's session records into it (`infra::claude_code`, used through
//! `infra::ledger::Ledger::import_transcripts`), and the events it exports
//! (`infra::claude_code::decode`, used through
//! `infra::ledger::Ledger::receive_events`).
//!
//! # Command line
//!
//! ```text
//! tokenprobe [--ledger <DIR>] [--json] <COMMAND>
//! ```
//!
//! `--ledger` and `--json` apply to every command and may be given before or
//! after the command's name (`setup` has no ledger and ignores `--ledger`). The parser's definition (`src/cli/args.rs`) is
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
//! whichever rule gave it. Every command that uses a ledger says where it is and
//! which rule decided it (`argument`, `environment` or `default`).
//!
//! `import` and `listen` create the directory when it does not exist. `report`
//! and `reconcile` do not: a directory that does not exist is an error that
//! says there is no ledger there, and nothing is created. A directory that
//! exists is a ledger, and one that holds nothing is a ledger with nothing in it
//! (a report of it has no calls); opening it lays out the ledger's own
//! directories in it.
//!
//! ## `import <PATH>`
//!
//! Reads the session transcripts of Claude Code at `PATH` (one `.jsonl` file,
//! or a directory searched for them, subagents' files included) into the
//! ledger. A call already in the ledger is kept once, so importing the same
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
//! calls without a prompt id: 0
//! lines not about a call: 3 of other kinds, 0 without a call key, 0 repeated
//! ```
//!
//! With `--json` the output is one document, `ImportOutput` in
//! `src/cli/output.rs`:
//!
//! ```text
//! {"v":1,"ledger":{"path":"ledger","from":"argument"},
//!  "stored":4,"already_there":0,"differing":0,
//!  "unreadable":0,"unreadable_records":0,"without_prompt":0,
//!  "lines_not_about_a_call":{"other_kinds":3,"without_call_key":0,"repeated":0}}
//! ```
//!
//! | member | meaning |
//! |--------|---------|
//! | `v` | the version of the document, 1 (see Compatibility) |
//! | `ledger` | where the ledger is (`path`) and which rule decided it (`from`) |
//! | `stored` | calls read in this import that were new |
//! | `already_there` | calls read in this import that the ledger already held, the same |
//! | `differing` | calls read in this import that differ from the one stored, and were set apart |
//! | `unreadable` | inputs met in this import that could not be read, a repeated input counted each time |
//! | `unreadable_records` | records of unreadable input the ledger holds now, one per distinct input |
//! | `without_prompt` | facts read by this import, repeats of stored ones included, whose prompt id could not be found; not the same number as the `without_prompt` of the report, which counts calls |
//! | `lines_not_about_a_call` | lines that yielded no call: `other_kinds` (a user line, say), `without_call_key` (a response with no request id or no usage) and `repeated` (a response line that repeats an earlier one) |
//!
//! ## `report [--session <ID>]`
//!
//! Reports what the ledger holds, for every session or for the one given. The
//! report puts every figure beside what it rests on: how many calls were
//! added into it and how many were left out because the record does not carry
//! the value (a call without a value is never added as zero). With `--session`
//! only the calls of that session are in the report; an id the ledger holds no
//! call of gives a report of 0 calls, and an id the ledger refuses (see
//! [`domain::ids::SessionId`]) is an error.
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
//!              "fields_differ":0,"split_mismatch":0,"differing_received":0},
//!  "without_prompt":0,"unreadable_records":0,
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
//! | `cost` | `computed` says no cost is computed (`state`) and why (`reason`), and `notice` is the sentence every report carries |
//!
//! Counts are JSON integers. On a report of an empty ledger `calls` is 0 and
//! `runs` is empty.
//!
//! ## `reconcile [--session <ID>]`
//!
//! Matches the calls the two paths received, the events of the provider and the
//! session records, by request id, and lists the calls they do not agree about,
//! each with its reason. A call does not agree when one path alone saw it, or
//! when both saw it and something was found about it (a finding, as in
//! [`domain::call::Finding`]); whether a call agrees, the counts and the ratio
//! are the core's ([`domain::reconcile::Reconciliation`]), as the rules of
//! `src/cli/mod.rs` say. `--session` and the handling of an id the
//! ledger refuses are those of `report`.
//!
//! ```text
//! $ tokenprobe --ledger ledger reconcile
//! ledger: ledger (from argument)
//! session: all
//! calls: 4
//! agreeing: 3
//! event only: 0
//! transcript only: 0
//! both with findings: 1
//! agreement: 3 of 4
//! findings:
//!   event and transcript tokens differ: 1
//! unreadable records: 0
//! calls that do not agree:
//! call: req_ee0200000000000000000001
//!   session: e1000000-0000-4000-8000-000000000000
//!   run: main
//!   seen by: event and transcript
//!   reason: event and transcript tokens differ: event input 5, output 2, cache read 3, cache write 4, total 14; transcript input 1, output 2, cache read 3, cache write 4, total 10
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
//!  "calls":4,"agreeing":3,"event_only":0,"transcript_only":0,"both_with_findings":1,
//!  "agreement":{"numerator":3,"denominator":4},
//!  "findings":{<findings>},
//!  "unreadable_records":0,
//!  "disagreeing":[{"request_id":"req_ee0200000000000000000001",
//!                  "session":"e1000000-0000-4000-8000-000000000000",
//!                  "run":{"kind":"main"},"presence":"both","tokens_absent":null,
//!                  "reasons":[{"kind":"tokens_differ",
//!                    "event":{"input":5,"output":2,"cache_read":3,"cache_write":4,"total":14},
//!                    "transcript":{"input":1,"output":2,"cache_read":3,"cache_write":4,"total":10}}]}]}
//! ```
//!
//! | member | meaning |
//! |--------|---------|
//! | `v` | the version of the document, 1 (see Compatibility) |
//! | `ledger` | where the ledger is (`path`) and which rule decided it (`from`) |
//! | `session` | the session asked for, or `null` for all |
//! | `calls` | the calls in the range; it is `agreeing + event_only + transcript_only + both_with_findings`, every call being in exactly one of the four |
//! | `agreeing` | calls both paths observed with nothing found |
//! | `event_only`, `transcript_only` | calls only the events, or only the session records, observed |
//! | `both_with_findings` | calls both paths observed, with a finding |
//! | `agreement` | `agreeing` over `calls` as the two numbers, `numerator` and `denominator`, never as a quotient; `null` when there are no calls, the text says `no calls` |
//! | `findings` | how many calls carry each kind of finding, the calls seen by one path only included; the same members as the `findings` of `report` |
//! | `unreadable_records` | records of unreadable input the ledger holds (for the whole ledger, whatever the session) |
//! | `disagreeing` | every call that does not agree, in the order of its run (by `session`, as text, then by place, as the `runs` of `report`) and within a run by `request_id`; empty when all agree |
//!
//! An entry of `disagreeing` has the call's `request_id`, its `session` and its
//! `run` (written as an entry of the `runs` of `report` writes them), its
//! `presence` (`event_only`, `transcript_only` or `both`), `tokens_absent` and
//! its `reasons`, in the order of their kinds. `tokens_absent` is `null` when the
//! call has tokens, and otherwise says why it has none (`not_carried`, or
//! `ambiguous_transcript` when several transcript observations disagree and no
//! event chose between them); the tokens themselves are in `report`. A reason is
//! an object, not a count as in `findings`: its `kind` is a member name of
//! `findings`, with the values the core's finding carries and none it does not.
//! `tokens_differ` and `split_differs` have the `event` and the `transcript`
//! values (tokens as in `report`, with their `total`; a split with
//! `five_minutes` and `one_hour`), `several_transcript_observations` has the
//! `count` of the transcript observations, `fields_differ` has the `fields` that
//! differ (`session`, `run` or `model`), and `split_mismatch` and
//! `differing_received` have no more.
//!
//! A call in an input that could not be read appears on neither path, so it is
//! in no count above; `unreadable_records` says how many records of unreadable
//! input the ledger holds, as in `report`. It does not change the exit code: when
//! it is not 0, an exit 0 means that every call that could be read agrees.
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
//! or SIGTERM: it stops taking requests, waits for the ones it has, prints what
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
//! ## `setup --print [--port <PORT>]`
//!
//! Shows what to set so that Claude Code sends its events to `listen`, and how to
//! undo it. It changes nothing, and has no option that would: `--print` is
//! required, and `setup` without it is a usage error. The shell lines to set are
//! `export` lines, the lines to undo them `unset` lines, in a text that is also
//! valid shell (the explanations are comments). `PORT` is the port of `listen`
//! (4318 when not given, the same default) and is part of the endpoint.
//!
//! ```text
//! $ tokenprobe setup --print
//! # This command changes nothing: setting these variables is up to you. If you had set any of them before, restore its earlier value instead of using unset.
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
//! ```
//!
//! With `--json` the output is one document, `SetupOutput` in
//! `src/cli/output.rs`:
//!
//! ```text
//! {"v":1,"variables":[{"name":"CLAUDE_CODE_ENABLE_TELEMETRY","value":"1"},…],
//!  "export":["export CLAUDE_CODE_ENABLE_TELEMETRY=1",…],
//!  "unset":["unset CLAUDE_CODE_ENABLE_TELEMETRY",…],
//!  "notice":"This command changes nothing: …restore its earlier value instead of using unset."}
//! ```
//!
//! `variables` are the settings in order, each with its `name` and `value`;
//! `export` and `unset` are the shell lines made from them. Only the settings
//! that receiving needs are shown: the metrics exporter is not set.
//!
//! ## Output
//!
//! Standard output holds the result, and nothing else: text for a person, or
//! with `--json` exactly one JSON document followed by a line break, except for
//! `listen`, which prints two (the line that says where it listens, and the
//! totals when it stops), a line each. The text
//! has no colour and no layout that depends on the width of the terminal.
//!
//! A usage error (a wrong argument, or no command) is the argument parser's
//! own text on standard error, which is several lines. Every other error is one
//! line, `tokenprobe: <message>`, on standard error, with the causes after the
//! message separated by `: `. In both cases standard output stays empty, with
//! `--json` too. `--help` and `--version` print on standard output.
//!
//! ## Exit codes
//!
//! | code | meaning |
//! |------|---------|
//! | 0 | the command did what it was asked, and where it asks a question the answer is yes: a report of an empty ledger is 0, so is a `reconcile` in which every call agrees (a range with no call included), and so is a `listen` that was stopped by a signal |
//! | 1 | the command answered no: `reconcile` found a call the two paths do not agree about. It is an answer, not a failure: the whole output is on standard output and standard error is empty |
//! | 2 | the command could not: the arguments are wrong (the parser's usage error, `setup` without `--print` included), the ledger's location cannot be worked out, `report` or `reconcile` finds no ledger at the location, the ledger cannot be opened or read (a damaged or foreign file in it included), the path given to `import` cannot be imported, `listen` cannot listen on the port or fails to serve, a total does not fit, or the output cannot be written (a closed pipe included) |
//!
//! What was stored before a failure stays, and the same `import` can be run
//! again once the cause is fixed.
//!
//! ## Compatibility
//!
//! The `v` member of each JSON document is its version, 1. A member may be
//! added without raising `v` only when a reader that ignores members it does
//! not know stays correct. A member's meaning or type changes only with `v`
//! raised. The text
//! output is for a person and carries no such promise: read the JSON.
//!
//! # Security
//!
//! The command reads four environment variables, in one place: `TOKENPROBE_LEDGER`,
//! `XDG_DATA_HOME`, `HOME` and `APPDATA`, only to decide where the ledger is.
//! It reads the transcripts at the path given to `import`, and reads and
//! writes the files of the ledger's directory; it makes no outgoing network
//! connection, sends nothing anywhere and checks for no update (REQ-35). The
//! one thing it opens is the listener of `listen`, at `127.0.0.1`, which no
//! option can change: nothing outside the machine can reach it.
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
//! A transcript path given by the user can appear in an error message (naming
//! the file that could not be read) and is not stored: the ledger keeps what the
//! records say about calls, and for a line that cannot be read only its digest,
//! its size and why it was refused, never its bytes. The ledger keeps no prompt
//! text, no tool input or output and no file path of the work.
//!
//! # Limitations
//!
//! - There is no computed cost: the report carries the cost the provider
//!   reported, summed exactly, and says that no cost is computed. Neither is a
//!   bill.
//! - The bytes of an input that could not be read are not kept, and there is
//!   no option to keep them; the ledger holds its digest, size and reason.
//! - Only the session transcripts and the events of one provider, Claude Code,
//!   are read.
//! - `listen` takes JSON bodies only, uncompressed, over HTTP/1.1, and no
//!   address but the loopback one. It has no authentication: what keeps others
//!   out is the loopback address and the checks of the request, and any
//!   process on the machine that is not a browser page can still send events.
//! - Nothing is written to the settings of Claude Code or the shell: `setup`
//!   only prints.
//! - `--session` selects observations, before the calls are put together (as it
//!   does for `report`). A call whose event and whose record name different
//!   sessions is, over the whole ledger, a call both paths observed, with a
//!   `fields_differ` finding; with `--session` it is a call one path observed,
//!   under the session that path names.
//! - A sum of the token counts of a finding that does not fit in 64 bits gives
//!   no answer: `reconcile` fails with exit 2 instead of printing it.
#![warn(missing_docs)]

pub use tokenprobe_core::*;
