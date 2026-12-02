//! `tokenprobe reconcile`, run as a program over the core's synthetic fixtures
//! (made-up data; see their README), each test with a ledger directory of its
//! own under the target directory.
//!
//! The session records are imported with the command itself. The events are
//! received into the ledger by the core, called from the test, so that no
//! `listen` has to run; the body is the fixture `nested_events.json`, which
//! describes the calls of the transcript case `nested`, or that body with one
//! number changed.
#![cfg(feature = "cli")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;
use tokenprobe::infra::ledger::open;

const NESTED_SESSION: &str = "e1000000-0000-4000-8000-000000000000";
const SESSION_A: &str = "a5000000-0000-4000-8000-000000000000";
const SESSION_B: &str = "b5000000-0000-4000-8000-000000000000";
const CHILD: &str = "a0123456789abcdef";

/// The request ids of the nested case, in the order of its runs: the main run,
/// the agent it started (two calls), the agent that agent started.
const NESTED_REQUESTS: [&str; 4] = [
    "req_ee0200000000000000000001",
    "req_ee0200000000000000000002",
    "req_ee0200000000000000000003",
    "req_ee0200000000000000000004",
];

const KINDS: [&str; 6] = [
    "tokens_differ",
    "split_differs",
    "several_transcript_observations",
    "fields_differ",
    "split_mismatch",
    "differing_received",
];

/// The directory of the transcript fixture `name`.
fn fixture(name: &str) -> PathBuf {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tokenprobe-core/tests/fixtures/claude_code"
    ))
    .join(name)
}

/// The body of the events of the nested case.
fn nested_events() -> String {
    fs::read_to_string(Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tokenprobe-core/tests/fixtures/claude_code_events/nested_events.json"
    )))
    .expect("the fixture is readable")
}

/// An empty directory for the test `name`, to hold a ledger. The process's id
/// is in its name, so that a run of the tests that goes on at the same time
/// does not remove it.
fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("reconcile")
        .join(format!("{name}-{}", std::process::id()));
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory is removed");
    }
    fs::create_dir_all(&dir).expect("the directory is created");
    dir
}

/// What a run of the program left.
struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

/// Runs `tokenprobe --ledger <ledger> [--json] <arguments>` with no location
/// variable in its environment.
fn in_ledger(ledger: &Path, json: bool, arguments: &[&str]) -> Run {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tokenprobe"));
    command.arg("--ledger").arg(ledger);
    if json {
        command.arg("--json");
    }
    command
        .args(arguments)
        .env_remove("TOKENPROBE_LEDGER")
        .env_remove("XDG_DATA_HOME")
        .env_remove("HOME")
        .env_remove("APPDATA");
    let output = command.output().expect("the program runs");
    Run {
        code: output.status.code(),
        stdout: String::from_utf8(output.stdout).expect("standard output is text"),
        stderr: String::from_utf8(output.stderr).expect("standard error is text"),
    }
}

/// A run that answered: the exit code is `code`, standard error is empty and
/// standard output is whole. Returns standard output.
fn answered(run: &Run, code: i32) -> &str {
    assert_eq!(
        run.code,
        Some(code),
        "stdout: {} stderr: {}",
        run.stdout,
        run.stderr
    );
    assert_eq!(run.stderr, "");
    assert!(run.stdout.ends_with('\n'), "{:?}", run.stdout);
    &run.stdout
}

/// The one JSON document of a run that answered with `code`.
fn document(run: &Run, code: i32) -> Value {
    let stdout = answered(run, code);
    assert_eq!(stdout.matches('\n').count(), 1, "{stdout:?}");
    serde_json::from_str(stdout).expect("standard output is one JSON document")
}

/// A failed run: exit 2, nothing on standard output, one `tokenprobe: ` line on
/// standard error. Returns that line.
fn failure(run: &Run) -> &str {
    assert_eq!(
        run.code,
        Some(2),
        "stdout: {} stderr: {}",
        run.stdout,
        run.stderr
    );
    assert_eq!(run.stdout, "");
    let line = run.stderr.trim_end_matches('\n');
    assert!(!line.contains('\n'), "{line:?}");
    assert!(line.starts_with("tokenprobe: "), "{line:?}");
    line
}

fn has_line(text: &str, line: &str) {
    assert!(
        text.lines().any(|candidate| candidate == line),
        "no line {line:?} in\n{text}"
    );
}

/// Imports the transcript fixture `case` into the ledger.
fn import(ledger: &Path, case: &str) {
    let run = in_ledger(
        ledger,
        true,
        &["import", fixture(case).to_str().expect("a text path")],
    );
    document(&run, 0);
}

/// Receives the events of `body` into the ledger, as `listen` would, and says
/// how many calls were new.
fn receive_new(ledger: &Path, body: &str) -> u64 {
    let ledger = open(ledger).expect("the ledger is opened");
    let report = ledger
        .receive_events(body.as_bytes())
        .expect("the events are received");
    report.ingest().created()
}

/// Receives the events of the nested case or of a body like it, four calls.
fn receive(ledger: &Path, body: &str) {
    assert_eq!(receive_new(ledger, body), 4);
}

/// A ledger of its own with the events of the nested case, as they are.
fn with_events(name: &str) -> PathBuf {
    let ledger = fresh_dir(name);
    receive(&ledger, &nested_events());
    ledger
}

fn count(document: &Value, member: &str) -> u64 {
    document[member]
        .as_u64()
        .unwrap_or_else(|| panic!("{member} is a count in {document}"))
}

/// The four classes add up to the calls, in a document of `reconcile`.
fn assert_classes_add_up(document: &Value) {
    assert_eq!(
        count(document, "calls"),
        count(document, "agreeing")
            + count(document, "event_only")
            + count(document, "transcript_only")
            + count(document, "both_with_findings"),
        "{document}"
    );
}

/// The counts of `findings` are zero but for those named.
fn assert_findings(document: &Value, nonzero: &[(&str, u64)]) {
    for kind in KINDS {
        let expected = nonzero
            .iter()
            .find(|(name, _)| *name == kind)
            .map_or(0, |(_, number)| *number);
        assert_eq!(document["findings"][kind], expected, "{kind}");
    }
}

/// The request ids of `disagreeing`, in the order listed.
fn listed(document: &Value) -> Vec<&str> {
    document["disagreeing"]
        .as_array()
        .expect("disagreeing is a list")
        .iter()
        .map(|call| call["request_id"].as_str().expect("a request id"))
        .collect()
}

// ---- every call agrees ------------------------------------------------------

#[test]
fn events_and_records_that_agree_are_exit_0_with_nothing_listed() {
    let ledger = with_events("agree");
    import(&ledger, "nested");

    let document = document(&in_ledger(&ledger, true, &["reconcile"]), 0);
    assert_eq!(document["v"], 1);
    assert_eq!(
        document["ledger"]["path"],
        ledger.to_str().expect("a text path")
    );
    assert_eq!(document["ledger"]["from"], "argument");
    assert_eq!(document["session"], Value::Null);
    assert_eq!(document["calls"], 4);
    assert_eq!(document["agreeing"], 4);
    assert_eq!(document["event_only"], 0);
    assert_eq!(document["transcript_only"], 0);
    assert_eq!(document["both_with_findings"], 0);
    assert_classes_add_up(&document);
    assert_eq!(document["agreement"]["numerator"], 4);
    assert_eq!(document["agreement"]["denominator"], 4);
    assert_findings(&document, &[]);
    assert_eq!(document["unreadable_records"], 0);
    assert_eq!(document["disagreeing"], Value::Array(Vec::new()));
}

#[test]
fn the_text_of_a_reconciliation_that_agrees_says_so_in_labelled_lines() {
    let ledger = with_events("agree_text");
    import(&ledger, "nested");

    let run = in_ledger(&ledger, false, &["reconcile"]);
    let text = answered(&run, 0);
    assert!(!text.contains('{'), "{text}");
    has_line(
        text,
        &format!("ledger: {} (from argument)", ledger.display()),
    );
    has_line(text, "session: all");
    has_line(text, "calls: 4");
    has_line(text, "agreeing: 4");
    has_line(text, "event only: 0");
    has_line(text, "transcript only: 0");
    has_line(text, "both with findings: 0");
    has_line(text, "agreement: 4 of 4");
    has_line(text, "findings: no findings");
    has_line(text, "unreadable records: 0");
    has_line(text, "calls that do not agree: none");
}

// ---- one path only ----------------------------------------------------------

#[test]
fn calls_that_only_the_records_hold_are_all_listed_and_the_exit_is_1() {
    let ledger = fresh_dir("records_only");
    import(&ledger, "nested");

    let document = document(&in_ledger(&ledger, true, &["reconcile"]), 1);
    assert_eq!(document["calls"], 4);
    assert_eq!(document["agreeing"], 0);
    assert_eq!(document["event_only"], 0);
    assert_eq!(document["transcript_only"], 4);
    assert_eq!(document["both_with_findings"], 0);
    assert_classes_add_up(&document);
    assert_eq!(document["agreement"]["numerator"], 0);
    assert_eq!(document["agreement"]["denominator"], 4);
    assert_findings(&document, &[]);

    // By run (the main run, the agent, the agent it started), then request id.
    assert_eq!(listed(&document), NESTED_REQUESTS);
    let calls = document["disagreeing"].as_array().expect("a list");
    for call in calls {
        assert_eq!(call["session"], NESTED_SESSION);
        assert_eq!(call["presence"], "transcript_only");
        assert_eq!(call["reasons"], Value::Array(Vec::new()));
        assert_eq!(call["tokens_absent"], Value::Null);
    }
    assert_eq!(calls[0]["run"]["kind"], "main");
    assert_eq!(calls[1]["run"]["kind"], "agent");
    assert_eq!(calls[1]["run"]["id"], CHILD);
    assert_eq!(calls[1]["run"]["parent"]["kind"], "main");
    assert_eq!(calls[2]["run"]["id"], CHILD);
    assert_eq!(calls[3]["run"]["parent"]["kind"], "agent");
    assert_eq!(calls[3]["run"]["parent"]["id"], CHILD);
}

#[test]
fn calls_that_only_the_events_hold_are_all_listed_and_the_exit_is_1() {
    let ledger = with_events("events_only");

    let document = document(&in_ledger(&ledger, true, &["reconcile"]), 1);
    assert_eq!(document["calls"], 4);
    assert_eq!(document["agreeing"], 0);
    assert_eq!(document["event_only"], 4);
    assert_eq!(document["transcript_only"], 0);
    assert_eq!(document["both_with_findings"], 0);
    assert_classes_add_up(&document);
    assert_eq!(document["agreement"]["numerator"], 0);
    assert_eq!(document["agreement"]["denominator"], 4);
    assert_eq!(listed(&document), NESTED_REQUESTS);
    for call in document["disagreeing"].as_array().expect("a list") {
        assert_eq!(call["presence"], "event_only");
        assert_eq!(call["reasons"], Value::Array(Vec::new()));
        assert_eq!(call["tokens_absent"], Value::Null);
    }
}

#[test]
fn the_text_of_a_call_seen_by_one_path_names_the_path() {
    let ledger = with_events("events_only_text");

    let run = in_ledger(&ledger, false, &["reconcile"]);
    let text = answered(&run, 1);
    has_line(text, "calls: 4");
    has_line(text, "agreeing: 0");
    has_line(text, "event only: 4");
    has_line(text, "agreement: 0 of 4");
    has_line(text, "calls that do not agree:");
    has_line(text, &format!("call: {}", NESTED_REQUESTS[0]));
    has_line(text, &format!("  session: {NESTED_SESSION}"));
    has_line(text, "  run: main");
    has_line(text, "  seen by: event only");
    has_line(text, &format!("  run: agent {CHILD}, started by main"));
}

// ---- both paths, with a difference -----------------------------------------

/// The events of the nested case with the input tokens of the first call
/// written as 5, where the records say 1.
fn events_with_other_input() -> String {
    let original = nested_events();
    let body = original.replacen(
        r#"{"key":"input_tokens","value":{"intValue":1}}"#,
        r#"{"key":"input_tokens","value":{"intValue":5}}"#,
        1,
    );
    assert_ne!(body, original, "the number was changed");
    body
}

fn ledger_with_differing_tokens(name: &str) -> PathBuf {
    let ledger = fresh_dir(name);
    receive(&ledger, &events_with_other_input());
    import(&ledger, "nested");
    ledger
}

#[test]
fn two_paths_with_different_tokens_give_a_call_with_a_finding_and_both_values() {
    let ledger = ledger_with_differing_tokens("tokens_differ");

    let document = document(&in_ledger(&ledger, true, &["reconcile"]), 1);
    assert_eq!(document["calls"], 4);
    assert_eq!(document["agreeing"], 3);
    assert_eq!(document["event_only"], 0);
    assert_eq!(document["transcript_only"], 0);
    assert_eq!(document["both_with_findings"], 1);
    assert_classes_add_up(&document);
    assert_eq!(document["agreement"]["numerator"], 3);
    assert_eq!(document["agreement"]["denominator"], 4);
    assert_findings(&document, &[("tokens_differ", 1)]);

    assert_eq!(listed(&document), [NESTED_REQUESTS[0]]);
    let call = &document["disagreeing"][0];
    assert_eq!(call["session"], NESTED_SESSION);
    assert_eq!(call["run"]["kind"], "main");
    assert_eq!(call["presence"], "both");
    let findings = call["reasons"].as_array().expect("a list");
    assert_eq!(findings.len(), 1);
    let finding = &findings[0];
    assert_eq!(finding["kind"], "tokens_differ");
    assert_eq!(finding["event"]["input"], 5);
    assert_eq!(finding["event"]["output"], 2);
    assert_eq!(finding["event"]["cache_read"], 3);
    assert_eq!(finding["event"]["cache_write"], 4);
    assert_eq!(finding["event"]["total"], 14);
    assert_eq!(finding["transcript"]["input"], 1);
    assert_eq!(finding["transcript"]["output"], 2);
    assert_eq!(finding["transcript"]["cache_read"], 3);
    assert_eq!(finding["transcript"]["cache_write"], 4);
    assert_eq!(finding["transcript"]["total"], 10);
}

#[test]
fn the_text_of_a_call_with_different_tokens_shows_both_values() {
    let ledger = ledger_with_differing_tokens("tokens_differ_text");

    let run = in_ledger(&ledger, false, &["reconcile"]);
    let text = answered(&run, 1);
    has_line(text, "calls: 4");
    has_line(text, "agreeing: 3");
    has_line(text, "both with findings: 1");
    has_line(text, "agreement: 3 of 4");
    has_line(text, "findings:");
    has_line(text, "  event and transcript tokens differ: 1");
    has_line(text, "calls that do not agree:");
    has_line(text, &format!("call: {}", NESTED_REQUESTS[0]));
    has_line(text, "  seen by: event and transcript");
    has_line(
        text,
        "  reason: event and transcript tokens differ: \
         event input 5, output 2, cache read 3, cache write 4, total 14; \
         transcript input 1, output 2, cache read 3, cache write 4, total 10",
    );
}

// ---- no calls ---------------------------------------------------------------

#[test]
fn an_empty_ledger_is_exit_0_and_its_agreement_is_null() {
    let ledger = fresh_dir("empty");

    let document = document(&in_ledger(&ledger, true, &["reconcile"]), 0);
    assert_eq!(document["calls"], 0);
    assert_eq!(document["agreeing"], 0);
    assert_eq!(document["event_only"], 0);
    assert_eq!(document["transcript_only"], 0);
    assert_eq!(document["both_with_findings"], 0);
    assert_classes_add_up(&document);
    // The member stays, and it is not 0 percent.
    assert_eq!(document["agreement"], Value::Null);
    assert_findings(&document, &[]);
    assert_eq!(document["disagreeing"], Value::Array(Vec::new()));

    let run = in_ledger(&ledger, false, &["reconcile"]);
    let text = answered(&run, 0);
    has_line(text, "calls: 0");
    has_line(text, "agreement: no calls");
    has_line(text, "calls that do not agree: none");
}

// ---- one session ------------------------------------------------------------

#[test]
fn a_session_narrows_the_range_and_with_it_the_answer() {
    let ledger = with_events("session");
    import(&ledger, "nested");
    import(&ledger, "two_sessions");

    // The whole ledger: the nested calls agree, the five of the two sessions
    // are seen by the records only.
    let whole = document(&in_ledger(&ledger, true, &["reconcile"]), 1);
    assert_eq!(whole["session"], Value::Null);
    assert_eq!(whole["calls"], 9);
    assert_eq!(whole["agreeing"], 4);
    assert_eq!(whole["transcript_only"], 5);
    assert_classes_add_up(&whole);
    // Ordered by session as text, then by run.
    let sessions: Vec<&Value> = whole["disagreeing"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|call| &call["session"])
        .collect();
    assert_eq!(
        sessions,
        [SESSION_A, SESSION_A, SESSION_A, SESSION_B, SESSION_B]
    );

    // The session whose calls all agree.
    let nested = document(
        &in_ledger(&ledger, true, &["reconcile", "--session", NESTED_SESSION]),
        0,
    );
    assert_eq!(nested["session"], NESTED_SESSION);
    assert_eq!(nested["calls"], 4);
    assert_eq!(nested["agreeing"], 4);
    assert_eq!(nested["disagreeing"], Value::Array(Vec::new()));

    // One of the sessions the records alone hold.
    let one = document(
        &in_ledger(&ledger, true, &["reconcile", "--session", SESSION_A]),
        1,
    );
    assert_eq!(one["session"], SESSION_A);
    assert_eq!(one["calls"], 3);
    assert_eq!(one["transcript_only"], 3);
    assert_classes_add_up(&one);
    assert_eq!(listed(&one).len(), 3);
    for call in one["disagreeing"].as_array().expect("a list") {
        assert_eq!(call["session"], SESSION_A);
    }

    // A session the ledger holds no call of is a range with no call.
    let none = document(
        &in_ledger(
            &ledger,
            true,
            &["reconcile", "--session", "no-such-session"],
        ),
        0,
    );
    assert_eq!(none["session"], "no-such-session");
    assert_eq!(none["calls"], 0);
    assert_eq!(none["agreement"], Value::Null);

    let text_run = in_ledger(&ledger, false, &["reconcile", "--session", SESSION_A]);
    let text = answered(&text_run, 1);
    has_line(text, &format!("session: {SESSION_A}"));
    has_line(text, "calls: 3");
}

// ---- made-up events and records --------------------------------------------

const SYNTH_SESSION: &str = "f1000000-0000-4000-8000-000000000000";
const SYNTH_PROMPT: &str = "f1000000-0000-4000-8000-0000000000b1";

/// The request id `n` (a digit) of the made-up calls.
fn request(n: u8) -> String {
    format!("req_ff02{}{n}", "0".repeat(19))
}

/// The message id `n` (a digit) of the made-up records.
fn message(n: u8) -> String {
    format!("msg_ff01{}{n}", "0".repeat(19))
}

/// The counts of a made-up call: input, output, cache read, cache write, and
/// the cache write's two lifetimes.
#[derive(Clone, Copy)]
struct Counts {
    input: u64,
    output: u64,
    cache_read: u64,
    five_minutes: u64,
    one_hour: u64,
}

impl Counts {
    /// The cache write is the two lifetimes added.
    fn new(input: u64, output: u64, cache_read: u64, five_minutes: u64, one_hour: u64) -> Self {
        Self {
            input,
            output,
            cache_read,
            five_minutes,
            one_hour,
        }
    }
}

fn text(key: &str, value: &str) -> Value {
    serde_json::json!({"key": key, "value": {"stringValue": value}})
}

fn int(key: &str, value: u64) -> Value {
    serde_json::json!({"key": key, "value": {"intValue": value}})
}

/// The record of the call `request` in a body of events.
fn event(request: &str, model: &str, agent: Option<&str>, counts: Counts) -> Value {
    let mut attributes = vec![
        text("event.name", "api_request"),
        text("session.id", SYNTH_SESSION),
        text("prompt.id", SYNTH_PROMPT),
        text("request_id", request),
        text("model", model),
    ];
    if let Some(agent) = agent {
        attributes.push(text("agent_id", agent));
    }
    attributes.extend([
        int("input_tokens", counts.input),
        int("output_tokens", counts.output),
        int("cache_read_tokens", counts.cache_read),
        int(
            "cache_creation_tokens",
            counts.five_minutes + counts.one_hour,
        ),
        int("cache_creation_5m_tokens", counts.five_minutes),
        int("cache_creation_1h_tokens", counts.one_hour),
    ]);
    serde_json::json!({"timeUnixNano": "1796184001000000000", "attributes": attributes})
}

/// A body of events holding these records.
fn body(records: Vec<Value>) -> String {
    serde_json::json!({"resourceLogs": [{
        "resource": {"attributes": [text("service.name", "claude-code")]},
        "scopeLogs": [{
            "scope": {"name": "com.anthropic.claude_code.events", "version": "0.0.0-fixture"},
            "logRecords": records
        }]
    }]})
    .to_string()
}

/// The response line of a session record: the call `request`, written under
/// the message `message_number`.
fn response(line: u8, request: &str, message_number: u8, model: &str, counts: Counts) -> String {
    serde_json::json!({
        "type": "assistant",
        "uuid": format!("f1000000-0000-4000-8000-0000000000a{line}"),
        "parentUuid": "f1000000-0000-4000-8000-0000000000a1",
        "timestamp": format!("2026-12-02T08:00:0{line}.000Z"),
        "sessionId": SYNTH_SESSION,
        "requestId": request,
        "message": {
            "id": message(message_number),
            "model": model,
            "role": "assistant",
            "content": [{"type": "text", "text": "placeholder"}],
            "stop_reason": "end_turn",
            "usage": {
                "input_tokens": counts.input,
                "output_tokens": counts.output,
                "cache_read_input_tokens": counts.cache_read,
                "cache_creation_input_tokens": counts.five_minutes + counts.one_hour,
                "cache_creation": {
                    "ephemeral_5m_input_tokens": counts.five_minutes,
                    "ephemeral_1h_input_tokens": counts.one_hour
                }
            }
        }
    })
    .to_string()
}

/// The line of the prompt every made-up response hangs from.
fn prompt_line() -> String {
    serde_json::json!({
        "type": "user",
        "uuid": "f1000000-0000-4000-8000-0000000000a1",
        "parentUuid": null,
        "promptId": SYNTH_PROMPT,
        "sessionId": SYNTH_SESSION,
        "timestamp": "2026-12-02T08:00:00.000Z",
        "message": {"role": "user", "content": "placeholder"}
    })
    .to_string()
}

/// Imports a session record made of `lines`, as the record of the made-up
/// session, into the ledger.
fn import_lines(ledger: &Path, name: &str, lines: &[String]) -> Value {
    let directory = fresh_dir(&format!("{name}-records"));
    fs::write(
        directory.join(format!("{SYNTH_SESSION}.jsonl")),
        lines.join("\n") + "\n",
    )
    .expect("the record is written");
    let run = in_ledger(
        ledger,
        true,
        &["import", directory.to_str().expect("a text path")],
    );
    document(&run, 0)
}

/// The entry of `disagreeing` for the call `request`.
fn entry<'a>(document: &'a Value, request: &str) -> &'a Value {
    document["disagreeing"]
        .as_array()
        .expect("disagreeing is a list")
        .iter()
        .find(|call| call["request_id"] == request)
        .unwrap_or_else(|| panic!("{request} is listed in {document}"))
}

/// The kinds of the reasons of an entry, in order.
fn kinds(entry: &Value) -> Vec<&str> {
    entry["reasons"]
        .as_array()
        .expect("reasons is a list")
        .iter()
        .map(|reason| reason["kind"].as_str().expect("a kind"))
        .collect()
}

// ---- the order of the list --------------------------------------------------

#[test]
fn the_list_is_in_the_order_of_the_runs_and_not_of_the_request_ids() {
    let ledger = fresh_dir("order");
    // The agent's call has the smaller request id, the main run's the larger.
    let counts = Counts::new(1, 2, 3, 2, 2);
    let events = body(vec![
        event(&request(1), "model-a", Some(CHILD), counts),
        event(&request(2), "model-a", None, counts),
    ]);
    assert_eq!(receive_new(&ledger, &events), 2);

    let document = document(&in_ledger(&ledger, true, &["reconcile"]), 1);
    assert_eq!(document["event_only"], 2);
    assert_eq!(listed(&document), [request(2), request(1)]);
    assert_eq!(document["disagreeing"][0]["run"]["kind"], "main");
    assert_eq!(document["disagreeing"][1]["run"]["kind"], "agent");
}

// ---- what the core finds, as the output says it ----------------------------

/// A ledger of the made-up session in which the five calls stand as follows:
///
/// 1. two records of different tokens, no event;
/// 2. an event and two records, all with the same tokens;
/// 3. an event and a record with the same tokens and different splits;
/// 4. an event and a record that name different models;
/// 5. an event, received a second time with another count.
fn ledger_of_findings(name: &str) -> PathBuf {
    let ledger = fresh_dir(name);
    let a = Counts::new(10, 20, 30, 15, 25);
    let b = Counts::new(1, 2, 3, 2, 2);
    let events = body(vec![
        event(&request(2), "model-a", None, a),
        event(&request(3), "model-a", None, Counts::new(1, 2, 3, 1, 3)),
        event(&request(4), "model-b", None, b),
        event(&request(5), "model-a", None, b),
    ]);
    assert_eq!(receive_new(&ledger, &events), 4);
    // The same call again, with another number: it is set apart, not stored.
    let again = body(vec![event(
        &request(5),
        "model-a",
        None,
        Counts::new(7, 2, 3, 2, 2),
    )]);
    assert_eq!(receive_new(&ledger, &again), 0);

    let imported = import_lines(
        &ledger,
        name,
        &[
            prompt_line(),
            response(2, &request(1), 1, "model-a", b),
            response(3, &request(1), 2, "model-a", Counts::new(9, 2, 3, 2, 2)),
            response(4, &request(2), 3, "model-a", a),
            response(5, &request(2), 4, "model-a", a),
            response(6, &request(3), 5, "model-a", Counts::new(1, 2, 3, 2, 2)),
            response(7, &request(4), 6, "model-a", b),
        ],
    );
    assert_eq!(imported["stored"], 6);
    ledger
}

#[test]
fn each_finding_of_the_core_reaches_the_output_with_its_values() {
    let ledger = ledger_of_findings("findings");

    let document = document(&in_ledger(&ledger, true, &["reconcile"]), 1);
    assert_eq!(document["calls"], 5);
    assert_eq!(document["agreeing"], 0);
    assert_eq!(document["event_only"], 1);
    assert_eq!(document["transcript_only"], 1);
    assert_eq!(document["both_with_findings"], 3);
    assert_classes_add_up(&document);
    assert_findings(
        &document,
        &[
            ("split_differs", 1),
            ("several_transcript_observations", 2),
            ("fields_differ", 1),
            ("differing_received", 1),
        ],
    );
    let all: Vec<String> = (1..=5).map(request).collect();
    assert_eq!(listed(&document), all);

    // Two records of different tokens and no event: the tokens are absent.
    let first = entry(&document, &request(1));
    assert_eq!(first["presence"], "transcript_only");
    assert_eq!(first["tokens_absent"], "ambiguous_transcript");
    assert_eq!(kinds(first), ["several_transcript_observations"]);
    assert_eq!(first["reasons"][0]["count"], 2);

    // Several records and an event of the same tokens: the tokens are there.
    let second = entry(&document, &request(2));
    assert_eq!(second["presence"], "both");
    assert_eq!(second["tokens_absent"], Value::Null);
    assert_eq!(kinds(second), ["several_transcript_observations"]);
    assert_eq!(second["reasons"][0]["count"], 2);

    // Splits that differ, with the tokens equal.
    let third = entry(&document, &request(3));
    assert_eq!(kinds(third), ["split_differs"]);
    assert_eq!(third["reasons"][0]["event"]["five_minutes"], 1);
    assert_eq!(third["reasons"][0]["event"]["one_hour"], 3);
    assert_eq!(third["reasons"][0]["transcript"]["five_minutes"], 2);
    assert_eq!(third["reasons"][0]["transcript"]["one_hour"], 2);

    // A model that differs.
    let fourth = entry(&document, &request(4));
    assert_eq!(kinds(fourth), ["fields_differ"]);
    assert_eq!(fourth["reasons"][0]["fields"], serde_json::json!(["model"]));

    // A different observation received later, and set apart.
    let fifth = entry(&document, &request(5));
    assert_eq!(fifth["presence"], "event_only");
    assert_eq!(kinds(fifth), ["differing_received"]);
}

#[test]
fn the_text_of_the_findings_names_the_absent_tokens_and_each_reason() {
    let ledger = ledger_of_findings("findings_text");

    let run = in_ledger(&ledger, false, &["reconcile"]);
    let text = answered(&run, 1);
    has_line(
        text,
        "  tokens: absent (several transcript observations disagree)",
    );
    has_line(text, "  reason: several transcript observations: 2");
    has_line(
        text,
        "  reason: event and transcript cache write splits differ: \
         event 5 minutes 1, 1 hour 3; transcript 5 minutes 2, 1 hour 2",
    );
    has_line(text, "  reason: observations disagree about fields: model");
    has_line(text, "  reason: a differing observation was set apart");
    has_line(text, "  event and transcript cache write splits differ: 1");
}

// ---- what could not be read -------------------------------------------------

#[test]
fn unreadable_records_are_counted_and_do_not_change_the_exit_code() {
    let ledger = fresh_dir("unreadable");
    let directory = fresh_dir("unreadable-records");
    fs::write(
        directory.join(format!("{SYNTH_SESSION}.jsonl")),
        "this-is-not-json marker-broken {\n",
    )
    .expect("the record is written");
    let imported = document(
        &in_ledger(
            &ledger,
            true,
            &["import", directory.to_str().expect("a text path")],
        ),
        0,
    );
    let unreadable = imported["unreadable_records"]
        .as_u64()
        .expect("a count of records");
    assert!(unreadable > 0, "{imported}");

    // No call at all: the answer is yes, whatever could not be read.
    let document = document(&in_ledger(&ledger, true, &["reconcile"]), 0);
    assert_eq!(document["calls"], 0);
    assert_eq!(document["unreadable_records"], unreadable);

    let run = in_ledger(&ledger, false, &["reconcile"]);
    has_line(
        answered(&run, 0),
        &format!("unreadable records: {unreadable}"),
    );
}

// ---- errors -----------------------------------------------------------------

#[test]
fn a_directory_that_does_not_exist_is_exit_2_and_nothing_is_created() {
    let parent = fresh_dir("no_ledger");
    let ledger = parent.join("absent");
    for json in [false, true] {
        let run = in_ledger(&ledger, json, &["reconcile"]);
        let line = failure(&run);
        assert!(line.contains("no ledger"), "{line}");
        assert!(line.contains("import"), "{line}");
        assert!(line.contains("absent"), "{line}");
        assert!(!ledger.exists(), "{} was created", ledger.display());
    }
}

#[test]
fn an_empty_session_id_is_refused_with_exit_2() {
    let ledger = fresh_dir("empty_session");
    let run = in_ledger(&ledger, true, &["reconcile", "--session", ""]);
    let line = failure(&run);
    assert!(line.contains("--session"), "{line}");
}
