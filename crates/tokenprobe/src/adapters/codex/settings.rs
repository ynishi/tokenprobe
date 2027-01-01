//! What Codex is to be set to, as the text of each setting. Nothing here is put anywhere: `setup`
//! writes it out for the user (ADR-186).
//!
//! ```text
//! the names, the command of the MCP server ─> the commands that add and remove it
//! the names ─────────────────────────────> what lets the tool be used without asking
//! the program and its ledger, the port ──> the five hooks, as `hooks.json` holds them
//! ```

use std::collections::BTreeMap;

use serde::Serialize;

use super::hook::event;

/// The seconds a hook is given.
const TIMEOUT: u64 = 10;
/// How the command of a hook ends: a program that does not know `--for` fails in a way that Codex
/// takes for a refusal.
const TAIL: &str = " || true";

/// The command that adds the MCP server that `server` serves, a word each.
pub fn add(name: &str, server: &[String]) -> Vec<String> {
    let words = ["codex", "mcp", "add", name, "--"];
    words
        .into_iter()
        .map(String::from)
        .chain(server.iter().cloned())
        .collect()
}

/// The command that removes it, a word each.
pub fn remove(name: &str) -> Vec<String> {
    ["codex", "mcp", "remove", name].map(String::from).to_vec()
}

/// What lets this tool of the server, and no other, be used without asking: as `config.toml` holds
/// it.
pub fn approval(name: &str, tool: &str) -> String {
    format!("[mcp_servers.{name}.tools.{tool}]\napproval_mode = \"approve\"")
}

/// The command the hooks run. `line` is the program and its ledger, as a shell takes them, and
/// `agent` what `--for` is given to name Codex.
pub fn hook_command(line: &str, agent: &str, port: u16) -> String {
    format!("{line} hook --for {agent} --port {port}{TAIL}")
}

// The members of each type are in the order of their names, which is the order they are written in.

/// The hooks, as `hooks.json` holds them.
#[derive(Debug, Serialize)]
pub struct Hooks<'a> {
    hooks: BTreeMap<&'static str, [Group<'a>; 1]>,
}

#[derive(Debug, Serialize)]
struct Group<'a> {
    hooks: [Hook<'a>; 1],
    #[serde(skip_serializing_if = "Option::is_none")]
    matcher: Option<&'static str>,
}

#[derive(Debug, Serialize)]
struct Hook<'a> {
    command: &'a str,
    timeout: u64,
    #[serde(rename = "type")]
    kind: &'static str,
}

/// The five hooks, each of which runs `command`.
pub fn hooks(command: &str) -> Hooks<'_> {
    let events = event::ALL.into_iter().map(|name| {
        let hook = Hook {
            command,
            timeout: TIMEOUT,
            kind: "command",
        };
        let group = Group {
            hooks: [hook],
            matcher: (name == event::PRE_TOOL).then_some("*"),
        };
        (name, [group])
    });
    Hooks {
        hooks: events.collect(),
    }
}
