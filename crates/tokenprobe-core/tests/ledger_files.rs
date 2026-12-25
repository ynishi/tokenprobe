//! The ledger over a real directory: what is written, what is read back, and
//! what happens when facts arrive twice, differ, arrive at once or are damaged.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Barrier;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::Value;
use sha2::{Digest, Sha256};

use tokenprobe_core::app::calls::ReadError;
use tokenprobe_core::app::ports::chart::ChartStore;
use tokenprobe_core::app::ports::hook::{MarkStore, SightingStore};
use tokenprobe_core::app::ports::{
    AdapterId, CorrectionStore, DifferingLog, Envelope, LabelStore, PutOutcome, RecordOutcome,
    Scope, StoreError, SubmissionStore,
};
use tokenprobe_core::domain::attributes::Attributes;
use tokenprobe_core::domain::call::{FindingKind, ObservedBy};
use tokenprobe_core::domain::chart::WorkspaceId;
use tokenprobe_core::domain::cost::{Currency, Decimal, ReportedCost};
use tokenprobe_core::domain::ids::{
    MessageId, ModelId, ObservationId, PromptId, RequestId, SessionId, ToolCallId,
};
use tokenprobe_core::domain::link::sighting::CallKey;
use tokenprobe_core::domain::measured::{AbsentReason, Measured};
use tokenprobe_core::domain::nonempty::NonEmpty;
use tokenprobe_core::domain::observation::{Fact, FactField, Observation, ObservationKey, RunRef};
use tokenprobe_core::domain::prompt::{PromptRef, PromptSubmission};
use tokenprobe_core::domain::time::Timestamp;
use tokenprobe_core::domain::tokens::{CacheWriteSplit, TokenCounts};
use tokenprobe_core::infra::fact_store::files::FileLedger;
use tokenprobe_core::infra::ledger::{Ledger, open, open_reading};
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

/// The digest a differing record of `text` is named by: the SHA-256 of the bytes
/// of its `fact` member as they are in the file, which come right before
/// `stored_id`. Taken from the text, not from the writer, so the test does not
/// agree with the code by sharing it.
fn fact_digest_in(text: &str) -> String {
    let start = text.find("\"fact\":").expect("a fact member") + "\"fact\":".len();
    let end = text.find(",\"stored_id\":").expect("a stored id member");
    hex_sha256(&text[start..end])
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
    // The record is named by the digest of the fact it holds, under the digest of
    // its key, and not by its own id.
    let text = fs::read_to_string(&record_file).expect("readable");
    assert_eq!(
        record_file.file_name().and_then(|name| name.to_str()),
        Some(format!("{}.json", fact_digest_in(&text)).as_str())
    );
    assert_eq!(
        record_file
            .parent()
            .and_then(|parent| parent.file_name())
            .and_then(|name| name.to_str()),
        Some(hex_sha256(&event_key("r1").canonical()).as_str())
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
fn the_same_differing_fact_twice_is_one_record_the_same_and_one_difference_in_the_call() {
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
    let record_file = the_only(files_under(&dir.join("differing")));
    let bytes_before = fs::read(&record_file).expect("readable");
    let report = ledger
        .ingest(&adapter(), [differing.clone()])
        .expect("ingest");
    // The same difference again is the record that is there: it is counted as the
    // same, and no new file is written (ADR-85).
    assert_eq!(
        (report.created(), report.same(), report.differing()),
        (0, 1, 0)
    );

    assert_eq!(
        files_under(&dir.join("differing")),
        vec![record_file.clone()]
    );
    assert_eq!(fs::read(&record_file).expect("readable"), bytes_before);
    let log = FileLedger::open(&dir).expect("opened as a log");
    let received = log.received().expect("received");
    assert_eq!(received.items().len(), 1, "the record is returned whole");
    assert!(received.items().iter().all(|observation| {
        observation.key() == &event_key("r1") && observation.fact() == &differing
    }));
    assert!(received.damaged().is_empty());
    // Receiving the same claim again changes nothing in what the call says.
    assert_eq!(ledger.calls(&Scope::All).expect("calls"), once);
}

#[test]
fn the_same_difference_received_with_another_id_and_time_is_the_record_that_is_there() {
    let dir = fresh_dir("differing_other_receipt");
    let log = FileLedger::open(&dir).expect("opened as a log");
    let stored = ObservationId::from_uuid(Uuid::from_u128(4));
    let fields = NonEmpty::new(vec![FactField::Tokens]).expect("one field");
    let record = |id: u128, time: i64| {
        let received = Observation::new(
            ObservationId::from_uuid(Uuid::from_u128(id)),
            fact(event_key("r1"), "s1", 99),
        );
        let envelope = Envelope::new(Timestamp::from_unix_nanos(time), adapter());
        log.record(&received, &envelope, stored, &fields)
            .expect("recorded")
    };
    assert_eq!(record(5, 7), RecordOutcome::New);
    assert_eq!(record(6, 8), RecordOutcome::AlreadyThere);
    assert_eq!(files_under(&dir.join("differing")).len(), 1);
    let received = log.received().expect("received");
    assert_eq!(
        received.items().iter().map(|o| *o.id()).collect::<Vec<_>>(),
        vec![ObservationId::from_uuid(Uuid::from_u128(5))],
        "the record of the first receipt stays"
    );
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
        .join(format!("{}.json", fact_digest_in(GOLDEN)));
    fs::create_dir_all(target.parent().expect("a directory")).expect("created");
    fs::write(&target, GOLDEN).expect("placed");

    let log = FileLedger::open(&dir).expect("opened as a log");
    let read = log.received().expect("received");
    assert!(read.damaged().is_empty(), "{:?}", read.damaged());
    let received = the_only(read.into_parts().0);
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
        .items()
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

/// The path of `file` below `dir`, as a damaged file names it.
fn below(dir: &Path, file: &Path) -> String {
    file.strip_prefix(dir)
        .expect("the file is in the directory")
        .display()
        .to_string()
}

#[test]
fn a_damaged_second_record_of_a_key_is_reported_beside_the_rest_by_received_and_by_calls() {
    let (dir, ledger, _, records) = ledger_with_two_records("damaged_second_record");
    let damaged = records[1].clone();
    fs::write(&damaged, b"{\"v\":1").expect("damaged");

    let log = FileLedger::open(&dir).expect("opened as a log");
    let received = log.received().expect("the read goes on");
    assert_eq!(received.items().len(), 1, "the other record is read");
    let files = received.damaged().files();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].location(), below(&dir, &damaged));
    assert!(!files[0].reason().is_empty());

    let read = ledger.read_calls(&Scope::All).expect("the read goes on");
    assert_eq!(read.damaged().count(), 1);
    assert_eq!(read.damaged().files()[0].location(), below(&dir, &damaged));
    assert_eq!(read.calls().len(), 1);
}

#[test]
fn a_record_under_the_wrong_digest_directory_is_a_damaged_file() {
    let (dir, ledger, _, records) = ledger_with_two_records("record_wrong_digest");
    let wrong_dir = dir
        .join("differing")
        .join("v1")
        .join("event")
        .join("0".repeat(64));
    fs::create_dir_all(&wrong_dir).expect("created");
    let moved = wrong_dir.join(records[0].file_name().expect("a name"));
    fs::rename(&records[0], &moved).expect("moved");

    let read = ledger.read_calls(&Scope::All).expect("the read goes on");
    assert_eq!(read.damaged().count(), 1);
    assert_eq!(read.damaged().files()[0].location(), below(&dir, &moved));
}

#[test]
fn a_record_under_the_wrong_file_name_is_a_damaged_file() {
    let (dir, _, _, records) = ledger_with_two_records("record_wrong_name");
    // The name of a record is the digest of its fact: another name is not its own.
    let renamed = records[0].with_file_name(format!("{}.json", "f".repeat(64)));
    fs::rename(&records[0], &renamed).expect("renamed");

    let log = FileLedger::open(&dir).expect("opened as a log");
    let received = log.received().expect("the read goes on");
    assert_eq!(received.items().len(), 1);
    assert_eq!(received.damaged().count(), 1);
    assert_eq!(
        received.damaged().files()[0].location(),
        below(&dir, &renamed)
    );
}

#[test]
fn a_record_named_by_its_own_id_is_a_damaged_file_and_costs_one_record() {
    let (dir, _, _, records) = ledger_with_two_records("record_named_by_id");
    let document: Value =
        serde_json::from_slice(&fs::read(&records[0]).expect("read")).expect("a document");
    let id = document["id"].as_str().expect("the record's id");
    let by_id = records[0].with_file_name(format!("{id}.json"));
    fs::rename(&records[0], &by_id).expect("renamed");

    let log = FileLedger::open(&dir).expect("opened as a log");
    let received = log.received().expect("the read goes on");
    assert_eq!(received.damaged().count(), 1);
    assert_eq!(received.items().len(), 1);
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

    let first = log
        .record(&received, &envelope, stored, &fields)
        .expect("recorded");
    let again = log
        .record(&received, &envelope, stored, &fields)
        .expect("recorded again");

    assert_eq!(
        (first, again),
        (RecordOutcome::New, RecordOutcome::AlreadyThere)
    );
    assert_eq!(files_under(&dir.join("differing")).len(), 1);
    assert_eq!(log.received().expect("received").items().len(), 1);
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

    let outcomes: Vec<RecordOutcome> = results
        .into_iter()
        .map(|result| result.expect("recorded"))
        .collect();
    let created = outcomes
        .iter()
        .filter(|outcome| **outcome == RecordOutcome::New)
        .count();
    assert_eq!(created, 1, "one writer creates the record");
    assert_eq!(files_under(&dir.join("differing")).len(), 1);
    assert_eq!(log.received().expect("received").items().len(), 1);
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
    assert_eq!(first.observed_by(), ObservedBy::Both);

    let session = SessionId::try_from("s1").expect("valid session id");
    let of_session = ledger.calls(&Scope::Session(session)).expect("calls");
    let call = the_only(of_session.iter().collect());
    assert_eq!(call.request_id().as_str(), "r1");
    assert_eq!(call.observed_by(), ObservedBy::Both);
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
fn a_fact_file_cut_in_half_costs_its_fact_and_is_reported_with_its_name() {
    let dir = fresh_dir("truncated");
    let ledger = open(&dir).expect("opened");
    ledger
        .ingest(
            &adapter(),
            [
                fact(event_key("r1"), "s1", 10),
                fact(event_key("r2"), "s1", 10),
            ],
        )
        .expect("ingested");
    let fact_file = files_under(&dir.join("facts")).remove(0);
    let bytes = fs::read(&fact_file).expect("readable");
    fs::write(&fact_file, &bytes[..bytes.len() / 2]).expect("truncated");

    // The read goes on: the one fact is lost, and the file is told beside the
    // other.
    let read = ledger.read_calls(&Scope::All).expect("the read goes on");
    assert_eq!(read.calls().len(), 1);
    let files = read.damaged().files();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].location(), below(&dir, &fact_file));
    assert!(!files[0].reason().is_empty());
}

#[test]
fn a_damaged_file_that_is_not_json_nor_readable_at_all_is_one_damaged_file_each() {
    let dir = fresh_dir("damaged_kinds");
    let ledger = open(&dir).expect("opened");
    ledger
        .ingest(&adapter(), [fact(event_key("r1"), "s1", 10)])
        .expect("ingested");
    let fact_file = the_only(files_under(&dir.join("facts")));
    let beside = fact_file.with_file_name(format!("{}.json", "1".repeat(64)));
    fs::write(&beside, b"not json").expect("written");
    let also = fact_file.with_file_name(format!("{}.json", "2".repeat(64)));
    fs::write(&also, [0xff, 0xfe, 0x00]).expect("written");

    let read = ledger.read_calls(&Scope::All).expect("the read goes on");
    assert_eq!(read.calls().len(), 1);
    assert_eq!(read.damaged().count(), 2);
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
fn a_file_under_the_wrong_name_is_a_damaged_file() {
    let dir = fresh_dir("wrong_name");
    let ledger = open(&dir).expect("opened");
    ledger
        .ingest(&adapter(), [fact(event_key("r1"), "s1", 10)])
        .expect("ingested");
    let fact_file = the_only(files_under(&dir.join("facts")));
    let renamed = fact_file.with_file_name(format!("{}.json", "0".repeat(64)));
    fs::rename(&fact_file, &renamed).expect("renamed");

    let read = ledger.read_calls(&Scope::All).expect("the read goes on");
    assert!(read.calls().is_empty());
    assert_eq!(read.damaged().files()[0].location(), below(&dir, &renamed));
}

#[test]
fn the_files_of_a_file_manager_are_passed_over_in_every_directory() {
    let dir = fresh_dir("system_files");
    let ledger = open(&dir).expect("opened");
    ledger
        .ingest(
            &adapter(),
            [
                fact(event_key("r1"), "s1", 10),
                fact(event_key("r1"), "s1", 99),
            ],
        )
        .expect("ingested");
    let fact_file = the_only(files_under(&dir.join("facts")));
    let record_file = the_only(files_under(&dir.join("differing")));
    let levels = [
        dir.join("facts").join("v1"),
        dir.join("facts").join("v1").join("event"),
        fact_file.parent().expect("a directory").to_path_buf(),
        record_file.parent().expect("a directory").to_path_buf(),
        dir.join("unreadable").join("v1"),
    ];
    for level in &levels {
        for name in [".DS_Store", "._shadow", "Thumbs.db"] {
            fs::write(level.join(name), b"\0\0\0").expect("written");
        }
    }

    let read = ledger.read_calls(&Scope::All).expect("read");
    assert_eq!(read.calls().len(), 1);
    assert!(read.damaged().is_empty(), "{:?}", read.damaged());
    assert_eq!(ledger.unreadable_count().expect("counted"), 0);
    // A name like these that is a directory is passed over too.
    fs::create_dir(dir.join("facts").join("v1").join("._dir")).expect("made");
    assert_eq!(ledger.calls(&Scope::All).expect("calls").len(), 1);
}

#[test]
fn a_reading_open_of_a_directory_that_is_not_a_ledger_is_refused_and_makes_nothing() {
    let empty = fresh_dir("reading_empty");
    assert!(matches!(
        FileLedger::open_reading(&empty),
        Err(StoreError::NotALedger { .. })
    ));
    assert!(fs::read_dir(&empty).expect("listed").next().is_none());

    let random = fresh_dir("reading_random");
    fs::write(random.join("notes.txt"), b"hello").expect("written");
    fs::create_dir(random.join("photos")).expect("made");
    assert!(matches!(
        FileLedger::open_reading(&random),
        Err(StoreError::NotALedger { .. })
    ));
    let mut names: Vec<String> = fs::read_dir(&random)
        .expect("listed")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    assert_eq!(names, vec!["notes.txt".to_owned(), "photos".to_owned()]);

    let missing = empty.join("not-there");
    assert!(matches!(
        FileLedger::open_reading(&missing),
        Err(StoreError::NotALedger { .. })
    ));
    assert!(!missing.exists(), "a reading open makes no directory");
}

#[test]
fn a_writing_open_writes_the_marker_once_and_a_reading_open_reads_the_ledger_it_marks() {
    const MARKER: &str = include_str!("golden/ledger-v1.json");
    let dir = fresh_dir("marker");
    let ledger = open(&dir).expect("opened");
    ledger
        .ingest(&adapter(), [fact(event_key("r1"), "s1", 10)])
        .expect("ingested");
    assert_eq!(
        fs::read_to_string(dir.join("ledger.json")).expect("the marker"),
        MARKER
    );
    let marker_before = fs::metadata(dir.join("ledger.json")).expect("metadata");

    // Opening again does not rewrite it.
    let _again = open(&dir).expect("reopened");
    let marker_after = fs::metadata(dir.join("ledger.json")).expect("metadata");
    assert_eq!(
        marker_before.modified().expect("a time"),
        marker_after.modified().expect("a time")
    );

    let reading = FileLedger::open_reading(&dir).expect("a ledger");
    assert_eq!(
        tokenprobe_core::app::ports::FactStore::all(&reading)
            .expect("read")
            .items()
            .len(),
        1
    );
}

#[test]
fn a_marker_of_a_later_format_is_refused() {
    // The format after the highest this build knows: 3 is the format of the
    // charts, which this build reads.
    let dir = fresh_dir("marker_newer");
    fs::write(dir.join("ledger.json"), br#"{"v":4}"#).expect("written");
    assert!(matches!(
        FileLedger::open(&dir),
        Err(StoreError::NewerLedger {
            found: 4,
            known: 3,
            ..
        })
    ));
    assert!(matches!(
        FileLedger::open_reading(&dir),
        Err(StoreError::NewerLedger { .. })
    ));
    assert!(open(&dir).is_err());
    assert_eq!(
        files_under(&dir),
        vec![dir.join("ledger.json")],
        "no directory was laid out"
    );
    assert!(!dir.join("facts").exists());
}

#[test]
fn a_directory_with_the_layout_but_no_marker_is_not_a_ledger_to_a_reader() {
    let dir = fresh_dir("marker_missing");
    {
        let ledger = open(&dir).expect("opened");
        ledger
            .ingest(&adapter(), [fact(event_key("r1"), "s1", 10)])
            .expect("ingested");
    }
    fs::remove_file(dir.join("ledger.json")).expect("the marker is removed");

    assert!(matches!(
        FileLedger::open_reading(&dir),
        Err(StoreError::NotALedger { .. })
    ));
    assert!(
        !dir.join("ledger.json").exists(),
        "a reading open writes nothing"
    );
}

#[test]
fn a_reader_does_not_fail_for_a_directory_a_writing_open_would_have_made() {
    let dir = fresh_dir("reader_missing_dirs");
    let ledger = open(&dir).expect("opened");
    ledger
        .ingest(&adapter(), [fact(event_key("r1"), "s1", 10)])
        .expect("ingested");
    fs::remove_dir_all(dir.join("differing")).expect("removed");
    fs::remove_dir_all(dir.join("unreadable")).expect("removed");

    let reading = FileLedger::open_reading(&dir).expect("marked, so a ledger");
    let found = tokenprobe_core::app::ports::FactStore::all(&reading).expect("read");
    assert_eq!(found.items().len(), 1);
    assert!(reading.received().expect("received").items().is_empty());
    assert_eq!(
        tokenprobe_core::app::ports::UnreadableLog::count(&reading)
            .expect("counted")
            .total(),
        0
    );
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

// ---- the format of the ledger, and the prompt submissions that raise it ----

/// The marker of a ledger of format 1, and of format 2, as the code writes them.
const MARKER_V1: &str = include_str!("golden/ledger-v1.json");
const MARKER_V2: &str = include_str!("golden/ledger-v2.json");

/// The file of the submission of the prompt `prompt_01` of the session `sess_01`,
/// kept by the hook adapter in its version 1.0.0.
const SUBMISSION: &str = include_str!("golden/prompt-submission-v1.json");

fn hook_adapter() -> AdapterId {
    AdapterId::new("claude-code-hook", "1.0.0").expect("valid adapter")
}

fn submission(session: &str, prompt: &str) -> PromptSubmission {
    PromptSubmission::new(PromptRef::new(
        SessionId::try_from(session).expect("valid session id"),
        PromptId::try_from(prompt).expect("valid prompt id"),
    ))
}

/// The marker of the ledger in `dir`, as text.
fn marker_text(dir: &Path) -> String {
    fs::read_to_string(dir.join("ledger.json")).expect("the marker")
}

/// Where the file of the submission of `prompt` of `session` goes: named by the
/// SHA-256 of the session id, a line break and the prompt id, taken here from the
/// text and not from the writer.
fn submission_file(dir: &Path, session: &str, prompt: &str) -> PathBuf {
    let name = hex_sha256(&format!("{session}\n{prompt}"));
    dir.join("prompts")
        .join("v1")
        .join(&name[..2])
        .join(format!("{name}.json"))
}

/// The names directly in `dir`, in order.
fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("listed")
        .map(|entry| {
            entry
                .expect("an entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

/// The directory of the case `case` among the transcript fixtures.
fn transcript_fixture(case: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("claude_code")
        .join(case)
}

#[test]
fn the_first_submission_raises_a_ledger_of_format_1_to_2() {
    let dir = fresh_dir("raise_1_to_2");
    let ledger = FileLedger::open(&dir).expect("opened");
    assert_eq!(marker_text(&dir), MARKER_V1);

    let first = ledger
        .put_submission(&submission("sess_01", "prompt_01"), &hook_adapter())
        .expect("kept");

    assert_eq!(first, PutOutcome::Created);
    assert_eq!(marker_text(&dir), MARKER_V2);
    assert_eq!(
        fs::read_to_string(submission_file(&dir, "sess_01", "prompt_01")).expect("the file"),
        SUBMISSION
    );
    // The marker is rewritten only to raise it: a later submission leaves it be.
    let marker_before = fs::metadata(dir.join("ledger.json")).expect("metadata");
    let second = ledger
        .put_submission(&submission("sess_01", "prompt_02"), &hook_adapter())
        .expect("kept");
    assert_eq!(second, PutOutcome::Created);
    let marker_after = fs::metadata(dir.join("ledger.json")).expect("metadata");
    assert_eq!(
        marker_before.modified().expect("a time"),
        marker_after.modified().expect("a time")
    );
    // At the root there is the marker, the lock the raise made, the layout, and no
    // temporary file of the raise.
    assert_eq!(
        names_in(&dir),
        [
            "differing",
            "facts",
            "ledger.json",
            "prompts",
            "raise.lock",
            "unreadable",
        ]
    );
    let lock = fs::metadata(dir.join("raise.lock")).expect("metadata");
    assert_eq!(lock.len(), 0, "the lock file is empty");

    let reading = FileLedger::open_reading(&dir).expect("a ledger of format 2 is read");
    assert_eq!(reading.submissions().expect("read").items().len(), 2);
}

#[test]
fn a_ledger_that_only_import_wrote_stays_at_format_1() {
    let dir = fresh_dir("import_only");
    let ledger = open(&dir).expect("opened");
    for case in ["differing", "unreadable"] {
        ledger
            .import_transcripts(&transcript_fixture(case))
            .expect("imported");
    }

    assert!(!files_under(&dir.join("facts")).is_empty());
    assert_eq!(marker_text(&dir), MARKER_V1);
    assert!(!dir.join("prompts").exists());
    assert!(
        !dir.join("raise.lock").exists(),
        "no raise was needed, so no lock was made"
    );
}

#[test]
fn a_marker_of_format_1_is_read_by_this_build() {
    let dir = fresh_dir("format_1_read");
    {
        let ledger = open(&dir).expect("opened");
        ledger
            .ingest(&adapter(), [fact(event_key("r1"), "s1", 10)])
            .expect("ingested");
    }
    assert_eq!(marker_text(&dir), MARKER_V1);

    let reading = open_reading(&dir).expect("a ledger of format 1 is read");
    assert_eq!(reading.calls(&Scope::All).expect("calls").len(), 1);
    let log = FileLedger::open_reading(&dir).expect("a ledger of format 1 is read");
    let found = log.submissions().expect("the read finds none");
    assert!(found.items().is_empty());
    assert!(found.damaged().is_empty());
    assert!(!dir.join("prompts").exists(), "a read lays nothing out");
    assert_eq!(marker_text(&dir), MARKER_V1);
}

#[test]
fn a_raise_never_lowers_the_marker() {
    let dir = fresh_dir("raise_never_lowers");
    fs::write(dir.join("ledger.json"), MARKER_V2).expect("written");
    let marker_before = fs::metadata(dir.join("ledger.json")).expect("metadata");

    // A ledger at format 2 is opened and written to by a kind of format 1 and by
    // one of format 2, and stays at format 2.
    let ledger = open(&dir).expect("opened");
    ledger
        .ingest(&adapter(), [fact(event_key("r1"), "s1", 10)])
        .expect("ingested");
    assert_eq!(marker_text(&dir), MARKER_V2);
    let log = FileLedger::open(&dir).expect("opened as a log");
    log.put_submission(&submission("sess_01", "prompt_01"), &hook_adapter())
        .expect("kept");

    assert_eq!(marker_text(&dir), MARKER_V2);
    let marker_after = fs::metadata(dir.join("ledger.json")).expect("metadata");
    assert_eq!(
        marker_before.modified().expect("a time"),
        marker_after.modified().expect("a time")
    );
    assert!(
        !dir.join("raise.lock").exists(),
        "a marker at the format of the kind needs no raise, so no lock"
    );
}

#[test]
fn two_hooks_raising_at_once_leave_format_2() {
    const HOOKS: usize = 8;
    let dir = fresh_dir("raise_at_once");
    let _ledger = FileLedger::open(&dir).expect("opened");
    let barrier = Barrier::new(HOOKS);
    let (dir_ref, barrier) = (&dir, &barrier);

    let outcomes: Vec<_> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..HOOKS)
            .map(|number| {
                scope.spawn(move || {
                    // Each hook is a process of its own, and opens the ledger while
                    // it is still at format 1.
                    let ledger = FileLedger::open(dir_ref).expect("opened");
                    barrier.wait();
                    ledger.put_submission(
                        &submission("sess_01", &format!("prompt_{number}")),
                        &hook_adapter(),
                    )
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| {
                handle
                    .join()
                    .expect("the thread did not panic")
                    .expect("kept")
            })
            .collect()
    });

    let all_created = outcomes.iter().all(|o| *o == PutOutcome::Created);
    assert!(all_created, "every hook kept its submission");
    assert_eq!(marker_text(&dir), MARKER_V2);
    let log = FileLedger::open_reading(&dir).expect("a ledger of format 2 is read");
    let read = log.submissions().expect("read");
    assert_eq!(read.items().len(), HOOKS);
    assert!(read.damaged().is_empty(), "{:?}", read.damaged());
    let names = names_in(&dir);
    assert!(!names.iter().any(|name| name.starts_with(".tmp-")));
}

#[test]
fn a_raise_waits_for_a_held_lock_and_then_raises() {
    let dir = fresh_dir("raise_waits");
    let ledger = FileLedger::open(&dir).expect("opened");
    let holder = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("raise.lock"))
        .expect("the lock file is made");
    holder.lock().expect("the lock is taken");
    let finished = AtomicBool::new(false);
    let submitted = submission("sess_01", "prompt_01");

    // What is seen while the lock is held is gathered first and judged after the
    // lock is released, so that a failure cannot leave the raise waiting for ever.
    let (waiting, marker_while_held, prompts_while_held, kept) = std::thread::scope(|scope| {
        let raising = scope.spawn(|| {
            let kept = ledger.put_submission(&submitted, &hook_adapter());
            finished.store(true, Ordering::SeqCst);
            kept
        });
        std::thread::sleep(Duration::from_millis(300));
        let waiting = !finished.load(Ordering::SeqCst);
        let marker_while_held = marker_text(&dir);
        let prompts_while_held = dir.join("prompts").exists();
        holder.unlock().expect("the lock is released");
        let kept = raising
            .join()
            .expect("the thread did not panic")
            .expect("kept");
        (waiting, marker_while_held, prompts_while_held, kept)
    });

    // While the lock is held, the marker is of format 1 and no fact is written.
    assert_eq!(marker_while_held, MARKER_V1);
    assert!(!prompts_while_held, "no file was made while it waited");
    // After the lock is released, the marker is of format 2 and the submission is
    // kept.
    assert_eq!(kept, PutOutcome::Created);
    assert_eq!(marker_text(&dir), MARKER_V2);
    assert!(submission_file(&dir, "sess_01", "prompt_01").is_file());
    // This one rests on the time slept: a raise that had not reached the lock yet
    // passes it, so it adds to the claims above and does not stand for them.
    assert!(
        waiting,
        "the raise had not finished while the lock was held"
    );
}

#[test]
fn a_submission_file_is_read_back_as_written() {
    let dir = fresh_dir("submission_golden");
    let ledger = FileLedger::open(&dir).expect("opened");
    let kept = submission("sess_01", "prompt_01");
    ledger
        .put_submission(&kept, &hook_adapter())
        .expect("the submission is kept");
    let file = submission_file(&dir, "sess_01", "prompt_01");
    assert_eq!(fs::read_to_string(&file).expect("the file"), SUBMISSION);
    let read = ledger.submissions().expect("read");
    assert_eq!(read.items(), std::slice::from_ref(&kept));
    assert!(read.damaged().is_empty());
    // Received again, it is the one kept, and the file is not written again.
    let again = ledger
        .put_submission(&kept, &hook_adapter())
        .expect("kept again");
    assert_eq!(again, PutOutcome::Exists(kept.clone()));
    assert_eq!(files_under(&dir.join("prompts")), vec![file]);

    // The bytes of the golden file, put under the names the layout gives, are read
    // back whatever the writer writes today.
    let other = fresh_dir("submission_golden_placed");
    let _ledger = FileLedger::open(&other).expect("opened");
    let target = submission_file(&other, "sess_01", "prompt_01");
    fs::create_dir_all(target.parent().expect("a directory")).expect("created");
    fs::write(&target, SUBMISSION).expect("placed");
    let log = FileLedger::open(&other).expect("opened as a log");
    let placed = log.submissions().expect("read");
    assert_eq!(placed.items(), std::slice::from_ref(&kept));
    assert!(placed.damaged().is_empty(), "{:?}", placed.damaged());
}

#[test]
fn a_submission_file_under_another_name_is_a_damaged_file() {
    let dir = fresh_dir("submission_other_name");
    let ledger = FileLedger::open(&dir).expect("opened");
    ledger
        .put_submission(&submission("sess_02", "prompt_02"), &hook_adapter())
        .expect("kept");
    // The golden file holds the submission of `prompt_01`; this is not its name.
    let other = dir
        .join("prompts")
        .join("v1")
        .join("00")
        .join(format!("{}.json", "0".repeat(64)));
    fs::create_dir_all(other.parent().expect("a directory")).expect("created");
    fs::write(&other, SUBMISSION).expect("placed");

    let read = ledger.submissions().expect("the read goes on");
    assert_eq!(read.items().len(), 1, "the one under its name is read");
    assert_eq!(read.damaged().count(), 1);
    let damaged = &read.damaged().files()[0];
    assert_eq!(damaged.location(), below(&dir, &other));
    assert!(!damaged.reason().is_empty());
}

#[test]
fn the_highest_known_format_is_the_highest_format_of_a_kind() {
    // The highest format of a kind is what the marker holds once a fact of that
    // kind is kept.
    let written = fresh_dir("known_format_written");
    let ledger = FileLedger::open(&written).expect("opened");
    ledger
        .keep_workspace(
            WorkspaceId::from_uuid(uuid::Uuid::from_u128(1)),
            &hook_adapter(),
        )
        .expect("kept");
    let marker = json_of(&written.join("ledger.json"));
    let highest = marker["v"].as_u64().expect("a number");
    assert!(highest > 1, "a kind of a later format is kept");

    // This build reads that format, and refuses the next one with it as the one it
    // knows.
    let at = fresh_dir("known_format_at");
    fs::write(at.join("ledger.json"), format!(r#"{{"v":{highest}}}"#)).expect("written");
    assert!(FileLedger::open_reading(&at).is_ok());
    assert!(FileLedger::open(&at).is_ok());
    let past = fresh_dir("known_format_past");
    fs::write(
        past.join("ledger.json"),
        format!(r#"{{"v":{}}}"#, highest + 1),
    )
    .expect("written");
    for opened in [FileLedger::open_reading(&past), FileLedger::open(&past)] {
        match opened {
            Err(StoreError::NewerLedger { found, known, .. }) => {
                assert_eq!((found, known), (highest + 1, highest));
            }
            other => panic!("expected NewerLedger, got {other:?}"),
        }
    }
}

#[test]
fn every_read_of_a_ledger_holding_raise_lock_succeeds() {
    let dir = fresh_dir("raise_lock_at_root");
    let ledger = open(&dir).expect("opened");
    ledger
        .ingest(&adapter(), [fact(event_key("r1"), "s1", 10)])
        .expect("ingested");
    let log = FileLedger::open(&dir).expect("opened as a log");
    log.put_submission(&submission("sess_01", "prompt_01"), &hook_adapter())
        .expect("kept");
    assert!(
        dir.join("raise.lock").is_file(),
        "the raise made the lock file"
    );

    let reading = FileLedger::open_reading(&dir).expect("a ledger of format 2 is read");
    let observations = tokenprobe_core::app::ports::FactStore::all(&reading).expect("facts");
    assert_eq!(observations.items().len(), 1);
    assert!(reading.received().expect("differing").items().is_empty());
    let unreadable = tokenprobe_core::app::ports::UnreadableLog::count(&reading);
    assert_eq!(unreadable.expect("unreadable").total(), 0);
    let call = CallKey::new(
        SessionId::try_from("s1").expect("valid session id"),
        ToolCallId::try_from("toolu_01").expect("valid tool call id"),
    );
    assert!(reading.mark(&call).expect("marks").is_none());
    assert!(reading.sightings().expect("sightings").items().is_empty());
    let corrections = reading.corrections().expect("corrections");
    assert!(corrections.items().is_empty());
    assert!(reading.labels().expect("labels").items().is_empty());
    let prompts = reading.submissions().expect("prompts");
    assert_eq!(prompts.items().len(), 1);
    assert!(prompts.damaged().is_empty());

    let ledger = open_reading(&dir).expect("opened for reading");
    assert_eq!(ledger.calls(&Scope::All).expect("calls").len(), 1);
    assert_eq!(ledger.unreadable_count().expect("counted"), 0);
}
