//! `hook`: what Claude Code, Codex and the Antigravity CLI run at their events, so that their agent
//! labels every message. The settings name it (`setup`), with whose it is (`--for`); it reads one
//! event on standard input and answers on standard output.
//!
//! ```text
//! the input ─> what `listen` is sent, then one event
//!   a tool call about to run, or an end, of Codex ─> its ids and its directory ─> `listen`; no answer
//!   before a model call, of the Antigravity CLI ─> the ids, the step and the directory ─> `listen`
//!        the first one of a go ─> the agent, as at a prompt; a subagent only while it has no account
//!   after a tool call, of the Antigravity CLI ─> what started a subagent or sent one a message
//!                                               ─> `listen`; no answer
//!              └─ a hook that lacks what is read ─> the name of the member ─> `listen`, which
//!                 counts it, and a line on standard error; no answer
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
//! What is read of the input is what the module of the agent says: no prompt and no result of a tool.
//! What is kept is ids alone: the prompt a subagent began in, and what a tool call that gave a label
//! was made in. A directory is read of a hook of a place alone, sent to `listen` and not kept; for a
//! hook that answers the agent nothing no file of the ledger is opened, and what cannot be sent is not
//! written there instead. Of the Antigravity CLI the one id in the result of the tool that starts a
//! subagent is read as well (ADR-188). How `listen` is asked for, and sent to, is in `listen::who`.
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

use crate::adapters::shared::hook::{
    Answer, Happened, Input, Labelled, On, ToAgent, ToListen, Within,
};
use crate::adapters::{self, Hooked};
use crate::labelling::{Labelling, Work};
use crate::store::Store;
use tokenprobe_core::app::{intake, label, rows};
use tokenprobe_core::domain::chart::Account;
use tokenprobe_core::domain::label::Placed;
use tokenprobe_core::domain::words::{AgentId, Moment, PromptId};
use tokenprobe_core::ports::Clock;

use crate::listen::{program, who};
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

/// Answers the event of `agent` on standard input. Nothing that fails here fails the command.
pub fn run(ledger: Result<PathBuf, Box<dyn Error>>, port: u16, agent: Hooked) {
    let done =
        ledger.and_then(|ledger| hooked(&ledger, port, agent, io::stdin().lock(), io::stdout()));
    or_said(done);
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

fn hooked(
    ledger: &Path,
    port: u16,
    agent: Hooked,
    mut from: impl Read,
    mut to: impl Write,
) -> Outcome<()> {
    let mut text = String::new();
    from.read_to_string(&mut text)?;
    let heard = agent.heard(&text)?;
    // What `listen` is sent goes first, and what cannot be sent stops no answer. Neither the ledger
    // nor a chart is read for it: such a hook runs at every tool call or model call.
    if let Some(sent) = heard.sent {
        or_said(deliver(port, agent, sent));
    }
    let Some(input) = heard.event else {
        return Ok(());
    };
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
        labelling: or_said(labelling(ledger)),
        port,
        agent,
    };
    // Of an agent that does not say whether a person is there, none is taken to be.
    let attended = agent
        .attended()
        .is_some_and(|(variable, set)| attended(std::env::var_os(variable).as_deref(), set));
    if let Some(answer) = agent.written(&hook.answer(&input, attended))? {
        writeln!(to, "{answer}")?;
    }
    Ok(())
}

/// Sends `listen` what it is to have of a hook.
fn deliver(port: u16, agent: Hooked, sent: ToListen) -> Outcome<()> {
    let ToListen { body, lacks } = sent;
    let answered = who::send(port, agent.place_path(), &body);
    let Some(lacks) = lacks else {
        // Of the other two it is a place alone that is sent.
        let what = match agent {
            Hooked::Antigravity => "the hook",
            Hooked::ClaudeCode | Hooked::Codex => "the place",
        };
        return answered
            .map_err(|why| format!("`listen` did not answer that it took {what}: {why}").into());
    };
    // A client shows no one what a hook that succeeds says, so `listen` is told as well.
    let said =
        format!("a hook could not be read: `{lacks}` of the input is missing or cannot be used");
    Err(match answered {
        Ok(()) => said.into(),
        Err(why) => format!("{said}; `listen` did not answer that it took that: {why}").into(),
    })
}

/// The program as it was started and the ledger, to name the commands of.
fn labelling(ledger: &Path) -> Outcome<Labelling> {
    let program = program::started()?;
    let ledger = std::path::absolute(ledger)?;
    Ok(Labelling::of(&program, &ledger)?)
}

/// Whether a person is there, by what the variable of Claude Code holds.
fn attended(held: Option<&OsStr>, set: &str) -> bool {
    held.is_some_and(|held| held == set)
}

/// What an event is answered with.
struct Hook {
    store: Store,
    /// None when a path is no text: then no command can be named.
    labelling: Option<Labelling>,
    port: u16,
    /// Whose agent is told.
    agent: Hooked,
}

impl Hook {
    fn answer(&self, input: &Input, attended: bool) -> Answer {
        let prompt = input.prompt.as_ref();
        match &input.happened {
            Happened::Prompt => Answer {
                agent: self.accounts().map(|accounts| {
                    let command = self.command(prompt.map(Work::Prompt));
                    let before = self.before(input);
                    let text = say::of_a_prompt(self.agent, command.as_deref(), &before, &accounts);
                    ToAgent::Tell(On::Prompt, text)
                }),
                user: self.notice(),
            },
            Happened::SubagentStart { agent } => {
                if let Some((agent, prompt)) = input.began() {
                    let began = intake::began(agent, prompt, &mut self.store.subagents());
                    or_said(began.map_err(Box::from));
                }
                to_agent(self.of_a_subagent(agent.as_ref()))
            }
            // A label of a subagent covers all of it, so one that has its account is asked no more.
            Happened::SubagentGo { agent } => {
                let work = Placed::InAgent(agent.clone());
                let asks = self.lacks_an_account(Some(work));
                to_agent(asks.then(|| self.of_a_subagent(Some(agent))).flatten())
            }
            Happened::Labelled(labelled) => {
                if let Some((tool_call, made_in)) = input.placed() {
                    let placed = label::placed(tool_call, made_in, &mut self.store.labels());
                    or_said(placed.map_err(Box::from));
                }
                let asks = may_miss(labelled) && self.lacks_an_account(of_prompt(prompt));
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
                let lacks = self.lacks_an_account(of_prompt(prompt));
                let held = say::held(lacks, command.as_deref(), &before);
                to_agent(held.map(ToAgent::Hold))
            }
            Happened::Other => Answer::default(),
        }
    }

    /// The accounts offered; none when there is not one, or they cannot be read.
    fn accounts(&self) -> Option<Vec<Account>> {
        let (charts, rules) = (self.store.charts(), self.store.rules());
        let offered = label::offered(&adapters::around_the_work(), &charts, &rules);
        or_said(offered.map_err(Box::from)).filter(|accounts| !accounts.is_empty())
    }

    /// The last prompts of the session before this one that have no account, each with the command that
    /// gives it one. None where no command can be named: the tool labels the prompt it is called in.
    /// What `listen` received and is not in the calls yet is left for the next message.
    fn before(&self, input: &Input) -> Vec<(PromptId, String)> {
        let (Some(session), Some(labelling)) = (&input.session, &self.labelling) else {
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
            let command = labelling.label_command(Work::Earlier(&prompt));
            (prompt, command)
        };
        prompts.map(with_command).collect()
    }

    /// What a subagent is told; none when there are no accounts to name.
    fn of_a_subagent(&self, agent: Option<&AgentId>) -> Option<ToAgent> {
        self.accounts().map(|accounts| {
            let command = self.command(agent.map(Work::Agent));
            let text = say::of_a_subagent(self.agent, command.as_deref(), &accounts);
            ToAgent::Tell(On::SubagentStart, text)
        })
    }

    /// Whether a piece of work has no account and could have one. Not so when either cannot be told,
    /// or there is no work to name.
    fn lacks_an_account(&self, work: Option<Placed>) -> bool {
        let Some(work) = work else {
            return false;
        };
        let has = label::has_account(&work, &self.store.labels());
        or_said(has.map_err(Box::from)) == Some(false) && self.accounts().is_some()
    }

    /// The command that gives this work its label, up to the name of the account.
    fn command(&self, work: Option<Work<'_>>) -> Option<String> {
        Some(self.labelling.as_ref()?.label_command(work?))
    }

    /// What to tell the user when nothing receives the events.
    fn notice(&self) -> Option<String> {
        if !self.agent.tells_user_what_is_lost() {
            return None;
        }
        let line = self.labelling.as_ref()?.line();
        let answered = who::ask(self.port, self.store.path());
        who::notice(answered, self.port, line).map(|text| format!("tokenprobe: {text}"))
    }
}

/// The work of a prompt, where the hook names one.
fn of_prompt(prompt: Option<&PromptId>) -> Option<Placed> {
    prompt.cloned().map(Placed::InPrompt)
}

fn to_agent(agent: Option<ToAgent>) -> Answer {
    Answer { agent, user: None }
}

/// Whether this is a label the agent gave that can have left its own work without an account. One a
/// subagent gave is not asked about: the one who would be told is that subagent.
fn may_miss(labelled: &Labelled) -> bool {
    labelled.within == Within::Main && (labelled.agent || !labelled.account)
}
