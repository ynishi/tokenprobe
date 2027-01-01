//! The events sent to `listen`, and how they and the records make one call.
#![cfg(unix)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures");

fn program(ledger: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tokenprobe"));
    command.arg("--ledger").arg(ledger);
    // The settings of whoever runs the test limit nothing here.
    command.env("XDG_CONFIG_HOME", env!("CARGO_TARGET_TMPDIR"));
    command.env("HOME", env!("CARGO_TARGET_TMPDIR"));
    // Nor are the session records of whoever runs it read.
    command.env_remove("CLAUDE_CONFIG_DIR");
    command.env_remove("CODEX_HOME");
    command
}

/// The path of a ledger that is not there yet, and neither is its store.
fn ledger(test: &str) -> PathBuf {
    let ledger = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("listen_{test}.jsonl"));
    let _ = std::fs::remove_file(&ledger);
    let _ = std::fs::remove_dir_all(store_of(&ledger));
    ledger
}

/// The directory of the files of a ledger.
fn store_of(ledger: &Path) -> PathBuf {
    ledger.with_extension("store")
}

/// Every byte that is kept, as text.
fn kept(ledger: &Path) -> String {
    let files = std::fs::read_dir(store_of(ledger)).unwrap();
    let all: Vec<u8> = files
        .flat_map(|file| std::fs::read(file.unwrap().path()).unwrap())
        .collect();
    assert!(!all.is_empty());
    String::from_utf8_lossy(&all).into_owned()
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
        Listener::of(program(ledger), stderr)
    }

    /// With the settings of this directory in the place of none.
    fn start_under(ledger: &Path, config: &Path, stderr: Stdio) -> Listener {
        Listener::of(under(ledger, config), stderr)
    }

    fn of(mut command: Command, stderr: Stdio) -> Listener {
        let mut child = command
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
        let answer = self.answered(path, headers, body);
        answer.split(' ').nth(1).unwrap().to_string()
    }

    /// The status a hook of a place is answered with.
    fn hooked(&self, body: &str) -> String {
        self.send(HOOKS, "Content-Type: application/json\r\n", body)
    }

    /// The whole answer to the request.
    fn answered(&self, path: &str, headers: &str, body: &str) -> String {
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
        answer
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
    // Whether the two were taken in as one is for the clock to say.
    assert!(
        said.starts_with("calls: 5 new, 0 held from the records, "),
        "{said}"
    );
    assert!(said.contains("received: 10 calls told of, "), "{said}");
    assert!(
        said.contains("not taken in yet, left for later: 0\n"),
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
        // Whether a record is ever written is asked of a call the events alone told of.
        if row["received"]["by"] != "events" {
            assert_eq!(row["received"]["never_recorded"], Value::Null, "{row}");
        }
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
    assert!(!kept(&ledger).contains("no json"));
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

    // Another process adds more, and an older program is cut off while it writes a line.
    ok(&one, &["import", &records]);
    let both = rows(&one);
    std::fs::write(&one, "{\"v\":1,\"ent").unwrap();
    assert_eq!(listener.events(&sent), "200");
    assert_eq!(rows(&one), both);
    std::fs::remove_file(&one).unwrap();

    // Another store takes its place: what the first held is not taken for held.
    ok(&other, &["import", &records]);
    std::fs::remove_dir_all(store_of(&one)).unwrap();
    std::fs::rename(store_of(&other), store_of(&one)).unwrap();
    assert_eq!(listener.events(&sent), "200");
    assert_eq!(rows(&one), both);
    std::fs::remove_dir_all(store_of(&one)).unwrap();
    assert_eq!(listener.events(&sent), "200");
    let told = rows(&one);
    assert_eq!(told.len(), 5);
    assert!(told.iter().all(|row| row["received"]["by"] == "events"));
    let said = listener.stop();
    assert!(said.contains("received: 20 calls told of, "), "{said}");
}

/// A delivery waits for none that writes the calls, and a command that reads them meanwhile says what
/// is not in them yet.
#[test]
fn a_delivery_is_received_while_another_process_writes_the_calls() {
    let ledger = ledger("calls_locked");
    let records = format!("{FIXTURES}/claude_code/two_prompts");
    ok(&ledger, &["import", &records]);
    let recorded = rows(&ledger);
    let listener = Listener::start(&ledger);

    let other = rusqlite::Connection::open(store_of(&ledger).join("call.db")).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert_eq!(listener.events(&events("two_prompts_events")), "200");
    let out = program(&ledger).arg("rows").output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let said = String::from_utf8(out.stderr).unwrap();
    assert!(said.contains("not taken in yet: 1"), "{said}");
    let lines = String::from_utf8(out.stdout).unwrap();
    let calls = lines
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|line| line["row"] == "call");
    assert_eq!(calls.collect::<Vec<_>>(), recorded);

    other.execute_batch("ROLLBACK").unwrap();
    let told = |row: &&Value| row["received"]["by"] != "records";
    assert_eq!(rows(&ledger).iter().filter(told).count(), 5);
    listener.stop();
}

/// What was answered as received is on the next rows also when `listen` ended before it took it in.
#[test]
fn what_waits_when_listen_is_ended_by_force_is_taken_in_by_who_comes_next() {
    let records = format!("{FIXTURES}/claude_code/two_prompts");
    let by_rows = |ledger: &Path| assert_eq!(rows(ledger).len(), 5);
    let by_import = |ledger: &Path| {
        let said = ok(ledger, &["import", &records]);
        assert!(
            said.starts_with("calls: 2 new, 4 held from the events"),
            "{said}"
        );
    };
    let by_listen = |ledger: &Path| {
        let said = Listener::start(ledger).stop();
        assert!(said.contains("received: 0 calls told of, "), "{said}");
    };
    type ComesNext<'a> = &'a dyn Fn(&Path);
    let next: [(&str, ComesNext); 3] = [
        ("rows", &by_rows),
        ("import", &by_import),
        ("listen", &by_listen),
    ];
    for (name, comes_next) in next {
        let ledger = ledger(&format!("ended_{name}"));
        let mut listener = Listener::start(&ledger);
        assert_eq!(listener.events(&events("two_prompts_events")), "200");
        listener.child.kill().unwrap();
        listener.child.wait().unwrap();
        comes_next(&ledger);
        let rows = rows(&ledger);
        let told = rows.iter().filter(|row| row["received"]["by"] != "records");
        assert_eq!(told.count(), 5, "{name}");
    }
}

#[test]
fn a_damaged_event_log_stops_the_start_and_says_what_to_do() {
    let ledger = ledger("events_damaged");
    let listener = Listener::start(&ledger);
    assert_eq!(listener.events(&events("two_prompts_events")), "200");
    listener.stop();
    let file = store_of(&ledger).join("events.db");
    std::fs::write(&file, "no database ".repeat(1000)).unwrap();
    let out = program(&ledger)
        .args(["listen", "--port", "0", "--check"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1), "{out:?}");
    let said = String::from_utf8(out.stderr).unwrap();
    assert!(
        said.contains("events.db is damaged") && said.contains("`import`"),
        "{said}"
    );
    // What was taken in before is not in it any more, and a command that reads goes on.
    assert_eq!(rows(&ledger).len(), 5);
}

#[test]
fn a_listen_that_receives_nothing_makes_nothing() {
    let ledger = ledger("idle");
    let listener = Listener::start(&ledger);
    sleep(Duration::from_millis(500));
    listener.stop();
    assert!(!store_of(&ledger).exists());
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
    assert!(
        !kept(&ledger).contains(TEXT) && !said.contains(TEXT),
        "{said}"
    );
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

/// A ledger of an earlier version, with a call and with one it told of in more than one entry.
const EARLIER: &str = concat!(
    r#"{"v":1,"entries":[{"call":{"path":"record","id":"req_old","session":"s","prompt":"p_old","input":1,"output":2,"cache_read":3,"cache_write":4}}]}"#,
    "\n",
    r#"{"v":1,"entries":[{"link":{"asked":{"tool_call":"toolu_old","call":"req_old","tool":"Bash"}}}]}"#,
    "\n",
);

#[test]
fn an_earlier_ledger_is_taken_in_while_events_are_received() {
    let (alone, together) = (ledger("earlier_alone"), ledger("earlier_together"));
    let sent = events("two_prompts_events");
    std::fs::write(&alone, EARLIER).unwrap();
    std::fs::write(&together, EARLIER).unwrap();

    // It is taken in with nothing else to do, and no command asks for it.
    let listener = Listener::start(&together);
    let is_in = || {
        let file = store_of(&together).join("call.db");
        let beside = store_of(&together).join("call.db-wal");
        let held = [file, beside].map(|file| std::fs::read(file).unwrap_or_default());
        String::from_utf8_lossy(&held.concat()).contains("req_old")
    };
    let since = Instant::now();
    while !is_in() {
        assert!(since.elapsed() < Duration::from_secs(20));
        sleep(Duration::from_millis(20));
    }
    assert_eq!(listener.events(&sent), "200");
    listener.stop();

    let told = rows(&together);
    assert!(told.iter().any(|row| row["call"] == "req_old"), "{told:?}");
    // The same as when a command takes it in before the events come.
    rows(&alone);
    let listener = Listener::start(&alone);
    assert_eq!(listener.events(&sent), "200");
    listener.stop();
    assert_eq!(rows(&alone), told);
    for ledger in [&alone, &together] {
        assert_eq!(std::fs::read_to_string(ledger).unwrap(), EARLIER);
    }
}

/// What is answered to the asking of who listens, whole.
fn asked_who(port: &str, headers: &str) -> String {
    let mut stream = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
    write!(
        stream,
        "GET /v1/who HTTP/1.1\r\nConnection: close\r\n{headers}\r\n"
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

#[test]
fn who_listens_is_told_without_a_path_and_to_no_page_of_a_browser() {
    let (one, other) = (ledger("who"), ledger("who_other"));
    let (listener, another) = (Listener::start(&one), Listener::start(&other));
    let who = |listener: &Listener| -> Value {
        let port = &listener.port;
        let answer = asked_who(port, &format!("Host: 127.0.0.1:{port}\r\n"));
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
        assert!(!answer.contains("listen_who"), "{answer}");
        serde_json::from_str(answer.split_once("\r\n\r\n").unwrap().1).unwrap()
    };
    let (told, of_another) = (who(&listener), who(&another));
    assert_eq!(told["program"], "tokenprobe");
    assert_eq!(told, who(&listener));
    assert_ne!(told["store"], of_another["store"]);

    let port = &listener.port;
    for headers in [
        format!("Host: 127.0.0.1:{port}\r\nOrigin: http://example.test\r\n"),
        "Host: example.test\r\n".to_string(),
    ] {
        let answer = asked_who(port, &headers);
        assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
    }
    let said = listener.stop();
    assert!(said.contains("page of a browser sends: 1\n"), "{said}");
    assert!(said.contains("this address and port: 1\n"), "{said}");
}

/// Runs the hook at an event.
fn hook(ledger: &Path, event: &Value) {
    let mut child = program(ledger)
        .args(["hook", "--port", "1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    write!(child.stdin.take().unwrap(), "{event}").unwrap();
    assert!(child.wait().unwrap().success());
}

#[test]
fn a_subagent_told_of_by_the_hook_takes_the_account_of_its_prompt_before_any_import() {
    let ledger = ledger("began");
    let listener = Listener::start(&ledger);
    hook(
        &ledger,
        &json!({ "hook_event_name": "SubagentStart", "session_id": SESSION, "prompt_id": PROMPT,
            "agent_id": AGENT }),
    );
    let label = ["label", "--by", "me", "--record", "--prompt", PROMPT];
    ok(&ledger, &[&label[..], &["--account", "fix"]].concat());
    let calls = [
        call_event("req_start", None),
        call_event("req_agent", Some(AGENT)),
    ];
    assert_eq!(listener.events(&delivery(&calls)), "200");
    listener.stop();
    let account = || {
        let rows = rows(&ledger);
        let row = rows.iter().find(|row| row["call"] == "req_agent").unwrap();
        let account = &row["account"];
        let name = account["path"].as_array().and_then(|path| path.last());
        (name.cloned(), account["strength"].clone())
    };
    assert_eq!(account(), (Some(json!("fix")), json!("estimate")));

    let records = labelled_records("began");
    ok(&ledger, &["import", records.to_str().unwrap()]);
    assert_eq!(account(), (Some(json!("fix")), json!("record")));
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

const SESSION: &str = "c5000000-0000-4000-8000-000000000000";
const PROMPT: &str = "c5000000-0000-4000-8000-0000000000b1";
const AGENT: &str = "a5000000000000001";

fn attributes(pairs: &[(&str, Value)]) -> Value {
    let attributes: Vec<Value> = pairs
        .iter()
        .map(|(key, value)| json!({ "key": key, "value": value }))
        .collect();
    json!({ "timeUnixNano": "1796187600000000000", "attributes": attributes })
}

fn text(value: &str) -> Value {
    json!({ "stringValue": value })
}

fn call_event(request: &str, agent: Option<&str>) -> Value {
    let mut pairs = vec![
        ("event.name", text("api_request")),
        ("session.id", text(SESSION)),
        ("prompt.id", text(PROMPT)),
        ("request_id", text(request)),
        ("model", text("model-a")),
        ("input_tokens", json!({ "intValue": 1 })),
        ("output_tokens", json!({ "intValue": 2 })),
        ("cache_read_tokens", json!({ "intValue": 3 })),
        ("cache_creation_tokens", json!({ "intValue": 4 })),
    ];
    if let Some(agent) = agent {
        pairs.push(("agent_id", text(agent)));
    }
    attributes(&pairs)
}

/// The result of a tool call, with `more` beside what names it.
fn result_event(tool_call: &str, request: Option<&str>, more: &[(&str, Value)]) -> Value {
    let mut pairs = vec![
        ("event.name", text("tool_result")),
        ("session.id", text(SESSION)),
        ("prompt.id", text(PROMPT)),
        ("tool_use_id", text(tool_call)),
        ("tool_name", text("mcp_tool")),
    ];
    if let Some(request) = request {
        pairs.push(("request_id", text(request)));
    }
    pairs.extend_from_slice(more);
    attributes(&pairs)
}

fn delivery(records: &[Value]) -> String {
    json!({ "resourceLogs": [{ "scopeLogs": [{ "logRecords": records }] }] }).to_string()
}

/// Gives the account through the tool an agent labels its work with.
fn label_by_tool(ledger: &Path, tool_call: &str, account: &str) {
    let request = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
        "name": "label",
        "arguments": { "account": account },
        "_meta": { "claudecode/toolUseId": tool_call },
    }});
    let command = program(ledger)
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn();
    let mut server = command.unwrap();
    writeln!(server.stdin.take().unwrap(), "{request}").unwrap();
    let out = server.wait_with_output().unwrap();
    assert!(out.status.success());
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(answer["result"]["isError"], false, "{answer}");
}

/// The session records of the calls of [`call_event`]: the session starts AGENT, labels its work,
/// and goes on; AGENT labels its own.
fn labelled_records(test: &str) -> PathBuf {
    let line = |uuid: u32, parent: Option<u32>, more: Value| {
        let id = |n: u32| format!("c5000000-0000-4000-8000-{n:012x}");
        let mut line = json!({
            "type": "user",
            "uuid": id(uuid),
            "parentUuid": parent.map(id),
            "promptId": PROMPT,
            "sessionId": SESSION,
            "timestamp": "2026-12-02T05:00:00.000Z",
            "message": { "role": "user", "content": "placeholder" },
        });
        for (name, value) in more.as_object().unwrap() {
            line[name] = value.clone();
        }
        line
    };
    let response = |request: &str, tool: Option<(&str, &str)>| {
        let block = match tool {
            None => json!({ "type": "text", "text": "placeholder" }),
            Some((id, name)) => json!({ "type": "tool_use", "id": id, "name": name, "input": {} }),
        };
        json!({ "type": "assistant", "requestId": request, "message": {
            "id": format!("msg_{request}"), "model": "model-a", "role": "assistant",
            "content": [block], "stop_reason": "end_turn",
            "usage": { "input_tokens": 1, "output_tokens": 2,
                "cache_read_input_tokens": 3, "cache_creation_input_tokens": 4 },
        }})
    };
    let of_agent = |mut line: Value| {
        line["agentId"] = json!(AGENT);
        line["isSidechain"] = json!(true);
        line
    };
    let tool = "mcp__tokenprobe__label";
    let main = [
        line(1, None, json!({})),
        line(
            2,
            Some(1),
            response("req_start", Some(("toolu_start", "Agent"))),
        ),
        line(
            3,
            Some(2),
            response("req_label", Some(("toolu_label", tool))),
        ),
        line(4, Some(3), response("req_after", None)),
    ];
    let agent = [
        of_agent(line(11, None, json!({}))),
        of_agent(line(
            12,
            Some(11),
            response("req_agent", Some(("toolu_agent_label", tool))),
        )),
    ];
    let lines = |of: &[Value]| {
        of.iter()
            .map(|line| format!("{line}\n"))
            .collect::<String>()
    };
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("listen_records_{test}"));
    let _ = std::fs::remove_dir_all(&dir);
    let below = dir.join(SESSION).join("subagents");
    std::fs::create_dir_all(&below).unwrap();
    std::fs::write(dir.join(format!("{SESSION}.jsonl")), lines(&main)).unwrap();
    std::fs::write(below.join(format!("agent-{AGENT}.jsonl")), lines(&agent)).unwrap();
    let meta = json!({ "agentType": "general-purpose", "toolUseId": "toolu_start" });
    let meta_file = below.join(format!("agent-{AGENT}.meta.json"));
    std::fs::write(meta_file, meta.to_string()).unwrap();
    dir
}

/// The account of each call, by its id.
fn accounts(ledger: &Path) -> Vec<(String, Value)> {
    let mut accounts: Vec<(String, Value)> = rows(ledger)
        .iter()
        .map(|row| {
            let call = row["call"].as_str().unwrap().to_string();
            let path = row["account"]["path"].as_array();
            (call, path.and_then(|path| path.last()).cloned().into())
        })
        .collect();
    accounts.sort_by(|one, other| one.0.cmp(&other.0));
    accounts
}

#[test]
fn a_label_given_while_the_session_runs_is_on_the_rows_with_no_import() {
    let results = delivery(&[
        result_event("toolu_label", Some("req_label"), &[]),
        result_event("toolu_agent_label", Some("req_agent"), &[]),
    ]);
    let calls = delivery(&[
        call_event("req_start", None),
        call_event("req_label", None),
        call_event("req_after", None),
        call_event("req_agent", Some(AGENT)),
    ]);
    let expected: Vec<(String, Value)> = [
        ("req_after", "fix"),
        ("req_agent", "research"),
        ("req_label", "fix"),
        ("req_start", "fix"),
    ]
    .map(|(call, account)| (call.to_string(), json!(account)))
    .into();
    for (test, sent) in [
        ("results_first", [&results, &calls]),
        ("calls_first", [&calls, &results]),
    ] {
        let ledger = ledger(test);
        label_by_tool(&ledger, "toolu_label", "fix");
        label_by_tool(&ledger, "toolu_agent_label", "research");
        let listener = Listener::start(&ledger);
        for body in sent {
            assert_eq!(listener.events(body), "200");
        }
        let before = ok(&ledger, &["rows"]);
        for body in sent {
            assert_eq!(listener.events(body), "200");
        }
        assert_eq!(ok(&ledger, &["rows"]), before, "{test}");
        // The commands took in some of it, so what came of it is not all counted here.
        let said = listener.stop();
        assert!(
            said.contains("received: 8 calls told of, 4 tool calls told of with the call")
                && said.contains("results of tool calls that tied nothing: 0\n"),
            "{said}"
        );
        assert_eq!(accounts(&ledger), expected, "{test}");
        let all = ok(&ledger, &["rows"]);
        let last: Value = serde_json::from_str(all.lines().last().unwrap()).unwrap();
        assert_eq!(last["end"]["labels_waiting"], 0, "{test}");

        let records = labelled_records(test);
        ok(&ledger, &["import", records.to_str().unwrap()]);
        assert_eq!(accounts(&ledger), expected, "{test}");
        for row in rows(&ledger) {
            assert_eq!(row["received"]["by"], "both", "{row}");
            assert_eq!(row["received"]["differences"], json!([]), "{row}");
        }
        let state = ok(&ledger, &["report"]);
        assert!(
            state.contains("on which what was received differs: 0\n"),
            "{state}"
        );
    }
}

#[test]
fn a_tool_result_ties_by_its_ids_alone_and_one_without_both_is_counted() {
    const TEXT: &str = "text-of-a-tool-9a3f";
    let ledger = ledger("tool_results");
    let more: Vec<(&str, Value)> = ["tool_input", "tool_parameters", "tool_result", "error"]
        .map(|key| (key, text(TEXT)))
        .into();
    let sent = delivery(&[
        result_event("toolu_tied", Some("req_tied"), &more),
        result_event("toolu_untied", None, &more),
        result_event(" ", Some("req_blank"), &more),
        result_event(
            "toolu_untied",
            Some("req_twice"),
            &[("tool_use_id", text("toolu_untied_too"))],
        ),
        attributes(&[
            ("event.name", text("tool_result")),
            ("request_id", text("req_alone")),
        ]),
    ]);
    let mut listener = Listener::start_with(&ledger, Stdio::piped());
    let mut stderr = listener.child.stderr.take().unwrap();
    assert_eq!(listener.events(&sent), "200");
    let said = listener.stop();
    let mut complained = String::new();
    stderr.read_to_string(&mut complained).unwrap();
    assert!(
        said.contains("tool calls tied to the calls that asked for them: 1 new\n")
            && said.contains("results of tool calls that tied nothing: 4\n")
            && said.contains("records that could not be read: 0\n"),
        "{said}"
    );
    let kept = kept(&ledger);
    assert!(
        kept.contains("toolu_tied") && !kept.contains("toolu_untied"),
        "{kept}"
    );
    for out in [&kept, &said, &complained, &ok(&ledger, &["rows"])] {
        assert!(!out.contains(TEXT) && !out.contains("mcp_tool"), "{out}");
    }
}

/// The path the hooks of a place are sent to.
const HOOKS: &str = "/v1/hooks/claude-code";

/// The program with the settings of this directory, wherever its platform looks for them.
fn under(ledger: &Path, config: &Path) -> Command {
    let mut command = program(ledger);
    command.env("XDG_CONFIG_HOME", config).env("HOME", config);
    command
}

/// Has the settings of this directory name `acme/demo` as the repository in `path`.
fn name_repository(config: &Path, path: &str) {
    let below = if cfg!(target_os = "macos") {
        "Library/Application Support/tokenprobe"
    } else {
        "tokenprobe"
    };
    let directory = config.join(below);
    std::fs::create_dir_all(&directory).unwrap();
    let text = format!("[[repos]]\nrepo = \"acme/demo\"\npath = '{path}'\n");
    std::fs::write(directory.join("settings.toml"), text).unwrap();
}

fn git(directory: &Path, args: &[&str]) {
    let mut git = Command::new("git");
    for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_COMMON_DIR"] {
        git.env_remove(name);
    }
    let status = git.arg("-C").arg(directory).args(args).status().unwrap();
    assert!(status.success(), "{args:?}");
}

fn check_out(directory: &Path, branch: &str) {
    let name = format!("refs/heads/{branch}");
    git(directory, &["symbolic-ref", "HEAD", &name]);
}

/// The directory of a test, and in it a repository on `branch` for its hooks. The name of its
/// worktree is `wt` wherever the test is run.
fn repository(test: &str, branch: &str) -> (PathBuf, PathBuf) {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("listen_place_{test}"));
    let _ = std::fs::remove_dir_all(&root);
    let worktree = root.join("demo/.worktrees/wt");
    std::fs::create_dir_all(&worktree).unwrap();
    git(&worktree, &["init", "--quiet"]);
    check_out(&worktree, branch);
    (root, worktree)
}

/// A text that stands where a hook holds what was said and run.
const SAID: &str = "text-of-a-hook-7c2b";

/// The input of a hook of the session of [`call_event`] in `cwd`.
fn place_hook(event: &str, cwd: &Path, tool_call: Option<&str>) -> String {
    let mut hook = json!({
        "hook_event_name": event,
        "session_id": SESSION,
        "prompt_id": PROMPT,
        "cwd": cwd,
        "prompt": SAID,
        "tool_input": { "command": SAID },
        "last_assistant_message": SAID,
    });
    if let Some(tool_call) = tool_call {
        hook["tool_use_id"] = json!(tool_call);
    }
    hook.to_string()
}

/// The branch, the worktree and the repository on the row of a call.
fn stood(ledger: &Path, call: &str) -> [Value; 3] {
    let rows = rows(ledger);
    let row = rows.iter().find(|row| row["call"] == call).unwrap();
    ["branch", "worktree", "repo"].map(|field| row[field].clone())
}

#[test]
fn a_hook_of_a_place_tells_the_agent_nothing_and_keeps_names_alone() {
    let (root, worktree) = repository("answer", "feat/x");
    let ledger = ledger("place_answer");
    let listener = Listener::start_under(&ledger, &root.join("config"), Stdio::inherit());
    let asked = place_hook("PreToolUse", &worktree, Some("toolu_a"));
    let json = "Content-Type: application/json\r\n";
    let origin = format!("{json}Origin: http://example.test\r\n");
    assert_eq!(listener.send(HOOKS, &origin, &asked), "403");
    // Hooks are taken at the path of an agent and at no other.
    assert_eq!(listener.send("/v1/hooks/other", json, &asked), "404");
    for body in [
        asked.as_str(),
        &place_hook("UserPromptSubmit", &worktree, None),
        "no json",
    ] {
        let answer = listener.answered(HOOKS, json, body);
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
        assert_eq!(answer.split_once("\r\n\r\n").unwrap().1, "{}");
    }
    let said = listener.stop();
    for line in [
        "places seen: 1\n",
        "hooks of a place that could not be read: 1\n",
        "places whose branch git could not be asked: 0\n",
        "requests refused for an Origin, which a page of a browser sends: 1\n",
    ] {
        assert!(said.contains(line), "{line}: {said}");
    }
    let kept = kept(&ledger);
    assert!(kept.contains("feat/x") && kept.contains("toolu_a"));
    // The path of the ledger begins as that of the test does, so the repository is looked for.
    let demo = root.join("demo");
    for text in [SAID, demo.to_str().unwrap()] {
        assert!(!kept.contains(text) && !said.contains(text), "{text}");
    }
}

#[test]
fn a_hook_that_cannot_be_kept_is_answered_as_not_received() {
    let (root, worktree) = repository("locked", "feat/x");
    let ledger = ledger("place_locked");
    let listener = Listener::start_under(&ledger, &root.join("config"), Stdio::inherit());
    let asked = |tool_call: &str| place_hook("PreToolUse", &worktree, Some(tool_call));
    assert_eq!(listener.hooked(&asked("toolu_a")), "200");
    let other = rusqlite::Connection::open(store_of(&ledger).join("events.db")).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert_eq!(listener.hooked(&asked("toolu_b")), "503");
    other.execute_batch("ROLLBACK").unwrap();
    let said = listener.stop();
    assert!(
        said.contains("places seen: 1\n") && said.contains("deliveries that were not kept: 1\n"),
        "{said}"
    );
}

#[test]
fn the_branch_is_on_the_row_with_no_import_and_corrected_settings_count_from_the_next_hook() {
    let (root, worktree) = repository("corrected", "feat/x");
    let ledger = ledger("place_corrected");
    let config = root.join("config");
    // No directory: the settings cannot be used.
    name_repository(&config, "demo");
    let mut listener = Listener::start_under(&ledger, &config, Stdio::piped());
    let mut stderr = listener.child.stderr.take().unwrap();
    let asked = |tool_call: &str| place_hook("PreToolUse", &worktree, Some(tool_call));
    assert_eq!(listener.hooked(&asked("toolu_a")), "200");
    name_repository(&config, root.join("demo").to_str().unwrap());
    check_out(&worktree, "fix/y");
    assert_eq!(listener.hooked(&asked("toolu_b")), "200");
    let events = delivery(&[
        call_event("req_a", None),
        call_event("req_b", None),
        result_event("toolu_a", Some("req_a"), &[]),
        result_event("toolu_b", Some("req_b"), &[]),
    ]);
    assert_eq!(listener.events(&events), "200");
    listener.stop();
    let mut complained = String::new();
    stderr.read_to_string(&mut complained).unwrap();
    assert_eq!(
        complained.matches("no repository is named").count(),
        1,
        "{complained}"
    );
    let row = |branch: &str, repo: Value| [json!(branch), json!("wt"), repo];
    assert_eq!(stood(&ledger, "req_a"), row("feat/x", Value::Null));
    assert_eq!(stood(&ledger, "req_b"), row("fix/y", json!("acme/demo")));
    // The first line says so of the field: no record names these branches.
    let written = ok(&ledger, &["rows"]);
    let first: Value = serde_json::from_str(written.lines().next().unwrap()).unwrap();
    let said = &first["tokenprobe_rows"]["conventions"]["branch"];
    let said = said.as_str().unwrap();
    assert!(said.contains("seen while it was made"), "{said}");
}

/// The session records of two calls of [`call_event`], written in `cwd` on `main`: one that asks
/// for a tool, and one that ends the answer.
fn placed_records(root: &Path, cwd: &Path) -> PathBuf {
    let id = |n: u32| format!("c5000000-0000-4000-8000-{n:012x}");
    let line = |uuid: u32, parent: Option<u32>, more: Value| {
        let mut line = json!({
            "type": "user",
            "uuid": id(uuid),
            "parentUuid": parent.map(id),
            "promptId": PROMPT,
            "sessionId": SESSION,
            "timestamp": "2026-12-02T05:00:00.000Z",
            "cwd": cwd,
            "gitBranch": "main",
            "message": { "role": "user", "content": "placeholder" },
        });
        for (name, value) in more.as_object().unwrap() {
            line[name] = value.clone();
        }
        line
    };
    let response = |request: &str, block: Value| {
        json!({ "type": "assistant", "requestId": request, "message": {
            "id": format!("msg_{request}"), "model": "model-a", "role": "assistant",
            "content": [block], "stop_reason": "end_turn",
            "usage": { "input_tokens": 1, "output_tokens": 2,
                "cache_read_input_tokens": 3, "cache_creation_input_tokens": 4 },
        }})
    };
    let tool = json!({ "type": "tool_use", "id": "toolu_a", "name": "Bash", "input": {} });
    let text = json!({ "type": "text", "text": "placeholder" });
    let lines = [
        line(1, None, json!({})),
        line(2, Some(1), response("req_a", tool)),
        line(3, Some(2), response("req_b", text)),
    ];
    let lines: String = lines.iter().map(|line| format!("{line}\n")).collect();
    let records = root.join("records");
    std::fs::create_dir_all(&records).unwrap();
    std::fs::write(records.join(format!("{SESSION}.jsonl")), lines).unwrap();
    records
}

#[test]
fn hooks_events_and_records_make_the_same_rows_in_every_order() {
    let (root, worktree) = repository("order", "feat/x");
    let config = root.join("config");
    name_repository(&config, root.join("demo").to_str().unwrap());
    let records = placed_records(&root, &worktree);
    let events = delivery(&[
        call_event("req_a", None),
        call_event("req_b", None),
        result_event("toolu_a", Some("req_a"), &[]),
    ]);
    let hooks = [
        place_hook("PreToolUse", &worktree, Some("toolu_a")),
        place_hook("Stop", &worktree, None),
    ];
    let mut first: Option<Vec<Value>> = None;
    for order in [
        ["hook", "event", "import"],
        ["hook", "import", "event"],
        ["event", "hook", "import"],
        ["event", "import", "hook"],
        ["import", "hook", "event"],
        ["import", "event", "hook"],
    ] {
        let ledger = ledger(&format!("place_{}", order.join("_")));
        let listener = Listener::start_under(&ledger, &config, Stdio::inherit());
        for step in order {
            match step {
                "hook" => {
                    for hook in &hooks {
                        assert_eq!(listener.hooked(hook), "200");
                    }
                }
                "event" => assert_eq!(listener.events(&events), "200"),
                _ => {
                    let import = under(&ledger, &config)
                        .arg("import")
                        .arg(&records)
                        .output()
                        .unwrap();
                    assert!(import.status.success(), "{import:?}");
                }
            }
        }
        listener.stop();
        // The record says `main`; what was seen counts before it, also on the response with no tool.
        for call in ["req_a", "req_b"] {
            let expected = [json!("feat/x"), json!("wt"), json!("acme/demo")];
            assert_eq!(stood(&ledger, call), expected, "{order:?} {call}");
        }
        let made = rows(&ledger);
        assert_eq!(
            *first.get_or_insert_with(|| made.clone()),
            made,
            "{order:?}"
        );
    }
}

// ---- the session records (ADR-182) -----------------------------------------

/// The name of the project directory, which is to stand in nothing that is kept or said.
const PROJECT: &str = "-srv-place-9d41";
/// Sessions beside that of [`call_event`].
const OTHER: &str = "c6000000-0000-4000-8000-000000000000";
const THIRD: &str = "c7000000-0000-4000-8000-000000000000";

/// Waits until it is so. The records are looked at a moment after an event, and once more later.
fn wait_for(what: &str, is_so: impl Fn() -> bool) {
    let since = Instant::now();
    while !is_so() {
        assert!(since.elapsed() < Duration::from_secs(40), "{what}");
        sleep(Duration::from_millis(100));
    }
}

/// Every line of the rows but the first.
fn all_rows(ledger: &Path) -> Vec<Value> {
    let lines = ok(ledger, &["rows"]);
    let lines = lines.lines().skip(1);
    lines
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// The row of a call; null when there is none.
fn row_of(ledger: &Path, call: &str) -> Value {
    let mut rows = rows(ledger).into_iter();
    rows.find(|row| row["call"] == call).unwrap_or_default()
}

/// The directory of Claude Code of a test, and beside it that of the settings of tokenprobe.
struct Home(PathBuf);

impl Home {
    fn of(test: &str) -> Home {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("listen_home_{test}"));
        let _ = std::fs::remove_dir_all(&root);
        let home = Home(root);
        std::fs::create_dir_all(home.project()).unwrap();
        std::fs::create_dir_all(home.settings()).unwrap();
        home
    }

    fn settings(&self) -> PathBuf {
        self.0.join("settings")
    }

    fn project(&self) -> PathBuf {
        self.0.join("claude/projects").join(PROJECT)
    }

    fn record(&self, session: &str) -> PathBuf {
        self.project().join(format!("{session}.jsonl"))
    }

    fn add(&self, session: &str, lines: &[String]) {
        let mut options = std::fs::OpenOptions::new();
        let mut file = options
            .append(true)
            .create(true)
            .open(self.record(session))
            .unwrap();
        let lines: String = lines.iter().map(|line| format!("{line}\n")).collect();
        file.write_all(lines.as_bytes()).unwrap();
    }

    fn command(&self, ledger: &Path) -> Command {
        let mut command = under(ledger, &self.settings());
        command.env("CLAUDE_CONFIG_DIR", self.0.join("claude"));
        command
    }

    fn listen(&self, ledger: &Path, stderr: Stdio) -> Listener {
        Listener::of(self.command(ledger), stderr)
    }
}

/// A line of the session of [`call_event`], by its number and that of its parent.
fn work_line(number: u32, parent: Option<u32>, more: Value) -> Value {
    let id = |n: u32| format!("c5000000-0000-4000-8000-{n:012x}");
    let mut line = json!({
        "type": "user",
        "uuid": id(number),
        "parentUuid": parent.map(id),
        "promptId": PROMPT,
        "sessionId": SESSION,
        "timestamp": "2026-12-02T05:00:00.000Z",
        "cwd": "/srv/demo/.worktrees/wt",
        "gitBranch": "feat/x",
        "message": { "role": "user", "content": "placeholder" },
    });
    for (name, value) in more.as_object().unwrap() {
        line[name] = value.clone();
    }
    line
}

/// The members of a response with one block, in a skill or in none.
fn responds(request: &str, block: Value, skill: Option<&str>) -> Value {
    let mut more = json!({ "type": "assistant", "requestId": request, "message": {
        "id": format!("msg_{request}"), "model": "model-a", "role": "assistant",
        "content": [block], "stop_reason": "end_turn",
        "usage": { "input_tokens": 1, "output_tokens": 2,
            "cache_read_input_tokens": 3, "cache_creation_input_tokens": 4 },
    }});
    if let Some(skill) = skill {
        more["attributionSkill"] = json!(skill);
    }
    more
}

fn asks(id: &str, tool: &str, input: Value) -> Value {
    json!({ "type": "tool_use", "id": id, "name": tool, "input": input })
}

fn results(id: &str) -> Value {
    json!({ "message": { "role": "user", "content": [
        { "type": "tool_result", "tool_use_id": id, "content": "placeholder" }] } })
}

/// A session that loads a skill, in it starts AGENT and makes a commit, and then goes on elsewhere.
fn work() -> Vec<String> {
    let text = json!({ "type": "text", "text": "placeholder" });
    let mut committed = results("toolu_commit");
    committed["toolUseResult"] =
        json!({ "gitOperation": { "commit": { "sha": "a1b2c3d", "kind": "committed" } } });
    let mut last = responds("req_last", text, Some("draft"));
    last["cwd"] = json!("/srv/demo/.worktrees/other");
    last["gitBranch"] = json!("fix/y");
    let load = asks("toolu_load", "Skill", json!({ "skill": "draft" }));
    let start = asks("toolu_start", "Agent", json!({}));
    let commit = asks("toolu_commit", "Bash", json!({}));
    let lines = [
        work_line(1, None, json!({})),
        work_line(2, Some(1), responds("req_load", load, None)),
        work_line(3, Some(2), results("toolu_load")),
        work_line(4, Some(3), responds("req_start", start, Some("draft"))),
        work_line(5, Some(4), results("toolu_start")),
        work_line(6, Some(5), responds("req_commit", commit, Some("draft"))),
        work_line(7, Some(6), committed),
        work_line(8, Some(7), last),
    ];
    lines.iter().map(Value::to_string).collect()
}

/// Writes the record of AGENT, which that session started.
fn add_agent(home: &Home) {
    let text = json!({ "type": "text", "text": "placeholder" });
    let lines = [
        work_line(11, None, json!({})),
        work_line(12, Some(11), responds("req_agent", text, None)),
    ];
    let lines = lines.map(|mut line| {
        line["agentId"] = json!(AGENT);
        line["isSidechain"] = json!(true);
        format!("{line}\n")
    });
    let below = home.project().join(SESSION).join("subagents");
    std::fs::create_dir_all(&below).unwrap();
    let meta = json!({ "agentType": "general-purpose", "toolUseId": "toolu_start" });
    let meta_file = below.join(format!("agent-{AGENT}.meta.json"));
    std::fs::write(meta_file, meta.to_string()).unwrap();
    std::fs::write(below.join(format!("agent-{AGENT}.jsonl")), lines.concat()).unwrap();
}

/// The events of that session.
fn work_events() -> String {
    delivery(&[
        call_event("req_load", None),
        call_event("req_start", None),
        call_event("req_commit", None),
        call_event("req_last", None),
        call_event("req_agent", Some(AGENT)),
        result_event("toolu_load", Some("req_load"), &[]),
        result_event("toolu_start", Some("req_start"), &[]),
        result_event("toolu_commit", Some("req_commit"), &[]),
    ])
}

/// A record of one response, in another session.
fn one_response(session: &str, request: &str) -> Vec<String> {
    let text = json!({ "type": "text", "text": "placeholder" });
    let mut line = work_line(1, None, responds(request, text, None));
    line["sessionId"] = json!(session);
    vec![line.to_string()]
}

fn one_event(session: &str, request: &str) -> String {
    delivery(&[call_event(request, None)]).replace(SESSION, session)
}

fn is_by_both(ledger: &Path, call: &str) -> bool {
    row_of(ledger, call)["received"]["by"] == "both"
}

#[test]
fn what_the_records_alone_say_is_on_the_rows_after_an_event_with_no_import() {
    let home = Home::of("followed");
    name_repository(&home.settings(), "/srv/demo");
    home.add(SESSION, &work());
    add_agent(&home);

    // The same by an import, with a `listen` that finds no record.
    let imported = ledger("followed_imported");
    let listener = Listener::start(&imported);
    assert_eq!(listener.events(&work_events()), "200");
    listener.stop();
    let projects = home.project();
    let mut import = home.command(&imported);
    let import = import.arg("import").arg(projects).output().unwrap();
    assert!(import.status.success(), "{import:?}");
    let expected = all_rows(&imported);

    let ledger = ledger("followed");
    let mut listener = home.listen(&ledger, Stdio::piped());
    let mut stderr = listener.child.stderr.take().unwrap();
    assert_eq!(listener.events(&work_events()), "200");
    wait_for("the rows of an import", || all_rows(&ledger) == expected);
    let said = listener.stop();
    let mut complained = String::new();
    stderr.read_to_string(&mut complained).unwrap();
    assert!(said.contains("session records read: 2\n"), "{said}");
    assert!(!complained.contains("session record"), "{complained}");

    let start = row_of(&ledger, "req_start");
    assert_eq!(
        start["skill"],
        json!({ "name": "draft", "loaded_by": "toolu_load" })
    );
    assert_eq!(
        row_of(&ledger, "req_agent")["run"]["started_by"],
        "toolu_start"
    );
    assert_eq!(
        stood(&ledger, "req_last"),
        [json!("fix/y"), json!("other"), json!("acme/demo")]
    );
    let is_commit = |row: &&Value| row["tool_call"] == "toolu_commit";
    let rows = all_rows(&ledger);
    let commit = rows.iter().find(is_commit).unwrap();
    assert_eq!(
        commit["made"],
        json!([{ "commit": "a1b2c3d", "how": "new" }])
    );
    for text in [&kept(&ledger), &said, &complained] {
        assert!(!text.contains(PROJECT) && !text.contains("/srv/demo"));
    }
}

#[test]
fn what_was_written_while_no_listen_ran_is_read_at_the_next_start_and_nothing_else() {
    use std::os::unix::fs::PermissionsExt;

    let home = Home::of("stopped");
    let ledger = ledger("followed_stopped");
    let work = work();
    home.add(SESSION, &work[..2]);
    home.add(THIRD, &one_response(THIRD, "req_third"));
    // It did not change since the first start, and nothing comes of it.
    home.add(OTHER, &one_response(OTHER, "req_before"));
    let before = std::time::SystemTime::now() - Duration::from_secs(3600);
    let mut options = std::fs::OpenOptions::new();
    let file = options.write(true).open(home.record(OTHER)).unwrap();
    file.set_modified(before).unwrap();

    let listener = home.listen(&ledger, Stdio::inherit());
    let event = delivery(&[call_event("req_load", None)]);
    assert_eq!(listener.events(&event), "200");
    assert_eq!(listener.events(&one_event(THIRD, "req_third")), "200");
    wait_for("the first lines", || {
        is_by_both(&ledger, "req_load") && is_by_both(&ledger, "req_third")
    });
    listener.stop();

    home.add(SESSION, &work[2..]);
    add_agent(&home);
    // Whoever reads what did not change is refused, and says so.
    let closed = std::fs::Permissions::from_mode(0o000);
    std::fs::set_permissions(home.record(THIRD), closed).unwrap();
    let mut listener = home.listen(&ledger, Stdio::piped());
    let mut stderr = listener.child.stderr.take().unwrap();
    wait_for("the lines added since", || {
        row_of(&ledger, "req_last")["received"]["by"] == "records"
            && row_of(&ledger, "req_agent")["run"]["started_by"] == "toolu_start"
    });
    listener.stop();
    let mut complained = String::new();
    stderr.read_to_string(&mut complained).unwrap();
    assert!(!complained.contains("session record"), "{complained}");
    assert_eq!(row_of(&ledger, "req_before"), Value::Null);
}

#[test]
fn a_listen_that_received_nothing_leaves_since_when_the_next_one_reads() {
    let home = Home::of("nothing");
    let ledger = ledger("followed_nothing");
    ok(
        &ledger,
        &["import", &format!("{FIXTURES}/claude_code/two_prompts")],
    );
    home.listen(&ledger, Stdio::inherit()).stop();
    home.add(OTHER, &one_response(OTHER, "req_after"));
    let listener = home.listen(&ledger, Stdio::inherit());
    wait_for("the record", || {
        row_of(&ledger, "req_after")["received"]["by"] == "records"
    });
    listener.stop();
}

#[test]
fn a_line_that_is_written_after_its_event_is_read_at_the_second_look() {
    let home = Home::of("late");
    let ledger = ledger("followed_late");
    let work = work();
    home.add(SESSION, &work[..1]);
    let listener = home.listen(&ledger, Stdio::inherit());
    let event = delivery(&[call_event("req_load", None)]);
    assert_eq!(listener.events(&event), "200");
    // Well after the first look.
    sleep(Duration::from_millis(1500));
    assert_eq!(row_of(&ledger, "req_load")["received"]["by"], "events");
    home.add(SESSION, &work[1..2]);
    wait_for("the late line", || is_by_both(&ledger, "req_load"));
    listener.stop();
}

#[test]
fn an_event_is_answered_while_what_its_record_tells_waits_for_another_process() {
    let home = Home::of("calls_locked");
    let ledger = ledger("followed_locked");
    ok(
        &ledger,
        &["import", &format!("{FIXTURES}/claude_code/two_prompts")],
    );
    home.add(SESSION, &work());
    let mut listener = home.listen(&ledger, Stdio::piped());
    let mut stderr = BufReader::new(listener.child.stderr.take().unwrap());
    let other = rusqlite::Connection::open(store_of(&ledger).join("call.db")).unwrap();
    other.busy_timeout(Duration::from_secs(20)).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    let since = Instant::now();
    assert_eq!(listener.events(&work_events()), "200");
    assert!(since.elapsed() < Duration::from_secs(4));
    let mut said = String::new();
    while !said.contains("what the session records tell is not taken in yet") {
        said.clear();
        assert!(stderr.read_line(&mut said).unwrap() > 0);
    }
    other.execute_batch("ROLLBACK").unwrap();
    wait_for("the record", || is_by_both(&ledger, "req_last"));
    listener.stop();
}

#[test]
fn no_record_is_read_while_the_settings_cannot_be_used() {
    let home = Home::of("settings");
    let ledger = ledger("followed_settings");
    // No directory: the settings cannot be used.
    name_repository(&home.settings(), "demo");
    home.add(SESSION, &work());
    let mut listener = home.listen(&ledger, Stdio::piped());
    let mut stderr = BufReader::new(listener.child.stderr.take().unwrap());
    assert_eq!(listener.events(&work_events()), "200");
    let mut said = String::new();
    while !said.contains("what the session records tell is not taken in yet") {
        said.clear();
        assert!(stderr.read_line(&mut said).unwrap() > 0);
    }
    assert_eq!(row_of(&ledger, "req_last")["received"]["by"], "events");
    name_repository(&home.settings(), "/srv/demo");
    wait_for("the record", || is_by_both(&ledger, "req_last"));
    // Nothing was read without the repositories.
    for call in ["req_load", "req_start", "req_commit", "req_last"] {
        assert_eq!(row_of(&ledger, call)["repo"], "acme/demo", "{call}");
    }
    listener.stop();
}

#[test]
fn a_store_put_in_the_place_of_another_gets_the_records_of_the_sessions_that_go_on() {
    let home = Home::of("replaced");
    let ledger = ledger("followed_replaced");
    let work = work();
    home.add(SESSION, &work[..6]);
    home.add(OTHER, &one_response(OTHER, "req_other"));
    let listener = home.listen(&ledger, Stdio::inherit());
    let first = delivery(&[call_event("req_load", None)]);
    assert_eq!(listener.events(&first), "200");
    assert_eq!(listener.events(&one_event(OTHER, "req_other")), "200");
    wait_for("both sessions", || {
        is_by_both(&ledger, "req_load") && is_by_both(&ledger, "req_other")
    });

    let away = store_of(&ledger).with_extension("away");
    let _ = std::fs::remove_dir_all(&away);
    std::fs::rename(store_of(&ledger), &away).unwrap();
    home.add(SESSION, &work[6..]);
    let last = delivery(&[call_event("req_last", None)]);
    assert_eq!(listener.events(&last), "200");
    // What was read into the store before is in this one, too.
    wait_for("all of the session", || {
        is_by_both(&ledger, "req_last")
            && row_of(&ledger, "req_load")["received"]["by"] == "records"
    });
    listener.stop();

    // The other session changed while no `listen` ran, and the next start reads all of it.
    let more = one_response(OTHER, "req_more")[0].replace("00000001\"", "00000002\"");
    home.add(OTHER, &[more]);
    let listener = home.listen(&ledger, Stdio::inherit());
    wait_for("the other session", || {
        let is_in = |call: &str| row_of(&ledger, call)["received"]["by"] == "records";
        is_in("req_other") && is_in("req_more")
    });
    listener.stop();
}

#[test]
fn a_record_of_codex_that_changed_while_no_listen_ran_is_read_at_the_next_start() {
    let ledger = ledger("codex_start");
    ok(
        &ledger,
        &["import", &format!("{FIXTURES}/claude_code/two_prompts")],
    );
    // Records are followed for this ledger from here on.
    Listener::start(&ledger).stop();
    std::thread::sleep(Duration::from_millis(100));

    let session = "c0de0000-0000-4000-8000-000000000001";
    let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join("listen_codex_home");
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join("sessions")).unwrap();
    let meta =
        json!({ "type": "session_meta", "payload": { "session_id": session, "id": session } });
    let usage = json!({
        "type": "token_usage_record",
        "payload": {
            "thread_id": session,
            "turn_id": "t1",
            "session_id": session,
            "response_id": "resp_codex",
            "usage": {
                "input_tokens": 2,
                "cached_input_tokens": 0,
                "cache_write_input_tokens": 0,
                "output_tokens": 1,
                "total_tokens": 3,
            },
        },
    });
    let file = home.join(format!(
        "sessions/rollout-2030-01-02T03-04-05-{session}.jsonl"
    ));
    std::fs::write(&file, format!("{meta}\n{usage}\n")).unwrap();

    let mut command = program(&ledger);
    command.env("CODEX_HOME", &home);
    let listener = Listener::of(command, Stdio::inherit());
    let deadline = Instant::now() + Duration::from_secs(20);
    while !rows(&ledger).iter().any(|row| row["client"] == "codex") {
        assert!(Instant::now() < deadline, "not read");
        std::thread::sleep(Duration::from_millis(100));
    }
    let said = listener.stop();
    let older = "records with responses of an earlier version of Codex, which have no id: 0";
    assert!(said.contains(older), "{said}");

    // An import of the same records gives the same rows.
    let imported = self::ledger("codex_import");
    for records in [
        format!("{FIXTURES}/claude_code/two_prompts"),
        home.to_str().unwrap().to_string(),
    ] {
        ok(&imported, &["import", &records]);
    }
    assert_eq!(rows(&ledger), rows(&imported));
}

/// Codex sends nothing, so no event and no import is what a ledger of one who has Codex alone is
/// followed from.
#[test]
fn codex_is_followed_from_the_first_start_and_a_record_that_was_moved_is_not_read_again() {
    let ledger = ledger("codex_alone");
    let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join("listen_codex_alone_home");
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join("sessions")).unwrap();
    std::fs::create_dir_all(home.join("archived_sessions")).unwrap();
    let listen = || {
        let mut command = program(&ledger);
        command.env("CODEX_HOME", &home);
        // No record of another agent is counted.
        command.env("CLAUDE_CONFIG_DIR", home.join("claude"));
        Listener::of(command, Stdio::inherit())
    };
    let name = |session: &str| format!("rollout-2030-01-02T03-04-05-{session}.jsonl");
    let write = |session: &str, response: &str| {
        let meta =
            json!({ "type": "session_meta", "payload": { "session_id": session, "id": session } });
        let usage = json!({
            "type": "token_usage_record",
            "payload": {
                "thread_id": session,
                "turn_id": "t1",
                "session_id": session,
                "response_id": response,
                "usage": {
                    "input_tokens": 2,
                    "cached_input_tokens": 0,
                    "cache_write_input_tokens": 0,
                    "output_tokens": 1,
                    "total_tokens": 3,
                },
            },
        });
        let file = home.join("sessions").join(name(session));
        std::fs::write(file, format!("{meta}\n{usage}\n")).unwrap();
    };
    let wait_for_rows = |count: usize| {
        let deadline = Instant::now() + Duration::from_secs(20);
        while rows(&ledger).len() < count {
            assert!(Instant::now() < deadline, "not read");
            std::thread::sleep(Duration::from_millis(100));
        }
    };

    listen().stop();
    assert!(rows(&ledger).is_empty());
    std::thread::sleep(Duration::from_millis(100));

    let first = "c0de0000-0000-4000-8000-000000000001";
    write(first, "resp_first");
    // One that does not say whose it is.
    let unsaid = "c0de0000-0000-4000-8000-000000000009";
    std::fs::write(home.join("sessions").join(name(unsaid)), "no json\n").unwrap();
    let listener = listen();
    wait_for_rows(1);
    let said = listener.stop();
    assert!(said.contains("session records read: 1\n"), "{said}");
    let counted = "records of Codex whose first line does not say whose they are, not read: 1";
    assert!(said.contains(counted), "{said}");

    let moved = home.join("archived_sessions").join(name(first));
    std::fs::rename(home.join("sessions").join(name(first)), moved).unwrap();
    // It is looked at after the one that was moved: when its row is there, that one was passed.
    write("c0de0000-0000-4000-8000-000000000003", "resp_later");
    let listener = listen();
    wait_for_rows(2);
    let said = listener.stop();
    assert!(said.contains("session records read: 1\n"), "{said}");
}
