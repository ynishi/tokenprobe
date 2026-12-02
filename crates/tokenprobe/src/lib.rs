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
//! `--ledger` and `--json` apply to both commands and may be given before or
//! after the command's name. The parser's definition (`src/cli/args.rs`) is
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
//! whichever rule gave it. Both commands say where the ledger is and which rule
//! decided it (`argument`, `environment` or `default`).
//!
//! `import` creates the directory when it does not exist. `report` does not: a
//! directory that does not exist is an error that says there is no ledger
//! there, and nothing is created. A directory that exists is a ledger, and one
//! that holds nothing is a ledger with nothing in it (a report of it has no
//! calls); opening it lays out the ledger's own directories in it.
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
//! `cache_write_split` and `reported_cost`, and `<findings>` for the six counts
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
//! ## Output
//!
//! Standard output holds the result, and nothing else: text for a person, or
//! with `--json` exactly one JSON document followed by a line break. The text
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
//! | 0 | the command did what it was asked; a report of an empty ledger is 0 |
//! | 2 | the command could not: the arguments are wrong (the parser's usage error), the ledger's location cannot be worked out, `report` finds no ledger at the location, the ledger cannot be opened or read (a damaged or foreign file in it included), the path given to `import` cannot be imported, a total does not fit, or the output cannot be written (a closed pipe included) |
//!
//! 1 is reserved for a command whose answer is "no"; `import` and `report`
//! never exit with it. What was stored before a failure stays, and the same
//! `import` can be run again once the cause is fixed.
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
//! writes the files of the ledger's directory; it opens no network connection,
//! sends nothing anywhere and checks for no update (REQ-35).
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
//! - Only the session transcripts of one provider, Claude Code, are read.
#![warn(missing_docs)]

pub use tokenprobe_core::*;
