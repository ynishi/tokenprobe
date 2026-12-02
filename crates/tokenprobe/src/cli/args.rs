//! The arguments of the command.
//!
//! These derive types are the only description of the commands: the help, the
//! command list and the validation of the arguments come from them, and the
//! "Command line" section of the crate doc adds what they cannot say (the
//! output and the exit codes). A usage error is clap's own, with exit code 2.

use std::path::PathBuf;

use clap::{Parser, Subcommand};

/// Reads the session records of coding agents into a ledger of what they
/// spent, and reports what the ledger holds. Nothing is sent anywhere.
#[derive(Debug, Parser)]
#[command(name = "tokenprobe", version)]
pub(crate) struct Args {
    /// The directory of the ledger. Without it the location comes from the
    /// environment variable TOKENPROBE_LEDGER or the platform's default, as
    /// "Where the ledger lives" in the documentation says.
    #[arg(long, global = true, value_name = "DIR")]
    pub(crate) ledger: Option<PathBuf>,

    /// Print one JSON document on standard output instead of text.
    #[arg(long, global = true)]
    pub(crate) json: bool,

    #[command(subcommand)]
    pub(crate) command: Command,
}

/// What the command is asked to do.
#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Import session transcripts into the ledger. Importing the same
    /// transcripts again adds nothing.
    Import {
        /// A transcript file, or a directory that is searched for transcripts.
        path: PathBuf,
    },
    /// Report what the ledger holds: the calls, their tokens and reported cost,
    /// and what each figure rests on. The ledger must exist; import creates it.
    Report {
        /// Report one session only, by its id. Without it every session is
        /// reported.
        #[arg(long, value_name = "ID")]
        session: Option<String>,
    },
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn the_definition_is_consistent() {
        Args::command().debug_assert();
    }

    #[test]
    fn the_global_options_are_accepted_after_the_command() {
        let args = Args::try_parse_from(["tokenprobe", "report", "--json", "--ledger", "d"])
            .expect("parsed");
        assert!(args.json);
        assert_eq!(args.ledger, Some(PathBuf::from("d")));
        assert!(matches!(args.command, Command::Report { session: None }));
    }

    #[test]
    fn import_takes_one_path() {
        let args = Args::try_parse_from(["tokenprobe", "import", "some/path"]).expect("parsed");
        match args.command {
            Command::Import { path } => assert_eq!(path, PathBuf::from("some/path")),
            other => panic!("expected import, got {other:?}"),
        }
    }

    #[test]
    fn no_command_is_a_usage_error() {
        let error = Args::try_parse_from(["tokenprobe"]).expect_err("refused");
        assert!(error.use_stderr());
    }
}
