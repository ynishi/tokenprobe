//! What the Antigravity CLI is to be set to, as the text of each setting. Nothing here is put
//! anywhere: `setup` writes it out for the user (ADR-187).
//!
//! ```text
//! the endpoint of `listen` ────────> the variables of the shell that starts the client
//! the names, the command of the MCP server ─> the commands that add and remove it
//! the names ──────────────────────> what lets the tool be used without asking
//! ```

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
