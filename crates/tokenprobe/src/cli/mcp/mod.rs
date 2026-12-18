//! `mcp`: the server of the Model Context Protocol that gives an agent
//! tokenprobe's tools to mark work with, over standard input and output
//! (ADR-112).
//!
//! ```text
//! standard input, a line each ──> rpc::Incoming::of
//!   initialize                ─> rpc::initialize_result
//!   notifications/*           ─> (no answer)
//!   a response of the client  ─> (no answer)
//!   ping                      ─> {}
//!   tools/list                ─> tools::list
//!   tools/call                ─> rpc::ToolCallAsked ─> tools::call ─> the ledger, opened
//!                                for this request ─> a result (isError when the tool
//!                                could not do what it was asked)
//!   another method            ─> -32601
//! ──> one line of JSON each on standard output, flushed
//! ```
//!
//! What this module adds to the rules of [`super`]:
//!
//! - Standard output holds the messages of the protocol and nothing else, a
//!   line each; a notice of the command would break the protocol, so there is
//!   none.
//! - The server answers one message after another, in the order they come, and
//!   runs until standard input ends. The ledger is opened for each request that
//!   needs it, so a server started before the ledger was made finds it, and a
//!   ledger that cannot be opened is the result of that one tool.
//! - The server reads neither the environment nor its working directory for a
//!   tool: the session, the run and the worktree of a mark are the hook's
//!   records of the tool call ([`tokenprobe::app::work::mark_by_tool`]).
//!
//! # Errors
//!
//! [`CliError::McpInput`] when standard input cannot be read, and
//! [`CliError::Write`] or [`CliError::Json`] when an answer cannot be written.
//! Everything else is an answer.

mod rpc;
mod tools;

use std::io::{BufRead, BufReader, Read, Write};

use serde_json::json;

use super::error::CliError;
use super::{Finished, Opener};
use rpc::{INVALID_PARAMS, Incoming, METHOD_NOT_FOUND, Outgoing, ToolCallAsked};

/// Serves the tools until `input` ends, writing each answer to `out` as one
/// line. `open` opens the ledger for a request that needs it.
pub(super) fn run(
    open: &dyn Opener,
    input: &mut dyn Read,
    out: &mut dyn Write,
) -> Result<Finished, CliError> {
    let mut reader = BufReader::new(input);
    let mut bytes = Vec::new();
    loop {
        bytes.clear();
        let read = reader
            .read_until(b'\n', &mut bytes)
            .map_err(CliError::McpInput)?;
        if read == 0 {
            return Ok(Finished::done(String::new()));
        }
        // A line that is not text is not JSON: it is answered as one.
        let line = String::from_utf8_lossy(&bytes);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(answer) = answer(line, open) {
            let mut text = answer.to_line().map_err(CliError::Json)?;
            text.push('\n');
            out.write_all(text.as_bytes()).map_err(CliError::Write)?;
            out.flush().map_err(CliError::Write)?;
        }
    }
}

/// The answer to the message `line`, none for a notification or a response.
fn answer(line: &str, open: &dyn Opener) -> Option<Outgoing> {
    let (id, method, params) = match Incoming::of(line) {
        Err(error) => return Some(error),
        Ok(Incoming::Notification { .. } | Incoming::Response) => return None,
        Ok(Incoming::Request { id, method, params }) => (id, method, params),
    };
    let answer = match method.as_str() {
        "initialize" => Outgoing::result(id, rpc::initialize_result(&params)),
        "ping" => Outgoing::result(id, json!({})),
        "tools/list" => Outgoing::result(id, json!({ "tools": tools::list() })),
        "tools/call" => {
            match ToolCallAsked::of(&params).and_then(|asked| tools::call(&asked, open)) {
                Ok(result) => Outgoing::result(id, result),
                Err(problem) => Outgoing::error(id, INVALID_PARAMS, problem),
            }
        }
        _ => Outgoing::error(id, METHOD_NOT_FOUND, "the server has no such method"),
    };
    Some(answer)
}

/// The id of a request, for the tests.
#[cfg(test)]
fn id_of(outgoing: &Outgoing) -> &serde_json::Value {
    &outgoing.value()["id"]
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::cli::Access;
    use crate::cli::location::Location;
    use tokenprobe::infra::ledger::Ledger;

    /// An opener with no ledger: every tool that needs one is told so.
    struct NoLedger;

    impl Opener for NoLedger {
        fn open(&self, _access: Access) -> Result<(Location, Ledger), CliError> {
            Err(CliError::NoWorkingDir)
        }
    }

    fn served(input: &str) -> Vec<Value> {
        let mut out = Vec::new();
        let finished = run(&NoLedger, &mut input.as_bytes(), &mut out).expect("served");
        assert_eq!(finished.text, "");
        String::from_utf8(out)
            .expect("text")
            .lines()
            .map(|line| serde_json::from_str(line).expect("every line is JSON"))
            .collect()
    }

    #[test]
    fn the_server_answers_each_request_a_line_each_and_no_notification() {
        let lines = served(concat!(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#,
            "\n",
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#,
            "\n",
            r#"{"jsonrpc":"2.0","id":4,"method":"resources/list"}"#,
            "\n",
            "not json\n",
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"work_start","arguments":"w"}}"#,
            "\n",
        ));
        assert_eq!(lines.len(), 6);
        assert_eq!(lines[0]["id"], json!(1));
        assert_eq!(lines[0]["result"]["protocolVersion"], json!("2025-06-18"));
        assert_eq!(lines[1]["result"], json!({}));
        assert_eq!(
            lines[2]["result"]["tools"].as_array().map(Vec::len),
            Some(5)
        );
        assert_eq!(lines[3]["error"]["code"], json!(METHOD_NOT_FOUND));
        assert_eq!(lines[4]["error"]["code"], json!(rpc::PARSE_ERROR));
        assert_eq!(lines[5]["error"]["code"], json!(INVALID_PARAMS));
        for line in &lines {
            assert_eq!(line["jsonrpc"], json!("2.0"));
        }
    }

    #[test]
    fn a_marking_tool_without_the_id_of_its_tool_call_writes_nothing_and_says_so() {
        // Each tool is given the arguments it takes and no other (an argument
        // it does not take is an error of the parameters).
        for (name, arguments) in [
            ("work_start", r#"{"id":"w"}"#),
            ("work_continue", r#"{"id":"w"}"#),
            ("work_stop", "{}"),
            ("work_say", r#"{"id":"w","says":"done"}"#),
        ] {
            let line = format!(
                r#"{{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{{"name":"{name}","arguments":{arguments}}}}}"#
            );
            let answer = answer(&line, &NoLedger).expect("answered");
            assert_eq!(id_of(&answer), &json!(9));
            let result = &answer.value()["result"];
            assert_eq!(result["isError"], json!(true), "{name}");
            let text = result["content"][0]["text"].as_str().unwrap_or_default();
            assert!(text.contains("no_tool_call"), "{name}: {text}");
        }
    }

    #[test]
    fn a_ledger_that_cannot_be_opened_is_the_result_of_the_tool() {
        let line =
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"work_status"}}"#;
        let answer = answer(line, &NoLedger).expect("answered");
        assert_eq!(answer.value()["result"]["isError"], json!(true));
    }
}
