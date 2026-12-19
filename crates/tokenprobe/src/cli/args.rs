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

use clap::{ArgGroup, CommandFactory, Parser, Subcommand};

use super::listen::DEFAULT_PORT;

/// The name of the program: the one definition of it, which the help, the
/// settings that name the command of the hook and the usage error of `hook` use.
pub(crate) const PROGRAM: &str = env!("CARGO_BIN_NAME");

/// The name of the command that takes in a hook's input.
pub(crate) const HOOK: &str = "hook";

/// The name of the command that serves tokenprobe's tools to an agent.
pub(crate) const MCP: &str = "mcp";

/// Reads the session records of coding agents into a ledger of what they
/// spent, and reports what the ledger holds. Nothing is sent anywhere, but
/// to GitHub by `outcomes --github` and `measure --github`.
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
    /// from it. With --by prompt, also the figures of each prompt, of the calls
    /// that carry no prompt id, and the prompts submitted with no call. With
    /// --by work, the figures of each piece of work named with `work`, of the
    /// calls of prompts in no work with the reason, and of the calls with no
    /// prompt id. The ledger must exist; import creates it.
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

        /// How the calls are bundled: by run, as without this option, by the
        /// prompt each call answered, or by the piece of work each prompt was
        /// in.
        #[arg(long, value_enum, default_value_t = ReportBy::Run)]
        by: ReportBy,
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
    /// Judge each commit linked to a run under an outcome definition (yield,
    /// loss, pending or unknown, with what each rests on and when it was
    /// judged), and report the tokens and cost of the runs by the state of their
    /// commits, with the runs whose commits differ in state and the runs with no
    /// link apart, so that the parts add up to those of `report`. The evidence is
    /// read from a local repository, and from GitHub only with --github. Give
    /// one of --definition and --template. With rules, --sorted writes the
    /// calls themselves as JSON lines instead. The ledger must exist; import
    /// creates it.
    #[command(group(
        ArgGroup::new("definition_choice")
            .required(true)
            .multiple(false)
            .args(["definition", "template"])
    ))]
    #[command(group(
        ArgGroup::new("rules_choice")
            .required(false)
            .multiple(false)
            .args(["rules", "rules_template"])
    ))]
    Outcomes {
        /// The outcome definition you wrote. Its form is described in the
        /// documentation.
        #[arg(long, value_name = "FILE")]
        definition: Option<PathBuf>,

        /// Judge under a template tokenprobe ships instead of a file:
        /// merged-pull-request, default-branch or tag (unit run), or
        /// work-merged-pull-request, work-default-branch or work-tag (unit
        /// work). With --print, print it.
        #[arg(long, value_name = "NAME", value_parser = clap::builder::PossibleValuesParser::new(tokenprobe::infra::definition::TEMPLATE_NAMES))]
        template: Option<String>,

        /// Print the template given to --template, to start a definition from,
        /// and judge nothing. The ledger is not opened.
        #[arg(long, requires = "template")]
        print: bool,

        /// Report one session only, by its id: the commits that a sighting of
        /// that session claims, judged over the whole ledger. Refused with a
        /// definition of unit work: a piece of work spans sessions.
        #[arg(long, value_name = "ID")]
        session: Option<String>,

        /// A file of prices you wrote, to compute each call's cost from. Without
        /// it no cost is computed.
        #[arg(long, value_name = "FILE")]
        prices: Option<PathBuf>,

        /// The local repository the commits are looked for in. Without it, the
        /// current directory.
        #[arg(long, value_name = "DIR")]
        repository: Option<PathBuf>,

        /// Ask GitHub, through your own `gh`, about the pull request of each
        /// commit a pull_request row reads, in the repository OWNER/NAME. What is
        /// sent is the repository's name and those commits' hashes. Without it
        /// nothing is sent, and such rows give unknown.
        #[arg(long, value_name = "OWNER/NAME")]
        github: Option<String>,

        /// Also count the commits of each state by the kind of work of their
        /// run, under the rules of classification you wrote, as `classes` takes
        /// them. Their form is described in the documentation.
        #[arg(long, value_name = "FILE")]
        rules: Option<PathBuf>,

        /// The same under a template of rules tokenprobe ships: conventional.
        #[arg(long, value_name = "NAME", value_parser = clap::builder::PossibleValuesParser::new(tokenprobe::infra::classes::TEMPLATE_NAMES))]
        rules_template: Option<String>,

        /// Write the calls as they were sorted, one JSON line for each, in
        /// place of the totals: the kind and the share of each call, the kind
        /// and the outcome part of its run, its tokens and its cost. Needs
        /// --rules or --rules-template. The global --json changes nothing
        /// here: the output is always JSON lines.
        #[arg(long, requires = "rules_choice", conflicts_with = "print")]
        sorted: bool,
    },
    /// Judge first whether the figures can be trusted (how the two paths
    /// agree, what is missing, how the commits are linked, how much cost is not
    /// settled), and only when they can, report the yield over the reported cost
    /// as a set: beside it the yield over tokens, the baseline, the spread over
    /// sessions, the counts, and the definition and bounds it was judged under.
    /// When they cannot, it says why and gives no yield. The commits are judged
    /// as `outcomes` judges them. Give one of --definition and --template. The
    /// ledger must exist; import creates it.
    #[command(group(
        ArgGroup::new("definition_choice")
            .required(true)
            .multiple(false)
            .args(["definition", "template"])
    ))]
    Measure {
        /// The outcome definition you wrote. Its form is described in the
        /// documentation.
        #[arg(long, value_name = "FILE")]
        definition: Option<PathBuf>,

        /// Judge under a template tokenprobe ships instead of a file:
        /// merged-pull-request, default-branch or tag (unit run), or
        /// work-merged-pull-request, work-default-branch or work-tag (unit
        /// work).
        #[arg(long, value_name = "NAME", value_parser = clap::builder::PossibleValuesParser::new(tokenprobe::infra::definition::TEMPLATE_NAMES))]
        template: Option<String>,

        /// Measure one session only, by its id: its calls, and the commits that
        /// a sighting of that session claims, judged over the whole ledger.
        #[arg(long, value_name = "ID")]
        session: Option<String>,

        /// The local repository the commits are looked for in. Without it, the
        /// current directory.
        #[arg(long, value_name = "DIR")]
        repository: Option<PathBuf>,

        /// Ask GitHub, through your own `gh`, as `outcomes --github` does.
        /// Without it nothing is sent.
        #[arg(long, value_name = "OWNER/NAME")]
        github: Option<String>,
    },
    /// Give a session a word for its kind of work, such as fix or research,
    /// which the rules of `classes` can read. It is a new fact that follows the
    /// last label of the session, which is the one that counts; nothing is
    /// removed. The session must be one the ledger has a call of. The ledger
    /// must exist; import creates it.
    Label {
        /// The session, by its id.
        #[arg(long, value_name = "ID")]
        session: String,

        /// The word, with the rules of an id: not empty, at most 256 bytes, no
        /// control character.
        #[arg(value_name = "LABEL")]
        label: String,
    },
    /// Name a piece of work, so that the calls made for it are bundled into
    /// one and reported together by `report --by work`. A mark starts, continues
    /// or stops work in a scope: a worktree (every session there) or one
    /// session. It needs the hook of `setup --print`: the hook stamps each
    /// prompt, when it is submitted, with the work open in its scopes, and a
    /// call is in the work its prompt was stamped with. A mark reaches the
    /// prompts submitted after it; a prompt already submitted keeps its stamp.
    /// An agent that marks work through the tools of `mcp` also puts the prompt
    /// it is working in in that work, as a whole. The variable TOKENPROBE_WORK
    /// in the agent's environment names work as well. The ledger must exist;
    /// import creates it.
    Work {
        #[command(subcommand)]
        action: WorkAction,
    },
    /// Put each call in a kind of work and in direct or indirect, under rules
    /// of classification, and report the tokens and cost of each kind and of
    /// each, with what no rule covers apart as unclassified, so that the parts
    /// add up to those of `report`. The rules read no content of the work. Give
    /// one of --rules and --template. With --sorted, it writes the calls
    /// themselves as JSON lines instead. The ledger must exist; import creates
    /// it.
    #[command(group(
        ArgGroup::new("rules_choice")
            .required(true)
            .multiple(false)
            .args(["rules", "template"])
    ))]
    Classes {
        /// The rules you wrote. Their form is described in the documentation.
        #[arg(long, value_name = "FILE")]
        rules: Option<PathBuf>,

        /// Classify under a template tokenprobe ships instead of a file:
        /// conventional. With --print, print it.
        #[arg(long, value_name = "NAME", value_parser = clap::builder::PossibleValuesParser::new(tokenprobe::infra::classes::TEMPLATE_NAMES))]
        template: Option<String>,

        /// Print the template given to --template, to start rules from, and
        /// classify nothing. The ledger is not opened.
        #[arg(long, requires = "template")]
        print: bool,

        /// Classify one session only, by its id. Without it every session is
        /// classified.
        #[arg(long, value_name = "ID")]
        session: Option<String>,

        /// A file of prices you wrote, to compute each call's cost from. Without
        /// it no cost is computed.
        #[arg(long, value_name = "FILE")]
        prices: Option<PathBuf>,

        /// Write the calls as they were sorted, one JSON line for each, in
        /// place of the totals: the kind and the share of each call, the kind
        /// of its run, its tokens and its cost. The global --json changes
        /// nothing here: the output is always JSON lines.
        #[arg(long, conflicts_with = "print")]
        sorted: bool,
    },
    /// Record that a run made a commit, or that it did not, as a correction of
    /// what `links` says: a new fact that follows the last correction of the
    /// commit, so that nothing is removed. The commit must be one a commit
    /// sighting of the ledger claims, and the run one the ledger knows. A link a
    /// correction makes is an estimate. The ledger must exist; import creates it.
    Correct {
        #[command(subcommand)]
        says: CorrectSays,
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
    /// calls in them in the ledger. Stops on Ctrl-C or, on Unix, SIGTERM and prints what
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
    /// after it; and the session id and prompt id of a prompt submitted (never
    /// its text). It
    /// writes nothing on standard output, and exits with 0 whatever happens, so
    /// that it never stops the agent; a failure is one line on standard error.
    /// The global --json changes nothing here. `setup --print` shows the
    /// settings that make Claude Code run it.
    #[command(name = HOOK)]
    Hook,
    /// Serve the tools an agent marks work with, over the Model Context
    /// Protocol on standard input and output: work_start, work_continue,
    /// work_stop, work_status and work_say. A mark made through them puts the
    /// prompt the agent is working in in the work, as a whole, besides the
    /// prompts submitted after it. It needs the hook of `setup --print`, which
    /// keeps the record of each call of the tools, and the server registered
    /// under the name `tokenprobe`. It writes only messages of the protocol on
    /// standard output and runs until standard input ends. The ledger must
    /// exist; import creates it.
    #[command(name = MCP)]
    Mcp,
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

/// What a correction says of the run and the commit. The names are the
/// subcommands of `correct`.
#[derive(Debug, Subcommand)]
pub(crate) enum CorrectSays {
    /// The run made the commit: it is linked to the run, as an estimate, which
    /// counts only with --estimates in `links`.
    Made(CorrectArgs),
    /// The run did not make the commit: a link of the commit to the run is
    /// removed, whichever evidence `links` counts. Refused when nothing says the
    /// run made it.
    NotMade(CorrectArgs),
}

impl CorrectSays {
    /// The commit and the run the correction speaks of.
    pub(crate) fn args(&self) -> &CorrectArgs {
        match self {
            Self::Made(args) | Self::NotMade(args) => args,
        }
    }
}

/// The commit and the run a correction speaks of.
#[derive(Debug, clap::Args)]
pub(crate) struct CorrectArgs {
    /// The commit, by its full hash: 40 lowercase hexadecimal characters.
    #[arg(value_name = "HASH")]
    pub(crate) hash: String,

    /// The session of the run, by its id.
    #[arg(long, value_name = "ID")]
    pub(crate) session: String,

    /// The agent id of the run. Without it the run is the main run of the
    /// session.
    #[arg(long, value_name = "ID")]
    pub(crate) agent: Option<String>,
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

/// How `report` bundles the calls. The names are the values of `--by`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum ReportBy {
    /// By run: the whole and each run, which is what `report` writes without
    /// `--by`.
    Run,
    /// By prompt: the whole, each prompt with a call, the calls outside every
    /// prompt, and the prompts submitted with no call.
    Prompt,
    /// By piece of work: the whole, each piece of work with a call, the calls
    /// of prompts in no work with the reason, and the calls with no prompt id.
    Work,
}

/// What `work` does.
#[derive(Debug, Clone, PartialEq, Eq, clap::Subcommand)]
pub(crate) enum WorkAction {
    /// Start a piece of work: the prompts of the scope submitted from now on
    /// are in it, until it is stopped or another is started. The id is yours: an
    /// issue key, a task name. Starting the work that is already open changes
    /// nothing.
    Start {
        /// The id of the work, with the rules of an id: not empty, at most 256
        /// bytes, no control character.
        #[arg(value_name = "ID")]
        id: String,

        /// A word to show the work with. A work has one label: a start of the
        /// same id with another label is refused.
        #[arg(long, value_name = "WORD")]
        label: Option<String>,

        #[command(flatten)]
        scope: ScopeArgs,
    },
    /// Open a piece of work again: the one named, which a start declared in any
    /// scope, or without an id the one the last stop of the scope closed.
    Continue {
        /// The id of the work to continue.
        #[arg(value_name = "ID")]
        id: Option<String>,

        #[command(flatten)]
        scope: ScopeArgs,
    },
    /// Stop the work the scope has open: the prompts submitted from now on are
    /// in no work.
    Stop {
        #[command(flatten)]
        scope: ScopeArgs,
    },
    /// Show the work the scope has open, the work a continue would reopen, and
    /// every scope of the ledger that has work open.
    Status {
        #[command(flatten)]
        scope: ScopeArgs,
    },
    /// Make a piece of work known without a scope: it opens and closes nothing,
    /// gives the work its label, and makes it one `work place` can put prompts
    /// and calls in. A continue still names only work a start made known.
    /// Declaring the same work again with the same label changes nothing.
    Declare {
        /// The id of the work, with the rules of an id.
        #[arg(value_name = "ID")]
        id: String,

        /// A word to show the work with. A work has one label: a declaration
        /// or a start of the same id with another label is refused.
        #[arg(long, value_name = "WORD")]
        label: Option<String>,
    },
    /// Put a prompt, a call or a commit in a piece of work afterwards, or in
    /// none, or withdraw what was put: a fact received and kept as it is said,
    /// named with its basis and its writer, that changes no stamp, sighting or
    /// link. tokenprobe compares no time: an estimate is made by the sender,
    /// which names the method. The work must be one a start or `work declare`
    /// made known. A commit is named by its full hash and must be in the
    /// repository (--repository, the current directory by default) when it is
    /// received; it places the commit only where the tool calls that made it
    /// put it in no piece of work, or when it has no link.
    /// With --stdin, every line of standard input is one placement, checked
    /// all together before any is written: one refused line writes nothing.
    /// The output then says, a JSON line each, what every line came to, and
    /// the code is 0 only when every line was kept or already kept. A send
    /// without --key (or a line without "key") is a new fact each time it is
    /// sent, so sending the same input again adds it again; with a key, the
    /// same send again is already kept.
    Place(PlaceArgs),
    /// Say that a piece of work is done or dropped: a fact kept as it is said,
    /// after the work's last statement, which stays. It is what was said, not
    /// what came of the work: no outcome and no definition reads it. The work
    /// must be one a start or `work declare` made known. Saying again what the
    /// last statement says changes nothing.
    Say {
        /// The id of the work.
        #[arg(value_name = "ID")]
        id: String,

        /// What is said of it.
        #[arg(value_enum, value_name = "STATED")]
        says: StatedArg,
    },
    /// Write every piece of work and every linked commit as JSON lines, the
    /// document tokenprobe.works, for another tool to read: a header, one line
    /// a piece of work (its label, its marks, its statements, the commits
    /// placed in it, what came of it), one line a commit (its link, the piece
    /// of work of the tool calls that made it or why it is in none, those
    /// tool calls, its state) and an end line with the counts. Without a
    /// definition nothing is judged: each part and state is not_judged. The
    /// global --json changes nothing: the output is always JSON lines.
    #[command(group(
        ArgGroup::new("export_definition")
            .required(false)
            .multiple(false)
            .args(["definition", "template"])
    ))]
    Export {
        /// The outcome definition to judge the commits under.
        #[arg(long, value_name = "FILE")]
        definition: Option<PathBuf>,

        /// Judge under a template tokenprobe ships instead of a file:
        /// merged-pull-request, default-branch, tag, work-merged-pull-request,
        /// work-default-branch or work-tag.
        #[arg(long, value_name = "NAME", value_parser = clap::builder::PossibleValuesParser::new(tokenprobe::infra::definition::TEMPLATE_NAMES))]
        template: Option<String>,

        /// The local repository the commits are looked for in. Without it, the
        /// current directory.
        #[arg(long, value_name = "DIR")]
        repository: Option<PathBuf>,

        /// Ask GitHub, through your own `gh`, as `outcomes --github` does.
        /// Without it nothing is sent.
        #[arg(long, value_name = "OWNER/NAME")]
        github: Option<String>,
    },
}

/// What `work say` says of a piece of work. The names are its values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum StatedArg {
    /// The work is done.
    Done,
    /// The work was dropped.
    Dropped,
}

/// The options of `work place`.
#[derive(Debug, Clone, PartialEq, Eq, clap::Args)]
pub(crate) struct PlaceArgs {
    /// The name of whoever sends the placements: a tool or a person. Kept with
    /// each placement.
    #[arg(long, value_name = "NAME", required = true)]
    pub(crate) writer: String,

    /// A name for this send, kept with each placement.
    #[arg(long, value_name = "ID")]
    pub(crate) batch: Option<String>,

    /// Read the placements from standard input, one JSON object a line, as in
    /// {"prompt":{"session":"S","prompt":"P"},"says":{"work":"W"},
    /// "basis":"estimate","method":"M","key":"K"} or
    /// {"call":{"session":"S","request":"R"},"says":"none","basis":"stated"} or
    /// {"commit":"<40 hex>","says":{"work":"W"},"basis":"stated"};
    /// "says" is {"work":ID}, "none" or "withdraw".
    #[arg(
        long,
        conflicts_with_all = ["key", "session", "prompt", "call", "commit", "work", "none", "withdraw", "basis", "method"]
    )]
    pub(crate) stdin: bool,

    /// The repository a commit is asked of when the placement is received:
    /// one it does not have is refused. The current directory by default.
    #[arg(long, value_name = "DIR")]
    pub(crate) repository: Option<std::path::PathBuf>,

    /// The sender's name for this send: the same send again under the same
    /// key is already kept, and another under it is refused.
    #[arg(long, value_name = "KEY")]
    pub(crate) key: Option<String>,

    /// The session of the prompt or of the call.
    #[arg(long, value_name = "ID")]
    pub(crate) session: Option<String>,

    /// Place the prompt with this prompt id.
    #[arg(long, value_name = "ID", conflicts_with = "call")]
    pub(crate) prompt: Option<String>,

    /// Place the call with this request id.
    #[arg(long, value_name = "REQUEST_ID", conflicts_with = "commit")]
    pub(crate) call: Option<String>,

    /// Place the commit with this full hash (40 lowercase hexadecimal
    /// characters); the
    /// repository must have it. A commit is of no session.
    #[arg(long, value_name = "HASH", conflicts_with_all = ["prompt", "session"])]
    pub(crate) commit: Option<String>,

    /// Put the prompt, the call or the commit in this piece of work.
    #[arg(long, value_name = "ID", conflicts_with_all = ["none", "withdraw"])]
    pub(crate) work: Option<String>,

    /// Put the prompt or the call in no piece of work.
    #[arg(long, conflicts_with = "withdraw")]
    pub(crate) none: bool,

    /// Withdraw what was put: the prompt or the call is back at its place
    /// without placements.
    #[arg(long)]
    pub(crate) withdraw: bool,

    /// What the placement rests on: estimate (made by comparing times; give
    /// --method), stated (said by a person or an agent), or test.
    #[arg(long, value_enum, value_name = "BASIS")]
    pub(crate) basis: Option<BasisArg>,

    /// The id of the method that made an estimate. Required for an estimate.
    #[arg(long, value_name = "ID")]
    pub(crate) method: Option<String>,
}

/// The bases of a placement. The names are the values of `--basis`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum BasisArg {
    /// Made by comparing times, by the method named.
    Estimate,
    /// Said by a person or an agent.
    Stated,
    /// Put in to check the tool.
    Test,
}

/// The scope a `work` command applies to. Without either option it is the
/// worktree of the directory the command runs in.
#[derive(Debug, Clone, PartialEq, Eq, clap::Args)]
pub(crate) struct ScopeArgs {
    /// Apply to the prompts of one session instead of a worktree: the session
    /// given, or without a value the session the agent names in
    /// `CLAUDE_CODE_SESSION_ID`.
    #[arg(
        long,
        value_name = "ID",
        num_args = 0..=1,
        default_missing_value = "",
        conflicts_with = "worktree"
    )]
    pub(crate) session: Option<String>,

    /// Apply to the prompts submitted in the worktree of this directory, of any
    /// session. This is what is done without either option.
    #[arg(long)]
    pub(crate) worktree: bool,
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
                prices: None,
                by: ReportBy::Run
            }
        ));
    }

    #[test]
    fn report_takes_an_optional_price_table_file() {
        let args = Args::try_parse_from(["tokenprobe", "report", "--prices", "table.json"])
            .expect("parsed");
        match args.command {
            Command::Report {
                session,
                prices,
                by,
            } => {
                assert_eq!(session, None);
                assert_eq!(prices, Some(PathBuf::from("table.json")));
                assert_eq!(by, ReportBy::Run);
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
            Command::Report {
                session,
                prices,
                by,
            } => {
                assert_eq!(session.as_deref(), Some("s1"));
                assert_eq!(prices, Some(PathBuf::from("t.json")));
                assert_eq!(by, ReportBy::Run);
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
    fn correct_says_made_or_not_made_of_a_commit_and_a_run() {
        let hash = "0".repeat(40);
        let args = Args::try_parse_from([
            "tokenprobe",
            "correct",
            "made",
            hash.as_str(),
            "--session",
            "s1",
            "--agent",
            "a1",
            "--json",
            "--ledger",
            "d",
        ])
        .expect("parsed");
        assert!(args.json);
        assert_eq!(args.ledger, Some(PathBuf::from("d")));
        match args.command {
            Command::Correct {
                says: CorrectSays::Made(parsed),
            } => {
                assert_eq!(parsed.hash, hash);
                assert_eq!(parsed.session, "s1");
                assert_eq!(parsed.agent.as_deref(), Some("a1"));
            }
            other => panic!("expected correct made, got {other:?}"),
        }
        let args = Args::try_parse_from([
            "tokenprobe",
            "--ledger",
            "d",
            "correct",
            "not-made",
            hash.as_str(),
            "--session",
            "s1",
        ])
        .expect("parsed");
        match args.command {
            Command::Correct {
                says: CorrectSays::NotMade(parsed),
            } => {
                assert_eq!(parsed.agent, None);
                assert_eq!(parsed.hash, hash);
            }
            other => panic!("expected correct not-made, got {other:?}"),
        }
    }

    #[test]
    fn correct_needs_what_it_says_a_hash_and_a_session() {
        let hash = "0".repeat(40);
        for argv in [
            vec!["tokenprobe", "correct"],
            vec!["tokenprobe", "correct", "made"],
            vec!["tokenprobe", "correct", "made", hash.as_str()],
            vec!["tokenprobe", "correct", "made", "--session", "s1"],
            vec![
                "tokenprobe",
                "correct",
                "sure",
                hash.as_str(),
                "--session",
                "s1",
            ],
            vec!["tokenprobe", "correct", "made", hash.as_str(), "--session"],
        ] {
            let error = Args::try_parse_from(argv.clone()).expect_err("refused");
            assert!(error.use_stderr(), "{argv:?}");
        }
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

    #[test]
    fn outcomes_and_measure_take_one_of_a_definition_and_a_template_and_neither_or_both_is_a_usage_error()
     {
        for command in ["outcomes", "measure"] {
            let neither = Args::try_parse_from(["tokenprobe", command]).expect_err("refused");
            assert!(neither.use_stderr(), "{command}");
            let both = Args::try_parse_from([
                "tokenprobe",
                command,
                "--definition",
                "d.json",
                "--template",
                "tag",
            ])
            .expect_err("refused");
            assert!(both.use_stderr(), "{command}");
            assert!(
                Args::try_parse_from(["tokenprobe", command, "--definition", "d.json"]).is_ok(),
                "{command}"
            );
            assert!(
                Args::try_parse_from(["tokenprobe", command, "--template", "tag"]).is_ok(),
                "{command}"
            );
        }
    }

    #[test]
    fn classes_takes_one_of_rules_and_a_template_and_neither_or_both_is_a_usage_error() {
        let neither = Args::try_parse_from(["tokenprobe", "classes"]).expect_err("refused");
        assert!(neither.use_stderr());
        let both = Args::try_parse_from([
            "tokenprobe",
            "classes",
            "--rules",
            "r.json",
            "--template",
            "conventional",
        ])
        .expect_err("refused");
        assert!(both.use_stderr());
        assert!(Args::try_parse_from(["tokenprobe", "classes", "--rules", "r.json"]).is_ok());
        assert!(
            Args::try_parse_from(["tokenprobe", "classes", "--template", "conventional"]).is_ok()
        );
        // Printing a template needs the template and no definition of the rules.
        assert!(
            Args::try_parse_from([
                "tokenprobe",
                "classes",
                "--template",
                "conventional",
                "--print"
            ])
            .is_ok()
        );
    }

    #[test]
    fn outcomes_names_its_rules_as_classes_does_and_they_are_optional_and_exclusive() {
        let args = Args::try_parse_from([
            "tokenprobe",
            "outcomes",
            "--template",
            "tag",
            "--rules",
            "r.json",
        ])
        .expect("parsed");
        match args.command {
            Command::Outcomes {
                rules,
                rules_template,
                ..
            } => {
                assert_eq!(rules, Some(PathBuf::from("r.json")));
                assert_eq!(rules_template, None);
            }
            other => panic!("expected outcomes, got {other:?}"),
        }
        let args = Args::try_parse_from([
            "tokenprobe",
            "outcomes",
            "--template",
            "tag",
            "--rules-template",
            "conventional",
        ])
        .expect("parsed");
        assert!(matches!(
            args.command,
            Command::Outcomes {
                rules: None,
                rules_template: Some(_),
                ..
            }
        ));
        let both = Args::try_parse_from([
            "tokenprobe",
            "outcomes",
            "--template",
            "tag",
            "--rules",
            "r.json",
            "--rules-template",
            "conventional",
        ])
        .expect_err("refused");
        assert!(both.use_stderr());
        // The options had other names before; they are not accepted any more.
        for old in ["--classes", "--classes-template"] {
            let error =
                Args::try_parse_from(["tokenprobe", "outcomes", "--template", "tag", old, "x"])
                    .expect_err("refused");
            assert!(error.use_stderr(), "{old}");
        }
    }

    #[test]
    fn classes_takes_sorted_and_it_does_not_go_with_print() {
        let args = Args::try_parse_from([
            "tokenprobe",
            "classes",
            "--template",
            "conventional",
            "--sorted",
        ])
        .expect("parsed");
        assert!(matches!(
            args.command,
            Command::Classes { sorted: true, .. }
        ));
        let args =
            Args::try_parse_from(["tokenprobe", "classes", "--rules", "r.json"]).expect("parsed");
        assert!(matches!(
            args.command,
            Command::Classes { sorted: false, .. }
        ));
        let error = Args::try_parse_from([
            "tokenprobe",
            "classes",
            "--template",
            "conventional",
            "--print",
            "--sorted",
        ])
        .expect_err("refused");
        assert!(error.use_stderr());
        // The rules are still needed: --sorted does not stand for them.
        let error =
            Args::try_parse_from(["tokenprobe", "classes", "--sorted"]).expect_err("refused");
        assert!(error.use_stderr());
    }

    #[test]
    fn outcomes_takes_sorted_only_with_rules_and_not_with_print() {
        for rules in [["--rules", "r.json"], ["--rules-template", "conventional"]] {
            let args = Args::try_parse_from([
                "tokenprobe",
                "outcomes",
                "--template",
                "tag",
                rules[0],
                rules[1],
                "--sorted",
            ])
            .expect("parsed");
            assert!(matches!(
                args.command,
                Command::Outcomes { sorted: true, .. }
            ));
        }
        // Without rules there is no kind to sort by: a usage error, exit code 2.
        let error =
            Args::try_parse_from(["tokenprobe", "outcomes", "--template", "tag", "--sorted"])
                .expect_err("refused");
        assert!(error.use_stderr());
        let error = Args::try_parse_from([
            "tokenprobe",
            "outcomes",
            "--template",
            "tag",
            "--print",
            "--rules-template",
            "conventional",
            "--sorted",
        ])
        .expect_err("refused");
        assert!(error.use_stderr());
        let args =
            Args::try_parse_from(["tokenprobe", "outcomes", "--template", "tag"]).expect("parsed");
        assert!(matches!(
            args.command,
            Command::Outcomes { sorted: false, .. }
        ));
    }

    #[test]
    fn label_takes_the_session_as_an_option_like_correct_and_the_word_as_its_argument() {
        let args = Args::try_parse_from(["tokenprobe", "label", "--session", "s1", "fix"])
            .expect("parsed");
        match args.command {
            Command::Label { session, label } => {
                assert_eq!(session, "s1");
                assert_eq!(label, "fix");
            }
            other => panic!("expected label, got {other:?}"),
        }
        // The session was the first argument before; it is not accepted there.
        for argv in [
            vec!["tokenprobe", "label", "s1", "fix"],
            vec!["tokenprobe", "label", "fix"],
            vec!["tokenprobe", "label", "--session", "s1"],
        ] {
            let error = Args::try_parse_from(argv.clone()).expect_err("refused");
            assert!(error.use_stderr(), "{argv:?}");
        }
    }
}
