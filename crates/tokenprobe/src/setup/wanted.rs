//! What tokenprobe wants set in Claude Code, and how what is there is told from its own. `setup`
//! shows these values and `setup install` puts them in, so the two cannot differ: the form of a
//! hook in the settings and the commands that add and remove the MCP server are made here alone,
//! and so are the names of the events of the hooks and the matcher.
//!
//! ```text
//! the program, the ledger, the port ─> Wanted { env, hooks, the MCP server }
//! a hook ─────────────────> group ─> as the settings hold it
//! the MCP server ─────────> add, remove ─> the words of a command ─> typed ─> as a shell takes it
//! the command of a hook ──> owner ─> another's | ours
//! ```

use std::error::Error;
use std::path::Path;

use serde_json::{Value, json};

use crate::listen::endpoint;
use crate::mcp::{LABEL, SERVER};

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
    /// All of them.
    pub const ALL: [&str; 4] = [PROMPT, SUBAGENT, STOP, TOOL];
}

/// The seconds a hook is given.
const TIMEOUT: u64 = 10;
/// How a command of a hook ends: a program that does not know `hook` exits with 2, which would
/// drop the message.
const TAIL: &str = " hook || true";

/// The name Claude Code gives the tool `label` of the MCP server.
pub fn label_tool() -> String {
    format!("mcp__{SERVER}__{LABEL}")
}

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
}

/// A hook to have.
pub struct WantedHook {
    /// When it is run.
    pub at: At,
    /// What is run.
    pub command: String,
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
        }
    }

    /// The tools it is run for, of an event of a tool.
    pub fn matcher(&self) -> Option<&str> {
        match &self.at {
            At::ToolDone { matcher } => Some(matcher),
            At::Prompt | At::Subagent | At::Stop => None,
        }
    }

    /// The group that holds it among those of its event in the settings.
    pub fn group(&self) -> Value {
        let mut group = json!({
            "hooks": [{ "type": "command", "command": self.command, "timeout": self.timeout }],
        });
        if let Some(matcher) = self.matcher() {
            group["matcher"] = matcher.into();
        }
        group
    }
}

/// Everything to set.
pub struct Wanted {
    /// The variables, by name.
    pub env: Vec<(&'static str, String)>,
    /// The hooks.
    pub hooks: Vec<WantedHook>,
    /// The command that serves the MCP server, a word each as it is.
    pub server: Vec<String>,
    /// The program and its ledger as words of a shell, to put a command after.
    pub line: String,
}

impl Wanted {
    /// What to set for a program, a ledger and a port; the two paths are absolute.
    pub fn of(program: &Path, ledger: &Path, port: u16) -> Result<Wanted, Box<dyn Error>> {
        let (program, ledger) = (text(program)?, text(ledger)?);
        let line = typed(&[program, "--ledger", ledger].map(String::from));
        let env = vec![
            ("CLAUDE_CODE_ENABLE_TELEMETRY", "1".to_string()),
            ("OTEL_LOGS_EXPORTER", "otlp".to_string()),
            ("OTEL_EXPORTER_OTLP_PROTOCOL", "http/json".to_string()),
            ("OTEL_EXPORTER_OTLP_ENDPOINT", endpoint(port).to_string()),
        ];
        let matcher = label_tool();
        let hooks =
            [At::Prompt, At::Subagent, At::Stop, At::ToolDone { matcher }].map(|at| WantedHook {
                at,
                command: format!("{line}{TAIL}"),
                timeout: TIMEOUT,
            });
        let server = [program, "--ledger", ledger, "mcp"];
        Ok(Wanted {
            env,
            hooks: hooks.into(),
            server: server.map(String::from).to_vec(),
            line,
        })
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
    let mut words = ["claude", "mcp", "add", "--scope", "user", SERVER, "--"]
        .map(String::from)
        .to_vec();
    words.extend_from_slice(server);
    words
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
    /// Tokenprobe's: the one wanted, or one of another program or ledger.
    Ours,
}

/// Whose the hook of this command is, by its form.
pub fn owner(command: &str, wanted: &Wanted) -> Owner {
    if wanted.hooks.iter().any(|hook| hook.command == command) {
        return Owner::Ours;
    }
    let words = command.strip_suffix(TAIL).and_then(words);
    match words.as_deref() {
        Some([program, flag, _]) if flag == "--ledger" && is_tokenprobe(program) => Owner::Ours,
        _ => Owner::Others,
    }
}

/// Whether the program at this path has the name of tokenprobe.
fn is_tokenprobe(program: &str) -> bool {
    let name = Path::new(program).file_stem();
    name.is_some_and(|name| name == env!("CARGO_PKG_NAME"))
}

fn text(path: &Path) -> Result<&str, Box<dyn Error>> {
    path.to_str()
        .ok_or_else(|| "a path is no text, so no command can name it".into())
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
