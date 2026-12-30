//! The events sent to `listen`, and how they and the records make one call.
#![cfg(unix)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};

use serde_json::{Value, json};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

fn program(ledger: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tokenprobe"));
    command.arg("--ledger").arg(ledger);
    command
}

fn ledger(test: &str) -> PathBuf {
    let ledger = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("listen_{test}.jsonl"));
    let _ = std::fs::remove_file(&ledger);
    ledger
}

fn ok(ledger: &Path, args: &[&str]) -> String {
    let out = program(ledger).args(args).output().unwrap();
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{args:?}: {error}");
    String::from_utf8(out.stdout).unwrap()
}

fn rows(ledger: &Path) -> Vec<Value> {
    let lines = ok(ledger, &["rows"]);
    let lines = lines
        .lines()
        .map(|line| serde_json::from_str(line).unwrap());
    lines.filter(|line: &Value| line["row"] == "call").collect()
}

fn events(name: &str) -> String {
    std::fs::read_to_string(format!("{FIXTURES}/claude_code_events/{name}.json")).unwrap()
}

struct Listener {
    child: Child,
    out: BufReader<ChildStdout>,
    port: String,
}

impl Listener {
    fn start(ledger: &Path) -> Listener {
        Listener::start_with(ledger, Stdio::inherit())
    }

    fn start_with(ledger: &Path, stderr: Stdio) -> Listener {
        let mut child = program(ledger)
            .args(["listen", "--port", "0"])
            .stdout(Stdio::piped())
            .stderr(stderr)
            .spawn()
            .unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        let port = line.trim().rsplit(':').next().unwrap().to_string();
        Listener { child, out, port }
    }

    /// The status the request is answered with.
    fn send(&self, path: &str, headers: &str, body: &str) -> String {
        let mut stream = TcpStream::connect(format!("127.0.0.1:{}", self.port)).unwrap();
        let (port, length) = (&self.port, body.len());
        write!(
            stream,
            "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\
             Content-Length: {length}\r\n{headers}\r\n{body}"
        )
        .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer.split(' ').nth(1).unwrap().to_string()
    }

    fn events(&self, body: &str) -> String {
        self.send("/v1/logs", "Content-Type: application/json\r\n", body)
    }

    /// What it says when it is stopped.
    fn stop(mut self) -> String {
        let id = self.child.id().to_string();
        assert!(Command::new("kill").arg(id).status().unwrap().success());
        let mut said = String::new();
        self.out.read_to_string(&mut said).unwrap();
        assert!(self.child.wait().unwrap().success());
        said
    }
}

/// A test that fails leaves none behind.
impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn events_and_records_make_one_call_in_either_order() {
    let records = format!("{FIXTURES}/claude_code/two_prompts");
    let (first, second) = (ledger("events_first"), ledger("records_first"));

    let listener = Listener::start(&first);
    assert_eq!(listener.events(&events("two_prompts_events")), "200");
    assert_eq!(listener.events(&events("two_prompts_events")), "200");
    let said = listener.stop();
    assert!(
        said.starts_with("calls: 5 new, 0 held from the records, 5 held already, 0"),
        "{said}"
    );
    ok(&first, &["import", &records]);

    ok(&second, &["import", &records]);
    let recorded = rows(&second);
    let listener = Listener::start(&second);
    listener.events(&events("two_prompts_events"));
    listener.stop();

    let made = rows(&first);
    assert_eq!(made, rows(&second));
    let by = |path: &str| {
        made.iter()
            .filter(|row| row["received"]["by"] == path)
            .count()
    };
    assert_eq!((by("both"), by("events"), by("records")), (4, 1, 2));
    for row in &made {
        let has_event = row["received"]["by"] != "records";
        assert_eq!(row["reported_cost"].is_string(), has_event, "{row}");
        assert_eq!(row["received"]["differences"], json!([]), "{row}");
        // The prompt the event lacks is the one the record names.
        if let Some(before) = recorded.iter().find(|before| before["call"] == row["call"]) {
            assert_eq!(row["prompt"], before["prompt"]);
        }
    }
}

#[test]
fn what_the_paths_differ_on_is_on_the_row_with_what_each_said() {
    let ledger = ledger("differ");
    ok(
        &ledger,
        &["import", &format!("{FIXTURES}/claude_code/two_prompts")],
    );
    let listener = Listener::start(&ledger);
    let output = |count: u32| format!("\"output_tokens\",\"value\":{{\"intValue\":{count}}}");
    let body = events("two_prompts_events").replace(&output(2000), &output(2001));
    listener.events(&body);
    listener.stop();
    let rows = rows(&ledger);
    let row = rows
        .iter()
        .find(|row| row["tokens"]["output"] == 2001)
        .unwrap();
    let [difference] = row["received"]["differences"]
        .as_array()
        .unwrap()
        .as_slice()
    else {
        panic!("{row}")
    };
    assert_eq!(difference["field"], "tokens");
    let said: Vec<_> = difference["said"]
        .as_array()
        .unwrap()
        .iter()
        .map(|said| {
            (
                said["path"].as_str().unwrap(),
                said["value"]["output"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(said, [("event", 2001), ("record", 2000)]);
}

#[test]
fn what_listen_says_differs_is_what_report_says_differs() {
    let ledger = ledger("differ_counted");
    ok(
        &ledger,
        &["import", &format!("{FIXTURES}/claude_code/two_prompts")],
    );
    let listener = Listener::start(&ledger);
    let model = |name: &str| format!("\"model\",\"value\":{{\"stringValue\":\"{name}\"}}");
    let body = events("two_prompts_events").replacen(&model("model-a"), &model("model-c"), 1);
    listener.events(&body);
    let said = listener.stop();
    assert!(
        said.starts_with(
            "calls: 1 new, 4 held from the records, 0 held already, 0 held from another event\n\
             of the calls added, those on which what was received differs: 1\n"
        ),
        "{said}"
    );
    let state = ok(&ledger, &["report"]);
    assert!(
        state.contains("on which what was received differs: 1\n"),
        "{state}"
    );
}

#[test]
fn a_call_the_client_makes_around_the_work_has_its_account_by_its_purpose() {
    let ledger = ledger("purpose");
    let listener = Listener::start(&ledger);
    let purpose =
        json!({ "key": "query_source", "value": { "stringValue": "generate_session_title" } });
    let mut body: Value = serde_json::from_str(&events("two_prompts_events")).unwrap();
    let records = &mut body["resourceLogs"][0]["scopeLogs"][0]["logRecords"];
    records[0]["attributes"]
        .as_array_mut()
        .unwrap()
        .push(purpose);
    listener.events(&body.to_string());
    listener.stop();
    let rows = rows(&ledger);
    let title = rows.iter().find(|row| row["purpose"].is_string()).unwrap();
    assert_eq!(
        title["account"]["path"],
        json!(["overhead", "session-title"])
    );
    assert_eq!(title["received"]["never_recorded"], true);
    let other = rows
        .iter()
        .find(|row| row["purpose"].is_null() && row["run"] == "main")
        .unwrap();
    assert_eq!(other["account"]["unlabelled"], "not_covered");
    assert_eq!(other["received"]["never_recorded"], false);
}

#[test]
fn what_no_exporter_sends_is_refused_and_what_cannot_be_read_is_counted() {
    let ledger = ledger("refused");
    let listener = Listener::start(&ledger);
    let body = events("two_prompts_events");
    let json = "Content-Type: application/json\r\n";
    let send = |headers: &str| listener.send("/v1/logs", headers, &body);
    assert_eq!(
        send(&format!("{json}Origin: http://example.test\r\n")),
        "403"
    );
    assert_eq!(send("Content-Type: text/plain\r\n"), "415");
    assert_eq!(send(&format!("{json}Content-Encoding: gzip\r\n")), "415");
    assert_eq!(listener.send("/v1/metrics", json, "{}"), "200");
    assert_eq!(listener.events("no json"), "200");
    let said = listener.stop();
    assert!(said.starts_with("calls: 0 new"), "{said}");
    assert!(said.contains("records that could not be read: 1"), "{said}");
    let kept = std::fs::read_to_string(&ledger).unwrap();
    assert!(!kept.contains("no json"), "{kept}");
    let state = ok(&ledger, &["report"]);
    assert!(
        state.contains("calls: 0\n") && state.contains("could not be read: 1\n"),
        "{state}"
    );
    assert!(state.contains("\n    event, 7 bytes, received "), "{state}");
}

#[test]
fn every_refusal_is_counted_by_its_reason() {
    let ledger = ledger("counted");
    let listener = Listener::start(&ledger);
    let json = "Content-Type: application/json\r\n";
    let origin = format!("{json}Origin: http://example.test\r\n");
    assert_eq!(listener.send("/v1/logs", &origin, "{}"), "403");
    assert_eq!(listener.send("/v1/logs", &origin, "{}"), "403");
    assert_eq!(listener.send("/v1/metrics", "", "{}"), "415");
    let encoded = format!("{json}Content-Encoding: gzip\r\n");
    assert_eq!(listener.send("/v1/logs", &encoded, "{}"), "415");
    let long = " ".repeat(4 * 1024 * 1024 + 1);
    assert_eq!(listener.events(&long), "413");
    let mut stream = TcpStream::connect(format!("127.0.0.1:{}", listener.port)).unwrap();
    write!(
        stream,
        "POST /v1/logs HTTP/1.1\r\nHost: example.test\r\nConnection: close\r\n\
         Content-Length: 0\r\n{json}\r\n"
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
    let said = listener.stop();
    for line in [
        "requests refused for an Origin, which a page of a browser sends: 2\n",
        "requests refused for another host than this address and port: 1\n",
        "requests refused for a content type other than application/json: 1\n",
        "requests refused for an encoded body: 1\n",
        "requests refused for a body that is too long: 1\n",
    ] {
        assert!(said.contains(line), "{line}: {said}");
    }
}

#[test]
fn it_goes_on_from_what_others_wrote_and_begins_anew_with_another_ledger() {
    let records = format!("{FIXTURES}/claude_code/two_prompts");
    let sent = events("two_prompts_events");
    let (one, other) = (ledger("shared"), ledger("put_in_place"));
    let listener = Listener::start(&one);
    assert_eq!(listener.events(&sent), "200");

    // Another process adds lines, and one is cut off.
    ok(&one, &["import", &records]);
    let both = rows(&one);
    let mut kept = std::fs::read(&one).unwrap();
    kept.extend(b"{\"v\":1,\"ent");
    std::fs::write(&one, &kept).unwrap();
    assert_eq!(listener.events(&sent), "200");
    assert_eq!(rows(&one), both);

    // Another ledger takes its place: what the first held is not taken for held.
    ok(&other, &["import", &records]);
    std::fs::copy(&other, &one).unwrap();
    assert_eq!(listener.events(&sent), "200");
    assert_eq!(rows(&one), both);
    std::fs::write(&one, "").unwrap();
    assert_eq!(listener.events(&sent), "200");
    let told = rows(&one);
    assert_eq!(told.len(), 5);
    assert!(told.iter().all(|row| row["received"]["by"] == "events"));
    let said = listener.stop();
    assert!(
        said.starts_with("calls: 11 new, 4 held from the records, 5 held already, 0"),
        "{said}"
    );
}

/// Puts a text beside the attributes of every record of a delivery, and in its body.
fn with_text(value: &mut Value, text: &str) {
    match value {
        Value::Object(members) => {
            if let Some(Value::Array(attributes)) = members.get_mut("attributes") {
                for key in ["prompt", "tool_input", "later"] {
                    attributes.push(json!({ "key": key, "value": { "stringValue": text } }));
                }
            }
            if members.contains_key("logRecords") {
                for record in members["logRecords"].as_array_mut().unwrap() {
                    record["body"] = json!({ "stringValue": text });
                }
            }
            members.values_mut().for_each(|held| with_text(held, text));
        }
        Value::Array(held) => held.iter_mut().for_each(|one| with_text(one, text)),
        _ => {}
    }
}

#[test]
fn a_text_that_comes_with_the_events_is_not_kept() {
    const TEXT: &str = "text-of-a-prompt-5e1d";
    let ledger = ledger("no_text");
    let mut sent = serde_json::from_str(&events("two_prompts_events")).unwrap();
    with_text(&mut sent, TEXT);
    let sent = sent.to_string();
    assert!(sent.matches(TEXT).count() > 4);
    let listener = Listener::start(&ledger);
    assert_eq!(listener.events(&sent), "200");
    let said = listener.stop();
    assert!(!said.starts_with("calls: 0 new"), "{said}");
    let kept = std::fs::read_to_string(&ledger).unwrap();
    assert!(!kept.contains(TEXT) && !said.contains(TEXT), "{said}");
    assert!(!ok(&ledger, &["rows"]).contains(TEXT));
}

#[test]
fn a_kind_not_known_is_said_once_however_often_the_ledger_is_read() {
    let ledger = ledger("unknown_kind");
    let newer = "{\"v\":1,\"entries\":[{\"later_kind\":{}}]}\n";
    std::fs::write(&ledger, newer).unwrap();
    let mut listener = Listener::start_with(&ledger, Stdio::piped());
    let mut stderr = listener.child.stderr.take().unwrap();
    let sent = events("two_prompts_events");
    assert_eq!(listener.events(&sent), "200");
    let mut kept = std::fs::read_to_string(&ledger).unwrap();
    kept.push_str(newer);
    std::fs::write(&ledger, &kept).unwrap();
    assert_eq!(listener.events(&sent), "200");
    // Another ledger takes its place, so this one is read whole again.
    std::fs::write(&ledger, newer).unwrap();
    assert_eq!(listener.events(&sent), "200");
    listener.stop();
    let mut said = String::new();
    stderr.read_to_string(&mut said).unwrap();
    assert_eq!(said.matches("does not know").count(), 1, "{said}");
}

#[test]
fn setup_names_the_ledger_and_the_port() {
    let ledger = ledger("it's");
    let said = ok(&ledger, &["setup", "--port", "9"]);
    assert!(
        said.contains("OTEL_EXPORTER_OTLP_ENDPOINT=http://127.0.0.1:9\n"),
        "{said}"
    );
    assert!(said.contains(r"listen_it'\''s.jsonl' mcp"), "{said}");
}
