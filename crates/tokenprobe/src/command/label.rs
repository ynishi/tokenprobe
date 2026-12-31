//! `label`: an account and tags by hand, or by an agent that has no tool for it.
//!
//! ```text
//! ids, an account by its name, tags ─> Wanted ─> the use case ─> how many are new
//!                                                      └─ not --record ─> the calls nothing told of
//! ```
//!
//! Giving a label touches the charts and the labels alone, so one that is given goes on also while
//! the calls are being written, or cannot be read. An id nothing told of yet is no reason to refuse:
//! the label waits for it. Afterwards the ids given with `--call` that nothing told of are named, so
//! that a slip is seen; a label given while the work happens (`--record`) always comes before.
//!
//! An account that does not hold, since another was stated on the same subject, is kept and said, with
//! what to do. One that was stated on what the subject belongs to, such as the prompt of a call, is not
//! looked for: that takes the calls.

use std::collections::BTreeSet;
use std::error::Error;
use std::io::{self, Write};
use std::path::Path;
use std::time::Instant;

use clap::Args;
use tokenprobe_core::app;
use tokenprobe_core::app::label::{AccountAsked, Labelled, Wanted};
use tokenprobe_core::app::stopped::Stopped;
use tokenprobe_core::domain::chart::Account;
use tokenprobe_core::domain::evidence::Strength;
use tokenprobe_core::domain::label::Subject;
use tokenprobe_core::domain::tag::{NotATag, Tag};
use tokenprobe_core::domain::words::{
    AgentId, CallId, NotAWord, PromptId, SessionId, ToolCallId, Writer,
};
use tokenprobe_core::ports::CallRepository;
use tokenprobe_store::{Step, Store};

use crate::Outcome;
use crate::system::{self, LOCK_WAIT, NewIds, SystemClock, tried};
use crate::taking::{TakenIn, Taking};

#[derive(Args)]
pub struct LabelArgs {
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
    /// The label is given while the work happens. Without it, it is an estimate, and the calls
    /// that nothing told of yet are named: their label waits for them.
    #[arg(long)]
    record: bool,
    /// The account puts right one that was given by mistake: it holds also where another was given
    /// while the work happened. Without it, and without `--record`, an account gives way to such a
    /// one. An account says what the work was meant to be; what came of it is a tag (`--tag`).
    #[arg(long, conflicts_with = "record")]
    correct: bool,
}

pub fn run(ledger: &Path, args: LabelArgs) -> Outcome<()> {
    let tags = tags(&args.tags).map_err(|why| format!("--tag: {why}"))?;
    let no_tags = self::tags(&args.no_tags).map_err(|why| format!("--no-tag: {why}"))?;
    if let Some(tag) = tags.intersection(&no_tags).next() {
        return Err(format!(
            "the tag {tag} is both given with --tag and taken back with --no-tag; nothing was kept"
        )
        .into());
    }
    let mut calls = BTreeSet::new();
    for id in &args.calls {
        calls.insert(word("--call", CallId::new(id))?);
    }
    let mut on: BTreeSet<Subject> = calls.iter().cloned().map(Subject::Call).collect();
    for id in &args.tool_calls {
        on.insert(Subject::ToolCall(word("--tool-call", ToolCallId::new(id))?));
    }
    for id in &args.agents {
        on.insert(Subject::Agent(word("--agent", AgentId::new(id))?));
    }
    for id in &args.prompts {
        on.insert(Subject::Prompt(word("--prompt", PromptId::new(id))?));
    }
    for id in &args.sessions {
        on.insert(Subject::Session(word("--session", SessionId::new(id))?));
    }
    let account = match args.account {
        Some(name) => AccountAsked::Name(name),
        None if args.no_account => AccountAsked::TakeBack,
        None if args.correct => {
            return Err(
                "--correct puts an account right: give it with --account, or take it back with \
                 --no-account; nothing was kept"
                    .into(),
            );
        }
        None => AccountAsked::Nothing,
    };
    let wanted = Wanted {
        on,
        account,
        corrects: args.correct,
        tags,
        no_tags,
    };
    let strength = if args.record {
        Strength::Record
    } else {
        Strength::Estimate
    };
    let by = word("--by", Writer::new(&args.by))?;
    let store = system::store(ledger);
    let given = give(&store, &wanted, &by, strength)?;
    writeln!(io::stdout(), "{}", said_of(given))?;
    if given.outweighed > 0 {
        // The label is kept: that no one reads this is no reason to fail.
        let _ = writeln!(
            io::stderr(),
            "tokenprobe: the account is kept and does not hold on {} of the subjects: another one \
             was given there while the work happened, or to put one right. If that one is a mistake, \
             give the account again with --correct; to say what came of the work, give a tag (--tag)",
            given.outweighed
        );
    }
    if !args.record && !calls.is_empty() {
        name_the_unheard(&store, &calls);
    }
    Ok(())
}

/// Gives all of what is asked to every subject, or none of it.
pub fn give(
    store: &Store,
    wanted: &Wanted,
    by: &Writer,
    strength: Strength,
) -> Result<Labelled, Box<dyn Error>> {
    let clock = SystemClock::started()?;
    let given = tried(|| {
        let (wanted, by) = (wanted.clone(), by.clone());
        app::label::give(
            wanted,
            by,
            strength,
            &clock,
            &store.charts(),
            &mut NewIds,
            &mut store.labels(),
        )
    });
    Ok(given?)
}

/// What is said of labels that were given.
pub fn said_of(given: Labelled) -> String {
    let Labelled { new, already, .. } = given;
    format!("labels: {new} new, {already} held already")
}

/// Names the calls nothing told of. The labels are kept, so nothing that goes wrong here fails the
/// command.
fn name_the_unheard(store: &Store, calls: &BTreeSet<CallId>) {
    let said = match unheard(store, calls) {
        Ok(ids) if ids.is_empty() => return,
        Ok(ids) => {
            let ids: Vec<&str> = ids.iter().map(CallId::as_str).collect();
            format!(
                "nothing told of these calls yet, and their labels wait for it: {}",
                ids.join(", ")
            )
        }
        Err(why) => {
            format!("the labels are kept; whether anything told of the calls is not known: {why}")
        }
    };
    // That no one reads it is no reason to stop.
    let _ = writeln!(io::stderr(), "tokenprobe: {said}");
}

/// Those of these calls nothing told of. None are named while an older ledger, or what `listen`
/// received, may tell of them and is not all taken in.
fn unheard(store: &Store, calls: &BTreeSet<CallId>) -> Result<BTreeSet<CallId>, Stopped> {
    let not_told = || -> Result<BTreeSet<CallId>, Stopped> {
        let held = store.calls().held(calls)?;
        let told = held.iter().filter(|call| call.is_told());
        let told: BTreeSet<&CallId> = told.map(|call| call.id()).collect();
        Ok(calls
            .iter()
            .filter(|id| !told.contains(id))
            .cloned()
            .collect())
    };
    let first = not_told()?;
    if first.is_empty() {
        return Ok(first);
    }
    // Where there is no older ledger, nothing of one is left. One that cannot be looked at fails.
    if store.migration().step()? == Step::More {
        return Ok(BTreeSet::new());
    }
    let until = Instant::now() + LOCK_WAIT;
    match Taking::default().take_in(store, || Some(until)) {
        TakenIn::All | TakenIn::Unknown { .. } => not_told(),
        TakenIn::Left { .. } => Ok(BTreeSet::new()),
    }
}

/// The word an argument gives, or why it gives none, with the name of the argument.
pub fn word<T>(argument: &str, word: Result<T, NotAWord>) -> Outcome<T> {
    word.map_err(|why| format!("{argument}: {why}").into())
}

/// The texts as tags.
pub fn tags(texts: &[String]) -> Result<BTreeSet<Tag>, NotATag> {
    texts.iter().map(|text| Tag::new(text)).collect()
}

/// An account as an agent reads it: its name, and what belongs to it.
pub fn said(account: &Account) -> String {
    match account.description() {
        Some(what) => format!("{} ({what})", account.name()),
        None => account.name().to_string(),
    }
}
