//! The record of unreadable inputs over a real directory: what is written, what
//! is already there, what is refused when read back, and what opening leaves.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use tokenprobe_core::app::ports::{
    AdapterId, Envelope, InputDigest, StoreError, UnreadableInput, UnreadableLog,
};
use tokenprobe_core::domain::ids::SessionId;
use tokenprobe_core::domain::time::Timestamp;
use tokenprobe_core::infra::fact_store::files::FileLedger;

/// A fresh, empty directory for the test `name`.
fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("unreadable_log")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory is removed");
    }
    fs::create_dir_all(&dir).expect("the directory is created");
    dir
}

fn envelope() -> Envelope {
    Envelope::new(
        Timestamp::from_unix_nanos(5),
        AdapterId::new("test-adapter", "1").expect("valid"),
    )
}

fn digest(character: char) -> InputDigest {
    InputDigest::from_hex(&character.to_string().repeat(64)).expect("valid")
}

fn input(character: char, reason: &str) -> UnreadableInput {
    UnreadableInput::new(digest(character), 11, reason.to_owned())
}

fn records_dir(dir: &Path) -> PathBuf {
    dir.join("unreadable").join("v1")
}

fn record_path(dir: &Path, character: char) -> PathBuf {
    records_dir(dir).join(format!("{}.json", character.to_string().repeat(64)))
}

#[test]
fn a_stale_temporary_file_does_not_stop_a_record_from_being_written() {
    let dir = fresh_dir("stale_temporary");
    let log = FileLedger::open(&dir).expect("opened");
    let stale = records_dir(&dir).join(format!(".tmp-{}", "a".repeat(64)));
    fs::write(&stale, b"left by a write that did not finish").expect("written");

    log.record(&input('a', "first"), &envelope())
        .expect("recorded");

    assert_eq!(log.count().expect("count").total(), 1);
    let record: Value =
        serde_json::from_slice(&fs::read(record_path(&dir, 'a')).expect("readable")).expect("JSON");
    assert_eq!(record["reason"], "first");
    assert_eq!(record["digest"], "a".repeat(64));
    assert_eq!(record["size"], 11);
}

#[test]
fn the_same_input_recorded_again_keeps_the_first_record() {
    let dir = fresh_dir("same_input");
    let log = FileLedger::open(&dir).expect("opened");
    log.record(&input('b', "first"), &envelope())
        .expect("recorded");
    log.record(&input('b', "second"), &envelope())
        .expect("recorded again");

    assert_eq!(log.count().expect("count").total(), 1);
    let record: Value =
        serde_json::from_slice(&fs::read(record_path(&dir, 'b')).expect("readable")).expect("JSON");
    assert_eq!(record["reason"], "first");
    // No temporary file is left behind.
    let names: Vec<_> = fs::read_dir(records_dir(&dir))
        .expect("listed")
        .map(|entry| entry.expect("an entry").file_name())
        .collect();
    assert_eq!(names.len(), 1);
}

#[test]
fn a_record_under_the_wrong_name_is_still_one_unreadable_input_of_no_session() {
    let dir = fresh_dir("wrong_name");
    let log = FileLedger::open(&dir).expect("opened");
    log.record(&input('c', "first"), &envelope())
        .expect("recorded");
    fs::copy(record_path(&dir, 'c'), record_path(&dir, 'd')).expect("copied");

    // The copy cannot be told what it is, so it is counted as one input that could
    // not be read, of a session nobody can tell.
    let counts = log.count().expect("count");
    assert_eq!(counts.total(), 2);
    assert_eq!(counts.unknown(), 2);
}

#[test]
fn a_record_that_names_a_session_is_counted_for_that_session_and_the_others_for_none() {
    let dir = fresh_dir("sessions");
    let log = FileLedger::open(&dir).expect("opened");
    let s1 = SessionId::try_from("s1").expect("valid");
    let s2 = SessionId::try_from("s2").expect("valid");
    log.record(&input('a', "x").in_session(s1.clone()), &envelope())
        .expect("recorded");
    log.record(&input('b', "x").in_session(s1.clone()), &envelope())
        .expect("recorded");
    log.record(&input('c', "x").in_session(s2.clone()), &envelope())
        .expect("recorded");
    log.record(&input('d', "x"), &envelope()).expect("recorded");

    let counts = log.count().expect("count");
    assert_eq!(counts.total(), 4);
    assert_eq!(counts.of_session(&s1), 2);
    assert_eq!(counts.of_session(&s2), 1);
    assert_eq!(counts.unknown(), 1);
    let record: Value =
        serde_json::from_slice(&fs::read(record_path(&dir, 'a')).expect("readable")).expect("JSON");
    assert_eq!(record["session_id"], "s1");
    let none: Value =
        serde_json::from_slice(&fs::read(record_path(&dir, 'd')).expect("readable")).expect("JSON");
    assert!(none.get("session_id").is_none(), "absent, not null");
}

#[test]
fn a_record_written_before_sessions_were_kept_is_read_as_of_no_session() {
    let dir = fresh_dir("before_sessions");
    let log = FileLedger::open(&dir).expect("opened");
    let name = "e".repeat(64);
    let text = format!(
        r#"{{"v":1,"digest":"{name}","size":3,"reason":"old","received_at":1,"adapter":{{"name":"a","version":"1"}}}}"#
    );
    fs::write(record_path(&dir, 'e'), text).expect("placed");

    let counts = log.count().expect("count");
    assert_eq!((counts.total(), counts.unknown()), (1, 1));
}

#[test]
fn the_files_of_a_file_manager_among_the_records_are_passed_over() {
    let dir = fresh_dir("system_files");
    let log = FileLedger::open(&dir).expect("opened");
    log.record(&input('a', "first"), &envelope())
        .expect("recorded");
    for name in [".DS_Store", "._shadow", "Thumbs.db"] {
        fs::write(records_dir(&dir).join(name), b"\0").expect("written");
    }
    assert_eq!(log.count().expect("count").total(), 1);
}

#[test]
fn a_stray_entry_among_the_records_is_unreadable() {
    let dir = fresh_dir("stray");
    let log = FileLedger::open(&dir).expect("opened");
    let stray = records_dir(&dir).join("notes.txt");
    fs::write(&stray, b"hello").expect("written");

    match log.count() {
        Err(StoreError::Unreadable { location, .. }) => {
            assert_eq!(location, stray.display().to_string());
        }
        other => panic!("expected an unreadable entry, got {other:?}"),
    }
}

#[test]
fn opening_leaves_the_temporary_files_among_the_records_unread_and_in_the_way_of_nothing() {
    let dir = fresh_dir("temporaries_stay");
    FileLedger::open(&dir).expect("opened");
    let stale = records_dir(&dir).join(".tmp-left-over");
    fs::write(&stale, b"half a record").expect("written");

    let log = FileLedger::open(&dir).expect("opened again");
    assert!(stale.exists());
    assert_eq!(log.count().expect("count").total(), 0);
    log.record(&input('e', "first"), &envelope())
        .expect("recorded after the open");
    assert!(stale.exists());
    assert_eq!(log.count().expect("count").total(), 1);
}
