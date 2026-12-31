//! `hook`: what Claude Code runs at its events, so that its agent labels every message. The
//! settings name it (`setup`); it reads one event on standard input and answers on standard output.
//!
//! ```text
//! the input ─> one event
//!   a prompt ────> the accounts offered ─> the agent: "this has no label yet"
//!              ├─> the prompts before it ─> the agent: "these have no account either"
//!              └─> is `listen` there? ───> the user: what is lost, and what to run
//!   a subagent ──> where it began is kept ─> the accounts offered ─> the subagent: as above
//!   a `label` ───> where it was made is kept ─> it was the agent's own, for a subagent or without an
//!                  account, and the prompt has none ─> the agent: "not this one yet"
//!   the stop ────> a person is there, the prompt or one before it has no account, the first time
//!                  ─> held
//!   any other ───> no answer
//! ```
//!
//! Whether a prompt has an account is asked of the labels themselves (`has_account`), so one given
//! with the command counts as one given with the tool.
//!
//! A prompt that is interrupted before its label comes to no stop, and for one that begins with the
//! output of a command the user ran the client runs no hook at a message. So the next message looks
//! back, and so does its stop: the calls of the session say which prompts there were, and the labels
//! on them and the rules which have no account (`rows::without_an_account`). What goes on from an
//! earlier prompt is asked for as every message is, though its rows can take the account of that one.
//! A label that is given so is an estimate: the work is over by then. How long the user waits hangs on
//! the calls of the session, and not on those of others.
//!
//! What is read of the input is what [`crate::adapters::claude_code::hook`] says: no prompt, no result of a
//! tool and no path. What is kept is ids alone: the prompt a subagent began in, and what a tool call
//! that gave a label was made in. How `listen` is asked for is in `listen::who`.
//!
//! The hook always exits with success and never drops a message. What it could not do (an input it
//! cannot take, a file of the store it cannot read) is a line on standard error; the rest of the
//! event is answered all the same, and the agent is not held for what cannot be told. See to the
//! file the line names.

pub mod say;

use std::error::Error;
use std::ffi::OsStr;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::adapters::claude_code::hook::{
    ATTENDED, Answer, Happened, Input, Labelled, On, ToAgent, Within,
};
use crate::adapters::claude_code::provider::never_recorded;
use crate::adapters::claude_code::settings::wanted::{Wanted, Work};
use crate::store::Store;
use tokenprobe_core::app::{intake, label, rows};
use tokenprobe_core::domain::chart::Account;
use tokenprobe_core::domain::words::{Moment, PromptId};
use tokenprobe_core::ports::Clock;

use crate::listen::who;
use crate::setup;
use crate::system::SystemClock;

/// How long the lock of a file is waited for: the user waits as long.
const LOCK_WAIT: Duration = Duration::from_secs(2);
/// How far back the messages without an account are looked for, in nanoseconds: a day. Those of a
/// session that is gone on with later are not asked for again.
const BEFORE: i64 = 24 * 60 * 60 * 1_000_000_000;
/// How many messages before this one are looked at. So a session from before the hooks were set, with
/// many that have no account, does not hold the agent for each of them.
const LAST: usize = 3;

type Outcome<T> = Result<T, Box<dyn Error>>;

/// Answers the event on standard input. Nothing that fails here fails the command.
pub fn run(ledger: Result<PathBuf, Box<dyn Error>>, port: u16) {
    or_said(ledger.and_then(|ledger| hooked(&ledger, port, io::stdin().lock(), io::stdout())));
}

/// What was done; a failure is said, and there is nothing then.
fn or_said<T>(done: Outcome<T>) -> Option<T> {
    match done {
        Ok(done) => Some(done),
        Err(why) => {
            // That no one reads it is no reason to stop.
            let _ = writeln!(io::stderr(), "tokenprobe: hook: {why}");
            None
        }
    }
}

fn hooked(ledger: &Path, port: u16, mut from: impl Read, mut to: impl Write) -> Outcome<()> {
    let mut text = String::new();
    from.read_to_string(&mut text)?;
    let input = Input::read(&text)?;
    if input.happened == Happened::Other {
        return Ok(());
    }
    for (member, why) in &input.unused {
        or_said::<()>(Err(format!(
            "`{member}` of the input cannot be used: {why}"
        )
        .into()));
    }
    let hook = Hook {
        store: Store::of(ledger, LOCK_WAIT),
        wanted: or_said(setup::wanted(ledger, port)),
        port,
    };
    let attended = attended(std::env::var_os(ATTENDED.0).as_deref());
    if let Some(answer) = hook.answer(&input, attended).written()? {
        writeln!(to, "{answer}")?;
    }
    Ok(())
}

/// Whether a person is there, by what the variable of Claude Code holds.
fn attended(held: Option<&OsStr>) -> bool {
    held.is_some_and(|held| held == ATTENDED.1)
}

/// What an event is answered with.
struct Hook {
    store: Store,
    /// None when a path is no text: then no command can be named.
    wanted: Option<Wanted>,
    port: u16,
}

impl Hook {
    fn answer(&self, input: &Input, attended: bool) -> Answer {
        let prompt = input.prompt.as_ref();
        match &input.happened {
            Happened::Prompt => Answer {
                agent: self.accounts().map(|accounts| {
                    let command = self.command(prompt.map(Work::Prompt));
                    let before = self.before(input);
                    let text = say::of_a_prompt(command.as_deref(), &before, &accounts);
                    ToAgent::Tell(On::Prompt, text)
                }),
                user: self.notice(),
            },
            Happened::SubagentStart { agent } => {
                if let Some((agent, prompt)) = input.began() {
                    let began = intake::began(agent, prompt, &mut self.store.subagents());
                    or_said(began.map_err(Box::from));
                }
                to_agent(self.accounts().map(|accounts| {
                    let command = self.command(agent.as_ref().map(Work::Agent));
                    let text = say::of_a_subagent(command.as_deref(), &accounts);
                    ToAgent::Tell(On::SubagentStart, text)
                }))
            }
            Happened::Labelled(labelled) => {
                if let Some((tool_call, made_in)) = input.placed() {
                    let placed = label::placed(tool_call, made_in, &mut self.store.labels());
                    or_said(placed.map_err(Box::from));
                }
                let asks = may_miss(labelled) && self.lacks_an_account(prompt);
                to_agent(asks.then(|| ToAgent::Tell(On::ToolDone, say::missed(labelled.agent))))
            }
            Happened::Stop { held_before } => {
                if !attended || *held_before {
                    return Answer::default();
                }
                let command = self.command(prompt.map(Work::Prompt));
                let before = match self.accounts() {
                    Some(_) => self.before(input),
                    None => Vec::new(),
                };
                let held = say::held(self.lacks_an_account(prompt), command.as_deref(), &before);
                to_agent(held.map(ToAgent::Hold))
            }
            Happened::Other => Answer::default(),
        }
    }

    /// The accounts offered; none when there is not one, or they cannot be read.
    fn accounts(&self) -> Option<Vec<Account>> {
        let (charts, rules) = (self.store.charts(), self.store.rules());
        let offered = label::offered(&never_recorded(), &charts, &rules);
        or_said(offered.map_err(Box::from)).filter(|accounts| !accounts.is_empty())
    }

    /// The last prompts of the session before this one that have no account, each with the command that
    /// gives it one. None where no command can be named: the tool labels the prompt it is called in.
    /// What `listen` received and is not in the calls yet is left for the next message.
    fn before(&self, input: &Input) -> Vec<(PromptId, String)> {
        let (Some(session), Some(wanted)) = (&input.session, &self.wanted) else {
            return Vec::new();
        };
        let found = || -> Outcome<Vec<PromptId>> {
            let now = SystemClock::started()?.now().nanos();
            Ok(rows::without_an_account(
                session,
                Moment::at(now.saturating_sub(BEFORE)),
                input.prompt.as_ref(),
                LAST,
                &self.store.calls(),
                &self.store.charts(),
                &self.store.labels(),
                &self.store.rules(),
            )?)
        };
        let prompts = or_said(found()).unwrap_or_default().into_iter();
        let with_command = |prompt: PromptId| {
            let command = wanted.label_command(Work::Earlier(&prompt));
            (prompt, command)
        };
        prompts.map(with_command).collect()
    }

    /// Whether a prompt has no account and could have one. Not so when either cannot be told.
    fn lacks_an_account(&self, prompt: Option<&PromptId>) -> bool {
        let Some(prompt) = prompt else {
            return false;
        };
        let has = label::has_account(prompt, &self.store.labels());
        or_said(has.map_err(Box::from)) == Some(false) && self.accounts().is_some()
    }

    /// The command that gives this work its label, up to the name of the account.
    fn command(&self, work: Option<Work<'_>>) -> Option<String> {
        Some(self.wanted.as_ref()?.label_command(work?))
    }

    /// What to tell the user when nothing receives the events.
    fn notice(&self) -> Option<String> {
        let line = &self.wanted.as_ref()?.line;
        let answered = who::ask(self.port, self.store.path());
        who::notice(answered, self.port, line).map(|text| format!("tokenprobe: {text}"))
    }
}

fn to_agent(agent: Option<ToAgent>) -> Answer {
    Answer { agent, user: None }
}

/// Whether this is a label the agent gave that can have left its own work without an account. One a
/// subagent gave is not asked about: the one who would be told is that subagent.
fn may_miss(labelled: &Labelled) -> bool {
    labelled.within == Within::Main && (labelled.agent || !labelled.account)
}
