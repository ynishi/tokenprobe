//! A forked session in one ledger: the record of the new session holds the line
//! of a response made before the fork, under the fork's session and another
//! prompt, and the call stays one, whatever order the records were imported in
//! and whatever range is asked for (ADR-56, ADR-57).
//!
//! The records and the event are made here, in the test, from invented ids and
//! numbers: two session records that hold a response of one message id and one
//! request id, and an event that names the original session.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use tokenprobe_core::app::ports::Scope;
use tokenprobe_core::domain::call::{
    CallField, Calls, Finding, FindingKind, ObservedBy, SameResponse, Standing, Verdict,
};
use tokenprobe_core::domain::ids::SessionId;
use tokenprobe_core::domain::nonempty::NonEmpty;
use tokenprobe_core::domain::price::Pricing;
use tokenprobe_core::domain::reconcile::Reconciliation;
use tokenprobe_core::domain::tokens::TokenCounts;
use tokenprobe_core::domain::totals::Totals;
use tokenprobe_core::infra::ledger::{Ledger, open};

const ORIGINAL: &str = "f5000000-0000-4000-8000-000000000001";
const FORK: &str = "f5000000-0000-4000-8000-000000000002";
const SECOND_FORK: &str = "f5000000-0000-4000-8000-000000000003";
const REQUEST: &str = "req_ff0100000000000000000001";
const MESSAGE: &str = "msg_ff0100000000000000000001";

/// A fresh, empty directory for the test `name`.
fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("forked_session")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory is removed");
    }
    fs::create_dir_all(&dir).expect("the directory is created");
    dir
}

fn session(text: &str) -> SessionId {
    SessionId::try_from(text).expect("valid session id")
}

/// The record of `session`: a line of a user's prompt `prompt`, and the line of
/// the response, the same in every session that holds it but for the session.
fn record_text(session: &str, prompt: &str) -> String {
    let user = json!({
        "type": "user",
        "uuid": format!("{session}-u"),
        "parentUuid": null,
        "promptId": prompt,
        "sessionId": session,
        "timestamp": "2026-12-02T06:00:00.000Z",
        "message": {"role": "user", "content": "placeholder"},
    });
    let response = json!({
        "type": "assistant",
        "uuid": format!("{session}-a"),
        "parentUuid": format!("{session}-u"),
        "timestamp": "2026-12-02T06:00:01.000Z",
        "sessionId": session,
        "requestId": REQUEST,
        "message": {
            "id": MESSAGE,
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
    format!("{user}\n{response}\n")
}

/// Writes the record of `session` under `records` and returns its path.
fn write_record(records: &Path, session: &str, prompt: &str) -> PathBuf {
    fs::create_dir_all(records).expect("the directory is created");
    let path = records.join(format!("{session}.jsonl"));
    fs::write(&path, record_text(session, prompt)).expect("written");
    path
}

/// A delivery of one event of the response, made in the original session.
fn event_body() -> Vec<u8> {
    let text = |key: &str, value: &str| json!({"key": key, "value": {"stringValue": value}});
    let int = |key: &str, value: i64| json!({"key": key, "value": {"intValue": value}});
    let record = json!({
        "timeUnixNano": "1796184001000000000",
        "attributes": [
            text("event.name", "api_request"),
            text("session.id", ORIGINAL),
            text("request_id", REQUEST),
            text("prompt.id", "f5000000-0000-4000-8000-0000000000b1"),
            text("model", "model-a"),
            int("input_tokens", 10),
            int("output_tokens", 20),
            int("cache_read_tokens", 30),
            int("cache_creation_tokens", 40),
        ],
    });
    let body: Value = json!({"resourceLogs": [{
        "resource": {"attributes": [text("service.version", "0.0.0-test")]},
        "scopeLogs": [{"logRecords": [record]}],
    }]});
    serde_json::to_vec(&body).expect("serialised")
}

/// The paths of the records the tests import (the original, a fork and a second
/// fork), made once in a directory.
struct Records {
    original: PathBuf,
    fork: PathBuf,
    second_fork: PathBuf,
}

fn records_in(dir: &Path) -> Records {
    let records = dir.join("records");
    Records {
        original: write_record(&records, ORIGINAL, "f5000000-0000-4000-8000-0000000000b1"),
        fork: write_record(&records, FORK, "f5000000-0000-4000-8000-0000000000b2"),
        second_fork: write_record(
            &records,
            SECOND_FORK,
            "f5000000-0000-4000-8000-0000000000b3",
        ),
    }
}

/// A ledger in `dir`, with the records `imports` imported in that order, once
/// each, and the event received when `with_event` is true.
fn ledger_of(dir: &Path, imports: &[&PathBuf], with_event: bool) -> Ledger {
    let ledger = open(&dir.join("ledger")).expect("opened");
    for path in imports {
        let report = ledger.import_transcripts(path).expect("imported");
        assert_eq!(report.unreadable(), 0);
    }
    if with_event {
        let received = ledger.receive_events(&event_body()).expect("received");
        assert_eq!(received.unreadable(), 0);
        assert_eq!(received.ingest().created(), 1);
    }
    ledger
}

fn calls_in(ledger: &Ledger, scope: &Scope) -> Calls {
    ledger.calls(scope).expect("calls")
}

fn sessions(texts: &[&str]) -> NonEmpty<SessionId> {
    NonEmpty::new(texts.iter().map(|text| session(text)).collect()).expect("one session")
}

fn findings_of(calls: &Calls) -> Vec<Finding> {
    let call = calls.iter().next().expect("one call");
    call.findings().iter().cloned().collect()
}

#[test]
fn a_fork_is_one_agreeing_call_whether_its_record_is_imported_before_or_after_the_original() {
    let dir = fresh_dir("either_order");
    let records = records_in(&dir);
    let original_first = ledger_of(&dir.join("a"), &[&records.original, &records.fork], true);
    let fork_first = ledger_of(&dir.join("b"), &[&records.fork, &records.original], true);

    // Over the whole ledger, and in the range of each session, the same.
    for scope in [
        Scope::All,
        Scope::Session(session(ORIGINAL)),
        Scope::Session(session(FORK)),
    ] {
        assert_eq!(
            calls_in(&original_first, &scope),
            calls_in(&fork_first, &scope),
            "{scope:?}"
        );
    }

    for (name, ledger) in [
        ("original first", &original_first),
        ("fork first", &fork_first),
    ] {
        let whole = calls_in(ledger, &Scope::All);
        assert_eq!(whole.len(), 1, "{name}");
        let call = whole.iter().next().expect("one call");
        assert_eq!(call.observed_by(), ObservedBy::Both, "{name}");
        assert_eq!(call.standing(), Standing::AgreesMarked, "{name}");
        assert_eq!(call.session(), &session(ORIGINAL), "{name}");
        assert_eq!(
            findings_of(&whole),
            vec![Finding::Copied(SameResponse::CopiedInto(sessions(&[FORK])))],
            "{name}"
        );
        let reconciliation = Reconciliation::of(&whole);
        assert_eq!(reconciliation.verdict(), Verdict::Agree, "{name}");
        assert_eq!(
            reconciliation.standings().get(Standing::AgreesMarked),
            1,
            "{name}"
        );
        assert_eq!(
            reconciliation.findings().get(FindingKind::Copied),
            1,
            "{name}"
        );
        assert_eq!(
            reconciliation
                .findings()
                .get(FindingKind::DifferingReceived),
            0
        );

        // The range of the session it came from holds the call; the fork's does
        // not, since the call is the event's session's.
        let original_range = calls_in(ledger, &Scope::Session(session(ORIGINAL)));
        assert_eq!(original_range, whole, "{name}");
        assert_eq!(
            Reconciliation::of(&original_range)
                .standings()
                .get(Standing::MissingFromRecord),
            0,
            "{name}: the call is not missing from the record in the original's range"
        );
        assert!(calls_in(ledger, &Scope::Session(session(FORK))).is_empty());
    }
}

#[test]
fn the_totals_count_a_copied_response_once() {
    let dir = fresh_dir("totals");
    let records = records_in(&dir);
    let alone = ledger_of(&dir.join("alone"), &[&records.original], true);
    let forked = ledger_of(
        &dir.join("forked"),
        &[&records.fork, &records.original],
        true,
    );

    let totals_of = |ledger: &Ledger| {
        let calls = calls_in(ledger, &Scope::All);
        Totals::of(&calls, &Pricing::NoTable).expect("totals")
    };
    let (alone, forked) = (totals_of(&alone), totals_of(&forked));
    assert_eq!(forked.all().totals().calls(), 1);
    assert_eq!(
        forked.all().totals().tokens().value(),
        alone.all().totals().tokens().value()
    );
    assert_eq!(
        forked.all().totals().tokens().value(),
        &TokenCounts::new(10, 20, 30, 40)
    );
    assert_eq!(forked.runs().len(), alone.runs().len());
}

#[test]
fn importing_the_same_records_again_gives_the_same_calls() {
    let dir = fresh_dir("repeated");
    let records = records_in(&dir);
    let once = ledger_of(&dir.join("once"), &[&records.fork, &records.original], true);
    let thrice = ledger_of(
        &dir.join("thrice"),
        &[
            &records.fork,
            &records.original,
            &records.fork,
            &records.original,
            &records.fork,
            &records.original,
        ],
        true,
    );
    for scope in [
        Scope::All,
        Scope::Session(session(ORIGINAL)),
        Scope::Session(session(FORK)),
    ] {
        assert_eq!(
            calls_in(&once, &scope),
            calls_in(&thrice, &scope),
            "{scope:?}"
        );
    }
}

#[test]
fn a_record_set_apart_by_a_repeated_import_is_the_same_file_and_no_new_difference() {
    let dir = fresh_dir("repeated_files");
    let records = records_in(&dir);
    // `ledger_of` keeps its ledger in the directory `ledger` of the one given.
    let root = dir.join("kept");
    let ledger = ledger_of(
        &root,
        &[
            &records.fork,
            &records.original,
            &records.original,
            &records.original,
        ],
        true,
    );
    let differing = root.join("ledger").join("differing");
    let mut records_kept = 0usize;
    let mut pending = vec![differing];
    while let Some(current) = pending.pop() {
        for entry in fs::read_dir(&current).expect("readable") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                pending.push(path);
            } else {
                records_kept += 1;
            }
        }
    }
    assert_eq!(
        records_kept, 1,
        "the record set apart is named by its digest, so importing the original again writes no new file"
    );
    let whole = calls_in(&ledger, &Scope::All);
    assert_eq!(whole.len(), 1);
    assert_eq!(
        findings_of(&whole),
        vec![Finding::Copied(SameResponse::CopiedInto(sessions(&[FORK])))]
    );
}

#[test]
fn an_event_in_a_session_that_no_record_holds_the_response_in_says_no_direction() {
    // The response is in the records of two forks and the event names the
    // original session, whose record is not in the ledger.
    let dir = fresh_dir("no_origin");
    let records = records_in(&dir);
    let forward = ledger_of(
        &dir.join("forward"),
        &[&records.fork, &records.second_fork],
        true,
    );
    let backward = ledger_of(
        &dir.join("backward"),
        &[&records.second_fork, &records.fork],
        true,
    );
    for scope in [Scope::All, Scope::Session(session(ORIGINAL))] {
        let calls = calls_in(&forward, &scope);
        assert_eq!(calls, calls_in(&backward, &scope), "{scope:?}");
        assert_eq!(calls.len(), 1);
        let call = calls.iter().next().expect("one call");
        assert_eq!(call.session(), &session(ORIGINAL));
        assert_eq!(call.standing(), Standing::Disagrees);
        assert_eq!(
            findings_of(&calls),
            vec![
                Finding::FieldsDiffer(NonEmpty::new(vec![CallField::Session]).expect("one")),
                Finding::Copied(SameResponse::AlsoIn(sessions(&[FORK, SECOND_FORK]))),
            ]
        );
    }
}

#[test]
fn a_copy_in_a_ledger_of_the_record_alone_says_no_direction_and_is_missing_from_the_events() {
    let dir = fresh_dir("record_only");
    let records = records_in(&dir);
    for (name, order, first) in [
        (
            "original first",
            [&records.original, &records.fork],
            ORIGINAL,
        ),
        ("fork first", [&records.fork, &records.original], FORK),
    ] {
        let ledger = ledger_of(&dir.join(name), &order, false);
        let calls = calls_in(&ledger, &Scope::All);
        assert_eq!(calls.len(), 1, "{name}");
        let call = calls.iter().next().expect("one call");
        assert_eq!(call.observed_by(), ObservedBy::TranscriptOnly, "{name}");
        assert_eq!(call.standing(), Standing::MissingFromEvents, "{name}");
        // Which session the call belongs to follows the order of the imports
        // (a limit of a ledger made of the record alone, ADR-56).
        assert_eq!(call.session(), &session(first), "{name}");
        let other = if first == ORIGINAL { FORK } else { ORIGINAL };
        assert_eq!(
            findings_of(&calls),
            vec![Finding::Copied(SameResponse::AlsoIn(sessions(&[other])))],
            "{name}"
        );
    }
}
