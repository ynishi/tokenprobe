//! The ledger over a real directory: what is written, what is read back, and
//! what happens when facts arrive twice, differ, arrive at once or are damaged.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Barrier;

use serde_json::Value;
use sha2::{Digest, Sha256};

use tokenprobe_core::app::calls::ReadError;
use tokenprobe_core::app::ports::{AdapterId, DifferingLog, Envelope, Scope, StoreError};
use tokenprobe_core::domain::attributes::Attributes;
use tokenprobe_core::domain::call::{FindingKind, Presence};
use tokenprobe_core::domain::cost::{Currency, Decimal, ReportedCost};
use tokenprobe_core::domain::ids::{
    MessageId, ModelId, ObservationId, PromptId, RequestId, SessionId,
};
use tokenprobe_core::domain::measured::{AbsentReason, Measured};
use tokenprobe_core::domain::nonempty::NonEmpty;
use tokenprobe_core::domain::observation::{Fact, FactField, Observation, ObservationKey, RunRef};
use tokenprobe_core::domain::time::Timestamp;
use tokenprobe_core::domain::tokens::{CacheWriteSplit, TokenCounts};
use tokenprobe_core::infra::fact_store::files::FileLedger;
use tokenprobe_core::infra::ledger::{Ledger, open};
use uuid::Uuid;

/// A fresh, empty directory for the test `name`.
fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("ledger_files")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory is removed");
    }
    fs::create_dir_all(&dir).expect("the directory is created");
    dir
}

fn adapter() -> AdapterId {
    AdapterId::new("test-adapter", "1").expect("valid adapter")
}

fn event_key(request: &str) -> ObservationKey {
    ObservationKey::Event(RequestId::try_from(request).expect("valid request id"))
}

fn transcript_key(message: &str, request: &str) -> ObservationKey {
    ObservationKey::Transcript(
        MessageId::try_from(message).expect("valid message id"),
        RequestId::try_from(request).expect("valid request id"),
    )
}

/// A fact under `key`, in `session`, with `input` input tokens.
fn fact(key: ObservationKey, session: &str, input: u64) -> Fact {
    Fact::new(
        key,
        SessionId::try_from(session).expect("valid session id"),
        RunRef::Main,
        Measured::Present(PromptId::try_from("p1").expect("valid prompt id")),
        ModelId::try_from("m1").expect("valid model id"),
        Measured::Present(Timestamp::from_unix_nanos(1_000)),
        TokenCounts::new(input, 5, 3, 2),
        Measured::Present(CacheWriteSplit::new(1, 1)),
        Measured::Absent(AbsentReason::NotCarried),
        Attributes::new(Vec::new()).expect("no attributes"),
    )
}

/// Every file under `dir`, at any depth, in path order.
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

fn json_of(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).expect("the file is readable"))
        .expect("the file is JSON")
}

fn hex_sha256(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn the_only<T>(mut items: Vec<T>) -> T {
    assert_eq!(items.len(), 1, "exactly one expected");
    items.remove(0)
}

#[test]
fn a_fact_is_a_file_named_from_the_digest_of_its_key() {
    let dir = fresh_dir("layout");
    let ledger = open(&dir).expect("opened");
    let key = transcript_key("m1", "r1");
    ledger
        .ingest(&adapter(), [fact(key.clone(), "s1", 10)])
        .expect("ingested");

    let digest = hex_sha256(&key.canonical());
    let expected = dir
        .join("facts")
        .join("v1")
        .join("transcript")
        .join(&digest[..2])
        .join(format!("{digest}.json"));
    assert_eq!(files_under(&dir.join("facts")), vec![expected.clone()]);

    let stored = json_of(&expected);
    assert_eq!(stored["v"], 1);
    assert_eq!(stored["adapter"]["name"], "test-adapter");
    assert_eq!(stored["adapter"]["version"], "1");
    assert_eq!(stored["fact"]["key"]["path"], "transcript");
    assert_eq!(stored["fact"]["key"]["message_id"], "m1");
    assert_eq!(stored["fact"]["key"]["request_id"], "r1");
    assert_eq!(stored["fact"]["tokens"]["input"], 10);
}

#[test]
fn the_same_fact_ingested_twice_is_kept_once() {
    let dir = fresh_dir("same_twice");
    let ledger = open(&dir).expect("opened");
    let fact = fact(event_key("r1"), "s1", 10);

    let first = ledger
        .ingest(&adapter(), [fact.clone()])
        .expect("first ingest");
    let second = ledger.ingest(&adapter(), [fact]).expect("second ingest");

    assert_eq!(
        (first.created(), first.same(), first.differing()),
        (1, 0, 0)
    );
    assert_eq!(
        (second.created(), second.same(), second.differing()),
        (0, 1, 0)
    );
    assert_eq!(files_under(&dir.join("facts")).len(), 1);
    assert!(files_under(&dir.join("differing")).is_empty());
}

#[test]
fn a_different_fact_for_the_same_key_is_kept_apart_and_the_first_one_counts() {
    let dir = fresh_dir("differing");
    let ledger = open(&dir).expect("opened");
    ledger
        .ingest(&adapter(), [fact(event_key("r1"), "s1", 10)])
        .expect("first ingest");
    let fact_file = the_only(files_under(&dir.join("facts")));
    let bytes_before = fs::read(&fact_file).expect("readable");

    let report = ledger
        .ingest(&adapter(), [fact(event_key("r1"), "s1", 99)])
        .expect("second ingest");
    assert_eq!(
        (report.created(), report.same(), report.differing()),
        (0, 0, 1)
    );

    // The stored fact is untouched.
    assert_eq!(fs::read(&fact_file).expect("readable"), bytes_before);
    assert_eq!(files_under(&dir.join("facts")), vec![fact_file.clone()]);

    // One record holds the received fact whole, the stored id and the field.
    let record_file = the_only(files_under(&dir.join("differing")));
    let stored = json_of(&fact_file);
    let record = json_of(&record_file);
    assert_eq!(record["stored_id"], stored["id"]);
    assert_eq!(record["differing_fields"], serde_json::json!(["tokens"]));
    assert_eq!(record["fact"]["tokens"]["input"], 99);
    let mut received_fact = record["fact"].clone();
    received_fact["tokens"]["input"] = serde_json::json!(10);
    assert_eq!(
        received_fact, stored["fact"],
        "apart from the differing field the record is the received fact whole"
    );
    assert_ne!(record["id"], stored["id"]);
    assert_eq!(
        record["adapter"],
        serde_json::json!({"name": "test-adapter", "version": "1"})
    );
    let record_time = record["received_at"].as_i64().expect("a time");
    let stored_time = stored["received_at"].as_i64().expect("a time");
    assert!(stored_time > 0);
    assert!(record_time >= stored_time, "received after the stored one");
    assert_eq!(
        record_file.file_name().and_then(|name| name.to_str()),
        Some(format!("{}.json", record["id"].as_str().expect("an id")).as_str())
    );

    // The call is marked and keeps the first observation's values.
    let calls = ledger.calls(&Scope::All).expect("calls");
    let call = the_only(calls.iter().collect());
    assert!(call.findings().has(FindingKind::DifferingReceived));
    assert_eq!(
        call.tokens(),
        &Measured::Present(TokenCounts::new(10, 5, 3, 2))
    );
}

#[test]
fn a_call_without_a_differing_observation_has_no_mark() {
    let dir = fresh_dir("no_mark");
    let ledger = open(&dir).expect("opened");
    ledger
        .ingest(&adapter(), [fact(event_key("r1"), "s1", 10)])
        .expect("ingested");
    let calls = ledger.calls(&Scope::All).expect("calls");
    let call = the_only(calls.iter().collect());
    assert!(!call.findings().has(FindingKind::DifferingReceived));
}

#[test]
fn the_same_differing_fact_twice_is_two_records_and_one_difference_in_the_call() {
    let dir = fresh_dir("differing_twice");
    let ledger = open(&dir).expect("opened");
    ledger
        .ingest(&adapter(), [fact(event_key("r1"), "s1", 10)])
        .expect("first ingest");
    let differing = fact(event_key("r1"), "s1", 99);
    let once = {
        let report = ledger
            .ingest(&adapter(), [differing.clone()])
            .expect("ingest");
        assert_eq!(report.differing(), 1);
        ledger.calls(&Scope::All).expect("calls")
    };
    let report = ledger
        .ingest(&adapter(), [differing.clone()])
        .expect("ingest");
    assert_eq!(report.differing(), 1);

    assert_eq!(files_under(&dir.join("differing")).len(), 2);
    let log = FileLedger::open(&dir).expect("opened as a log");
    let received = log.received().expect("received");
    assert_eq!(received.len(), 2, "each record is returned whole");
    assert!(received.iter().all(|observation| {
        observation.key() == &event_key("r1") && observation.fact() == &differing
    }));
    assert_ne!(received[0].id(), received[1].id());
    // Receiving the same claim again changes nothing in what the call says.
    assert_eq!(ledger.calls(&Scope::All).expect("calls"), once);
}

#[test]
fn a_differing_record_is_read_back_as_the_observation_it_holds_from_its_file() {
    // The bytes of a version 1 record of a differing observation are fixed in
    // `tests/golden/differing-v1.json`; put under the names the layout gives,
    // they are read back whole, whatever the writer writes today.
    const GOLDEN: &str = include_str!("golden/differing-v1.json");
    let dir = fresh_dir("differing_golden");
    let _ledger = open(&dir).expect("opened");
    let key = transcript_key("msg_01", "req_01");
    let target = dir
        .join("differing")
        .join("v1")
        .join("transcript")
        .join(hex_sha256(&key.canonical()))
        .join("018f0000-0000-7000-8000-000000000003.json");
    fs::create_dir_all(target.parent().expect("a directory")).expect("created");
    fs::write(&target, GOLDEN).expect("placed");

    let log = FileLedger::open(&dir).expect("opened as a log");
    let received = the_only(log.received().expect("received"));
    assert_eq!(received.key(), &key);
    assert_eq!(
        received.id().as_uuid().to_string(),
        "018f0000-0000-7000-8000-000000000003"
    );
    let fact = received.fact();
    assert_eq!(fact.session().as_str(), "sess_02");
    assert_eq!(
        fact.prompt(),
        &Measured::Present(PromptId::try_from("prompt_02").expect("valid prompt id"))
    );
    assert_eq!(fact.model().as_str(), "claude-sonnet");
    assert_eq!(fact.tokens(), &TokenCounts::new(10, 20, 30, 7));
    assert_eq!(
        fact.cache_write_split(),
        &Measured::Present(CacheWriteSplit::new(3, 4))
    );
}

#[test]
fn received_are_every_observation_with_a_record_whatever_the_session() {
    let dir = fresh_dir("keys_every");
    let ledger = open(&dir).expect("opened");
    ledger
        .ingest(
            &adapter(),
            [
                fact(event_key("r1"), "s1", 10),
                fact(event_key("r2"), "s2", 10),
            ],
        )
        .expect("ingested");
    ledger
        .ingest(
            &adapter(),
            [
                fact(event_key("r1"), "s1", 99),
                fact(event_key("r2"), "s2", 99),
            ],
        )
        .expect("ingested again");

    let log = FileLedger::open(&dir).expect("opened as a log");
    let mut keys: Vec<ObservationKey> = log
        .received()
        .expect("received")
        .iter()
        .map(|observation| observation.key().clone())
        .collect();
    keys.sort();
    assert_eq!(keys, vec![event_key("r1"), event_key("r2")]);
}

#[test]
fn a_fact_that_differs_only_in_its_session_marks_the_call_in_the_stored_session() {
    let dir = fresh_dir("differs_in_session");
    let ledger = open(&dir).expect("opened");
    ledger
        .ingest(&adapter(), [fact(event_key("r1"), "s1", 10)])
        .expect("first ingest");
    let report = ledger
        .ingest(&adapter(), [fact(event_key("r1"), "s2", 10)])
        .expect("second ingest");
    assert_eq!(report.differing(), 1);

    let stored_session = SessionId::try_from("s1").expect("valid session id");
    let calls = ledger
        .calls(&Scope::Session(stored_session))
        .expect("calls");
    let call = the_only(calls.iter().collect());
    assert!(call.findings().has(FindingKind::DifferingReceived));

    let other_session = SessionId::try_from("s2").expect("valid session id");
    let none = ledger.calls(&Scope::Session(other_session)).expect("calls");
    assert!(none.is_empty());
}

/// A ledger with one fact and two differing records of its key; the paths of
/// the fact file and of the two records, in name order.
fn ledger_with_two_records(name: &str) -> (PathBuf, Ledger, PathBuf, Vec<PathBuf>) {
    let dir = fresh_dir(name);
    let ledger = open(&dir).expect("opened");
    ledger
        .ingest(&adapter(), [fact(event_key("r1"), "s1", 10)])
        .expect("first ingest");
    ledger
        .ingest(&adapter(), [fact(event_key("r1"), "s1", 99)])
        .expect("second ingest");
    ledger
        .ingest(&adapter(), [fact(event_key("r1"), "s1", 98)])
        .expect("third ingest");
    let fact_file = the_only(files_under(&dir.join("facts")));
    let records = files_under(&dir.join("differing"));
    assert_eq!(records.len(), 2);
    (dir, ledger, fact_file, records)
}

#[test]
fn a_damaged_second_record_of_a_key_is_reported_by_received_and_by_calls() {
    let (dir, ledger, _, records) = ledger_with_two_records("damaged_second_record");
    let damaged = records[1].clone();
    fs::write(&damaged, b"{\"v\":1").expect("damaged");

    let log = FileLedger::open(&dir).expect("opened as a log");
    match log.received() {
        Err(StoreError::Unreadable { location, .. }) => {
            assert_eq!(location, damaged.display().to_string());
        }
        other => panic!("expected an unreadable record, got {other:?}"),
    }
    match ledger.calls(&Scope::All) {
        Err(ReadError::Store(StoreError::Unreadable { location, .. })) => {
            assert_eq!(location, damaged.display().to_string());
        }
        other => panic!("expected an unreadable record, got {other:?}"),
    }
}

#[test]
fn a_record_under_the_wrong_digest_directory_is_reported() {
    let (dir, ledger, _, records) = ledger_with_two_records("record_wrong_digest");
    let wrong_dir = dir
        .join("differing")
        .join("v1")
        .join("event")
        .join("0".repeat(64));
    fs::create_dir_all(&wrong_dir).expect("created");
    let moved = wrong_dir.join(records[0].file_name().expect("a name"));
    fs::rename(&records[0], &moved).expect("moved");

    match ledger.calls(&Scope::All) {
        Err(ReadError::Store(StoreError::Unreadable { location, .. })) => {
            assert_eq!(location, moved.display().to_string());
        }
        other => panic!("expected an unreadable record, got {other:?}"),
    }
}

#[test]
fn a_record_under_the_wrong_file_name_is_reported() {
    let (dir, _, _, records) = ledger_with_two_records("record_wrong_name");
    let renamed = records[0].with_file_name("00000000-0000-0000-0000-0000000000ff.json");
    fs::rename(&records[0], &renamed).expect("renamed");

    let log = FileLedger::open(&dir).expect("opened as a log");
    assert!(matches!(
        log.received(),
        Err(StoreError::Unreadable { location, .. }) if location == renamed.display().to_string()
    ));
}

#[test]
fn recording_the_same_received_observation_twice_keeps_one_record() {
    let dir = fresh_dir("record_twice");
    let log = FileLedger::open(&dir).expect("opened as a log");
    let received = Observation::new(
        ObservationId::from_uuid(Uuid::from_u128(5)),
        fact(event_key("r1"), "s1", 99),
    );
    let envelope = Envelope::new(Timestamp::from_unix_nanos(7), adapter());
    let stored = ObservationId::from_uuid(Uuid::from_u128(4));
    let fields = NonEmpty::new(vec![FactField::Tokens]).expect("one field");

    log.record(&received, &envelope, stored, &fields)
        .expect("recorded");
    log.record(&received, &envelope, stored, &fields)
        .expect("recorded again");

    assert_eq!(files_under(&dir.join("differing")).len(), 1);
    assert_eq!(log.received().expect("received").len(), 1);
}

#[test]
fn recording_the_same_received_observation_at_once_keeps_one_record_and_fails_for_none() {
    const WRITERS: usize = 8;
    let dir = fresh_dir("record_at_once");
    let log = FileLedger::open(&dir).expect("opened as a log");
    let received = Observation::new(
        ObservationId::from_uuid(Uuid::from_u128(5)),
        fact(event_key("r1"), "s1", 99),
    );
    let envelope = Envelope::new(Timestamp::from_unix_nanos(7), adapter());
    let stored = ObservationId::from_uuid(Uuid::from_u128(4));
    let fields = NonEmpty::new(vec![FactField::Tokens]).expect("one field");
    let barrier = Barrier::new(WRITERS);

    let results: Vec<_> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..WRITERS)
            .map(|_| {
                scope.spawn(|| {
                    barrier.wait();
                    log.record(&received, &envelope, stored, &fields)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().expect("the thread did not panic"))
            .collect()
    });

    for result in results {
        result.expect("recorded");
    }
    assert_eq!(files_under(&dir.join("differing")).len(), 1);
    assert_eq!(log.received().expect("received").len(), 1);
}

#[test]
fn a_symlink_named_like_a_fact_file_is_reported() {
    #[cfg(unix)]
    {
        let dir = fresh_dir("symlink");
        let ledger = open(&dir).expect("opened");
        ledger
            .ingest(&adapter(), [fact(event_key("r1"), "s1", 10)])
            .expect("ingested");
        let fact_file = the_only(files_under(&dir.join("facts")));
        let link = fact_file.with_file_name(format!("{}.json", "0".repeat(64)));
        std::os::unix::fs::symlink(&fact_file, &link).expect("linked");

        match ledger.calls(&Scope::All) {
            Err(ReadError::Store(StoreError::Unreadable { location, reason })) => {
                assert_eq!(location, link.display().to_string());
                assert_eq!(reason, "not a file of the ledger");
            }
            other => panic!("expected an unreadable entry, got {other:?}"),
        }
    }
}

#[test]
fn a_stray_file_in_the_ledger_is_reported() {
    let dir = fresh_dir("stray_file");
    let ledger = open(&dir).expect("opened");
    ledger
        .ingest(&adapter(), [fact(event_key("r1"), "s1", 10)])
        .expect("ingested");
    let fact_file = the_only(files_under(&dir.join("facts")));
    let stray = fact_file.with_file_name("notes.txt");
    fs::write(&stray, b"hello").expect("written");

    match ledger.calls(&Scope::All) {
        Err(ReadError::Store(StoreError::Unreadable { location, reason })) => {
            assert_eq!(location, stray.display().to_string());
            assert_eq!(reason, "not a file of the ledger");
        }
        other => panic!("expected an unreadable entry, got {other:?}"),
    }
}

#[test]
fn a_stray_file_at_a_directory_level_is_reported() {
    let dir = fresh_dir("stray_at_directory_level");
    let ledger = open(&dir).expect("opened");
    let stray = dir.join("facts").join("v1").join("event").join("notes.txt");
    fs::write(&stray, b"hello").expect("written");

    assert!(matches!(
        ledger.calls(&Scope::All),
        Err(ReadError::Store(StoreError::Unreadable { location, .. }))
            if location == stray.display().to_string()
    ));
}

#[test]
fn facts_ingested_at_once_through_one_ledger_are_created_exactly_once() {
    const THREADS: usize = 8;
    let dir = fresh_dir("at_once");
    let ledger = open(&dir).expect("opened");
    let fact = fact(event_key("r1"), "s1", 10);
    let barrier = Barrier::new(THREADS);
    let (ledger, fact, barrier) = (&ledger, &fact, &barrier);

    let reports: Vec<_> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..THREADS)
            .map(|_| {
                scope.spawn(move || {
                    barrier.wait();
                    ledger.ingest(&adapter(), [fact.clone()])
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| {
                handle
                    .join()
                    .expect("the thread did not panic")
                    .expect("ingested")
            })
            .collect()
    });

    let created: u64 = reports.iter().map(|report| report.created()).sum();
    let same: u64 = reports.iter().map(|report| report.same()).sum();
    let differing: u64 = reports.iter().map(|report| report.differing()).sum();
    assert_eq!((created, same, differing), (1, 7, 0));
    assert_eq!(files_under(&dir.join("facts")).len(), 1);
    assert!(files_under(&dir.join("differing")).is_empty());
}

#[test]
fn the_event_and_the_transcript_of_one_request_are_one_call_present_on_both_paths() {
    let dir = fresh_dir("both_paths");
    let ledger = open(&dir).expect("opened");
    ledger
        .ingest(
            &adapter(),
            [
                fact(event_key("r1"), "s1", 10),
                fact(transcript_key("m1", "r1"), "s1", 10),
                fact(event_key("r2"), "s2", 20),
            ],
        )
        .expect("ingested");

    let calls = ledger.calls(&Scope::All).expect("calls");
    assert_eq!(calls.len(), 2);
    let first = calls.iter().next().expect("a call");
    assert_eq!(first.request_id().as_str(), "r1");
    assert_eq!(first.presence(), Presence::Both);

    let session = SessionId::try_from("s1").expect("valid session id");
    let of_session = ledger.calls(&Scope::Session(session)).expect("calls");
    let call = the_only(of_session.iter().collect());
    assert_eq!(call.request_id().as_str(), "r1");
    assert_eq!(call.presence(), Presence::Both);
}

#[test]
fn the_values_of_a_fact_survive_the_files() {
    let dir = fresh_dir("values");
    let ledger = open(&dir).expect("opened");
    let cost = ReportedCost::new(
        Currency::Usd,
        "0.0421".parse::<Decimal>().expect("valid decimal"),
    );
    let with_cost = Fact::new(
        event_key("r1"),
        SessionId::try_from("s1").expect("valid"),
        RunRef::Main,
        Measured::Absent(AbsentReason::NotCarried),
        ModelId::try_from("m1").expect("valid"),
        Measured::Absent(AbsentReason::AmbiguousTranscript),
        TokenCounts::new(1, 2, 3, 4),
        Measured::Present(CacheWriteSplit::new(0, 4)),
        Measured::Present(cost.clone()),
        Attributes::new(Vec::new()).expect("no attributes"),
    );
    ledger.ingest(&adapter(), [with_cost]).expect("ingested");

    let calls = ledger.calls(&Scope::All).expect("calls");
    let call = the_only(calls.iter().collect());
    assert_eq!(call.reported_cost(), &Measured::Present(cost));
    assert_eq!(
        call.tokens(),
        &Measured::Present(TokenCounts::new(1, 2, 3, 4))
    );
    assert_eq!(
        call.cache_write_split(),
        &Measured::Present(CacheWriteSplit::new(0, 4))
    );
    assert_eq!(call.prompt(), &Measured::Absent(AbsentReason::NotCarried));
}

#[test]
fn a_fact_file_cut_in_half_is_reported_with_its_name() {
    let dir = fresh_dir("truncated");
    let ledger = open(&dir).expect("opened");
    ledger
        .ingest(&adapter(), [fact(event_key("r1"), "s1", 10)])
        .expect("ingested");
    let fact_file = the_only(files_under(&dir.join("facts")));
    let bytes = fs::read(&fact_file).expect("readable");
    fs::write(&fact_file, &bytes[..bytes.len() / 2]).expect("truncated");

    match ledger.calls(&Scope::All) {
        Err(ReadError::Store(StoreError::Unreadable { location, .. })) => {
            assert_eq!(location, fact_file.display().to_string());
        }
        other => panic!("expected an unreadable file, got {other:?}"),
    }
}

#[test]
fn a_damaged_file_is_not_skipped_when_a_fact_is_received_again() {
    let dir = fresh_dir("truncated_on_put");
    let ledger = open(&dir).expect("opened");
    let fact = fact(event_key("r1"), "s1", 10);
    ledger.ingest(&adapter(), [fact.clone()]).expect("ingested");
    let fact_file = the_only(files_under(&dir.join("facts")));
    fs::write(&fact_file, b"{\"v\":1").expect("truncated");

    let result = ledger.ingest(&adapter(), [fact]);
    assert!(matches!(
        result,
        Err(tokenprobe_core::app::ingest::IngestError::Store(
            StoreError::Unreadable { .. }
        ))
    ));
}

#[test]
fn a_file_under_the_wrong_name_is_reported() {
    let dir = fresh_dir("wrong_name");
    let ledger = open(&dir).expect("opened");
    ledger
        .ingest(&adapter(), [fact(event_key("r1"), "s1", 10)])
        .expect("ingested");
    let fact_file = the_only(files_under(&dir.join("facts")));
    let renamed = fact_file.with_file_name(format!("{}.json", "0".repeat(64)));
    fs::rename(&fact_file, &renamed).expect("renamed");

    assert!(matches!(
        ledger.calls(&Scope::All),
        Err(ReadError::Store(StoreError::Unreadable { .. }))
    ));
}

#[test]
fn opening_leaves_the_temporary_files_of_an_interrupted_write_unread_and_in_the_way_of_nothing() {
    let dir = fresh_dir("stale_temporaries");
    let ledger = open(&dir).expect("opened");
    ledger
        .ingest(&adapter(), [fact(event_key("r1"), "s1", 10)])
        .expect("ingested");
    ledger
        .ingest(&adapter(), [fact(event_key("r1"), "s1", 99)])
        .expect("ingested a differing one");
    let fact_file = the_only(files_under(&dir.join("facts")));
    let fact_dir = fact_file.parent().expect("a directory").to_path_buf();
    let record_file = the_only(files_under(&dir.join("differing")));
    let record_dir = record_file.parent().expect("a directory").to_path_buf();
    let stale_fact = fact_dir.join(".tmp-00000000-0000-0000-0000-000000000001");
    let stale_record = record_dir.join(".tmp-00000000-0000-0000-0000-000000000002");
    fs::write(&stale_fact, b"{\"v\":").expect("written");
    fs::write(&stale_record, b"{\"v\":").expect("written");

    let reopened = open(&dir).expect("reopened");

    // Opening removes nothing: the files of the interrupted writes stay, and the
    // files of the ledger with them.
    assert!(stale_fact.exists());
    assert!(stale_record.exists());
    assert!(fact_file.exists());
    assert!(record_file.exists());
    // They are not read.
    assert_eq!(reopened.calls(&Scope::All).expect("calls").len(), 1);
    // A later write goes through: a fact of another key, and a differing
    // observation of the key the temporary file is in the directory of.
    let report = reopened
        .ingest(&adapter(), [fact(event_key("r2"), "s1", 10)])
        .expect("ingested after the open");
    assert_eq!(report.created(), 1);
    let report = reopened
        .ingest(&adapter(), [fact(event_key("r1"), "s1", 98)])
        .expect("a differing one ingested after the open");
    assert_eq!(report.differing(), 1);
    assert!(stale_fact.exists());
    assert!(stale_record.exists());
    assert_eq!(reopened.calls(&Scope::All).expect("calls").len(), 2);
}

#[test]
fn a_temporary_file_is_not_read_as_a_fact() {
    let dir = fresh_dir("temporary_not_read");
    let ledger = open(&dir).expect("opened");
    ledger
        .ingest(&adapter(), [fact(event_key("r1"), "s1", 10)])
        .expect("ingested");
    let fact_file = the_only(files_under(&dir.join("facts")));
    let in_flight = fact_file
        .parent()
        .expect("a directory")
        .join(".tmp-00000000-0000-0000-0000-000000000003");
    fs::write(&in_flight, b"{\"v\":").expect("written");

    assert_eq!(ledger.calls(&Scope::All).expect("calls").len(), 1);
}

#[test]
fn reopening_the_directory_gives_the_same_calls() {
    let dir = fresh_dir("reopen");
    let before = {
        let ledger: Ledger = open(&dir).expect("opened");
        ledger
            .ingest(
                &adapter(),
                [
                    fact(event_key("r1"), "s1", 10),
                    fact(transcript_key("m1", "r1"), "s1", 10),
                    fact(event_key("r2"), "s2", 20),
                    fact(event_key("r2"), "s2", 21),
                ],
            )
            .expect("ingested");
        ledger.calls(&Scope::All).expect("calls")
    };

    let reopened = open(&dir).expect("reopened");
    let after = reopened.calls(&Scope::All).expect("calls");
    assert_eq!(after.len(), 2);
    assert_eq!(after, before);
}

#[test]
fn an_empty_ledger_has_no_calls() {
    let dir = fresh_dir("empty");
    let ledger = open(&dir).expect("opened");
    assert!(ledger.calls(&Scope::All).expect("calls").is_empty());
}
