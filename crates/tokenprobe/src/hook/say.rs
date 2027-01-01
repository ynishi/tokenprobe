//! The words of `hook`: what the agent is told and what it is held with.
//!
//! ```text
//! which work ─> what it lacks, the tool ─> the command, where the tool is not there
//!            ─> at a message: those before it that lack it too, a command for each ─> the accounts
//!            ─> at its stop: the same in short, one command and the ids it is run for
//! ```
//!
//! What is said at a stop is short, as Claude Code shows the user all of it.
//!
//! The command is the one `setup install` lets the agent of Claude Code run without asking
//! ([`Labelling::label_command`](crate::labelling::Labelling::label_command)). The words are the same
//! for every agent; how long they may be, each says ([`Hooked::takes`]).

use crate::adapters::Hooked;
use tokenprobe_core::domain::chart::Account;
use tokenprobe_core::domain::words::PromptId;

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

/// What the agent is held with when the message it answered has no account.
const HELD: &str = "This message has no account in tokenprobe: call its MCP tool `label` with one";

/// What it is told whatever it is held with.
const NO_REPEAT: &str = "Do not repeat the answer.";

/// What it is held with when messages before have no account.
const SHORT_OF_THOSE: &str = "Messages before this one have no account in tokenprobe, and the tool \
    cannot label those";

/// What the agent is told when what it labelled was a subagent.
const ON_A_SUBAGENT: &str = "That label is on the subagent it names. The work this message asks \
    for has no account yet: call the tool `label` once more, with one account and without `agent`.";

/// What the agent is told when its label gave no account.
const WITHOUT_AN_ACCOUNT: &str = "That label gave no account. The work this message asks for has \
    none yet: call the tool `label` once more, with one account.";

/// What the agent is told of the messages before, whose ids and commands follow.
const OF_THOSE_BEFORE: &str = "Messages before this one in the session have no account. Label each of \
    them, with one account for the work it asked for. The tool labels this message \
    alone, so run for each the command of its id, with the name of the account in the place of \
    ACCOUNT:";

/// What the agent is told of a message. `command` gives its label, up to the name of the account;
/// `before` has the messages before it without an account, each with the command that gives its own.
pub fn of_a_prompt(
    agent: Hooked,
    command: Option<&str>,
    before: &[(PromptId, String)],
    accounts: &[Account],
) -> String {
    let text = [Some(with_command(OF_A_PROMPT, command)), of_those(before)];
    told(agent, &together(text), accounts)
}

/// What is said of the messages before; none when each has an account.
fn of_those(before: &[(PromptId, String)]) -> Option<String> {
    if before.is_empty() {
        return None;
    }
    let each = before.iter();
    let each = each.map(|(prompt, command)| format!("{prompt}: `{command} ACCOUNT`"));
    let each = each.collect::<Vec<_>>().join("; ");
    Some(format!("{OF_THOSE_BEFORE} {each}."))
}

/// What is said of the messages before at a stop: the command of the first, and the ids of the others.
fn in_short(before: &[(PromptId, String)]) -> Option<String> {
    let ((_, command), others) = before.split_first()?;
    let run = format!("{SHORT_OF_THOSE}: run `{command} ACCOUNT`");
    if others.is_empty() {
        return Some(format!("{run}."));
    }
    let ids = others
        .iter()
        .map(|(prompt, _)| format!("`--prompt {prompt}`"));
    let ids = ids.collect::<Vec<_>>().join(", ");
    Some(format!(
        "{run}, and again with {ids}, each with its own account."
    ))
}

fn together<const N: usize>(texts: [Option<String>; N]) -> String {
    texts.into_iter().flatten().collect::<Vec<_>>().join(" ")
}

/// What a subagent is told when it starts.
pub fn of_a_subagent(agent: Hooked, command: Option<&str>, accounts: &[Account]) -> String {
    told(agent, &with_command(OF_A_SUBAGENT, command), accounts)
}

/// What the agent is held with; none when there is no reason to. `lacks` says that the message it
/// answered has no account, and `before` has those before it that have none.
pub fn held(lacks: bool, command: Option<&str>, before: &[(PromptId, String)]) -> Option<String> {
    let of_this = lacks.then(|| match command {
        Some(command) => format!("{HELD}, or run `{command} ACCOUNT`."),
        None => format!("{HELD}."),
    });
    let of_those = in_short(before);
    if of_this.is_none() && of_those.is_none() {
        return None;
    }
    Some(together([of_this, of_those, Some(NO_REPEAT.to_string())]))
}

/// What the agent is told after a label that left its own work without an account: it was for a
/// subagent, or gave none.
pub fn missed(for_a_subagent: bool) -> String {
    let text = if for_a_subagent {
        ON_A_SUBAGENT
    } else {
        WITHOUT_AN_ACCOUNT
    };
    text.to_string()
}

/// An account as an agent reads it: its name, and what belongs to it.
pub fn account(account: &Account) -> String {
    match account.description() {
        Some(what) => format!("{} ({what})", account.name()),
        None => account.name().to_string(),
    }
}

/// The text with the command, when it is known.
fn with_command(text: &str, command: Option<&str>) -> String {
    match command {
        Some(command) => format!(
            "{text} Where that tool is not there, run this instead, with the name of the account \
             in the place of ACCOUNT: `{command} ACCOUNT`."
        ),
        None => text.to_string(),
    }
}

/// The text with the accounts: with what belongs to each, by their names alone when that is too
/// long, and without them when that is too.
fn told(agent: Hooked, opening: &str, accounts: &[Account]) -> String {
    let listed = |said: Vec<String>| format!("{opening} Accounts: {}.", said.join("; "));
    let fits = |text: &String| agent.takes(text);
    let described = listed(accounts.iter().map(account).collect());
    if fits(&described) {
        return described;
    }
    let named = listed(accounts.iter().map(|at| at.name().to_string()).collect());
    if fits(&named) {
        return named;
    }
    format!("{opening} The tool names the accounts.")
}
