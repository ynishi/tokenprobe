//! What the Antigravity CLI is to be set to, as the text of each setting. Nothing here is put
//! anywhere: `setup` writes it out for the user (ADR-187, ADR-188).
//!
//! ```text
//! the endpoint of `listen` ────────> the variables of the shell that starts the client
//! the names, the command of the MCP server ─> the commands that add and remove it
//! the names ──────────────────────> what lets the tool be used without asking
//! the program and its ledger, the port ──> the two hooks, as `hooks.json` holds them
//! ```

use std::collections::BTreeMap;

use serde::Serialize;

use super::hook::event;

/// The name the hooks stand under in `hooks.json`: to take them out is to take out this one member.
pub const HOOKS_NAME: &str = "tokenprobe";
/// The seconds a hook is given.
const TIMEOUT: u64 = 10;

/// The variables that make the client send its events to `endpoint`, each with its value.
pub fn variables(endpoint: &str) -> [(&'static str, String); 5] {
    [
        ("ANTIGRAVITY_OTEL_ENABLED", "true".to_owned()),
        ("ANTIGRAVITY_OTEL_LOGS_EXPORTER", "otlp".to_owned()),
        ("ANTIGRAVITY_OTEL_TRACES_EXPORTER", "none".to_owned()),
        (
            "ANTIGRAVITY_OTEL_EXPORTER_OTLP_ENDPOINT",
            endpoint.to_owned(),
        ),
        (
            "ANTIGRAVITY_OTEL_EXPORTER_OTLP_PROTOCOL",
            "http/json".to_owned(),
        ),
    ]
}

/// The command that adds the MCP server that `server` serves, a word each.
pub fn add(name: &str, server: &[String]) -> Vec<String> {
    let words = ["agy", "mcp", "add", name, "--"];
    words
        .into_iter()
        .map(String::from)
        .chain(server.iter().cloned())
        .collect()
}

/// The command that removes it, a word each.
pub fn remove(name: &str) -> Vec<String> {
    ["agy", "mcp", "remove", name].map(String::from).to_vec()
}

/// What lets this tool of the server, and no other, be used without asking: as `permissions.allow`
/// of the settings holds it.
pub fn permission(name: &str, tool: &str) -> String {
    format!("mcp({name}/{tool})")
}

/// The command the hooks run. `line` is the program and its ledger, as a shell takes them, and
/// `agent` what `--for` is given to name this client. A hook that fails is passed over by the
/// client, so nothing is put after it.
pub fn hook_command(line: &str, agent: &str, port: u16) -> String {
    format!("{line} hook --for {agent} --port {port}")
}

/// The hooks, as `hooks.json` holds them: under [`HOOKS_NAME`], by the names of the events.
#[derive(Debug, Serialize)]
pub struct Hooks<'a>(BTreeMap<&'static str, BTreeMap<&'static str, [Entry<'a>; 1]>>);

/// What stands in the list of an event: that of a tool holds its hooks with the tools they are for.
#[derive(Debug, Serialize)]
#[serde(untagged)]
enum Entry<'a> {
    Hook(Hook<'a>),
    Group(Group<'a>),
}

#[derive(Debug, Serialize)]
struct Group<'a> {
    matcher: &'static str,
    hooks: [Hook<'a>; 1],
}

#[derive(Debug, Serialize)]
struct Hook<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    command: &'a str,
    timeout: u64,
}

/// The two hooks, each of which runs `command`. That after a tool asks for every tool: the names the
/// client compares are not surely those it hands the hook, so the hook picks its own.
pub fn hooks(command: &str) -> Hooks<'_> {
    let hook = || Hook {
        kind: "command",
        command,
        timeout: TIMEOUT,
    };
    let group = Group {
        matcher: "*",
        hooks: [hook()],
    };
    let events = BTreeMap::from([
        (event::PRE_INVOCATION, [Entry::Hook(hook())]),
        (event::POST_TOOL, [Entry::Group(group)]),
    ]);
    Hooks(BTreeMap::from([(HOOKS_NAME, events)]))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn the_hooks_are_the_two_events_under_one_name() {
        let written = serde_json::to_value(hooks("run")).expect("JSON");
        let hook = json!({ "type": "command", "command": "run", "timeout": TIMEOUT });
        let wanted: Value = json!({ HOOKS_NAME: {
            event::PRE_INVOCATION: [hook],
            event::POST_TOOL: [{ "matcher": "*", "hooks": [hook] }],
        } });
        assert_eq!(written, wanted);
    }
}
