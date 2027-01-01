//! The events of the Antigravity CLI, received by `listen` and written as rows. Every event here is
//! made by the test, with ids and texts of its own.

#![cfg(unix)]

mod common;

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Output, Stdio};

use serde_json::{Value, json};

use common::{bytes, cleared, store};

const ROOT: &str = "conversation-root";
const CHILD: &str = "conversation-child";

/// What stands in the events of the tests where the user or the conversation would.
const PRIVATE: [&str; 3] = [
    "person@example.test",
    "account-of-a-person",
    "words-of-the-conversation",
];

fn program(ledger: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tokenprobe"));
    command.arg("--ledger").arg(ledger);
    // Nothing of whoever runs the test is read.
    command.env("XDG_CONFIG_HOME", env!("CARGO_TARGET_TMPDIR"));
    command.env("HOME", env!("CARGO_TARGET_TMPDIR"));
    command.env_remove("CLAUDE_CONFIG_DIR");
    command.env_remove("CODEX_HOME");
    command
}

fn ledger(test: &str) -> PathBuf {
    let ledger = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("antigravity_{test}.jsonl"));
    cleared(&ledger);
    ledger
}

fn run(ledger: &Path, args: &[&str]) -> Output {
    program(ledger).args(args).output().unwrap()
}

fn ok(ledger: &Path, args: &[&str]) -> String {
    let out = run(ledger, args);
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{args:?}: {error}");
    String::from_utf8(out.stdout).unwrap()
}

/// The rows of calls and of tool calls.
fn rows(ledger: &Path) -> Vec<Value> {
    let lines = ok(ledger, &["rows"]);
    let lines = lines
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    lines
        .filter(|line| line["row"] == "call" || line["row"] == "tool_call")
        .collect()
}

/// How many labels wait, as the last line of the rows says it.
fn labels_waiting(ledger: &Path) -> u64 {
    let lines = ok(ledger, &["rows"]);
    let last: Value = serde_json::from_str(lines.lines().last().unwrap()).unwrap();
    let waiting = last["end"]["labels_waiting"].as_u64();
    waiting.unwrap_or_else(|| panic!("not the last line of the rows: {last}"))
}

/// What the span of each call says of the run it is of.
fn runs_of_spans(ledger: &Path) -> Vec<Value> {
    let lines = ok(ledger, &["spans"]);
    let spans = lines.lines().map(|line| {
        let line: Value = serde_json::from_str(line).unwrap();
        let span = &line["resourceSpans"][0]["scopeSpans"][0]["spans"][0];
        let attributes = span["attributes"].as_array().unwrap();
        let run = attributes.iter().find(|one| one["key"] == "tokenprobe.run");
        run.unwrap()["value"]["stringValue"].clone()
    });
    spans.collect()
}

fn row<'a>(rows: &'a [Value], member: &str, id: &str) -> &'a Value {
    let found = rows.iter().find(|row| row[member] == id);
    found.unwrap_or_else(|| panic!("no row of {id}: {rows:#?}"))
}

struct Listener {
    child: Child,
    out: BufReader<ChildStdout>,
    port: String,
}

impl Listener {
    fn start(ledger: &Path) -> Listener {
        let mut child = program(ledger)
            .args(["listen", "--port", "0"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        let port = line.trim().rsplit(':').next().unwrap().to_string();
        Listener { child, out, port }
    }

    fn send(&self, body: &str) {
        let mut stream = TcpStream::connect(format!("127.0.0.1:{}", self.port)).unwrap();
        let (port, length) = (&self.port, body.len());
        write!(
            stream,
            "POST /v1/logs HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\
             Content-Length: {length}\r\nContent-Type: application/json\r\n\r\n{body}"
        )
        .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        assert_eq!(answer.split(' ').nth(1), Some("200"), "{answer}");
    }

    /// What it says when it is stopped, and what it said on standard error.
    fn stop(mut self) -> (String, String) {
        let id = self.child.id().to_string();
        assert!(Command::new("kill").arg(id).status().unwrap().success());
        let mut said = String::new();
        self.out.read_to_string(&mut said).unwrap();
        let mut errors = String::new();
        let mut stderr = self.child.stderr.take().unwrap();
        stderr.read_to_string(&mut errors).unwrap();
        assert!(self.child.wait().unwrap().success());
        (said, errors)
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Receives the deliveries in one run of `listen`.
fn received(ledger: &Path, deliveries: &[String]) -> (String, String) {
    let listener = Listener::start(ledger);
    for delivery in deliveries {
        listener.send(delivery);
    }
    listener.stop()
}

fn record(attributes: &[(&str, Value)]) -> Value {
    let attributes: Vec<Value> = attributes
        .iter()
        .map(|(key, value)| {
            let value = match value {
                Value::Number(number) => json!({ "intValue": number.to_string() }),
                other => json!({ "stringValue": other }),
            };
            json!({ "key": key, "value": value })
        })
        .collect();
    json!({ "timeUnixNano": "1900000000000000000", "attributes": attributes,
            "body": { "stringValue": PRIVATE[2] } })
}

fn resource(service: &str, records: &[Value]) -> Value {
    let named = |key: &str, value: &str| json!({ "key": key, "value": { "stringValue": value } });
    json!({
        "resource": { "attributes": [
            named("service.name", service),
            named("user.email", PRIVATE[0]),
        ] },
        "scopeLogs": [{ "logRecords": records }],
    })
}

fn delivery(records: &[Value]) -> String {
    json!({ "resourceLogs": [resource("antigravity", records)] }).to_string()
}

/// The response of a run, which names its own conversation.
fn response(id: &str, strand: &str, go: &str, own: &str) -> Value {
    record(&[
        ("event.name", json!("antigravity.gen_ai.usage")),
        ("antigravity.trajectory_id", json!(strand)),
        ("antigravity.execution_id", json!(go)),
        ("gen_ai.conversation.id", json!(own)),
        ("gen_ai.response.id", json!(id)),
        ("gen_ai.response.model", json!("model-x")),
        ("gen_ai.provider.name", json!("API_PROVIDER_GOOGLE_GEMINI")),
        ("gen_ai.usage.input_tokens", json!(100)),
        ("gen_ai.usage.output_tokens", json!(20)),
        ("gen_ai.usage.cache_read.input_tokens", json!(30)),
        ("gen_ai.usage.cache_creation.input_tokens", json!(0)),
        ("user.email", json!(PRIVATE[0])),
        ("user.account_id", json!(PRIVATE[1])),
        ("gen_ai.input.messages", json!(PRIVATE[2])),
    ])
}

/// The same record, with the id of a response.
fn record_with_id(mut record: Value, id: &str) -> Value {
    let attributes = record["attributes"].as_array_mut().unwrap();
    attributes.push(json!({ "key": "gen_ai.response.id", "value": { "stringValue": id } }));
    record
}

/// A step that is done, which names the conversation all of it belongs to.
fn step(strand: &str, go: &str) -> Value {
    record(&[
        ("event.name", json!("antigravity.step.completed")),
        ("antigravity.trajectory_id", json!(strand)),
        ("antigravity.execution_id", json!(go)),
        ("gen_ai.conversation.id", json!(ROOT)),
    ])
}

fn tool(id: &str, strand: &str, go: &str, index: u64) -> Value {
    record(&[
        ("event.name", json!("antigravity.tool.execution")),
        ("antigravity.trajectory_id", json!(strand)),
        ("antigravity.execution_id", json!(go)),
        ("gen_ai.conversation.id", json!(ROOT)),
        ("gen_ai.tool.call.id", json!(id)),
        ("gen_ai.tool.name", json!("run_command")),
        ("antigravity.step.index", json!(index)),
    ])
}

fn of_the_session() -> Vec<Value> {
    vec![
        response("response-1", "strand-root", "go-1", ROOT),
        step("strand-root", "go-1"),
        tool("tool-1", "strand-root", "go-1", 3),
    ]
}

fn of_the_subagent() -> Vec<Value> {
    vec![
        response("response-2", "strand-child", "go-2", CHILD),
        step("strand-child", "go-2"),
    ]
}

/// Asks the MCP server as the client of this name does, and gives the result of the last request.
fn mcp(ledger: &Path, client: &str, method: &str, params: Value) -> Value {
    let first = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize",
                        "params": { "clientInfo": { "name": client } } });
    let second = json!({ "jsonrpc": "2.0", "id": 2, "method": method, "params": params });
    let mut server = program(ledger)
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = server.stdin.take().unwrap();
    writeln!(input, "{first}\n{second}").unwrap();
    drop(input);
    let out = server.wait_with_output().unwrap();
    assert!(out.status.success());
    let last = String::from_utf8(out.stdout).unwrap();
    let last: Value = serde_json::from_str(last.lines().last().unwrap()).unwrap();
    last["result"].clone()
}

/// The tool `label`, called in the conversation `own` with the token `token`.
fn label(ledger: &Path, own: &str, token: &str, account: &str) {
    let params = json!({
        "name": "label",
        "arguments": { "account": account },
        "_meta": {
            "antigravity.google/conversation_id": own,
            "antigravity.google/root_conversation_id": ROOT,
            "progressToken": token,
        },
    });
    let result = mcp(ledger, "antigravity-client", "tools/call", params);
    assert_eq!(result["isError"], false, "{result}");
}

#[test]
fn the_calls_of_the_session_and_of_a_subagent_are_rows_of_one_session() {
    let ledger = ledger("one_session");
    let all: Vec<Value> = of_the_session()
        .into_iter()
        .chain(of_the_subagent())
        .collect();
    let (said, errors) = received(&ledger, &[delivery(&all)]);
    assert!(said.contains("received: 2 calls told of, "), "{said}");
    assert!(
        said.contains("tool calls told of with the run that asked for them: 1\n"),
        "{said}"
    );
    assert!(
        said.contains("sessions something came of and no record was found of: 0\n"),
        "{said}"
    );

    let rows = rows(&ledger);
    let main = row(&rows, "call", "response-1");
    assert_eq!(main["session"], ROOT, "{main}");
    assert_eq!(main["prompt"], "go-1", "{main}");
    assert_eq!(main["client"], "antigravity", "{main}");
    assert_eq!(main["received"]["never_recorded"], true, "{main}");
    let child = row(&rows, "call", "response-2");
    assert_eq!(child["session"], ROOT, "{child}");
    assert_eq!(child["run"]["agent"], CHILD, "{child}");
    let asked = row(&rows, "tool_call", "tool-1");
    assert_eq!(asked["session"], ROOT, "{asked}");

    // Nothing of the user or of the conversation is kept or said.
    let kept = bytes(&ledger);
    for private in PRIVATE {
        assert!(!kept.contains(private), "{private} is kept");
        assert!(!errors.contains(private), "{private} is said");
    }
    cleared(&ledger);
}

#[test]
fn how_the_events_are_cut_and_ordered_and_a_new_start_change_no_row() {
    let (together, apart) = (ledger("together"), ledger("apart"));
    let all: Vec<Value> = of_the_session()
        .into_iter()
        .chain(of_the_subagent())
        .collect();
    received(&together, &[delivery(&all)]);
    for event in all.iter().rev() {
        received(&apart, &[delivery(std::slice::from_ref(event))]);
    }
    assert_eq!(rows(&apart), rows(&together));
    cleared(&together);
    cleared(&apart);
}

#[test]
fn a_run_is_not_told_until_an_event_names_the_session_of_all_of_it() {
    let ledger = ledger("untold");
    received(
        &ledger,
        &[delivery(&[response(
            "response-2",
            "strand-child",
            "go-2",
            CHILD,
        )])],
    );
    let before = rows(&ledger);
    let call = row(&before, "call", "response-2");
    assert_eq!(call["run"]["untold"], "not_seen", "{call}");
    assert_eq!(call["serves"]["stopped"], "run_not_seen", "{call}");
    assert_eq!(runs_of_spans(&ledger), ["untold"]);

    received(&ledger, &[delivery(&[step("strand-child", "go-2")])]);
    let after = rows(&ledger);
    let call = row(&after, "call", "response-2");
    assert_eq!(call["session"], ROOT, "{call}");
    assert_eq!(call["run"]["agent"], CHILD, "{call}");
    cleared(&ledger);
}

#[test]
fn each_resource_of_a_delivery_is_of_the_agent_its_service_names() {
    let ledger = ledger("mixed");
    let of_claude_code = record(&[
        ("event.name", json!("api_request")),
        ("session.id", json!("session-of-another")),
        ("request_id", json!("request-of-another")),
        ("model", json!("model-a")),
        ("input_tokens", json!(1)),
        ("output_tokens", json!(2)),
        ("cache_read_tokens", json!(3)),
        ("cache_creation_tokens", json!(4)),
    ]);
    // One record of one part cannot be read; the rest of both parts is kept.
    let unreadable = record(&[("event.name", json!("antigravity.gen_ai.usage"))]);
    let unreadable = record_with_id(unreadable, "response-9");
    let mut of_the_session = of_the_session();
    of_the_session.push(unreadable);
    let body = json!({ "resourceLogs": [
        resource("antigravity", &of_the_session),
        resource("another-service", &[of_claude_code]),
    ] });
    let (said, _) = received(&ledger, &[body.to_string()]);
    assert!(said.contains("received: 2 calls told of, "), "{said}");
    assert!(
        said.contains("records that could not be read: 1\n"),
        "{said}"
    );
    // The parts of the two agents are one event of the event log.
    let mut log = store(&ledger).received();
    let waiting = log.waiting().unwrap().unwrap();
    log.close();
    assert_eq!(waiting.last.since(Default::default()), 1);
    let rows = rows(&ledger);
    assert_eq!(row(&rows, "call", "response-1")["client"], "antigravity");
    assert_ne!(
        row(&rows, "call", "request-of-another")["client"],
        "antigravity"
    );
    cleared(&ledger);
}

#[test]
fn a_label_reaches_the_calls_of_its_prompt_or_of_its_subagent_as_an_estimate() {
    let ledger = ledger("labels");
    let all: Vec<Value> = of_the_session()
        .into_iter()
        .chain(of_the_subagent())
        .chain([tool("tool-2", "strand-child", "go-2", 5)])
        .collect();
    let account = |rows: &[Value], call: &str| row(rows, "call", call)["account"].to_string();
    let none = {
        received(&ledger, &[delivery(&of_the_subagent())]);
        account(&rows(&ledger), "response-2")
    };
    // Before the event of the tool call the label waits.
    label(&ledger, ROOT, "strand-root:3", "fix");
    assert_eq!(account(&rows(&ledger), "response-2"), none);
    assert_eq!(labels_waiting(&ledger), 1);

    received(&ledger, &[delivery(&all)]);
    let labelled = rows(&ledger);
    let main = account(&labelled, "response-1");
    assert!(main.contains("fix") && main.contains("estimate"), "{main}");
    let child = account(&labelled, "response-2");
    assert!(!child.contains("fix"), "{child}");

    label(&ledger, CHILD, "strand-child:5", "test");
    let labelled = rows(&ledger);
    let child = account(&labelled, "response-2");
    assert!(
        child.contains("test") && child.contains("estimate"),
        "{child}"
    );
    assert!(account(&labelled, "response-1").contains("fix"));

    // A subagent that is named rests on nothing of the request, so what is said of it is stated and
    // holds over what the subagent says of itself later.
    let params = json!({ "name": "label", "arguments": { "account": "docs", "agent": CHILD } });
    let result = mcp(&ledger, "antigravity-client", "tools/call", params);
    assert_eq!(result["isError"], false, "{result}");
    label(&ledger, CHILD, "strand-child:5", "test");
    let child = account(&rows(&ledger), "response-2");
    assert!(
        child.contains("docs") && !child.contains("estimate"),
        "{child}"
    );
    cleared(&ledger);
}

#[test]
fn a_token_is_read_only_with_the_mark_of_the_client_and_as_a_text() {
    let ledger = ledger("token");
    let called = |meta: Value| {
        let params = json!({ "name": "label", "arguments": { "account": "fix" }, "_meta": meta });
        let result = mcp(&ledger, "antigravity-client", "tools/call", params);
        assert_eq!(result["isError"], true, "{result}");
        result["content"][0]["text"].as_str().unwrap().to_string()
    };
    let alone = called(json!({ "progressToken": "strand-root:3" }));
    assert!(alone.contains("the client sent no id"), "{alone}");
    let number = called(json!({
        "antigravity.google/conversation_id": ROOT,
        "progressToken": 3,
    }));
    assert!(number.starts_with("progressToken: "), "{number}");
    cleared(&ledger);
}

#[test]
fn the_tool_says_what_a_label_covers_for_the_client_that_asks() {
    let ledger = ledger("description");
    let listed = |client: &str| mcp(&ledger, client, "tools/list", json!({}))["tools"][0].clone();
    let (own, other) = (listed("antigravity-client"), listed("some-client"));
    let said = |tool: &Value| tool["description"].as_str().unwrap().to_string();
    assert!(said(&own).contains("It does not cover the subagents you start"));
    assert!(said(&other).contains("and the subagents you start"));
    assert_eq!(own["inputSchema"], other["inputSchema"]);
    cleared(&ledger);
}

#[test]
fn setup_writes_what_to_set_and_changes_nothing() {
    let ledger = ledger("setup");
    let written = ok(&ledger, &["setup", "--for", "antigravity"]);
    for part in [
        "export ANTIGRAVITY_OTEL_ENABLED=true",
        "export ANTIGRAVITY_OTEL_LOGS_EXPORTER=otlp",
        "export ANTIGRAVITY_OTEL_TRACES_EXPORTER=none",
        "export ANTIGRAVITY_OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:",
        "export ANTIGRAVITY_OTEL_EXPORTER_OTLP_PROTOCOL=http/json",
        "agy mcp add tokenprobe --",
        "mcp(tokenprobe/label)",
        "agy mcp remove tokenprobe",
    ] {
        assert!(written.contains(part), "{part}: {written}");
    }
    assert!(!ledger.exists() && !ledger.with_extension("store").exists());

    for action in ["install", "uninstall"] {
        let out = run(&ledger, &["setup", action, "--for", "antigravity"]);
        let why = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success());
        assert!(
            why.contains("not there for the Antigravity CLI yet"),
            "{why}"
        );
    }
    // It runs no hook of tokenprobe.
    assert!(
        !run(&ledger, &["hook", "--for", "antigravity"])
            .status
            .success()
    );
    cleared(&ledger);
}
