//! `mcp`: the one tool an agent labels its own work with while it works, over the Model Context
//! Protocol on standard input and output.
//!
//! The agent does not know the id of the prompt it is in. The client sends the id of the tool
//! call, the label is kept on that, and what it was made in is found when the rows are made: the
//! prompt, when the session itself made it; the subagent, when one did. A client that names the run
//! and the prompt with the request has that placed here, before the label is kept (ADR-185). Else
//! the hook says it at once, and so do an event of its result that `listen` receives and the record
//! of the session when it is read.
//!
//! ```text
//! a line in ─> initialize | ping | tools/list | tools/call ─> a line out
//!              a notification, a response ─> nothing
//!              bytes that are not UTF-8 ─> a parse error; the next line is read
//! ```
//!
//! The description of the tool names the accounts the core offers an agent, as `hook` does. Before
//! a ledger is there, they are those of the provided chart; the first label makes its files.
//! Neither asks anything of the calls, so a long ledger makes no label wait.
//!
//! The server is not told which agent it serves. What `_meta` says of the tool call
//! ([`tool_call_in`](crate::adapters::tool_call_in)) and the accounts it does not offer
//! ([`around_the_work`](crate::adapters::around_the_work)) are asked of all of them. What the tool
//! says a label covers goes by the name the client gives itself
//! ([`covers`](crate::adapters::covers)). A label whose tool call is named in a form no document
//! promises is kept as an estimate (REQ-49).
//!
//! What the tool could not do is its result, marked as an error, with what to do about it; so is
//! an argument it cannot take, named. An error of the protocol is only for a message it cannot
//! take.

use std::collections::BTreeSet;
use std::error::Error;
use std::io::{self, BufRead, Write};
use std::path::Path;

use crate::adapters;
use crate::adapters::shared::request::Requested;
use crate::labelling::{LABEL, SERVER};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tokenprobe_core::app;
use tokenprobe_core::app::label::{AccountAsked, Wanted};
use tokenprobe_core::domain::evidence::Strength;
use tokenprobe_core::domain::label::Subject;
use tokenprobe_core::domain::words::{AccountName, AgentId, ToolCallId, Writer};

use crate::command::label::{give, said, said_of, tags};
use crate::system;

/// The versions of the protocol that are spoken, the latest first.
const VERSIONS: [&str; 3] = ["2025-11-25", "2025-06-18", "2024-11-05"];
/// Who a label is by when the client does not name itself.
const UNNAMED: &str = "agent";

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

/// What an argument can hold, with how the schema says it. Any of them can be left out.
trait Holds {
    fn schema() -> Value;
}

impl Holds for Option<String> {
    fn schema() -> Value {
        json!({ "type": "string" })
    }
}

impl Holds for Vec<String> {
    fn schema() -> Value {
        json!({ "type": "array", "items": { "type": "string" } })
    }
}

/// Declares the arguments: what is read of them and the schema the agent is told are both made of
/// this, so neither has one the other lacks.
macro_rules! arguments {
    ($($name:ident: $holds:ty = $what:expr,)*) => {
        /// The arguments of the tool.
        #[derive(Default, Deserialize)]
        #[serde(deny_unknown_fields, default)]
        struct Arguments {
            $($name: $holds,)*
        }

        impl Arguments {
            /// The JSON Schema of them.
            fn schema() -> Value {
                let mut properties = Map::new();
                $(
                    let mut property = <$holds>::schema();
                    property["description"] = json!($what);
                    properties.insert(stringify!($name).to_string(), property);
                )*
                json!({
                    "type": "object",
                    "properties": properties,
                    "additionalProperties": false,
                })
            }
        }
    };
}

arguments! {
    account: Option<String> = "The kind of work: one of the accounts.",
    tags: Vec<String> = "What to gather it by, such as #issue:12, #commit:a1b2 or #refactor.",
    no_tags: Vec<String> = "Tags a person or an agent gave before that do not hold. One that \
                            tokenprobe gave stays; the rows tell it by what it rests on (`from`).",
    agent: Option<String> = "The id of a subagent you started, to label its work and not your own.",
}

/// Answers each message until the input ends. The ledger is opened for each, so one that is made
/// after the server started is found.
pub fn serve(ledger: &Path, mut input: impl BufRead, mut out: impl Write) -> io::Result<()> {
    let mut writer = UNNAMED.to_string();
    let mut line = Vec::new();
    loop {
        line.clear();
        if input.read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        let answered = match std::str::from_utf8(&line) {
            Ok(line) if line.trim().is_empty() => None,
            Ok(line) => answer(line, ledger, &mut writer),
            Err(_) => Some(failed(&Value::Null, PARSE_ERROR, "the line is not UTF-8")),
        };
        if let Some(answer) = answered {
            writeln!(out, "{answer}")?;
            out.flush()?;
        }
    }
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
                "serverInfo": { "name": SERVER, "version": system::VERSION },
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": [tool(ledger, writer)] }),
        "tools/call" => {
            if params["name"] != LABEL {
                return Some(failed(id, INVALID_PARAMS, "the server has no such tool"));
            }
            let arguments = params.get("arguments").cloned().unwrap_or(json!({}));
            let tool_call = adapters::tool_call_in(&params["_meta"]);
            let done = parsed(arguments).and_then(|asked| label(ledger, asked, tool_call, writer));
            let (text, is_error) = match done {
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

/// What a label covers, as it is said to a client for which nothing else is held.
const COVERS: &str = "Say what the work you are doing is for, once, when you start it. It covers \
                      the whole prompt you are in and the subagents you start; called by a \
                      subagent, it covers that subagent.";

/// The tool, with the accounts to choose from in its description, so that an agent picks one
/// without asking first. What it says a label covers is of the client that gave this name.
fn tool(ledger: &Path, client: &str) -> Value {
    let accounts = match accounts(ledger) {
        Err(error) => format!("The accounts cannot be read: {error}."),
        Ok(accounts) if accounts.is_empty() => {
            "The chart in use has no account yet; give tags alone.".to_string()
        }
        Ok(accounts) => format!("Accounts: {}.", accounts.join(", ")),
    };
    json!({
        "name": LABEL,
        "description": format!(
            "{} Call it beside your first other tool calls. {accounts}",
            adapters::covers(client).unwrap_or(COVERS)
        ),
        "inputSchema": Arguments::schema(),
    })
}

/// The accounts offered of the chart in use: the provided one while there is no ledger.
fn accounts(ledger: &Path) -> Result<Vec<String>, Box<dyn Error>> {
    let store = system::store(ledger);
    let around = adapters::around_the_work();
    let offered = app::label::offered(&around, &store.charts(), &store.rules())?;
    Ok(offered.iter().map(said).collect())
}

/// The arguments, or which one of them cannot be taken.
fn parsed(arguments: Value) -> Result<Arguments, Box<dyn Error>> {
    if let Value::Object(members) = &arguments {
        for (name, value) in members {
            let alone = Value::Object([(name.clone(), value.clone())].into_iter().collect());
            serde_json::from_value::<Arguments>(alone)
                .map_err(|error| format!("{name}: {error}"))?;
        }
    }
    serde_json::from_value(arguments).map_err(|error| format!("arguments: {error}").into())
}

fn label(
    ledger: &Path,
    arguments: Arguments,
    tool_call: Option<Requested<'_>>,
    writer: &str,
) -> Result<String, Box<dyn Error>> {
    let mut within = None;
    // A subagent that is named rests on nothing of the request.
    let mut strength = Strength::Record;
    let subject = match (&arguments.agent, tool_call) {
        (Some(agent), _) => {
            Subject::Agent(AgentId::new(agent).map_err(|error| format!("agent: {error}"))?)
        }
        (
            None,
            Some(Requested {
                member,
                id,
                within: said,
                strength: held,
            }),
        ) => {
            strength = held;
            let id = id
                .as_str()
                .ok_or_else(|| format!("{member}: the id of this tool call is not a text"))?;
            let id = ToolCallId::new(id).map_err(|error| format!("{member}: {error}"))?;
            within = said.map(|placed| (id.clone(), placed));
            Subject::MadeWith(id)
        }
        (None, None) => {
            return Err(
                "the client sent no id of this tool call, so what it was made in cannot \
                        be found; use the command `label`"
                    .into(),
            );
        }
    };
    if let Some(account) = &arguments.account {
        AccountName::kept(account).map_err(|error| format!("account: {error}"))?;
    }
    let given = tags(&arguments.tags).map_err(|error| format!("tags: {error}"))?;
    let taken = tags(&arguments.no_tags).map_err(|error| format!("no_tags: {error}"))?;
    if let Some(tag) = given.intersection(&taken).next() {
        return Err(format!("tags and no_tags both name {tag}; give it in one of them").into());
    }
    let wanted = Wanted {
        on: BTreeSet::from([subject]),
        account: match arguments.account {
            Some(name) => AccountAsked::Name(name),
            None => AccountAsked::Nothing,
        },
        // The agent labels while it works: what it says is a record, and the later one holds.
        corrects: false,
        tags: given,
        no_tags: taken,
    };
    let by = Writer::new(writer).or_else(|_| Writer::new(UNNAMED))?;
    let store = system::store(ledger);
    // First, so that no label is kept whose place could not be. A place with no label is on nothing.
    if let Some((tool_call, placed)) = within {
        app::label::placed(tool_call, placed, &mut store.labels())?;
    }
    Ok(said_of(give(&store, &wanted, &by, strength)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The schema as the agents have had it: what they send is made after this.
    #[test]
    fn the_schema_is_the_one_the_agents_know() {
        let expected = json!({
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
                    "description": "Tags a person or an agent gave before that do not hold. One that tokenprobe gave stays; the rows tell it by what it rests on (`from`).",
                },
                "agent": {
                    "type": "string",
                    "description": "The id of a subagent you started, to label its work and not your own.",
                },
            },
            "additionalProperties": false,
        });
        assert_eq!(Arguments::schema(), expected);
        let ledger = std::env::temp_dir().join("tokenprobe_no_ledger.jsonl");
        assert_eq!(tool(&ledger, UNNAMED)["inputSchema"], expected);
    }

    /// What the schema offers is taken as it says.
    #[test]
    fn every_argument_of_the_schema_is_read() {
        let schema = Arguments::schema();
        for (name, property) in schema["properties"].as_object().expect("members") {
            let value = match property["type"].as_str() {
                Some("string") => json!("a"),
                Some("array") => json!(["a"]),
                other => panic!("{name}: {other:?}"),
            };
            let given = Value::Object(Map::from_iter([(name.clone(), value)]));
            assert!(parsed(given).is_ok(), "{name}");
        }
    }
}
