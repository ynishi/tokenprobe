//! `setup`: writes what to set, for the user to set by hand. It changes nothing.

use std::collections::BTreeMap;
use std::error::Error;
use std::io::{self, Write};

use crate::adapters::claude_code::settings::wanted::{Wanted, add, remove, typed};
use serde_json::{Map, Value, json};

/// Writes the settings.
pub fn run(wanted: &Wanted, port: u16) -> Result<(), Box<dyn Error>> {
    let mut out = io::stdout().lock();
    writeln!(
        out,
        "# Set these where Claude Code is started, so that it sends its events to this machine:"
    )?;
    for (name, value) in &wanted.env {
        writeln!(out, "export {name}={value}")?;
    }
    let line = &wanted.line;
    writeln!(
        out,
        "
# Leave this running, to receive them:
{line} listen --port {port}

# Give the agent the tool it labels its work with:
{}

# To undo it: unset the four variables, stop `listen`, and run
{}",
        typed(&add(&wanted.server)),
        typed(&remove())
    )?;
    if cfg!(windows) {
        writeln!(out, "\n# hooks are not offered on Windows yet")?;
        return Ok(());
    }
    writeln!(
        out,
        "
# Hooks have the agent label every message, and the permissions let it do so without asking; the
# hooks of the type `http` tell `listen` where each tool call runs. Add these to the settings.json of
# Claude Code, and take them out to undo it:
{}

# `{line} setup --port {port} install` sets all of this but `listen`, after it has shown it and asked;
# `{line} setup uninstall` takes it out.",
        serde_json::to_string_pretty(&settings(wanted))?
    )?;
    Ok(())
}

/// The hooks and the permissions as the settings file holds them.
fn settings(wanted: &Wanted) -> Value {
    // An event can have more than one hook: each is a group of its own.
    let mut groups: BTreeMap<&str, Vec<Value>> = BTreeMap::new();
    for hook in &wanted.hooks {
        groups.entry(hook.event()).or_default().push(hook.group());
    }
    let events: Map<String, Value> = groups
        .into_iter()
        .map(|(event, groups)| (event.to_string(), groups.into()))
        .collect();
    json!({ "hooks": events, "permissions": { "allow": wanted.permissions } })
}
