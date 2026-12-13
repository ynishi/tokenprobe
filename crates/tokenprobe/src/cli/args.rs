//! The arguments of the command.
//!
//! These derive types are the only description of the commands: the help, the
//! command list and the validation of the arguments come from them, and the
//! "Command line" section of the crate doc adds what they cannot say (the
//! output and the exit codes). A usage error is clap's own, with exit code 2,
//! except that of `hook`, which is one line on standard error and exit code 0:
//! [`is_hook_usage_error`] tells which it is, by the same definition the arguments
//! are parsed with.

use std::ffi::OsString;
use std::path::PathBuf;

use clap::{CommandFactory, Parser, Subcommand};

use super::listen::DEFAULT_PORT;

/// The name of the program: the one definition of it, which the help, the
/// settings that name the command of the hook and the usage error of `hook` use.
pub(crate) const PROGRAM: &str = env!("CARGO_BIN_NAME");

/// The name of the command that takes in a hook's input.
pub(crate) const HOOK: &str = "hook";

/// Reads the session records of coding agents into a ledger of what they
/// spent, and reports what the ledger holds. Nothing is sent anywhere.
#[derive(Debug, Parser)]
#[command(name = PROGRAM, version)]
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
    /// and what each figure rests on. With a price table, also the cost computed
    /// from it. The ledger must exist; import creates it.
    Report {
        /// Report one session only, by its id. Without it every session is
        /// reported.
        #[arg(long, value_name = "ID")]
        session: Option<String>,

        /// A file of prices you wrote, to compute each call's cost from. The
        /// file's form is described in the documentation; tokenprobe ships no
        /// prices. Without it no cost is computed.
        #[arg(long, value_name = "FILE")]
        prices: Option<PathBuf>,
    },
    /// Match the calls received as events with the calls counted from the
    /// session records, and list the calls that do not agree, each with its
    /// reason. Exits with 1 when any call does not agree. The ledger must
    /// exist; import creates it.
    Reconcile {
        /// Reconcile one session only, by its id. Without it every session is
        /// reconciled.
        #[arg(long, value_name = "ID")]
        session: Option<String>,
    },
    /// List which run made which commit and on what evidence, and which commits
    /// are not linked and why: the share linked by record, by estimate and not
    /// linked, the short hashes that name no commit, what could not be read,
    /// and the tokens and cost of the runs with and without a link, which add up
    /// to those of `report`. Only records count unless --estimates is given. The
    /// ledger must exist; import creates it.
    Links {
        /// Report one session only, by its id: the commits that a sighting of
        /// that session claims, judged over the whole ledger. Without it every
        /// session is reported.
        #[arg(long, value_name = "ID")]
        session: Option<String>,

        /// Count an estimate as a link too. Without it only a record counts, and
        /// the output says which of the two it counted.
        #[arg(long)]
        estimates: bool,

        /// A file of prices you wrote, to compute each call's cost from. The
        /// file's form is described in the documentation; tokenprobe ships no
        /// prices. Without it no cost is computed.
        #[arg(long, value_name = "FILE")]
        prices: Option<PathBuf>,
    },
    /// Write the calls of the ledger for another tool to read, as JSON lines.
    /// With the format json, one line for each call between a line that says
    /// what the lines are and a line that counts them; with otel-genai, one
    /// line for each call that has a time, a trace of one span in the form of
    /// the OpenTelemetry GenAI conventions. The ledger must exist; import
    /// creates it. The global --json changes nothing here: the output is always
    /// JSON.
    Export {
        /// The form of the output. Required.
        #[arg(long, value_enum, required = true, value_name = "FORMAT")]
        format: ExportFormat,

        /// Export one session only, by its id. Without it every session is
        /// exported.
        #[arg(long, value_name = "ID")]
        session: Option<String>,

        /// A file of prices you wrote, to compute each call's cost from. The
        /// file's form is described in the documentation; tokenprobe ships no
        /// prices. Without it no cost is computed.
        #[arg(long, value_name = "FILE")]
        prices: Option<PathBuf>,
    },
    /// Wait on this machine for the events Claude Code sends, and keep the
    /// calls in them in the ledger. Stops on Ctrl-C or SIGTERM and prints what
    /// it received.
    Listen {
        /// The port to listen on, at 127.0.0.1 only. 0 lets the system pick a
        /// free one; the address that is listened on is printed first.
        #[arg(long, default_value_t = DEFAULT_PORT, value_name = "PORT")]
        port: u16,
    },
    /// Take in one input of a hook of Claude Code, read from standard input
    /// only, since that is how Claude Code passes it and its only caller has no
    /// file to give: keep a mark before a Bash call, and what the call made
    /// after it. It
    /// writes nothing on standard output, and exits with 0 whatever happens, so
    /// that it never stops the agent; a failure is one line on standard error.
    /// The global --json changes nothing here. `setup --print` shows the
    /// settings that make Claude Code run it.
    #[command(name = HOOK)]
    Hook,
    /// Show what to set so that Claude Code sends its events to `listen`, and
    /// the hooks for `hook`. It changes nothing: setting it is up to you.
    Setup {
        /// Print the settings. Required: the command has no other use, and it
        /// never writes a setting.
        #[arg(long = "print", required = true)]
        _print: bool,

        /// The port `listen` is on.
        #[arg(
            long,
            default_value_t = DEFAULT_PORT,
            value_name = "PORT",
            value_parser = clap::value_parser!(u16).range(1..)
        )]
        port: u16,
    },
}

/// Whether `argv` is a usage error of the command `hook`: the arguments are
/// read again with the definition above, ignoring what is wrong with them, and
/// the command they name is `hook`. The grammar of the arguments and the list of
/// the global options stay clap's.
///
/// An error before the name of `hook` that hides it (`--ledger hook`, which gives
/// `--ledger` the value `hook`) leaves no command named, and is not a usage error
/// of `hook`.
pub(crate) fn is_hook_usage_error<I, T>(argv: I) -> bool
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    Args::command()
        .ignore_errors(true)
        .try_get_matches_from(argv)
        .is_ok_and(|matches| matches.subcommand_name() == Some(HOOK))
}

/// The forms `export` writes. The names are the values of `--format`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum ExportFormat {
    /// The calls as JSON lines, with a header and an end.
    Json,
    /// The calls as spans of the OpenTelemetry GenAI conventions, one trace of
    /// one span to a line.
    OtelGenai,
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
        assert!(matches!(
            args.command,
            Command::Report {
                session: None,
                prices: None
            }
        ));
    }

    #[test]
    fn report_takes_an_optional_price_table_file() {
        let args = Args::try_parse_from(["tokenprobe", "report", "--prices", "table.json"])
            .expect("parsed");
        match args.command {
            Command::Report { session, prices } => {
                assert_eq!(session, None);
                assert_eq!(prices, Some(PathBuf::from("table.json")));
            }
            other => panic!("expected report, got {other:?}"),
        }
        let args = Args::try_parse_from([
            "tokenprobe",
            "report",
            "--session",
            "s1",
            "--prices",
            "t.json",
            "--json",
        ])
        .expect("parsed");
        assert!(args.json);
        match args.command {
            Command::Report { session, prices } => {
                assert_eq!(session.as_deref(), Some("s1"));
                assert_eq!(prices, Some(PathBuf::from("t.json")));
            }
            other => panic!("expected report, got {other:?}"),
        }
        // The file is a value of the option: without one it is a usage error.
        let error =
            Args::try_parse_from(["tokenprobe", "report", "--prices"]).expect_err("refused");
        assert!(error.use_stderr());
    }

    #[test]
    fn reconcile_does_not_take_a_price_table() {
        let error = Args::try_parse_from(["tokenprobe", "reconcile", "--prices", "t.json"])
            .expect_err("refused");
        assert!(error.use_stderr());
    }

    #[test]
    fn links_takes_a_session_the_estimates_and_a_price_table_file_all_optional() {
        let args = Args::try_parse_from(["tokenprobe", "links"]).expect("parsed");
        assert!(matches!(
            args.command,
            Command::Links {
                session: None,
                estimates: false,
                prices: None
            }
        ));
        let args = Args::try_parse_from([
            "tokenprobe",
            "links",
            "--session",
            "s1",
            "--estimates",
            "--prices",
            "t.json",
            "--json",
        ])
        .expect("parsed");
        assert!(args.json);
        match args.command {
            Command::Links {
                session,
                estimates,
                prices,
            } => {
                assert_eq!(session.as_deref(), Some("s1"));
                assert!(estimates);
                assert_eq!(prices, Some(PathBuf::from("t.json")));
            }
            other => panic!("expected links, got {other:?}"),
        }
        // `--estimates` is a switch: a value is a usage error.
        let error =
            Args::try_parse_from(["tokenprobe", "links", "--estimates=yes"]).expect_err("refused");
        assert!(error.use_stderr());
    }

    #[test]
    fn reconcile_takes_an_optional_session() {
        let args = Args::try_parse_from(["tokenprobe", "reconcile"]).expect("parsed");
        assert!(matches!(args.command, Command::Reconcile { session: None }));
        let args = Args::try_parse_from(["tokenprobe", "reconcile", "--session", "s1", "--json"])
            .expect("parsed");
        assert!(args.json);
        match args.command {
            Command::Reconcile { session } => assert_eq!(session.as_deref(), Some("s1")),
            other => panic!("expected reconcile, got {other:?}"),
        }
    }

    #[test]
    fn export_needs_a_format_and_takes_a_session_and_a_price_table() {
        let args =
            Args::try_parse_from(["tokenprobe", "export", "--format", "json"]).expect("parsed");
        assert!(matches!(
            args.command,
            Command::Export {
                format: ExportFormat::Json,
                session: None,
                prices: None
            }
        ));
        let args = Args::try_parse_from([
            "tokenprobe",
            "export",
            "--format",
            "json",
            "--session",
            "s1",
            "--prices",
            "t.json",
            "--json",
        ])
        .expect("parsed");
        assert!(args.json);
        match args.command {
            Command::Export {
                format,
                session,
                prices,
            } => {
                assert_eq!(format, ExportFormat::Json);
                assert_eq!(session.as_deref(), Some("s1"));
                assert_eq!(prices, Some(PathBuf::from("t.json")));
            }
            other => panic!("expected export, got {other:?}"),
        }
    }

    #[test]
    fn export_takes_the_format_otel_genai_with_the_same_options() {
        let args = Args::try_parse_from([
            "tokenprobe",
            "export",
            "--format",
            "otel-genai",
            "--session",
            "s1",
            "--prices",
            "t.json",
        ])
        .expect("parsed");
        match args.command {
            Command::Export {
                format,
                session,
                prices,
            } => {
                assert_eq!(format, ExportFormat::OtelGenai);
                assert_eq!(session.as_deref(), Some("s1"));
                assert_eq!(prices, Some(PathBuf::from("t.json")));
            }
            other => panic!("expected export, got {other:?}"),
        }
    }

    #[test]
    fn export_without_a_format_or_with_another_value_is_a_usage_error() {
        let error = Args::try_parse_from(["tokenprobe", "export"]).expect_err("refused");
        assert!(error.use_stderr());
        for value in ["csv", "JSON", "otel_genai", ""] {
            let error = Args::try_parse_from(["tokenprobe", "export", "--format", value])
                .expect_err("refused");
            assert!(error.use_stderr(), "{value:?}");
        }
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
    fn listen_has_a_default_port_and_takes_one() {
        let args = Args::try_parse_from(["tokenprobe", "listen"]).expect("parsed");
        assert!(matches!(
            args.command,
            Command::Listen { port: DEFAULT_PORT }
        ));
        let args = Args::try_parse_from(["tokenprobe", "listen", "--port", "0"]).expect("parsed");
        assert!(matches!(args.command, Command::Listen { port: 0 }));
    }

    #[test]
    fn setup_needs_print_and_refuses_port_0() {
        let error = Args::try_parse_from(["tokenprobe", "setup"]).expect_err("refused");
        assert!(error.use_stderr());
        let error = Args::try_parse_from(["tokenprobe", "setup", "--print", "--port", "0"])
            .expect_err("refused");
        assert!(error.use_stderr());
        let args = Args::try_parse_from(["tokenprobe", "setup", "--print", "--port", "9"])
            .expect("parsed");
        assert!(matches!(
            args.command,
            Command::Setup {
                _print: true,
                port: 9
            }
        ));
    }

    #[test]
    fn no_command_is_a_usage_error() {
        let error = Args::try_parse_from(["tokenprobe"]).expect_err("refused");
        assert!(error.use_stderr());
    }

    #[test]
    fn the_program_and_the_hook_are_named_once_and_the_definition_uses_the_names() {
        assert_eq!(PROGRAM, "tokenprobe");
        assert_eq!(HOOK, "hook");
        let command = Args::command();
        assert_eq!(command.get_name(), PROGRAM);
        assert!(command.find_subcommand(HOOK).is_some());
    }

    #[test]
    fn hook_takes_the_global_options_and_none_of_its_own() {
        let args = Args::try_parse_from(["tokenprobe", "hook"]).expect("parsed");
        assert!(matches!(args.command, Command::Hook));
        let args = Args::try_parse_from(["tokenprobe", "--ledger", "/d", "hook", "--json"])
            .expect("parsed");
        assert!(matches!(args.command, Command::Hook));
        assert!(args.json);
        assert_eq!(args.ledger, Some(PathBuf::from("/d")));
        let error = Args::try_parse_from(["tokenprobe", "hook", "--unknown"]).expect_err("refused");
        assert!(error.use_stderr());
    }

    #[test]
    fn a_usage_error_of_hook_is_told_from_one_of_another_command() {
        for argv in [
            vec!["tokenprobe", "hook", "--unknown"],
            vec!["tokenprobe", "hook", "extra"],
            vec!["tokenprobe", "--ledger", "d", "hook", "--x"],
            vec!["tokenprobe", "--json", "hook", "--x"],
            vec!["tokenprobe", "hook", "--ledger"],
        ] {
            assert!(is_hook_usage_error(argv.clone()), "{argv:?}");
        }
        for argv in [
            vec!["tokenprobe", "report", "--unknown"],
            vec!["tokenprobe", "import"],
            vec!["tokenprobe", "setup"],
            vec!["tokenprobe"],
            vec!["tokenprobe", "--unknown"],
        ] {
            assert!(!is_hook_usage_error(argv.clone()), "{argv:?}");
        }
    }

    #[test]
    fn an_error_before_hook_that_hides_it_is_not_a_usage_error_of_hook() {
        // A mistyped option leaves no way to tell what the person meant, and
        // `--ledger hook` gives the option the value `hook`: both stay a usage
        // error with exit code 2.
        assert!(!is_hook_usage_error(["tokenprobe", "--ledgr", "x", "hook"]));
        assert!(!is_hook_usage_error(["tokenprobe", "--ledger", "hook"]));
    }
}
