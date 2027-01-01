//! The MCP server as Claude Code has it for the user: read in its file, and changed with its command
//! alone.
//!
//! ```text
//! registered  .claude.json ─> `mcpServers.tokenprobe` ─> not there | its command | no command
//! ran         the words of a command ─> `claude` ─> done, or why not
//! ```
//!
//! The file is in the directory `CLAUDE_CONFIG_DIR` names, else in the home directory. It is never
//! written here. One that cannot be read, is not JSON or has another shape is an error, since what
//! is there then cannot be told: mend it, or set by hand what `tokenprobe setup` writes.

use std::io;
use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;

use super::file::{SettingsError, home, named_directory, text_of};

/// Why `claude` did not do what it was asked.
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    /// There is no such program.
    #[error("`claude` is not found")]
    NotFound,
    /// It could not be run.
    #[error("`claude` could not be run: {0}")]
    NotRun(io::Error),
    /// It ran and failed.
    #[error("`claude` refused: {0}")]
    Refused(String),
}

/// What Claude Code has under the name of the MCP server.
#[derive(Debug, PartialEq, Eq)]
pub enum Registered {
    /// Nothing.
    Not,
    /// A server this command serves, a word each.
    Command(Vec<String>),
    /// A server that is reached and not started.
    Remote,
}

/// Reads what Claude Code has under this name.
pub fn registered(name: &str) -> Result<Registered, SettingsError> {
    let path = place()?;
    match text_of(&path)? {
        None => Ok(Registered::Not),
        Some(text) => found(&text, name).map_err(|why| SettingsError::Form { path, why }),
    }
}

/// Runs a command of Claude Code.
pub fn ran(words: &[String]) -> Result<(), ClientError> {
    let Some((program, rest)) = words.split_first() else {
        return Ok(());
    };
    let out = Command::new(program).args(rest).output();
    let out = out.map_err(|why| match why.kind() {
        io::ErrorKind::NotFound => ClientError::NotFound,
        _ => ClientError::NotRun(why),
    })?;
    if out.status.success() {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&out.stderr);
    Err(ClientError::Refused(why.trim().to_string()))
}

fn place() -> Result<PathBuf, SettingsError> {
    let directory = named_directory().map_or_else(home, Ok)?;
    Ok(directory.join(".claude.json"))
}

fn found(text: &str, name: &str) -> Result<Registered, String> {
    let value: Value =
        serde_json::from_str(text).map_err(|error| format!("it is not JSON: {error}"))?;
    let members = value.as_object().ok_or("it is not an object")?;
    let Some(servers) = members.get("mcpServers") else {
        return Ok(Registered::Not);
    };
    let servers = servers.as_object().ok_or("`mcpServers` is not an object")?;
    let Some(server) = servers.get(name) else {
        return Ok(Registered::Not);
    };
    let shape = || format!("`mcpServers.{name}` has another shape");
    let server = server.as_object().ok_or_else(shape)?;
    let Some(command) = server.get("command") else {
        return Ok(Registered::Remote);
    };
    let args = match server.get("args") {
        None => &[],
        Some(args) => args.as_array().ok_or_else(shape)?.as_slice(),
    };
    let words = [command].into_iter().chain(args);
    let words: Option<Vec<String>> = words.map(|word| word.as_str().map(String::from)).collect();
    words.map(Registered::Command).ok_or_else(shape)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_registered_is_read_and_another_shape_is_refused() {
        let command = |words: &[&str]| {
            Registered::Command(words.iter().map(|word| word.to_string()).collect())
        };
        for (text, held) in [
            ("{}", Registered::Not),
            (r#"{"mcpServers":{"other":{}}}"#, Registered::Not),
            (
                r#"{"mcpServers":{"tokenprobe":{"url":"x"}}}"#,
                Registered::Remote,
            ),
            (
                r#"{"mcpServers":{"tokenprobe":{"command":"a"}}}"#,
                command(&["a"]),
            ),
            (
                r#"{"mcpServers":{"tokenprobe":{"command":"a","args":["b","c"]}}}"#,
                command(&["a", "b", "c"]),
            ),
        ] {
            assert_eq!(found(text, "tokenprobe"), Ok(held), "{text}");
        }
        for text in [
            "",
            "[]",
            r#"{"mcpServers":[]}"#,
            r#"{"mcpServers":{"tokenprobe":1}}"#,
            r#"{"mcpServers":{"tokenprobe":{"command":1}}}"#,
            r#"{"mcpServers":{"tokenprobe":{"command":"a","args":"b"}}}"#,
        ] {
            assert!(found(text, "tokenprobe").is_err(), "{text}");
        }
    }
}
