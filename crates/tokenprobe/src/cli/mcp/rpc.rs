//! The words of the protocol: a line of standard input read as a JSON-RPC
//! message, and the messages the server writes back (ADR-112).
//!
//! ```text
//! a line ──> Incoming::of ─┬─ Request { id, method, params }
//!                          ├─ Notification { method }         (no answer)
//!                          ├─ Response                        (no answer)
//!                          └─ Err(Outgoing)  -32700 not JSON | -32600 not a request
//! Outgoing::result(id, value) | Outgoing::error(id, code, message)
//!   ──> to_line: one line of JSON, no line break inside
//! ```
//!
//! Invariants:
//!
//! - This module alone knows the words of JSON-RPC and of the protocol's
//!   handshake; the tools are [`super::tools`]'s.
//! - An error of JSON-RPC is only for a message the protocol cannot take: a
//!   line that is not JSON, a message that is not a request, a method that is
//!   not known, arguments of the wrong form. What a tool could not do is the
//!   tool's result, never an error of JSON-RPC.
//! - A response the client sends (an object with no `method` and a `result`
//!   or an `error`) is never answered, as JSON-RPC 2.0 says.
//! - The versions of the protocol the server speaks are [`PROTOCOL_VERSIONS`]
//!   alone. The handshake answers the version a client asks when it is one of
//!   them, and the latest of them otherwise, which is the protocol's rule for a
//!   version the server does not speak.

use serde_json::{Map, Value, json};

/// The versions of the protocol the server speaks, the latest first: those that
/// open with the handshake `initialize`.
pub(super) const PROTOCOL_VERSIONS: [&str; 4] =
    ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// The name the server gives itself in the handshake.
pub(super) const SERVER_NAME: &str = "tokenprobe";

/// The line is not JSON.
pub(super) const PARSE_ERROR: i64 = -32700;
/// The JSON is not a request of JSON-RPC 2.0.
pub(super) const INVALID_REQUEST: i64 = -32600;
/// The method is not one the server has.
pub(super) const METHOD_NOT_FOUND: i64 = -32601;
/// The arguments are not of the form the method takes.
pub(super) const INVALID_PARAMS: i64 = -32602;

/// A message the client sent.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Incoming {
    /// A request, to be answered under its id.
    Request {
        /// The id to answer under, as the client wrote it.
        id: Value,
        /// The method.
        method: String,
        /// The parameters; `Value::Null` when there are none.
        params: Value,
    },
    /// A notification, which is never answered.
    Notification {
        /// The method.
        method: String,
    },
    /// A response: an object with no method and a `result` or an `error`,
    /// which is never answered.
    Response,
}

impl Incoming {
    /// The message `line` holds.
    ///
    /// # Errors
    ///
    /// The answer to write when the line is not a message: [`PARSE_ERROR`] for
    /// a line that is not JSON, [`INVALID_REQUEST`] for JSON that is not a
    /// request of JSON-RPC 2.0, under the id of the message when it has one
    /// that can be read, and `null` otherwise.
    pub(super) fn of(line: &str) -> Result<Self, Outgoing> {
        let value: Value = serde_json::from_str(line)
            .map_err(|_| Outgoing::error(Value::Null, PARSE_ERROR, "the line is not JSON"))?;
        let Value::Object(mut object) = value else {
            return Err(Outgoing::error(
                Value::Null,
                INVALID_REQUEST,
                "the message is not a JSON object",
            ));
        };
        if !object.contains_key("method")
            && (object.contains_key("result") || object.contains_key("error"))
        {
            return Ok(Self::Response);
        }
        let id = object.remove("id");
        let answer_to = id.clone().filter(is_id).unwrap_or(Value::Null);
        if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return Err(Outgoing::error(
                answer_to,
                INVALID_REQUEST,
                "the message is not of JSON-RPC 2.0",
            ));
        }
        let Some(Value::String(method)) = object.remove("method") else {
            return Err(Outgoing::error(
                answer_to,
                INVALID_REQUEST,
                "the message names no method",
            ));
        };
        match id {
            None => Ok(Self::Notification { method }),
            Some(id) if is_id(&id) => Ok(Self::Request {
                id,
                method,
                params: object.remove("params").unwrap_or(Value::Null),
            }),
            Some(_) => Err(Outgoing::error(
                Value::Null,
                INVALID_REQUEST,
                "the id of the request is not a string or a number",
            )),
        }
    }
}

/// Whether `value` can be the id of a request: a string or a number.
fn is_id(value: &Value) -> bool {
    matches!(value, Value::String(_) | Value::Number(_))
}

/// A message the server writes.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Outgoing(Value);

impl Outgoing {
    /// The result of the request `id`.
    pub(super) fn result(id: Value, result: Value) -> Self {
        Self(json!({"jsonrpc": "2.0", "id": id, "result": result}))
    }

    /// The error of the request `id`: a JSON-RPC error, for a message the
    /// protocol cannot take.
    pub(super) fn error(id: Value, code: i64, message: &str) -> Self {
        Self(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {"code": code, "message": message},
        }))
    }

    /// The message as one line of JSON, without its line break.
    ///
    /// # Errors
    ///
    /// The error of serde, which a value made of JSON values does not have.
    pub(super) fn to_line(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(&self.0)
    }

    /// The message as a value, for the tests.
    #[cfg(test)]
    pub(super) fn value(&self) -> &Value {
        &self.0
    }
}

/// The result of `initialize`: the version the client asked when the server
/// speaks it, else the latest the server speaks; the server has tools.
pub(super) fn initialize_result(params: &Value) -> Value {
    let asked = params.get("protocolVersion").and_then(Value::as_str);
    let version = asked
        .and_then(|asked| PROTOCOL_VERSIONS.iter().find(|known| **known == asked))
        .copied()
        .unwrap_or(PROTOCOL_VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": {"tools": {}},
        "serverInfo": {"name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION")},
    })
}

/// What `tools/call` asks: the tool's name, its arguments, and the id of the
/// tool call the agent gave in `_meta`, when there is one.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ToolCallAsked {
    /// The name of the tool.
    pub(super) name: String,
    /// The arguments; empty when none were given.
    pub(super) arguments: Map<String, Value>,
    /// The id of the tool call, from `_meta` `claudecode/toolUseId`.
    pub(super) tool_use_id: Option<String>,
}

/// The member of `_meta` that carries the id of the tool call.
pub(super) const TOOL_USE_ID: &str = "claudecode/toolUseId";

impl ToolCallAsked {
    /// What the parameters of `tools/call` ask.
    ///
    /// # Errors
    ///
    /// A sentence for [`INVALID_PARAMS`]: the parameters are not an object, or
    /// name no tool, or their arguments are not an object.
    pub(super) fn of(params: &Value) -> Result<Self, &'static str> {
        let Value::Object(params) = params else {
            return Err("the parameters are not an object");
        };
        let Some(Value::String(name)) = params.get("name") else {
            return Err("the parameters name no tool");
        };
        let arguments = match params.get("arguments") {
            None | Some(Value::Null) => Map::new(),
            Some(Value::Object(arguments)) => arguments.clone(),
            Some(_) => return Err("the arguments are not an object"),
        };
        let tool_use_id = params
            .get("_meta")
            .and_then(|meta| meta.get(TOOL_USE_ID))
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .map(str::to_owned);
        Ok(Self {
            name: name.clone(),
            arguments,
            tool_use_id,
        })
    }
}

/// The result of a tool: its text, and whether the tool could not do what it
/// was asked.
pub(super) fn tool_result(text: &str, is_error: bool) -> Value {
    json!({
        "content": [{"type": "text", "text": text}],
        "isError": is_error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_is_not_json_is_a_parse_error_under_a_null_id() {
        let error = Incoming::of("{not json").expect_err("not JSON");
        assert_eq!(error.value()["error"]["code"], json!(PARSE_ERROR));
        assert_eq!(error.value()["id"], Value::Null);
    }

    #[test]
    fn a_message_without_an_id_is_a_notification() {
        let incoming = Incoming::of(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
            .expect("read");
        assert_eq!(
            incoming,
            Incoming::Notification {
                method: "notifications/initialized".to_owned()
            }
        );
    }

    #[test]
    fn a_request_keeps_its_id_and_its_parameters() {
        let incoming = Incoming::of(r#"{"jsonrpc":"2.0","id":7,"method":"ping","params":{"a":1}}"#)
            .expect("read");
        assert_eq!(
            incoming,
            Incoming::Request {
                id: json!(7),
                method: "ping".to_owned(),
                params: json!({"a": 1}),
            }
        );
    }

    #[test]
    fn a_response_the_client_sends_is_not_answered() {
        for line in [
            r#"{"jsonrpc":"2.0","id":1,"result":{}}"#,
            r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32601,"message":"no"}}"#,
        ] {
            assert_eq!(Incoming::of(line), Ok(Incoming::Response), "{line}");
        }
    }

    #[test]
    fn a_message_of_another_version_or_without_a_method_is_an_invalid_request() {
        for line in [
            r#"{"jsonrpc":"1.0","id":1,"method":"ping"}"#,
            r#"{"jsonrpc":"2.0","id":1}"#,
            r#"[1,2]"#,
        ] {
            let error = Incoming::of(line).expect_err(line);
            assert_eq!(
                error.value()["error"]["code"],
                json!(INVALID_REQUEST),
                "{line}"
            );
        }
    }

    #[test]
    fn the_handshake_answers_a_version_it_speaks_and_the_latest_otherwise() {
        let known = initialize_result(&json!({"protocolVersion": "2025-06-18"}));
        assert_eq!(known["protocolVersion"], json!("2025-06-18"));
        let unknown = initialize_result(&json!({"protocolVersion": "1900-01-01"}));
        assert_eq!(unknown["protocolVersion"], json!(PROTOCOL_VERSIONS[0]));
        assert_eq!(unknown["capabilities"], json!({"tools": {}}));
        assert_eq!(unknown["serverInfo"]["name"], json!(SERVER_NAME));
    }

    #[test]
    fn a_tool_call_takes_the_id_of_the_tool_call_from_its_meta() {
        let asked = ToolCallAsked::of(&json!({
            "name": "work_start",
            "arguments": {"id": "w"},
            "_meta": {"claudecode/toolUseId": "toolu_1"},
        }))
        .expect("read");
        assert_eq!(asked.name, "work_start");
        assert_eq!(asked.tool_use_id.as_deref(), Some("toolu_1"));
        let without = ToolCallAsked::of(&json!({"name": "work_status"})).expect("read");
        assert_eq!(without.tool_use_id, None);
        assert!(without.arguments.is_empty());
    }

    #[test]
    fn arguments_that_are_not_an_object_are_refused() {
        assert!(ToolCallAsked::of(&json!({"name": "work_start", "arguments": [1]})).is_err());
        assert!(ToolCallAsked::of(&json!({"arguments": {}})).is_err());
        assert!(ToolCallAsked::of(&json!("work_start")).is_err());
    }
}
