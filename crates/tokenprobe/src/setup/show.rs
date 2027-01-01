//! `setup`: writes what to set, for the user to set by hand. It changes nothing.

use std::collections::BTreeMap;
use std::error::Error;
use std::io::{self, Write};

use crate::adapters::Agent;
use crate::adapters::antigravity::settings as of_the_client;
use crate::adapters::claude_code::settings::wanted::{Wanted, add, remove};
use crate::adapters::codex::settings;
use crate::adapters::shared::shell::typed;
use serde_json::{Map, Value, json};

use crate::labelling::{LABEL, Labelling, SERVER};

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
        typed(&add(wanted.name, &wanted.server)),
        typed(&remove(wanted.name))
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

/// Writes the settings of Codex.
pub fn of_codex(labelling: &Labelling, port: u16) -> Result<(), Box<dyn Error>> {
    let mut out = io::stdout().lock();
    let line = labelling.line();
    writeln!(
        out,
        "# Nothing is changed by this: set it by hand. Leave this running, so that the branch is
# seen and the rows come while a session is at work:
{line} listen --port {port}

# Give the agent the tool it labels its work with:
{}

# So that it uses that tool without asking, add this to `config.toml` of Codex
# (in `.codex` in your home directory, or below `CODEX_HOME` when that is set). It is of the tool
# `{LABEL}` alone:
{}",
        typed(&settings::add(SERVER, &labelling.server())),
        settings::approval(SERVER, LABEL)
    )?;
    if cfg!(windows) {
        writeln!(out, "\n# hooks are not offered on Windows yet")?;
    } else {
        let command = settings::hook_command(line, Agent::Codex.typed(), port);
        let hooks = settings::hooks(&command);
        writeln!(
            out,
            "
# Hooks have the agent label every message and tell `listen` where each tool call runs. Add these to
# `hooks.json` beside that file; do not put this in the place of a file that is there. Add each at the
# END of the list of its event: Codex asks again about a hook whose place in a list changed.
{}

# Then trust them in Codex with `/hooks`: they do not run before that. Codex asks again when one of
# them changes.",
            serde_json::to_string_pretty(&hooks)?
        )?;
    }
    writeln!(
        out,
        "
# `listen` reads the session records of Codex, below `sessions` of that directory. Without any of the
# above but `listen`, it reads them at its start, and the rows have no branch.
#
# To undo it: take the hooks out of `hooks.json` and the lines out of `config.toml`, and run
{}",
        typed(&settings::remove(SERVER))
    )?;
    Ok(())
}

/// Writes the settings of the Antigravity CLI. `endpoint` is where `listen` takes its events.
pub fn of_antigravity(
    labelling: &Labelling,
    endpoint: &str,
    port: u16,
) -> Result<(), Box<dyn Error>> {
    let mut out = io::stdout().lock();
    let line = labelling.line();
    writeln!(
        out,
        "# Nothing is changed by this: set it by hand. Set these in the shell that starts the
# Antigravity CLI, so that it sends its events to this machine:"
    )?;
    for (name, value) in of_the_client::variables(endpoint) {
        writeln!(out, "export {name}={value}")?;
    }
    writeln!(
        out,
        "
# Leave this running, to receive them and what the hooks send. What is sent while it does not run is
# lost, and nothing shows you that:
{line} listen --port {port}

# Give the agent the tool it labels its work with:
{}

# So that it uses that tool without asking, add this to `permissions.allow` in the settings of the
# Antigravity CLI. It is of the tool `{LABEL}` alone:
{}

# The events it sends hold the mail address and the account id of the user. `listen` does not read
# them and keeps neither.",
        typed(&of_the_client::add(SERVER, &labelling.server())),
        of_the_client::permission(SERVER, LABEL),
    )?;
    if cfg!(windows) {
        writeln!(out, "\n# hooks are not offered on Windows yet")?;
    } else {
        let command = of_the_client::hook_command(line, Agent::Antigravity.typed(), port);
        let hooks = of_the_client::hooks(&command);
        writeln!(
            out,
            "
# Hooks have the agent label every message, and tell `listen` where each response is made and what
# started a subagent. Add the member `{}` of this to its `hooks.json` (in `.gemini/config` in your
# home directory), beside what that holds; do not put this in the place of a file that is there.
{}",
            of_the_client::HOOKS_NAME,
            serde_json::to_string_pretty(&hooks)?
        )?;
    }
    // Where no hooks are offered there is no member of them to take out.
    let hooks_out = if cfg!(windows) {
        String::new()
    } else {
        let name = of_the_client::HOOKS_NAME;
        format!("take the member `{name}` out of `hooks.json`, ")
    };
    writeln!(
        out,
        "
# To undo it: {hooks_out}remove the variables and the line of
# `permissions.allow`, and run
{}",
        typed(&of_the_client::remove(SERVER))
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
