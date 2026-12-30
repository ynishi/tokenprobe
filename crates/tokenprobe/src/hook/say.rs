//! The words of `hook`: what the agent is told and what it is held with.
//!
//! ```text
//! which work ─> what it lacks, the tool ─> the command, where the tool is not there ─> the accounts
//! ```
//!
//! The command is the one `setup install` lets the agent run without asking
//! ([`Wanted::label_command`](tokenprobe_claude::settings::wanted::Wanted::label_command)).

use tokenprobe_claude::hook::LIMIT;
use tokenprobe_core::domain::chart::Account;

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

/// What the agent is told when what it labelled was a subagent.
const ON_A_SUBAGENT: &str = "That label is on the subagent it names. The work this message asks \
    for has no account yet: call the tool `label` once more, with one account and without `agent`.";

/// What the agent is told when its label gave no account.
const WITHOUT_AN_ACCOUNT: &str = "That label gave no account. The work this message asks for has \
    none yet: call the tool `label` once more, with one account.";

/// What the agent is told of a message. `command` gives its label, up to the name of the account.
pub fn of_a_prompt(command: Option<&str>, accounts: &[Account]) -> String {
    told(&with_command(OF_A_PROMPT, command), accounts)
}

/// What a subagent is told when it starts.
pub fn of_a_subagent(command: Option<&str>, accounts: &[Account]) -> String {
    told(&with_command(OF_A_SUBAGENT, command), accounts)
}

/// What the agent is held with.
pub fn held(command: Option<&str>) -> String {
    with_command(HELD, command)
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
fn told(opening: &str, accounts: &[Account]) -> String {
    let listed = |said: Vec<String>| format!("{opening} Accounts: {}.", said.join("; "));
    let fits = |text: &String| text.chars().count() <= LIMIT;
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
