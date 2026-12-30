//! `hook`: what Claude Code runs at its events, so that its agent labels every message. The
//! settings name it (`setup`); it reads one event on standard input and answers on standard output.
//!
//! ```text
//! the input ─> one event ─┬─ a prompt, a subagent ─> the accounts offered ─> "this has no label yet"
//!                         ├─ a `label` done ───────> an account for this prompt ─> a mark; no answer
//!                         ├─ the stop ─────────────> a person is there, no mark, the first time ─> held
//!                         └─ any other ────────────> no answer
//! ```
//!
//! Of the input, the name of the event, the ids of the session, the prompt and the subagent,
//! whether the agent was held before, the name of the tool and, of its input, whether an account
//! and a subagent are named: no prompt, no result of a tool and no path is read.
//!
//! The hook always exits with success and never drops a message. What it could not do (an input it
//! cannot take, a ledger or a mark it cannot read) is a line on standard error, and nothing is
//! answered, so the agent is not held. See to the file the line names.

mod marks;

use std::error::Error;
use std::ffi::OsStr;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use tokenprobe_core::domain::book::Book;
use tokenprobe_core::domain::tree::Account;

use crate::labelling;
use crate::ledger::LedgerFile;
use crate::setup::wanted::{event, label_tool};
use marks::Marks;

/// The most characters of context Claude Code takes from a hook as it is.
const LIMIT: usize = 10_000;

/// What the agent is told of a message.
const OF_A_PROMPT: &str = "The work this message asks for has no label in tokenprobe yet. Every \
    message gets one, also one that needs no other tool: call the tool `label` of the MCP server \
    tokenprobe with one account, beside the first tool call or before the answer. A label holds \
    for one message, so the next one gets its own. The answer need not mention it.";

/// What a subagent is told when it starts.
const OF_A_SUBAGENT: &str = "This subagent's work has no label in tokenprobe yet. Every subagent \
    gets one, also one that needs no other tool: call the tool `label` of the MCP server \
    tokenprobe with one account, beside the first tool call or before the answer. A label holds \
    for this subagent. The answer need not mention it.";

/// What the agent is held with.
const HELD: &str = "The work this message asks for has no account in tokenprobe. Call the tool \
    `label` of the MCP server tokenprobe with one account. Do not repeat the answer.";

/// The members read of the input of a hook, as Claude Code writes them.
#[derive(Deserialize)]
struct Written {
    hook_event_name: String,
    session_id: Option<String>,
    prompt_id: Option<String>,
    agent_id: Option<IgnoredAny>,
    #[serde(default)]
    stop_hook_active: bool,
    tool_name: Option<String>,
    tool_input: Option<ToolInput>,
}

/// What is read of the input of a tool: whether these are named, and not what they are.
#[derive(Deserialize)]
struct ToolInput {
    account: Option<IgnoredAny>,
    agent: Option<IgnoredAny>,
}

/// The input of a hook.
#[derive(Deserialize)]
#[serde(from = "Written")]
struct Input {
    session: Option<String>,
    prompt: Option<String>,
    happened: Happened,
}

/// What Claude Code runs the hook for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Happened {
    /// The user gave a message.
    Prompt,
    /// A subagent starts.
    SubagentStart,
    /// The tool `label` was called, and did what it was asked.
    Labelled {
        /// It was given an account.
        account: bool,
        /// It was given a subagent to label.
        agent: bool,
        /// A subagent called it.
        within: bool,
    },
    /// The agent is about to stop.
    Stop {
        /// It was held before.
        held_before: bool,
    },
    /// Something else, which has no answer.
    Other,
}

impl From<Written> for Input {
    fn from(written: Written) -> Input {
        let happened = match written.hook_event_name.as_str() {
            event::PROMPT => Happened::Prompt,
            event::SUBAGENT => Happened::SubagentStart,
            event::STOP => Happened::Stop {
                held_before: written.stop_hook_active,
            },
            event::TOOL if written.tool_name == Some(label_tool()) => {
                let named = written.tool_input;
                Happened::Labelled {
                    account: named.as_ref().is_some_and(|named| named.account.is_some()),
                    agent: named.is_some_and(|named| named.agent.is_some()),
                    within: written.agent_id.is_some(),
                }
            }
            _ => Happened::Other,
        };
        Input {
            session: written.session_id,
            prompt: written.prompt_id,
            happened,
        }
    }
}

/// What a hook answers, as Claude Code reads it.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
enum Answer {
    /// The agent is told this beside what it reads.
    Tell {
        #[serde(rename = "hookSpecificOutput")]
        output: Told,
    },
    /// The agent does not stop, and is told why.
    Hold {
        decision: Decision,
        reason: &'static str,
    },
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct Told {
    hook_event_name: &'static str,
    additional_context: String,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Decision {
    Block,
}

/// Whether this says that the prompt was given an account: the agent's own `label`, not that of a
/// subagent nor for one, with an account.
fn labels_the_prompt(happened: Happened) -> bool {
    match happened {
        Happened::Labelled {
            account,
            agent,
            within,
        } => account && !agent && !within,
        Happened::Prompt | Happened::SubagentStart | Happened::Stop { .. } | Happened::Other => {
            false
        }
    }
}

/// Whether a person is there, by what the variable of Claude Code holds.
fn attended(held: Option<&OsStr>) -> bool {
    held.is_some_and(|held| held == "1")
}

/// What to answer, when there is something. `marked` is whether the prompt has an account, none
/// when that cannot be told; `accounts` are those offered, and without one there is nothing to ask
/// for.
fn answer(
    happened: Happened,
    attended: bool,
    marked: Option<bool>,
    accounts: &[&Account],
) -> Option<Answer> {
    if accounts.is_empty() {
        return None;
    }
    let tell = |hook_event_name, opening| Answer::Tell {
        output: Told {
            hook_event_name,
            additional_context: told(opening, accounts),
        },
    };
    match happened {
        Happened::Prompt => Some(tell(event::PROMPT, OF_A_PROMPT)),
        Happened::SubagentStart => Some(tell(event::SUBAGENT, OF_A_SUBAGENT)),
        Happened::Stop { held_before } => {
            let holds = attended && !held_before && marked == Some(false);
            holds.then_some(Answer::Hold {
                decision: Decision::Block,
                reason: HELD,
            })
        }
        Happened::Labelled { .. } | Happened::Other => None,
    }
}

/// The text with the accounts: with what belongs to each, by their names alone when that is too
/// long, and without them when that is too.
fn told(opening: &str, accounts: &[&Account]) -> String {
    let listed = |said: Vec<String>| format!("{opening} Accounts: {}.", said.join("; "));
    let fits = |text: &String| text.chars().count() <= LIMIT;
    let described = listed(accounts.iter().map(|at| labelling::said(at)).collect());
    if fits(&described) {
        return described;
    }
    let named = listed(accounts.iter().map(|at| at.name().to_string()).collect());
    if fits(&named) {
        return named;
    }
    format!("{opening} The tool names the accounts.")
}

/// Answers the event on standard input. Nothing that fails here fails the command.
pub fn run(ledger: Result<PathBuf, Box<dyn Error>>) {
    let done = ledger.and_then(|ledger| hooked(&ledger, io::stdin().lock(), io::stdout().lock()));
    if let Err(why) = done {
        // That no one reads it is no reason to stop.
        let _ = writeln!(io::stderr(), "tokenprobe: hook: {why}");
    }
}

fn hooked(ledger: &Path, mut from: impl Read, mut to: impl Write) -> Result<(), Box<dyn Error>> {
    let mut text = String::new();
    from.read_to_string(&mut text)?;
    // The error of the parser can quote the input, so it is not passed on.
    let input: Input =
        serde_json::from_str(&text).map_err(|_| "the input is not that of a hook")?;
    let marks = Marks::of(ledger);
    let of_prompt = input.session.as_deref().zip(input.prompt.as_deref());
    let marked = match (input.happened, of_prompt) {
        (Happened::Labelled { .. }, Some((session, prompt)))
            if labels_the_prompt(input.happened) =>
        {
            return Ok(marks.put(session, prompt)?);
        }
        (Happened::Labelled { .. } | Happened::Other, _) => return Ok(()),
        (Happened::Stop { .. }, Some((session, prompt))) => marks.holds(session, prompt)?,
        (Happened::Prompt | Happened::SubagentStart | Happened::Stop { .. }, _) => None,
    };
    let book = if ledger.try_exists()? {
        LedgerFile::existing(ledger)?.charts_and_rules()?
    } else {
        Book::default()
    };
    let accounts = labelling::offered(book.charts(), book.rules());
    let attended = attended(std::env::var_os("CLAUDE_CODE_SESSION_ATTENDED").as_deref());
    if let Some(answer) = answer(input.happened, attended, marked, &accounts) {
        writeln!(to, "{}", serde_json::to_string(&answer)?)?;
    }
    Ok(())
}
