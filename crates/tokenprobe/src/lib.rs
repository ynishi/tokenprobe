//! Label every call of agent work with its account and its piece of work, with the evidence for each label
//!
//! The umbrella crate: the one name users depend on, and the
//! `tokenprobe` command (`src/main.rs`, behind the default `cli`
//! feature). The code lives in `tokenprobe-core`; this crate re-exports
//! it. A library user writes `default-features = false` to leave out what only
//! the command needs. Its doc is the front page of the project's
//! documentation.
//!
//! tokenprobe keeps a ledger of what coding agents did: every model call, with
//! the tokens and the cost the provider reported, and the prompt, the run and the
//! session it belongs to. It gives each call an account of a chart of accounts,
//! which you manage, and a piece of work, and links the commits the agent made to the run that made them, by
//! records taken while the work happens; what was put afterwards by an estimate is
//! marked as one. Each call is written as a line, with its labels and what each of
//! them rests on. tokenprobe adds nothing up over the lines and judges nothing:
//! that is for the reader of the lines.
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
//! read with git (`infra::git::GitRepositories`), and
//! `infra::rfc3339`, the one place a date or a time is read from text, and the rules of
//! classification a user writes, with their template (`infra::classes`), a chart of
//! accounts as a file (`infra::chart_file`), and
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
//! `export` is always JSON and ignores `--json`, as do `classes`, `chart export`
//! and `work export`; `hook` prints nothing and ignores `--json`; the settings that `setup` shows put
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
//! `{"v":2}` or `{"v":3}` once a fact of that format has been kept, which a command
//! that writes (`import`, `listen`, `hook`, `correct`, `label`) writes when it
//! makes the ledger. The marker is raised by the first write of a fact of a
//! later format, under a lock, and is never lowered: a ledger that no such fact
//! was written into stays 1, and every build reads it, while a build that knows
//! only an earlier format refuses it.
//!
//! | format | kinds of fact |
//! |--------|---------------|
//! | 1 | the observations and those that differed from them, the unreadable inputs, the head marks, the commit sightings, the corrections and the labels |
//! | 2 | the prompt submission, the prompt stamp and the work mark (ADR-101, ADR-106); the tool call tie and its dispute, the transcript's tool use and its dispute, the run start and its dispute, and the call's instruction and its dispute (ADR-109); the work placement, the key of a work placement and the work declaration (ADR-110) |
//! | 3 | the version of a chart of accounts, the choice of the chart in use, and the workspace the ledger's own charts belong to (ADR-147) |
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
//! The first chart made, imported or chosen raises it to format 3; a ledger that
//! uses the provided chart and never chose another stays as it was.
//!
//! No file of the ledger is rewritten by a raise, so these need no
//! migration script. A later format that changes the form of a kind already
//! there comes with a migration script.
//!
//! A ledger may also hold the directory `work_statements`, which an unreleased
//! build wrote and nothing reads now: it is passed over, and its files stay as
//! they are.
//!
//! `import`, `listen` and `hook` create the
//! directory when it does not exist, and `correct`, `label`, what `chart` and
//! `account` write, and the marks,
//! declarations and placements of `work` need a ledger that is already there. A command that only reads (`report`, `reconcile`,
//! `links`, `classes`, `export`, `work status`, `work export`, and what `chart` and `account` show or try) lays nothing out and
//! makes nothing: it refuses a directory that is not a ledger, one line that
//! names the directory and says it is not a ledger, with exit code 2, and the
//! directory is left as it was. A directory that does not exist is not a
//! ledger, and neither is one that holds nothing: the first `import` makes it
//! one. A ledger made by a later version than the program, which has a marker
//! with a version this program does not know, is refused too, and the message
//! says to use a newer build, rather than read as if it were this layout.
//!
//! The file the user names (`classes --rules`, `chart import`, `chart apply`) is read before the ledger is
//! opened, so that a file that is wrong is refused first and touches no ledger. A
//! usage error (a choice of `--rules` and `--template` that is neither or both) is
//! the parser's, and comes before anything is read.
//!
//! ## Damaged files
//!
//! A file of the ledger that cannot be read back (cut short, or not what it
//! should be) is not an error of the command that reads it, and is not skipped
//! quietly: it costs the fact it held, and every command that reads facts shows
//! how many such files it met, next to the count of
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
//! passed over. `report`, `reconcile`, `links` and `work status` have the member,
//! `export`, `classes --sorted` and `work export` have it in their end line (and
//! tell the count on standard error too), and `import` and the commands that write one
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
//! ## `report [--session <ID>]`
//!
//! Says what the state of the intake is, for every session or for the one given:
//! how many calls the ledger holds, what was found about them, the prompts
//! submitted with no call, and the records and the files that could not be read
//! (REQ-62). It adds up no token and no cost, and writes no run and no piece of
//! work: `export` and `classes --sorted` write those of each call.
//!
//! With `--session` only the calls of that session are counted: the calls are put
//! together from the whole ledger first, and a call is in the range of the session
//! it has, which is the session its event names when it has an event (ADR-57), and
//! not of every session an observation of it names. So the same call, with the
//! same marks, is in the whole report and in the report of its session, and in
//! no other. A call whose event and whose record name different sessions, and
//! which is not a copy, is in the range of the event's session only, with a
//! `fields_differ` finding. For a call with an event, a response copied into
//! several sessions is read the same whatever order the records were imported
//! in (see Limitations for what the order still decides). An id the ledger holds
//! no call of gives a report of 0 calls, and an id the ledger refuses (see
//! [`domain::ids::SessionId`]) is an error.
//!
//! ```text
//! $ tokenprobe --ledger ledger report
//! ledger: ledger (from argument)
//! session: all
//! calls: 7
//! findings: no findings
//! calls without a prompt id: 3
//! submitted with no call in the ledger: observed, 1 of the submissions seen (damaged prompt files: 0)
//!   prompt c7000000-0000-4000-8000-0000000000b3 (session c7000000-0000-4000-8000-000000000000)
//! unreadable records: 0
//! damaged files: 0
//! ```
//!
//! With `--json` the output is one document, `ReportOutput` in
//! `src/cli/output.rs`:
//!
//! ```text
//! {"v":2,"ledger":{"path":"ledger","from":"argument"},"session":null,
//!  "calls":7,
//!  "findings":{"tokens_differ":0,"split_differs":0,"several_transcript_observations":0,
//!              "fields_differ":0,"split_mismatch":0,"differing_received":0,"copied":0},
//!  "without_prompt":3,
//!  "seen_without_calls":{"state":"observed","damaged_files":0,
//!                        "prompts":[{"session":"c7000000-0000-4000-8000-000000000000",
//!                                    "prompt":"c7000000-0000-4000-8000-0000000000b3"}]},
//!  "unreadable_records":0,"damaged_files":{"count":0,"files":[]}}
//! ```
//!
//! | member | meaning |
//! |--------|---------|
//! | `v` | the version of the document, 2 (see Compatibility) |
//! | `ledger` | where the ledger is (`path`) and which rule decided it (`from`) |
//! | `session` | the session asked for, or `null` for all |
//! | `calls` | the calls in the range |
//! | `findings` | how many calls carry each kind of finding, every kind present, 0 included; a finding marks a call and never removes one. `reconcile` lists the calls that do not agree, and the `marks` of a call's line in `export` hold the values |
//! | `without_prompt` | calls whose prompt id is absent |
//! | `seen_without_calls` | the prompts submitted that no call of the range carries (ADR-138). `state` is `observed` when the ledger holds a readable submission for the range, and then `prompts` lists them (`session` and `prompt`) and `damaged_files` is the count of prompt files that could not be read, so the list may lack a prompt that was in one; `state` is `not_observed` when it holds none, and then `prompts` is `null`: no list is not an empty list, and the report does not say that no prompt lacked a call |
//! | `unreadable_records` | records of unreadable input the ledger holds (for the whole ledger, whatever the session) |
//! | `damaged_files` | the files of the calls and of the prompt submissions that could not be read, `count` and `files` of `path` and `reason` (see "Damaged files"); the facts they held are not in the report |
//!
//! Counts are JSON integers. On a report of an empty ledger `calls` is 0.
//!
//! A prompt submission is told by the hook only for an input of `UserPromptSubmit`
//! that carries its session id and a prompt id; one that carries no prompt id is
//! a record of unreadable input, counted in `unreadable_records` as every other
//! one, and its prompt is not seen. The ids of the hook and of the record were
//! found to name the same prompt only in the conditions they were measured in
//! (see Limitations).
//!
//! ## Files
//!
//! The files tokenprobe reads or writes, and where each is described:
//!
//! | file | who writes it | described in |
//! |------|---------------|--------------|
//! | the rules of classification | you, or a template tokenprobe ships | [`infra::classes`] |
//! | a chart of accounts, and the changes given to `chart apply` | `chart export`, and you | [`infra::chart_file`] |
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
//!   reason: event and transcript tokens differ: event input 5, output 2, cache read 3, cache write 4; transcript input 1, output 2, cache read 3, cache write 4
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
//!                    "event":{"input":5,"output":2,"cache_read":3,"cache_write":4},
//!                    "transcript":{"input":1,"output":2,"cache_read":3,"cache_write":4}}]}],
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
//! | `findings` | how many calls carry each kind of finding, the calls seen by one path only included; the same members as the `findings` of `report` |
//! | `unreadable_records` | records of unreadable input the ledger holds (for the whole ledger, whatever the session) |
//! | `damaged_files` | the files of the ledger that could not be read, as in `report` (see "Damaged files"); the calls they held are not in the range, so a call that only a damaged file held shows as missing from that path |
//! | `not_agreeing` | every call whose standing answers no (`in_disagreement`, `missing_from_record`, `missing_from_events`), in the order of its run (by `session`, as text, then by place, the main run first) and within a run by `request_id`; empty when all agree |
//! | `noted` | every call that answers yes and has something to tell (`agreeing_marked` and `outside_record`), in the same order; empty when there is none |
//!
//! An entry of `not_agreeing` or of `noted` has the call's `request_id`, its
//! `session` and its `run` (`kind` `main`, or `agent` with its `id` and its
//! `parent`, which is `main` or an agent), its `presence` (`event_only`, `transcript_only` or `both`: which paths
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
//! event chose between them); the tokens themselves are in `export`. A reason is
//! an object, not a count as in `findings`: its `kind` is a member name of
//! `findings`, with the values the core's finding carries and none it does not.
//! `tokens_differ` and `split_differs` have the `event` and the `transcript`
//! values (tokens as in `export`; a split with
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
//! - A call outside the record is counted in `report` and written in `export`:
//!   it was made and it cost. Neither names the kind, which is what `reconcile`
//!   reports.
//!
//! A call in an input that could not be read appears on neither path, so it is
//! in no count above; `unreadable_records` says how many records of unreadable
//! input the ledger holds, as in `report`. It does not change the exit code: when
//! it is not 0, an exit 0 means that every call that could be read agrees.
//!
//! ## `links [--session <ID>]`
//!
//! Lists which run made which commit and on what evidence, which commits are
//! left unlinked and why, and what could not be read. A link is drawn from the
//! commit sightings a hook keeps in the ledger
//! (see Limitations for what writes them), never from the transcripts, and rests
//! on a claim made by a sighting: a commit named in the output of a call, or
//! added to a journal of HEAD during it, or both. The `strength` of a claim is
//! that of its evidence alone, before any span is compared: a claim that is both
//! is a record and every other claim is an estimate (ADR-61). That an entry is
//! also held by another call's span is not in a claim's `strength`: the reason
//! `spans_overlap` says it, and leaves the commit unlinked. Every link is listed
//! with its strength, a record or an estimate: which of them to go by is the
//! reader's (REQ-46). No share of the commits and no figure of the calls is
//! written.
//!
//! The links are worked out over every call, every sighting and every correction
//! of the ledger. The rule works each commit out first, from the sightings alone,
//! and the corrections of the commit (see `correct`) decide after it (ADR-79):
//! when they say a run made the commit and the rule links it to that run, the
//! rule's link stands, marked as checked; when they say a run made it and the
//! rule links it elsewhere or not at all, the commit is linked to that run as an
//! estimate, unless the run matches two or more runs of the ledger; when they say
//! the run the rule linked it to did not make it, and none says another did, it is
//! not linked. What the rule had judged is kept in `replaced`, which changes with
//! the sightings the ledger receives later, as the rule does.
//!
//! `--session` keeps the commits that a sighting of that session claims, and
//! those that a correction naming a run of that session decides, with what the
//! whole ledger decided of them (ADR-77, ADR-79): a commit that another session
//! also claims, or whose entry another session's span holds, is not linked in
//! the range of the session either. A commit that two sessions claim is in the
//! range of both.
//!
//! ```text
//! $ tokenprobe --ledger ledger links
//! ledger: ledger (from argument)
//! session: all
//! link: <40 hex digits> to main (session e1000000-0000-4000-8000-000000000000): record, named in the output and added to a journal
//!   claim: call toolu_01 (session e1000000-0000-4000-8000-000000000000): record, named in the output and added to a journal
//!   now: stands
//! link: <40 hex digits> to agent a0123456789abcdef, started by main (session e1000000-0000-4000-8000-000000000000): estimate, named in the output, and added to no journal
//!   claim: call toolu_02 (session e1000000-0000-4000-8000-000000000000): estimate, named in the output, and added to no journal
//!   now: stands
//! links to runs with no calls: 0
//! corrections of commits no sighting claims: 0
//! short hashes that name no commit: not found 0, several 0, not a commit 0, unanswered 0
//! sightings that read no journal: no id of the call 0, no mark 1, a mark of another repository 0, repository not read 0
//! journals read: 1
//! journals that gave no span: lost (too short) 0, lost (entry differs) 0, worktree gone 0, turned off now 0, unreadable now 0, no position (turned off) 0, no position (no entries) 0, no position (unreadable) 0, no mark (on) 0, no mark (unreadable) 0
//! unreadable records: 0
//! damaged files: 0
//! ```
//!
//! A count by reason (`short hashes`, `journals that gave no span`) names every
//! reason, 0 included: a 0 is a count that was made and found none, and what
//! could not be counted at all is not among them.
//!
//! A commit that has corrections has, after its claims, a line for each of them
//! and, when a correction replaced the rule's judgement, a line for what it
//! replaced. The times are written in UTC:
//!
//! ```text
//! link: <40 hex digits> to agent a1 (session s1): made by a correction at 2023-11-14T22:13:20Z, an estimate
//!   correction: a correction at 2023-11-14T22:13:20Z says agent a1 (session s1) made it
//!   replaced: linked to main (session s1) by record, named in the output and added to a journal
//!   now: stands
//! link: <40 hex digits> to main (session s1): record, named in the output and added to a journal; checked by a correction at 2023-11-14T22:13:21Z
//!   …
//! not linked: <40 hex digits>: a correction at 2023-11-14T22:13:23Z says main (session s1) did not make it; the link to it is removed
//! ```
//!
//! With `--json` the output is one document, `LinksOutput` in
//! `src/cli/output/links.rs`:
//!
//! ```text
//! {"v":5,"ledger":{"path":"ledger","from":"argument"},"session":null,
//!  "conventions":{"time":"RFC 3339 in UTC: YYYY-MM-DDTHH:MM:SS[.fraction]Z, the fraction of up to 9 digits written only when there is one"},
//!  "links":[{"commit":"<40 hex digits>","made_by":"sightings",
//!            "run":<run>,"evidence":"named_and_added","strength":"record",
//!            "claims":[<claim>],"corrections":[],"correction":null,"replaced":null,
//!            "now":<now>}],
//!  "unlinked":[{"commit":"<40 hex digits>","reason":"several_runs",
//!               "claims":[<run claims>, …],"corrections":[],"correction":null,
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
//!  "unreadable_records":0,"damaged_files":{"count":0,"files":[]}}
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
//! | `conventions` | what the times mean: `time` says how a time is written, the sentence of the header of `export` and of the sorted entries |
//! | `links` | each commit linked to a run, in the order of the commits: its `commit` (40 hexadecimal digits), `made_by`, the `run`, the `evidence` and `strength` the link rests on, the `claims` of that run on it, the `corrections` of the commit, the `correction` that decided or checked it, what it `replaced`, and `now` |
//! | `made_by` | what the link was drawn from: `sightings` for a link the rule made, whether or not a correction checked it, and `correction` for a link a correction made. Its values may grow (a link of another origin has another value), and a reader that does not know a value reads the link as not drawn from a sighting (see Compatibility) |
//! | `run` | the run: whether the ledger has calls of it (`in_ledger`), its `session` and its place: `kind` (`main` or `agent`) and, for an agent, its `id` and, when `in_ledger`, its `parent`. A run the ledger has no calls of is a link kept and told apart (ADR-65), and counted in `linked_without_calls`; it has no `parent`, which the hook does not carry |
//! | `evidence` (of a link or a claim) | `named_and_added` (named in the output and added to a journal), `named_only`, `added_only` (added, not named) or `added_in_failed_call`; its `strength` is `record` for `named_and_added` and `estimate` for the others. A link rests on the strongest of its claims. A link a correction made has the `evidence` `correction`, and its `strength` is `estimate`: a correction is made after the work |
//! | `claims` of a link | every claim of the run on the commit, in the order of the sightings: the `sighting` that made it (by its call, or, when the hook gave no id of the call, by the run and the time it was seen, RFC 3339 in UTC), its `evidence` and `strength`, the `entries` it rests on (the journal by the digest of its worktree's path, never the path, and the place of the entry), and `differing`: the fields (`run`, `call`, `end`, `span`) in which a later sighting of the same call differed from the first, `[]` when none did (ADR-43). A link a correction made has `[]`, a correction being no claim; the claims of the rule are in `replaced` |
//! | `unlinked` | each commit that is not linked, with its `reason` and, in `claims`, the claims of each run on it, run by run (`run claims`: the `session` and `run` the hook named, `kind` and, for an agent, `id`, and its `claims`, as above). A claim that only names the commit is among them, with its evidence. When a correction decided the commit, `claims` are those of the rule's judgement it replaced, and `replaced.claims` says the same |
//! | `reason` | `correction_run_ambiguous`: the corrections say a run made the commit, and that run matches two or more runs of the ledger, which `ledger_runs` lists (`kind`, `id`, `parent`). `removed_by_correction`: they say the run the rule linked it to did not make it, and none says another did; `run` is the run of the link that was removed. `spans_overlap`: an entry that makes the commit is in the spans of two or more calls (ADR-61), and `entries` lists each such entry (its `journal` and `place`) with the `sightings` that hold it, by name; they are the holders of the entry, and not every claimant, which `claims` lists. `several_runs`: two or more runs claim it, whatever the evidence; no more members. `run_ambiguous`: one run claims it and it matches two or more runs of the ledger, which `ledger_runs` lists (`kind`, `id`, `parent`). The reasons are tried in this order, and each means that the ones before it did not hold; the last three mean also that no correction decided the commit |
//! | `run` of `removed_by_correction`, and of an entry of its `claims` | two runs that are not the same value: the `run` of the reason is the run the commit was linked to, written as the `run` of a link (`in_ledger`, `session`, `kind`, `id`, and `parent` of a run the ledger has), and the `run` of each entry of `claims` is the run the hook named, a `kind` and, for an agent, an `id`, as in `run claims` |
//! | `corrections` | the corrections of the commit, in the order of their chain, each a `<correction>`: its `key`, the key of the correction it follows (`after`, `null` for the first), the `commit`, the `session` and `run` it speaks of (as a hook names a run), what it `says` (`made` or `not_made`) and `made_at`, RFC 3339 in UTC, as `conventions.time` says. `[]` when the commit has none. The time is data: it is not the order of the corrections, which is their chain |
//! | `correction` | the correction that decided the commit, or checked what the rule said of it, as a `<correction>`; `null` when none did. A correction that says a run made the commit, where the rule links it to that run, checks the rule's link: `made_by` stays `sightings` and the evidence stays what the sightings gave; `correction` says it was checked |
//! | `replaced` | what the rule had judged and a correction replaced, as the item of `links` or of `unlinked` it was, a `<rule item>`; `null` when no correction replaced a judgement. It is worked out when the ledger is read, so it changes with the sightings the ledger receives later |
//! | `corrections_of_unclaimed_commits` | how many corrections there are of commits no sighting claims (ADR-73). With `--session`, those that name a run of that session |
//! | `now` | where following the replacements from the commit ends (ADR-62): `stands` at `commit`, which is the commit itself when nothing replaced it, with the `through` replacements followed; `forked` at a commit with two or more afters, listed in `afters`, whatever their strength; `returns` when the chain came back to a commit already passed. Each replacement is a `before`, an `after` and the `strength` of the evidence of the after |
//! | `linked_without_calls` | commits linked to a run that the ledger has no calls of (ADR-65) |
//! | `short_hashes` | the printed short hashes that name no commit, by why: `not_found`, `several` (two or more objects), `not_a_commit` (a tree, a blob or a tag), `unanswered` (the repository could not be asked or its answer could not be read); each sighting's short hash counts once, so one printed by two calls counts twice (ADR-73) |
//! | `readings` | what the sightings could not read (ADR-72, ADR-75): `no_call_id`, `no_mark`, `mark_elsewhere` and `repository_unread` count the sightings that read no journal, each under its reason; `journals_read` counts the journals read, with entries added or none, and `journals_unread` the journals that gave no span, by why, every reason named. A commit made in a journal that could not be read is missing without being counted as missing, which is why these are reported (REQ-31). With `--session` they are the counts of that session's sightings |
//! | `unreadable_records`, `damaged_files` | as in `report`. A sighting file or a correction file that cannot be read back is a damaged file, and the sighting or the correction it held is not counted: `links` goes on and its exit code is as without it, and the file is named |
//!
//! `--session` of an id the ledger holds no sighting of gives no link and no
//! commit, but for the commits that a correction naming a run of that session
//! decides.
//!
//! ## `label --session <ID> <LABEL>`
//!
//! Gives a session a word for its kind of work, such as `fix` or `research`,
//! which a rule of `classes` can name (REQ-22). The template `conventional` reads
//! as an account the name of any account of the chart in use, an earlier name of
//! it included; a word that is none is kept, and is told by no row of the
//! template. The session is named by the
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
//! ## `work start <ID> [--label <WORD>] | continue [<ID>] | stop | status | declare <ID> | place | export`
//!
//! ```text
//! tokenprobe work start <ID> [--label <WORD>] [--session [<ID>] | --worktree]
//! tokenprobe work continue [<ID>]            [--session [<ID>] | --worktree]
//! tokenprobe work stop                       [--session [<ID>] | --worktree]
//! tokenprobe work status                     [--session [<ID>] | --worktree]
//! tokenprobe work declare <ID> [--label <WORD>]
//! tokenprobe work place --writer <NAME> [--batch <ID>] [--key <KEY>]
//!     (--session <ID> (--prompt <ID> | --call <REQUEST_ID>) | --commit <HASH> [--repository <DIR>])
//!     (--work <ID> | --none | --withdraw) --basis estimate|stated|test [--method <ID>]
//! tokenprobe work place --stdin --writer <NAME> [--batch <ID>] [--repository <DIR>]
//! tokenprobe work export
//! ```
//!
//! Names a piece of work, so that each call made for it is labelled with it, on its
//! line in `export` and `classes --sorted` (REQ-40, ADR-106). The id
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
//!   open and the session another, say), the prompt is in neither, and its calls
//!   say so (`sources_disagree`). No source is ranked above another.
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
//! "open","last_stopped","marks","open_scopes":[{"scope","work","label"}],
//! "damaged_files"}`, `open` and `last_stopped` being `{"work","label"}` or
//! `null`. `damaged_files` counts the work mark files, then the work declaration
//! files, that could not be read, `count` and
//! `files` of `path` and `reason`; a piece of work whose declaration file is
//! one shows no label from it.
//!
//! ### How a call reaches its piece of work
//!
//! A call reaches its work by ids alone (ADR-106, ADR-109, ADR-110). A call of the
//! main run: its session and its prompt id name the stamp the hook wrote when the
//! prompt was submitted, and the stamp names the work. A call of a subagent's run:
//! the instruction it answers, read from its transcript, leads to a prompt of the
//! main run. The run's opening
//! instruction (told by ids and shape: in a file holding a copy of the starting
//! tool call, the line of that tool call's result; in another, a user line, not a
//! compact summary, whose parent links pass only attachment lines up to a line
//! with no parent, ADR-113) leads, through the run's start in its transcript's
//! metadata, to the tool call that started the run, and that tool call's records
//! name its prompt; a later instruction the main run sent carries the prompt it was
//! sent in, confirmed by the main run's tool call that sent it. A nested run follows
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
//! stamp that did not decide, or none, keeps its reason, whatever work the marks
//! named, since a source that was not read may have named other work. The marks are
//! on the line (`placed.marks`), and the stamp is never changed.
//!
//! A prompt or a call can also be put in a piece of work afterwards, or in
//! none, by a work placement (`work place`, see below; ADR-110). The place of a
//! call is the last placement of the call, else the last placement of the
//! prompt its route reached, else that prompt's place by its stamp and the
//! marks of tools that reach it; the stamp, the marks and the route
//! are not changed, and the line writes the place without placements beside
//! the one that holds (`placed.late.base`). A placement made by comparing times
//! has the basis `estimate`, and a line it decides has the `tie` `estimate`,
//! where any other has `record`.
//!
//! A call in no piece of work says why. The reasons of a prompt that is in none:
//!
//! | reason | meaning |
//! |--------|---------|
//! | `stamped_none` | the stamp found no work open and no variable |
//! | `sources_disagree` | the sources of the stamp named different work: the prompt is in none, and no source is ranked above another |
//! | `marks_disagree` | the stamp and the marks of tokenprobe's tools that reach the prompt named different work, or the marks did among themselves: the prompt is in none, whole (ADR-112) |
//! | `stamp_undecided` | the hook took the prompt and could not read the work marks, the worktree or the variable |
//! | `stamp_missing` | the submission was kept and no readable stamp names the prompt |
//! | `submission_not_seen` | no hook ran for the prompt, or what it wrote cannot be read: not seen is not saying that it had no work |
//!
//! The reasons the route of a call of a subagent's run reached no prompt (ADR-109):
//!
//! | reason | meaning |
//! |--------|---------|
//! | `run_start_not_seen` | no start of the run was read: its transcript was not imported, or a nested run's parent was not |
//! | `run_start_not_carried` | the run's metadata names no tool call |
//! | `run_start_disputed` | starts that differ were read |
//! | `run_start_loops` | the starts lead back to a run already passed |
//! | `tool_call_not_seen` | no record of the tool call |
//! | `tie_disputed`, `tool_use_disputed` | records of the tool call that differ |
//! | `tool_call_run_disagrees` | a record of the tool call names another run |
//! | `tool_call_prompt_not_carried`, `tool_call_prompt_unreadable` | the records of the tool call name no prompt, or one that is not an id |
//! | `tool_call_prompts_disagree` | the two records of the tool call name different prompts, and neither is chosen |
//! | `instruction_not_seen` | the run's start was read and the call's instruction was not |
//! | `instruction_disputed` | instructions of the call that differ were read |
//! | `instruction_prompt_not_carried` | a later instruction of the main run whose line carries no prompt id |
//! | `instruction_not_confirmed` | no tool call of the main run made in that prompt sent a message to the run |
//! | `instruction_from_run` | a message from another subagent: the run that sent it is on the line |
//! | `instruction_not_reached` | the parent links end before an instruction: at a compact summary, a line with no parent, a parent not in the file, an origin of a kind not known, or an origin of an instruction's kind on a line not of its shape |
//! | `instruction_opening_not_unique` | the file holds more than one line of the shape of the run's opening instruction, and none is chosen |
//!
//! And those a work placement gives: `placed_none` (it says no piece of work) and
//! `placement_broken` (the placements of the subject branch, one follows a
//! placement that is not there, or a file under the subject's name cannot be read).
//!
//! ### `work declare <ID> [--label <WORD>]`
//!
//! Makes a piece of work known without a scope (a work declaration, ADR-110):
//! it opens and closes nothing, stamps no prompt and decides no place. It
//! does three things only: the work becomes one `work place` can put prompts
//! and calls in, it gets the label given, and it has a line in `work export`. A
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
//! Puts a prompt, a call or a commit in a piece of work afterwards, or in none, or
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
//!   hold is refused (`unknown_prompt`, `unknown_call`). `--commit <HASH>` names a
//!   commit by its full hash (ADR-114), only when the repository
//!   (`--repository`, the current directory by default) has it when the placement
//!   is received; otherwise it is refused as `commit_not_in_repository`, or as
//!   `repository_unreadable` with git's reason. It places the commit where the
//!   tool calls that made it put it in no piece of work, or where it has no link
//!   (see `work export`), and moves no call.
//! - **What it says.** `--work <ID>`, a piece of work a `start` or a
//!   `work declare` made known (else `undeclared`); `--none`, in no piece of
//!   work; or `--withdraw`, back to the place without placements. A withdraw
//!   with nothing to withdraw is refused (`nothing_to_withdraw`), and a withdraw
//!   after a withdraw is already kept, whatever its writer or basis.
//! - **Basis.** `--basis estimate` (a tie made by comparing times; `--method
//!   <ID>`, the id of the method that made it, is required, else
//!   `method_missing`), `stated` (said by a person or an agent) or `test`
//!   (put in to check the tool). The basis decides the `tie` of the place:
//!   `estimate` gives `estimate`, the others `record`.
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
//! ### `work export`
//!
//! Writes every piece of work, and every commit that is linked to a run or placed
//! in work, of the whole ledger as data, the document `tokenprobe.works`, for
//! another tool to read and to join its own judgement to by the id of the work
//! (REQ-40, ADR-143, ADR-145). It is JSON
//! Lines, written to standard output: a header, one line a piece of work, one
//! line a commit, and an end line; the global `--json` changes nothing.
//! It reads only, needs a directory that is a ledger, and starts no process.
//! It says nothing of what came of a piece of work or of a commit. Nothing a line
//! of a call gives is written again: the times, the tokens and the cost are on the
//! lines of `export --format json` and `classes --sorted` of that `work`.
//!
//! ```text
//! {"v":1,"kind":"header","format":"tokenprobe.works","ledger":{"from":"argument"},
//!  "conventions":{"time":"RFC 3339 in UTC: …","work":"work: the id of a piece of work, …",
//!                 "tie":"tie: record when …","place":"the work of a commit: …"}}
//! {"kind":"work","work":"issue-12","label":"fix","open":false,
//!  "marks":[{"scope":{"kind":"worktree","id":"<64 hex digits>"},"says":"start","made_at":"2026-12-17T10:00:00Z"},
//!           {"scope":{"kind":"worktree","id":"<64 hex digits>"},"says":"stop","made_at":"2026-12-17T12:00:00Z"}]}
//! {"kind":"commit","commit":"<40 hex digits>","link":"record",
//!  "work":{"part":"groups","work":"issue-12","tie":"record",
//!          "by":"makers","over":null,"beside":null,"breakage":null,"late":null},
//!  "made_by":[{"session":"e1000000-0000-4000-8000-000000000000","tool_call":"toolu_ex01",
//!              "run":{"kind":"main"},"evidence":"named_and_added"}]}
//! {"kind":"end","works":1,"commits":1,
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
//! | `kind` | what the line is: `header` first, `work` for each piece of work, `commit` for each commit, `end` last |
//! | `v` (header) | the version of the whole document, 1 (see Compatibility) |
//! | `format` (header) | `tokenprobe.works` |
//! | `ledger` (header) | the rule that decided where the ledger was (`from`); its path is never written |
//! | `conventions` (header) | what the members mean: `time`, as in every document; `work`, the id of a piece of work; `tie`, the tie of a commit's place and its link; `place`, how a commit is placed |
//! | `work` (work) | the id of the piece of work: the same value as the `work` of a line of `export --format json` and of `classes --sorted`, and of `work status`. Every piece of work a `start` or a `work declare` made known, a call is placed in or a commit is placed in has one line, in the order of the ids, whether or not a call or a commit is placed in it |
//! | `label` | the word its `start` or its declaration gave it, `null` when none |
//! | `open` | whether a scope has it open now |
//! | `marks` | each work mark that opens it or closes it, in every scope, in the order of the scopes and of each chain: `scope` (`kind`, `worktree` or `session`, and `id`), `says` (`start`, `continue` or `stop`) and `made_at` |
//! | `commit` | the commit by its full hash, as `links` writes it |
//! | `link` | the strength of its link to its run, `record` or `estimate` (ADR-61); `null` for a commit with no link, which has a line only because a work placement names it |
//! | `work` (commit) | its place (below) |
//! | `made_by` | the tool calls that made it: each its `session`, `tool_call` (its id, never `null`), `run` (the run of the link, as a hook names it: `kind` `main`, or `agent` with `id`) and `evidence` (`named_and_added`, `added_only` or `added_in_failed_call`); empty for `linked_by_correction`, for `maker_not_in_span` and for a commit with no link |
//! | `works`, `commits` (end) | how many lines of each kind the document holds |
//! | `damaged_files` (end) | the files of the calls, the commit sightings and the corrections that could not be read, as in `report` |
//! | `place_damaged_files` (end) | the files a place is decided from that could not be read, as `place_damaged_files` of an export names them (see `--format json`), the work mark files among them (ADR-112). The work declaration files are not among them: a declaration decides no place (ADR-110) |
//! | `work_damaged_files` (end) | the files a piece of work is read from that could not be read: those of `place_damaged_files` first, the work mark files that cannot be read among them, then the work mark files left out of their scope's chain after one that cannot be read, then the work declaration files |
//!
//! A linked commit is placed by the tool calls that made it. A tool call made it
//! when a claim of the commit's link is as strong as the link (ADR-61) and rests on
//! an entry added to a journal in the call's span: the evidence `named_and_added`,
//! `added_only` or `added_in_failed_call`, as `links` names it. A claim that rests
//! on the output alone (`named_only`) made nothing: a call that prints a hash, as
//! `git log` does, did not make the commit. Each such tool call is placed as every
//! call is (see "How a call reaches its piece of work"), by its session, its id and
//! the run of the link, reading the work placements of the prompt it was made in
//! and never a placement of a call (ADR-110). No commit is placed by a time, a
//! session or an order.
//!
//! | member of `work` (commit) | meaning |
//! |---------------------------|---------|
//! | `part` | `groups`, in a piece of work, with its id in `work` and its `tie`: `estimate` when a work placement of basis `estimate` placed a tool call that made it, or the commit itself where its own placement decided, and `record` otherwise. Or `outside`, with a `reason`: `linked_by_correction` (a correction made the link, which has no claim), `maker_not_in_span` (every claim as strong as the link rests on the output alone: a hook input with no tool call id, or a call whose journal could not be read), `makers_disagree` (the tool calls that made it are in different places), or the reason of the one place its makers reached, by the word a call's `work` gives it (`run_start_not_seen`, say), with the `basis` of `placed_none` and the `subject` of `placement_broken` |
//! | `by` | what decided the place: `makers`, or `placement`, the last work placement of the commit itself, which decides where its makers put it outside, for any reason, and for a commit with no link (ADR-114) |
//! | `over` | the reason of the makers a placement decided over, written as an `outside` writes it; else `null` |
//! | `beside` | what the commit's own placements say beside a piece of work its makers gave, where it stays: `agrees`, `differs`, or `broken` when they are not one chain; else `null` |
//! | `breakage` | how the chain is broken when `beside` is `broken` (`branch`, `unreached` or `unread`); else `null` |
//! | `late` | the placement of the commit that decided, or that `beside` compares: `{"basis","method","writer","batch","key","placed_at"}`; else `null` |
//!
//! A reader that finds no end line was given a cut document. The command says
//! on standard error how many files were damaged, when any were; the exit code
//! is 0 whatever the document holds. The lines hold no path, no prompt and no
//! text of a message: a piece of work is its id and its label, a scope a
//! worktree's digest or a session id (see Security).
//!
//! ## `chart list | new | derive | use | log | export | import | apply`
//!
//! The charts of accounts of the ledger (REQ-41, ADR-147). A chart is a tree of
//! accounts, each with an id, a name, what belongs to it, and tags of your own
//! words, such as `direct`. The accounts are what `classes` labels a call with.
//! tokenprobe provides one chart, named `conventional`: the kinds of
//! conventional commits with `research` and `planning` under `work`, tagged
//! `direct`, and what Claude Code does around the work under `overhead`, tagged
//! `indirect`. A ledger uses it until another chart is chosen.
//!
//! ```text
//! $ tokenprobe chart derive mine --use --writer me
//! $ tokenprobe account add design --under work --tag direct --writer me
//! ledger: ledger (from argument)
//! chart: mine (<id>), a copy of <id>, used by the ledger
//! version <id>, written by me at 2026-12-24T10:00:00Z
//!   add design (<id>) under work [direct]
//! ```
//!
//! | command | what it does |
//! |---------|--------------|
//! | `list` | every chart, the provided one first, and which one the ledger uses; a chart whose files cannot be read is listed with why |
//! | `new <NAME> --writer <NAME> [--use]` | opens an empty chart |
//! | `derive <NAME> [--from <CHART>] --writer <NAME> [--use]` | copies the active accounts of a chart into one of your own, with new ids, each naming the account it is a copy of; a later version of the chart copied changes nothing in the copy |
//! | `use <CHART> --writer <NAME>` | chooses the chart the ledger uses; choosing the one it uses writes nothing |
//! | `log [<CHART>]` | every version of a chart: who made it, when, and what it changed |
//! | `export [<CHART>]` | the chart as a file on standard output, with its ids and all its versions, in the form of [`infra::chart_file`]; `--json` changes nothing |
//! | `import <FILE>` | takes such a file in, ids kept: the versions the ledger lacks are written, so importing it again writes nothing |
//! | `apply <FILE> [--chart <CHART>] --writer <NAME> [--dry-run]` | makes the changes of a file of JSON lines ([`infra::chart_file`] lists them), all as one version or none |
//!
//! A chart is named by its name or its id; two charts can have one name, and are
//! then named by their ids. Where none is named it is the one the ledger uses.
//! Every change is a new version that says who made it (REQ-61), and no version
//! is rewritten. A chart is changed only in the ledger that made it: the
//! provided chart, and one that was imported, are used as they are or copied,
//! and a change of one is refused with the command that copies it. Nothing is
//! sent anywhere: a chart goes from one ledger to another as the file you carry
//! (REQ-35).
//!
//! With `--json`, `chart list` is one document, `ChartsOutput` in
//! `src/cli/output/chart.rs`: `{"v":1,"ledger":…,"charts":[<chart>],
//! "unread":[{"id","reason","used"}]}`, a `<chart>` being
//! `{"id","name","version","owner","origin"}` with `used` here: `version` is the
//! id of its last version, `owner` is `"system"` or `{"workspace":<id>}`, and
//! `origin`, the chart and the version it was copied from, or `null`. Every
//! command here and below that makes, changes, chooses or takes in a chart, and
//! `chart log`, write `ChartOutput`: `{"v":1,"ledger":…,"conventions":{"time":…},
//! "chart":<chart>,"used","says","versions":[…]}`. `says` is what the versions
//! listed are: `written` by the command, `tried` by one with `--dry-run`, or
//! `held`, for `log`; a version is written as a file of a chart has it.
//!
//! ## `account list | show | add | rename | describe | move | tag | merge | retire | restore`
//!
//! The accounts of one chart: the one the ledger uses, or the one `--chart`
//! names. An account is named by its name or its id.
//!
//! | command | what it does |
//! |---------|--------------|
//! | `list [--all]` | the accounts as a tree, with their ids, tags and descriptions; `--all` adds the retired and the merged ones |
//! | `show <ACCOUNT>` | one account, the path to it, and what a label that names it is read as now |
//! | `add <NAME> [--description <TEXT>] [--under <ACCOUNT>] [--tag <TAG>]…` | adds an account |
//! | `rename <ACCOUNT> <NAME>` | gives it another name; its id stays, and so does every label |
//! | `describe <ACCOUNT> <TEXT>` or `--clear` | says what belongs to it |
//! | `move <ACCOUNT> --under <ACCOUNT>` or `--top` | puts it, with what is under it, elsewhere in the tree |
//! | `tag <ACCOUNT> [--add <TAG>]… [--remove <TAG>]…` | gives it tags or takes them |
//! | `merge <FROM> <INTO>` | what was labelled with the first is read as the second, the first named beside it; what is under the first goes under the second |
//! | `retire <ACCOUNT>` | no rule gives it any more; what was labelled with it stays, and so does a session labelled with it by hand. One with active accounts under it is refused |
//! | `restore <ACCOUNT>` | a retired or merged account is given again |
//!
//! There is no delete: a label in another ledger that uses the chart could name
//! the account. Those that change the chart take `--writer <NAME>`, which is
//! required, and `--dry-run`, which shows the change and writes nothing: the ids
//! it shows are not those the change will have. A change that leaves every account
//! as it was is refused. No two
//! accounts of a chart have one name, a retired one included, and none is named
//! `unclassified` or `not_observed`.
//!
//! With `--json`, `list` is `AccountsOutput`: `{"v":1,"ledger":…,"chart":…}`, the
//! chart as above with `accounts`, a parent before what is under it. An account
//! is `{"id","name","description","parent","tags","state","merged_into",
//! "origin"}`: `state` is `active`, `retired` or `merged`, `merged_into` the
//! account it was merged into, and `origin` the account it is a copy of. `show`
//! is `AccountOutput`: the chart without its accounts, the `account`, its `path`
//! (the names from the top) and `read_as`, the account it is read as, itself
//! when it was not merged.
//!
//! ## `classes --rules <FILE> | --template <NAME> --sorted | --print [--session <ID>]`
//!
//! Gives each call of the range an account of a chart, under rules of
//! classification you write or a template tokenprobe makes for the chart in use,
//! and writes the calls so sorted, one line each (REQ-22, REQ-23, REQ-50,
//! ADR-134). The rules read what the ledger
//! holds that is not content of the work: where the run sits, the type of the
//! agent, the model, what the call's event says it was for, and the session's
//! label; their form and the template are described in
//! [`infra::classes`]. A call no row covers is `unclassified`, and never folded
//! into an account (REQ-25). A call that a row could not be read against is
//! `not_observed`, and is neither unclassified nor in an account: what a call was
//! made for is in its event alone, so a call that no event observed (a call the
//! records of a session hold, and no event) is not told by a row that reads it.
//! Nothing classified is kept: the same calls
//! under changed rules give a changed classification. Lines written under rules of
//! another `id`, `version` or `sha256` are not to be put against each other.
//!
//! The rules name a chart and its accounts by id. They are read against the last
//! version of that chart; when the ledger uses another, a notice on standard error
//! says so. A row that gives an account merged into another gives that one. A row
//! that gives a retired account is refused, unless it reads the label of the
//! session, which was given by hand and stays (REQ-51). Rules of the earlier format, which listed kinds and
//! shares by name, are refused with what to change.
//!
//! One of `--rules` and `--template` is required, and not both, and one of
//! `--sorted` and `--print`, and not both: the parser refuses anything else as a
//! usage error (exit code 2). `--template <NAME> --print` prints a template to
//! start from, for the chart the ledger uses; where there is no ledger it is the
//! one for the provided chart, and a notice on standard error says so. It does
//! not go with `--rules`. A chart that is a copy of one the ledger does not have
//! gets no row for the agents and the purposes, which are told by the accounts of
//! the provided chart, and a notice says which chart to import.
//!
//! `--sorted` writes JSON Lines: the header, the lines of the calls in the
//! order of their request ids, and the end line, written to standard output as
//! they are made. The global `--json` changes nothing. It reads only, and needs a
//! directory that is a ledger
//! (see "Where the ledger lives"); a file of rules that is wrong
//! is told before the ledger is opened.
//!
//! ```text
//! $ tokenprobe --ledger ledger classes --template conventional --sorted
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
//!  "rules":{"id":"conventional","version":"2","date":"2026-12-24","sha256":"<64 hex digits>"},
//!  "chart":{"id":"<id>","name":"conventional","version":"<id>","owner":"system","origin":null,
//!           "accounts":[{"id":"<id>","name":"work","description":"…","parent":null,"tags":[],
//!                        "state":"active","merged_into":null,"origin":null},…]},
//!  "kind_sources":[{"adapter":{"name":"…","version":"…"},"measured_with":"…"}],
//!  "conventions":{"input":"excludes cache reads and cache writes",
//!                 "time":"RFC 3339 in UTC: …","work":"where the call stands on the axis of work, …",
//!                 "placed":"the route the call was placed through: …",
//!                 "class":"the account the call was given, …"},
//!  "cost":{"notice":"The reported cost is not a bill."}}
//! {"kind":"sorted_entry","request_id":"req_ex01","session":"e1000000-0000-4000-8000-000000000000",
//!  "run":{"kind":"main"},"agent_types":[],
//!  "prompt":{"value":"p1","absent_reason":null},"work":{"part":"groups","work":"issue-12","tie":"record","by":"stamp"},
//!  "placed":{"steps":[],"end":"own_prompt","prompt":"p1","reached_through":null,"prompt_from":null,
//!            "instructed_by":null,"stopped_at":null,"marks":[],"late":null},
//!  "model":"example-model-small",
//!  "occurred_at":{"value":"2026-12-13T10:00:00Z","absent_reason":null},"presence":"both",
//!  "class":{"place":"account","account":"<id>","name":"fix","row":1,"merged_from":null},
//!  "tokens":{…},"cache_write_split":{…},"reported_cost":{…},"marks":[]}
//! {"kind":"sorted_entry","request_id":"req_ex02","session":"e1000000-0000-4000-8000-000000000000",
//!  "run":{"kind":"agent","id":"a1","parent":{"kind":"main"}},"agent_types":["Explore"],
//!  "prompt":{"value":"p2","absent_reason":null},"work":{"part":"groups","work":"issue-12","tie":"record","by":"stamp"},
//!  "placed":{"steps":[{"step":"start","run":"a1","started_by":"toolu_ex01","started_in":{"kind":"main"}}],
//!            "end":"tool_call","prompt":"p1","reached_through":"toolu_ex01","prompt_from":"both",
//!            "instructed_by":null,"stopped_at":null,"marks":[],"late":null},
//!  "model":"example-model-other",
//!  "occurred_at":{"value":null,"absent_reason":"not_carried"},"presence":"transcript_only",
//!  "class":{"place":"not_observed","account":null,"name":null,"row":null,"merged_from":null},
//!  "tokens":{…},"cache_write_split":{…},"reported_cost":{…},"marks":[]}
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
//! | `rules` (header) | the rules the calls were sorted under: `id`, `version`, `date` and `sha256` (the digest of their text) |
//! | `chart` (header) | the chart the rules name, as its last version has it: its `id`, `name`, `version`, `owner` and `origin`, and every account of it, the retired and the merged ones included, as `account list --json` writes them. A reader finds here the tree and the tags of the accounts the lines name |
//! | `kind_sources` (header) | what the kinds of the calls were read with, as `reconcile` writes it |
//! | `conventions` (header) | what the members mean: `input`, `time`, `work` and `placed` are those of an export, the same sentences, written first; `class` says what the `class` of a line is |
//! | `cost` (header) | the `notice` that the reported cost is not a bill, as in an export |
//! | `request_id`, `session`, `run`, `model`, `prompt`, `work`, `placed`, `occurred_at`, `presence`, `tokens`, `cache_write_split`, `reported_cost`, `marks` | the call, as an export writes it (see `--format json`), its time, its work and its route included: the same text for the same call |
//! | `agent_types` | the types of the agent the call's observations name (such as `Explore`, which a rule's `agent` reads): none for a call of the main run, one, or more than one when the observations do not agree (a rule that reads `agent` covers no such call) |
//! | `class` | the account the call was given with the row that gave it, or why it has none, as the core holds it |
//! | `place` (of `class`) | `account`, `unclassified` (no row covers the call) or `not_observed` (a row read the purpose of the call, and no event observed it). The members below are `null` for the last two |
//! | `account`, `name` | the account, by its id and by its name in `chart` |
//! | `row` | the index in `rules` of the row that gave it |
//! | `merged_from` | when the row gives an account that was merged into `account`, that first one, with its `account` and `name`; `null` otherwise |
//! | `entries` (end) | how many lines of calls the document holds, as the core counts the calls |
//! | `unreadable_records`, `damaged_files` (end) | what could not be read, as in `report`: a reader that finds no end line was given a cut document, and one that finds a damaged file knows the calls it held are not among the lines. The command also says on standard error how many files were damaged, when any were; the exit code is 0 as without them. The label files are among them, and a label a file could not give is not read |
//! | `place_damaged_files` (end) | the files of the whole ledger a place is decided from that could not be read, as in an export (see `--format json`) |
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
//! `replaced`: `made` links the commit to the run as an estimate, unless the rule
//! already links it to that run, which it then leaves as it is, checked.
//! `not-made` removes the link the rule made to that run, and adds none. A commit's corrections are taken in their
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
//! files"): `links` goes on without the correction it held, and names the file. The corrections that follow it in its chain are left out
//! with it, each named as a damaged file whose reason says it
//! follows a correction that cannot be read (ADR-85). Corrections that follow
//! one that is not kept and is in no file, which is what a lost file leaves
//! behind, are not one chain, and stop `links` and
//! `correct` with exit code 2 until they are mended: the message names the files
//! to move out of the ledger (or the correction they follow, to restore from a
//! backup), after which the corrections are recorded again (see Limitations).
//!
//! ## `export --format <FORMAT> [--session <ID>]`
//!
//! Writes the calls of the ledger, for every session or for the one given, for
//! another tool to read, as lines of JSON. `--format` is required and names the
//! form of the lines: `json`, the ledger's own form, or `otel-genai`, the spans
//! of the OpenTelemetry GenAI conventions. A value the parser does not list
//! (`tokenprobe export --help`) is a usage error. `--session` is
//! that of `report`. The global `--json` changes nothing, since an export is always JSON.
//! As `report` does, `export` reads only, and needs a directory that is a ledger
//! (see "Where the ledger lives").
//!
//! ### `--format json`
//!
//! A line that says what the lines are, one line for each call, and a line that
//! counts them.
//!
//! ```text
//! $ tokenprobe --ledger ledger export --format json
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
//!                 "work":"where the call stands on the axis of work, …",
//!                 "placed":"the route the call was placed through: …"},
//!  "cost":{"notice":"The reported cost is not a bill."}}
//! {"kind":"call","request_id":"req_ex01","session":"e1000000-0000-4000-8000-000000000000",
//!  "run":{"kind":"main"},"model":"example-model-small",
//!  "occurred_at":{"value":"2026-01-01T00:00:00Z","absent_reason":null},
//!  "prompt":{"value":"p1","absent_reason":null},"work":{"part":"groups","work":"issue-12","tie":"record","by":"stamp"},
//!  "placed":{"steps":[],"end":"own_prompt","prompt":"p1","reached_through":null,"prompt_from":null,
//!            "instructed_by":null,"stopped_at":null,"marks":[],"late":null},
//!  "presence":"both",
//!  "tokens":{"value":{"input":10,"output":20,"cache_read":300,"cache_write":40},"absent_reason":null},
//!  "cache_write_split":{"value":{"five_minutes":40,"one_hour":0},"absent_reason":null},
//!  "reported_cost":{"value":{"currency":"usd","amount":"0.000123"},"absent_reason":null},
//!  "marks":[]}
//! {"kind":"call","request_id":"req_ex02","session":"e1000000-0000-4000-8000-000000000000",
//!  "run":{"kind":"agent","id":"a1","parent":{"kind":"main"}},"model":"example-model-other",
//!  "occurred_at":{"value":null,"absent_reason":"not_carried"},
//!  "prompt":{"value":"p2","absent_reason":null},
//!  "work":{"part":"outside","reason":"run_start_not_seen"},
//!  "placed":{"steps":[],"end":"stopped","prompt":null,"reached_through":null,"prompt_from":null,
//!            "instructed_by":null,"stopped_at":{"at":"start","id":"a1"},"marks":[],"late":null},
//!  "presence":"transcript_only",
//!  "tokens":{"value":{"input":1,"output":2,"cache_read":3,"cache_write":0},"absent_reason":null},
//!  "cache_write_split":{"value":null,"absent_reason":"not_carried"},
//!  "reported_cost":{"value":null,"absent_reason":"not_carried"},
//!  "marks":[]}
//! {"kind":"end","calls":2,"damaged_files":{"count":0,"files":[]},
//!  "place_damaged_files":{"count":0,"files":[]}}
//!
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
//! | `conventions` (header) | what the numbers and the times of every call mean: `input` excludes the cache reads and the cache writes, which are `cache_read` and `cache_write`, so a tool that wants the input including the cache adds them (REQ-5); `time` says how a time is written, `work` what the `work` of a call says, and `placed` what its `placed` says, the sentences the header of `classes --sorted` carries too |
//! | `cost` (header) | `notice`, the sentence that the cost the provider reported is not a bill (REQ-44) |
//! | `request_id`, `session`, `model` | the call's request id, its session and the model it used |
//! | `run` | the call's run: `kind` `main`, or `agent` with its `id` and its `parent`, which is `main` or an agent |
//! | `occurred_at`, `prompt`, `tokens`, `cache_write_split`, `reported_cost` | a value of the call that may be absent, written as a pair: `value` and `absent_reason`. When the value is there, `absent_reason` is `null`. When it is not, `value` is `null` and `absent_reason` says why (`not_carried`, or `ambiguous_transcript` when several transcript observations disagree and no event chose between them); it is never written as 0 or left out. `occurred_at` is the time, RFC 3339 in UTC (`YYYY-MM-DDTHH:MM:SS[.fraction]Z`), as `conventions.time` of the header says, and the text `classes --sorted` writes for the same call; the fraction, of up to 9 digits and written only when there is one, holds every nanosecond the ledger has, and a time is read as a moment and not ordered as text, since two times whose fractions differ in length do not sort as their texts do (`…:00Z` sorts after `…:00.5Z`); `tokens` has `input`, `output`, `cache_read` and `cache_write`, with no sum of them; `cache_write_split` has `five_minutes` and `one_hour`; and `reported_cost` has a `currency` and an `amount`, a decimal string exactly as the provider reported it, never a float, and never computed here |
//! | `work` | the piece of work the call is placed in, or why it is in none (REQ-40; see "How a call reaches its piece of work"). `part` is one of three. `groups`, with `work`, the id of the piece of work, `tie` (`record` or `estimate`), `by`, what put it there (`stamp`, the stamp and the route; `tool_mark`, a mark of tokenprobe's tools that reaches the prompt, the stamp naming the same work or none; or `placement`), and for a placement its `basis` (`estimate`, which gives the tie `estimate`; `stated` or `test`, which give `record`): `{"part":"groups","work":"issue-12","tie":"record","by":"stamp"}`, `{"part":"groups","work":"issue-12","tie":"estimate","by":"placement","basis":"estimate"}`. `outside`, with `reason`, a word of the tables of that section, with the `basis` of the placement for `placed_none` and the `subject` (`prompt` or `call`) whose placements are not one chain for `placement_broken`. Or `no_prompt`, for a call placed as a call of the main run (a call of the main run, or a copied response of the main run, whose `placed.steps` hold `copied`), with `reason`, the path that carried no prompt id: `event_carried_none` (the call was seen by the event only, and the event carried none), `transcript_carried_none` (seen by the record only, and the record carried none) or `event_carried_none_transcript_not_read` (seen by both, the event carried none, and the record's is not read, so it is outside even when the record has one). The work of such a call is not observed, and it is never put in a piece of work by its time or its session. The place is decided from the prompt submissions, the prompt stamps, the records of tool calls, the starts of runs, the instructions of calls, the work placements and the marks of tokenprobe's tools of the whole ledger, each mark file read by itself, whatever `--session` says, and not from whether the work marks make one chain nor from the work declarations, so a chain of marks that is not one and declarations that cannot be read do not stop an export, and neither do placements that are not one chain. A line writes the id of the work and how its place was decided, never its label, its scope or a path; `work export` and `work status` write its label and its scopes |
//! | `placed` | the route the call was placed through (ADR-109), read from the same place as `work`. `steps`, the runs the route went up from the call's own run: `{"step":"start","run","started_by","started_in"}` when the run answered its opening instruction (the tool call that started it and the run that tool call was made in, written as `run.parent` is), or `{"step":"copied","run","starter"}` when the call is a response of the starting run copied into the run's file; empty for a call of the main run. `end`, where the route ended: `own_prompt` (a call placed as a call of the main run, by its prompt id: a call of the main run, or a response of the main run copied into a subagent's file, whose `steps` hold `copied`), `no_prompt` (such a call with none), `tool_call` (the tool call of the main run `reached_through`, whose records named the prompt: `prompt_from` `hook`, `transcript` or `both`), `instruction` (a later instruction of the main run, sent by its tool calls `instructed_by`) or `stopped` (`stopped_at`: `at` `start`, `tool_call` or `instruction`, and `id`, the agent id of the run or the id of the tool call the route stopped at, or for `instruction_from_run` the agent id of the run that sent the message; the reason is `work.reason`, or `late.base.reason` when a work placement holds). `prompt`, the prompt the route reached; for a subagent's call it may differ from the line's `prompt`, the id the call carried. `marks`, the marks of tokenprobe's tools that reach that prompt (ADR-112), each `{"call","says","work"}`: the id of the tool call that made it, `start`, `continue` or `stop`, and the work it names (`null` for a stop); `[]` when none does or the route reached no prompt. `late`, the work placements that hold over the place (ADR-110), `null` when none does: `{"subject","method","writer","batch","key","placed_at","base"}` for the placement that holds, `subject` being `call` when the call's own placement holds and `prompt` when the placement of the prompt its route reached does, `placed_at` the time it was received, and `method`, `batch` and `key` `null` when it has none; or `{"subject","broken","base"}` when the placements of that subject are not one chain, `broken` saying how: `branch` (two follow one placement), `unreached` (one follows a placement that is not there) or `unread` (a file under the subject's name cannot be read). `base` is the place without placements, written as `work` is: a call put in a piece of work afterwards still says why it was outside, and one moved from the work of its stamp still says that work. A member that does not apply to the `end` is `null`. From a line you go from the `work` to the `session`, to `placed.prompt`, to the tool call (`placed.reached_through` or `placed.instructed_by`), to the runs of `placed.steps`, to the `run` and its `request_id`, and to its tokens and cost |
//! | `presence` | which paths observed the call: `event_only`, `transcript_only` or `both` |
//! | `marks` | what was found about the call, in the order of the kinds: a list of the same form as the `reasons` of an entry of `reconcile` (each with its `kind` and the values the finding carries, both paths' values included); empty when nothing was found. `report` counts the calls by kind in `findings`. A mark marks a value of the call and never removes one. A response written in the records of several sessions is one call, with the mark `copied` and its `direction` and `sessions` (see `reconcile`); a mark that is only a note does not mean the call's values are not sure |
//! | `calls` (end) | how many lines of calls the document holds, as the core counts the calls |
//! | `damaged_files` (end) | the files of the ledger that could not be read, as in `report` (see "Damaged files"): the facts they held are not among the calls. It is in the end line, which a reader checks, and `export` also says on standard error how many files were damaged, when any were, for both formats, and the exit code is 0 as without them |
//! | `place_damaged_files` (end) | the files of the whole ledger a place is decided from that could not be read, whatever `--session` says, `count` and `files` of `path` and `reason`: the prompt files and the stamp files, the files of the tool call ties, the transcript's tool uses, the run starts, the calls' instructions and the disputes of each of those four (ADR-109), the work placement files (ADR-110), and the work mark files and the work tool call files with their disputes (ADR-112). A work mark file that cannot be read is counted here because whether one of tokenprobe's tools made it cannot be read; the readable marks of tools still place their prompts. A work placement file is filed under the name of its subject, so the subject whose file cannot be read is known: its placements are not one chain, and the calls it would place are outside any work under `placement_broken`, a prompt the ledger knows only as the end of a route included. A record of those four kinds that cannot be read is not seen, so a route that needed it stops with the reason of a record not seen (`tool_call_not_seen`, `run_start_not_seen`, `instruction_not_seen`). Unlike the files of `damaged_files`, the calls of their prompts are among the lines. A stamp file that cannot be read leaves its prompt with no stamp: the calls of that prompt are outside any work, under `stamp_missing`, or `submission_not_seen` when the prompt's file cannot be read either. A prompt file that cannot be read changes only a prompt with no readable stamp, from `stamp_missing` to `submission_not_seen`: a prompt whose stamp is read stays where the stamp puts it, in a piece of work or outside. They are not added to `damaged_files`. `export --format json` says on standard error how many there were, when any were, in a notice of its own; the exit code is 0 as without them |
//!
//! The end line is written last, after every call. A reader that finds no end
//! line was not given a whole export: the command stopped on an error (the
//! message is on standard error and the code is 2, a closed pipe included) or
//! the output was cut. The lines already written stay as they are. What an
//! export contains, and what it does not, is told under "Security" below.
//!
//! A tool that wants a total adds the lines: an export carries the counted unit
//! and what each value of it rests on, and no total.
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
//! $ tokenprobe --ledger ledger export --format otel-genai
//! {"resourceSpans":[{"resource":…,"scopeSpans":[{"scope":…,"spans":[{…}]}]}]}
//! {"resourceSpans":[{"resource":…,"scopeSpans":[{"scope":…,"spans":[{…}]}]}]}
//! ```
//!
//! A line, shown here on several lines to be read (it is written on one). The
//! call is made up: 10 input, 20 output, 300 cache reads and 40 cache writes,
//! with a reported cost:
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
//!         {"key":"tokenprobe.cost.reported.currency","value":{"stringValue":"usd"}}]}]}]}]}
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
//! (`mcp__tokenprobe__work_start`, `…work_continue`, `…work_stop`),
//! it keeps the tool call's tie in the same way,
//! with the tool `work_mark`, which names the one of the three called
//! (`start`, `continue` or `stop`), and, named by the id of the tool
//! call alone, the session it was made in (the work tool call), which is how the
//! server finds the tie (ADR-112). It asks git once
//! for the top of the worktree of the working directory, as for a prompt
//! submitted, and keeps it on the tie as a stamp names it (`in`), or that the
//! directory is in no worktree, or that it could not be told (no `cwd`, or git
//! missing or refusing). It reads no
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
//!
//! A mark a tool makes is tied to its tool call. The server
//! takes the id of the tool call from the call's `_meta`
//! (`claudecode/toolUseId`), and nothing else from the agent: the session, the
//! run and, for `scope` `worktree`, the worktree are those the hook kept
//! before the call (see `hook`). It reads neither its environment nor its
//! working directory, so a server that outlives a session, or was started in
//! another directory, marks the session and the worktree of the call. A mark
//! of a tool is in its scope's chain like a mark of `work`, so it reaches the
//! prompts submitted after it; it also puts in its work, as a whole, the prompt
//! the tool call was made in (see "How a call reaches its piece of work"): every call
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
//! with a matcher that names a Bash call, the tool that starts a subagent,
//! the tool that sends a message to one, and the tools of `tokenprobe mcp`
//! that mark work, the two hooks after a Bash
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
//!         "matcher": "Bash|Agent|SendMessage|mcp__tokenprobe__work_start|mcp__tokenprobe__work_continue|mcp__tokenprobe__work_stop",
//!         "hooks": [
//!           {
//!             "type": "command",
//!             "command": "/usr/local/bin/tokenprobe hook",
//!             "timeout": 10
//!           }
//!         ]
//!       }
//!     ],
//!     "PostToolUse": [ … the same entry, with the matcher `Bash` … ],
//!     "PostToolUseFailure": [ … the same entry, with the matcher `Bash` … ],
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
//!  "hook_settings":{"hooks":{"PreToolUse":[{"matcher":"Bash|Agent|SendMessage|mcp__tokenprobe__work_start|…|mcp__tokenprobe__work_stop","hooks":[{"type":"command","command":"/usr/local/bin/tokenprobe hook","timeout":10}]}],…}},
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
//! `listen`, which prints two (the line that says where it listens, and
//! what it received when it stops), a line each, and `export`, `classes --sorted`,
//! `work export` and `work place --stdin`, which print one JSON line for each line of their
//! document whatever `--json` says. The text
//! has no colour and no layout that depends on the width of the terminal. `hook`
//! prints nothing on standard output at all, except what `--help` and `--version`
//! print.
//!
//! Every JSON document that writes a time says in `conventions.time` how a time
//! is written, with the same sentence: a document of one object among its
//! members, and `export --format json`, `classes --sorted` and `work export` in
//! their header. `export --format otel-genai` is not a
//! document of tokenprobe's own form and does not.
//!
//! Standard error holds the error, when there is one, and a notice:
//! `export --format otel-genai` writes the line
//! `tokenprobe: notice: <sentence>` after its output when it left out calls that
//! have no time (see its section above), and `export`, in either format, writes
//! one when files of the ledger could not be read (see "Damaged files"), as do
//! `classes --sorted` and `work export`, in the same words (what the files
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
//! | 0 | the command did what it was asked, and where it asks a question the answer is yes: a report of an empty ledger is 0, so is a `links` whatever it finds (it asks no question: a commit left unlinked is no answer of no), so is a `reconcile` in which every call that can be compared agrees (a range with no call included; a call that agrees with a note only, `agreeing_marked`, agrees; a call only the events saw, of a kind the record does not carry, `outside_record`, is not asked to agree and does not change the answer, a session of nothing else included), so is a `listen` that was stopped by a signal, and so is an `export` that wrote its end line, whatever it holds: `export` asks no question, and a call left out of `--format otel-genai` for having no time does not change its code; so are `classes --sorted` (a call left unclassified or not observed is no answer of no) and `work export` that wrote their end line, and a `label` that recorded a label or found the same one already kept; and so is a `hook` whatever happens, an input it could not read, a ledger it could not open and a wrong argument after its name included, because a hook that exits with 2 stops the tool call it hooks; and so is a `correct` that recorded a correction, or found the same one already kept by another command |
//! | 1 | the command answered no: `reconcile` found a call with a finding that points to a disagreement, or one that only one path observed and the other should have (`in_disagreement`, `missing_from_record`, `missing_from_events`): a call only the events saw is one the record should have unless its kind is one the record does not carry, so an event of a kind that is not listed, or with no kind, answers no. It is an answer, not a failure: the whole output is on standard output and standard error is empty. `work place --stdin` exits with 1 too when not every line was kept or already kept (`written` is `none` or `part`): each line's result is on standard output, and what stopped the writing, when something did, is on standard error |
//! | 2 | the command could not, which `hook` never says after its name: the arguments are wrong (the parser's usage error, `setup` without `--print` included, `classes` given neither or both of `--rules` and `--template`, or of `--sorted` and `--print`, and one before the name of `hook` that hides it), the ledger's location cannot be worked out, `report`, `reconcile`, `links`, `correct`, `label`, `chart`, `account`, `classes`, `export` or `work` is given a directory that is not a ledger (one line that names it and says so, and nothing is created in it), or a ledger of a later version than the program reads, a `label` is refused (the ledger has no call of the session, or another command recorded another label at the same time) or wrote the label and could not read it back, the session or the word given to `label` is not valid, a mark of `work` is refused (the scope has nothing open to stop or nothing stopped to continue, no start declared the work, the work has another label, the directory is in no worktree, no session is named, a work mark file cannot be read, or another command marked the scope at the same time: nothing is written) or was written and could not be read back, a `work declare` is refused (another label) or was written and could not be read back, a `work place` of one placement is refused (the message says why: the words of `work place` above) or was accepted and could not be written, what `work place` is given is not a placement (a value that is not an id, a missing option, a line of standard input that is not one), or what it checks against cannot be read, the id or the label given to `work` is not valid, the rules given to `classes --rules` cannot be read, are not valid, or do not fit the chart they name, a word or a file given to `chart` or `account` is not valid, a chart or an account named is not there or cannot be read, a change of a chart is refused (the message says why, and for a chart that is not the ledger's own which command copies it: nothing is written), a chart was made and could not be chosen (the message says so), labels follow one that is not kept and is in no file, the ledger cannot be opened or read (a stray or foreign entry in it, two commit sightings of one identity, and corrections that follow one that is not kept and is in no file; a file that cannot be read back is not this: it is a damaged file, and the command goes on), a `correct` is refused (no sighting claims the commit, nothing in the ledger names the run, there is no link to remove, or another command recorded another correction at the same time: nothing is written, and the message says why), a `correct` that wrote the correction and could not read the corrections again to show it (a file that cannot be read, corrections that are not one chain, or the correction gone: the message begins `the correction is recorded`, where the others about a correction that could not be made begin `the correction is not recorded`, and running the command again adds the same correction to the chain once more, so look at `links` first), the hash given to `correct` is not 40 lowercase hexadecimal digits or an id it is given is not valid, the path given to `import` cannot be imported, `listen` cannot listen on the port or fails to serve, the input converted for `--format otel-genai` does not fit, a call happened before 1970 and `--format otel-genai` cannot give it a time, or the output cannot be written (a closed pipe included) |
//!
//! What was stored before a failure stays, and the same `import` can be run
//! again once the cause is fixed.
//!
//! ## Compatibility
//!
//! The `v` member of each JSON document is its version: 1, but for the documents
//! of `report`, `correct`, `export --format json` and `classes --sorted`, whose
//! version is 2, and `links`, whose version is 5. A member may be added without
//! raising `v` only when a reader
//! that ignores members it does not know stays correct (ADR-93). A member's meaning
//! or type changes only with `v` raised. The text
//! output is for a person and carries no such promise: read the JSON.
//!
//! What a reader of the documents of 0.1.0 has to change:
//!
//! - `report` is 2: it is the state of the intake. `totals`, `runs` and `cost` are
//!   gone, and `seen_without_calls` is new. The tokens and the reported cost of
//!   each call are on the lines of `export --format json`.
//! - `export --format json` is 2. `occurred_at.value` of a call was the nanoseconds
//!   since the Unix epoch in a string, and is RFC 3339 in UTC (ADR-90). Both are
//!   strings, so a reader of 1 that is given 2 reads it without an error and
//!   misreads it, and only `v` tells them apart. To get the nanoseconds of 1 back,
//!   parse the text: the seconds since the epoch times 10^9, plus the fraction
//!   written out to 9 digits. `computed_cost`, `cost.computed` of the header and the
//!   `total` of the tokens are gone; `work` and `placed` are new.
//!   `export --format otel-genai` keeps its times as nanoseconds in a string, and
//!   has no attribute of a computed cost or of a price table.
//! - `links` is 5. `seen_at` and `made_at` are RFC 3339 in UTC (ADR-92), as they
//!   are in `correct`, which is 2. Every link is listed with its `strength`, so
//!   what said which of them count is gone (the policy of the evidence, `share`,
//!   the reasons `estimate_not_counted` and `correction_not_counted`, and the state
//!   `uncounted` of `now`), and so are the figures: `totals`, `parts`, `runs` and
//!   `cost`.
//! - `reconcile` stays 1, though the `total` of the tokens of a `tokens_differ` is
//!   gone: it is the sum of the members beside it.
//! - The documents of `outcomes`, of `measure` and of the sums of `classes` are
//!   gone. `classes --sorted` writes `tokenprobe.sorted_entries`, whose version is
//!   2 in its first release, and `work export` writes `tokenprobe.works`, whose
//!   version is 1.
//!
//! A stream of lines (`export`, `classes --sorted`, `work export`) is one document,
//! made of all its lines, and its version is the `v` of its header line; a line of
//! a call or the end has none, and a line is read by its `kind`. Each has a version
//! of its own: a change of one does not raise another.
//!
//! In `links`, `made_by` of a link is a member whose values may grow: `sightings`
//! says the link was drawn from a commit sighting, `correction` that a
//! correction made it, and a link of another origin has another value. A reader
//! that does not know a value reads the link as not drawn from a sighting, and
//! stays correct, so a value added later does not raise `v`. That a later
//! change of the evidence moves a commit from one judgement to another is a change
//! in what was found, and not in what a
//! member means. `reason` of a commit that is not linked is a chain of which
//! each reason means that the ones before it did not hold, so a value is not
//! added to it as one is to `made_by`: a new reason raises `v`.
//!
//! The ledger is marked with the version of its format: `ledger.json` holds
//! `{"v":1}`, `{"v":3}` from the first chart of accounts or choice of one kept in
//! it, or else `{"v":2}` from the first fact of format 2 kept in it (a prompt
//! submission, a prompt stamp, a work mark, a work declaration, or a work
//! placement and its key, which `work` writes, a tie of a tool
//! call, which `hook` writes, or a tool use, a run start or an instruction of a
//! call, which `import` writes from a transcript), which
//! only a first write of a fact of a later format raises, under a lock, and nothing
//! lowers (ADR-101). A program refuses a ledger whose marker names a later
//! version than it reads, and a reading command refuses a directory without the
//! marker (ADR-85). A build from before the prompt submissions reads only format
//! 1, so it refuses a ledger of 2 or 3 as one of a later version, and a ledger
//! that nothing of a later format was written into is read by both.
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
//! The command reads six environment variables, in one place: `TOKENPROBE_LEDGER`,
//! `XDG_DATA_HOME`, `HOME` and `APPDATA`, only to decide where the ledger is;
//! `TOKENPROBE_WORK`, the piece of work the hook stamps a submitted prompt with;
//! and `CLAUDE_CODE_SESSION_ID`, the session the marks of `work` are for.
//! It reads the transcripts at the path given to `import`, the rules of classification
//! at the path given to `classes --rules`, the chart and the changes at the paths given to
//! `chart import` and `chart apply`, and reads and
//! writes the files of the ledger's directory; it makes no outgoing network
//! connection, sends nothing anywhere and checks for no update (REQ-35). The
//! one thing it opens is the listener of `listen`, at `127.0.0.1`, which no
//! option can change: nothing outside the machine can reach it.
//!
//! `work place` of a commit starts the `git` found on the `PATH` in the directory
//! given to `--repository`, which reads that repository and writes nothing: whether
//! it has the commit. When git cannot say, the first line of its error is printed,
//! which can hold a path; it is never kept.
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
//! `export` is written to be handed to other tools, and what it holds is what the
//! ledger holds of each call: the session id, the request id, the agent ids of
//! the run and of its parent, the prompt id, the model name, the token counts,
//! the cost the provider reported, the id of its piece of work and the route to it,
//! and the marks with the values they carry. An id is as the provider wrote it
//! and says nothing of what was asked, and a model name is the provider's. It
//! does not hold the text of a prompt or of an answer, the input or output of a
//! tool, or the path of a file the work touched, none of which the ledger keeps
//! (see below), and it does not hold the ledger's own path, which may hold a user
//! name: the header says by which rule the ledger was found and not where. The
//! form `otel-genai` holds the same, with the marks as their kinds only: the
//! session id is the conversation id of each span, and the trace id and the span
//! id are digests of the session id and of the request id. It holds no header, so
//! it does not say where the ledger was.
//!
//! `classes --sorted` writes what an export writes of each call, and with it the
//! place the rules gave the call, the rows that gave it (indexes into the rules the
//! user wrote) and the types of the agent its observations name. The ledger is
//! named by the rule that found it and its path is not written, and no text of a
//! prompt or a message is. The rules are named by their `id`, `version`, `date`
//! and the digest of their text, not by the path they were read from. Reading
//! them starts no process, and sends nothing anywhere.
//!
//! A transcript path given by the user can appear in an error message (naming
//! the file that could not be read) and is not stored: the ledger keeps what the
//! records say about calls, and for a line that cannot be read only its digest,
//! its size and why it was refused, never its bytes. The ledger keeps no prompt
//! text, no tool input or output and no file path of the work.
//!
//! # Limitations
//!
//! - A commit is placed in a piece of work by the tool calls that made it,
//!   which the hook tells by the entries added to a journal in the call's span.
//!   A commit made by a call whose journal could not be read, or whose hook
//!   input carried no tool call id, is claimed from its output alone, which
//!   does not say that the call made it: it is outside any work with
//!   `maker_not_in_span` (ADR-111), until a work placement of the commit places it
//!   (ADR-114). A commit is never placed by the placement
//!   of a call, since the record of a tool call keeps no request id. That a piece
//!   of work made no commit is never said: a Bash call that saw nothing keeps
//!   nothing.
//! - A mark of the `work` command reaches only the prompts submitted after it,
//!   and only where the hook runs: a mark it makes while a prompt runs, by a
//!   person or by the agent through its shell, starts with the next prompt, and
//!   places no prompt that was submitted before. Only a mark of the tools of
//!   `tokenprobe mcp` reaches the prompt it was made in (ADR-112). A prompt
//!   submitted before, or one call, is placed afterwards only by `work place`,
//!   with its basis (ADR-110). A work has an id and a label and nothing more:
//!   no attributes, no parent, and no time stated for a mark. These are open in
//!   ADR-107.
//! - A mark of a tool that reaches no prompt is on no line of any output, and
//!   nothing says how many there are.
//! - A mark of a tool reaches its prompt as a whole: when one prompt marks two
//!   pieces of work (a switch inside it, or two subagents it started that mark
//!   different work), the whole prompt is outside, `marks_disagree`; its calls
//!   are placed one by one afterwards with `work place`. A mark made inside a
//!   subagent reaches its prompt only once the subagent's transcript is imported
//!   and is on no line until then. When
//!   the stamp of the prompt did not decide, a mark of a tool does not place it.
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
//!   the old name, which `work status` lists as open, and reaches no prompt
//!   submitted in the new place. The hook asks git with `--path-format=absolute`,
//!   which git has from version 2.31; with an older git the worktree cannot be
//!   told, every stamp is `stamp_undecided`, and `work` without `--session` is
//!   refused.
//! - A prompt submission is told only for an input of `UserPromptSubmit` that
//!   carries a prompt id, so a prompt of which the hook was not run, or whose
//!   input carried none, is not seen, which is not saying it did not happen.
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
//!   its run, agent, model, purpose or label is given no account. The type of
//!   the agent does not tell what the main run and the agents of the general
//!   types work on; a label on the session is what covers them.
//! - 0.1.0 classifies by rules only (see [`infra::classes`]): a rule reads the
//!   run, the agent, the model, the purpose of the call and the label of the
//!   session. There is no classification by a model reading the content of the
//!   work, none by the stages of a workflow, and none by command, path or prompt.
//!   A label belongs to a whole session, not to a part of it. The `purpose` of a
//!   call is read from its event only, so a call that no event observed (every
//!   call of a ledger made from the session records alone) is not told by a row
//!   that reads it: it is `not_observed`, unless a row before that one gives it an
//!   account. The template `conventional` reads the label of the session first,
//!   then the type of the agent, then the purpose: every call of a labelled
//!   session goes to the account of the label, those for its title, a summary or
//!   a compaction included, and in a session with no label such a call is told by
//!   its event only. Send the events (see `setup --print`) to have them told.
//! - A call is told as being made for a purpose from the event of the call. An
//!   event that carries no purpose (no `query_source`) is an observed event that
//!   says nothing of one, and a row that reads the purpose does not hold for its
//!   call: the call is not `not_observed`, it goes on to the next row. An event
//!   received later moves the call from `not_observed` to the account its purpose
//!   gives.
//! - A chart is changed only where it was made. There is no way to take a later
//!   version of a chart into a copy of it but to make the same changes there, and
//!   nothing says who else may read a chart: a file of it is yours to give.
//! - The cost of a call is the one the provider reported in its event, written as
//!   it was reported. It is not a bill. A call that no event observed has none, and
//!   tokenprobe computes none: it holds no price of any model (REQ-44).
//! - The ledger keeps one file per fact, and every command that reads the calls
//!   reads all of them (ADR-39). The time grows in step with the number of
//!   files. The limit of this release is the size of ledger at which a
//!   command that reads the calls, with the files cached by the system,
//!   no longer answers in about 2 seconds. A ledger past the limit is still
//!   read, more slowly as the time grows with the files. A cold cache and a
//!   ledger holding many link facts were not checked. Writing a fact syncs its
//!   file to the disk, which costs far more than reading it, so taking in many
//!   sessions at once takes much longer than reading them.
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
//! - `links` reads the commit sightings that `tokenprobe hook` keeps, so it
//!   finds a commit only in a ledger the hooks of Claude Code (see `setup
//!   --print`) have written to: over a ledger that only `import` and `listen`
//!   wrote, it has no commit. A hook that ran and sighted no commit leaves no
//!   sighting, so a session with none is not a session that made no commit.
//! - Only a commit made in a Bash call of the agent is seen, because the hooks
//!   are those of Bash calls. A commit made by another tool, by a person, in an
//!   IDE or by CI is not sighted, so it cannot be linked to a run.
//! - A commit sighting is not written with the version of the reader that made
//!   it, and `links` does not say which reader a link was drawn by. This falls
//!   short of REQ-27 and ADR-68, which ask that every figure say what it rests
//!   on down to the reader; carrying the version through the port of sightings
//!   is a change of its own, and is the open question of ADR-87.
//! - Which tool call of a run started a subagent is read from the subagent's
//!   transcript (its run start, ADR-109) and places the subagent's calls in a
//!   piece of work, on each line's `placed`. A line's `run` does not say it: a run
//!   is told by its agent id and its `parent`, and no cost is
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
//! - A link a person makes with `correct made` is an estimate (ADR-79), since it is made
//!   after the work: a reader that goes by records only does not take it.
//! - What a correction replaced is worked out when `links` reads the ledger, and
//!   changes with the sightings received later: it is not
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
//!   chain, and `links` names the files. Corrections that
//!   follow one that is not kept and is in no file stop `links` and
//!   `correct` for the whole ledger, with exit code 2: move the files the
//!   message names out of the ledger, or restore the correction they follow from
//!   a backup, and record the corrections again.
//! - A damaged file costs the fact it held, and nothing says which fact
//!   that was: a report with damaged files is of the calls that could be read, and
//!   the file might have held a call of any session (ADR-84, ADR-85).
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
//!   record does not carry, so it has neither their tokens nor their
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
