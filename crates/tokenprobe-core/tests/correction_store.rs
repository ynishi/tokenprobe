//! The corrections of links over a real directory: what is written and under
//! which name, what is read back, what is refused, and what two writers at once
//! leave.
//!
//! The expected names and bytes are written here by hand from the rules of the
//! format and from the golden files in `tests/golden/`, never made with the code
//! under test. A correction is accepted by `AdmittedCorrection::of` over a ledger
//! whose one sighting claims the commit, as a command would find it.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Barrier;

use sha2::{Digest, Sha256};

use tokenprobe_core::app::correction::read_corrections;
use tokenprobe_core::app::hook::read_sightings;
use tokenprobe_core::app::ports::hook::SightingStore;
use tokenprobe_core::app::ports::{AdapterId, CorrectionStore, PutOutcome, Scope, StoreError};
use tokenprobe_core::domain::commit::{Candidate, CommitHash, HashLookup, ObjectHash, ShortHash};
use tokenprobe_core::domain::ids::{AgentId, SessionId, ToolCallId};
use tokenprobe_core::domain::link::correction::{
    AdmittedCorrection, CorrectionKey, Corrections, KeptCorrection, Proposal, Says,
};
use tokenprobe_core::domain::link::sighting::{
    CallEnd, CallSpan, CommitSighting, Printed, SightedCall, SightingContent,
};
use tokenprobe_core::domain::observation::{SeenPlace, SeenRun};
use tokenprobe_core::domain::time::Timestamp;
use tokenprobe_core::infra::fact_store::files::FileLedger;
use tokenprobe_core::infra::ledger::open;

// ---- the golden files ---------------------------------------------------------

const FIRST: &str = include_str!("golden/correction-first-v1.json");
const AFTER: &str = include_str!("golden/correction-after-v1.json");

/// The commit of the golden files.
const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

/// The key the golden file that follows another says it follows.
const AFTER_KEY: &str = "ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12ab12";

/// When the first golden correction was made.
const MADE_AT: i64 = 1_700_000_000_000_000_000;

// ---- helpers --------------------------------------------------------------------

fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("correction_store")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory is removed");
    }
    fs::create_dir_all(&dir).expect("the directory is created");
    dir
}

fn adapter() -> AdapterId {
    AdapterId::new("tokenprobe-correct", "1.0.0").expect("a valid adapter")
}

fn sha256_hex(data: impl AsRef<[u8]>) -> String {
    Sha256::digest(data.as_ref())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Where the file of the correction named `key` goes, by the rules of the format.
fn path_of(dir: &Path, key: &str) -> PathBuf {
    dir.join("corrections")
        .join("v1")
        .join(&key[..2])
        .join(format!("{key}.json"))
}

/// The key of the first correction of the commit, by the rules of the format.
fn first_key() -> String {
    sha256_hex(format!("commit\n{COMMIT}\nfirst"))
}

fn text_of(path: &Path) -> String {
    fs::read_to_string(path).expect("the file is readable text")
}

fn place(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a directory")).expect("created");
    fs::write(path, text).expect("placed");
}

fn agent_run() -> SeenRun {
    let session = SessionId::try_from("sess_01").expect("valid");
    let agent = AgentId::try_from("agent_01").expect("valid");
    SeenRun::new(session, SeenPlace::Agent(agent))
}

fn main_run() -> SeenRun {
    let session = SessionId::try_from("sess_01").expect("valid");
    SeenRun::new(session, SeenPlace::Main)
}

fn commit() -> CommitHash {
    CommitHash::from_object(ObjectHash::try_from(COMMIT).expect("a valid hash"))
}

/// A ledger with the one sighting of the agent run that names the commit.
fn ledger_with_sighting(name: &str) -> (PathBuf, FileLedger) {
    let dir = fresh_dir(name);
    let files = FileLedger::open(&dir).expect("opened");
    let short = ShortHash::try_from(&COMMIT[..7]).expect("a short hash");
    let lookup = HashLookup::new(short, vec![Candidate::Commit(commit())]).expect("a prefix");
    let call = SightedCall::Identified {
        id: ToolCallId::try_from("toolu_01").expect("valid"),
        end: CallEnd::Succeeded(vec![Printed::Answered(lookup)]),
        span: CallSpan::NoMark,
    };
    let content = SightingContent::new(agent_run(), call);
    let sighting = CommitSighting::new(Timestamp::from_unix_nanos(MADE_AT), content);
    files
        .put_sighting(&sighting, &adapter())
        .expect("the sighting is kept");
    (dir, files)
}

/// The correction a command would admit now: it reads every call, sighting and
/// correction.
fn admit(dir: &Path, files: &FileLedger, run: SeenRun, says: Says) -> AdmittedCorrection {
    let calls = open(dir)
        .expect("opened")
        .calls(&Scope::All)
        .expect("the calls are read");
    let (sightings, _) = read_sightings(files).expect("the sightings are read");
    let (corrections, _) = read_corrections(files).expect("the corrections are read");
    let object = ObjectHash::try_from(COMMIT).expect("a valid hash");
    AdmittedCorrection::of(
        Proposal::new(object, run, says),
        Timestamp::from_unix_nanos(MADE_AT),
        &calls,
        &sightings,
        &corrections,
    )
    .expect("the correction is accepted")
}

fn the_only<T>(mut items: Vec<T>) -> T {
    assert_eq!(items.len(), 1, "exactly one expected");
    items.remove(0)
}

/// The corrections the ledger holds, read with no damaged file.
fn kept_in(files: &FileLedger) -> Vec<KeptCorrection> {
    let (kept, damaged) = files.corrections().expect("read").into_parts();
    assert!(damaged.is_empty(), "{damaged:?}");
    kept
}

// ---- writing --------------------------------------------------------------------

#[test]
fn the_first_correction_of_a_commit_is_the_golden_file_under_the_name_of_its_commit() {
    let (dir, files) = ledger_with_sighting("first");
    let admitted = admit(&dir, &files, agent_run(), Says::Made);
    assert_eq!(admitted.correction().after(), None);
    assert_eq!(
        files.put_correction(&admitted, &adapter()).expect("put"),
        PutOutcome::Created
    );
    let path = path_of(&dir, &first_key());
    assert_eq!(text_of(&path), FIRST);
    // The only file the write made under the directory of corrections.
    let only = the_only(
        fs::read_dir(path.parent().expect("a directory"))
            .expect("listed")
            .collect(),
    );
    assert_eq!(only.expect("an entry").path(), path);

    let kept = the_only(kept_in(&files));
    assert_eq!(kept.key().to_hex(), first_key());
    assert_eq!(kept.correction().commit(), &commit());
    assert_eq!(kept.correction().after(), None);
    assert_eq!(kept.correction().run(), &agent_run());
    assert_eq!(kept.correction().says(), Says::Made);
    assert_eq!(
        kept.correction().made_at(),
        Timestamp::from_unix_nanos(MADE_AT)
    );
}

#[test]
fn a_correction_that_follows_another_is_read_from_the_golden_file_under_its_name() {
    let dir = fresh_dir("after");
    let files = FileLedger::open(&dir).expect("opened");
    let name = sha256_hex(format!("commit\n{COMMIT}\n{AFTER_KEY}"));
    place(&path_of(&dir, &name), AFTER);

    let kept = the_only(kept_in(&files));
    assert_eq!(kept.key().to_hex(), name);
    assert_eq!(
        kept.correction().after().map(CorrectionKey::to_hex),
        Some(AFTER_KEY.to_owned())
    );
    assert_eq!(kept.correction().run(), &main_run());
    assert_eq!(kept.correction().says(), Says::NotMade);
    assert_eq!(
        kept.correction().made_at(),
        Timestamp::from_unix_nanos(1_700_000_100_000_000_000)
    );
    // It follows a correction that is not kept: the corrections are not a chain.
    let Err(broken) = Corrections::new(vec![kept]) else {
        panic!("a chain that follows none kept is broken");
    };
    let message = broken.to_string();
    assert!(message.contains(&name), "{message}");
}

#[test]
fn a_correction_is_kept_after_the_last_one_and_the_corrections_are_read_in_their_chain() {
    let (dir, files) = ledger_with_sighting("chain");
    let first = admit(&dir, &files, agent_run(), Says::Made);
    assert_eq!(
        files.put_correction(&first, &adapter()).expect("put"),
        PutOutcome::Created
    );
    let second = admit(&dir, &files, agent_run(), Says::NotMade);
    let after = second.correction().after().map(CorrectionKey::to_hex);
    assert_eq!(after, Some(first_key()));
    assert_eq!(
        files.put_correction(&second, &adapter()).expect("put"),
        PutOutcome::Created
    );

    let (chain, damaged) = read_corrections(&files).expect("one chain");
    assert!(damaged.is_empty());
    let kept = chain.chain(&commit());
    assert_eq!(kept.len(), 2);
    assert_eq!(kept[0].key().to_hex(), first_key());
    assert_eq!(kept[1].correction().says(), Says::NotMade);
    let expected = sha256_hex(format!("commit\n{COMMIT}\n{}", first_key()));
    assert_eq!(kept[1].key().to_hex(), expected);
    assert!(path_of(&dir, &expected).is_file());
    // What was written first is as it was.
    assert_eq!(text_of(&path_of(&dir, &first_key())), FIRST);
}

#[test]
fn a_second_correction_after_the_same_one_is_returned_the_first_and_writes_nothing() {
    let (dir, files) = ledger_with_sighting("exists");
    // Both were admitted when the commit had no correction.
    let made = admit(&dir, &files, agent_run(), Says::Made);
    let not_made = admit(&dir, &files, agent_run(), Says::NotMade);
    assert_eq!(
        files.put_correction(&made, &adapter()).expect("put"),
        PutOutcome::Created
    );

    let outcome = files.put_correction(&not_made, &adapter()).expect("put");
    let PutOutcome::Exists(first) = outcome else {
        panic!("the name is taken: {outcome:?}");
    };
    assert_eq!(first.correction().says(), Says::Made);
    assert_eq!(first.key().to_hex(), first_key());
    assert_eq!(text_of(&path_of(&dir, &first_key())), FIRST);
    // The same correction put again is returned the same way, and the store does
    // not compare: the use case does.
    assert_eq!(made.against(&first), Ok(()));
    assert!(not_made.against(&first).is_err());
    assert_eq!(kept_in(&files).len(), 1);
}

#[test]
fn of_two_writers_at_once_one_creates_the_correction_and_the_other_is_returned_it() {
    for round in 0..5 {
        let (dir, files) = ledger_with_sighting(&format!("at_once_{round}"));
        let made = admit(&dir, &files, agent_run(), Says::Made);
        let not_made = admit(&dir, &files, agent_run(), Says::NotMade);
        let barrier = Barrier::new(2);
        let outcomes: Vec<PutOutcome<KeptCorrection>> = std::thread::scope(|scope| {
            let writers: Vec<_> = [&made, &not_made]
                .into_iter()
                .map(|admitted| {
                    let (files, barrier) = (&files, &barrier);
                    scope.spawn(move || {
                        barrier.wait();
                        files.put_correction(admitted, &adapter()).expect("put")
                    })
                })
                .collect();
            writers
                .into_iter()
                .map(|writer| writer.join().expect("the writer finished"))
                .collect()
        });
        let created = outcomes
            .iter()
            .filter(|outcome| matches!(outcome, PutOutcome::Created))
            .count();
        assert_eq!(created, 1, "round {round}: {outcomes:?}");
        let kept = the_only(kept_in(&files));
        // The one a writer was returned is the one that is kept.
        for outcome in &outcomes {
            if let PutOutcome::Exists(first) = outcome {
                assert_eq!(first, &kept);
            }
        }
    }
}

// ---- reading --------------------------------------------------------------------

#[test]
fn a_ledger_that_has_no_correction_has_none_and_reading_makes_no_directory() {
    let dir = fresh_dir("none");
    let files = FileLedger::open(&dir).expect("opened");
    assert_eq!(kept_in(&files), Vec::new());
    assert!(!dir.join("corrections").exists());
}

#[test]
fn a_temporary_file_is_skipped_and_every_other_stray_entry_is_reported() {
    let dir = fresh_dir("stray");
    let files = FileLedger::open(&dir).expect("opened");
    let name = first_key();
    place(&path_of(&dir, &name), FIRST);
    let group = path_of(&dir, &name)
        .parent()
        .expect("a directory")
        .to_path_buf();

    place(&group.join(".tmp-in-flight"), "half a file");
    assert_eq!(kept_in(&files).len(), 1);

    for (what, stray) in [
        ("a file of another name", group.join("notes.txt")),
        (
            "a file where a directory is",
            dir.join("corrections").join("v1").join("stray.json"),
        ),
    ] {
        place(&stray, "{}");
        assert!(
            matches!(files.corrections(), Err(StoreError::Unreadable { .. })),
            "{what}"
        );
        fs::remove_file(&stray).expect("removed");
        assert_eq!(kept_in(&files).len(), 1, "{what}");
    }

    // The files of a file manager are passed over, whatever they are named for.
    for name in [".DS_Store", "._shadow", "Thumbs.db"] {
        place(&group.join(name), "\0");
        place(&dir.join("corrections").join("v1").join(name), "\0");
    }
    assert_eq!(kept_in(&files).len(), 1);
}

#[test]
fn a_file_that_is_not_under_the_name_of_what_it_holds_or_is_not_valid_is_reported() {
    let wrong_name = "c".repeat(64);
    let cases = [
        ("another name", wrong_name.clone(), FIRST.to_owned()),
        (
            "another version",
            first_key(),
            FIRST.replace(r#""v":1"#, r#""v":2"#),
        ),
        (
            "a member that is not listed",
            first_key(),
            FIRST.replace(r#""says":"made""#, r#""says":"made","by":"x""#),
        ),
        (
            "a member that is missing",
            first_key(),
            FIRST.replace(r#""follows":"first","#, ""),
        ),
        (
            "a null for the form",
            first_key(),
            FIRST.replace(r#""follows":"first""#, r#""follows":null"#),
        ),
        (
            "a hash that is short",
            first_key(),
            FIRST.replace(COMMIT, &COMMIT[..7]),
        ),
        (
            "a key that is not a key",
            first_key(),
            FIRST.replace(r#""follows":"first""#, r#""follows":{"after":"zz"}"#),
        ),
        ("a cut off file", first_key(), FIRST[..40].to_owned()),
    ];
    assert_eq!(cases.len(), 8);
    for (index, (what, name, text)) in cases.into_iter().enumerate() {
        let dir = fresh_dir(&format!("invalid_{index}"));
        let files = FileLedger::open(&dir).expect("opened");
        place(&path_of(&dir, &name), &text);
        // The file costs the one correction it holds, and is told beside what
        // was read; it is not an error that stops the read.
        let read = files.corrections().expect("the read goes on");
        assert!(read.items().is_empty(), "{what}");
        let damaged = read.damaged().files();
        assert_eq!(damaged.len(), 1, "{what}: {damaged:?}");
        assert_eq!(
            damaged[0].location(),
            format!("corrections/v1/{}/{name}.json", &name[..2]),
            "{what}"
        );
        assert!(!damaged[0].reason().is_empty(), "{what}");
    }
}

#[test]
fn the_name_of_a_correction_follows_from_its_commit_and_what_it_follows_alone() {
    // The same words after another correction are another name, and what is said
    // and when are not in it.
    let (dir, files) = ledger_with_sighting("names");
    let made = admit(&dir, &files, agent_run(), Says::Made);
    assert_eq!(
        files.put_correction(&made, &adapter()).expect("put"),
        PutOutcome::Created
    );
    let again = admit(&dir, &files, agent_run(), Says::Made);
    assert_eq!(
        files.put_correction(&again, &adapter()).expect("put"),
        PutOutcome::Created
    );
    let names: Vec<String> = read_corrections(&files)
        .expect("one chain")
        .0
        .chain(&commit())
        .iter()
        .map(|kept| kept.key().to_hex())
        .collect();
    let second = sha256_hex(format!("commit\n{COMMIT}\n{}", first_key()));
    assert_eq!(names, vec![first_key(), second]);
}
