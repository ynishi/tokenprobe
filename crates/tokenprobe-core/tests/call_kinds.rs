//! The kind of a call, read over a real ledger directory: what the adapter reads
//! from the attribute an event keeps, that nothing of it is stored, and what a
//! reading says it rests on (ADR-55).
//!
//! The events and the records are made here from invented ids and numbers.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use tokenprobe_core::app::calls::ReadCalls;
use tokenprobe_core::app::ports::Scope;
use tokenprobe_core::domain::call::{Call, ObservedBy, Standing, Verdict};
use tokenprobe_core::domain::ids::SessionId;
use tokenprobe_core::domain::kind::{CallKind, EventKind, KindLabel};
use tokenprobe_core::domain::reconcile::Reconciliation;
use tokenprobe_core::infra::ledger::open;

const SESSION: &str = "fb000000-0000-4000-8000-000000000001";
const OTHER_SESSION: &str = "fb000000-0000-4000-8000-000000000002";

/// A fresh, empty directory for the test `name`.
fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("call_kinds")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory is removed");
    }
    fs::create_dir_all(&dir).expect("the directory is created");
    dir
}

fn request(n: u32) -> String {
    format!("req_fb01{n:020}")
}

fn text(key: &str, value: &str) -> Value {
    json!({"key": key, "value": {"stringValue": value}})
}

fn int(key: &str, value: i64) -> Value {
    json!({"key": key, "value": {"intValue": value}})
}

/// The event of call `n` in `session`, with the kind `query_source` when given.
fn event(n: u32, session: &str, query_source: Option<&str>) -> Value {
    let mut attributes = vec![
        text("event.name", "api_request"),
        text("session.id", session),
        text("request_id", &request(n)),
        text("model", "model-a"),
        int("input_tokens", 10),
        int("output_tokens", 20),
        int("cache_read_tokens", 30),
        int("cache_creation_tokens", 40),
    ];
    if let Some(source) = query_source {
        attributes.push(text("query_source", source));
    }
    json!({"timeUnixNano": "1796184001000000000", "attributes": attributes})
}

fn body(records: Vec<Value>) -> Vec<u8> {
    let body = json!({"resourceLogs": [{
        "resource": {"attributes": [text("service.version", "0.0.0-test")]},
        "scopeLogs": [{"logRecords": records}],
    }]});
    serde_json::to_vec(&body).expect("serialised")
}

/// A record of `session` that holds the calls `numbers`, with the counts their
/// events have.
fn record_text(session: &str, numbers: &[u32]) -> String {
    let user = json!({
        "type": "user",
        "uuid": format!("{session}-u"),
        "parentUuid": null,
        "promptId": format!("{session}-prompt"),
        "sessionId": session,
        "timestamp": "2026-12-02T06:00:00.000Z",
        "message": {"role": "user", "content": "placeholder"},
    });
    let mut lines = vec![user.to_string()];
    for n in numbers {
        let response = json!({
            "type": "assistant",
            "uuid": format!("{session}-a{n}"),
            "parentUuid": format!("{session}-u"),
            "timestamp": "2026-12-02T06:00:01.000Z",
            "sessionId": session,
            "requestId": request(*n),
            "message": {
                "id": format!("msg_fb01{n:020}"),
                "model": "model-a",
                "role": "assistant",
                "content": [{"type": "text", "text": "placeholder"}],
                "stop_reason": "end_turn",
                "usage": {
                    "input_tokens": 10,
                    "output_tokens": 20,
                    "cache_read_input_tokens": 30,
                    "cache_creation_input_tokens": 40,
                },
            },
        });
        lines.push(response.to_string());
    }
    lines.join("\n") + "\n"
}

fn session(text: &str) -> SessionId {
    SessionId::try_from(text).expect("valid session id")
}

fn call_of(read: &ReadCalls, n: u32) -> &Call {
    read.calls()
        .iter()
        .find(|call| call.request_id().as_str() == request(n))
        .unwrap_or_else(|| panic!("a call {n}"))
}

fn label(text: &str) -> KindLabel {
    KindLabel::new(text)
}

/// Every file under `dir`, at any depth.
fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(current) = pending.pop() {
        for entry in fs::read_dir(&current).expect("the directory is readable") {
            let path = entry.expect("the entry is readable").path();
            if path.is_dir() {
                pending.push(path);
            } else {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

#[test]
fn the_kind_of_a_call_is_what_the_adapter_reads_from_its_event() {
    let dir = fresh_dir("read");
    let ledger = open(&dir).expect("opened");
    let records = vec![
        event(1, SESSION, Some("generate_session_title")),
        event(2, SESSION, Some("agent_summary")),
        event(3, SESSION, Some("compact")),
        event(4, SESSION, Some("sdk")),
        event(5, SESSION, Some("agent:builtin:Explore")),
        event(6, SESSION, Some("repl_main_thread")),
        event(7, SESSION, Some("")),
        event(8, SESSION, None),
    ];
    let received = ledger.receive_events(&body(records)).expect("received");
    assert_eq!(received.unreadable(), 0);
    assert_eq!(received.ingest().created(), 8);

    let read = ledger.read_calls(&Scope::All).expect("calls");
    let kinds: Vec<(u32, CallKind)> = (1..=8)
        .map(|n| (n, call_of(&read, n).kind().clone()))
        .collect();
    assert_eq!(
        kinds,
        [
            (
                1,
                CallKind::Event(EventKind::Unrecorded(label("generate_session_title")))
            ),
            (
                2,
                CallKind::Event(EventKind::Unrecorded(label("agent_summary")))
            ),
            (3, CallKind::Event(EventKind::Unrecorded(label("compact")))),
            (4, CallKind::Event(EventKind::Unlisted(label("sdk")))),
            (
                5,
                CallKind::Event(EventKind::Unlisted(label("agent:builtin:Explore")))
            ),
            (
                6,
                CallKind::Event(EventKind::Unlisted(label("repl_main_thread")))
            ),
            (7, CallKind::Event(EventKind::Unlisted(label("")))),
            (8, CallKind::Event(EventKind::NotStated)),
        ]
    );
    // Only the three listed kinds stand outside the record; every other, and no
    // kind, is a call the record is missing.
    let standings: Vec<Standing> = (1..=8).map(|n| call_of(&read, n).standing()).collect();
    assert_eq!(
        standings,
        [
            Standing::OutsideRecord,
            Standing::OutsideRecord,
            Standing::OutsideRecord,
            Standing::MissingFromRecord,
            Standing::MissingFromRecord,
            Standing::MissingFromRecord,
            Standing::MissingFromRecord,
            Standing::MissingFromRecord,
        ]
    );
    assert_eq!(
        Reconciliation::of(read.calls()).verdict(),
        Verdict::Disagree
    );
}

#[test]
fn a_call_with_a_record_and_no_event_has_no_kind_and_one_with_both_has_its_events() {
    let dir = fresh_dir("paths");
    // The records are beside the ledger, not in it.
    let ledger = open(&dir.join("ledger")).expect("opened");
    let records = dir.join("records");
    fs::create_dir_all(&records).expect("the directory is created");
    fs::write(
        records.join(format!("{SESSION}.jsonl")),
        record_text(SESSION, &[1, 2]),
    )
    .expect("the record is written");
    let report = ledger.import_transcripts(&records).expect("imported");
    assert_eq!(report.unreadable(), 0);
    // The event of the call 2 states a kind the list names; the call 1 has none.
    ledger
        .receive_events(&body(vec![event(2, SESSION, Some("compact"))]))
        .expect("received");

    let read = ledger.read_calls(&Scope::All).expect("calls");
    assert_eq!(read.calls().len(), 2);
    let transcript_only = call_of(&read, 1);
    assert_eq!(transcript_only.observed_by(), ObservedBy::TranscriptOnly);
    assert_eq!(transcript_only.kind(), &CallKind::NoEvent);
    assert_eq!(transcript_only.standing(), Standing::MissingFromEvents);
    let both = call_of(&read, 2);
    assert_eq!(both.observed_by(), ObservedBy::Both);
    assert_eq!(
        both.kind(),
        &CallKind::Event(EventKind::Unrecorded(label("compact")))
    );
    // Both paths hold it, so it is compared as any call is, and agrees.
    assert_eq!(both.standing(), Standing::Agrees);
}

#[test]
fn what_the_kinds_were_read_with_is_the_adapter_and_the_version_the_list_was_measured_with() {
    let dir = fresh_dir("source");
    let ledger = open(&dir).expect("opened");
    for scope in [
        Scope::All,
        Scope::Session(session(SESSION)),
        Scope::Session(session(OTHER_SESSION)),
    ] {
        let read = ledger.read_calls(&scope).expect("calls");
        let sources = read.kind_sources();
        assert_eq!(sources.len(), 1, "{scope:?}");
        assert_eq!(sources[0].adapter().name(), "claude-code-events");
        assert_eq!(sources[0].adapter().version(), env!("CARGO_PKG_VERSION"));
        assert_eq!(sources[0].measured_with().as_str(), "claude-code 2.1.334");
    }
}

#[test]
fn nothing_of_a_kind_is_stored_and_a_ledger_read_again_reads_the_same() {
    let dir = fresh_dir("stored");
    let ledger = open(&dir).expect("opened");
    ledger
        .receive_events(&body(vec![event(1, SESSION, Some("compact"))]))
        .expect("received");
    let first = ledger.read_calls(&Scope::All).expect("calls");

    // What the ledger keeps of the event is the attribute the provider sent. The
    // kinds the adapter reads from it are not written anywhere.
    let mut kept_attribute = false;
    for path in files_under(&dir) {
        let content = fs::read_to_string(&path).unwrap_or_default();
        kept_attribute |= content.contains("claude_code.query_source");
        for word in ["unrecorded", "Unrecorded", "unlisted", "outside_record"] {
            assert!(
                !content.contains(word),
                "{} holds {word}: {content}",
                path.display()
            );
        }
    }
    assert!(
        kept_attribute,
        "the attribute is kept as the provider sent it"
    );

    drop(ledger);
    let reopened = open(&dir).expect("opened again");
    let second = reopened.read_calls(&Scope::All).expect("calls");
    assert_eq!(first, second);
}

#[test]
fn the_range_does_not_change_the_kind_of_a_call() {
    let dir = fresh_dir("range");
    let ledger = open(&dir).expect("opened");
    ledger
        .receive_events(&body(vec![
            event(1, SESSION, Some("compact")),
            event(2, OTHER_SESSION, None),
        ]))
        .expect("received");

    let whole = ledger.read_calls(&Scope::All).expect("calls");
    let in_range = ledger
        .read_calls(&Scope::Session(session(SESSION)))
        .expect("calls");
    assert_eq!(in_range.calls().len(), 1);
    assert_eq!(call_of(&in_range, 1), call_of(&whole, 1));
    assert_eq!(in_range.kind_sources(), whole.kind_sources());
}

#[test]
fn calls_without_the_kinds_is_the_calls_of_read_calls() {
    let dir = fresh_dir("calls");
    let ledger = open(&dir).expect("opened");
    ledger
        .receive_events(&body(vec![event(1, SESSION, Some("compact"))]))
        .expect("received");
    let read = ledger.read_calls(&Scope::All).expect("calls");
    let calls = ledger.calls(&Scope::All).expect("calls");
    assert_eq!(read.calls(), &calls);
}

#[test]
fn a_ledger_of_calls_outside_the_record_only_agrees_whatever_the_range() {
    let dir = fresh_dir("outside-only");
    let ledger = open(&dir).expect("opened");
    ledger
        .receive_events(&body(vec![
            event(1, SESSION, Some("compact")),
            event(2, OTHER_SESSION, Some("agent_summary")),
        ]))
        .expect("received");
    for scope in [
        Scope::All,
        Scope::Session(session(SESSION)),
        Scope::Session(session(OTHER_SESSION)),
    ] {
        let read = ledger.read_calls(&scope).expect("calls");
        let reconciliation = Reconciliation::of(read.calls());
        assert_eq!(reconciliation.verdict(), Verdict::Agree, "{scope:?}");
        assert_eq!(reconciliation.comparable(), 0, "{scope:?}");
        assert_eq!(reconciliation.comparable_agreement(), None, "{scope:?}");
        assert_eq!(
            reconciliation.standings().get(Standing::OutsideRecord),
            reconciliation.calls(),
            "{scope:?}"
        );
    }
}
