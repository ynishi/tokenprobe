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
//! - `NoLedger`: `report`, `reconcile`, `links`, `outcomes`, `measure`,
//!   `correct`, `label`, `classes` or `export` was pointed at a directory that does not
//!   exist. Run `import`,
//!   which creates the ledger, or check the path.
//! - `Check`: whether the directory exists could not be told (permissions on
//!   a parent directory, say).
//! - `Open`: the directory or a directory of its tree cannot be created. Check
//!   the path and its permissions. Opening does not read the tree: a stray or
//!   damaged entry in it is reported by the command that reads it (`Calls` and
//!   `Unreadable` below), naming it.
//! - `Import`: the path is not a transcript file or a directory, cannot be
//!   read, or what was read cannot be stored. The source says which.
//! - `Calls` and `Unreadable`: the ledger holds a file that cannot be read
//!   back (damaged, from a newer version, or not the ledger's own), or an
//!   entry the layout does not allow, such as a stray file. The source names
//!   it: restore it from a backup or move it out of the ledger.
//! - `Links`: the same of what `links` reads, which is the calls, the commit
//!   sightings (a sighting file that cannot be read back, or two that are of
//!   one identity) and the corrections (a file that cannot be read back, or
//!   corrections that are not one chain), or a sum of the calls that does not
//!   fit. The source says which, as the module doc of `tokenprobe::app::links`
//!   does.
//! - `Outcomes`: the same of what `outcomes` reads, as `Links`, or the clock
//!   that gives the time of the judgement. Evidence that cannot be read is not
//!   an error: the commit is `unknown`, with the reason.
//! - `Measure`: the same of what `measure` reads, as `Outcomes`, or the count
//!   of unreadable records, or a sum of the measure that does not fit. Figures
//!   that cannot be trusted are not an error: the answer is no, with the
//!   reasons, and the code is 1.
//! - `Definition`: the file given to `--definition` cannot be read, or is not an
//!   outcome definition. The message names the file and the member.
//! - `DefinitionChoice`: `outcomes` or `measure` was given neither `--definition` nor
//!   `--template`, or both.
//! - `GitHubRepository`: the text given to `--github` is not `OWNER/NAME`.
//! - `Commit`, `Agent`: the hash given to `correct` is not 40 lowercase
//!   hexadecimal characters, or the id given to `--agent` is not an id the ledger
//!   accepts. They are found before the ledger is opened. An id given to
//!   `--session` is `Session`.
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
//! - `LabelSession`, `LabelText`: the session or the word given to `label` is
//!   not an id (empty, too long, or with a control character). They are found
//!   before the ledger is opened. The session is the first argument of `label`,
//!   not `--session`, and the message says so.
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
//! - `Classes`: what `classes` reads cannot be read (the calls, or the labels as
//!   for `Label`), or a sum does not fit.
//! - `Rules`: the file given to `--rules` or `--classes` cannot be read, or is
//!   not rules of classification. The message names the file and the member.
//! - `RulesChoice`: `classes` was given neither `--rules` nor `--template`.
//!   Both of them, or both `--classes` and `--classes-template` of `outcomes`,
//!   never reach it: the argument parser refuses them first, as a usage error
//!   (exit code 2). `outcomes` without either option classifies nothing.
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
    /// There is no ledger at the location a report, a reconciliation or an
    /// export was asked for.
    #[error("there is no ledger at {}; import creates one", .path.display())]
    NoLedger {
        /// The directory.
        path: PathBuf,
    },
    /// Whether the ledger's directory exists could not be told.
    #[error("it cannot be told whether there is a ledger at {}", .path.display())]
    Check {
        /// The directory.
        path: PathBuf,
        /// Why.
        #[source]
        source: io::Error,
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
    /// The repository given to `--github` is not `OWNER/NAME`.
    #[error("the repository given to --github is not valid")]
    GitHubRepository(#[source] RepositoryNameError),
    /// The commit given to `correct` is not a full hash.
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
    /// The session given to `label` is not an id the ledger accepts.
    #[error("the session id given to label is not valid")]
    LabelSession(#[source] IdError),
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
    fn a_session_given_to_label_is_not_said_to_be_given_to_the_session_option() {
        let error = CliError::LabelSession(IdError::Empty);
        assert_eq!(
            error.line(),
            "the session id given to label is not valid: an id cannot be empty"
        );
        assert!(!error.line().contains("--session"));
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
    fn a_missing_ledger_says_so_and_names_import() {
        let error = CliError::NoLedger {
            path: PathBuf::from("/x/ledger"),
        };
        assert_eq!(
            error.line(),
            "there is no ledger at /x/ledger; import creates one"
        );
    }
}
