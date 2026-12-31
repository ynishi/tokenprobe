//! What tokenprobe wants set in Claude Code, and how what is there is told from its own. The command
//! shows these values and puts them in, so the two cannot differ: the form of a hook in the settings,
//! the commands that add and remove the MCP server, the permissions and the command an agent gives a
//! label with are made here alone, and so are the names of the events of the hooks and the matcher.
//!
//! ```text
//! the program, the ledger, the endpoint ─> Wanted { env, hooks, permissions, the MCP server }
//! a hook ─────────────────> group ─> as the settings hold it
//! `<program> --ledger <path> label` ─┬─> the permission to run it
//!                                    └─> label_command ─> what the agent is told to run
//! the MCP server ─────────> add, remove ─> the words of a command ─> typed ─> as a shell takes it
//! what a hook does ───────> owner ─> another's | ours
//! a hook runs a command (`tokenprobe hook`), or sends its input to `listen` (the place, ADR-180)
//! ```
//!
//! The permission and the command begin with one text, so what the agent is told to run is what it may
//! run without asking.

use std::path::Path;

use serde_json::{Value, json};
use tokenprobe_core::domain::words::{AgentId, PromptId};

use crate::adapters::claude_code::stand;

/// The name of the program.
const PROGRAM: &str = "tokenprobe";
/// The name of the MCP server.
pub const SERVER: &str = "tokenprobe";
/// The name of its tool that gives labels, and of the command that does.
pub const LABEL: &str = "label";

/// The events of Claude Code the hooks are for.
pub mod event {
    /// The user gave a message.
    pub const PROMPT: &str = "UserPromptSubmit";
    /// A subagent starts.
    pub const SUBAGENT: &str = "SubagentStart";
    /// The agent is about to stop.
    pub const STOP: &str = "Stop";
    /// A tool call was done.
    pub const TOOL: &str = "PostToolUse";
    /// A tool call is about to run.
    pub const PRE_TOOL: &str = "PreToolUse";
    /// A subagent is about to stop.
    pub const SUBAGENT_STOP: &str = "SubagentStop";
    /// All of them.
    pub const ALL: [&str; 6] = [PROMPT, SUBAGENT, STOP, TOOL, PRE_TOOL, SUBAGENT_STOP];
}

/// The seconds a hook is given.
const TIMEOUT: u64 = 10;
/// The seconds a hook that sends to `listen` is given: the agent is not kept waiting for longer.
const HTTP_TIMEOUT: u64 = 2;
/// The hosts an address of this machine is written with.
const LOOPBACK: [&str; 3] = ["127.0.0.1", "localhost", "[::1]"];
/// The command a hook runs, and the argument that names the port `listen` is asked for at.
const HOOK: [&str; 2] = ["hook", "--port"];
/// How a command of a hook ends: a program that does not know `hook` fails in a way that would drop the
/// message.
const TAIL: &str = " || true";

/// The name Claude Code gives the tool `label` of the MCP server.
pub fn label_tool() -> String {
    format!("mcp__{SERVER}__{LABEL}")
}

/// A path is no text, so no command can name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a path is no text, so no command can name it")]
pub struct NoText;

/// When a hook is run.
pub enum At {
    /// The user gave a message.
    Prompt,
    /// A subagent starts.
    Subagent,
    /// The agent is about to stop.
    Stop,
    /// A call of a tool was done.
    ToolDone {
        /// The tools it is run for.
        matcher: String,
    },
    /// A call of any tool is about to run.
    ToolAsked,
    /// A subagent is about to stop.
    SubagentEnd,
}

/// What a hook does.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Handler {
    /// It runs a command.
    Command {
        /// The command.
        command: String,
    },
    /// It sends its input to an address.
    Http {
        /// The address.
        url: String,
    },
}

impl Handler {
    /// The member of the settings that tells one of its kind from another, and what that holds.
    pub fn member(&self) -> (&'static str, &str) {
        match self {
            Handler::Command { command } => ("command", command),
            Handler::Http { url } => ("url", url),
        }
    }
}

/// A hook to have.
pub struct WantedHook {
    /// When it is run.
    pub at: At,
    /// What it does.
    pub handler: Handler,
    /// The seconds it is given.
    pub timeout: u64,
}

impl WantedHook {
    /// The name of its event.
    pub fn event(&self) -> &'static str {
        match self.at {
            At::Prompt => event::PROMPT,
            At::Subagent => event::SUBAGENT,
            At::Stop => event::STOP,
            At::ToolDone { .. } => event::TOOL,
            At::ToolAsked => event::PRE_TOOL,
            At::SubagentEnd => event::SUBAGENT_STOP,
        }
    }

    /// The tools it is run for, of an event of a tool.
    pub fn matcher(&self) -> Option<&str> {
        match &self.at {
            At::ToolDone { matcher } => Some(matcher),
            At::Prompt | At::Subagent | At::Stop | At::ToolAsked | At::SubagentEnd => None,
        }
    }

    /// The group that holds it among those of its event in the settings.
    pub fn group(&self) -> Value {
        let kind = match self.handler {
            Handler::Command { .. } => "command",
            Handler::Http { .. } => "http",
        };
        let (member, text) = self.handler.member();
        let mut hook = json!({ "type": kind, "timeout": self.timeout });
        hook[member] = text.into();
        let mut group = json!({ "hooks": [hook] });
        if let Some(matcher) = self.matcher() {
            group["matcher"] = matcher.into();
        }
        group
    }
}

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

/// Everything to set.
pub struct Wanted {
    /// The variables, by name.
    pub env: Vec<(&'static str, String)>,
    /// The hooks.
    pub hooks: Vec<WantedHook>,
    /// The rules of what the agent may use without asking: the tool `label`, and the command.
    pub permissions: Vec<String>,
    /// The command that serves the MCP server, a word each as it is.
    pub server: Vec<String>,
    /// The program and its ledger as words of a shell, to put a command after.
    pub line: String,
}

/// The command that gives a label, as far as it is the same for every one.
fn labelling(line: &str) -> String {
    format!("{line} {LABEL}")
}

impl Wanted {
    /// What to set for a program and a ledger, whose paths are absolute, and the endpoint `listen`
    /// is reached at, with its port.
    pub fn of(program: &Path, ledger: &Path, endpoint: &str, port: u16) -> Result<Wanted, NoText> {
        let (program, ledger) = (
            program.to_str().ok_or(NoText)?,
            ledger.to_str().ok_or(NoText)?,
        );
        let line = typed(&[program, "--ledger", ledger].map(String::from));
        let env = vec![
            ("CLAUDE_CODE_ENABLE_TELEMETRY", "1".to_string()),
            ("OTEL_LOGS_EXPORTER", "otlp".to_string()),
            ("OTEL_EXPORTER_OTLP_PROTOCOL", "http/json".to_string()),
            ("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint.to_string()),
        ];
        let matcher = label_tool();
        let [hook, port_of] = HOOK;
        let commands =
            [At::Prompt, At::Subagent, At::Stop, At::ToolDone { matcher }].map(|at| WantedHook {
                at,
                handler: Handler::Command {
                    command: format!("{line} {hook} {port_of} {port}{TAIL}"),
                },
                timeout: TIMEOUT,
            });
        let sent = [At::ToolAsked, At::Stop, At::SubagentEnd].map(|at| WantedHook {
            at,
            handler: Handler::Http {
                url: format!("{endpoint}{}", stand::PATH),
            },
            timeout: HTTP_TIMEOUT,
        });
        let server = [program, "--ledger", ledger, "mcp"];
        Ok(Wanted {
            env,
            hooks: commands.into_iter().chain(sent).collect(),
            permissions: vec![label_tool(), format!("Bash({}:*)", labelling(&line))],
            server: server.map(String::from).to_vec(),
            line,
        })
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
        format!("{} {}", labelling(&self.line), typed(&rest))
    }

    /// Whether this command of an MCP server is tokenprobe's for the ledger wanted, of whatever
    /// place its program is in.
    pub fn serves_the_ledger(&self, command: &[String]) -> bool {
        match (command, self.server.as_slice()) {
            ([program, rest @ ..], [_, wanted @ ..]) => is_tokenprobe(program) && rest == wanted,
            _ => false,
        }
    }
}

/// The command that adds the MCP server this command serves, a word each.
pub fn add(server: &[String]) -> Vec<String> {
    let words = ["claude", "mcp", "add", "--scope", "user", SERVER, "--"];
    words
        .into_iter()
        .map(String::from)
        .chain(server.iter().cloned())
        .collect()
}

/// The command that removes the MCP server, a word each.
pub fn remove() -> Vec<String> {
    ["claude", "mcp", "remove", "--scope", "user", SERVER]
        .map(String::from)
        .to_vec()
}

/// The words of a command as they are typed in a shell.
pub fn typed(words: &[String]) -> String {
    let words: Vec<String> = words.iter().map(|text| word(text)).collect();
    words.join(" ")
}

/// Whose a hook is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    /// Not tokenprobe's.
    Others,
    /// Tokenprobe's: the one wanted, or one of another program, ledger or port.
    Ours,
}

/// Whose a hook that does this is, by its form. One that sends to an address is tokenprobe's when
/// that is the path of its own on this machine, at any port. Of a command, one that names no port is
/// of an earlier version.
pub fn owner(handler: &Handler, wanted: &Wanted) -> Owner {
    if wanted.hooks.iter().any(|hook| &hook.handler == handler) {
        return Owner::Ours;
    }
    let command = match handler {
        Handler::Command { command } => command,
        Handler::Http { url } if is_of_listen(url) => return Owner::Ours,
        Handler::Http { .. } => return Owner::Others,
    };
    let words = command.strip_suffix(TAIL).and_then(words);
    let Some([program, flag, _, run, rest @ ..]) = words.as_deref() else {
        return Owner::Others;
    };
    let [hook, port_of] = HOOK;
    let names_a_port = match rest {
        [] => true,
        [flag, port] => flag == port_of && port.parse::<u16>().is_ok(),
        _ => false,
    };
    if is_tokenprobe(program) && flag == "--ledger" && run == hook && names_a_port {
        Owner::Ours
    } else {
        Owner::Others
    }
}

/// Whether this is the address of the hooks of a place, at this machine and any port.
fn is_of_listen(url: &str) -> bool {
    let at = url
        .strip_prefix("http://")
        .and_then(|rest| rest.strip_suffix(stand::PATH))
        .and_then(|rest| rest.rsplit_once(':'));
    at.is_some_and(|(host, port)| LOOPBACK.contains(&host) && port.parse::<u16>().is_ok())
}

/// Whether the program at this path has the name of tokenprobe.
fn is_tokenprobe(program: &str) -> bool {
    Path::new(program)
        .file_stem()
        .is_some_and(|name| name == PROGRAM)
}

fn is_plain(c: char) -> bool {
    c.is_ascii_alphanumeric() || "/._-+:@%,=".contains(c)
}

/// The text as one word of a shell.
fn word(text: &str) -> String {
    if !text.is_empty() && text.chars().all(is_plain) {
        text.to_string()
    } else {
        format!("'{}'", text.replace('\'', r"'\''"))
    }
}

/// The words of a command made of what [`word`] gives; none of any other command.
fn words(command: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut current: Option<String> = None;
    let mut chars = command.chars();
    while let Some(c) = chars.next() {
        match c {
            ' ' => words.extend(current.take()),
            '\'' => {
                let held = current.get_or_insert_default();
                loop {
                    match chars.next()? {
                        '\'' => break,
                        c => held.push(c),
                    }
                }
            }
            '\\' => current.get_or_insert_default().push(chars.next()?),
            c if is_plain(c) => current.get_or_insert_default().push(c),
            _ => return None,
        }
    }
    words.extend(current);
    Some(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted(ledger: &str) -> Wanted {
        let program = Path::new("/opt/bin/tokenprobe");
        Wanted::of(program, Path::new(ledger), "http://localhost:1", 1).expect("texts")
    }

    #[test]
    fn what_the_agent_is_told_to_run_is_what_it_may_run() {
        let (prompt, agent) = (
            PromptId::new("p 1").expect("an id"),
            AgentId::new("a1").expect("an id"),
        );
        for ledger in ["/srv/ledger.jsonl", "/srv/it's here/ledger.jsonl"] {
            let wanted = wanted(ledger);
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
                let told = wanted.label_command(work);
                let rest = told
                    .strip_prefix(allowed)
                    .expect("it begins as the rule does");
                assert_eq!(rest, format!(" {on} --by agent --record --account"));
            }
        }
    }

    #[test]
    fn a_hook_is_tokenprobes_by_its_form() {
        let wanted = wanted("/srv/ledger.jsonl");
        let of = |command: &str| {
            let command = command.to_string();
            owner(&Handler::Command { command }, &wanted)
        };
        for hook in &wanted.hooks {
            let (member, text) = hook.handler.member();
            let expected = match member {
                "command" => "/opt/bin/tokenprobe --ledger /srv/ledger.jsonl hook --port 1 || true",
                _ => "http://localhost:1/v1/hooks/claude-code",
            };
            assert_eq!(text, expected);
        }
        for command in [
            "/opt/bin/tokenprobe --ledger /srv/ledger.jsonl hook --port 1 || true",
            "'/a b/tokenprobe' --ledger '/it'\\''s' hook --port 2 || true",
            // As an earlier version wrote them.
            "/opt/bin/tokenprobe --ledger /srv/ledger.jsonl hook || true",
            "'/a b/tokenprobe' --ledger '/it'\\''s' hook || true",
        ] {
            assert_eq!(of(command), Owner::Ours, "{command}");
        }
        for command in [
            "/opt/bin/tokenprobe --ledger /srv/ledger.jsonl hook --port here || true",
            "/opt/bin/tokenprobe --ledger /srv/ledger.jsonl hook --other 1 || true",
            "/opt/bin/tokenprobe --ledger /srv/ledger.jsonl rows || true",
            "/opt/bin/other --ledger /srv/ledger.jsonl hook || true",
            "/opt/bin/tokenprobe --ledger /srv/ledger.jsonl hook",
            "echo a; /opt/bin/tokenprobe --ledger /x hook || true",
        ] {
            assert_eq!(of(command), Owner::Others, "{command}");
        }
    }

    #[test]
    fn a_hook_that_sends_is_tokenprobes_by_the_path_on_this_machine() {
        let wanted = wanted("/srv/ledger.jsonl");
        let of = |url: &str| {
            let url = url.to_string();
            owner(&Handler::Http { url }, &wanted)
        };
        for url in [
            "http://127.0.0.1:4318/v1/hooks/claude-code",
            "http://localhost:2/v1/hooks/claude-code",
            "http://[::1]:2/v1/hooks/claude-code",
        ] {
            assert_eq!(of(url), Owner::Ours, "{url}");
        }
        for url in [
            "http://example.com:4318/v1/hooks/claude-code",
            "http://127.0.0.1:4318/v1/hooks/other",
            "http://127.0.0.1/v1/hooks/claude-code",
            "https://127.0.0.1:4318/v1/hooks/claude-code",
        ] {
            assert_eq!(of(url), Owner::Others, "{url}");
        }
    }

    #[test]
    fn the_server_of_the_same_ledger_is_known_wherever_its_program_is() {
        let wanted = wanted("/srv/a.jsonl");
        let of = |words: [&str; 4]| wanted.serves_the_ledger(&words.map(String::from));
        assert!(of([
            "/elsewhere/tokenprobe",
            "--ledger",
            "/srv/a.jsonl",
            "mcp"
        ]));
        assert!(!of([
            "/elsewhere/tokenprobe",
            "--ledger",
            "/srv/b.jsonl",
            "mcp"
        ]));
        assert!(!of(["/elsewhere/other", "--ledger", "/srv/a.jsonl", "mcp"]));
    }
}
