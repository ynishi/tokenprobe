//! `setup`: what Claude Code is to be set to, so that it sends its events to `listen`, has the
//! tool `label`, lets the agent use it without asking, has its agent label every message
//! (`hook`), and tells `listen` by hooks of the type `http` where each tool call runs and where a
//! run ends. With `--for codex`, the same for Codex, written out alone; with `--for antigravity`,
//! what there is to set in the Antigravity CLI, which is the events, the tool `label`, its
//! permission and the two hooks.
//!
//! ```text
//! setup ────────────> wanted ─> written out (show); nothing is changed
//! setup install ────> wanted + what is there ─> shown, asked ─> changed ─> is `listen` there?
//! setup uninstall ──> what was recorded ─> shown, asked ─> taken out
//! setup --for codex ─> the names, the commands ─> written out (show); nothing is changed
//! setup --for antigravity ─> the endpoint, the names, the hooks ─> written out (show); nothing is
//!                            changed
//! ```
//!
//! | module | holds |
//! |---|---|
//! | `show` | the text of `setup` |
//! | `install` | `install` and `uninstall`, and the record of what was put in |
//!
//! The values to set, the settings file and the MCP server as Claude Code has it are in
//! [`crate::adapters::claude_code::settings`]; those of Codex in [`crate::adapters::codex::settings`];
//! those of the Antigravity CLI in [`crate::adapters::antigravity::settings`].

mod install;
mod show;

use std::error::Error;
use std::path::Path;

use crate::adapters::Agent;
use crate::adapters::claude_code::settings::wanted::{Given, Wanted};
use clap::Subcommand;

use crate::labelling::{LABEL, Labelling, SERVER};
use crate::{listen, system};

/// What `setup` is to do beside writing what to set.
#[derive(Subcommand)]
pub enum Action {
    /// Set it in Claude Code: the variables, the permissions and the hooks in its `settings.json`,
    /// and the MCP server with `claude mcp add`. All of it is shown first, and asked about.
    Install {
        /// Do not ask.
        #[arg(long)]
        yes: bool,
    },
    /// Take out what `install` put in, after showing it and asking.
    Uninstall {
        /// Do not ask.
        #[arg(long)]
        yes: bool,
    },
}

/// Writes, puts in or takes out the settings of `agent` for a ledger and a port.
pub fn run(
    ledger: &Path,
    port: u16,
    agent: Agent,
    action: Option<Action>,
) -> Result<(), Box<dyn Error>> {
    match agent {
        Agent::ClaudeCode => of_claude_code(ledger, port, action),
        Agent::Codex => match action {
            None => show::of_codex(&labelling(ledger)?, port),
            Some(Action::Install { .. } | Action::Uninstall { .. }) => {
                Err(not_installed(agent, "Codex"))
            }
        },
        Agent::Antigravity => match action {
            None => show::of_antigravity(&labelling(ledger)?, &listen::endpoint(port), port),
            Some(Action::Install { .. } | Action::Uninstall { .. }) => {
                Err(not_installed(agent, "the Antigravity CLI"))
            }
        },
    }
}

/// Why `install` and `uninstall` change nothing for an agent whose settings are written out alone.
fn not_installed(agent: Agent, called: &str) -> Box<dyn Error> {
    format!(
        "`setup install` and `setup uninstall` are not there for {called} yet: \
         `tokenprobe setup --for {}` writes what to set, and how to undo it",
        agent.typed()
    )
    .into()
}

fn of_claude_code(ledger: &Path, port: u16, action: Option<Action>) -> Result<(), Box<dyn Error>> {
    let wanted = wanted(ledger, port)?;
    match action {
        None => show::run(&wanted, port),
        Some(Action::Install { yes }) => {
            install::install(&wanted, yes)?;
            install::say_listen(&wanted, port, system::store(ledger).path())
        }
        Some(Action::Uninstall { yes }) => {
            install::uninstall(&std::path::absolute(ledger)?, &wanted, yes)
        }
    }
}

/// This program and a ledger. The program is named by the path it was started by, a link as it is,
/// so that what is set goes on to name it after an update.
fn labelling(ledger: &Path) -> Result<Labelling, Box<dyn Error>> {
    let program = listen::program::started()?;
    let ledger = std::path::absolute(ledger)?;
    Ok(Labelling::of(&program, &ledger)?)
}

/// What is wanted in Claude Code for this program, a ledger and a port.
fn wanted(ledger: &Path, port: u16) -> Result<Wanted, Box<dyn Error>> {
    let labelling = labelling(ledger)?;
    let given = Given {
        name: SERVER,
        tool: LABEL,
        server: labelling.server(),
        line: labelling.line().to_string(),
        command: labelling.command(),
    };
    Ok(Wanted::of(given, &listen::endpoint(port), port))
}

#[cfg(test)]
mod tests {
    use tokenprobe_core::domain::words::{AgentId, PromptId};

    use super::*;
    use crate::labelling::Work;

    #[test]
    fn what_the_agent_is_told_to_run_is_what_it_may_run() {
        let (prompt, agent) = (
            PromptId::new("p 1").expect("an id"),
            AgentId::new("a1").expect("an id"),
        );
        for ledger in ["/srv/ledger.jsonl", "/srv/it's here/ledger.jsonl"] {
            let labelling = Labelling::of(Path::new("/opt/bin/tokenprobe"), Path::new(ledger));
            let labelling = labelling.expect("texts");
            let given = Given {
                name: SERVER,
                tool: LABEL,
                server: labelling.server(),
                line: labelling.line().to_string(),
                command: labelling.command(),
            };
            let wanted = Wanted::of(given, "http://localhost:1", 1);
            let [tool, command] = wanted.permissions.as_slice() else {
                panic!("two rules")
            };
            assert_eq!(tool, "mcp__tokenprobe__label");
            let allowed = command
                .strip_prefix("Bash(")
                .and_then(|rule| rule.strip_suffix(":*)"));
            let allowed = allowed.expect("a rule for the beginning of a command");
            for (work, on) in [
                (Work::Prompt(&prompt), "--prompt 'p 1'"),
                (Work::Agent(&agent), "--agent a1"),
            ] {
                let told = labelling.label_command(work);
                let rest = told
                    .strip_prefix(allowed)
                    .expect("it begins as the rule does");
                assert_eq!(rest, format!(" {on} --by agent --record --account"));
            }
        }
    }
}
