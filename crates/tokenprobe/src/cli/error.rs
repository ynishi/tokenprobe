//! The one error of the command, and the line it is reported as.
//!
//! Every failure of a command is a [`CliError`] that wraps what the core or
//! the command's own steps returned, keeping it as the source.
//! [`CliError::line`] is what `main` prints after `tokenprobe: `: the error's
//! message, then every source in the chain, each after `: `. The core's errors
//! say each thing once (a message holds the context, and the cause is the
//! source), so the chain repeats nothing. The exit code of every error is
//! [`EXIT_COULD_NOT`]; what each code promises is in the "Exit codes" part of
//! the crate doc. An answer of "no" is not an error and has no variant here (see
//! [`super::Finished`]).
//!
//! The variants say which step failed:
//!
//! - `Location`: the ledger's directory cannot be worked out
//!   ([`super::location`]).
//! - `Session`: the id given to `--session` is not an id the ledger accepts.
//!   Give it as the session's transcript file is named.
//! - `NotALedger`: `report`, `reconcile`, `links`, `outcomes`, `measure`,
//!   `correct`, `label`, `classes` or `export` was pointed at a directory that is
//!   not a ledger: it does not exist, or holds no `ledger.json` (ADR-85). The one line names the directory and says so.
//!   Nothing is made in it. Check the path, or run `import`, which makes a
//!   ledger.
//! - `Open`: the directory or a directory of its tree cannot be created or read,
//!   or the ledger says it is of a later version of the format than this build
//!   reads (the message names the file and both versions). Check the path and its
//!   permissions, or use the build that wrote the ledger. Opening does not read
//!   the tree: a stray or damaged entry in it is reported by the command that
//!   reads it (`Calls` and `Unreadable` below), naming it; a file that cannot be
//!   read back is mostly not an error but a damaged file, counted beside the
//!   figures (ADR-85).
//! - `Import`: the path is not a transcript file or a directory, cannot be
//!   read, or what was read cannot be stored. The source says which.
//! - `Calls`, `Unreadable` and `Submissions`: a step of the read failed (the
//!   operating system refused a file, or an entry of the layout is one it does
//!   not allow). The source names it. A file of a fact that cannot be read back
//!   is not this: it is a damaged file, counted and listed beside the figures,
//!   and the read goes on (ADR-85). `Submissions` is of `report --by prompt`,
//!   which reads the prompt submissions beside the calls.
//! - `Links`: the same of what `links` reads, which is the calls, the commit
//!   sightings (two that are of one identity) and the corrections (corrections
//!   that are not one chain), or a sum of the calls that does not fit. The
//!   source says which, as the module doc of `tokenprobe::app::links` does. A
//!   sighting or correction file that cannot be read back is not this: it is
//!   a damaged file, as a file of a fact is.
//! - `Outcomes`: the same of what `outcomes` reads, as `Links`, or the clock
//!   that gives the time of the judgement. Evidence that cannot be read is not
//!   an error: the commit is `unknown`, with the reason.
//! - `ClassedOutcomes`: the same of what `outcomes` with rules reads, which is
//!   what `Outcomes` and `Classes` read, in one read of the ledger.
//! - `Measure`: the same of what `measure` reads, as `Outcomes`, or the count
//!   of unreadable records, or a sum of the measure that does not fit; and
//!   `measure --session` with a definition of unit `work`, which the core
//!   refuses before it reads anything of the ledger (ADR-119). Figures that
//!   cannot be trusted are not an error: the answer is no, with the reasons,
//!   and the code is 1.
//! - `Definition`: the file given to `--definition` cannot be read, or is not an
//!   outcome definition. The message names the file and the member.
//! - `DefinitionChoice`: `outcomes` or `measure` reached the reading of the
//!   definition with neither `--definition` nor `--template`, or both. The
//!   argument parser (an `ArgGroup`) refuses that first, as a usage error with
//!   exit code 2, so this is only what is left should one ever get through.
//! - `SessionUnderWorkUnit`: `outcomes --session` with a definition of unit
//!   `work` (ADR-111). It is found before the ledger is opened.
//! - `WorkExportUnderRunUnit`: `work export` with a definition of unit `run`
//!   (ADR-111). It is found before the ledger is opened, and nothing is
//!   written.
//! - `GitHubRepository`: the text given to `--github` is not `OWNER/NAME`.
//! - `WorkExportUnjudged`: `work export` under a definition of unit `work`
//!   was given no facts of work by the judgement. It cannot happen, and is a
//!   defect of tokenprobe if it does.
//! - `Commit`, `Agent`: the hash given to `correct` or to
//!   `work place --commit` is not 40 lowercase hexadecimal characters, or the
//!   id given to `--agent` is not an id the ledger accepts. They are found
//!   before the ledger is opened. An id given to `--session` is `Session`.
//! - `Correct`: the correction is not recorded. The source says why: the ledger
//!   does not accept it (no sighting claims the commit, nothing knows the run,
//!   there is no link to remove, another correction was recorded at the same time
//!   and the command is to be run again), or a correction file cannot be read
//!   back or the corrections of a commit are not one chain (the message names
//!   what to move out of the ledger), or a store or the clock failed. Nothing is
//!   written when the ledger does not accept the correction, or when it fails
//!   before it writes it; a store that fails in the write itself may have
//!   written it, and says so.
//! - `Recorded`: the correction was written, and the corrections could not be
//!   read again to show it (a file that cannot be read, corrections that are not
//!   one chain, or the correction gone). It is told from `Correct` because it
//!   is recorded: the exit code is 2 as for every error of a command, and the
//!   message says to look at `links` before running the command again, which
//!   adds the same correction to the chain once more.
//! - `LabelText`: the word given to `label` is not an id (empty, too long, or
//!   with a control character). It is found before the ledger is opened. The
//!   session given to `label --session` is `Session`, as for the other
//!   commands.
//! - `Label`: the label is not recorded. The source says why: the ledger has no
//!   call of the session, another label was recorded at the same time and the
//!   command is to be run again, a label file cannot be read back or the labels
//!   of a session are not one chain (the message names what to move out of the
//!   ledger), or a store or the clock failed. Nothing is written when the ledger
//!   does not accept the label.
//! - `LabelRecorded`: the label was written, and the labels could not be read
//!   again to show it; as `Recorded` is for a correction. The message says to
//!   look at the labels `classes` writes (under any rules) before running the
//!   command again.
//! - `WorkId` and `WorkLabel`: the id or the label given to `work` is not an id
//!   (empty, too long, or with a control character). Found before the ledger is
//!   opened.
//! - `NoSession`: `work --session` was given no id, and the environment names no
//!   session (`CLAUDE_CODE_SESSION_ID` is not set to an id). Give the id, or run
//!   the command where the agent runs it.
//! - `NoWorkingDir`: the directory the command runs in cannot be told, so the
//!   worktree cannot be named. Name a session with `--session`.
//! - `Work`: the work mark is not recorded. The source says why: the scope has
//!   nothing open to stop or nothing stopped to continue, no start declared the
//!   work, the work has another label, the directory is in no worktree, another
//!   command marked the scope at the same time and the command is to be run
//!   again, the marks of a scope are not one chain (the message names what to
//!   move out of the ledger), or a store, the repository or the clock failed.
//!   Nothing is written when the ledger does not accept the mark.
//! - `WorkRecorded`: the mark was written, and the marks could not be read again
//!   to show it; as `LabelRecorded` is for a label. `work status` shows what the
//!   scope has open.
//! - `PlaceWord`, `PlaceNeeds`, `PlaceInput` and `PlaceLine`: what was given
//!   to `work place` is not a placement (a value that is not an id, a missing
//!   option, standard input that cannot be read, a line that is not one). Found
//!   before the ledger is opened; nothing is written.
//! - `WorkPlace`: what the check of placements reads (the calls, the marks,
//!   the stamps, the submissions, the placements, the declarations, the keys'
//!   files) cannot be read, or the clock failed; nothing is written.
//!   `Placement`: the one placement of `work place` is not accepted (the
//!   source says why and what to do); nothing is written. `PlaceStopped`: it
//!   was accepted and could not be written. With --stdin a refused line is no
//!   error: the output says what each line came to, and the code is 1.
//! - `WorkDeclare`: the declaration is not recorded (another label, or a store
//!   or the clock failed). `WorkDeclared`: it was written and cannot be read
//!   back.
//! - `WorkSay`: the work statement is not recorded (no start or declaration
//!   made the work known, its statements are not one chain, another command
//!   made a statement of it at the same time, or a store or the clock failed);
//!   nothing is written. `WorkSaid`: it was written and cannot be read back.
//!   `WorkStatements`: the work statements cannot be listed (`work status`); a
//!   statement file that cannot be read is no error, but a damaged file the
//!   output counts.
//! - `WorkMarks`: the work marks cannot be read (`work status`).
//!   `WorkDeclarations`: the work declarations cannot be listed (`work
//!   status`); a declaration file that cannot be read is no error, but a
//!   damaged file the output counts. `WorkFacts`:
//!   the calls of the whole ledger, the prompt submissions, the prompt stamps,
//!   the records of runs or the work marks cannot be read (`report --by
//!   work`). `PlaceFacts`: the calls of the whole ledger, the prompt
//!   submissions, the prompt stamps, the records of runs (tool call records,
//!   run starts, call instructions) or the work placements cannot be listed
//!   (`export --format json`, the sorted entries); the work marks and the work
//!   declarations are not read for them, so marks that are not one chain do
//!   not stop them.
//! - `Classes`: what `classes` reads cannot be read (the calls, or the labels as
//!   for `Label`), or a sum does not fit.
//! - `Rules`: the file given to `--rules` cannot be read, or is not rules of
//!   classification. The message names the file and the member.
//! - `RulesChoice`: `classes` reached the reading of the rules with neither
//!   `--rules` nor `--template`. Neither or both of them for `classes`, and both
//!   `--rules` and `--rules-template` of `outcomes`, never reach it: the argument
//!   parser refuses them first, as a usage error (exit code 2). `outcomes`
//!   without either option classifies nothing, but for `outcomes --sorted`, which
//!   the parser also refuses without one (and the reading of the rules, asked for
//!   by `--sorted`, would fail with this error too).
//! - `PriceTable`: the file given to `--prices` cannot be read, or is not a
//!   price table. The message names the file and, for a member that is wrong,
//!   the member and the entry it is in; what each case means and how to fix it
//!   is in the module doc of `tokenprobe::infra::prices`. The table is never
//!   used in part.
//! - `Totals`: a sum does not fit in its type; the counts come from a wrong
//!   field, or, with a price table, a price or a count is of the wrong size
//!   (the source says `a computed cost failed`).
//! - `GenAi`: `export --format otel-genai` cannot make a span of a call. The
//!   source says which, and names the call by its request id: the input of a
//!   call with its cache does not fit 64 bits, a computed cost does not fit, or a
//!   call happened before 1970. Nothing has been written. What each means is in
//!   the module doc of `tokenprobe::infra::otel_genai`.
//! - `Runtime`, `Signals`, `Bind` and `Serve`: `listen` could not build its
//!   runtime, install the handlers of the stop signals, listen on the port
//!   (in use, or not allowed: choose another with `--port`) or keep serving.
//! - `Receive`: the ledger could not take in one delivery of events (the
//!   source says why, as for `Import`). `listen` answers 503 to it, so that the
//!   sender sends the delivery again, and prints the last such error when it
//!   stops; it is never the reason the command exits.
//! - `Json` and `Write`: the output could not be made or written, a closed
//!   output pipe included. What an export that fails leaves is told in the
//!   crate doc.
//! - `Hook`: the ledger could not take in one input of a hook (the source says
//!   why: a store or the clock failed, or the repository could not be asked
//!   before the call). `hook` never exits with it: its error is one line on
//!   standard error and exit code 0, whichever variant it is (see
//!   [`super::hook`]).

use std::error::Error;
use std::io;
use std::path::PathBuf;

use tokenprobe::app::calls::ReadError;
use tokenprobe::app::classed_outcomes::ReadClassedError;
use tokenprobe::app::classes::ReadClassesError;
use tokenprobe::app::correction::CorrectError;
use tokenprobe::app::hook::HookError;
use tokenprobe::app::import::ImportError;
use tokenprobe::app::label::LabelError;
use tokenprobe::app::links::ReadLinksError;
use tokenprobe::app::measure::ReadMeasureError;
use tokenprobe::app::outcomes::ReadOutcomesError;
use tokenprobe::app::ports::StoreError;
use tokenprobe::app::receive::ReceiveError;
use tokenprobe::app::work::{
    DeclareError, PlaceError, PlaceStop, ReadMarksError, ReadWorkError, SayError, WorkError,
};
use tokenprobe::domain::placement::PlacementRefused;

use super::work::LineProblem;
use tokenprobe::domain::commit::ObjectHashError;
use tokenprobe::domain::ids::IdError;
use tokenprobe::domain::totals::TotalsError;
use tokenprobe::infra::classes::ClassesFileError;
use tokenprobe::infra::definition::DefinitionFileError;
use tokenprobe::infra::github::RepositoryNameError;
use tokenprobe::infra::ledger::OpenError;
use tokenprobe::infra::otel_genai::OtelError;
use tokenprobe::infra::prices::PriceFileError;

use super::location::LocationError;

/// The exit code of a command that could not do what it was asked.
pub(crate) const EXIT_COULD_NOT: u8 = 2;

/// Why a command could not do what it was asked.
#[derive(Debug, thiserror::Error)]
pub(crate) enum CliError {
    /// The ledger's location cannot be worked out.
    #[error(transparent)]
    Location(#[from] LocationError),
    /// The session id is not valid.
    #[error("the session id given to --session is not valid")]
    Session(#[source] IdError),
    /// The directory at the location a command that reads was asked of is not a
    /// ledger: it does not exist, or it holds no `ledger.json` and none of a
    /// ledger's directories. Nothing was made in it.
    #[error("{} is not a ledger; import makes one", .path.display())]
    NotALedger {
        /// The directory.
        path: PathBuf,
    },
    /// The ledger cannot be opened.
    #[error("the ledger at {} cannot be opened", .path.display())]
    Open {
        /// The directory.
        path: PathBuf,
        /// Why.
        #[source]
        source: OpenError,
    },
    /// The import failed.
    #[error("{} cannot be imported", .path.display())]
    Import {
        /// What was given to import.
        path: PathBuf,
        /// Why.
        #[source]
        source: ImportError,
    },
    /// The calls cannot be read from the ledger.
    #[error("the ledger cannot be read")]
    Calls(#[source] ReadError),
    /// The links cannot be read from the ledger.
    #[error("the ledger's links cannot be read")]
    Links(#[source] ReadLinksError),
    /// The outcomes cannot be worked out from the ledger.
    #[error("the ledger's outcomes cannot be worked out")]
    Outcomes(#[source] ReadOutcomesError),
    /// The outcomes and the classes of the calls cannot be worked out from the
    /// ledger (`outcomes` with rules, which reads it once).
    #[error("the ledger's outcomes and classes cannot be worked out")]
    ClassedOutcomes(#[source] ReadClassedError),
    /// The measure cannot be worked out from the ledger.
    #[error("the ledger's measure cannot be worked out")]
    Measure(#[source] ReadMeasureError),
    /// The outcome definition cannot be read or is not valid. The error says it
    /// whole.
    #[error(transparent)]
    Definition(#[from] DefinitionFileError),
    /// Neither `--definition` nor `--template` was given, or both were.
    #[error("give one of --definition FILE and --template NAME")]
    DefinitionChoice,
    /// `--session` was given with a definition of unit `work`: a piece of work
    /// spans sessions, so what came of it is not told for one session
    /// (ADR-111).
    #[error(
        "--session cannot be given with a definition of unit work: a piece of work spans sessions; leave --session out, or use a definition of unit run"
    )]
    SessionUnderWorkUnit,
    /// `work export` was given a definition of unit `run`: the part of a piece
    /// of work is defined only under the unit `work` (ADR-111).
    #[error(
        "work export cannot be given a definition of unit run: the part of a piece of work is judged only under a definition of unit work; give one of unit work, or leave the definition out"
    )]
    WorkExportUnderRunUnit,
    /// A judgement under a definition of unit `work` gave `work export` no
    /// facts of work or no outcomes of work. It cannot happen: a definition of
    /// unit `run` is refused before the ledger is opened, and the judge reads
    /// both under the unit `work`. It is a defect of tokenprobe, told as one.
    #[error(
        "the judgement under a definition of unit work gave no facts of work; this is a defect of tokenprobe, please report it"
    )]
    WorkExportUnjudged,
    /// The repository given to `--github` is not `OWNER/NAME`.
    #[error("the repository given to --github is not valid")]
    GitHubRepository(#[source] RepositoryNameError),
    /// The commit given to `correct` or to `work place --commit` is not a full
    /// hash.
    #[error("the commit given is not a full hash")]
    Commit(#[source] ObjectHashError),
    /// The agent id given to `--agent` is not valid.
    #[error("the agent id given to --agent is not valid")]
    Agent(#[source] IdError),
    /// The correction is not recorded: the ledger does not accept it, or it
    /// cannot be read or written before the correction is. Nothing was written,
    /// but by a store that failed in the write itself, which says so.
    #[error("the correction is not recorded")]
    Correct(#[source] CorrectError),
    /// The correction is recorded, and the corrections cannot be read again to
    /// show it (`CorrectError::was_written`). It is told apart from `Correct`,
    /// which says that nothing is recorded: running the same command again would
    /// add the same correction to the chain once more.
    #[error(
        "the correction is recorded, but what was recorded cannot be read back; look at what \
         `links` says before running the command again, which adds the same correction once \
         more"
    )]
    Recorded(#[source] CorrectError),
    /// The word given to `label` is not one the ledger accepts.
    #[error("the label given is not valid")]
    LabelText(#[source] IdError),
    /// The label is not recorded: the ledger does not accept it, or it cannot be
    /// read or written before the label is.
    #[error("the label is not recorded")]
    Label(#[source] LabelError),
    /// The label is recorded, and the labels cannot be read again to show it.
    #[error(
        "the label is recorded, but what was recorded cannot be read back; look at the labels \
         `tokenprobe classes` writes before running the command again, which adds the same \
         label once more"
    )]
    LabelRecorded(#[source] LabelError),
    /// The id given to `work` is not one the ledger accepts.
    #[error("the work id given is not valid")]
    WorkId(#[source] IdError),
    /// The label given to `work start` is not one the ledger accepts.
    #[error("the label given is not valid")]
    WorkLabel(#[source] IdError),
    /// `--session` was given no id and the environment names no session.
    #[error(
        "no session is named: give its id to `--session`, or run the command where \
         CLAUDE_CODE_SESSION_ID is set"
    )]
    NoSession,
    /// The directory the command runs in cannot be told.
    #[error(
        "the directory the command runs in cannot be told, so its worktree cannot be named; \
         name a session with `--session`"
    )]
    NoWorkingDir,
    /// The work mark is not recorded: the ledger does not accept it, or it
    /// cannot be read or written before the mark is.
    #[error("the work mark is not recorded")]
    Work(#[source] WorkError),
    /// The work mark is recorded, and the marks cannot be read again to show it.
    #[error(
        "the work mark is recorded, but what was recorded cannot be read back; look at what \
         `tokenprobe work status` says before running the command again"
    )]
    WorkRecorded(#[source] WorkError),
    /// The work marks cannot be read from the ledger.
    #[error("the ledger's work marks cannot be read")]
    WorkMarks(#[source] ReadMarksError),
    /// The work declarations cannot be listed from the ledger (`work status`).
    #[error("the ledger's work declarations cannot be read")]
    WorkDeclarations(#[source] StoreError),
    /// A value given to an option of `work place` is not an id. Found before
    /// the ledger is opened.
    #[error("the value given to {what} is not valid")]
    PlaceWord {
        /// The option.
        what: &'static str,
        /// Why.
        #[source]
        source: IdError,
    },
    /// `work place` without --stdin lacks what a placement needs.
    #[error("work place needs {0}, or --stdin")]
    PlaceNeeds(&'static str),
    /// Standard input cannot be read (`work place --stdin`).
    #[error("standard input cannot be read; nothing was written")]
    PlaceInput(#[source] io::Error),
    /// A line of standard input is not a placement (`work place --stdin`).
    /// Found before the ledger is opened; nothing was written.
    #[error("line {line} of standard input is not a work placement; nothing was written")]
    PlaceLine {
        /// The line, counted from 1.
        line: usize,
        /// Why.
        #[source]
        source: LineProblem,
    },
    /// What the check of placements needs cannot be read; nothing was written.
    #[error("the work placements are not recorded")]
    WorkPlace(#[source] PlaceError),
    /// The one placement of `work place` is not accepted; nothing was written.
    #[error("the work placement is not recorded")]
    Placement(#[source] PlacementRefused),
    /// The one placement of `work place` could not be written.
    #[error("the work placement is not recorded")]
    PlaceStopped(#[source] PlaceStop),
    /// The work declaration is not recorded.
    #[error("the work declaration is not recorded")]
    WorkDeclare(#[source] DeclareError),
    /// The work declaration is recorded, and it cannot be read back.
    #[error(
        "the work declaration is recorded, but what was recorded cannot be read back; running \
         the command again with the same label changes nothing"
    )]
    WorkDeclared(#[source] DeclareError),
    /// The work statement is not recorded: the ledger does not accept it, or
    /// what it is checked against cannot be read before it is written.
    #[error("the work statement is not recorded")]
    WorkSay(#[source] SayError),
    /// The work statement is recorded, and it cannot be read back.
    #[error(
        "the work statement is recorded, but what was recorded cannot be read back; running \
         the command again with the same word changes nothing"
    )]
    WorkSaid(#[source] SayError),
    /// The work statements cannot be read from the ledger (`work status`).
    #[error("the ledger's work statements cannot be read")]
    WorkStatements(#[source] ReadWorkError),
    /// What the ledger holds about work (the prompt submissions, the prompt
    /// stamps, the records of runs and the work marks) cannot be read:
    /// `report --by work`.
    #[error("what the ledger holds about work cannot be read")]
    WorkFacts(#[source] ReadWorkError),
    /// The calls of the whole ledger, the prompt submissions, the prompt
    /// stamps, the records of runs (the tool call records, the run starts,
    /// the call instructions) or the work placements, which place each call on
    /// the axis of work, cannot be listed: `export --format json` and the
    /// sorted entries. The work marks and the work declarations are not read
    /// for them.
    #[error(
        "the ledger's calls, prompt submissions, prompt stamps, records of tool calls, run \
         starts or call instructions, or work placements cannot be read"
    )]
    PlaceFacts(#[source] ReadError),
    /// The calls of the ledger cannot be classified.
    #[error("the ledger's classes cannot be worked out")]
    Classes(#[source] ReadClassesError),
    /// The rules given cannot be read.
    #[error(transparent)]
    Rules(#[from] ClassesFileError),
    /// Neither or both of a rules file and a template were given.
    #[error("give one of {file} FILE and {template} NAME")]
    RulesChoice {
        /// The option of a file.
        file: &'static str,
        /// The option of a template.
        template: &'static str,
    },
    /// The records of unreadable input cannot be counted.
    #[error("the ledger's records of unreadable input cannot be counted")]
    Unreadable(#[source] StoreError),
    /// The prompt submissions cannot be read from the ledger (`report --by
    /// prompt`).
    #[error("the ledger's prompt submissions cannot be read")]
    Submissions(#[source] StoreError),
    /// The price table cannot be read or is not valid. The error says it whole.
    #[error(transparent)]
    PriceTable(#[from] PriceFileError),
    /// A total cannot be formed.
    #[error("a total cannot be formed")]
    Totals(#[from] TotalsError),
    /// The calls cannot be made into spans of the OpenTelemetry GenAI
    /// conventions.
    #[error("the calls cannot be exported as OpenTelemetry GenAI spans")]
    GenAi(#[source] OtelError),
    /// The runtime `listen` needs could not be built.
    #[error("the runtime of listen cannot be built")]
    Runtime(#[source] io::Error),
    /// The signal handlers that stop `listen` could not be installed.
    #[error("the signals that stop listen cannot be handled")]
    Signals(#[source] io::Error),
    /// The port cannot be listened on.
    #[error("127.0.0.1:{port} cannot be listened on")]
    Bind {
        /// The port asked for.
        port: u16,
        /// Why.
        #[source]
        source: io::Error,
    },
    /// The server stopped with an error.
    #[error("the server stopped with an error")]
    Serve(#[source] io::Error),
    /// The ledger could not take in a delivery of events. `listen` does not
    /// exit with it: it answers 503 and keeps the last one for its output.
    #[error("a delivery of events cannot be received")]
    Receive(#[source] ReceiveError),
    /// The ledger could not take in an input of a hook. `hook` does not exit
    /// with it: it is one line on standard error.
    #[error("the hook input could not be taken in")]
    Hook(#[source] HookError),
    /// `mcp` could not read standard input. The server stops with it; a line
    /// that is read but is not a message is answered, never this.
    #[error("the messages of mcp cannot be read from standard input")]
    McpInput(#[source] io::Error),
    /// The output could not be made.
    #[error("the output cannot be made")]
    Json(#[source] serde_json::Error),
    /// The output could not be written.
    #[error("the output cannot be written")]
    Write(#[source] io::Error),
}

impl CliError {
    /// The one line `main` prints after `tokenprobe: `: the message and every
    /// source, joined with `: `.
    pub(crate) fn line(&self) -> String {
        chain(self)
    }
}

/// An error's message, then every source in its chain, joined with `: `: the
/// one way an error is made into a line.
pub(crate) fn chain(error: &dyn Error) -> String {
    let mut line = error.to_string();
    let mut next = error.source();
    while let Some(source) = next {
        line.push_str(": ");
        line.push_str(&source.to_string());
        next = source.source();
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_is_the_message_then_each_source() {
        let error = CliError::Session(IdError::Empty);
        assert_eq!(
            error.line(),
            "the session id given to --session is not valid: an id cannot be empty"
        );
    }

    #[test]
    fn a_label_written_and_not_read_back_points_to_the_labels_of_classes() {
        let error = CliError::LabelRecorded(LabelError::Lost);
        assert!(
            error
                .line()
                .starts_with("the label is recorded, but what was recorded cannot be read back; look at the labels `tokenprobe classes` writes"),
            "{}",
            error.line()
        );
    }

    #[test]
    fn the_chain_is_printed_whole_and_each_cause_once() {
        let error = CliError::Write(io::Error::other("broken pipe"));
        assert_eq!(error.line(), "the output cannot be written: broken pipe");

        let store = StoreError::Io {
            context: "reading x".to_owned(),
            source: io::Error::other("denied"),
        };
        let error = CliError::Unreadable(store);
        assert_eq!(
            error.line(),
            "the ledger's records of unreadable input cannot be counted: reading x: denied"
        );
    }

    #[test]
    fn a_location_error_is_its_own_message() {
        let error = CliError::from(LocationError::EmptyArgument);
        assert_eq!(
            error.line(),
            "--ledger needs a directory, and was given an empty text"
        );
    }

    #[test]
    fn a_port_that_cannot_be_listened_on_is_named_with_the_cause() {
        let error = CliError::Bind {
            port: 4318,
            source: io::Error::other("address in use"),
        };
        assert_eq!(
            error.line(),
            "127.0.0.1:4318 cannot be listened on: address in use"
        );
    }

    #[test]
    fn a_price_table_error_is_its_own_message_then_its_causes() {
        let error = CliError::from(PriceFileError::Io {
            path: PathBuf::from("t.json"),
            source: io::Error::other("denied"),
        });
        assert_eq!(
            error.line(),
            "the price table t.json cannot be read: denied"
        );
        let error = CliError::from(PriceFileError::Format {
            path: PathBuf::from("t.json"),
            reason: "`v` is 2, and this reader reads only 1".to_owned(),
        });
        assert_eq!(
            error.line(),
            "the price table t.json has the wrong form: `v` is 2, and this reader reads only 1"
        );
    }

    #[test]
    fn an_error_of_the_conversion_to_spans_is_its_message_then_its_cause() {
        let error = CliError::GenAi(OtelError::Tokens {
            request_id: "req_ex01".to_owned(),
            source: tokenprobe::domain::tokens::TokenError::Overflow,
        });
        assert_eq!(
            error.line(),
            "the calls cannot be exported as OpenTelemetry GenAI spans: \
the tokens of the call req_ex01 cannot be converted to the input of the conventions: \
a token sum does not fit in 64 bits"
        );
    }

    #[test]
    fn links_that_cannot_be_read_are_named_with_the_cause() {
        let store = StoreError::Io {
            context: "reading x".to_owned(),
            source: io::Error::other("denied"),
        };
        let error = CliError::Links(ReadLinksError::Calls(ReadError::Store(store)));
        assert_eq!(
            error.line(),
            "the ledger's links cannot be read: reading x: denied"
        );
    }

    #[test]
    fn a_hook_that_could_not_be_taken_in_says_so_then_why() {
        let store = StoreError::Io {
            context: "writing x".to_owned(),
            source: io::Error::other("denied"),
        };
        let error = CliError::Hook(HookError::Store(store));
        assert_eq!(
            error.line(),
            "the hook input could not be taken in: writing x: denied"
        );
    }

    #[test]
    fn a_correction_that_is_not_recorded_says_so_then_why() {
        use tokenprobe::domain::ids::SessionId;
        use tokenprobe::domain::link::correction::CorrectionRefused;
        use tokenprobe::domain::observation::{SeenPlace, SeenRun};

        let session = SessionId::try_from("s1").expect("a valid session id");
        let run = SeenRun::new(session, SeenPlace::Main);
        let error = CliError::Correct(CorrectError::Refused(CorrectionRefused::UnknownRun(run)));
        assert_eq!(
            error.line(),
            "the correction is not recorded: the ledger has no call and no sighting of the main run of session s1"
        );
        let error = CliError::Recorded(CorrectError::Lost);
        assert_eq!(
            error.line(),
            "the correction is recorded, but what was recorded cannot be read back; look at what `links` says before running the command again, which adds the same correction once more: the correction written is not among the corrections read again"
        );
        let error = CliError::Commit(ObjectHashError::WrongLength);
        assert_eq!(
            error.line(),
            "the commit given is not a full hash: an object hash is exactly 40 characters"
        );
        let error = CliError::Agent(IdError::Empty);
        assert_eq!(
            error.line(),
            "the agent id given to --agent is not valid: an id cannot be empty"
        );
    }

    #[test]
    fn a_directory_that_is_not_a_ledger_is_one_line_naming_it() {
        let error = CliError::NotALedger {
            path: PathBuf::from("/x/ledger"),
        };
        assert_eq!(error.line(), "/x/ledger is not a ledger; import makes one");
        assert!(!error.line().contains('\n'));
    }
}
