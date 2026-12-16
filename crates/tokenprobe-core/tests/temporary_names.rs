//! A temporary file that a process which crashed left, under the name this
//! process would give its own, stops no write.
//!
//! The name of a temporary file ends with a counter that begins at 0 in every
//! process, and a process can have the id of one that crashed. This test is the
//! only one of its binary, so the counter of its process is known: each write
//! takes the next number, and when the file of that name is there already, the
//! one after it.

use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use tokenprobe_core::app::ports::hook::{MarkStore, SightingStore};
use tokenprobe_core::app::ports::{
    AdapterId, DifferingLog, Envelope, FactStore, InputDigest, PutOutcome, UnreadableInput,
    UnreadableLog,
};
use tokenprobe_core::domain::attributes::Attributes;
use tokenprobe_core::domain::ids::{ModelId, ObservationId, RequestId, SessionId, ToolCallId};
use tokenprobe_core::domain::journal::{HeadMarks, JournalId, JournalMark, NoPositionAtMark};
use tokenprobe_core::domain::link::sighting::{
    CallEnd, CallKey, CallSpan, CommitSighting, HeadMark, SightedCall, SightingContent,
};
use tokenprobe_core::domain::measured::{AbsentReason, Measured};
use tokenprobe_core::domain::nonempty::NonEmpty;
use tokenprobe_core::domain::observation::{
    Fact, FactField, Observation, ObservationKey, RunRef, SeenPlace, SeenRun,
};
use tokenprobe_core::domain::time::Timestamp;
use tokenprobe_core::domain::tokens::TokenCounts;
use tokenprobe_core::infra::fact_store::files::FileLedger;
use uuid::Uuid;

fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn adapter() -> AdapterId {
    AdapterId::new("test-adapter", "1").expect("valid adapter")
}

fn fact(request: &str, input: u64) -> Fact {
    Fact::new(
        ObservationKey::Event(RequestId::try_from(request).expect("valid request id")),
        SessionId::try_from("s1").expect("valid session id"),
        RunRef::Main,
        Measured::Absent(AbsentReason::NotCarried),
        ModelId::try_from("m1").expect("valid model id"),
        Measured::Absent(AbsentReason::NotCarried),
        TokenCounts::new(input, 5, 3, 2),
        Measured::Absent(AbsentReason::NotCarried),
        Measured::Absent(AbsentReason::NotCarried),
        Attributes::new(Vec::new()).expect("no attributes"),
    )
}

fn call_key() -> CallKey {
    CallKey::new(
        SessionId::try_from("sess_01").expect("valid"),
        ToolCallId::try_from("toolu_01").expect("valid"),
    )
}

/// The directory of the first document of `digest` under `root`.
fn first_dir(root: &Path, digest: &str) -> PathBuf {
    root.join("first").join(&digest[..2])
}

#[test]
fn a_temporary_file_of_the_name_of_the_next_write_is_left_alone_and_stops_no_write() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("temporary_names");
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory is removed");
    }
    fs::create_dir_all(&dir).expect("the directory is created");
    let envelope = Envelope::new(Timestamp::from_unix_nanos(5), adapter());
    let id = Uuid::from_u128(2);
    let received = Observation::new(ObservationId::from_uuid(id), fact("r1", 99));
    let stored = ObservationId::from_uuid(Uuid::from_u128(1));
    let fields = NonEmpty::new(vec![FactField::Tokens]).expect("one field");
    // A differing record is named by the digest of its fact, which only the writer
    // knows how to make: write the record in a ledger of its own first, and take
    // the name from the file it made. That ledger takes two numbers of the counter
    // (its marker and the record), and the marker of the ledger under test the
    // third.
    let differing_name = {
        let scratch = dir.with_file_name("temporary_names_scratch");
        if scratch.exists() {
            fs::remove_dir_all(&scratch).expect("the old directory is removed");
        }
        fs::create_dir_all(&scratch).expect("the directory is created");
        let other = FileLedger::open(&scratch).expect("opened");
        DifferingLog::record(&other, &received, &envelope, stored, &fields).expect("recorded");
        let record = scratch
            .join("differing")
            .join("v1")
            .join("event")
            .join(sha256_hex("event\nr1"));
        let file = fs::read_dir(&record)
            .expect("listed")
            .next()
            .expect("a record")
            .expect("an entry")
            .path();
        file.file_stem()
            .and_then(|stem| stem.to_str())
            .expect("a name")
            .to_owned()
    };
    let ledger = FileLedger::open(&dir).expect("opened");
    let pid = std::process::id();
    // The counter of this process, as the next write will find it.
    let mut next: u64 = 3;
    // Before each write: put the file of the name the write would take in the
    // directory it writes in, and after it check that the file is as it was.
    let mut leftover = |slot: PathBuf, name: &str| -> PathBuf {
        fs::create_dir_all(&slot).expect("created");
        let file = slot.join(format!(".tmp-{name}-{pid}-{next}"));
        fs::write(&file, b"{\"v\":").expect("written");
        next += 2;
        file
    };

    let request_digest = sha256_hex("event\nr1");
    let mut left = Vec::new();

    // A fact.
    left.push(leftover(
        dir.join("facts")
            .join("v1")
            .join("event")
            .join(&request_digest[..2]),
        &request_digest,
    ));
    let first = Observation::new(ObservationId::from_uuid(Uuid::from_u128(1)), fact("r1", 10));
    assert_eq!(
        ledger.put(&first, &envelope).expect("put a fact"),
        PutOutcome::Created
    );
    assert_eq!(ledger.all().expect("facts").into_parts().0, vec![first]);

    // A differing record, whose temporary name begins with the digest of its fact.
    left.push(leftover(
        dir.join("differing")
            .join("v1")
            .join("event")
            .join(&request_digest),
        &differing_name,
    ));
    DifferingLog::record(&ledger, &received, &envelope, stored, &fields).expect("recorded");
    assert_eq!(
        ledger.received().expect("differing").into_parts().0,
        vec![received]
    );

    // An unreadable input.
    let digest = "f".repeat(64);
    left.push(leftover(dir.join("unreadable").join("v1"), &digest));
    let input = UnreadableInput::new(
        InputDigest::from_hex(&digest).expect("a digest"),
        3,
        "not JSON".to_owned(),
    );
    UnreadableLog::record(&ledger, &input, &envelope).expect("recorded");
    assert_eq!(ledger.count().expect("unreadable").total(), 1);

    // A mark.
    let key_digest = sha256_hex("sess_01\ntoolu_01");
    let marks = dir.join("marks").join("v1");
    left.push(leftover(first_dir(&marks, &key_digest), &key_digest));
    let journals = NonEmpty::new(vec![(
        JournalId::from_sha256(&[7; 32]),
        JournalMark::NoPosition(NoPositionAtMark::Off),
    )])
    .expect("a journal");
    let mark = HeadMark::new(call_key(), HeadMarks::new(journals).expect("each once"));
    assert_eq!(
        ledger.put_mark(&mark, &adapter()).expect("put a mark"),
        PutOutcome::Created
    );
    assert_eq!(ledger.mark(&call_key()).expect("a mark"), Some(mark));

    // A sighting.
    let identity = sha256_hex("call\nsess_01\ntoolu_01");
    let sightings = dir.join("sightings").join("v1");
    left.push(leftover(first_dir(&sightings, &identity), &identity));
    let call = SightedCall::Identified {
        id: ToolCallId::try_from("toolu_01").expect("valid"),
        end: CallEnd::Failed,
        span: CallSpan::NoMark,
    };
    let run = SeenRun::new(
        SessionId::try_from("sess_01").expect("valid"),
        SeenPlace::Main,
    );
    let sighting = CommitSighting::new(
        Timestamp::from_unix_nanos(1),
        SightingContent::new(run, call),
    );
    assert_eq!(
        ledger
            .put_sighting(&sighting, &adapter())
            .expect("put a sighting"),
        PutOutcome::Created
    );
    assert_eq!(ledger.sightings().expect("sightings").items().len(), 1);

    // Every file left is where it was, and as it was, and nothing was taken from
    // it: the writes made names of their own.
    assert_eq!(left.len(), 5);
    for file in left {
        assert_eq!(fs::read(&file).expect("still there"), b"{\"v\":");
    }
}
