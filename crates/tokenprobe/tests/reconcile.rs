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

const KINDS: [&str; 7] = [
    "tokens_differ",
    "split_differs",
    "several_transcript_observations",
    "fields_differ",
    "split_mismatch",
    "differing_received",
    "copied",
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

/// The classes add up to the calls, in a document of `reconcile`.
fn assert_classes_add_up(document: &Value) {
    assert_eq!(
        count(document, "calls"),
        count(document, "agreeing")
            + count(document, "agreeing_marked")
            + count(document, "outside_record")
            + count(document, "missing_from_record")
            + count(document, "missing_from_events")
            + count(document, "in_disagreement"),
        "{document}"
    );
}

/// The counts of the standings other than `outside_record`, in the order of the
/// document. `outside_record` is read apart.
fn classes(document: &Value) -> [u64; 5] {
    [
        count(document, "agreeing"),
        count(document, "agreeing_marked"),
        count(document, "missing_from_record"),
        count(document, "missing_from_events"),
        count(document, "in_disagreement"),
    ]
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

/// The request ids of `not_agreeing`, in the order listed.
fn listed(document: &Value) -> Vec<&str> {
    request_ids(document, "not_agreeing")
}

/// The request ids of the list `member` (`not_agreeing` or `noted`), in the
/// order listed.
fn request_ids<'a>(document: &'a Value, member: &str) -> Vec<&'a str> {
    document[member]
        .as_array()
        .unwrap_or_else(|| panic!("{member} is a list"))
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
    assert_eq!(classes(&document), [4, 0, 0, 0, 0]);
    assert_classes_add_up(&document);
    assert_eq!(document["comparable_agreement"]["numerator"], 4);
    assert_eq!(document["comparable_agreement"]["denominator"], 4);
    assert_findings(&document, &[]);
    assert_eq!(document["unreadable_records"], 0);
    assert_eq!(
        document["damaged_files"],
        serde_json::json!({"count": 0, "files": []})
    );
    assert_eq!(document["not_agreeing"], Value::Array(Vec::new()));
    assert_eq!(document["noted"], Value::Array(Vec::new()));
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
    has_line(text, "agreeing with marks: 0");
    has_line(text, "missing from the record: 0");
    has_line(text, "missing from the events: 0");
    has_line(text, "in disagreement: 0");
    has_line(text, "agreement of comparable calls: 4 of 4");
    has_line(text, "findings: no findings");
    has_line(text, "unreadable records: 0");
    has_line(text, "damaged files: 0");
    has_line(text, "calls that do not agree: none");
    has_line(text, "calls noted: none");
}

// ---- one path only ----------------------------------------------------------

#[test]
fn calls_that_only_the_records_hold_are_all_listed_and_the_exit_is_1() {
    let ledger = fresh_dir("records_only");
    import(&ledger, "nested");

    let document = document(&in_ledger(&ledger, true, &["reconcile"]), 1);
    assert_eq!(document["calls"], 4);
    // With no finding that points to a disagreement, the calls only the records
    // hold are counted as `missing_from_events`.
    assert_eq!(classes(&document), [0, 0, 0, 4, 0]);
    assert_classes_add_up(&document);
    assert_eq!(document["comparable_agreement"]["numerator"], 0);
    assert_eq!(document["comparable_agreement"]["denominator"], 4);
    assert_findings(&document, &[]);

    // By run (the main run, the agent, the agent it started), then request id.
    assert_eq!(listed(&document), NESTED_REQUESTS);
    let calls = document["not_agreeing"].as_array().expect("a list");
    for call in calls {
        assert_eq!(call["session"], NESTED_SESSION);
        assert_eq!(call["presence"], "transcript_only");
        assert_eq!(call["standing"], "missing_from_events");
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
    // With no finding that points to a disagreement, the calls only the events
    // hold are counted as `missing_from_record`.
    assert_eq!(classes(&document), [0, 0, 4, 0, 0]);
    assert_classes_add_up(&document);
    assert_eq!(document["comparable_agreement"]["numerator"], 0);
    assert_eq!(document["comparable_agreement"]["denominator"], 4);
    assert_eq!(listed(&document), NESTED_REQUESTS);
    for call in document["not_agreeing"].as_array().expect("a list") {
        assert_eq!(call["presence"], "event_only");
        assert_eq!(call["standing"], "missing_from_record");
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
    has_line(text, "missing from the record: 4");
    has_line(text, "agreement of comparable calls: 0 of 4");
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
    // A call both paths hold with a finding that points to a disagreement is
    // counted as `in_disagreement`.
    assert_eq!(classes(&document), [3, 0, 0, 0, 1]);
    assert_classes_add_up(&document);
    assert_eq!(document["comparable_agreement"]["numerator"], 3);
    assert_eq!(document["comparable_agreement"]["denominator"], 4);
    assert_findings(&document, &[("tokens_differ", 1)]);

    assert_eq!(listed(&document), [NESTED_REQUESTS[0]]);
    let call = &document["not_agreeing"][0];
    assert_eq!(call["session"], NESTED_SESSION);
    assert_eq!(call["run"]["kind"], "main");
    assert_eq!(call["presence"], "both");
    assert_eq!(call["standing"], "in_disagreement");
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
    has_line(text, "in disagreement: 1");
    has_line(text, "agreement of comparable calls: 3 of 4");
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
    // A directory with nothing in it is not a ledger; opening it to write
    // makes one.
    open(&ledger).expect("the ledger is made");

    let document = document(&in_ledger(&ledger, true, &["reconcile"]), 0);
    assert_eq!(document["calls"], 0);
    assert_eq!(classes(&document), [0, 0, 0, 0, 0]);
    assert_classes_add_up(&document);
    // The member stays, and it is not 0 percent.
    assert_eq!(document["comparable_agreement"], Value::Null);
    assert_findings(&document, &[]);
    assert_eq!(document["not_agreeing"], Value::Array(Vec::new()));
    assert_eq!(document["noted"], Value::Array(Vec::new()));

    let run = in_ledger(&ledger, false, &["reconcile"]);
    let text = answered(&run, 0);
    has_line(text, "calls: 0");
    has_line(text, "agreement of comparable calls: no calls");
    has_line(text, "calls that do not agree: none");
    has_line(text, "calls noted: none");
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
    assert_eq!(classes(&whole), [4, 0, 0, 5, 0]);
    assert_classes_add_up(&whole);
    // Ordered by session as text, then by run.
    let sessions: Vec<&Value> = whole["not_agreeing"]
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
    assert_eq!(classes(&nested), [4, 0, 0, 0, 0]);
    assert_eq!(nested["not_agreeing"], Value::Array(Vec::new()));

    // One of the sessions the records alone hold.
    let one = document(
        &in_ledger(&ledger, true, &["reconcile", "--session", SESSION_A]),
        1,
    );
    assert_eq!(one["session"], SESSION_A);
    assert_eq!(one["calls"], 3);
    assert_eq!(classes(&one), [0, 0, 0, 3, 0]);
    assert_classes_add_up(&one);
    assert_eq!(listed(&one).len(), 3);
    for call in one["not_agreeing"].as_array().expect("a list") {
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
    assert_eq!(none["comparable_agreement"], Value::Null);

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

/// The entry of `not_agreeing` for the call `request`.
fn entry<'a>(document: &'a Value, request: &str) -> &'a Value {
    document["not_agreeing"]
        .as_array()
        .expect("not_agreeing is a list")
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
    assert_eq!(document["missing_from_record"], 2);
    assert_eq!(listed(&document), [request(2), request(1)]);
    assert_eq!(document["not_agreeing"][0]["run"]["kind"], "main");
    assert_eq!(document["not_agreeing"][1]["run"]["kind"], "agent");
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
    // A finding that points to a disagreement decides before the path does, so
    // the call of the records only (several observations) and the call of the
    // events only (a differing observation set apart) stand in disagreement,
    // where they used to stand as `transcript_only` and `event_only`.
    assert_eq!(classes(&document), [0, 0, 0, 0, 5]);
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
fn a_directory_that_is_not_a_ledger_is_exit_2_and_nothing_is_created() {
    let parent = fresh_dir("no_ledger");
    let ledger = parent.join("absent");
    let empty = parent.join("empty");
    fs::create_dir(&empty).expect("a directory");
    for json in [false, true] {
        let run = in_ledger(&ledger, json, &["reconcile"]);
        let line = failure(&run);
        assert!(line.contains("is not a ledger"), "{line}");
        assert!(line.contains("import"), "{line}");
        assert!(line.contains("absent"), "{line}");
        assert!(!ledger.exists(), "{} was created", ledger.display());
        let line = failure(&in_ledger(&empty, json, &["reconcile"])).to_owned();
        assert!(line.contains("is not a ledger"), "{line}");
        assert_eq!(fs::read_dir(&empty).expect("a directory").count(), 0);
    }
}

#[test]
fn a_damaged_file_is_counted_beside_the_unreadable_records_and_does_not_change_the_exit_code() {
    let ledger = fresh_dir("damaged");
    import(&ledger, "nested");
    let mut pending = vec![ledger.join("facts")];
    let mut damaged = None;
    while let Some(current) = pending.pop() {
        for entry in fs::read_dir(&current).expect("a directory") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                pending.push(path);
            } else if damaged.is_none() {
                fs::write(&path, "{").expect("damaged");
                damaged = Some(path);
            }
        }
    }
    assert!(damaged.is_some());

    // The calls only the records hold are 3 now: the exit is 1 for them, as
    // before; the damaged file is no reason of its own.
    let document = document(&in_ledger(&ledger, true, &["reconcile"]), 1);
    assert_eq!(document["calls"], 3);
    assert_eq!(document["unreadable_records"], 0);
    assert_eq!(document["damaged_files"]["count"], 1);
    let path = document["damaged_files"]["files"][0]["path"]
        .as_str()
        .expect("a path");
    assert!(path.starts_with("facts/"), "{path}");

    let run = in_ledger(&ledger, false, &["reconcile"]);
    let text = answered(&run, 1);
    has_line(text, "unreadable records: 0");
    has_line(text, "damaged files: 1");
}

#[test]
fn an_empty_session_id_is_refused_with_exit_2() {
    let ledger = fresh_dir("empty_session");
    let run = in_ledger(&ledger, true, &["reconcile", "--session", ""]);
    let line = failure(&run);
    assert!(line.contains("--session"), "{line}");
}

// ---- a forked session --------------------------------------------------------
//
// The records and the event of these tests are made here from invented ids and
// numbers: the record of a session holds a user line and the line of a response,
// the response of the records of two sessions has one message id and one request
// id, and the event names the session the response was made in. Which of two
// sessions is named first, in the order of the names of their files, changes with
// the ids the test gives them.

const FORK_LOW: &str = "f7000000-0000-4000-8000-000000000001";
const FORK_HIGH: &str = "f7000000-0000-4000-8000-000000000002";
const FORK_THIRD: &str = "f7000000-0000-4000-8000-000000000003";
const FORK_REQUEST: &str = "req_f7010000000000000000001";
const FORK_MESSAGE: &str = "msg_f7010000000000000000001";

/// A directory for the test `name`, empty, made again by each run: each name is
/// used by one test, and what an earlier run left under it is removed first.
fn fixed_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("reconcile-forks")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory is removed");
    }
    fs::create_dir_all(&dir).expect("the directory is created");
    dir
}

/// The record of `session`: the user's line, and the line of the response that
/// every record that holds the response writes the same but for the session and
/// the prompt it hangs from.
fn fork_record_text(session: &str) -> String {
    let user = serde_json::json!({
        "type": "user",
        "uuid": format!("{session}-u"),
        "parentUuid": null,
        "promptId": format!("{session}-prompt"),
        "sessionId": session,
        "timestamp": "2026-12-02T09:00:00.000Z",
        "message": {"role": "user", "content": "placeholder"}
    });
    let response = serde_json::json!({
        "type": "assistant",
        "uuid": format!("{session}-a"),
        "parentUuid": format!("{session}-u"),
        "timestamp": "2026-12-02T09:00:01.000Z",
        "sessionId": session,
        "requestId": FORK_REQUEST,
        "message": {
            "id": FORK_MESSAGE,
            "model": "model-a",
            "role": "assistant",
            "content": [{"type": "text", "text": "placeholder"}],
            "stop_reason": "end_turn",
            "usage": {
                "input_tokens": 10,
                "output_tokens": 20,
                "cache_read_input_tokens": 30,
                "cache_creation_input_tokens": 40
            }
        }
    });
    format!("{user}\n{response}\n")
}

/// Writes the record of `session` into `directory` and returns its path.
fn write_fork_record(directory: &Path, session: &str) -> PathBuf {
    fs::create_dir_all(directory).expect("the directory is created");
    let path = directory.join(format!("{session}.jsonl"));
    fs::write(&path, fork_record_text(session)).expect("the record is written");
    path
}

/// The body of one event of the response, made in `session`.
fn fork_event_body(session: &str) -> String {
    body(vec![serde_json::json!({
        "timeUnixNano": "1796184001000000000",
        "attributes": [
            text("event.name", "api_request"),
            text("session.id", session),
            text("prompt.id", &format!("{session}-prompt")),
            text("request_id", FORK_REQUEST),
            text("model", "model-a"),
            int("input_tokens", 10),
            int("output_tokens", 20),
            int("cache_read_tokens", 30),
            int("cache_creation_tokens", 40)
        ]
    })])
}

/// Imports the file or the directory at `path` into the ledger, as the command.
fn import_path(ledger: &Path, path: &Path) -> Value {
    let run = in_ledger(
        ledger,
        true,
        &["import", path.to_str().expect("a text path")],
    );
    document(&run, 0)
}

/// Three ledgers of the response of the session `original`, copied into the
/// record of the session `fork`, with the event that names `original`: the
/// record of the original imported first, the record of the fork imported first,
/// and the two in one import, which reads the files in the order of their names.
fn forked_ledgers(name: &str, original: &str, fork: &str) -> Vec<(&'static str, PathBuf)> {
    let records = fixed_dir(&format!("{name}-records"));
    let original_file = write_fork_record(&records, original);
    let fork_file = write_fork_record(&records, fork);
    let mut ledgers = Vec::new();
    for (label, imports) in [
        ("original first", vec![&original_file, &fork_file]),
        ("fork first", vec![&fork_file, &original_file]),
        ("one import", vec![&records]),
    ] {
        let ledger = fixed_dir(&format!("{name}-{}", label.replace(' ', "-")));
        for path in imports {
            import_path(&ledger, path);
        }
        assert_eq!(receive_new(&ledger, &fork_event_body(original)), 1);
        ledgers.push((label, ledger));
    }
    ledgers
}

/// The document of a run without where the ledger is, which differs by ledger.
fn without_location(mut document: Value) -> Value {
    document
        .as_object_mut()
        .expect("a document is an object")
        .remove("ledger");
    document
}

/// The sessions to ask a forked ledger about: none (all), the original, the fork.
fn scopes<'a>(original: &'a str, fork: &'a str) -> [Vec<&'a str>; 3] {
    [
        Vec::new(),
        vec!["--session", original],
        vec!["--session", fork],
    ]
}

/// `reconcile --json` with the further arguments, answered with `code`.
fn reconciled(ledger: &Path, further: &[&str], code: i32) -> Value {
    let mut arguments = vec!["reconcile"];
    arguments.extend_from_slice(further);
    document(&in_ledger(ledger, true, &arguments), code)
}

/// `report --json` with the further arguments.
fn reported(ledger: &Path, further: &[&str]) -> Value {
    let mut arguments = vec!["report"];
    arguments.extend_from_slice(further);
    document(&in_ledger(ledger, true, &arguments), 0)
}

#[test]
fn a_fork_agrees_with_a_mark_whichever_record_is_imported_first_and_for_every_range() {
    for (name, original, fork) in [
        ("original-named-first", FORK_LOW, FORK_HIGH),
        ("fork-named-first", FORK_HIGH, FORK_LOW),
    ] {
        let ledgers = forked_ledgers(name, original, fork);
        let mut wholes = Vec::new();
        let mut originals = Vec::new();
        let mut forks = Vec::new();
        for (label, ledger) in &ledgers {
            let whole = reconciled(ledger, &[], 0);
            assert_eq!(whole["calls"], 1, "{name} {label}");
            assert_eq!(classes(&whole), [0, 1, 0, 0, 0], "{name} {label}");
            assert_eq!(whole["comparable_agreement"]["numerator"], 1);
            assert_eq!(whole["comparable_agreement"]["denominator"], 1);
            assert_findings(&whole, &[("copied", 1)]);
            assert_eq!(listed(&whole), Vec::<&str>::new(), "{name} {label}");
            assert_eq!(request_ids(&whole, "noted"), [FORK_REQUEST]);
            let call = &whole["noted"][0];
            assert_eq!(call["session"], original, "{name} {label}");
            assert_eq!(call["presence"], "both");
            assert_eq!(call["standing"], "agreeing_marked");
            assert_eq!(
                call["reasons"],
                serde_json::json!([{
                    "kind": "copied",
                    "direction": "from_event",
                    "sessions": [fork]
                }]),
                "{name} {label}"
            );
            wholes.push(without_location(whole));

            // The range of the session it came from holds the call; the fork's
            // range does not: the call is the event's session's.
            let in_original = reconciled(ledger, &["--session", original], 0);
            assert_eq!(in_original["calls"], 1, "{name} {label}");
            assert_eq!(classes(&in_original), [0, 1, 0, 0, 0], "{name} {label}");
            originals.push(without_location(in_original));
            let in_fork = reconciled(ledger, &["--session", fork], 0);
            assert_eq!(in_fork["calls"], 0, "{name} {label}");
            assert_eq!(classes(&in_fork), [0, 0, 0, 0, 0], "{name} {label}");
            forks.push(without_location(in_fork));
        }
        // The same answer, whatever the order of the imports.
        for (scope, documents) in [("all", &wholes), ("original", &originals), ("fork", &forks)] {
            let first = &documents[0];
            for other in documents {
                assert_eq!(other, first, "{name}: range {scope}");
            }
        }
        // Over the whole ledger and in the range of the original the call is
        // the same, apart from which session was asked for.
        let mut in_original = originals[0].clone();
        let mut whole = wholes[0].clone();
        for document in [&mut in_original, &mut whole] {
            document
                .as_object_mut()
                .expect("an object")
                .remove("session");
        }
        assert_eq!(in_original, whole, "{name}");
    }
}

#[test]
fn the_text_of_a_fork_notes_where_the_response_was_copied_and_agrees() {
    let ledgers = forked_ledgers("fork-text", FORK_LOW, FORK_HIGH);
    for (label, ledger) in &ledgers {
        let run = in_ledger(ledger, false, &["reconcile"]);
        let text = answered(&run, 0);
        has_line(text, "calls: 1");
        has_line(text, "agreeing: 0");
        has_line(text, "agreeing with marks: 1");
        has_line(text, "missing from the record: 0");
        has_line(text, "in disagreement: 0");
        has_line(text, "agreement of comparable calls: 1 of 1");
        has_line(
            text,
            "  the same response is in another session's record: 1",
        );
        has_line(text, "calls that do not agree: none");
        has_line(text, "calls noted:");
        has_line(text, &format!("call: {FORK_REQUEST}"));
        has_line(text, &format!("  session: {FORK_LOW}"));
        has_line(
            text,
            &format!(
                "  note: copied into the record of session {FORK_HIGH}; \
                 the event names the session it came from"
            ),
        );
        assert!(!text.contains("reason:"), "{label}: {text}");
    }
}

#[test]
fn the_totals_of_a_report_count_a_copied_response_once_for_every_range() {
    let alone = fixed_dir("fork-report-alone");
    let records = fixed_dir("fork-report-alone-records");
    import_path(&alone, &write_fork_record(&records, FORK_LOW));
    assert_eq!(receive_new(&alone, &fork_event_body(FORK_LOW)), 1);
    let alone_report = reported(&alone, &[]);
    assert_eq!(alone_report["calls"], 1);

    let ledgers = forked_ledgers("fork-report", FORK_LOW, FORK_HIGH);
    for (label, ledger) in &ledgers {
        for further in [Vec::new(), vec!["--session", FORK_LOW]] {
            let report = reported(ledger, &further);
            assert_eq!(report["calls"], 1, "{label} {further:?}");
            assert_eq!(report["totals"], alone_report["totals"], "{label}");
            assert_eq!(report["totals"]["tokens"]["counted"], 1);
            assert_eq!(report["totals"]["tokens"]["value"]["input"], 10);
            assert_eq!(report["totals"]["tokens"]["value"]["total"], 100);
            assert_eq!(report["findings"]["copied"], 1, "{label}");
            // One run, the main run of the session the call is in.
            let runs = report["runs"].as_array().expect("a list");
            assert_eq!(runs.len(), 1, "{label}");
            assert_eq!(runs[0]["session"], FORK_LOW, "{label}");
        }
        let in_fork = reported(ledger, &["--session", FORK_HIGH]);
        assert_eq!(in_fork["calls"], 0, "{label}");
        assert_eq!(in_fork["totals"]["tokens"]["counted"], 0);
    }
}

/// The lines of an export that are calls, as documents.
fn exported_calls(run: &Run) -> Vec<Value> {
    answered(run, 0)
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).expect("a line is JSON"))
        .filter(|line| line["kind"] == "call")
        .collect()
}

#[test]
fn an_export_carries_the_copied_mark_in_both_forms_and_the_call_once() {
    let ledgers = forked_ledgers("fork-export", FORK_LOW, FORK_HIGH);
    for (label, ledger) in &ledgers {
        let run = in_ledger(ledger, false, &["export", "--format", "json"]);
        let calls = exported_calls(&run);
        assert_eq!(calls.len(), 1, "{label}");
        assert_eq!(calls[0]["session"], FORK_LOW, "{label}");
        assert_eq!(
            calls[0]["marks"],
            serde_json::json!([{
                "kind": "copied",
                "direction": "from_event",
                "sessions": [FORK_HIGH]
            }]),
            "{label}"
        );

        let in_original = in_ledger(
            ledger,
            false,
            &["export", "--format", "json", "--session", FORK_LOW],
        );
        assert_eq!(exported_calls(&in_original).len(), 1, "{label}");
        let in_fork = in_ledger(
            ledger,
            false,
            &["export", "--format", "json", "--session", FORK_HIGH],
        );
        assert!(exported_calls(&in_fork).is_empty(), "{label}");

        let spans = in_ledger(ledger, false, &["export", "--format", "otel-genai"]);
        let lines: Vec<Value> = answered(&spans, 0)
            .lines()
            .map(|line| serde_json::from_str(line).expect("a line is JSON"))
            .collect();
        assert_eq!(lines.len(), 1, "{label}");
        let attributes = lines[0]["resourceSpans"][0]["scopeSpans"][0]["spans"][0]["attributes"]
            .as_array()
            .expect("attributes");
        let marks = attributes
            .iter()
            .find(|attribute| attribute["key"] == "tokenprobe.marks")
            .expect("the marks are written");
        assert_eq!(
            marks["value"],
            serde_json::json!({"arrayValue": {"values": [{"stringValue": "copied"}]}}),
            "{label}"
        );
    }
}

#[test]
fn importing_the_same_records_again_changes_nothing_in_what_reconcile_and_report_say() {
    let records = fixed_dir("fork-repeat-records");
    let original_file = write_fork_record(&records, FORK_LOW);
    let fork_file = write_fork_record(&records, FORK_HIGH);
    let once = fixed_dir("fork-repeat-once");
    let thrice = fixed_dir("fork-repeat-thrice");
    for ledger in [&once, &thrice] {
        let first = import_path(ledger, &fork_file);
        assert_eq!(first["stored"], 1);
        assert_eq!(receive_new(ledger, &fork_event_body(FORK_LOW)), 1);
    }
    // A copy is set apart by the first import of the original, as ADR-43 keeps
    // doing for what differs. The same difference received again is the same,
    // and is kept once, so the import says it differs only the first time
    // (ADR-85).
    for (ledger, times) in [(&once, 1), (&thrice, 3)] {
        for time in 0..times {
            let imported = import_path(ledger, &original_file);
            assert_eq!(imported["stored"], 0);
            assert_eq!(imported["differing"], u64::from(time == 0));
        }
    }

    for further in scopes(FORK_LOW, FORK_HIGH) {
        let once_document = without_location(reconciled(&once, &further, 0));
        let thrice_document = without_location(reconciled(&thrice, &further, 0));
        assert_eq!(once_document, thrice_document, "{further:?}");
        let once_report = without_location(reported(&once, &further));
        let thrice_report = without_location(reported(&thrice, &further));
        assert_eq!(once_report, thrice_report, "{further:?}");
    }
}

#[test]
fn a_call_whose_event_and_record_name_two_sessions_is_in_the_events_range_only() {
    // The record names the session FORK_HIGH and the event FORK_LOW, and it is
    // not a copy: one record, one event. The call is the event's session's, in
    // the whole ledger and in that range, with the difference marked; it is not
    // a call of one path in either range (ADR-57).
    let ledger = fixed_dir("fork-two-sessions");
    let records = fixed_dir("fork-two-sessions-records");
    import_path(&ledger, &write_fork_record(&records, FORK_HIGH));
    assert_eq!(receive_new(&ledger, &fork_event_body(FORK_LOW)), 1);

    let whole = reconciled(&ledger, &[], 1);
    assert_eq!(whole["calls"], 1);
    assert_eq!(classes(&whole), [0, 0, 0, 0, 1]);
    assert_eq!(listed(&whole), [FORK_REQUEST]);
    let call = &whole["not_agreeing"][0];
    assert_eq!(call["session"], FORK_LOW);
    assert_eq!(call["presence"], "both");
    assert_eq!(kinds(call), ["fields_differ"]);
    assert_eq!(call["reasons"][0]["fields"], serde_json::json!(["session"]));

    let in_events_session = reconciled(&ledger, &["--session", FORK_LOW], 1);
    assert_eq!(in_events_session["not_agreeing"], whole["not_agreeing"]);
    assert_eq!(in_events_session["calls"], 1);
    assert_eq!(classes(&in_events_session), [0, 0, 0, 0, 1]);
    let in_record_session = reconciled(&ledger, &["--session", FORK_HIGH], 0);
    assert_eq!(in_record_session["calls"], 0);

    assert_eq!(reported(&ledger, &["--session", FORK_LOW])["calls"], 1);
    assert_eq!(reported(&ledger, &["--session", FORK_HIGH])["calls"], 0);
}

#[test]
fn an_event_in_a_session_no_record_holds_the_response_in_says_no_direction_and_disagrees() {
    for (label, order) in [
        ("low-first", [FORK_LOW, FORK_HIGH]),
        ("high-first", [FORK_HIGH, FORK_LOW]),
    ] {
        let ledger = fixed_dir(&format!("fork-no-origin-{label}"));
        let records = fixed_dir(&format!("fork-no-origin-{label}-records"));
        for session in order {
            import_path(&ledger, &write_fork_record(&records, session));
        }
        assert_eq!(receive_new(&ledger, &fork_event_body(FORK_THIRD)), 1);

        let whole = reconciled(&ledger, &[], 1);
        assert_eq!(classes(&whole), [0, 0, 0, 0, 1], "{label}");
        assert_eq!(request_ids(&whole, "noted"), Vec::<&str>::new());
        let call = &whole["not_agreeing"][0];
        assert_eq!(call["session"], FORK_THIRD, "{label}");
        assert_eq!(kinds(call), ["fields_differ", "copied"], "{label}");
        assert_eq!(call["reasons"][0]["fields"], serde_json::json!(["session"]));
        assert_eq!(
            call["reasons"][1],
            serde_json::json!({
                "kind": "copied",
                "direction": "unknown",
                "sessions": [FORK_LOW, FORK_HIGH]
            }),
            "{label}"
        );
        // The same call in the range of the event's session.
        let in_range = reconciled(&ledger, &["--session", FORK_THIRD], 1);
        assert_eq!(in_range["not_agreeing"], whole["not_agreeing"], "{label}");

        let run = in_ledger(&ledger, false, &["reconcile"]);
        let text = answered(&run, 1);
        has_line(
            text,
            "  reason: observations disagree about fields: session",
        );
        has_line(
            text,
            &format!(
                "  note: the same response is also in the records of sessions {FORK_LOW}, {FORK_HIGH}"
            ),
        );
    }
}

#[test]
fn a_copy_in_a_ledger_of_the_records_alone_says_no_direction_and_is_missing_from_the_events() {
    for (label, order) in [
        ("low-first", [FORK_LOW, FORK_HIGH]),
        ("high-first", [FORK_HIGH, FORK_LOW]),
    ] {
        let ledger = fixed_dir(&format!("fork-records-only-{label}"));
        let records = fixed_dir(&format!("fork-records-only-{label}-records"));
        for session in order {
            import_path(&ledger, &write_fork_record(&records, session));
        }
        let whole = reconciled(&ledger, &[], 1);
        assert_eq!(classes(&whole), [0, 0, 0, 1, 0], "{label}");
        let call = &whole["not_agreeing"][0];
        assert_eq!(call["presence"], "transcript_only");
        assert_eq!(call["standing"], "missing_from_events");
        assert_eq!(kinds(call), ["copied"]);
        assert_eq!(call["reasons"][0]["direction"], "unknown");
        // The session of the call is that of the record imported first, a
        // limit of a ledger of the records alone (ADR-56).
        assert_eq!(call["session"], order[0], "{label}");
    }
}

// ---- calls the record does not carry ------------------------------------------
//
// The kind of a call is what its event says (`query_source`). The events and the
// records of these tests are made here from invented ids and numbers, except
// where the nested case is used as it is. Every call has the same counts in
// both paths, so a call that is not seen by both stands where its kind puts it,
// and a call that is seen by both agrees.

const KIND_SESSION: &str = "fa000000-0000-4000-8000-000000000001";
const KIND_FORK: &str = "fa000000-0000-4000-8000-000000000002";
const KIND_PROMPT: &str = "fa000000-0000-4000-8000-0000000000b1";
const KIND_FORK_PROMPT: &str = "fa000000-0000-4000-8000-0000000000b2";
const KIND_AGENT: &str = "afa0000000000001";
const COMPACT_SOURCE: &str = "compact";
const MEASURED_WITH: &str = "claude-code 2.1.334";

fn kind_request(n: u32) -> String {
    format!("req_fa01{n:020}")
}

fn kind_message(n: u32) -> String {
    format!("msg_fa01{n:020}")
}

fn kind_uuid(n: u32) -> String {
    format!("fa000000-0000-4000-8000-{n:012x}")
}

fn kind_time(n: u32) -> String {
    format!("2026-12-02T08:{:02}:{:02}.000Z", n / 60, n % 60)
}

/// The line of the user's prompt that the responses of a record hang from.
fn kind_user_line(session: &str, uuid: u32, prompt: &str, agent: Option<&str>) -> String {
    let mut line = serde_json::json!({
        "type": "user",
        "uuid": kind_uuid(uuid),
        "parentUuid": null,
        "promptId": prompt,
        "sessionId": session,
        "timestamp": kind_time(0),
        "message": {"role": "user", "content": "placeholder"}
    });
    if let Some(agent) = agent {
        line["agentId"] = serde_json::json!(agent);
        line["isSidechain"] = serde_json::json!(true);
    }
    line.to_string()
}

/// The line of the response `n`, which hangs from the line `parent`. Every
/// response has the same counts, the same in the event of the call.
fn kind_response_line(session: &str, parent: u32, n: u32, agent: Option<&str>) -> String {
    let mut line = serde_json::json!({
        "type": "assistant",
        // A line of its own in every record, the copy of a response included.
        "uuid": kind_uuid(parent + 1000 + n),
        "parentUuid": kind_uuid(parent),
        "timestamp": kind_time(n),
        "sessionId": session,
        "requestId": kind_request(n),
        "message": {
            "id": kind_message(n),
            "model": "model-a",
            "role": "assistant",
            "content": [{"type": "text", "text": "placeholder"}],
            "stop_reason": "end_turn",
            "usage": {
                "input_tokens": 10,
                "output_tokens": 20,
                "cache_read_input_tokens": 30,
                "cache_creation_input_tokens": 40,
                "cache_creation": {
                    "ephemeral_5m_input_tokens": 15,
                    "ephemeral_1h_input_tokens": 25
                }
            }
        }
    });
    if let Some(agent) = agent {
        line["agentId"] = serde_json::json!(agent);
        line["isSidechain"] = serde_json::json!(true);
    }
    line.to_string()
}

/// The record of the call `n` in an event: the same counts as its response, and
/// the kind `query_source` when one is given.
fn kind_event(n: u32, session: &str, agent: Option<&str>, query_source: Option<&str>) -> Value {
    let mut attributes = vec![
        text("event.name", "api_request"),
        text("session.id", session),
        text("prompt.id", KIND_PROMPT),
        text("request_id", &kind_request(n)),
        text("model", "model-a"),
        int("input_tokens", 10),
        int("output_tokens", 20),
        int("cache_read_tokens", 30),
        int("cache_creation_tokens", 40),
        int("cache_creation_5m_tokens", 15),
        int("cache_creation_1h_tokens", 25),
    ];
    if let Some(agent) = agent {
        attributes.push(text("agent_id", agent));
    }
    if let Some(source) = query_source {
        attributes.push(text("query_source", source));
    }
    serde_json::json!({"timeUnixNano": "1796184001000000000", "attributes": attributes})
}

/// Writes `lines` as the file at `path`, and the directories above it.
fn write_lines(path: &Path, lines: &[String]) {
    fs::create_dir_all(path.parent().expect("a file has a directory"))
        .expect("the directory is created");
    fs::write(path, lines.join("\n") + "\n").expect("the file is written");
}

/// The body of the nested case with the records `extra` added to its events.
fn nested_events_with(extra: Vec<Value>) -> String {
    let mut parsed: Value = serde_json::from_str(&nested_events()).expect("the fixture is JSON");
    parsed["resourceLogs"][0]["scopeLogs"][0]["logRecords"]
        .as_array_mut()
        .expect("the records are a list")
        .extend(extra);
    parsed.to_string()
}

/// The entries of the list `member` of a document.
fn entries<'a>(document: &'a Value, member: &str) -> &'a [Value] {
    document[member]
        .as_array()
        .unwrap_or_else(|| panic!("{member} is a list"))
}

/// The one entry of `member` for the call `request`.
fn entry_of<'a>(document: &'a Value, member: &str, request: &str) -> &'a Value {
    entries(document, member)
        .iter()
        .find(|call| call["request_id"] == request)
        .unwrap_or_else(|| panic!("{request} is in {member} of {document}"))
}

/// A ledger of the nested case, its records imported and its events received,
/// with the events `extra` besides.
fn nested_ledger_with(name: &str, extra: Vec<Value>) -> PathBuf {
    let ledger = fixed_dir(name);
    let added = u64::try_from(extra.len()).expect("a few");
    assert_eq!(
        receive_new(&ledger, &nested_events_with(extra)),
        4 + added,
        "{name}"
    );
    import(&ledger, "nested");
    ledger
}

#[test]
fn a_compaction_that_only_the_events_hold_is_reported_apart_and_the_answer_is_yes() {
    let compaction = kind_event(90, NESTED_SESSION, None, Some(COMPACT_SOURCE));
    let ledger = nested_ledger_with("kinds-compaction", vec![compaction]);

    let whole = document(&in_ledger(&ledger, true, &["reconcile"]), 0);
    assert_eq!(whole["calls"], 5);
    assert_eq!(classes(&whole), [4, 0, 0, 0, 0]);
    assert_eq!(whole["outside_record"], 1);
    assert_classes_add_up(&whole);
    assert_eq!(whole["comparable"], 4);
    assert_eq!(whole["comparable_agreement"]["numerator"], 4);
    assert_eq!(whole["comparable_agreement"]["denominator"], 4);
    assert_findings(&whole, &[]);
    assert_eq!(listed(&whole), Vec::<&str>::new());
    assert_eq!(request_ids(&whole, "noted"), [kind_request(90)]);
    let call = &whole["noted"][0];
    assert_eq!(call["session"], NESTED_SESSION);
    assert_eq!(call["presence"], "event_only");
    assert_eq!(call["standing"], "outside_record");
    assert_eq!(
        call["kind"],
        serde_json::json!({"state": "unrecorded", "label": "compact"})
    );
    assert_eq!(call["reasons"], Value::Array(Vec::new()));

    // What the kinds were read with: the events' adapter, and the version of the
    // provider the list was measured with.
    let sources = entries(&whole, "kind_sources");
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0]["adapter"]["name"], "claude-code-events");
    assert_eq!(sources[0]["measured_with"], MEASURED_WITH);
    let version = sources[0]["adapter"]["version"]
        .as_str()
        .expect("a version")
        .to_owned();
    assert!(!version.is_empty());

    // The same call, and the same answer, in the range of its session.
    let in_range = document(
        &in_ledger(&ledger, true, &["reconcile", "--session", NESTED_SESSION]),
        0,
    );
    assert_eq!(in_range["calls"], 5);
    assert_eq!(in_range["outside_record"], 1);
    assert_eq!(in_range["noted"], whole["noted"]);
    let elsewhere = document(
        &in_ledger(&ledger, true, &["reconcile", "--session", SESSION_A]),
        0,
    );
    assert_eq!(elsewhere["calls"], 0);
    assert_eq!(elsewhere["outside_record"], 0);

    let run = in_ledger(&ledger, false, &["reconcile"]);
    let text = answered(&run, 0);
    has_line(
        text,
        &format!(
            "call kinds read by: claude-code-events {version} (measured with {MEASURED_WITH})"
        ),
    );
    has_line(text, "calls: 5");
    has_line(text, "agreeing: 4");
    has_line(text, "outside the record: 1");
    has_line(text, "missing from the record: 0");
    has_line(text, "agreement of comparable calls: 4 of 4");
    has_line(text, "calls that do not agree: none");
    has_line(text, "calls noted:");
    has_line(text, &format!("call: {}", kind_request(90)));
    has_line(text, "  seen by: event only");
    has_line(text, "  kind: compact (not carried by the record)");
}

#[test]
fn a_kind_the_list_does_not_know_and_no_kind_are_missing_from_the_record_and_the_answer_is_no() {
    let ledger = fixed_dir("kinds-unknown");
    let events = body(vec![
        kind_event(1, KIND_SESSION, None, Some(COMPACT_SOURCE)),
        kind_event(2, KIND_SESSION, None, Some("sdk")),
        kind_event(3, KIND_SESSION, None, Some("example_upkeep")),
        kind_event(4, KIND_SESSION, None, None),
    ]);
    assert_eq!(receive_new(&ledger, &events), 4);

    let whole = document(&in_ledger(&ledger, true, &["reconcile"]), 1);
    assert_eq!(whole["calls"], 4);
    assert_eq!(classes(&whole), [0, 0, 3, 0, 0]);
    assert_eq!(whole["outside_record"], 1);
    assert_classes_add_up(&whole);
    assert_eq!(whole["comparable"], 3);
    assert_eq!(whole["comparable_agreement"]["numerator"], 0);
    assert_eq!(whole["comparable_agreement"]["denominator"], 3);
    assert_eq!(
        listed(&whole),
        [kind_request(2), kind_request(3), kind_request(4)]
    );
    for (request, kind) in [
        (2, serde_json::json!({"state": "unlisted", "label": "sdk"})),
        (
            3,
            serde_json::json!({"state": "unlisted", "label": "example_upkeep"}),
        ),
        (4, serde_json::json!({"state": "not_stated"})),
    ] {
        let call = entry_of(&whole, "not_agreeing", &kind_request(request));
        assert_eq!(call["standing"], "missing_from_record");
        assert_eq!(call["presence"], "event_only");
        assert_eq!(call["kind"], kind);
    }
    assert_eq!(request_ids(&whole, "noted"), [kind_request(1)]);
    assert_eq!(
        entry_of(&whole, "noted", &kind_request(1))["kind"],
        serde_json::json!({"state": "unrecorded", "label": "compact"})
    );

    let run = in_ledger(&ledger, false, &["reconcile"]);
    let text = answered(&run, 1);
    has_line(text, "outside the record: 1");
    has_line(text, "missing from the record: 3");
    has_line(text, "agreement of comparable calls: 0 of 3");
    has_line(text, "  kind: sdk (not listed as outside the record)");
    has_line(
        text,
        "  kind: example_upkeep (not listed as outside the record)",
    );
    has_line(text, "  kind: not stated");
    has_line(text, "  kind: compact (not carried by the record)");
}

#[test]
fn the_same_event_stands_by_the_kind_it_names_and_a_report_of_it_is_the_same() {
    // The same events, with and without the attribute that names a kind the
    // record does not carry: the answer differs by the kind, and what a report
    // adds up does not.
    let with = fixed_dir("kinds-read-with");
    let without = fixed_dir("kinds-read-without");
    let events = |source: Option<&str>| body(vec![kind_event(1, KIND_SESSION, None, source)]);
    assert_eq!(receive_new(&with, &events(Some(COMPACT_SOURCE))), 1);
    assert_eq!(receive_new(&without, &events(None)), 1);

    let outside = document(&in_ledger(&with, true, &["reconcile"]), 0);
    let missing = document(&in_ledger(&without, true, &["reconcile"]), 1);
    assert_eq!(outside["outside_record"], 1);
    assert_eq!(missing["missing_from_record"], 1);
    // The reports of the two are the same: a kind is not a value of a call.
    let report_with = reported(&with, &[]);
    let report_without = reported(&without, &[]);
    assert_eq!(report_with["totals"], report_without["totals"]);
    assert_eq!(report_with["runs"], report_without["runs"]);
    assert_eq!(report_with["calls"], report_without["calls"]);
}

#[test]
fn a_call_only_the_records_hold_has_no_event_and_the_text_does_not_say_none_was_stated() {
    let ledger = fixed_dir("kinds-records-only");
    import(&ledger, "nested");

    let whole = document(&in_ledger(&ledger, true, &["reconcile"]), 1);
    for call in entries(&whole, "not_agreeing") {
        assert_eq!(call["kind"], serde_json::json!({"state": "no_event"}));
        assert_eq!(call["kind"].as_object().expect("an object").len(), 1);
    }
    let run = in_ledger(&ledger, false, &["reconcile"]);
    let text = answered(&run, 1);
    assert_eq!(
        text.matches("  kind: none (no event)\n").count(),
        4,
        "{text}"
    );
    assert!(!text.contains("not stated"), "{text}");
}

#[test]
fn a_call_both_paths_hold_is_compared_whatever_kind_its_event_states() {
    // The first call of the nested case, with the kind of a compaction.
    let first = {
        let mut event = kind_event(1, NESTED_SESSION, None, Some(COMPACT_SOURCE));
        event["attributes"] = serde_json::json!([
            text("event.name", "api_request"),
            text("session.id", NESTED_SESSION),
            text("prompt.id", "e1000000-0000-4000-8000-0000000000b1"),
            text("request_id", NESTED_REQUESTS[0]),
            text("model", "model-a"),
            int("input_tokens", 1),
            int("output_tokens", 2),
            int("cache_read_tokens", 3),
            int("cache_creation_tokens", 4),
            int("cache_creation_5m_tokens", 2),
            int("cache_creation_1h_tokens", 2),
            text("query_source", COMPACT_SOURCE),
        ]);
        event
    };
    let others = body(vec![first.clone()]);
    let ledger = fixed_dir("kinds-both-paths");
    assert_eq!(receive_new(&ledger, &others), 1);
    import(&ledger, "nested");
    // Of the four calls of the records, one has its event: it agrees, with no
    // mark, and is not outside the record.
    let whole = document(&in_ledger(&ledger, true, &["reconcile"]), 1);
    assert_eq!(whole["calls"], 4);
    assert_eq!(whole["agreeing"], 1);
    assert_eq!(whole["outside_record"], 0);
    assert_eq!(whole["missing_from_events"], 3);
    assert_findings(&whole, &[]);

    // The same, with other tokens in the event: a difference is a difference.
    let mut changed = first;
    for attribute in changed["attributes"].as_array_mut().expect("a list") {
        if attribute["key"] == "input_tokens" {
            attribute["value"] = serde_json::json!({"intValue": 5});
        }
    }
    let other = fixed_dir("kinds-both-paths-differ");
    assert_eq!(receive_new(&other, &body(vec![changed])), 1);
    import(&other, "nested");
    let differing = document(&in_ledger(&other, true, &["reconcile"]), 1);
    assert_eq!(differing["in_disagreement"], 1);
    assert_eq!(differing["outside_record"], 0);
    assert_findings(&differing, &[("tokens_differ", 1)]);
    let call = entry_of(&differing, "not_agreeing", NESTED_REQUESTS[0]);
    assert_eq!(call["standing"], "in_disagreement");
    assert_eq!(
        call["kind"],
        serde_json::json!({"state": "unrecorded", "label": "compact"})
    );
}

#[test]
fn a_call_outside_the_record_whose_split_does_not_add_up_is_in_disagreement() {
    let ledger = fixed_dir("kinds-split-mismatch");
    let mut event = kind_event(1, KIND_SESSION, None, Some(COMPACT_SOURCE));
    for attribute in event["attributes"].as_array_mut().expect("a list") {
        if attribute["key"] == "cache_creation_5m_tokens" {
            attribute["value"] = serde_json::json!({"intValue": 1});
        }
    }
    assert_eq!(receive_new(&ledger, &body(vec![event])), 1);

    let whole = document(&in_ledger(&ledger, true, &["reconcile"]), 1);
    assert_eq!(whole["outside_record"], 0);
    assert_eq!(whole["in_disagreement"], 1);
    assert_findings(&whole, &[("split_mismatch", 1)]);
    let call = entry_of(&whole, "not_agreeing", &kind_request(1));
    assert_eq!(call["standing"], "in_disagreement");
    assert_eq!(
        call["kind"],
        serde_json::json!({"state": "unrecorded", "label": "compact"})
    );
}

#[test]
fn a_range_of_calls_outside_the_record_only_agrees_and_has_no_agreement_ratio() {
    let ledger = fixed_dir("kinds-all-outside");
    let events = body(vec![
        kind_event(1, KIND_SESSION, None, Some("generate_session_title")),
        kind_event(2, KIND_SESSION, None, Some("agent_summary")),
    ]);
    assert_eq!(receive_new(&ledger, &events), 2);

    let whole = document(&in_ledger(&ledger, true, &["reconcile"]), 0);
    assert_eq!(whole["calls"], 2);
    assert_eq!(whole["outside_record"], 2);
    assert_eq!(classes(&whole), [0, 0, 0, 0, 0]);
    assert_classes_add_up(&whole);
    assert_eq!(whole["comparable"], 0);
    // The member stays, and it is not 0 percent.
    assert_eq!(whole["comparable_agreement"], Value::Null);
    assert_eq!(listed(&whole), Vec::<&str>::new());
    let labels: Vec<&Value> = entries(&whole, "noted")
        .iter()
        .map(|call| &call["kind"]["label"])
        .collect();
    assert_eq!(labels, ["generate_session_title", "agent_summary"]);

    let run = in_ledger(&ledger, false, &["reconcile"]);
    let text = answered(&run, 0);
    has_line(text, "outside the record: 2");
    has_line(text, "agreement of comparable calls: no calls");
}

#[test]
fn an_empty_ledger_still_says_what_its_kinds_would_be_read_with() {
    let ledger = fixed_dir("kinds-empty");
    // A directory with nothing in it is not a ledger; opening it to write
    // makes one.
    open(&ledger).expect("the ledger is made");
    let whole = document(&in_ledger(&ledger, true, &["reconcile"]), 0);
    assert_eq!(whole["outside_record"], 0);
    assert_eq!(whole["comparable"], 0);
    let sources = entries(&whole, "kind_sources");
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0]["adapter"]["name"], "claude-code-events");
    assert_eq!(sources[0]["measured_with"], MEASURED_WITH);
}

#[test]
fn a_report_and_an_export_count_a_call_outside_the_record_as_they_count_any_other() {
    let compaction = kind_event(90, NESTED_SESSION, None, Some(COMPACT_SOURCE));
    let ledger = nested_ledger_with("kinds-report", vec![compaction.clone()]);
    // The same ledger with the call's event naming no kind.
    let mut unnamed = compaction;
    unnamed["attributes"]
        .as_array_mut()
        .expect("a list")
        .retain(|attribute| attribute["key"] != "query_source");
    let other = nested_ledger_with("kinds-report-unnamed", vec![unnamed]);

    let report = reported(&ledger, &[]);
    let unnamed_report = reported(&other, &[]);
    assert_eq!(report["calls"], 5);
    assert_eq!(report["totals"], unnamed_report["totals"]);
    assert_eq!(report["runs"], unnamed_report["runs"]);
    assert_eq!(report["findings"], unnamed_report["findings"]);
    // The four calls of the nested case and the call outside the record: the
    // input of each is added.
    assert_eq!(report["totals"]["tokens"]["counted"], 5);
    assert_eq!(
        report["totals"]["tokens"]["value"]["input"],
        1 + 10 + 100 + 1000 + 10
    );
    assert_eq!(
        reported(&ledger, &["--session", NESTED_SESSION])["totals"],
        report["totals"]
    );

    // An export has the calls as it had them, and names no kind and no standing.
    let run = in_ledger(&ledger, false, &["export", "--format", "json"]);
    let calls = exported_calls(&run);
    assert_eq!(calls.len(), 5);
    for call in &calls {
        let members = call.as_object().expect("a call is an object");
        assert!(!members.contains_key("standing"), "{call}");
        assert!(!members.contains_key("label"), "{call}");
        assert_eq!(call["kind"], "call");
    }
    let spans = in_ledger(&ledger, false, &["export", "--format", "otel-genai"]);
    assert_eq!(answered(&spans, 0).lines().count(), 5);
}

/// A ledger of a session of the shape the provider's own run had: 12 calls in
/// the record (7 of the session, 5 of a subagent), the event of each and the
/// event of a compaction, which the record does not hold, and the record of a
/// fork that writes one of the responses again. `fork_first` says whether the
/// fork's record is imported before the original's.
fn run_shaped_ledger(name: &str, fork_first: bool) -> PathBuf {
    let ledger = fixed_dir(name);
    let original = fixed_dir(&format!("{name}-original"));
    let fork = fixed_dir(&format!("{name}-fork"));

    let mut main_lines = vec![kind_user_line(KIND_SESSION, 0, KIND_PROMPT, None)];
    main_lines.extend((1..=7).map(|n| kind_response_line(KIND_SESSION, 0, n, None)));
    write_lines(&original.join(format!("{KIND_SESSION}.jsonl")), &main_lines);

    let mut agent_lines = vec![kind_user_line(
        KIND_SESSION,
        500,
        KIND_PROMPT,
        Some(KIND_AGENT),
    )];
    agent_lines
        .extend((8..=12).map(|n| kind_response_line(KIND_SESSION, 500, n, Some(KIND_AGENT))));
    let subagents = original.join(KIND_SESSION).join("subagents");
    write_lines(
        &subagents.join(format!("agent-{KIND_AGENT}.jsonl")),
        &agent_lines,
    );
    fs::write(
        subagents.join(format!("agent-{KIND_AGENT}.meta.json")),
        r#"{"agentType":"general-purpose","isBuiltIn":true,"description":"placeholder","spawnDepth":1,"finished":true}"#,
    )
    .expect("the meta file is written");

    // The fork writes the response 3 again, under its own session and prompt.
    write_lines(
        &fork.join(format!("{KIND_FORK}.jsonl")),
        &[
            kind_user_line(KIND_FORK, 700, KIND_FORK_PROMPT, None),
            kind_response_line(KIND_FORK, 700, 3, None),
        ],
    );

    let order = if fork_first {
        [&fork, &original]
    } else {
        [&original, &fork]
    };
    for path in order {
        import_path(&ledger, path);
    }

    let mut records: Vec<Value> = (1..=7)
        .map(|n| kind_event(n, KIND_SESSION, None, Some("sdk")))
        .collect();
    records.extend((8..=12).map(|n| {
        kind_event(
            n,
            KIND_SESSION,
            Some(KIND_AGENT),
            Some("agent:builtin:Explore"),
        )
    }));
    records.push(kind_event(13, KIND_SESSION, None, Some(COMPACT_SOURCE)));
    assert_eq!(receive_new(&ledger, &body(records)), 13);
    ledger
}

#[test]
fn a_run_with_a_subagent_a_compaction_and_a_fork_agrees_whichever_record_is_imported_first() {
    let mut documents = Vec::new();
    for (label, fork_first) in [("original-first", false), ("fork-first", true)] {
        let ledger = run_shaped_ledger(&format!("kinds-run-{label}"), fork_first);
        let whole = document(&in_ledger(&ledger, true, &["reconcile"]), 0);
        assert_eq!(whole["calls"], 13, "{label}");
        assert_eq!(whole["agreeing"], 11, "{label}");
        assert_eq!(whole["agreeing_marked"], 1, "{label}");
        assert_eq!(whole["outside_record"], 1, "{label}");
        assert_eq!(whole["missing_from_record"], 0, "{label}");
        assert_eq!(whole["missing_from_events"], 0, "{label}");
        assert_eq!(whole["in_disagreement"], 0, "{label}");
        assert_classes_add_up(&whole);
        assert_eq!(whole["comparable"], 12, "{label}");
        assert_eq!(whole["comparable_agreement"]["numerator"], 12, "{label}");
        assert_eq!(whole["comparable_agreement"]["denominator"], 12, "{label}");
        assert_findings(&whole, &[("copied", 1)]);
        assert_eq!(listed(&whole), Vec::<&str>::new(), "{label}");
        assert_eq!(
            request_ids(&whole, "noted"),
            [kind_request(3), kind_request(13)],
            "{label}"
        );
        assert_eq!(
            entry_of(&whole, "noted", &kind_request(3))["standing"],
            "agreeing_marked"
        );
        assert_eq!(
            entry_of(&whole, "noted", &kind_request(13))["standing"],
            "outside_record"
        );
        documents.push(without_location(whole));

        // The report counts the compaction as one of the 13 calls.
        let report = reported(&ledger, &[]);
        assert_eq!(report["calls"], 13, "{label}");
        assert_eq!(report["totals"]["tokens"]["value"]["input"], 130, "{label}");
    }
    assert_eq!(documents[0], documents[1]);
}

#[test]
fn an_interactive_session_with_a_title_summaries_and_a_compaction_agrees() {
    // Only the numbers of calls are those measured (25 in the events, 21 in the
    // record); the order of the calls, the subagents' runs and the kinds of the
    // 21 are not reproduced.
    let ledger = fixed_dir("kinds-interactive");
    let records = fixed_dir("kinds-interactive-records");
    let mut lines = vec![kind_user_line(KIND_SESSION, 0, KIND_PROMPT, None)];
    lines.extend((1..=21).map(|n| kind_response_line(KIND_SESSION, 0, n, None)));
    write_lines(&records.join(format!("{KIND_SESSION}.jsonl")), &lines);
    import_path(&ledger, &records);

    // 21 calls both paths hold, and four the events alone hold: a title, two
    // summaries and a compaction.
    // The 21 calls both paths hold say a made-up kind that the list does not
    // have: such a call is compared as any call is.
    let mut events: Vec<Value> = (1..=21)
        .map(|n| kind_event(n, KIND_SESSION, None, Some("example_main_loop")))
        .collect();
    events.extend([
        kind_event(22, KIND_SESSION, None, Some("generate_session_title")),
        kind_event(23, KIND_SESSION, None, Some("agent_summary")),
        kind_event(24, KIND_SESSION, None, Some("agent_summary")),
        kind_event(25, KIND_SESSION, None, Some(COMPACT_SOURCE)),
    ]);
    assert_eq!(receive_new(&ledger, &body(events)), 25);

    let whole = document(&in_ledger(&ledger, true, &["reconcile"]), 0);
    assert_eq!(whole["calls"], 25);
    assert_eq!(whole["agreeing"], 21);
    assert_eq!(whole["outside_record"], 4);
    assert_eq!(whole["missing_from_record"], 0);
    assert_eq!(whole["missing_from_events"], 0);
    assert_eq!(whole["in_disagreement"], 0);
    assert_classes_add_up(&whole);
    assert_eq!(whole["comparable"], 21);
    assert_eq!(whole["comparable_agreement"]["numerator"], 21);
    assert_eq!(whole["comparable_agreement"]["denominator"], 21);
    assert_findings(&whole, &[]);
    assert_eq!(listed(&whole), Vec::<&str>::new());
    let noted: Vec<(&str, &Value)> = entries(&whole, "noted")
        .iter()
        .map(|call| {
            (
                call["request_id"].as_str().expect("a request id"),
                &call["kind"]["label"],
            )
        })
        .collect();
    assert_eq!(
        noted,
        [
            (
                kind_request(22).as_str(),
                &Value::from("generate_session_title")
            ),
            (kind_request(23).as_str(), &Value::from("agent_summary")),
            (kind_request(24).as_str(), &Value::from("agent_summary")),
            (kind_request(25).as_str(), &Value::from(COMPACT_SOURCE)),
        ]
    );

    let run = in_ledger(&ledger, false, &["reconcile"]);
    let text = answered(&run, 0);
    has_line(text, "calls: 25");
    has_line(text, "agreeing: 21");
    has_line(text, "outside the record: 4");
    has_line(text, "agreement of comparable calls: 21 of 21");
}

#[test]
fn the_same_event_received_again_with_another_kind_is_a_differing_observation_and_the_kind_is_the_stored_ones()
 {
    // `Fact::compare` compares the attributes, and the kind is an attribute of
    // the event, so an event received again with another `query_source` is not
    // the same: it is set apart, the call carries `differing_received` and is in
    // disagreement. The kind is read from the event that was stored first.
    let ledger = fixed_dir("kinds-received-again");
    assert_eq!(
        receive_new(
            &ledger,
            &body(vec![kind_event(
                1,
                KIND_SESSION,
                None,
                Some(COMPACT_SOURCE)
            )])
        ),
        1
    );
    assert_eq!(
        receive_new(
            &ledger,
            &body(vec![kind_event(
                1,
                KIND_SESSION,
                None,
                Some("example_main_loop")
            )])
        ),
        0
    );

    let whole = document(&in_ledger(&ledger, true, &["reconcile"]), 1);
    assert_eq!(whole["calls"], 1);
    assert_eq!(whole["in_disagreement"], 1);
    assert_eq!(whole["outside_record"], 0);
    assert_findings(&whole, &[("differing_received", 1)]);
    let call = entry_of(&whole, "not_agreeing", &kind_request(1));
    assert_eq!(call["standing"], "in_disagreement");
    assert_eq!(
        call["kind"],
        serde_json::json!({"state": "unrecorded", "label": "compact"})
    );

    // The same event received again with the same kind is the same: nothing.
    let same = fixed_dir("kinds-received-again-same");
    for _ in 0..2 {
        receive_new(
            &same,
            &body(vec![kind_event(
                1,
                KIND_SESSION,
                None,
                Some(COMPACT_SOURCE),
            )]),
        );
    }
    let again = document(&in_ledger(&same, true, &["reconcile"]), 0);
    assert_eq!(again["outside_record"], 1);
    assert_findings(&again, &[]);
}

#[test]
fn a_marked_response_line_is_not_stored_and_is_not_missing_from_the_events() {
    let ledger = fixed_dir("error-response");
    let records = fixed_dir("error-response-records");
    // The line the provider writes for a request that failed: marked, no counts.
    let failed = serde_json::json!({
        "type": "assistant",
        "uuid": kind_uuid(2000),
        "parentUuid": kind_uuid(0),
        "timestamp": kind_time(3),
        "sessionId": KIND_SESSION,
        "requestId": kind_request(3),
        "isApiErrorMessage": true,
        "message": {
            "id": kind_message(3),
            "model": "<synthetic>",
            "role": "assistant",
            "content": [{"type": "text", "text": "placeholder"}],
            "usage": {
                "input_tokens": 0,
                "output_tokens": 0,
                "cache_read_input_tokens": 0,
                "cache_creation_input_tokens": 0
            }
        }
    })
    .to_string();
    write_lines(
        &records.join(format!("{KIND_SESSION}.jsonl")),
        &[
            kind_user_line(KIND_SESSION, 0, KIND_PROMPT, None),
            kind_response_line(KIND_SESSION, 0, 1, None),
            kind_response_line(KIND_SESSION, 0, 2, None),
            failed,
        ],
    );
    let imported = import_path(&ledger, &records);
    assert_eq!(imported["stored"], 2);
    assert_eq!(imported["lines_not_about_a_call"]["error_responses"], 1);
    assert_eq!(imported["lines_not_about_a_call"]["without_call_key"], 0);
    assert_eq!(imported["unreadable"], 0);

    let events = vec![
        kind_event(1, KIND_SESSION, None, None),
        kind_event(2, KIND_SESSION, None, None),
    ];
    assert_eq!(receive_new(&ledger, &body(events)), 2);

    let whole = document(&in_ledger(&ledger, true, &["reconcile"]), 0);
    assert_eq!(whole["calls"], 2);
    assert_eq!(classes(&whole), [2, 0, 0, 0, 0]);
    assert_eq!(listed(&whole), Vec::<&str>::new());
}
