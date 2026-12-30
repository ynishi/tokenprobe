//! `tokenprobe`: every call of agent work is a line of a ledger, labelled with one account and any
//! number of tags. The rows are written for another tool to group and add up.
//!
//! ```text
//! tokenprobe setup install
//! tokenprobe import <directory of the session records> --repos <which directory is which repository>
//! tokenprobe chart copy mine
//! tokenprobe chart add review --under work --tag '#direct'
//! tokenprobe label --by me --prompt <id> --account review --tag '#commit:a1b2'
//! tokenprobe group set release '#commit:a1b2' '#refactor'
//! tokenprobe rows
//! ```
//!
//! # Words
//!
//! - **Call**: one request to the model and its answer, named by the provider's request id.
//! - **Tool call**: one use of a tool the model asked for. It has no tokens of its own; they are on
//!   the call that asked for it.
//! - **Commit a tool call made**: what the session record says the tool call made, on the row of the
//!   tool call: the hash, and how it came about. It is a fact of the record and not a label.
//! - **Account**: what a call is put to. A call has one at most.
//! - **Tag**: a word such as `#commit:a1b2`. A call has any number.
//! - **Chart**: the accounts to choose from, as a tree, with every version kept.
//! - **Group**: a name for some tags, made after the fact.
//! - **Label**: what someone said of a call, a tool call, a prompt, a subagent or a session: an
//!   account, tags, or that one of them is taken back. It is a record, made while the work
//!   happened, or an estimate.
//! - **Rule**: what gives an account where no label does.
//! - **Line of cost**: what a call cost on one ground: `reported` by the provider, worked out from
//!   the public `list` prices of its day, or from a table you registered. A call has an amount or a
//!   reason why not on each. No line is filled from another, and none is a bill.
//!
//! # How it fits together
//!
//! ```text
//! session records ─ import ─┐
//! events ────────── listen ─┼─> core ─> the ledger, one file
//! an agent ──────── mcp ────┤              │
//! you ───────────── label ──┘              v
//!                   charts, groups, rules ─> rows | spans | report
//!
//! tokenprobe ──depends on──> tokenprobe-core
//! ```
//!
//! | module | holds |
//! |---|---|
//! | `reader` | what Claude Code writes and sends, read into facts |
//! | `transcripts`, `links`, `tool_calls`, `made`, `sites`, `skills`, `facts` | what was read, as values of the core |
//! | `repos` | which directory is which repository, as you say it |
//! | `listen` | the receiver of the events |
//! | `mcp`, `labelling` | labels, as an agent and as you give them |
//! | `hook` | what has the agent label every message |
//! | `setup` | what Claude Code is set to, shown, put in and taken out |
//! | `charts`, `ruling`, `pricing` | the commands of the charts, of the rules and of the prices |
//! | `ledger`, `place` | the file, its form and where it is |
//! | `view`, `spans`, `report` | what is written out |
//!
//! The rules of all of it (which label holds, what a chart allows, how the records and the events
//! make one call) are in `tokenprobe-core`, which touches no file, no clock and no network.
//!
//! # Security
//!
//! The session records, the events and what an agent asks of `mcp` are not trusted: an input that
//! cannot be read is kept by its digest and never quoted. `listen` takes connections on the loopback
//! address alone, and refuses a request a page of a browser could have made; any program of this
//! machine can still send it events. No prompt text, tool input or tool output is kept: of the
//! result of a tool call, the hash of a commit it names and how that came about alone, and of the
//! members of its input that say a place (a path, or the command of a shell) the names of
//! worktrees and of repositories alone. The names of the branch and of the worktree a call was made
//! in are kept and written on its row. No path and no command is kept, and neither is what the file
//! of `import --repos` says of the directories: the name you give a repository there is, and stands
//! on the rows.
//!
//! `hook` reads of its input the ids of the session, the prompt and the subagent and whether an
//! account was named, never the message, and keeps beside the ledger, in `<ledger>.hook/`, a file
//! for each session named by its id and holding the id of a prompt; `setup uninstall` removes
//! them. `setup install` and `setup uninstall` alone change what is Claude Code's, after they have
//! shown it and asked.
//!
//! The environment is read for the place of the ledger, by `hook` for whether a person is there
//! (`CLAUDE_CODE_SESSION_ATTENDED`), and by `setup install` and `setup uninstall` for the place of
//! the settings and of the MCP servers of Claude Code (`CLAUDE_CONFIG_DIR`, else the home
//! directory). Of its MCP servers the one named `tokenprobe` alone is looked at.
//!
//! # Compatibility
//!
//! The lines of the ledger and the first line of the rows carry the version of their form.
//! Programs of several versions use one ledger: the version of a line that is read decides nothing.
//! What a newer program adds, an older one passes over and counts apart from damage (`report`, and
//! the last line of the rows), and it uses the rest. The module `ledger` says how an addition is
//! made so that this holds.
//!
//! The release 0.3.0 says of the lines with what was added after it that they cannot be read, though
//! nothing it knows is lost. It stops at a line of a later version of the form, which builds between
//! the releases wrote.
//!
//! The file that carries a chart to another ledger is refused when it has a member this program
//! does not know.
//!
//! # Limitations
//!
//! - Claude Code is the only agent read.
//! - Of the commits tool calls made, those the session record names are known, and no other: one
//!   made with `--quiet`, or whose output was sent elsewhere, is not named, and of several made by
//!   one tool call the first alone is. A row that names none does not say that none was made.
//! - A call made in the main checkout has a branch and no worktree. The name of a worktree is that
//!   of the directory right inside the one that holds the worktrees: of a worktree kept a level
//!   deeper, it is the name of the level between.
//! - A branch or a worktree can be given a name that another had before. The rows do not tell the
//!   two apart.
//! - The skill of a call is the one the session record names on it. The record can stop naming one
//!   while its work goes on, so what a skill cost is at least what the calls that name it cost. The
//!   calls of a subagent name the skill it was started in, and no tool call that loaded it: that
//!   one is on the way over `started_by` of their `run`.
//! - The work a call served is an estimate. A worktree a tool call only read counts as worked on,
//!   and so does one whose path stands in quoted text of a command, where a name with a space is
//!   read up to the space. A path written with a variable or a pattern names none. What follows a `<<` in quoted text of a command is sometimes not
//!   read. A default branch of another name than `main` or `master` is taken for a piece of work.
//! - The repository of the work is told only of the directories `import --repos` names. A repository
//!   inside one of them counts as that one unless it is named itself. A repository that is given
//!   another name, and one inside another that is named later, is two from then on for the calls
//!   that were imported under both: none is chosen for them.
//! - A path that a call only read names its repository all the same. A call that stands in a
//!   worktree and reads files of another repository alone is taken for work on that one.
//! - Of a relative path in a command, the repository is told where a `cd` or a `-C` goes and where the
//!   path names a worktree, and not of other words.
//! - `label --no-tag` takes back the tags a person or an agent gave, and not those tokenprobe gives
//!   of the work a call served and of its repository. These are told from them by what they rest on
//!   (`from`).
//! - `rules set` puts the rules of the file in place of all those before, the ones tokenprobe
//!   provides too.
//! - The events sent while `listen` is not running do not come again: what only they say of a
//!   call is not recovered.
//! - The `list` line is what the tokens cost at the public prices for standard speed and global
//!   routing. What else changes a price (fast mode, a batch, a region, a fee for a search) is not in
//!   it, and neither is a discount or a subscription. A model that is not on the list, as
//!   those no longer offered are not, or a day before its first price there, has none.
//! - `spans` has the reported cost alone. The other lines of cost are on the rows.
//! - The reported cost and the purpose of a call come with the events only; the row of a call
//!   `listen` did not see has `null` for both.
//! - A label an agent gives reaches the rows once an event `listen` receives or the record of its
//!   session tells which call made the tool call that gave it. What started a subagent, and what a prompt
//!   that a finished tool call began goes on from, the records alone say: a call that takes its
//!   label that way has it after the import. So does every label given with a version of the
//!   client whose tool results name no request.
//! - Every command but `hook` and `setup` reads the ledger whole, so a long one makes them slower.
//!   `listen` reads it whole when it starts and then only what is added; it holds the calls in
//!   memory meanwhile. `hook` takes from it the lines of the charts and of the rules alone.
//! - Hooks are not offered on Windows: `setup` writes none there, and `setup install` refuses.
//! - Where no person is there, as in a run by a program, the agent is not held at its stop, so a
//!   message can be left without an account. Where one is, it is held once and no more.
//! - A damaged line of the ledger is passed over, and every command that reads it names the line.
//!   What it held is gone: calls come back when their record is imported again; labels, charts and
//!   rules do not. A version of a chart that follows a lost one is passed over too. `report` and the
//!   last line of the rows count both.
//! - `report` shows what the ledger keeps. The files and directories that could not be read, the
//!   files that were gone, the lines still being written and what was passed over, such as a
//!   response without an id, are said by the `import` that met them only.
//! - So are the file and the line of a record that could not be read, on standard error: the ledger
//!   keeps no path.

mod charts;
mod facts;
mod hook;
mod labelling;
mod ledger;
mod links;
mod listen;
mod made;
mod mcp;
mod place;
mod pricing;
mod reader;
mod report;
mod repos;
mod ruling;
mod setup;
mod sites;
mod skills;
mod spans;
mod system;
mod tool_calls;
mod transcripts;
mod view;

use std::error::Error;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{ArgMatches, Args, CommandFactory, FromArgMatches, Parser, Subcommand};
use tokenprobe_core::app::{self, Brought, Clock, Open, Unseen};
use tokenprobe_core::domain::group::Group;
use tokenprobe_core::domain::label::{Strength, Subject};
use tokenprobe_core::domain::words::{
    AgentId, CallId, GroupName, NotAWord, PromptId, SessionId, ToolCallId, Writer,
};

use charts::ChartArgs;
use labelling::{Asked, tags};
use ledger::LedgerFile;
use pricing::PricesArgs;
use reader::claude_code::TranscriptFiles;
use ruling::RulesArgs;
use system::StartedAt;

type Outcome<T> = Result<T, Box<dyn Error>>;

#[derive(Parser)]
#[command(
    name = "tokenprobe",
    version,
    about = "Label every call with one account and any tags, and write the rows"
)]
struct Cli {
    /// The ledger file. Without it, `tokenprobe/ledger.jsonl` where this platform keeps the data
    /// of programs.
    #[arg(long, env = "TOKENPROBE_LEDGER", value_name = "FILE")]
    ledger: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Keep the calls of the session records below a path. Doing it again adds nothing.
    Import {
        /// A session record (`.jsonl`), or a directory: every record below it is read.
        path: PathBuf,
        /// Which directory is which repository, for the rows to say which one a call worked for: a
        /// JSON list of `{"repo": "acme/demo", "path": "/work/demo"}`. No path is kept. Importing
        /// again with it adds the repositories for the calls that are there.
        #[arg(long, value_name = "FILE")]
        repos: Option<PathBuf>,
    },
    /// Receive the events Claude Code sends while it works, until it is stopped. They say what a
    /// call was for and what it cost, which the session records do not.
    Listen {
        /// The port of this machine to listen on; zero for any that is free.
        #[arg(long, default_value_t = listen::PORT)]
        port: u16,
    },
    /// Write what to set so that Claude Code sends its events, has the tool `label` and has its
    /// agent label every message; or set it (`install`), or take it out again (`uninstall`).
    Setup {
        /// The port `listen` is given.
        #[arg(long, default_value_t = listen::PORT)]
        port: u16,
        #[command(subcommand)]
        action: Option<setup::Action>,
    },
    /// Answer an event of Claude Code on standard input, so that its agent labels every message.
    /// The settings `setup` writes run it; it is not for hand use.
    Hook,
    /// Show, choose or change the charts of accounts. The one tokenprobe provides is used until
    /// another is chosen.
    Chart(ChartArgs),
    /// Show the groups, or say which tags one gathers.
    Group {
        #[command(subcommand)]
        action: GroupAction,
    },
    /// Show the rules that give an account where no label did, or put others in place. Those
    /// tokenprobe provides are asked until then.
    Rules(RulesArgs),
    /// Show the prices the lines of cost are worked out from, or register others as a line of
    /// their own. The public list prices are there from the start.
    Prices(PricesArgs),
    /// Put an account and tags on calls, tool calls, subagents, prompts and sessions, or take them back. All of it is
    /// kept, or none.
    Label(LabelArgs),
    /// Serve the tool `label`, which an agent labels its own work with while it works, over the
    /// Model Context Protocol on standard input and output. What it gives reaches the rows once
    /// an event `listen` receives, or the record of the session at the import, tells which call
    /// asked for the tool call that gave it.
    Mcp,
    /// Show the state of the intake: the calls and the inputs that could not be read, and what is
    /// left without an account. No token and no cost is added up. The files that could not
    /// be read or were gone, the lines still being written and what was passed over are said by
    /// `import` only, when it runs.
    Report,
    /// Write a JSON line for each call, with its tokens and its labels, then one for each tool call
    ///
    /// The first line says how to read the others, and the last how many there are. Give them to the
    /// tools you choose. These are all the fields:
    ///
    /// - row, call, tool_call, session, prompt: what the row is of, by the ids the provider gave
    /// - at, model, purpose: when the call was made, with which model, and what for
    /// - serves: the `prompt` it was made for, `through` which subagents, the prompts that one is
    ///   `continued` from, and the `strength` of that; or why it is not told (`stopped`), and `at`
    ///   which subagent
    /// - run: main, or the subagent: its id (`agent`), its `name`, and the tool call it was
    ///   `started_by`
    /// - asked_by, tool: the call that asked for the tool call, and the name of the tool
    /// - skill: its `name`, and the tool call it was `loaded_by`
    /// - branch, worktree, repo: the names of where the call was made
    /// - work: the piece of work it served: `worktree` or `branch`, `repo`, what that `rests_on`, the
    ///   `prompt` that told of it, and its `strength`; or `several`
    /// - made: the hash of each `commit` the tool call made, and `how`
    /// - tokens: `input`, `output`, `cache_read`, `cache_write`, and `cache_write_split` by lifetime
    ///   (`five_minutes`, `one_hour`)
    /// - costs, reported_cost: on each line of cost the amount (`usd`), or why there is none
    ///   (`absent`); and what the provider reported
    /// - account: its `id`, the names on its `path`, whether it is `retired`, what was named when it
    ///   was given (`given_as`: `chart`, `version`, `account`), its `from` and its `strength`; or why
    ///   there is none (`unlabelled`), with the `chart`, the `rule` or the `field` that says so
    /// - tags, groups: each `tag` with its `from`, and the names of the groups
    /// - received: told of `by` events, records or both; whether records never tell of such a call
    ///   (`never_recorded`); the `differences`, each with its `field`, and what was `said` on which
    ///   `path`, with the `value`; and the other sessions it is `copied_in`
    ///
    /// `from` is what gave an account or a tag, `by` whom and `at` what time: a `label`, with what it
    /// is `on` (`on_id`) and the tool call it was `made_with`; a `rule` of the `rules`, and `when` it
    /// holds (`model`, `agent`, `purpose`); the account a tag is `of`; or the `work`.
    ///
    /// No text of a prompt, no command and no path of this machine is among them. What you write
    /// yourself, such as a tag, stands there as you wrote it.
    #[command(verbatim_doc_comment)]
    Rows,
    /// Write a span of the OpenTelemetry GenAI conventions for each call, a JSON line of OTLP each,
    /// with its labels. It writes them to standard output, for a tool that sends them on.
    Spans,
}

#[derive(Subcommand)]
enum GroupAction {
    /// Every group.
    List,
    /// Say all the tags a group gathers.
    Set { name: String, tags: Vec<String> },
}

#[derive(Args)]
struct LabelArgs {
    /// Who gives the label.
    #[arg(long, value_name = "WRITER")]
    by: String,
    /// A call, by its id. It can be given several times.
    #[arg(long = "call", value_name = "ID")]
    calls: Vec<String>,
    /// A tool call alone: neither the call that asked for it nor a subagent it started.
    #[arg(long = "tool-call", value_name = "ID")]
    tool_calls: Vec<String>,
    /// The calls of a prompt, by its id. It can be given several times.
    #[arg(long = "prompt", value_name = "ID")]
    prompts: Vec<String>,
    /// The calls of a session, by its id. It can be given several times.
    #[arg(long = "session", value_name = "ID")]
    sessions: Vec<String>,
    /// A subagent: its calls, and those of the subagents it started.
    #[arg(long = "agent", value_name = "ID")]
    agents: Vec<String>,
    /// The account to give, by its name in the chart in use.
    #[arg(long, value_name = "ACCOUNT", conflicts_with = "no_account")]
    account: Option<String>,
    /// Take back the account given to it.
    #[arg(long)]
    no_account: bool,
    /// A tag to give. It can be given several times.
    #[arg(long = "tag", value_name = "TAG")]
    tags: Vec<String>,
    /// Take back a tag a person or an agent gave to it. One that tokenprobe gave stays; the rows
    /// tell it by what it rests on (`from`).
    #[arg(long = "no-tag", value_name = "TAG")]
    no_tags: Vec<String>,
    /// The label is given while the work happens. Without it, it is an estimate.
    #[arg(long)]
    record: bool,
}

fn main() -> ExitCode {
    let matches = Cli::command().get_matches();
    let output_only = is_for_its_output(&matches);
    let cli = Cli::from_arg_matches(&matches).unwrap_or_else(|error| error.exit());
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        // The reader of the output has what it wanted (`| head`).
        Err(error) if output_only && error.downcast_ref::<io::Error>().is_some_and(is_closed) => {
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("tokenprobe: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Whether the command does nothing but write out: `rows`, `spans`, `report` and the listings.
fn is_for_its_output(matches: &ArgMatches) -> bool {
    match matches.subcommand() {
        Some(("rows" | "spans" | "report", _)) => true,
        Some(("group" | "rules", action)) => action.subcommand_name() == Some("list"),
        Some(("prices", action)) => matches!(action.subcommand_name(), Some("list" | "show")),
        Some(("chart", action)) => {
            matches!(action.subcommand_name(), Some("all" | "list" | "export"))
        }
        _ => false,
    }
}

fn is_closed(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::BrokenPipe
}

fn run(cli: Cli) -> Outcome<()> {
    // Before anything that can fail: the hook never fails the command.
    if matches!(cli.command, Command::Hook) {
        hook::run(place::of(cli.ledger));
        return Ok(());
    }
    let ledger = &place::of(cli.ledger)?;
    match cli.command {
        Command::Import { path, repos } => import(ledger, &path, repos.as_deref()),
        Command::Listen { port } => listen::run(ledger, port),
        Command::Setup { port, action } => setup::run(ledger, port, action),
        // Answered above.
        Command::Hook => Ok(()),
        Command::Chart(args) => charts::run(&LedgerFile::existing(ledger)?, args),
        Command::Group { action } => group(&LedgerFile::existing(ledger)?, action),
        Command::Rules(args) => ruling::run(&LedgerFile::existing(ledger)?, args),
        Command::Prices(args) => pricing::run(&LedgerFile::existing(ledger)?, args),
        Command::Label(args) => label(&LedgerFile::existing(ledger)?, &args),
        Command::Mcp => Ok(mcp::serve(ledger, io::stdin().lock(), io::stdout().lock())?),
        Command::Report => report::run(&LedgerFile::existing(ledger)?),
        Command::Rows => rows(&LedgerFile::existing(ledger)?),
        Command::Spans => write_spans(&LedgerFile::existing(ledger)?),
    }
}

fn import(ledger: &Path, path: &Path, repos: Option<&Path>) -> Outcome<()> {
    let repos = repos.map(repos::read).transpose()?.unwrap_or_default();
    let at = StartedAt::read().ok_or("the clock of this machine cannot be read")?;
    let transcripts::Read {
        found,
        unread_at,
        links,
        made,
        sites,
        skills,
        worked,
        unfinished,
        without_id,
        error_responses,
        gone,
        blocks_passed_over,
        unused,
        unopened,
    } = transcripts::read(&TranscriptFiles::new(path).naming(repos), at.now())?;
    let ledger = LedgerFile::made(ledger)?;
    let brought = Brought {
        calls: found.calls,
        links,
        made,
        sites,
        skills,
        worked,
        unread: found.unread.clone(),
    };
    let (imported, _) = system::tried(|| {
        app::import(
            Open::default(),
            brought.clone(),
            &ledger,
            &mut ledger.clone(),
        )
    })?;
    let mut out = io::stdout().lock();
    writeln!(
        out,
        "calls: {} new, {} held from the events, {} held already, {} held from another record",
        imported.new, imported.joined, imported.same, imported.again
    )?;
    writeln!(
        out,
        "of the calls added, those on which what was received differs: {}",
        imported.differing
    )?;
    writeln!(out, "links between calls: {} new", imported.links)?;
    writeln!(out, "commits that tool calls made: {} new", imported.made)?;
    writeln!(out, "places calls were made in: {} new", imported.sites)?;
    writeln!(out, "skills calls were made in: {} new", imported.skills)?;
    writeln!(
        out,
        "places that tool calls worked on: {} new",
        imported.worked
    )?;
    writeln!(
        out,
        "lines still being written, left for the next import: {unfinished}"
    )?;
    writeln!(
        out,
        "records that could not be read: {}",
        found.unread.len()
    )?;
    for input in &found.unread {
        writeln!(out, "  {}", input.why)?;
    }
    for (place, why) in &unread_at {
        eprintln!(
            "tokenprobe: {}, line {}, could not be read: {why}",
            place.path.display(),
            place.line
        );
    }
    for (what, count) in [
        (
            "response lines without an id or a usage, no call",
            without_id,
        ),
        (
            "lines that answer a failed request, no call",
            error_responses,
        ),
        ("files gone before they were read", gone),
        (
            "blocks of responses passed over, their form not known",
            blocks_passed_over,
        ),
        ("subagent names that could not be used", unused.agent_names),
        (
            "message addressees that could not be used",
            unused.addressees,
        ),
        ("calls whose way to a prompt could not be used", unused.ways),
        ("commits that could not be used", unused.commits),
        (
            "names of branches and worktrees that could not be used",
            unused.sites,
        ),
        ("names of skills that could not be used", unused.skills),
    ] {
        writeln!(out, "{what}: {count}")?;
    }
    writeln!(out, "files and directories not read: {}", unopened.len())?;
    for failed in &unopened {
        eprintln!(
            "tokenprobe: {} was not read: {}",
            failed.path.display(),
            failed.reason
        );
    }
    if !unopened.is_empty() {
        return Err("some files or directories were not read; the rest was imported".into());
    }
    Ok(())
}

pub(crate) fn spaced<T: ToString>(items: impl Iterator<Item = T>) -> String {
    items
        .map(|item| item.to_string())
        .collect::<Vec<_>>()
        .join(" ")
}

fn group(ledger: &LedgerFile, action: GroupAction) -> Outcome<()> {
    match action {
        GroupAction::List => {
            let (book, _) = app::book(ledger)?;
            let mut out = io::stdout().lock();
            for group in book.groups() {
                writeln!(out, "{}: {}", group.name, spaced(group.tags.iter()))?;
            }
            Ok(())
        }
        GroupAction::Set { name, tags: texts } => {
            let group = Group {
                name: named("the name of the group", GroupName::new(&name))?,
                tags: tags(&texts).map_err(|why| format!("a tag of the group: {why}"))?,
            };
            let kept = system::tried(|| app::group(group.clone(), ledger, &mut ledger.clone()));
            Ok(kept?)
        }
    }
}

/// The word an argument gives, or why it gives none, with the name of the argument.
fn named<T>(argument: &str, word: Result<T, NotAWord>) -> Outcome<T> {
    word.map_err(|why| format!("{argument}: {why}").into())
}

/// Refuses to give a tag and take it back at once.
fn not_both(given: &[String], taken: &[String]) -> Outcome<()> {
    let given = tags(given).map_err(|why| format!("--tag: {why}"))?;
    let taken = tags(taken).map_err(|why| format!("--no-tag: {why}"))?;
    match given.intersection(&taken).next() {
        None => Ok(()),
        Some(tag) => Err(format!(
            "the tag {tag} is both given with --tag and taken back with --no-tag; nothing was kept"
        )
        .into()),
    }
}

fn label(ledger: &LedgerFile, args: &LabelArgs) -> Outcome<()> {
    not_both(&args.tags, &args.no_tags)?;
    let mut subjects = Vec::new();
    for id in &args.calls {
        subjects.push(Subject::Call(named("--call", CallId::new(id))?));
    }
    for id in &args.tool_calls {
        subjects.push(Subject::ToolCall(named(
            "--tool-call",
            ToolCallId::new(id),
        )?));
    }
    for id in &args.agents {
        subjects.push(Subject::Agent(named("--agent", AgentId::new(id))?));
    }
    for id in &args.prompts {
        subjects.push(Subject::Prompt(named("--prompt", PromptId::new(id))?));
    }
    for id in &args.sessions {
        subjects.push(Subject::Session(named("--session", SessionId::new(id))?));
    }
    let asked = Asked {
        account: args.account.clone(),
        no_account: args.no_account,
        tags: args.tags.clone(),
        no_tags: args.no_tags.clone(),
    };
    let strength = if args.record {
        Strength::Record
    } else {
        Strength::Estimate
    };
    let by = named("--by", Writer::new(&args.by))?;
    let given = labelling::give(ledger, &subjects, &asked, &by, strength, Unseen::Refused)?;
    writeln!(
        io::stdout(),
        "labels: {} new, {} held already",
        given.new,
        given.already
    )?;
    Ok(())
}

fn rows(ledger: &LedgerFile) -> Outcome<()> {
    let sorted = app::sorted(ledger)?;
    let mut out = io::BufWriter::new(io::stdout().lock());
    writeln!(out, "{}", view::header(&sorted.book))?;
    for row in &sorted.rows {
        writeln!(out, "{}", view::row(row, &sorted.book))?;
    }
    writeln!(out, "{}", view::end(&sorted))?;
    out.flush()?;
    Ok(())
}

fn write_spans(ledger: &LedgerFile) -> Outcome<()> {
    let spans = spans::spans(&app::sorted(ledger)?)?;
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in &spans.lines {
        writeln!(out, "{line}")?;
    }
    out.flush()?;
    if spans.without_time > 0 {
        let count = spans.without_time;
        eprintln!("tokenprobe: calls that have no time and are no span: {count}");
    }
    Ok(())
}
