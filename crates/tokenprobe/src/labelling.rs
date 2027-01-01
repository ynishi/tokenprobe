//! The command an agent gives its work a label with, and the names of the MCP server and its tool:
//! said here for every agent, so that what is told, set and allowed cannot differ.
//!
//! ```text
//! the program, the ledger ─> Labelling ─┬─> label_command ─> what an agent is told to run
//!                                       ├─> the command `label`, which Claude Code is let run
//!                                       └─> the command that serves the MCP server
//! ```

use std::path::Path;

use tokenprobe_core::domain::words::{AgentId, PromptId};

use crate::adapters::claude_code::settings::wanted::typed;

/// The name of the MCP server.
pub const SERVER: &str = "tokenprobe";
/// The name of its tool that gives labels, and of the command that does.
pub const LABEL: &str = "label";

/// A path is no text, so no command can name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a path is no text, so no command can name it")]
pub struct NoText;

/// The work an agent is told to label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Work<'a> {
    /// What the user asked for.
    Prompt(&'a PromptId),
    /// That of a subagent.
    Agent(&'a AgentId),
    /// What the user asked for before that, which is over by now.
    Earlier(&'a PromptId),
}

/// The program and its ledger, as they are run.
#[derive(Debug, Clone)]
pub struct Labelling {
    program: String,
    ledger: String,
    line: String,
}

impl Labelling {
    /// Of a program and a ledger, whose paths are absolute.
    pub fn of(program: &Path, ledger: &Path) -> Result<Labelling, NoText> {
        let program = program.to_str().ok_or(NoText)?.to_string();
        let ledger = ledger.to_str().ok_or(NoText)?.to_string();
        let line = typed(&[program.clone(), "--ledger".to_string(), ledger.clone()]);
        Ok(Labelling {
            program,
            ledger,
            line,
        })
    }

    /// The program and its ledger as words of a shell, to put a command after.
    pub fn line(&self) -> &str {
        &self.line
    }

    /// The command that serves the MCP server, a word each as it is.
    pub fn server(&self) -> Vec<String> {
        let words = [&self.program, "--ledger", &self.ledger, "mcp"];
        words.map(String::from).to_vec()
    }

    /// The command that gives a label, as far as it is the same for every one.
    pub fn command(&self) -> String {
        format!("{} {LABEL}", self.line)
    }

    /// The command an agent gives its work an account with, up to the name of the account.
    pub fn label_command(&self, work: Work<'_>) -> String {
        // What is said of work that is over is an estimate (REQ-46).
        let (on, happens) = match work {
            Work::Prompt(id) => (["--prompt", id.as_str()], true),
            Work::Agent(id) => (["--agent", id.as_str()], true),
            Work::Earlier(id) => (["--prompt", id.as_str()], false),
        };
        let record = happens.then_some("--record");
        let rest = on.into_iter().chain(["--by", "agent"]).chain(record);
        let rest: Vec<String> = rest.chain(["--account"]).map(String::from).collect();
        format!("{} {}", self.command(), typed(&rest))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::claude_code::settings::wanted::{Given, Wanted};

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
