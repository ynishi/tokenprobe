//! The events of the Antigravity CLI, received by `listen` and written as rows. Every event here is
//! made by the test, with ids and texts of its own.

#![cfg(unix)]

mod common;

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Output, Stdio};

use serde_json::{Value, json};
use tokenprobe::adapters::Agent;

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
        Listener::of(program(ledger))
    }

    /// The same, of a command that is set up further.
    fn of(mut command: Command) -> Listener {
        let mut child = command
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
    assert_eq!(child["not_offered"]["prompt"], "not_told", "{child}");
    assert_eq!(child["not_offered"]["run.name"], "not_read", "{child}");
    assert_eq!(main["not_offered"]["prompt"], Value::Null, "{main}");
    assert_eq!(asked["not_offered"]["asked_by"], "no_id", "{asked}");
    common::lacks_hold(&rows);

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
    assert!(
        said(&own).contains("Where the hooks of tokenprobe are set, it covers what the subagents")
    );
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
    // The hooks stand under one name, and each runs `hook` for this client.
    let from = written.find("\n{").unwrap() + 1;
    let to = from + written[from..].find("\n}\n").unwrap() + 2;
    let hooks: Value = serde_json::from_str(&written[from..to]).unwrap();
    let events = &hooks["tokenprobe"];
    let before = &events["PreInvocation"][0];
    let after = &events["PostToolUse"][0];
    assert_eq!(after["matcher"], "*", "{hooks}");
    assert_eq!(before, &after["hooks"][0], "{hooks}");
    let command = before["command"].as_str().unwrap();
    assert!(
        command.ends_with(" hook --for antigravity --port 4318"),
        "{command}"
    );
    assert!(
        written.contains("take the member `tokenprobe` out"),
        "{written}"
    );
    assert!(
        run(&ledger, &["hook", "--for", "antigravity"])
            .status
            .success()
    );
    cleared(&ledger);
}

// ---- the hooks ------------------------------------------------------------

/// The conversations where a hook reads an id out of a text, which has the form of a UUID.
const MAIN: &str = "00000000-0000-4000-8000-000000000001";
const STARTED: &str = "00000000-0000-4000-8000-000000000002";
/// The branch the directories of the hook tests are on.
const BRANCH: &str = "feat/hooked";

/// A repository in a worktree directory named `search`, on [`BRANCH`].
fn worktree(test: &str) -> PathBuf {
    let place = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("antigravity_{test}_place"));
    let _ = std::fs::remove_dir_all(&place);
    let directory = place.join("demo/.worktrees/search");
    std::fs::create_dir_all(&directory).unwrap();
    let git = |args: &[&str]| {
        let mut command = Command::new("git");
        let status = command.arg("-C").arg(&directory).args(args).status();
        assert!(status.unwrap().success(), "{args:?}");
    };
    git(&["init", "--quiet"]);
    git(&["symbolic-ref", "HEAD", &format!("refs/heads/{BRANCH}")]);
    directory
}

/// Runs `hook --for antigravity`: it always succeeds. What it writes and what it says.
fn hook(ledger: &Path, port: &str, input: &Value) -> (String, String) {
    let mut child = program(ledger)
        .args(["hook", "--for", "antigravity", "--port", port])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut to = child.stdin.take().unwrap();
    to.write_all(input.to_string().as_bytes()).unwrap();
    drop(to);
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (text(out.stdout), text(out.stderr))
}

/// The input of the hook before a model call, with what stands where the conversation would.
fn before_a_call(own: &str, directory: &Path, invocation: u64, step: u64) -> Value {
    json!({
        "hookEventName": "PreInvocation",
        "conversationId": own,
        "rootConversationId": MAIN,
        "invocationNum": invocation,
        "initialNumSteps": step,
        "cwd": directory,
        "lastUserInput": PRIVATE[2],
        "transcriptPath": "/srv/hidden",
    })
}

/// The input of the hook after the tool call of the session that started a subagent.
fn started_one(directory: &Path) -> Value {
    json!({
        "hookEventName": "PostToolUse",
        "conversationId": MAIN,
        "rootConversationId": MAIN,
        "cwd": directory,
        "error": "",
        "lastUserInput": PRIVATE[2],
        "result": format!("{} in conversation {STARTED}", PRIVATE[2]),
        "toolCall": {
            "id": "tool-1",
            "name": "invoke_subagent",
            "args": { "Prompt": PRIVATE[2] },
        },
    })
}

fn step_at(strand: &str, go: &str, index: u64) -> Value {
    record(&[
        ("event.name", json!("antigravity.step.completed")),
        ("antigravity.trajectory_id", json!(strand)),
        ("antigravity.execution_id", json!(go)),
        ("gen_ai.conversation.id", json!(MAIN)),
        ("antigravity.step.index", json!(index)),
    ])
}

fn tool_of_main(id: &str, index: u64) -> Value {
    record(&[
        ("event.name", json!("antigravity.tool.execution")),
        ("antigravity.trajectory_id", json!("strand-root")),
        ("antigravity.execution_id", json!("go-1")),
        ("gen_ai.conversation.id", json!(MAIN)),
        ("gen_ai.tool.call.id", json!(id)),
        ("gen_ai.tool.name", json!("invoke_subagent")),
        ("antigravity.step.index", json!(index)),
    ])
}

/// The events of a session that started one subagent, a response each.
fn a_session_with_a_subagent() -> Vec<Value> {
    vec![
        response("response-1", "strand-root", "go-1", MAIN),
        step_at("strand-root", "go-1", 0),
        tool_of_main("tool-1", 3),
        response("response-2", "strand-child", "go-2", STARTED),
        step_at("strand-child", "go-2", 0),
    ]
}

/// The hooks of that session: before each of its two model calls, and after its tool call.
fn hooks_of_it(directory: &Path) -> Vec<Value> {
    vec![
        before_a_call(MAIN, directory, 0, 0),
        started_one(directory),
        before_a_call(STARTED, directory, 0, 0),
    ]
}

/// The tool `label`, called in the session with the token of the tool call that started the
/// subagent.
fn label_of_the_session(ledger: &Path, account: &str) {
    let params = json!({
        "name": "label",
        "arguments": { "account": account },
        "_meta": {
            "antigravity.google/conversation_id": MAIN,
            "antigravity.google/root_conversation_id": MAIN,
            "progressToken": "strand-root:3",
        },
    });
    let result = mcp(ledger, "antigravity-client", "tools/call", params);
    assert_eq!(result["isError"], false, "{result}");
}

#[test]
fn hooks_and_events_give_rows_their_place_what_started_the_subagent_and_the_label_of_the_prompt() {
    let ledger = ledger("end_to_end");
    let directory = worktree("end_to_end");
    let listener = Listener::start(&ledger);
    for input in hooks_of_it(&directory) {
        hook(&ledger, &listener.port, &input);
    }
    listener.send(&delivery(&a_session_with_a_subagent()));
    label_of_the_session(&ledger, "fix");
    let (said, errors) = listener.stop();
    assert!(said.contains("places seen: 2\n"), "{said}");
    assert!(
        said.contains("sent one a message, as hooks told: 1\n"),
        "{said}"
    );
    assert!(said.contains("hooks that could not be read: 0\n"), "{said}");

    let rows = rows(&ledger);
    for call in ["response-1", "response-2"] {
        let row = row(&rows, "call", call);
        assert_eq!(row["branch"], BRANCH, "{row}");
        assert_eq!(row["worktree"], "search", "{row}");
        let account = row["account"].to_string();
        assert!(
            account.contains("fix") && account.contains("estimate"),
            "{row}"
        );
    }
    let child = row(&rows, "call", "response-2");
    assert_eq!(child["run"]["agent"], STARTED, "{child}");
    assert_eq!(child["run"]["started_by"], "tool-1", "{child}");
    assert_eq!(child["run"]["started_by_strength"], "estimate", "{child}");
    assert_eq!(child["serves"]["prompt"], "go-1", "{child}");
    assert_eq!(child["serves"]["way"], "form", "{child}");
    common::lacks_hold(&rows);

    // Nothing that is not read is kept or said, and no path is.
    let kept = bytes(&ledger);
    let path = directory.to_str().unwrap();
    for private in PRIVATE.into_iter().chain([path, "/srv/hidden"]) {
        assert!(!kept.contains(private), "{private} is kept");
        assert!(!errors.contains(private), "{private} is said");
    }
    cleared(&ledger);
}

/// Its hooks give the places, and the settings the name of the repository the places are in.
#[test]
fn what_the_antigravity_cli_offers_is_what_its_rows_show() {
    let ledger = ledger("offers");
    let directory = worktree("offers");
    let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join("antigravity_offers_home");
    let below = if cfg!(target_os = "macos") {
        "Library/Application Support"
    } else {
        ".config"
    };
    let settings = home.join(below).join("tokenprobe");
    std::fs::create_dir_all(&settings).unwrap();
    let repository = directory.parent().and_then(Path::parent).unwrap();
    let named = format!(
        "[[repos]]\nrepo = \"acme/demo\"\npath = '{}'\n",
        repository.display()
    );
    std::fs::write(settings.join("settings.toml"), named).unwrap();

    let mut listening = program(&ledger);
    listening
        .env("HOME", &home)
        .env("XDG_CONFIG_HOME", home.join(below));
    let listener = Listener::of(listening);
    for input in hooks_of_it(&directory) {
        hook(&ledger, &listener.port, &input);
    }
    listener.send(&delivery(&a_session_with_a_subagent()));
    listener.stop();

    common::offers_hold(Agent::Antigravity, &rows(&ledger));
    cleared(&ledger);
}

#[test]
fn the_order_of_hooks_and_events_a_second_time_and_a_new_start_change_no_row() {
    let (together, apart) = (ledger("hooks_together"), ledger("hooks_apart"));
    let directory = worktree("order");
    let listener = Listener::start(&together);
    for input in hooks_of_it(&directory) {
        hook(&together, &listener.port, &input);
    }
    listener.send(&delivery(&a_session_with_a_subagent()));
    listener.stop();

    for event in a_session_with_a_subagent().iter().rev() {
        received(&apart, &[delivery(std::slice::from_ref(event))]);
    }
    let twice = [hooks_of_it(&directory), hooks_of_it(&directory)].concat();
    for input in twice.iter().rev() {
        let listener = Listener::start(&apart);
        hook(&apart, &listener.port, input);
        listener.stop();
    }
    assert_eq!(ok(&apart, &["rows"]), ok(&together, &["rows"]));
    cleared(&together);
    cleared(&apart);
}

/// The one text a hook adds before a model call; none where it writes nothing.
fn told(written: &str) -> Option<String> {
    if written.is_empty() {
        return None;
    }
    let answer: Value = serde_json::from_str(written).unwrap();
    let text = answer["injectSteps"][0]["systemMessage"]["systemMessage"]
        .as_str()
        .unwrap()
        .to_string();
    let only = json!({ "injectSteps": [{ "systemMessage": { "systemMessage": text } }] });
    assert_eq!(answer, only);
    Some(text)
}

#[test]
fn the_agent_is_asked_at_the_start_of_a_go_and_a_subagent_while_it_has_no_account() {
    let ledger = ledger("nudge");
    let directory = worktree("nudge");
    let listener = Listener::start(&ledger);
    let port = listener.port.clone();
    let at = |own: &str, invocation: u64| {
        let input = before_a_call(own, &directory, invocation, 0);
        let (out, said) = hook(&ledger, &port, &input);
        assert_eq!(said, "");
        told(&out)
    };
    let first = at(MAIN, 0).expect("the session is asked");
    assert!(first.contains("call the tool `label`"), "{first}");
    assert!(!first.contains("--prompt"), "{first}");
    assert_eq!(at(MAIN, 1), None);

    let of_subagent = at(STARTED, 0).expect("the subagent is asked");
    assert!(
        of_subagent.contains(&format!("--agent {STARTED} ")),
        "{of_subagent}"
    );
    assert_eq!(at(STARTED, 2), None);
    ok(
        &ledger,
        &[
            "label",
            "--by",
            "me",
            "--agent",
            STARTED,
            "--account",
            "fix",
        ],
    );
    assert_eq!(at(STARTED, 0), None);

    // A go before this one that has no account is named with its command, and that of a subagent is
    // not one of them.
    listener.send(&delivery(&a_session_with_a_subagent()));
    // The hook reads what is in the calls; a command that reads the rows takes in what waits first.
    rows(&ledger);
    let later = at(MAIN, 0).expect("the session is asked");
    assert!(later.contains("--prompt go-1 "), "{later}");
    assert!(!later.contains("go-2"), "{later}");
    label_of_the_session(&ledger, "fix");
    let later = at(MAIN, 0).expect("the session is asked");
    assert!(!later.contains("--prompt"), "{later}");
    listener.stop();
    cleared(&ledger);
}

#[test]
fn without_listen_the_agent_is_asked_all_the_same_and_a_later_call_opens_no_ledger() {
    let ledger = ledger("alone");
    let directory = worktree("alone");
    // Nothing listens at the port of one that was let go.
    let free = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = free.local_addr().unwrap().port().to_string();
    drop(free);

    for input in [
        before_a_call(MAIN, &directory, 1, 0),
        started_one(&directory),
    ] {
        let (out, said) = hook(&ledger, &port, &input);
        assert_eq!(out, "");
        assert_eq!(said.lines().count(), 1, "{said}");
        assert!(said.contains("did not answer"), "{said}");
        assert!(
            !said.contains(PRIVATE[2]) && !said.contains(directory.to_str().unwrap()),
            "{said}"
        );
    }
    assert!(!ledger.exists() && !store(&ledger).path().exists());

    let (out, said) = hook(&ledger, &port, &before_a_call(MAIN, &directory, 0, 0));
    assert_eq!(said.lines().count(), 1, "{said}");
    assert!(told(&out).is_some(), "{out}");
    cleared(&ledger);
}

#[test]
fn a_hook_that_lacks_a_member_asks_nothing_and_is_counted() {
    let ledger = ledger("lacking");
    let directory = worktree("lacking");
    let listener = Listener::start(&ledger);
    let mut input = before_a_call(MAIN, &directory, 0, 0);
    input.as_object_mut().unwrap().remove("invocationNum");
    let (out, said) = hook(&ledger, &listener.port, &input);
    assert_eq!(out, "");
    assert_eq!(said.lines().count(), 1, "{said}");
    assert!(
        said.contains("a hook could not be read: `invocationNum`"),
        "{said}"
    );
    let (summary, errors) = listener.stop();
    assert!(
        summary.contains("hooks that could not be read: 1\n"),
        "{summary}"
    );
    assert!(errors.contains("a hook could not be read"), "{errors}");
    assert!(!errors.contains(PRIVATE[2]), "{errors}");
    cleared(&ledger);
}
