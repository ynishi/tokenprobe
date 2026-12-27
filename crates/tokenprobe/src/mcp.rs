//! `mcp`: the one tool an agent labels its own work with while it works, over the Model Context
//! Protocol on standard input and output.
//!
//! The agent does not know the id of the prompt it is in. The client sends the id of the tool
//! call, the label is kept on that, and the import finds what it was made in: the prompt, when
//! the session itself made it; the subagent, when one did.
//!
//! ```text
//! a line in ─> initialize | ping | tools/list | tools/call ─> a line out
//!              a notification, a response ─> nothing
//! ```
//!
//! What the tool could not do is its result, marked as an error, with what to do about it. An
//! error of the protocol is only for a message it cannot take.

use std::error::Error;
use std::io::{self, BufRead, Write};
use std::path::Path;

use serde::Deserialize;
use serde_json::{Value, json};
use tokenprobe_core::app;
use tokenprobe_core::domain::label::{Strength, Subject};
use tokenprobe_core::domain::words::{AgentId, ToolCallId, Writer};

use crate::labelling::{self, Asked};
use crate::ledger::LedgerFile;

/// The versions of the protocol that are spoken, the latest first.
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// The name of the tool.
const LABEL: &str = "label";
/// The member of `_meta` Claude Code puts the id of the tool call in.
const TOOL_CALL: &str = "claudecode/toolUseId";
/// Who a label is by when the client does not name itself.
const UNNAMED: &str = "agent";

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

/// The arguments of the tool.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Arguments {
    account: Option<String>,
    tags: Vec<String>,
    no_tags: Vec<String>,
    agent: Option<String>,
}

/// Answers each message until the input ends. The ledger is opened for each, so one that is made
/// after the server started is found.
pub fn serve(ledger: &Path, input: impl BufRead, mut out: impl Write) -> io::Result<()> {
    let mut writer = UNNAMED.to_string();
    for line in input.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        if let Some(answer) = answer(&line, ledger, &mut writer) {
            writeln!(out, "{answer}")?;
            out.flush()?;
        }
    }
    Ok(())
}

fn answer(line: &str, ledger: &Path, writer: &mut String) -> Option<Value> {
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return Some(failed(&Value::Null, PARSE_ERROR, "the line is not JSON"));
    };
    let id = message.get("id");
    let Some(method) = message.get("method").and_then(Value::as_str) else {
        let is_response = message.get("result").is_some() || message.get("error").is_some();
        let id = id.unwrap_or(&Value::Null);
        let refused = || failed(id, INVALID_REQUEST, "the message names no method");
        return (!is_response).then(refused);
    };
    // Without an id it is a notification, which is not answered.
    let id = id?;
    let params = message.get("params").unwrap_or(&Value::Null);
    let result = match method {
        "initialize" => {
            if let Some(name) = params["clientInfo"]["name"].as_str() {
                *writer = name.to_string();
            }
            let asked = params["protocolVersion"].as_str();
            let known = VERSIONS.into_iter().find(|known| Some(*known) == asked);
            json!({
                "protocolVersion": known.unwrap_or(VERSIONS[0]),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "tokenprobe", "version": env!("CARGO_PKG_VERSION") },
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": [tool(ledger)] }),
        "tools/call" => {
            if params["name"] != LABEL {
                return Some(failed(id, INVALID_PARAMS, "the server has no such tool"));
            }
            let arguments = params.get("arguments").cloned().unwrap_or(json!({}));
            let arguments = match serde_json::from_value(arguments) {
                Ok(arguments) => arguments,
                Err(error) => return Some(failed(id, INVALID_PARAMS, &error.to_string())),
            };
            let tool_call = params["_meta"][TOOL_CALL].as_str();
            let (text, is_error) = match label(ledger, arguments, tool_call, writer) {
                Ok(text) => (text, false),
                Err(error) => (error.to_string(), true),
            };
            json!({ "content": [{ "type": "text", "text": text }], "isError": is_error })
        }
        _ => {
            return Some(failed(
                id,
                METHOD_NOT_FOUND,
                "the server has no such method",
            ));
        }
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

fn failed(id: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// The tool, with the accounts of the ledger in its description, so that an agent picks one
/// without asking first.
fn tool(ledger: &Path) -> Value {
    let accounts = accounts(ledger).unwrap_or_default();
    let accounts = if accounts.is_empty() {
        "The chart in use has no account yet; give tags alone.".to_string()
    } else {
        format!("Accounts: {}.", accounts.join(", "))
    };
    json!({
        "name": LABEL,
        "description": format!(
            "Say what the work you are doing is for, once, when you start it. It covers the \
             whole prompt you are in and the subagents you start; called by a subagent, it \
             covers that subagent. Call it beside your first other tool calls. {accounts}"
        ),
        "inputSchema": {
            "type": "object",
            "properties": {
                "account": {
                    "type": "string",
                    "description": "The kind of work: one of the accounts.",
                },
                "tags": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "What to gather it by, such as #issue:12, #commit:a1b2 or #refactor.",
                },
                "no_tags": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Tags given before that do not hold.",
                },
                "agent": {
                    "type": "string",
                    "description": "The id of a subagent you started, to label its work and not your own.",
                },
            },
            "additionalProperties": false,
        },
    })
}

fn accounts(ledger: &Path) -> Result<Vec<String>, Box<dyn Error>> {
    let (book, _) = app::book(&LedgerFile::existing(ledger)?)?;
    let accounts = labelling::active(book.charts().used());
    let said = accounts.map(|account| match account.description() {
        Some(what) => format!("{} ({what})", account.name()),
        None => account.name().to_string(),
    });
    Ok(said.collect())
}

fn label(
    ledger: &Path,
    arguments: Arguments,
    tool_call: Option<&str>,
    writer: &str,
) -> Result<String, Box<dyn Error>> {
    let subject = match (&arguments.agent, tool_call) {
        (Some(agent), _) => Subject::Agent(AgentId::new(agent)?),
        (None, Some(tool_call)) => Subject::MadeWith(ToolCallId::new(tool_call)?),
        (None, None) => {
            return Err(
                "the client sent no id of this tool call, so what it was made in cannot \
                        be found; use the command `label`"
                    .into(),
            );
        }
    };
    let asked = Asked {
        account: arguments.account,
        no_account: false,
        tags: arguments.tags,
        no_tags: arguments.no_tags,
    };
    let by = Writer::new(writer).or_else(|_| Writer::new(UNNAMED))?;
    let ledger = LedgerFile::existing(ledger)?;
    let given = labelling::give(&ledger, &[subject], &asked, &by, Strength::Record)?;
    Ok(format!(
        "labels: {} new, {} held already",
        given.new, given.already
    ))
}
