//! The marks and the commit sightings of the hooks over a real directory: what
//! is written and under which name, what is read back, what is refused, and what
//! is kept.
//!
//! The expected names and bytes are written here by hand from the rules of the
//! format and from the golden files in `tests/golden/`, never made with the code
//! under test.

use std::fs;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::sync::Barrier;

use serde::Deserialize;
use serde_json::Value;
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};

use tokenprobe_core::app::hook::read_sightings;
use tokenprobe_core::app::ports::hook::{MarkStore, SightingRecord, SightingStore};
use tokenprobe_core::app::ports::{
    AdapterId, DifferingLog, Envelope, FactStore, InputDigest, PutOutcome, StoreError,
    UnreadableInput, UnreadableLog,
};
use tokenprobe_core::domain::commit::{
    Candidate, CommitHash, EntryKind, HashLookup, JournalEntry, ObjectHash, ShortHash,
};
use tokenprobe_core::domain::compare::Comparison;
use tokenprobe_core::domain::ids::{AgentId, SessionId, ToolCallId};
use tokenprobe_core::domain::journal::{
    HeadMarks, JournalId, JournalMark, JournalPlace, JournalSpans, KeptOutcome, Lost,
    MarkedOutcome, NoPositionAtMark, NotRead, NowState, Position,
};
use tokenprobe_core::domain::link::links::Differing;
use tokenprobe_core::domain::link::sighting::{
    CallEnd, CallKey, CallSpan, CommitSighting, HeadMark, MarkField, Printed, SightedCall,
    SightingContent, SightingField,
};
use tokenprobe_core::domain::nonempty::NonEmpty;
use tokenprobe_core::domain::observation::{SeenPlace, SeenRun};
use tokenprobe_core::domain::time::Timestamp;
use tokenprobe_core::infra::fact_store::files::FileLedger;

// ---- the golden files ---------------------------------------------------------

const MARK: &str = include_str!("golden/mark-v1.json");
const MARK_APART: &str = include_str!("golden/mark-apart-v1.json");
const NO_MARK: &str = include_str!("golden/sighting-no-mark-v1.json");
const MARK_ELSEWHERE: &str = include_str!("golden/sighting-mark-elsewhere-v1.json");
const REPOSITORY_UNREAD: &str = include_str!("golden/sighting-repository-unread-v1.json");
const JOURNALS: &str = include_str!("golden/sighting-journals-v1.json");
const UNIDENTIFIED: &str = include_str!("golden/sighting-unidentified-v1.json");
const SIGHTING_APART: &str = include_str!("golden/sighting-apart-v1.json");

/// When the hook looked, in the sightings the golden files hold.
const SEEN_AT: i64 = 1_700_000_000_000_000_000;

// ---- helpers --------------------------------------------------------------------

/// A fresh, empty directory for the test `name`.
fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("hook_store")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory is removed");
    }
    fs::create_dir_all(&dir).expect("the directory is created");
    dir
}

/// A ledger opened in a fresh directory for the test `name`.
fn opened(name: &str) -> (PathBuf, FileLedger) {
    let dir = fresh_dir(name);
    let ledger = FileLedger::open(&dir).expect("opened");
    (dir, ledger)
}

fn adapter() -> AdapterId {
    AdapterId::new("hook-reader", "1.0.0").expect("a valid adapter")
}

fn sha256_hex(data: impl AsRef<[u8]>) -> String {
    Sha256::digest(data.as_ref())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn repeated(character: char, times: usize) -> String {
    character.to_string().repeat(times)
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

fn text_of(path: &Path) -> String {
    fs::read_to_string(path).expect("the file is readable text")
}

fn json_of(path: &Path) -> Value {
    serde_json::from_str(&text_of(path)).expect("the file is JSON")
}

fn the_only<T>(mut items: Vec<T>) -> T {
    assert_eq!(items.len(), 1, "exactly one expected");
    items.remove(0)
}

/// Puts `text` at `path`, with the directories above it.
fn place(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("a directory")).expect("created");
    fs::write(path, text).expect("placed");
}

/// `text` with the first `from` written as `to`; `from` has to be in it, so a
/// case that changes nothing is a failure of the test.
fn replaced(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "the text has {from}");
    text.replacen(from, to, 1)
}

/// The text of the member `content` of a file, as the file holds it.
fn content_of(text: &str) -> String {
    #[derive(Deserialize)]
    struct Holder<'a> {
        #[serde(borrow)]
        content: &'a RawValue,
    }
    let holder: Holder<'_> = serde_json::from_str(text).expect("a file with a content");
    holder.content.get().to_owned()
}

/// The text of the member `journals` of a file, as the file holds it.
fn journals_of(text: &str) -> String {
    #[derive(Deserialize)]
    struct Holder<'a> {
        #[serde(borrow)]
        journals: &'a RawValue,
    }
    let holder: Holder<'_> = serde_json::from_str(text).expect("a file with journals");
    holder.journals.get().to_owned()
}

fn assert_unreadable<T: std::fmt::Debug>(result: Result<T, StoreError>, case: &str) {
    match result {
        Err(StoreError::Unreadable { .. }) => {}
        other => panic!("{case}: expected an unreadable file, got {other:?}"),
    }
}

/// The sightings the ledger holds, read with no damaged file.
fn sightings_of(ledger: &FileLedger) -> Vec<SightingRecord> {
    let (records, damaged) = ledger.sightings().expect("read").into_parts();
    assert!(damaged.is_empty(), "{damaged:?}");
    records
}

/// What the read of the sightings makes of damaged files: it goes on, reads
/// `readable` sightings and tells `damaged` files beside them, each with a reason
/// (ADR-85).
fn assert_damaged(ledger: &FileLedger, readable: usize, damaged: u64, case: &str) {
    let read = ledger
        .sightings()
        .unwrap_or_else(|error| panic!("{case}: the read stopped: {error:?}"));
    assert_eq!(read.items().len(), readable, "{case}");
    assert_eq!(read.damaged().count(), damaged, "{case}");
    for file in read.damaged().files() {
        assert!(file.location().starts_with("sightings/v1/"), "{case}");
        assert!(!file.reason().is_empty(), "{case}");
    }
}

/// Runs `work` in `threads` threads that start together.
fn at_once<T: Send>(threads: usize, work: impl Fn() -> T + Sync) -> Vec<T> {
    let barrier = Barrier::new(threads);
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    barrier.wait();
                    work()
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().expect("the thread did not panic"))
            .collect()
    })
}

// ---- the names, by the rules of the format ----------------------------------------

fn marks_root(dir: &Path) -> PathBuf {
    dir.join("marks").join("v1")
}

fn sightings_root(dir: &Path) -> PathBuf {
    dir.join("sightings").join("v1")
}

/// Where the first document of `digest` goes under `root`.
fn first_path(root: &Path, digest: &str) -> PathBuf {
    root.join("first")
        .join(&digest[..2])
        .join(format!("{digest}.json"))
}

/// Where the later document `own` of the first one `owner` goes under `root`.
fn apart_path(root: &Path, owner: &str, own: &str) -> PathBuf {
    root.join("apart").join(owner).join(format!("{own}.json"))
}

/// The digest that names the mark of the call `call` of the session `sess_01`:
/// the SHA-256 of the session, a line break and the call.
fn key_digest(call: &str) -> String {
    sha256_hex(format!("sess_01\n{call}"))
}

fn mark_path(dir: &Path, call: &str) -> PathBuf {
    first_path(&marks_root(dir), &key_digest(call))
}

/// The digest that names the sightings of the call `call` of the session
/// `sess_01`: the SHA-256 of `call`, a line break and the text of the key.
fn call_identity(call: &str) -> String {
    sha256_hex(format!("call\nsess_01\n{call}"))
}

fn identified_path(dir: &Path, call: &str) -> PathBuf {
    first_path(&sightings_root(dir), &call_identity(call))
}

/// The digest that names the sightings with no id of the call, one of which is
/// held by the file `text`: the SHA-256 of `content`, a line break and the bytes
/// of its content.
fn content_identity(text: &str) -> String {
    sha256_hex(format!("content\n{}", content_of(text)))
}

fn unidentified_path(dir: &Path, text: &str) -> PathBuf {
    first_path(&sightings_root(dir), &content_identity(text))
}

// ---- the values -------------------------------------------------------------------

fn journal(character: char) -> JournalId {
    JournalId::from_hex(&repeated(character, 64)).expect("a journal id")
}

fn object(character: char) -> ObjectHash {
    object_named(&repeated(character, 40))
}

fn object_named(text: &str) -> ObjectHash {
    ObjectHash::try_from(text).expect("an object hash")
}

fn commit(character: char) -> CommitHash {
    CommitHash::from_object(object(character))
}

fn short(text: &str) -> ShortHash {
    ShortHash::try_from(text).expect("a short hash")
}

fn session() -> SessionId {
    SessionId::try_from("sess_01").expect("a session id")
}

fn tool(text: &str) -> ToolCallId {
    ToolCallId::try_from(text).expect("a tool call id")
}

fn key(call: &str) -> CallKey {
    CallKey::new(session(), tool(call))
}

fn place_of(number: u64) -> JournalPlace {
    JournalPlace::new(NonZeroU64::new(number).expect("a place is 1 or more"))
}

/// An entry that is neither an amend nor a move: HEAD moved from `old` (none for
/// the first entry) to `new`.
fn other(old: Option<char>, new: char) -> JournalEntry {
    let old = old.map(commit);
    JournalEntry::new(commit(new), EntryKind::Other { old })
}

/// An entry that only moved HEAD to a commit that was there.
fn moved(old: Option<char>, new: char) -> JournalEntry {
    let old = old.map(commit);
    JournalEntry::new(commit(new), EntryKind::Moved { old })
}

fn amend(replaced: char, new: char) -> JournalEntry {
    let replaced = commit(replaced);
    JournalEntry::new(commit(new), EntryKind::Amend { replaced })
}

fn kept_at(number: u64, newest: JournalEntry) -> JournalMark {
    JournalMark::Kept(Position::new(place_of(number), newest))
}

fn no_position(why: NoPositionAtMark) -> JournalMark {
    JournalMark::NoPosition(why)
}

/// The mark of the call `call`, with these marks of the journals.
fn mark_of(call: &str, journals: Vec<(JournalId, JournalMark)>) -> HeadMark {
    let journals = NonEmpty::new(journals).expect("a journal");
    HeadMark::new(key(call), HeadMarks::new(journals).expect("each once"))
}

/// The mark of the golden file: three journals, the first one at `first`.
fn marks_with(call: &str, first: JournalMark) -> HeadMark {
    mark_of(
        call,
        vec![
            (journal('a'), first),
            (journal('b'), kept_at(1, other(None, '3'))),
            (journal('c'), no_position(NoPositionAtMark::Off)),
        ],
    )
}

fn golden_mark() -> HeadMark {
    marks_with("toolu_01", kept_at(3, other(Some('1'), '2')))
}

/// The mark set apart in the golden file: the first journal stood further on.
fn golden_mark_apart() -> HeadMark {
    marks_with("toolu_01", kept_at(4, amend('2', '4')))
}

fn the_run(place: SeenPlace) -> SeenRun {
    SeenRun::new(session(), place)
}

/// A sighting seen at `seen_at`, in the main run, of the call `call` that ended
/// as `end` and said `span`.
fn identified(seen_at: i64, call: &str, end: CallEnd, span: CallSpan) -> CommitSighting {
    let call = SightedCall::Identified {
        id: tool(call),
        end,
        span,
    };
    CommitSighting::new(
        Timestamp::from_unix_nanos(seen_at),
        SightingContent::new(the_run(SeenPlace::Main), call),
    )
}

fn unanswered() -> Printed {
    Printed::Unanswered(short("abcd123"))
}

fn golden_no_mark() -> CommitSighting {
    let end = CallEnd::Succeeded(vec![unanswered()]);
    identified(SEEN_AT, "toolu_01", end, CallSpan::NoMark)
}

fn golden_mark_elsewhere() -> CommitSighting {
    let end = CallEnd::Succeeded(vec![]);
    identified(SEEN_AT, "toolu_01", end, CallSpan::MarkElsewhere)
}

fn golden_repository_unread() -> CommitSighting {
    identified(
        SEEN_AT,
        "toolu_01",
        CallEnd::Failed,
        CallSpan::RepositoryUnread,
    )
}

/// What the journals said in the golden file: one that held its position and had
/// two entries added, one that lost it, one that had none, and two with no mark.
fn golden_spans() -> JournalSpans {
    let added = KeptOutcome::Added(vec![amend('3', '4'), moved(Some('4'), '2')]);
    let lost = KeptOutcome::NotRead(NotRead::Lost(Lost::TooShort));
    let marked = NonEmpty::new(vec![
        (
            journal('a'),
            MarkedOutcome::Kept {
                at: place_of(3),
                outcome: added,
            },
        ),
        (
            journal('b'),
            MarkedOutcome::Kept {
                at: place_of(5),
                outcome: lost,
            },
        ),
        (
            journal('c'),
            MarkedOutcome::NoPosition(NoPositionAtMark::Off),
        ),
    ])
    .expect("a marked journal");
    let unmarked = vec![
        (journal('d'), NowState::On),
        (journal('e'), NowState::Unreadable),
    ];
    JournalSpans::restore(marked, unmarked).expect("each journal once")
}

fn golden_journals() -> CommitSighting {
    let other_object = object_named(&format!("2222222{}", repeated('3', 33)));
    let answer = HashLookup::new(
        short("2222222"),
        vec![
            Candidate::Commit(commit('2')),
            Candidate::Other(other_object),
        ],
    )
    .expect("candidates that begin with the short hash");
    let end = CallEnd::Succeeded(vec![Printed::Answered(answer), unanswered()]);
    identified(SEEN_AT, "toolu_01", end, CallSpan::Journals(golden_spans()))
}

fn golden_unidentified() -> CommitSighting {
    let agent = SeenPlace::Agent(AgentId::try_from("agent_a").expect("an agent id"));
    let call = SightedCall::Unidentified {
        end: CallEnd::Failed,
    };
    CommitSighting::new(
        Timestamp::from_unix_nanos(SEEN_AT),
        SightingContent::new(the_run(agent), call),
    )
}

/// The sighting set apart in the golden file, of the call of `golden_no_mark`.
fn golden_apart() -> CommitSighting {
    identified(
        SEEN_AT + 5_000_000_000,
        "toolu_01",
        CallEnd::Failed,
        CallSpan::RepositoryUnread,
    )
}

fn fields_of(comparison: Comparison<SightingField>) -> NonEmpty<SightingField> {
    match comparison {
        Comparison::Differs(fields) => fields.fields().clone(),
        Comparison::Same => panic!("the sightings were expected to differ"),
    }
}

fn mark_fields_of(comparison: Comparison<MarkField>) -> NonEmpty<MarkField> {
    match comparison {
        Comparison::Differs(fields) => fields.fields().clone(),
        Comparison::Same => panic!("the marks were expected to differ"),
    }
}

// ---- marks ------------------------------------------------------------------------

#[test]
fn opening_makes_no_place_for_marks_and_sightings_and_reading_there_finds_nothing() {
    let (dir, ledger) = opened("open");
    assert!(!dir.join("marks").exists());
    assert!(!dir.join("sightings").exists());

    assert_eq!(ledger.mark(&key("toolu_01")).expect("looked for"), None);
    assert!(sightings_of(&ledger).is_empty());

    // Reading made none either, and the first write of each makes its own.
    assert!(!dir.join("marks").exists());
    assert!(!dir.join("sightings").exists());
    ledger.put_mark(&golden_mark(), &adapter()).expect("put");
    assert!(marks_root(&dir).is_dir());
    assert!(!dir.join("sightings").exists());
    ledger
        .put_sighting(&golden_no_mark(), &adapter())
        .expect("put");
    assert!(sightings_root(&dir).is_dir());
}

#[test]
fn a_file_where_a_directory_of_the_layout_should_be_is_unreadable() {
    let (dir, ledger) = opened("file_for_directory");
    place(&marks_root(&dir).join("first"), "not a directory");
    assert_unreadable(ledger.mark(&key("toolu_01")), "a file for the first marks");
}

#[test]
fn a_mark_is_one_file_named_from_its_key_and_is_read_back() {
    let (dir, ledger) = opened("mark_layout");
    let mark = golden_mark();

    let outcome = ledger.put_mark(&mark, &adapter()).expect("put");

    assert_eq!(outcome, PutOutcome::Created);
    let file = mark_path(&dir, "toolu_01");
    assert_eq!(files_under(&marks_root(&dir)), vec![file.clone()]);
    assert_eq!(ledger.mark(mark.key()).expect("read"), Some(mark));
    assert_eq!(ledger.mark(&key("toolu_02")).expect("looked for"), None);
    let stored = json_of(&file);
    assert_eq!(stored["v"], 1);
    assert_eq!(stored["adapter"]["name"], "hook-reader");
    assert_eq!(stored["adapter"]["version"], "1.0.0");
    assert_eq!(stored["key"]["session_id"], "sess_01");
    assert_eq!(stored["key"]["tool_call_id"], "toolu_01");
}

#[test]
fn a_second_mark_of_a_key_is_not_stored_and_the_first_one_is_returned() {
    let (dir, ledger) = opened("mark_twice");
    ledger
        .put_mark(&golden_mark(), &adapter())
        .expect("put the first");
    let file = mark_path(&dir, "toolu_01");
    let before = fs::read(&file).expect("read");

    let outcome = ledger
        .put_mark(&golden_mark_apart(), &adapter())
        .expect("put the second");

    assert_eq!(outcome, PutOutcome::Exists(golden_mark()));
    assert_eq!(files_under(&marks_root(&dir)), vec![file.clone()]);
    assert_eq!(fs::read(&file).expect("read"), before);
    assert_eq!(
        ledger.mark(&key("toolu_01")).expect("read"),
        Some(golden_mark())
    );
}

#[test]
fn a_mark_set_apart_is_kept_whole_beside_the_first_which_stays_as_it_was() {
    let (dir, ledger) = opened("mark_apart");
    ledger
        .put_mark(&golden_mark(), &adapter())
        .expect("put the first");
    let first_file = mark_path(&dir, "toolu_01");
    let before = fs::read(&first_file).expect("read");
    let fields = mark_fields_of(golden_mark().compare(&golden_mark_apart()));

    ledger
        .set_mark_apart(&golden_mark_apart(), &adapter(), &fields)
        .expect("set apart");

    let files = files_under(&marks_root(&dir));
    assert_eq!(files.len(), 2);
    assert_eq!(fs::read(&first_file).expect("read"), before);
    let apart_file = files
        .into_iter()
        .find(|file| *file != first_file)
        .expect("the file set apart");
    // It is named by the digest of the bytes of its journals, in the directory of
    // the digest of its key.
    let named = apart_path(
        &marks_root(&dir),
        &key_digest("toolu_01"),
        &sha256_hex(journals_of(&text_of(&apart_file))),
    );
    assert_eq!(apart_file, named);
    let kept = json_of(&apart_file);
    assert_eq!(kept["key"]["tool_call_id"], "toolu_01");
    let expected = serde_json::json!([{"journal": repeated('a', 64)}]);
    assert_eq!(kept["differing_fields"], expected);
    assert_eq!(kept["journals"][0]["mark"]["position"]["newest_at"], 4);
    assert_eq!(
        ledger.mark(&key("toolu_01")).expect("read"),
        Some(golden_mark())
    );
}

#[test]
fn a_mark_set_apart_names_the_journals_it_differs_in_in_the_order_of_the_comparison() {
    let (dir, ledger) = opened("mark_apart_fields");
    ledger
        .put_mark(&golden_mark(), &adapter())
        .expect("put the first");
    // A later mark of the key that differs from the first in two journals.
    let later = mark_of(
        "toolu_01",
        vec![
            (journal('a'), kept_at(4, amend('2', '4'))),
            (journal('b'), kept_at(1, other(None, '3'))),
            (journal('c'), kept_at(2, other(None, '4'))),
        ],
    );
    let fields = mark_fields_of(golden_mark().compare(&later));
    assert_eq!(
        fields.as_slice(),
        &[
            MarkField::Journal(journal('a')),
            MarkField::Journal(journal('c'))
        ]
    );

    ledger
        .set_mark_apart(&later, &adapter(), &fields)
        .expect("set apart");

    let apart_file = files_under(&marks_root(&dir))
        .into_iter()
        .find(|file| *file != mark_path(&dir, "toolu_01"))
        .expect("the file set apart");
    assert_eq!(
        json_of(&apart_file)["differing_fields"],
        serde_json::json!([
            {"journal": repeated('a', 64)},
            {"journal": repeated('c', 64)}
        ])
    );
}

#[test]
fn the_same_mark_set_apart_twice_is_one_file() {
    let (dir, ledger) = opened("mark_apart_twice");
    ledger
        .put_mark(&golden_mark(), &adapter())
        .expect("put the first");
    let fields = mark_fields_of(golden_mark().compare(&golden_mark_apart()));

    for _ in 0..2 {
        ledger
            .set_mark_apart(&golden_mark_apart(), &adapter(), &fields)
            .expect("set apart");
    }

    assert_eq!(files_under(&marks_root(&dir)).len(), 2);
}

#[test]
fn a_mark_set_apart_for_a_key_with_no_first_mark_is_refused_and_nothing_is_written() {
    let (dir, ledger) = opened("mark_no_first");
    let fields = mark_fields_of(golden_mark().compare(&golden_mark_apart()));

    let result = ledger.set_mark_apart(&golden_mark_apart(), &adapter(), &fields);

    match result {
        Err(StoreError::NoFirst { location }) => {
            assert_eq!(location, mark_path(&dir, "toolu_01").display().to_string());
        }
        other => panic!("expected NoFirst, got {other:?}"),
    }
    // Not a file, and not a directory for one: opening made none, and the refusal
    // made none.
    assert!(!dir.join("marks").exists());
}

#[test]
fn looking_for_a_mark_says_none_a_mark_or_that_the_name_is_not_a_file() {
    let (dir, ledger) = opened("mark_names");
    assert_eq!(ledger.mark(&key("toolu_01")).expect("looked for"), None);
    ledger
        .put_mark(&golden_mark(), &adapter())
        .expect("put the first");
    assert_eq!(
        ledger.mark(&key("toolu_01")).expect("read"),
        Some(golden_mark())
    );

    // A directory under the name of another key's mark.
    let as_directory = mark_path(&dir, "toolu_02");
    fs::create_dir_all(&as_directory).expect("created");
    assert_unreadable(ledger.mark(&key("toolu_02")), "a directory");

    // A symlink under the name of a third one's: even one that points at a mark.
    #[cfg(unix)]
    {
        let as_link = mark_path(&dir, "toolu_03");
        fs::create_dir_all(as_link.parent().expect("a directory")).expect("created");
        std::os::unix::fs::symlink(mark_path(&dir, "toolu_01"), &as_link).expect("linked");
        assert_unreadable(ledger.mark(&key("toolu_03")), "a symlink");
    }
}

// ---- sightings --------------------------------------------------------------------

#[test]
fn a_sighting_is_one_file_named_from_its_identity_and_is_read_back() {
    let (dir, ledger) = opened("sighting_layout");
    let by_call = golden_no_mark();
    let by_content = golden_unidentified();

    for sighting in [&by_call, &by_content] {
        let outcome = ledger.put_sighting(sighting, &adapter()).expect("put");
        assert_eq!(outcome, PutOutcome::Created);
    }

    let by_call_file = identified_path(&dir, "toolu_01");
    let by_content_file = unidentified_path(&dir, UNIDENTIFIED);
    let mut expected = vec![by_call_file.clone(), by_content_file.clone()];
    expected.sort();
    assert_eq!(files_under(&sightings_root(&dir)), expected);
    // The first of each is read back, in the order of the names.
    let mut by_name = vec![
        (by_call_file, by_call.clone()),
        (by_content_file, by_content.clone()),
    ];
    by_name.sort_by(|left, right| left.0.cmp(&right.0));
    let expected: Vec<_> = by_name
        .into_iter()
        .map(|(_, sighting)| SightingRecord::new(sighting, vec![]))
        .collect();
    assert_eq!(sightings_of(&ledger), expected);
}

#[test]
fn a_sighting_identified_by_its_content_seen_again_later_is_not_stored_again() {
    let (dir, ledger) = opened("sighting_by_content_twice");
    let first = golden_unidentified();
    let later = CommitSighting::new(
        Timestamp::from_unix_nanos(SEEN_AT + 1),
        first.content().clone(),
    );
    ledger.put_sighting(&first, &adapter()).expect("put");

    let outcome = ledger.put_sighting(&later, &adapter()).expect("put again");

    assert_eq!(outcome, PutOutcome::Exists(first));
    assert_eq!(files_under(&sightings_root(&dir)).len(), 1);
}

#[test]
fn a_second_sighting_of_a_call_is_not_stored_and_the_first_one_is_returned() {
    let (dir, ledger) = opened("sighting_twice");
    ledger
        .put_sighting(&golden_no_mark(), &adapter())
        .expect("put");
    let file = identified_path(&dir, "toolu_01");
    let before = fs::read(&file).expect("read");

    let outcome = ledger
        .put_sighting(&golden_apart(), &adapter())
        .expect("put again");

    assert_eq!(outcome, PutOutcome::Exists(golden_no_mark()));
    assert_eq!(files_under(&sightings_root(&dir)), vec![file.clone()]);
    assert_eq!(fs::read(&file).expect("read"), before);
}

#[test]
fn a_sighting_set_apart_is_kept_whole_and_is_read_as_a_later_one_of_its_first() {
    let (dir, ledger) = opened("sighting_apart");
    ledger
        .put_sighting(&golden_no_mark(), &adapter())
        .expect("put");
    let first_file = identified_path(&dir, "toolu_01");
    let before = fs::read(&first_file).expect("read");
    let fields = fields_of(golden_no_mark().content().compare(golden_apart().content()));

    ledger
        .set_sighting_apart(&golden_apart(), &adapter(), &fields)
        .expect("set apart");

    // It is named by the digest of the bytes of its content, in the directory of
    // the digest of the identity of its first.
    let others: Vec<PathBuf> = files_under(&sightings_root(&dir))
        .into_iter()
        .filter(|file| *file != first_file)
        .collect();
    let apart_text = text_of(&the_only(others));
    let named = apart_path(
        &sightings_root(&dir),
        &call_identity("toolu_01"),
        &sha256_hex(content_of(&apart_text)),
    );
    assert_eq!(text_of(&named), apart_text);
    assert_eq!(fs::read(&first_file).expect("read"), before);
    assert_eq!(
        sightings_of(&ledger),
        vec![SightingRecord::new(golden_no_mark(), vec![golden_apart()])]
    );
}

#[test]
fn a_sighting_identified_by_its_content_set_apart_is_put_under_the_same_rule() {
    let (dir, ledger) = opened("sighting_by_content_apart");
    let first = golden_unidentified();
    ledger.put_sighting(&first, &adapter()).expect("put");
    let later = CommitSighting::new(
        Timestamp::from_unix_nanos(SEEN_AT + 1),
        first.content().clone(),
    );
    let fields = NonEmpty::new(vec![SightingField::End]).expect("a field");

    ledger
        .set_sighting_apart(&later, &adapter(), &fields)
        .expect("set apart");

    let named = apart_path(
        &sightings_root(&dir),
        &content_identity(UNIDENTIFIED),
        &sha256_hex(content_of(UNIDENTIFIED)),
    );
    assert!(named.is_file(), "{}", named.display());
    assert_eq!(
        sightings_of(&ledger),
        vec![SightingRecord::new(first, vec![later])]
    );
}

#[test]
fn the_same_sighting_set_apart_twice_is_one_file() {
    let (dir, ledger) = opened("sighting_apart_twice");
    ledger
        .put_sighting(&golden_no_mark(), &adapter())
        .expect("put");
    let fields = fields_of(golden_no_mark().content().compare(golden_apart().content()));

    for _ in 0..2 {
        ledger
            .set_sighting_apart(&golden_apart(), &adapter(), &fields)
            .expect("set apart");
    }

    assert_eq!(files_under(&sightings_root(&dir)).len(), 2);
}

#[test]
fn a_sighting_set_apart_for_an_identity_with_no_first_one_is_refused_and_nothing_is_written() {
    let (dir, ledger) = opened("sighting_no_first");
    let fields = fields_of(golden_no_mark().content().compare(golden_apart().content()));

    let result = ledger.set_sighting_apart(&golden_apart(), &adapter(), &fields);

    match result {
        Err(StoreError::NoFirst { location }) => {
            let first = identified_path(&dir, "toolu_01");
            assert_eq!(location, first.display().to_string());
        }
        other => panic!("expected NoFirst, got {other:?}"),
    }
    assert!(!dir.join("sightings").exists());
    // What was refused left the store readable.
    assert!(sightings_of(&ledger).is_empty());
}

#[test]
fn a_later_sighting_is_taken_by_the_use_case_that_reads_the_sightings_back() {
    let (_dir, ledger) = opened("sighting_read_back");
    ledger
        .put_sighting(&golden_no_mark(), &adapter())
        .expect("put");
    let fields = fields_of(golden_no_mark().content().compare(golden_apart().content()));
    ledger
        .set_sighting_apart(&golden_apart(), &adapter(), &fields)
        .expect("set apart");
    ledger
        .put_sighting(&golden_unidentified(), &adapter())
        .expect("put");

    let (kept, damaged) = read_sightings(&ledger).expect("read back");
    assert!(damaged.is_empty());

    // Two sightings, one of which differs in the end and the span from its later one.
    let differing: Vec<Differing> = kept
        .iter()
        .map(|claimed| claimed.kept().differing().clone())
        .collect();
    assert_eq!(differing.len(), 2);
    assert!(differing.contains(&Differing::NoneReceived));
    assert!(differing.contains(&Differing::Received(
        NonEmpty::new(vec![SightingField::End, SightingField::Span]).expect("two fields")
    )));
}

// ---- every value, written and read back ---------------------------------------------

/// The marks that hold each form of an entry, and each reason a journal kept no
/// position.
fn every_mark() -> Vec<HeadMark> {
    let entries = [
        amend('1', '2'),
        moved(Some('1'), '2'),
        moved(None, '2'),
        other(Some('1'), '2'),
        other(None, '2'),
    ];
    entries
        .into_iter()
        .enumerate()
        .map(|(number, entry)| {
            mark_of(
                &format!("toolu_{number}"),
                vec![
                    (journal('a'), kept_at(2, entry)),
                    (journal('b'), no_position(NoPositionAtMark::Off)),
                    (journal('c'), no_position(NoPositionAtMark::NoEntries)),
                    (journal('d'), no_position(NoPositionAtMark::Unreadable)),
                ],
            )
        })
        .collect()
}

/// What every form of the journals can have said.
fn every_spans() -> JournalSpans {
    let entries = vec![
        amend('3', '4'),
        moved(Some('4'), '2'),
        moved(None, '5'),
        other(Some('1'), '6'),
        other(None, '7'),
    ];
    let kept = |at, outcome| MarkedOutcome::Kept {
        at: place_of(at),
        outcome,
    };
    let not_read = KeptOutcome::NotRead;
    let marked = NonEmpty::new(vec![
        (journal('a'), kept(3, KeptOutcome::Added(entries))),
        (journal('b'), kept(1, KeptOutcome::Added(vec![]))),
        (
            journal('c'),
            kept(2, not_read(NotRead::Lost(Lost::TooShort))),
        ),
        (
            journal('d'),
            kept(2, not_read(NotRead::Lost(Lost::EntryDiffers))),
        ),
        (journal('e'), kept(2, not_read(NotRead::WorktreeGone))),
        (journal('f'), kept(2, not_read(NotRead::OffNow))),
        (journal('1'), kept(2, not_read(NotRead::Unreadable))),
        (
            journal('2'),
            MarkedOutcome::NoPosition(NoPositionAtMark::Off),
        ),
        (
            journal('3'),
            MarkedOutcome::NoPosition(NoPositionAtMark::NoEntries),
        ),
        (
            journal('4'),
            MarkedOutcome::NoPosition(NoPositionAtMark::Unreadable),
        ),
    ])
    .expect("a marked journal");
    let unmarked = vec![
        (journal('5'), NowState::On),
        (journal('6'), NowState::Unreadable),
    ];
    JournalSpans::restore(marked, unmarked).expect("each journal once")
}

/// The ends a call can have, with every form of what its output printed.
fn every_end() -> Vec<CallEnd> {
    let other_object = object_named(&format!("1111111{}", repeated('0', 33)));
    let answers = HashLookup::new(
        short("1111111"),
        vec![
            Candidate::Commit(commit('1')),
            Candidate::Other(other_object),
        ],
    )
    .expect("candidates that begin with the short hash");
    let none = HashLookup::new(short("2222222"), vec![]).expect("no candidate");
    vec![
        CallEnd::Failed,
        CallEnd::Succeeded(vec![]),
        CallEnd::Succeeded(vec![
            Printed::Answered(answers),
            Printed::Answered(none),
            unanswered(),
        ]),
    ]
}

/// The sightings that hold every form of a call, a span, an end and a place.
fn every_sighting() -> Vec<CommitSighting> {
    let spans = [
        CallSpan::NoMark,
        CallSpan::MarkElsewhere,
        CallSpan::RepositoryUnread,
        CallSpan::Journals(every_spans()),
    ];
    let agent = SeenPlace::Agent(AgentId::try_from("agent_a").expect("an agent id"));
    let mut sightings = Vec::new();
    let mut number = 0;
    for place in [SeenPlace::Main, agent] {
        for end in every_end() {
            let call = SightedCall::Unidentified { end: end.clone() };
            sightings.push(CommitSighting::new(
                Timestamp::from_unix_nanos(-7),
                SightingContent::new(the_run(place.clone()), call),
            ));
            for span in &spans {
                number += 1;
                let call = SightedCall::Identified {
                    id: tool(&format!("toolu_{number}")),
                    end: end.clone(),
                    span: span.clone(),
                };
                sightings.push(CommitSighting::new(
                    Timestamp::from_unix_nanos(SEEN_AT),
                    SightingContent::new(the_run(place.clone()), call),
                ));
            }
        }
    }
    sightings
}

/// Puts every mark and every sighting, and sets one of each apart.
fn write_everything(ledger: &FileLedger) {
    for mark in every_mark() {
        ledger.put_mark(&mark, &adapter()).expect("put a mark");
    }
    let marks = every_mark();
    let later = marks_with("toolu_0", kept_at(9, other(Some('1'), '9')));
    let fields = mark_fields_of(marks[0].compare(&later));
    ledger
        .set_mark_apart(&later, &adapter(), &fields)
        .expect("set a mark apart");
    for sighting in every_sighting() {
        ledger
            .put_sighting(&sighting, &adapter())
            .expect("put a sighting");
    }
    let first = identified(SEEN_AT, "toolu_1", CallEnd::Failed, CallSpan::NoMark);
    let later = identified(
        SEEN_AT + 1,
        "toolu_1",
        CallEnd::Failed,
        CallSpan::MarkElsewhere,
    );
    let fields = fields_of(first.content().compare(later.content()));
    ledger
        .set_sighting_apart(&later, &adapter(), &fields)
        .expect("set a sighting apart");
}

/// Every file under `dir/<which>`, by its path from `dir`, with its text.
fn tree(dir: &Path, which: &str) -> Vec<(PathBuf, String)> {
    files_under(&dir.join(which))
        .into_iter()
        .map(|file| {
            let relative = file.strip_prefix(dir).expect("under the directory");
            (relative.to_path_buf(), text_of(&file))
        })
        .collect()
}

#[test]
fn every_value_is_read_back_and_written_again_as_the_same_files() {
    let (dir, ledger) = opened("every_value");
    write_everything(&ledger);

    // What is read is what was written.
    let marks = every_mark();
    for mark in &marks {
        assert_eq!(ledger.mark(mark.key()).expect("read"), Some(mark.clone()));
    }
    let records = sightings_of(&ledger);
    let mut read_first: Vec<_> = records
        .iter()
        .cloned()
        .map(SightingRecord::into_parts)
        .map(|(first, _)| first)
        .collect();
    let mut written = every_sighting();
    read_first.sort_by_key(|sighting| format!("{sighting:?}"));
    written.sort_by_key(|sighting| format!("{sighting:?}"));
    assert_eq!(read_first, written);

    // What is read is written again as the same bytes under the same names.
    let (again_dir, again) = opened("every_value_again");
    for mark in &marks {
        let read = ledger.mark(mark.key()).expect("read").expect("a mark");
        again.put_mark(&read, &adapter()).expect("put again");
    }
    for record in records {
        let (first, later) = record.into_parts();
        again.put_sighting(&first, &adapter()).expect("put again");
        for sighting in later {
            let fields = fields_of(first.content().compare(sighting.content()));
            again
                .set_sighting_apart(&sighting, &adapter(), &fields)
                .expect("set apart again");
        }
    }
    assert_eq!(
        tree(&dir, "sightings"),
        tree(&again_dir, "sightings"),
        "the files of the sightings"
    );
    // The marks set apart are not read by any port, so the first marks are what
    // is compared.
    let first_marks = |dir: &Path| tree(dir, "marks/v1/first");
    assert_eq!(first_marks(&dir), first_marks(&again_dir));
}

#[test]
fn the_same_value_written_twice_is_the_same_bytes() {
    let (first_dir, first) = opened("same_bytes_one");
    let (second_dir, second) = opened("same_bytes_two");

    write_everything(&first);
    write_everything(&second);

    assert_eq!(tree(&first_dir, "marks"), tree(&second_dir, "marks"));
    assert_eq!(
        tree(&first_dir, "sightings"),
        tree(&second_dir, "sightings")
    );
}

#[test]
fn the_fields_a_later_value_differs_in_are_written_in_the_order_of_the_comparison() {
    let (dir, ledger) = opened("sighting_apart_fields");
    ledger
        .put_sighting(&golden_no_mark(), &adapter())
        .expect("put");
    let all = NonEmpty::new(vec![
        SightingField::Run,
        SightingField::Call,
        SightingField::End,
        SightingField::Span,
    ])
    .expect("four fields");

    ledger
        .set_sighting_apart(&golden_apart(), &adapter(), &all)
        .expect("set apart");

    let first_file = identified_path(&dir, "toolu_01");
    let apart_file = files_under(&sightings_root(&dir))
        .into_iter()
        .find(|file| *file != first_file)
        .expect("the file set apart");
    assert_eq!(
        json_of(&apart_file)["differing_fields"],
        serde_json::json!(["run", "call", "end", "span"])
    );
    assert_eq!(sightings_of(&ledger).len(), 1);
}

// ---- the golden files ---------------------------------------------------------------

#[test]
fn each_golden_file_is_what_the_code_writes() {
    // A mark.
    let (dir, ledger) = opened("golden_write_mark");
    ledger.put_mark(&golden_mark(), &adapter()).expect("put");
    assert_eq!(text_of(&mark_path(&dir, "toolu_01")), MARK);

    // A mark set apart: the journal it differs in, as the comparison lists it.
    let (dir, ledger) = opened("golden_write_mark_apart");
    ledger.put_mark(&golden_mark(), &adapter()).expect("put");
    let fields = mark_fields_of(golden_mark().compare(&golden_mark_apart()));
    ledger
        .set_mark_apart(&golden_mark_apart(), &adapter(), &fields)
        .expect("set apart");
    let apart_file = files_under(&marks_root(&dir))
        .into_iter()
        .find(|file| *file != mark_path(&dir, "toolu_01"))
        .expect("the file set apart");
    assert_eq!(text_of(&apart_file), MARK_APART);
    assert_eq!(
        apart_file,
        apart_path(
            &marks_root(&dir),
            &key_digest("toolu_01"),
            &sha256_hex(journals_of(MARK_APART))
        )
    );

    // The sightings, each in a ledger of its own: they have one call between them.
    let cases = [
        ("no_mark", golden_no_mark(), NO_MARK),
        ("mark_elsewhere", golden_mark_elsewhere(), MARK_ELSEWHERE),
        (
            "repository_unread",
            golden_repository_unread(),
            REPOSITORY_UNREAD,
        ),
        ("journals", golden_journals(), JOURNALS),
    ];
    for (name, sighting, golden) in cases {
        let (dir, ledger) = opened(&format!("golden_write_{name}"));
        ledger.put_sighting(&sighting, &adapter()).expect("put");
        assert_eq!(
            text_of(&identified_path(&dir, "toolu_01")),
            golden,
            "{name}"
        );
    }
    let (dir, ledger) = opened("golden_write_unidentified");
    ledger
        .put_sighting(&golden_unidentified(), &adapter())
        .expect("put");
    assert_eq!(
        text_of(&unidentified_path(&dir, UNIDENTIFIED)),
        UNIDENTIFIED
    );

    // A sighting set apart.
    let (dir, ledger) = opened("golden_write_sighting_apart");
    ledger
        .put_sighting(&golden_no_mark(), &adapter())
        .expect("put");
    let fields = NonEmpty::new(vec![SightingField::End, SightingField::Span]).expect("two");
    ledger
        .set_sighting_apart(&golden_apart(), &adapter(), &fields)
        .expect("set apart");
    let named = apart_path(
        &sightings_root(&dir),
        &call_identity("toolu_01"),
        &sha256_hex(content_of(SIGHTING_APART)),
    );
    assert_eq!(text_of(&named), SIGHTING_APART);
}

#[test]
fn each_golden_file_is_read_back_as_the_value_it_holds_whatever_the_writer_writes_today() {
    // A mark.
    let (dir, ledger) = opened("golden_read_mark");
    place(&mark_path(&dir, "toolu_01"), MARK);
    assert_eq!(
        ledger.mark(&key("toolu_01")).expect("read"),
        Some(golden_mark())
    );

    // The sightings.
    let cases = [
        ("no_mark", golden_no_mark(), NO_MARK),
        ("mark_elsewhere", golden_mark_elsewhere(), MARK_ELSEWHERE),
        (
            "repository_unread",
            golden_repository_unread(),
            REPOSITORY_UNREAD,
        ),
        ("journals", golden_journals(), JOURNALS),
    ];
    for (name, sighting, golden) in cases {
        let (dir, ledger) = opened(&format!("golden_read_{name}"));
        place(&identified_path(&dir, "toolu_01"), golden);
        assert_eq!(
            sightings_of(&ledger),
            vec![SightingRecord::new(sighting, vec![])],
            "{name}"
        );
    }
    let (dir, ledger) = opened("golden_read_unidentified");
    place(&unidentified_path(&dir, UNIDENTIFIED), UNIDENTIFIED);
    assert_eq!(
        sightings_of(&ledger),
        vec![SightingRecord::new(golden_unidentified(), vec![])]
    );

    // A sighting set apart, beside its first.
    let (dir, ledger) = opened("golden_read_sighting_apart");
    place(&identified_path(&dir, "toolu_01"), NO_MARK);
    let named = apart_path(
        &sightings_root(&dir),
        &call_identity("toolu_01"),
        &sha256_hex(content_of(SIGHTING_APART)),
    );
    place(&named, SIGHTING_APART);
    assert_eq!(
        sightings_of(&ledger),
        vec![SightingRecord::new(golden_no_mark(), vec![golden_apart()])]
    );
}

// ---- what is not read ---------------------------------------------------------------

/// `text` with the member `journals` of a mark cut down to `listed`.
fn with_the_journals(text: &str, listed: &str) -> String {
    let (head, _) = text.split_once(r#""journals":"#).expect("the journals");
    format!(r#"{head}"journals":{listed}}}"#)
}

/// `text` with the ids of the journals `one` and `two` changed places.
fn swapped(text: &str, one: char, two: char) -> String {
    let (one, two) = (repeated(one, 64), repeated(two, 64));
    text.replace(&one, "xx")
        .replace(&two, &one)
        .replace("xx", &two)
}

/// `text` with the hash of 40 characters of `character` cut to 39.
fn with_a_short_hash(text: &str, character: char) -> String {
    let (whole, cut) = (repeated(character, 40), repeated(character, 39));
    replaced(text, &format!("\"{whole}\""), &format!("\"{cut}\""))
}

/// Cases of a mark file that cannot be read, each with what is wrong in it.
fn broken_marks() -> Vec<(&'static str, String)> {
    let (a, b) = (repeated('a', 64), repeated('b', 64));
    let key_member = r#""key":{"session_id":"sess_01","tool_call_id":"toolu_01"},"#;
    let adapter_member = r#""adapter":{"name":"hook-reader","version":"1.0.0"},"#;
    vec![
        ("an unknown version", replaced(MARK, r#""v":1"#, r#""v":2"#)),
        (
            "a member that is not listed",
            replaced(MARK, r#"{"v":1,"#, r#"{"v":1,"command":"git commit","#),
        ),
        (
            "a member that is not listed, in the key",
            replaced(
                MARK,
                r#""tool_call_id":"toolu_01"}"#,
                r#""tool_call_id":"toolu_01","path":"/work"}"#,
            ),
        ),
        (
            "a form of mark that is not listed",
            replaced(MARK, r#"{"no_position":"off"}"#, r#"{"lost":"off"}"#),
        ),
        (
            "a reason that is not listed",
            replaced(MARK, r#""no_position":"off""#, r#""no_position":"gone""#),
        ),
        ("no adapter", replaced(MARK, adapter_member, "")),
        ("no key", replaced(MARK, key_member, "")),
        (
            "no old value in an entry",
            replaced(
                MARK,
                r#"{"other":{"old":"first_entry"}}"#,
                r#"{"other":{}}"#,
            ),
        ),
        (
            "an old value that is null",
            replaced(MARK, r#""old":"first_entry""#, r#""old":null"#),
        ),
        (
            "no place of the newest entry",
            replaced(MARK, r#""newest_at":3,"#, ""),
        ),
        ("no journal at all", with_the_journals(MARK, "[]")),
        ("journals out of order", swapped(MARK, 'a', 'b')),
        ("a journal twice", MARK.replace(&b, &a)),
        ("a hash of 39 characters", with_a_short_hash(MARK, '1')),
        (
            "a hash in capitals",
            replaced(
                MARK,
                &format!("\"{}\"", repeated('2', 40)),
                &format!("\"{}\"", repeated('E', 40)),
            ),
        ),
        (
            "a journal id in capitals",
            MARK.replace(&a, &repeated('A', 64)),
        ),
        (
            "a journal id of 63 characters",
            MARK.replace(&a, &repeated('a', 63)),
        ),
        (
            "a place of 0",
            replaced(MARK, r#""newest_at":3"#, r#""newest_at":0"#),
        ),
        (
            "an id with a control character",
            replaced(
                MARK,
                r#""session_id":"sess_01""#,
                r#""session_id":"sess\n01""#,
            ),
        ),
        ("cut short", MARK[..MARK.len() / 2].to_owned()),
        ("empty", String::new()),
    ]
}

#[test]
fn a_mark_file_that_cannot_be_read_is_unreadable_however_it_is_reached() {
    let cases = broken_marks();
    assert_eq!(cases.len(), 21);
    for (number, (name, text)) in cases.into_iter().enumerate() {
        let (dir, ledger) = opened(&format!("broken_mark_{number}"));
        place(&mark_path(&dir, "toolu_01"), &text);

        assert_unreadable(ledger.mark(&key("toolu_01")), name);
        // A put that finds the name taken reads what is there, and says so.
        assert_unreadable(ledger.put_mark(&golden_mark(), &adapter()), name);
    }
}

#[test]
fn a_mark_file_under_the_name_of_another_key_is_unreadable() {
    let (dir, ledger) = opened("mark_other_name");
    place(&mark_path(&dir, "toolu_02"), MARK);
    assert_unreadable(
        ledger.mark(&key("toolu_02")),
        "a mark under another key's name",
    );
}

/// Cases of the file of a first sighting that cannot be read.
fn broken_sightings() -> Vec<(&'static str, String)> {
    let (a, b, d, e) = (
        repeated('a', 64),
        repeated('b', 64),
        repeated('d', 64),
        repeated('e', 64),
    );
    let marked_start = JOURNALS.find(r#""marked":["#).expect("the marked journals");
    let unmarked_start = JOURNALS
        .find(r#","unmarked":"#)
        .expect("the unmarked journals");
    let without_marked = format!(
        "{}{}",
        &JOURNALS[..marked_start],
        &JOURNALS[unmarked_start + 1..]
    );
    let empty_marked = format!(
        "{}\"marked\":[]{}",
        &JOURNALS[..marked_start],
        &JOURNALS[unmarked_start..]
    );
    vec![
        (
            "an unknown version",
            replaced(JOURNALS, r#""v":1"#, r#""v":2"#),
        ),
        (
            "a member that is not listed",
            replaced(
                JOURNALS,
                r#"{"v":1,"#,
                r#"{"v":1,"output":"[main 1234567] x","#,
            ),
        ),
        (
            "a member that is not listed, in the place of the run",
            replaced(
                JOURNALS,
                r#""place":{"kind":"main"}"#,
                r#""place":{"kind":"main","cwd":"/work"}"#,
            ),
        ),
        (
            "a reason that is not listed",
            replaced(JOURNALS, r#""lost_too_short""#, r#""lost_by_expiry""#),
        ),
        (
            "no place of the run",
            replaced(JOURNALS, r#","place":{"kind":"main"}"#, ""),
        ),
        (
            "no old value in a move",
            replaced(
                JOURNALS,
                &format!(
                    r#"{{"moved":{{"old":{{"commit":"{}"}}}}}}"#,
                    repeated('4', 40)
                ),
                r#"{"moved":{}}"#,
            ),
        ),
        ("no marked journals", without_marked),
        ("an empty list of marked journals", empty_marked),
        ("marked journals out of order", swapped(JOURNALS, 'a', 'b')),
        ("a marked journal twice", JOURNALS.replace(&b, &a)),
        (
            "unmarked journals out of order",
            swapped(JOURNALS, 'd', 'e'),
        ),
        ("an unmarked journal twice", JOURNALS.replace(&e, &d)),
        (
            "a journal that is both marked and not",
            JOURNALS.replace(&d, &a),
        ),
        ("a hash of 39 characters", with_a_short_hash(JOURNALS, '4')),
        (
            "a journal id in capitals",
            JOURNALS.replace(&a, &repeated('A', 64)),
        ),
        (
            "a journal id of 63 characters",
            JOURNALS.replace(&d, &repeated('d', 63)),
        ),
        ("a place of 0", replaced(JOURNALS, r#""at":3"#, r#""at":0"#)),
        (
            "a short hash of 3 characters",
            replaced(
                JOURNALS,
                r#""unanswered":"abcd123""#,
                r#""unanswered":"abc""#,
            ),
        ),
        (
            "a candidate that does not begin with the short hash",
            replaced(
                JOURNALS,
                &format!("\"2222222{}\"", repeated('3', 33)),
                &format!("\"{}\"", repeated('3', 40)),
            ),
        ),
        (
            "a state that is null",
            replaced(JOURNALS, r#""state":"on""#, r#""state":null"#),
        ),
        ("cut short", JOURNALS[..JOURNALS.len() / 2].to_owned()),
    ]
}

#[test]
fn a_sighting_file_that_cannot_be_read_costs_one_sighting_and_is_told_beside_the_rest() {
    let cases = broken_sightings();
    assert_eq!(cases.len(), 21);
    for (number, (name, text)) in cases.into_iter().enumerate() {
        let (dir, ledger) = opened(&format!("broken_sighting_{number}"));
        place(&identified_path(&dir, "toolu_01"), &text);

        assert_damaged(&ledger, 0, 1, name);
        // A put that finds its name taken still refuses to take that file for the
        // sighting: only a walk goes on past it.
        assert_unreadable(ledger.put_sighting(&golden_journals(), &adapter()), name);
    }
}

#[test]
fn a_sighting_file_under_the_wrong_name_is_a_damaged_file() {
    let (dir, ledger) = opened("sighting_other_name");
    place(&identified_path(&dir, "toolu_02"), NO_MARK);
    assert_damaged(&ledger, 0, 1, "a sighting under another call's name");

    let (dir, ledger) = opened("sighting_other_content_name");
    let wrong = first_path(&sightings_root(&dir), &sha256_hex(content_of(UNIDENTIFIED)));
    place(&wrong, UNIDENTIFIED);
    assert_damaged(
        &ledger,
        0,
        1,
        "a sighting under the digest of its content alone",
    );
}

#[test]
fn a_damaged_sighting_beside_a_good_one_does_not_stop_the_read() {
    let (dir, ledger) = opened("sighting_beside_damaged");
    ledger
        .put_sighting(&golden_no_mark(), &adapter())
        .expect("put");
    place(&identified_path(&dir, "toolu_02"), "{\"v\":1");
    assert_damaged(&ledger, 1, 1, "a damaged sighting beside a good one");
}

/// A later sighting, as the file of one holds it: the members of `text`, a
/// sighting, and the fields it differs in.
fn as_apart(text: &str, listed: &str) -> String {
    let body = text.strip_suffix('}').expect("an object");
    format!(r#"{body},"differing_fields":{listed}}}"#)
}

/// Where the file of the later sighting `text` of the call `toolu_01` goes.
fn apart_file(dir: &Path, text: &str) -> PathBuf {
    apart_path(
        &sightings_root(dir),
        &call_identity("toolu_01"),
        &sha256_hex(content_of(text)),
    )
}

#[test]
fn a_later_sighting_that_cannot_be_read_is_unreadable_and_one_that_can_is_not() {
    let (a, b, d, e) = (
        repeated('a', 64),
        repeated('b', 64),
        repeated('d', 64),
        repeated('e', 64),
    );
    let end = r#"["end"]"#;
    let with_journals = |text: &str| as_apart(text, end);
    // The names are made from the content that is in the file, so the one thing
    // wrong in each of these is what the name says.
    let cases = [
        (
            "a later sighting that can be read",
            with_journals(JOURNALS),
            true,
        ),
        (
            "fields in the order of the comparison",
            as_apart(NO_MARK, r#"["end","span"]"#),
            true,
        ),
        (
            "fields out of order",
            as_apart(NO_MARK, r#"["span","end"]"#),
            false,
        ),
        (
            "a field twice",
            as_apart(NO_MARK, r#"["end","end"]"#),
            false,
        ),
        ("no field", as_apart(NO_MARK, "[]"), false),
        (
            "a field that is not listed",
            as_apart(NO_MARK, r#"["end","path"]"#),
            false,
        ),
        (
            "marked journals out of order",
            with_journals(&swapped(JOURNALS, 'a', 'b')),
            false,
        ),
        (
            "a marked journal twice",
            with_journals(&JOURNALS.replace(&b, &a)),
            false,
        ),
        (
            "unmarked journals out of order",
            with_journals(&swapped(JOURNALS, 'd', 'e')),
            false,
        ),
        (
            "an unmarked journal twice",
            with_journals(&JOURNALS.replace(&e, &d)),
            false,
        ),
        (
            "a member that is not listed",
            replaced(
                &with_journals(JOURNALS),
                r#"{"v":1,"#,
                r#"{"v":1,"author":"x","#,
            ),
            false,
        ),
    ];
    assert_eq!(cases.len(), 11);
    for (number, (name, text, readable)) in cases.into_iter().enumerate() {
        let (dir, ledger) = opened(&format!("later_sighting_{number}"));
        place(&identified_path(&dir, "toolu_01"), NO_MARK);
        place(&apart_file(&dir, &text), &text);

        if readable {
            let records = sightings_of(&ledger);
            let (_, later) = the_only(records).into_parts();
            assert_eq!(later.len(), 1, "{name}");
        } else {
            // The later one is the damaged file; the first one is read.
            assert_damaged(&ledger, 1, 1, name);
        }
    }
}

#[test]
fn a_later_sighting_under_the_wrong_name_or_with_no_first_one_is_a_damaged_file() {
    let text = as_apart(NO_MARK, r#"["end"]"#);

    // No first sighting is kept for it.
    let (dir, ledger) = opened("later_sighting_no_first");
    place(&apart_file(&dir, &text), &text);
    assert_damaged(&ledger, 0, 1, "a later sighting with no first one");

    // Under a content digest that is not its own.
    let (dir, ledger) = opened("later_sighting_other_content");
    place(&identified_path(&dir, "toolu_01"), NO_MARK);
    let wrong = apart_path(
        &sightings_root(&dir),
        &call_identity("toolu_01"),
        &repeated('0', 64),
    );
    place(&wrong, &text);
    assert_damaged(
        &ledger,
        1,
        1,
        "a later sighting under another content's name",
    );

    // In the directory of an identity that is not its own.
    let (dir, ledger) = opened("later_sighting_other_identity");
    place(&identified_path(&dir, "toolu_01"), NO_MARK);
    let wrong = apart_path(
        &sightings_root(&dir),
        &call_identity("toolu_02"),
        &sha256_hex(content_of(&text)),
    );
    place(&wrong, &text);
    assert_damaged(&ledger, 1, 1, "a later sighting under another identity");
}

/// Where a stray entry goes in the directory of a ledger.
type Stray = fn(&Path) -> PathBuf;

#[test]
fn an_entry_the_layout_does_not_allow_among_the_sightings_is_unreadable() {
    let cases: [(&str, Stray); 5] = [
        (
            "a stray file among the first sightings",
            stray_among_the_firsts,
        ),
        (
            "a stray file among the later sightings",
            stray_among_the_later_ones,
        ),
        (
            "a directory that is neither first nor apart",
            stray_directory,
        ),
        ("a stray file where the directories are", stray_at_the_top),
        (
            "a stray file among the directories of the first sightings",
            stray_among_the_directories,
        ),
    ];
    for (number, (name, stray)) in cases.into_iter().enumerate() {
        let (dir, ledger) = opened(&format!("stray_sighting_{number}"));
        ledger
            .put_sighting(&golden_no_mark(), &adapter())
            .expect("put");
        place(&stray(&dir), "hello");

        assert_unreadable(ledger.sightings(), name);
    }
}

fn stray_among_the_firsts(dir: &Path) -> PathBuf {
    let first = identified_path(dir, "toolu_01");
    first.with_file_name("notes.txt")
}

fn stray_among_the_later_ones(dir: &Path) -> PathBuf {
    let later = apart_path(&sightings_root(dir), &call_identity("toolu_01"), "x");
    later.with_extension("txt")
}

fn stray_directory(dir: &Path) -> PathBuf {
    sightings_root(dir).join("other").join("ab").join("x.json")
}

fn stray_at_the_top(dir: &Path) -> PathBuf {
    sightings_root(dir).join("notes.txt")
}

fn stray_among_the_directories(dir: &Path) -> PathBuf {
    sightings_root(dir).join("first").join("notes.txt")
}

// ---- what is left by a write that did not finish --------------------------------------

#[test]
fn temporary_files_in_every_root_stay_unread_and_stop_no_write() {
    let dir = fresh_dir("temporaries");
    FileLedger::open(&dir).expect("opened");
    let slots = [
        dir.join("facts").join("v1").join("event").join("ab"),
        dir.join("differing")
            .join("v1")
            .join("event")
            .join(repeated('a', 64)),
        dir.join("unreadable").join("v1"),
        mark_path(&dir, "toolu_01")
            .parent()
            .expect("a directory")
            .to_path_buf(),
        apart_path(&marks_root(&dir), &key_digest("toolu_01"), "x")
            .parent()
            .expect("a directory")
            .to_path_buf(),
        identified_path(&dir, "toolu_01")
            .parent()
            .expect("a directory")
            .to_path_buf(),
        apart_path(&sightings_root(&dir), &call_identity("toolu_01"), "x")
            .parent()
            .expect("a directory")
            .to_path_buf(),
    ];
    let mut left = Vec::new();
    for slot in &slots {
        fs::create_dir_all(slot).expect("created");
        let temporary = slot.join(".tmp-left-by-a-crash");
        fs::write(&temporary, b"{\"v\":").expect("written");
        left.push(temporary);
    }

    // Opening removes none of them.
    let ledger = FileLedger::open(&dir).expect("opened again");
    for temporary in &left {
        assert!(temporary.exists(), "{}", temporary.display());
    }

    // None is read, and none is an error.
    assert!(ledger.all().expect("facts").items().is_empty());
    assert!(ledger.received().expect("differing").items().is_empty());
    assert_eq!(ledger.count().expect("unreadable").total(), 0);
    assert_eq!(ledger.mark(&key("toolu_01")).expect("a mark"), None);
    assert!(ledger.sightings().expect("sightings").items().is_empty());

    // None stops a write that goes in its directory.
    let digest = InputDigest::from_hex(&repeated('f', 64)).expect("a digest");
    let input = UnreadableInput::new(digest, 3, "not JSON".to_owned());
    let envelope = Envelope::new(Timestamp::from_unix_nanos(5), adapter());
    UnreadableLog::record(&ledger, &input, &envelope).expect("recorded");
    assert_eq!(
        ledger.put_mark(&golden_mark(), &adapter()).expect("put"),
        PutOutcome::Created
    );
    let fields = mark_fields_of(golden_mark().compare(&golden_mark_apart()));
    ledger
        .set_mark_apart(&golden_mark_apart(), &adapter(), &fields)
        .expect("set apart");
    assert_eq!(
        ledger
            .put_sighting(&golden_no_mark(), &adapter())
            .expect("put"),
        PutOutcome::Created
    );
    let fields = fields_of(golden_no_mark().content().compare(golden_apart().content()));
    ledger
        .set_sighting_apart(&golden_apart(), &adapter(), &fields)
        .expect("set apart");
    for temporary in &left {
        assert!(temporary.exists(), "{}", temporary.display());
    }
    assert_eq!(ledger.count().expect("unreadable").total(), 1);
    assert_eq!(
        ledger.mark(&key("toolu_01")).expect("a mark"),
        Some(golden_mark())
    );
    assert_eq!(
        ledger.sightings().expect("sightings").items(),
        [SightingRecord::new(golden_no_mark(), vec![golden_apart()])]
    );
}

// ---- writers at once ----------------------------------------------------------------

const WRITERS: usize = 8;

#[test]
fn marks_put_at_once_are_created_by_one_writer_and_found_by_the_others() {
    let (dir, ledger) = opened("mark_at_once");
    let mark = golden_mark();

    let outcomes = at_once(WRITERS, || ledger.put_mark(&mark, &adapter()));

    one_created_and_the_rest_found(outcomes, &mark);
    assert_eq!(files_under(&marks_root(&dir)).len(), 1);
}

/// Checks that of the puts of one value at once, none failed, one created it and
/// every other one was returned `stored`.
fn one_created_and_the_rest_found<T: PartialEq + std::fmt::Debug>(
    outcomes: Vec<Result<PutOutcome<T>, StoreError>>,
    stored: &T,
) {
    let mut created = 0;
    for outcome in outcomes {
        match outcome.expect("no put failed") {
            PutOutcome::Created => created += 1,
            PutOutcome::Exists(found) => assert_eq!(&found, stored),
            PutOutcome::Disputed(found) => {
                panic!("a store of marks or sightings answered a dispute: {found:?}")
            }
        }
    }
    assert_eq!(created, 1);
}

#[test]
fn marks_set_apart_at_once_are_one_file() {
    let (dir, ledger) = opened("mark_apart_at_once");
    ledger.put_mark(&golden_mark(), &adapter()).expect("put");
    let fields = mark_fields_of(golden_mark().compare(&golden_mark_apart()));

    let results = at_once(WRITERS, || {
        ledger.set_mark_apart(&golden_mark_apart(), &adapter(), &fields)
    });

    for result in results {
        result.expect("set apart");
    }
    assert_eq!(files_under(&marks_root(&dir)).len(), 2);
}

#[test]
fn sightings_put_at_once_are_created_by_one_writer_and_found_by_the_others() {
    let (dir, ledger) = opened("sighting_at_once");
    let sighting = golden_journals();

    let outcomes = at_once(WRITERS, || ledger.put_sighting(&sighting, &adapter()));

    one_created_and_the_rest_found(outcomes, &sighting);
    assert_eq!(files_under(&sightings_root(&dir)).len(), 1);
}

#[test]
fn sightings_set_apart_at_once_are_one_file() {
    let (dir, ledger) = opened("sighting_apart_at_once");
    ledger
        .put_sighting(&golden_no_mark(), &adapter())
        .expect("put");
    let fields = fields_of(golden_no_mark().content().compare(golden_apart().content()));

    let results = at_once(WRITERS, || {
        ledger.set_sighting_apart(&golden_apart(), &adapter(), &fields)
    });

    for result in results {
        result.expect("set apart");
    }
    assert_eq!(files_under(&sightings_root(&dir)).len(), 2);
}

#[test]
fn a_sighting_set_apart_again_at_another_time_is_still_one_file() {
    let (dir, ledger) = opened("sighting_apart_again");
    ledger
        .put_sighting(&golden_no_mark(), &adapter())
        .expect("put");
    let fields = fields_of(golden_no_mark().content().compare(golden_apart().content()));
    let later = identified(
        SEEN_AT + 9_000_000_000,
        "toolu_01",
        CallEnd::Failed,
        CallSpan::RepositoryUnread,
    );
    assert_ne!(later.seen_at(), golden_apart().seen_at());
    assert_eq!(later.content(), golden_apart().content());

    ledger
        .set_sighting_apart(&golden_apart(), &adapter(), &fields)
        .expect("set apart");
    ledger
        .set_sighting_apart(&later, &adapter(), &fields)
        .expect("set apart again");

    // The first one and the one set apart.
    assert_eq!(files_under(&sightings_root(&dir)).len(), 2);
}

#[test]
fn a_mark_set_apart_again_by_another_adapter_is_still_one_file() {
    let (dir, ledger) = opened("mark_apart_again");
    ledger.put_mark(&golden_mark(), &adapter()).expect("put");
    let fields = mark_fields_of(golden_mark().compare(&golden_mark_apart()));
    let other_adapter = AdapterId::new("other-reader", "2.0.0").expect("a valid adapter");
    assert_ne!(other_adapter, adapter());

    ledger
        .set_mark_apart(&golden_mark_apart(), &adapter(), &fields)
        .expect("set apart");
    ledger
        .set_mark_apart(&golden_mark_apart(), &other_adapter, &fields)
        .expect("set apart again");

    // The first one and the one set apart.
    assert_eq!(files_under(&marks_root(&dir)).len(), 2);
}

// ---- what is kept ---------------------------------------------------------------------

/// What a text of a file may be, in the place of a member.
enum Text {
    /// An id or a name that was handed over to the store.
    Id,
    /// The 40 lowercase hexadecimal characters of a commit.
    Commit,
    /// The 64 lowercase hexadecimal characters of the digest that names a journal.
    Digest,
    /// A short hash: 4 to 40 lowercase hexadecimal characters.
    Short,
    /// This word, and no other.
    Word(&'static str),
}

/// What a file of a mark or a sighting may hold, and the decision that says so.
///
/// It is written here by hand and is not made from the types of the format:
/// were it made from them, a member added to a type would be added to it too and
/// nothing would be caught. A name or a text that no sentence of a decision says
/// is not added: if a type needs one, this test fails, and the sentence it
/// follows from is written first.
struct Kept {
    /// The decision and the sentence of it that the names and the texts follow
    /// from.
    says: &'static str,
    /// The members of a JSON object that it allows.
    names: &'static [&'static str],
    /// The texts it allows, each in the place of the member named: a hash or a
    /// word is allowed where it is said and nowhere else, so a word that is a
    /// branch name, or one that happens to be hexadecimal, is not let in.
    texts: &'static [(&'static str, Text)],
}

const KEPT: &[Kept] = &[
    Kept {
        says: concat!(
            "ADR-64: of the input it keeps the session id, the agent id and the id of ",
            "the tool call (ADR-65: a run is a session and a place in it)"
        ),
        names: &[
            "key",
            "session_id",
            "tool_call_id",
            "run",
            "place",
            "kind",
            "id",
        ],
        texts: &[
            ("session_id", Text::Id),
            ("tool_call_id", Text::Id),
            ("id", Text::Id),
            ("kind", Text::Word("main")),
            ("kind", Text::Word("agent")),
        ],
    },
    Kept {
        says: concat!(
            "ADR-60: a sighting is identified by its session and the id of its tool ",
            "call, and without one by what it holds"
        ),
        names: &["content", "call", "identified", "unidentified"],
        texts: &[],
    },
    Kept {
        says: "ADR-64: it keeps the short hashes found and the repository's answers",
        names: &[
            "asked",
            "candidates",
            "answered",
            "unanswered",
            "commit",
            "other",
        ],
        texts: &[
            ("asked", Text::Short),
            ("unanswered", Text::Short),
            ("commit", Text::Commit),
            ("other", Text::Commit),
        ],
    },
    Kept {
        says: concat!(
            "ADR-61: the hook after the call is PostToolUse, or PostToolUseFailure ",
            "when the call failed"
        ),
        names: &["end", "succeeded"],
        texts: &[("end", Text::Word("failed"))],
    },
    Kept {
        says: concat!(
            "ADR-64: for each journal an identifier that is not a path (a digest) and ",
            "its position"
        ),
        names: &[
            "journals",
            "journal",
            "mark",
            "position",
            "newest_at",
            "newest",
        ],
        texts: &[("journal", Text::Digest)],
    },
    Kept {
        says: concat!(
            "ADR-64: for each entry added its old and new value, and ADR-70: whether ",
            "it is an amend, a move of HEAD to a commit that was there, or another entry"
        ),
        names: &[
            "new", "old", "replaced", "kind", "commit", "amend", "moved", "other",
        ],
        texts: &[
            ("new", Text::Commit),
            ("replaced", Text::Commit),
            ("old", Text::Word("first_entry")),
        ],
    },
    Kept {
        says: concat!(
            "ADR-68: for each journal that had a mark the outcome, the position kept ",
            "whatever it is, and the entries added, or that the position was lost, ",
            "that the journal is turned off now, that its worktree is gone, or that ",
            "it could not be read"
        ),
        names: &["marked", "outcome", "kept", "at", "added", "not_read"],
        texts: &[
            ("not_read", Text::Word("lost_too_short")),
            ("not_read", Text::Word("lost_entry_differs")),
            ("not_read", Text::Word("worktree_gone")),
            ("not_read", Text::Word("off_now")),
            ("not_read", Text::Word("unreadable")),
        ],
    },
    Kept {
        says: concat!(
            "ADR-75: a journal turned off at the mark, one with no entry at the mark, ",
            "and one whose state could not be told keep no position"
        ),
        names: &["no_position"],
        texts: &[
            ("no_position", Text::Word("off")),
            ("no_position", Text::Word("no_entries")),
            ("no_position", Text::Word("unreadable")),
        ],
    },
    Kept {
        says: concat!(
            "ADR-68: for a journal that had no mark, whether it is on now or could ",
            "not be told"
        ),
        names: &["unmarked", "state"],
        texts: &[
            ("state", Text::Word("on")),
            ("state", Text::Word("unreadable")),
        ],
    },
    Kept {
        says: concat!(
            "ADR-75: no mark was found for the call, the mark found was taken in ",
            "another repository, or the repository could not be read at the hook ",
            "after the call"
        ),
        names: &["span"],
        texts: &[
            ("span", Text::Word("no_mark")),
            ("span", Text::Word("mark_elsewhere")),
            ("span", Text::Word("repository_unread")),
        ],
    },
    Kept {
        says: "ADR-64: it keeps the time it saw them",
        names: &["seen_at"],
        texts: &[],
    },
    Kept {
        says: concat!(
            "ADR-71: a later one that differs is kept apart whole, with the fields in ",
            "which it differs: the key, a journal, the run, the id of the call, the end ",
            "of the call, or what the journals said"
        ),
        names: &["differing_fields"],
        texts: &[
            ("differing_fields", Text::Word("key")),
            ("differing_fields", Text::Word("run")),
            ("differing_fields", Text::Word("call")),
            ("differing_fields", Text::Word("end")),
            ("differing_fields", Text::Word("span")),
        ],
    },
    Kept {
        says: concat!(
            "ADR-38 and TERM-4: the shape of a file will change, so it says its ",
            "version, and the reader that made it with its version"
        ),
        names: &["v", "adapter", "name", "version"],
        texts: &[("name", Text::Id), ("version", Text::Id)],
    },
];

/// Whether `text` is lowercase hexadecimal of `length` characters.
fn is_hex(text: &str, length: std::ops::RangeInclusive<usize>) -> bool {
    length.contains(&text.len())
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether the decisions in `KEPT` say that `text` is where it is, as the value
/// of the member `owner`. `ids` are the ids and the names that were handed over.
fn says_text(owner: &str, text: &str, ids: &[String]) -> bool {
    KEPT.iter()
        .flat_map(|kept| kept.texts.iter())
        .filter(|(member, _)| *member == owner)
        .any(|(_, allowed)| match allowed {
            Text::Id => ids.iter().any(|id| id == text),
            Text::Commit => is_hex(text, 40..=40),
            Text::Digest => is_hex(text, 64..=64),
            Text::Short => is_hex(text, 4..=40),
            Text::Word(word) => text == *word,
        })
}

/// What in `value` the decisions in `KEPT` do not say: a member that is not
/// listed, a text that is not one of those listed for the member it is the value
/// of, a number that is not an integer, a boolean or a null.
fn not_kept(value: &Value, ids: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    let names: Vec<&str> = KEPT
        .iter()
        .flat_map(|kept| kept.names.iter().copied())
        .collect();
    // Each value with the member it is the value of; the items of a list are
    // the value of the member the list is.
    let mut pending = vec![("", value)];
    while let Some((owner, value)) = pending.pop() {
        match value {
            Value::Object(members) => {
                for (name, member) in members {
                    if !names.contains(&name.as_str()) {
                        found.push(format!("the member {name}"));
                    }
                    pending.push((name.as_str(), member));
                }
            }
            Value::Array(items) => pending.extend(items.iter().map(|item| (owner, item))),
            Value::String(text) => {
                if !says_text(owner, text, ids) {
                    found.push(format!("the text {text} as {owner}"));
                }
            }
            Value::Number(number) => {
                if number.is_f64() {
                    found.push(format!("the number {number}"));
                }
            }
            Value::Bool(_) | Value::Null => found.push(format!("the value {value}")),
        }
    }
    found
}

#[test]
fn what_is_kept_is_what_the_decisions_say_and_nothing_else() {
    let (dir, ledger) = opened("kept");
    write_everything(&ledger);
    // The sightings of the golden files are of the same call or content as some
    // of the above, or new: either way every file is read.
    for sighting in [golden_journals(), golden_unidentified()] {
        ledger.put_sighting(&sighting, &adapter()).expect("put");
    }
    let mut ids: Vec<String> = ["sess_01", "agent_a", "hook-reader", "1.0.0"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    ids.extend((0..=40).map(|number| format!("toolu_{number}")));
    ids.push("toolu_01".to_owned());

    let mut files = files_under(&marks_root(&dir));
    files.extend(files_under(&sightings_root(&dir)));
    assert!(files.len() > 30, "{} files", files.len());
    for file in files {
        let found = not_kept(&json_of(&file), &ids);
        assert!(found.is_empty(), "{}: {found:?}", file.display());
    }
}

#[test]
fn the_check_of_what_is_kept_catches_a_member_and_a_text_no_decision_says() {
    // Every group says which decision it follows from.
    assert!(KEPT.iter().all(|kept| kept.says.starts_with("ADR-")));
    let ids = ["sess_01".to_owned()];
    let kept = serde_json::json!({"v": 1, "key": {"session_id": "sess_01"}});
    assert_eq!(not_kept(&kept, &ids), Vec::<String>::new());

    let cases = [
        (
            "a command",
            serde_json::json!({"v": 1, "command": "git commit"}),
        ),
        (
            "an output",
            serde_json::json!({"v": 1, "output": "[main abc1234] x"}),
        ),
        (
            "a path",
            serde_json::json!({"v": 1, "cwd": "/srv/checkout/work"}),
        ),
        ("a branch", serde_json::json!({"key": {"branch": "main"}})),
        (
            "a branch name as an id",
            serde_json::json!({"key": {"session_id": "main"}}),
        ),
        (
            "a branch name where the place of a run is said",
            serde_json::json!({"run": {"place": {"kind": "feature-x"}}}),
        ),
        (
            "a word where a word of another member is said",
            serde_json::json!({"span": "failed"}),
        ),
        (
            "an English word that looks hexadecimal",
            serde_json::json!({"unmarked": [{"state": "added"}]}),
        ),
        (
            "an English word that looks hexadecimal as a span",
            serde_json::json!({"span": "facade"}),
        ),
        (
            "a hash of a journal's length as a commit",
            serde_json::json!({"new": repeated('a', 64)}),
        ),
        (
            "a commit's length of hash as a journal",
            serde_json::json!({"journal": repeated('a', 40)}),
        ),
        (
            "a short hash as a commit",
            serde_json::json!({"new": "abcd123"}),
        ),
        (
            "a subject",
            serde_json::json!({"v": 1, "key": {"session_id": "a subject line"}}),
        ),
        (
            "an author",
            serde_json::json!({"v": 1, "adapter": {"author": "someone"}}),
        ),
        ("a null", serde_json::json!({"v": null})),
        ("a float", serde_json::json!({"v": 1.5})),
    ];
    for (name, value) in cases {
        assert!(!not_kept(&value, &ids).is_empty(), "{name}");
    }
}
