//! `tokenprobe`: every call of agent work is a line of a ledger, labelled with one account and any
//! number of tags. The rows are written for another tool to group and add up.
//!
//! ```text
//! tokenprobe setup
//! tokenprobe import <directory of the session records>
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
//! - **Account**: what a call is put to. A call has one at most.
//! - **Tag**: a word such as `#commit:a1b2`. A call has any number.
//! - **Chart**: the accounts to choose from, as a tree, with every version kept.
//! - **Group**: a name for some tags, made after the fact.
//! - **Label**: what someone said of a call, a tool call, a prompt, a subagent or a session: an
//!   account, tags, or that one of them is taken back. It is a record, made while the work
//!   happened, or an estimate.
//! - **Rule**: what gives an account where no label does.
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
//! | `transcripts`, `links`, `tool_calls`, `facts` | what was read, as values of the core |
//! | `listen` | the receiver of the events |
//! | `mcp`, `labelling` | labels, as an agent and as you give them |
//! | `charts`, `ruling` | the commands of the charts and of the rules |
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
//! machine can still send it events. No prompt text, tool input or tool output is kept. The
//! environment is read for the place of the ledger only.
//!
//! # Compatibility
//!
//! The lines of the ledger and the first line of the rows carry the version of their form. A ledger
//! with a line of a form this program does not know is refused, not read in part.
//!
//! # Limitations
//!
//! - Claude Code is the only agent read.
//! - The cost and the purpose of a call come with the events only; the row of a call `listen` did
//!   not see has `null` for both.
//! - A label an agent gives reaches the rows once the record of its session is imported.
//! - Every command reads the ledger whole, so a long one makes them slower. `listen` reads it whole
//!   when it starts and then only what is added; it holds the calls in memory meanwhile.
//! - A damaged line of the ledger is passed over, and every command that reads it names the line.
//!   What it held is gone: calls come back when their record is imported again; labels, charts and
//!   rules do not. A version of a chart that follows a lost one is passed over too. `report` and the
//!   last line of the rows count both.

mod charts;
mod facts;
mod labelling;
mod ledger;
mod links;
mod listen;
mod mcp;
mod place;
mod reader;
mod report;
mod ruling;
mod setup;
mod spans;
mod system;
mod tool_calls;
mod transcripts;
mod view;

use std::error::Error;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use tokenprobe_core::app::{self, Clock, Open};
use tokenprobe_core::domain::group::Group;
use tokenprobe_core::domain::label::{Strength, Subject};
use tokenprobe_core::domain::words::{
    AgentId, CallId, GroupName, PromptId, SessionId, ToolCallId, Writer,
};

use charts::ChartArgs;
use labelling::{Asked, tags};
use ledger::LedgerFile;
use ruling::RulesArgs;
use system::StartedAt;

type Outcome<T> = Result<T, Box<dyn Error>>;

#[derive(Parser)]
#[command(
    name = "tokenprobe",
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
    Import { path: PathBuf },
    /// Receive the events Claude Code sends while it works, until it is stopped. They say what a
    /// call was for and what it cost, which the session records do not.
    Listen {
        /// The port of this machine to listen on; zero for any that is free.
        #[arg(long, default_value_t = listen::PORT)]
        port: u16,
    },
    /// Write what to set so that Claude Code sends its events and has the tool `label`.
    Setup {
        /// The port `listen` is given.
        #[arg(long, default_value_t = listen::PORT)]
        port: u16,
    },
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
    /// Put an account and tags on calls, tool calls, subagents, prompts and sessions, or take them back. All of it is
    /// kept, or none.
    Label(LabelArgs),
    /// Serve the tool `label`, which an agent labels its own work with while it works, over the
    /// Model Context Protocol on standard input and output. What it gives reaches the rows once
    /// the record of the session is imported.
    Mcp,
    /// Show the state of the intake: the calls and the inputs that could not be read, and what is
    /// left without an account. No token and no cost is added up.
    Report,
    /// Write a JSON line for each call, with its tokens, its account, its tags and its groups, then
    /// one for each tool call, with the call that asked for it.
    Rows,
    /// Write a span of the OpenTelemetry GenAI conventions for each call, a JSON line of OTLP each,
    /// with its labels. It sends nothing.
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
    #[arg(long = "call", value_name = "ID")]
    calls: Vec<String>,
    /// A tool call alone: neither the call that asked for it nor a subagent it started.
    #[arg(long = "tool-call", value_name = "ID")]
    tool_calls: Vec<String>,
    #[arg(long = "prompt", value_name = "ID")]
    prompts: Vec<String>,
    #[arg(long = "session", value_name = "ID")]
    sessions: Vec<String>,
    /// A subagent: its calls, and those of the subagents it started.
    #[arg(long = "agent", value_name = "ID")]
    agents: Vec<String>,
    #[arg(long, value_name = "ACCOUNT", conflicts_with = "no_account")]
    account: Option<String>,
    /// Take back the account given to it.
    #[arg(long)]
    no_account: bool,
    #[arg(long = "tag", value_name = "TAG")]
    tags: Vec<String>,
    /// Take back a tag given to it.
    #[arg(long = "no-tag", value_name = "TAG")]
    no_tags: Vec<String>,
    /// The label is given while the work happens. Without it, it is an estimate.
    #[arg(long)]
    record: bool,
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        // The reader of the rows has what it wanted (`| head`).
        Err(error) if error.downcast_ref::<io::Error>().is_some_and(is_closed) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("tokenprobe: {error}");
            ExitCode::FAILURE
        }
    }
}

fn is_closed(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::BrokenPipe
}

fn run(cli: Cli) -> Outcome<()> {
    let ledger = &place::of(cli.ledger)?;
    match cli.command {
        Command::Import { path } => import(ledger, &path),
        Command::Listen { port } => listen::run(ledger, port),
        Command::Setup { port } => setup::run(ledger, port),
        Command::Chart(args) => charts::run(&LedgerFile::existing(ledger)?, args),
        Command::Group { action } => group(&LedgerFile::existing(ledger)?, action),
        Command::Rules(args) => ruling::run(&LedgerFile::existing(ledger)?, args),
        Command::Label(args) => label(&LedgerFile::existing(ledger)?, &args),
        Command::Mcp => Ok(mcp::serve(ledger, io::stdin().lock(), io::stdout().lock())?),
        Command::Report => report::run(&LedgerFile::existing(ledger)?),
        Command::Rows => rows(&LedgerFile::existing(ledger)?),
        Command::Spans => write_spans(&LedgerFile::existing(ledger)?),
    }
}

fn import(ledger: &Path, path: &Path) -> Outcome<()> {
    let at = StartedAt::read().ok_or("the clock of this machine cannot be read")?;
    let transcripts::Read {
        found,
        links,
        unfinished,
    } = transcripts::read(path, at.now())?;
    let ledger = LedgerFile::made(ledger)?;
    let (imported, _) = system::tried(|| {
        let (found, links) = (found.clone(), links.clone());
        app::import(
            Open::default(),
            found.calls,
            links,
            found.unread,
            &ledger,
            &mut ledger.clone(),
        )
    })?;
    let mut out = io::stdout().lock();
    writeln!(
        out,
        "calls: {} new, {} held from the events, {} held already, {} that differ from what is held",
        imported.new, imported.joined, imported.same, imported.differing
    )?;
    writeln!(out, "links between calls: {} new", imported.links)?;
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
                name: GroupName::new(&name)?,
                tags: tags(&texts)?,
            };
            let kept = system::tried(|| app::group(group.clone(), ledger, &mut ledger.clone()));
            Ok(kept?)
        }
    }
}

fn label(ledger: &LedgerFile, args: &LabelArgs) -> Outcome<()> {
    let mut subjects = Vec::new();
    for id in &args.calls {
        subjects.push(Subject::Call(CallId::new(id)?));
    }
    for id in &args.tool_calls {
        subjects.push(Subject::ToolCall(ToolCallId::new(id)?));
    }
    for id in &args.agents {
        subjects.push(Subject::Agent(AgentId::new(id)?));
    }
    for id in &args.prompts {
        subjects.push(Subject::Prompt(PromptId::new(id)?));
    }
    for id in &args.sessions {
        subjects.push(Subject::Session(SessionId::new(id)?));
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
    let by = Writer::new(&args.by)?;
    let given = labelling::give(ledger, &subjects, &asked, &by, strength)?;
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
