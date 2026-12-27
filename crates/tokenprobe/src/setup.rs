//! `setup`: writes what to set so that Claude Code sends its events to `listen` and has the tool
//! `label`. It changes nothing: setting it is the user's.

use std::error::Error;
use std::io::{self, Write};
use std::path::Path;

use crate::listen::endpoint;

/// Writes the settings for a ledger and a port.
pub fn run(ledger: &Path, port: u16) -> Result<(), Box<dyn Error>> {
    let program = std::env::current_exe()?;
    let (program, ledger) = (word(&program)?, word(&std::path::absolute(ledger)?)?);
    let endpoint = endpoint(port);
    writeln!(
        io::stdout(),
        "# Set these where Claude Code is started, so that it sends its events to this machine:
export CLAUDE_CODE_ENABLE_TELEMETRY=1
export OTEL_LOGS_EXPORTER=otlp
export OTEL_EXPORTER_OTLP_PROTOCOL=http/json
export OTEL_EXPORTER_OTLP_ENDPOINT={endpoint}

# Leave this running, to receive them:
{program} --ledger {ledger} listen --port {port}

# Give the agent the tool it labels its work with:
claude mcp add --scope user tokenprobe -- {program} --ledger {ledger} mcp

# To undo it: unset the four variables, stop `listen`, and run
claude mcp remove --scope user tokenprobe"
    )?;
    Ok(())
}

/// The path as one word of a shell.
fn word(path: &Path) -> Result<String, Box<dyn Error>> {
    let text = path
        .to_str()
        .ok_or("a path is no text, so no command can name it")?;
    let is_plain = |c: char| c.is_ascii_alphanumeric() || "/._-+:@%,=".contains(c);
    if text.chars().all(is_plain) {
        Ok(text.to_string())
    } else {
        Ok(format!("'{}'", text.replace('\'', r"'\''")))
    }
}
