//! `tokenprobe correct`, run as a program over a ledger the test builds: the
//! session records of the core's synthetic fixtures (made-up data; see their
//! README) imported with the command itself, the commit sightings a hook keeps
//! written into the same directory by the core, and the corrections made with the
//! command, so that neither `tokenprobe hook` nor git has to run. Each test has a
//! ledger directory of its own under the target directory.
#![cfg(feature = "cli")]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicI64, Ordering};

use serde_json::{Value, json};
use tokenprobe::app::ports::AdapterId;
use tokenprobe::app::ports::hook::SightingStore;
use tokenprobe::domain::attributes::Attributes;
use tokenprobe::domain::commit::{
    Candidate, CommitHash, EntryKind, HashLookup, JournalEntry, ObjectHash, ShortHash,
};
use tokenprobe::domain::ids::{AgentId, ModelId, PromptId, RequestId, SessionId, ToolCallId};
use tokenprobe::domain::journal::{
    HeadMarks, JournalId, JournalMark, JournalPlace, JournalsNow, Position, Tail,
};
use tokenprobe::domain::link::sighting::{
    CallEnd, CallSpan, CommitSighting, Printed, SightedCall, SightingContent,
};
use tokenprobe::domain::measured::{AbsentReason, Measured};
use tokenprobe::domain::nonempty::NonEmpty;
use tokenprobe::domain::observation::{Fact, ObservationKey, RunRef, SeenPlace, SeenRun};
use tokenprobe::domain::time::Timestamp;
use tokenprobe::domain::tokens::{CacheWriteSplit, TokenCounts};
use tokenprobe::infra::fact_store::files::FileLedger;
use tokenprobe::infra::ledger::open;
use tokenprobe::infra::rfc3339::{parse_time, time_text};

/// The two sessions of the fixture `two_sessions`, each with a main run and one
/// agent.
const SESSION_A: &str = "a5000000-0000-4000-8000-000000000000";
const SESSION_B: &str = "b5000000-0000-4000-8000-000000000000";
const AGENT_A: &str = "a5555555555555555";
/// An agent id no run of the ledger has calls of, which a sighting names.
const NO_CALLS: &str = "a9999999999999999";
/// An agent id that two runs of session A have, under different parents.
const TWICE: &str = "a7777777777777777";

/// What `conventions.time` says of every time the document writes.
const TIME_SENTENCE: &str = "RFC 3339 in UTC: YYYY-MM-DDTHH:MM:SS[.fraction]Z, the fraction of up to 9 digits written only when there is one";

// ---- running the program ------------------------------------------------------

fn fixture(name: &str) -> PathBuf {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tokenprobe-core/tests/fixtures/claude_code"
    ))
    .join(name)
}

fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("correct")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory is removed");
    }
    fs::create_dir_all(&dir).expect("the directory is created");
    dir
}

fn text_of(path: &Path) -> &str {
    path.to_str().expect("a text path")
}

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

/// Runs `tokenprobe --ledger <ledger> [--json] <arguments>` with no location
/// variable in its environment.
fn in_ledger(ledger: &Path, json: bool, arguments: &[&str]) -> Run {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tokenprobe"));
    command
        .arg("--ledger")
        .arg(ledger)
        .args(if json { &["--json"][..] } else { &[][..] })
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

/// The one JSON document a successful `--json` run printed.
fn document(run: &Run) -> Value {
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    assert_eq!(run.stderr, "");
    assert!(run.stdout.ends_with('\n'), "{:?}", run.stdout);
    assert_eq!(run.stdout.matches('\n').count(), 1, "{:?}", run.stdout);
    serde_json::from_str(&run.stdout).expect("standard output is one JSON document")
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

fn links(ledger: &Path, arguments: &[&str]) -> Value {
    let mut all = vec!["links"];
    all.extend_from_slice(arguments);
    document(&in_ledger(ledger, true, &all))
}

/// `tokenprobe correct <says> <hash of digit> --session <session> [--agent ..]`.
fn correct(ledger: &Path, says: &str, digit: char, session: &str, agent: Option<&str>) -> Run {
    let commit = hash(digit);
    let mut all = vec!["correct", says, commit.as_str(), "--session", session];
    if let Some(agent) = agent {
        all.extend_from_slice(&["--agent", agent]);
    }
    in_ledger(ledger, true, &all)
}

// ---- writing what a hook keeps --------------------------------------------------

struct Hook {
    files: FileLedger,
    adapter: AdapterId,
    clock: AtomicI64,
}

impl Hook {
    fn at(ledger: &Path) -> Hook {
        Hook {
            files: FileLedger::open(ledger).expect("the ledger is opened"),
            adapter: AdapterId::new("test-hook", "1").expect("a valid adapter"),
            clock: AtomicI64::new(1_700_000_000_000_000_000),
        }
    }

    fn keep(&self, content: SightingContent) {
        let seen_at = self.clock.fetch_add(1, Ordering::SeqCst);
        let sighting = CommitSighting::new(Timestamp::from_unix_nanos(seen_at), content);
        self.files
            .put_sighting(&sighting, &self.adapter)
            .expect("the sighting is kept");
    }
}

fn named(session_text: &str, agent_text: Option<&str>) -> SeenRun {
    let session = SessionId::try_from(session_text).expect("a valid session id");
    let place = match agent_text {
        None => SeenPlace::Main,
        Some(text) => SeenPlace::Agent(AgentId::try_from(text).expect("a valid agent id")),
    };
    SeenRun::new(session, place)
}

fn commit(digit: char) -> CommitHash {
    let text = digit.to_string().repeat(40);
    CommitHash::from_object(ObjectHash::try_from(text.as_str()).expect("40 hex digits"))
}

fn hash(digit: char) -> String {
    commit(digit).as_str().to_owned()
}

fn made(new: char) -> JournalEntry {
    JournalEntry::new(commit(new), EntryKind::Other { old: None })
}

fn adding(entries: Vec<JournalEntry>) -> CallSpan {
    let place = JournalPlace::new(std::num::NonZeroU64::new(3).expect("a place is 1 or more"));
    let journal = JournalId::from_sha256(&[1; 32]);
    let newest = made('0');
    let mark = JournalMark::Kept(Position::new(place, newest.clone()));
    let marks = HeadMarks::new(NonEmpty::with_head((journal, mark), vec![])).expect("one journal");
    let now = JournalsNow::new(vec![]).expect("none listed");
    let spans = marks.since(&now, |_| {
        let mut read = vec![newest.clone()];
        read.extend(entries.clone());
        Tail::Entries(read)
    });
    CallSpan::Journals(spans)
}

fn call(run: &SeenRun, id: &str, digit: char, span: CallSpan) -> SightingContent {
    let short = ShortHash::try_from(&hash(digit)[..7]).expect("7 hex digits");
    let candidates = vec![Candidate::Commit(commit(digit))];
    let printed = Printed::Answered(HashLookup::new(short, candidates).expect("a prefix"));
    let id = ToolCallId::try_from(id).expect("a valid tool call id");
    let end = CallEnd::Succeeded(vec![printed]);
    SightingContent::new(run.clone(), SightedCall::Identified { id, end, span })
}

/// A ledger of the fixture `two_sessions` with these sightings:
///
/// | commit | what the sightings say |
/// |--------|------------------------|
/// | 1 | session A, main: named and added: a record |
/// | 8 | session A, an agent no call of the ledger is in: named and added: a record |
fn ledger_of(name: &str) -> PathBuf {
    let ledger = fresh_dir(name);
    let run = in_ledger(
        &ledger,
        true,
        &["import", text_of(&fixture("two_sessions"))],
    );
    document(&run);
    let hook = Hook::at(&ledger);
    let main_a = named(SESSION_A, None);
    let nowhere = named(SESSION_A, Some(NO_CALLS));
    hook.keep(call(&main_a, "toolu_a1", '1', adding(vec![made('1')])));
    hook.keep(call(&nowhere, "toolu_a7", '8', adding(vec![made('8')])));
    ledger
}

/// A fact of the event path, for `session_text`, in `run`.
fn fact(session_text: &str, request: &str, run: RunRef) -> Fact {
    Fact::new(
        ObservationKey::Event(RequestId::try_from(request).expect("a valid request id")),
        SessionId::try_from(session_text).expect("a valid session id"),
        run,
        Measured::Present(PromptId::try_from("p1").expect("a valid prompt id")),
        ModelId::try_from("model-a").expect("a valid model id"),
        Measured::Present(Timestamp::from_unix_nanos(1_000)),
        TokenCounts::new(1, 2, 3, 4),
        Measured::Present(CacheWriteSplit::new(2, 2)),
        Measured::Absent(AbsentReason::NotCarried),
        Attributes::new(Vec::new()).expect("no attribute"),
    )
}

/// The ledger of `ledger_of`, and two runs of session A with one agent id under
/// two parents, which a correction's run, that names no parent, cannot tell
/// apart.
fn ambiguous_ledger(name: &str) -> PathBuf {
    let ledger = ledger_of(name);
    let agent = |text: &str| AgentId::try_from(text).expect("a valid agent id");
    let under_main = RunRef::from_ids(Some(agent(TWICE)), None).expect("a run");
    let under_agent = RunRef::from_ids(Some(agent(TWICE)), Some(agent(AGENT_A))).expect("a run");
    open(&ledger)
        .expect("the ledger is opened")
        .ingest(
            &AdapterId::new("test-events", "1").expect("a valid adapter"),
            vec![
                fact(SESSION_A, "req_tw0000000000000000000001", under_main),
                fact(SESSION_A, "req_tw0000000000000000000002", under_agent),
            ],
        )
        .expect("the facts are ingested");
    ledger
}

// ---- reading the output ---------------------------------------------------------

fn item<'a>(doc: &'a Value, list: &str, digit: char) -> &'a Value {
    doc[list]
        .as_array()
        .unwrap_or_else(|| panic!("{list} is a list"))
        .iter()
        .find(|entry| entry["commit"] == hash(digit))
        .unwrap_or_else(|| panic!("no commit {digit} in {list}: {doc}"))
}

fn number(value: &Value) -> u64 {
    value.as_u64().expect("a count")
}

/// Every file under `dir`, with its bytes, by path.
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(current) = pending.pop() {
        let Ok(entries) = fs::read_dir(&current) else {
            continue;
        };
        for entry in entries {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                pending.push(path);
            } else {
                let bytes = fs::read(&path).expect("a readable file");
                found.insert(path, bytes);
            }
        }
    }
    found
}

fn correction_path(ledger: &Path, key: &str) -> PathBuf {
    ledger
        .join("corrections")
        .join("v1")
        .join(&key[..2])
        .join(format!("{key}.json"))
}

// ---- what a correction changes ---------------------------------------------------

#[test]
fn a_correction_that_a_run_made_a_commit_is_an_estimate_that_counts_only_with_estimates() {
    let ledger = ledger_of("made");
    let before = links(&ledger, &[]);
    assert_eq!(number(&before["share"]["record"]["count"]), 2);
    assert_eq!(item(&before, "links", '1')["made_by"], "sightings");

    let kept = correct(&ledger, "made", '1', SESSION_A, Some(AGENT_A));
    let said = document(&kept);
    assert_eq!(said["v"], 2);
    assert_eq!(said["kept"], "new");
    assert_eq!(said["conventions"], json!({"time": TIME_SENTENCE}));
    // `conventions` is written between `kept` and `correction`.
    let (kept_at, conventions_at, correction_at) = (
        kept.stdout.find(r#""kept":"#).expect("kept"),
        kept.stdout.find(r#""conventions":"#).expect("conventions"),
        kept.stdout.find(r#""correction":"#).expect("correction"),
    );
    assert!(
        kept_at < conventions_at && conventions_at < correction_at,
        "{}",
        kept.stdout
    );
    let correction = &said["correction"];
    assert_eq!(correction["commit"], hash('1'));
    assert_eq!(correction["session"], SESSION_A);
    assert_eq!(correction["run"], json!({"kind": "agent", "id": AGENT_A}));
    assert_eq!(correction["says"], "made");
    assert!(correction["after"].is_null());
    assert_eq!(correction["key"].as_str().expect("a key").len(), 64);
    let made_at = correction["made_at"].as_str().expect("a time");
    assert!(made_at.ends_with('Z'), "{made_at}");
    let made = parse_time(made_at).expect("an RFC 3339 moment");
    assert_eq!(time_text(made), made_at);

    // Records only: the run the correction names is an estimate, which does not
    // count, and the rule's record is what it replaced.
    let after = links(&ledger, &[]);
    let unlinked = item(&after, "unlinked", '1');
    // One correction, one text for its time, in both documents.
    assert_eq!(unlinked["correction"]["made_at"], made_at);
    assert_eq!(unlinked["corrections"][0]["made_at"], made_at);
    assert_eq!(unlinked["reason"], "correction_not_counted");
    assert_eq!(unlinked["run"]["in_ledger"], true);
    assert_eq!(unlinked["run"]["id"], AGENT_A);
    assert_eq!(unlinked["correction"]["says"], "made");
    assert_eq!(unlinked["corrections"].as_array().expect("a list").len(), 1);
    assert_eq!(unlinked["replaced"]["made_by"], "sightings");
    assert_eq!(unlinked["replaced"]["strength"], "record");
    assert_eq!(
        unlinked["replaced"]["claims"]
            .as_array()
            .expect("a list")
            .len(),
        1
    );
    assert_eq!(unlinked["claims"].as_array().expect("a list").len(), 1);
    assert_eq!(number(&after["share"]["record"]["count"]), 1);
    assert_eq!(number(&after["share"]["unlinked"]["count"]), 1);
    assert_eq!(number(&after["share"]["unlinked"]["by_correction"]), 1);
    assert_eq!(number(&after["corrections_of_unclaimed_commits"]), 0);

    // With estimates: the commit is linked to the run, by the correction.
    let counted = links(&ledger, &["--estimates"]);
    let link = item(&counted, "links", '1');
    assert_eq!(link["made_by"], "correction");
    assert_eq!(link["evidence"], "correction");
    assert_eq!(link["strength"], "estimate");
    assert_eq!(link["run"]["id"], AGENT_A);
    assert_eq!(link["claims"], json!([]));
    assert_eq!(link["correction"]["says"], "made");
    assert_eq!(link["replaced"]["made_by"], "sightings");
    assert_eq!(
        link["replaced"]["claims"].as_array().expect("a list").len(),
        1
    );
    assert_eq!(number(&counted["share"]["estimate"]["count"]), 1);
    assert_eq!(number(&counted["share"]["estimate"]["by_correction"]), 1);
    assert_eq!(number(&counted["share"]["record"]["by_correction"]), 0);
}

#[test]
fn a_correction_that_a_run_did_not_make_a_commit_removes_the_link_under_every_policy() {
    let ledger = ledger_of("not_made");
    let said = document(&correct(&ledger, "not-made", '1', SESSION_A, None));
    assert_eq!(said["correction"]["says"], "not_made");
    assert_eq!(said["correction"]["run"], json!({"kind": "main"}));

    for arguments in [&[][..], &["--estimates"][..]] {
        let doc = links(&ledger, arguments);
        let removed = item(&doc, "unlinked", '1');
        assert_eq!(removed["reason"], "removed_by_correction", "{arguments:?}");
        assert_eq!(removed["run"]["kind"], "main");
        assert_eq!(removed["replaced"]["made_by"], "sightings");
        assert_eq!(number(&doc["share"]["unlinked"]["by_correction"]), 1);
        // The parts still add up to the totals.
        let parts = number(&doc["parts"]["linked"]["calls"])
            + number(&doc["parts"]["no_link"]["calls"])
            + number(&doc["parts"]["not_observed"]["calls"]);
        assert_eq!(parts, number(&doc["totals"]["calls"]));
        // Commit 8, which no correction decides, is as it was.
        assert_eq!(item(&doc, "links", '8')["made_by"], "sightings");
    }
}

#[test]
fn what_was_in_the_ledger_before_is_in_it_after_and_the_corrections_follow_each_other() {
    let ledger = ledger_of("keeps");
    let sightings_before = snapshot(&ledger.join("sightings"));
    let facts_before = snapshot(&ledger.join("facts"));
    assert!(!sightings_before.is_empty());

    let first = document(&correct(&ledger, "made", '1', SESSION_A, Some(AGENT_A)));
    let second = document(&correct(&ledger, "not-made", '1', SESSION_A, Some(AGENT_A)));
    assert_eq!(snapshot(&ledger.join("sightings")), sightings_before);
    assert_eq!(snapshot(&ledger.join("facts")), facts_before);

    let key = |doc: &Value| doc["correction"]["key"].as_str().expect("a key").to_owned();
    assert_eq!(second["correction"]["after"], key(&first));
    assert_eq!(snapshot(&ledger.join("corrections")).len(), 2);
    assert!(correction_path(&ledger, &key(&first)).is_file());
    assert!(correction_path(&ledger, &key(&second)).is_file());

    // The commit has both, in their order, and is back to what the rule said.
    let doc = links(&ledger, &[]);
    let linked = item(&doc, "links", '1');
    let chain: Vec<&Value> = linked["corrections"]
        .as_array()
        .expect("a list")
        .iter()
        .collect();
    assert_eq!(chain.len(), 2);
    assert_eq!(chain[0]["key"], key(&first));
    assert_eq!(chain[1]["key"], key(&second));
    assert_eq!(linked["made_by"], "sightings");
    assert!(linked["correction"].is_null());
    assert!(linked["replaced"].is_null());
}

#[test]
fn a_correction_that_says_what_the_rule_says_checks_it_and_keeps_the_record() {
    let ledger = ledger_of("confirmed");
    document(&correct(&ledger, "made", '1', SESSION_A, None));
    let doc = links(&ledger, &[]);
    let link = item(&doc, "links", '1');
    assert_eq!(link["made_by"], "sightings");
    assert_eq!(link["strength"], "record");
    assert_eq!(link["correction"]["says"], "made");
    assert!(link["replaced"].is_null());
    assert_eq!(number(&doc["share"]["record"]["count"]), 2);
    assert_eq!(number(&doc["share"]["record"]["by_correction"]), 0);
}

#[test]
fn the_same_words_twice_are_two_corrections_and_a_commit_decides_as_with_one() {
    let ledger = ledger_of("twice");
    let once = document(&correct(&ledger, "made", '1', SESSION_A, Some(AGENT_A)));
    let again = document(&correct(&ledger, "made", '1', SESSION_A, Some(AGENT_A)));
    assert_eq!(once["kept"], "new");
    assert_eq!(again["kept"], "new");
    assert_eq!(again["correction"]["after"], once["correction"]["key"]);
    let doc = links(&ledger, &["--estimates"]);
    let link = item(&doc, "links", '1');
    assert_eq!(link["made_by"], "correction");
    assert_eq!(link["corrections"].as_array().expect("a list").len(), 2);
}

#[test]
fn a_correction_of_a_run_with_no_calls_is_a_link_to_a_run_with_no_calls() {
    let ledger = ledger_of("no_calls");
    document(&correct(&ledger, "made", '1', SESSION_A, Some(NO_CALLS)));
    let before = links(&ledger, &["--estimates"]);
    // Commit 8 is already linked to that run, by its sighting.
    assert_eq!(number(&before["linked_without_calls"]), 2);
    let link = item(&before, "links", '1');
    assert_eq!(link["run"]["in_ledger"], false);
    assert_eq!(link["made_by"], "correction");
}

#[test]
fn a_commit_a_correction_decides_is_in_the_range_of_the_session_of_its_run() {
    let ledger = ledger_of("range");
    document(&correct(&ledger, "made", '1', SESSION_B, None));
    let commits = |doc: &Value| -> Vec<String> {
        ["links", "unlinked"]
            .iter()
            .flat_map(|list| doc[list].as_array().expect("a list").iter())
            .map(|entry| entry["commit"].as_str().expect("a hash").to_owned())
            .collect()
    };
    // Session B has no sighting, so only a correction can put commit 1 in its
    // range; and with estimates it is linked to the run of session B.
    let in_b = links(&ledger, &["--session", SESSION_B, "--estimates"]);
    assert_eq!(commits(&in_b), vec![hash('1')]);
    assert_eq!(item(&in_b, "links", '1')["run"]["session"], SESSION_B);
    // Records only, the correction names a run that cannot count: it decides the
    // commit all the same, so it is in the range.
    let default_b = links(&ledger, &["--session", SESSION_B]);
    assert_eq!(commits(&default_b), vec![hash('1')]);
    // Session A claims the commit, and has it too.
    let in_a = links(&ledger, &["--session", SESSION_A, "--estimates"]);
    assert!(commits(&in_a).contains(&hash('1')));
    // A session that neither claims it nor is named by a correction does not.
    let other = ledger_of("range_other");
    document(&correct(&other, "made", '1', SESSION_A, None));
    let doc = links(&other, &["--session", SESSION_B]);
    assert!(commits(&doc).is_empty());
}

// ---- what is refused ------------------------------------------------------------

#[test]
fn a_hash_that_no_sighting_claims_is_refused_and_nothing_is_written() {
    let ledger = ledger_of("unknown_commit");
    let run = correct(&ledger, "made", '5', SESSION_A, None);
    let line = failure(&run);
    assert!(
        line.starts_with("tokenprobe: the correction is not recorded: "),
        "{line}"
    );
    assert!(
        line.contains(&format!(
            "no sighting in the ledger claims the commit {}, so it has no link to correct",
            hash('5')
        )),
        "{line}"
    );
    assert!(!ledger.join("corrections").exists());
}

#[test]
fn a_run_that_nothing_in_the_ledger_names_is_refused() {
    let ledger = ledger_of("unknown_run");
    for (session, agent, words) in [
        (
            "no_such_session",
            None,
            "the main run of session no_such_session",
        ),
        (
            SESSION_A,
            Some("a0000000000000000"),
            "agent a0000000000000000 of session",
        ),
    ] {
        let run = correct(&ledger, "made", '1', session, agent);
        let line = failure(&run);
        assert!(
            line.contains("the ledger has no call and no sighting of ") && line.contains(words),
            "{line}"
        );
    }
    assert!(!ledger.join("corrections").exists());
}

#[test]
fn a_hash_that_is_not_a_full_hash_is_refused_before_the_ledger_is_opened() {
    // No ledger is at this directory: the hash is what is wrong, and it is found
    // first.
    let missing = fresh_dir("hash_form").join("no_ledger_here");
    let upper = "A".repeat(40);
    let long = "1".repeat(41);
    for text in ["1234567", upper.as_str(), long.as_str()] {
        let run = in_ledger(
            &missing,
            true,
            &["correct", "made", text, "--session", SESSION_A],
        );
        let line = failure(&run);
        assert!(
            line.starts_with("tokenprobe: the commit given is not a full hash"),
            "{line}"
        );
    }
    let run = in_ledger(
        &missing,
        true,
        &[
            "correct",
            "made",
            &hash('1'),
            "--session",
            SESSION_A,
            "--agent",
            "",
        ],
    );
    assert!(failure(&run).starts_with("tokenprobe: the agent id given to --agent is not valid"));
    assert!(!missing.exists());
}

#[test]
fn a_directory_that_is_not_a_ledger_is_refused_and_nothing_is_made_in_it() {
    let parent = fresh_dir("not_a_ledger");
    let absent = parent.join("absent");
    let empty = parent.join("empty");
    fs::create_dir(&empty).expect("a directory");
    for path in [&absent, &empty] {
        let commit = hash('1');
        let run = in_ledger(
            path,
            true,
            &["correct", "made", commit.as_str(), "--session", SESSION_A],
        );
        let line = failure(&run);
        let named = path.to_str().expect("a text path");
        assert!(line.contains(&format!("{named} is not a ledger")), "{line}");
    }
    // The directory that was not there is not made, and the empty one stays so:
    // the command is a writing one, and still opens to read first.
    assert!(!absent.exists());
    assert_eq!(fs::read_dir(&empty).expect("a directory").count(), 0);
}

#[test]
fn a_correction_that_a_run_did_not_make_a_commit_needs_something_that_says_it_did() {
    let ledger = ledger_of("no_such_link");
    let run = correct(&ledger, "not-made", '1', SESSION_B, None);
    let line = failure(&run);
    assert!(line.contains("so there is no link to remove"), "{line}");
    assert!(!ledger.join("corrections").exists());

    // A correction says session B made it: now there is a link of it to remove.
    document(&correct(&ledger, "made", '1', SESSION_B, None));
    document(&correct(&ledger, "not-made", '1', SESSION_B, None));
    // And once removed, it is not there to remove again.
    let again = correct(&ledger, "not-made", '1', SESSION_B, None);
    assert!(failure(&again).contains("so there is no link to remove"));
}

#[test]
fn corrections_that_are_not_one_chain_stop_links_and_correct_and_name_what_to_move() {
    let ledger = ledger_of("broken");
    let first = document(&correct(&ledger, "made", '1', SESSION_A, Some(AGENT_A)));
    let second = document(&correct(&ledger, "not-made", '1', SESSION_A, Some(AGENT_A)));
    let key = |doc: &Value| doc["correction"]["key"].as_str().expect("a key").to_owned();
    fs::remove_file(correction_path(&ledger, &key(&first))).expect("moved out of the ledger");

    for run in [
        in_ledger(&ledger, true, &["links"]),
        correct(&ledger, "made", '1', SESSION_A, None),
    ] {
        let line = failure(&run);
        assert!(line.contains(&key(&second)), "{line}");
        assert!(
            line.contains("follow no correction kept for their commit"),
            "{line}"
        );
        assert!(
            line.contains("move these files out of the ledger"),
            "{line}"
        );
    }
}

#[test]
fn a_correction_file_that_cannot_be_read_is_a_damaged_file_and_links_goes_on() {
    let ledger = ledger_of("unreadable");
    let said = document(&correct(&ledger, "made", '1', SESSION_A, None));
    let key = said["correction"]["key"]
        .as_str()
        .expect("a key")
        .to_owned();
    let path = correction_path(&ledger, &key);
    fs::write(&path, "{").expect("damaged");

    // `links` answers as it does for any ledger, and the file is named beside the
    // figures: the correction it held is not counted.
    let doc = document(&in_ledger(&ledger, true, &["links"]));
    assert_eq!(number(&doc["damaged_files"]["count"]), 1, "{doc}");
    let files = doc["damaged_files"]["files"].as_array().expect("a list");
    assert_eq!(files.len(), 1, "{doc}");
    let named = files[0]["path"].as_str().expect("a path");
    assert!(named.contains(&key), "{named}");
    assert!(!named.starts_with('/'), "relative to the ledger: {named}");
    assert!(
        files[0]["reason"]
            .as_str()
            .is_some_and(|text| !text.is_empty()),
        "{doc}"
    );
    // What the correction said is not counted: the rule's record stands.
    assert_eq!(number(&doc["share"]["record"]["count"]), 2);
    assert_eq!(number(&doc["unreadable_records"]), 0);

    // The text says it too, as a count and then the file with its reason.
    let text = in_ledger(&ledger, false, &["links"]);
    assert_eq!(text.code, Some(0), "stderr: {}", text.stderr);
    let lines: Vec<&str> = text.stdout.lines().collect();
    assert!(lines.contains(&"damaged files: 1"), "{lines:?}");
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("  ") && line.contains(&key)),
        "{lines:?}"
    );
}

#[test]
fn a_correction_that_follows_one_that_cannot_be_read_is_counted_with_it_and_links_goes_on() {
    let ledger = ledger_of("unreadable_in_chain");
    let first = document(&correct(&ledger, "made", '1', SESSION_A, Some(AGENT_A)));
    let second = document(&correct(&ledger, "not-made", '1', SESSION_A, Some(AGENT_A)));
    let third = document(&correct(&ledger, "made", '1', SESSION_A, Some(AGENT_A)));
    let key = |doc: &Value| doc["correction"]["key"].as_str().expect("a key").to_owned();
    fs::write(correction_path(&ledger, &key(&second)), "{").expect("damaged");

    let doc = document(&in_ledger(&ledger, true, &["links", "--estimates"]));
    // The damaged correction and the one that follows it are both counted.
    assert_eq!(number(&doc["damaged_files"]["count"]), 2, "{doc}");
    let named: Vec<&str> = doc["damaged_files"]["files"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|file| file["path"].as_str().expect("a path"))
        .collect();
    assert!(named[0].contains(&key(&second)), "{named:?}");
    assert!(named[1].contains(&key(&third)), "{named:?}");
    let reason = doc["damaged_files"]["files"][1]["reason"]
        .as_str()
        .expect("a reason");
    assert!(
        reason.contains("follows a correction that cannot be read"),
        "{reason}"
    );
    // The first correction stands, and decides the commit.
    let link = item(&doc, "links", '1');
    assert_eq!(link["made_by"], "correction");
    let chain = link["corrections"].as_array().expect("a list");
    assert_eq!(chain.len(), 1, "{doc}");
    assert_eq!(chain[0]["key"], key(&first));
}

// ---- the text ---------------------------------------------------------------------

#[test]
fn the_text_says_what_was_kept_and_when_and_links_says_it_after() {
    let ledger = ledger_of("text");
    let run = in_ledger(
        &ledger,
        false,
        &["correct", "not-made", &hash('1'), "--session", SESSION_A],
    );
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    let lines: Vec<&str> = run.stdout.lines().collect();
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[0].starts_with("ledger: "), "{lines:?}");
    assert_eq!(
        lines[1],
        format!(
            "correction kept: the main run of session {SESSION_A} did not make {}",
            hash('1')
        )
    );
    let time = lines[2].strip_prefix("made at: ").expect("a time");
    // `2023-11-14T22:13:20Z`, or with a fraction.
    assert!(
        time.ends_with('Z') && time.contains('T') && time.starts_with("20"),
        "{time}"
    );

    let text = in_ledger(&ledger, false, &["links"]);
    assert_eq!(text.code, Some(0), "stderr: {}", text.stderr);
    let lines: Vec<&str> = text.stdout.lines().collect();
    assert!(
        lines.iter().any(|line| line
            .starts_with(&format!("not linked: {}: a correction at ", hash('1')))
            && line.ends_with("did not make it; the link to it is removed")),
        "{lines:?}"
    );
    assert!(
        lines.contains(&"corrections of commits no sighting claims: 0"),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("not linked: ") && line.ends_with("(1 by a correction)")),
        "{lines:?}"
    );
    // What the rule judged and the correction replaced, as one whole line.
    let replaced = format!(
        "  replaced: linked to main (session {SESSION_A}) by record, named in the output and \
         added to a journal"
    );
    assert!(lines.contains(&replaced.as_str()), "{lines:?}");
    // The run of a link that was removed is said to be removed, and not to be the
    // run the commit would be linked to.
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("  removed link to: main (session ")),
        "{lines:?}"
    );
    assert!(
        !lines
            .iter()
            .any(|line| line.starts_with("  would be linked to: ")),
        "{lines:?}"
    );
}

#[test]
fn the_text_of_a_run_that_would_be_linked_says_so() {
    let ledger = ledger_of("would_be");
    document(&correct(&ledger, "made", '1', SESSION_A, Some(AGENT_A)));
    let text = in_ledger(&ledger, false, &["links"]);
    assert_eq!(text.code, Some(0), "stderr: {}", text.stderr);
    let lines: Vec<&str> = text.stdout.lines().collect();
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("  would be linked to: agent ")),
        "{lines:?}"
    );
    assert!(
        !lines
            .iter()
            .any(|line| line.starts_with("  removed link to: ")),
        "{lines:?}"
    );
}

/// The lines of the text of `links`.
fn text_lines(ledger: &Path, arguments: &[&str]) -> Vec<String> {
    let mut all = vec!["links"];
    all.extend_from_slice(arguments);
    let run = in_ledger(ledger, false, &all);
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    assert_eq!(run.stderr, "");
    run.stdout.lines().map(str::to_owned).collect()
}

#[test]
fn the_text_of_a_link_a_correction_made_is_one_line_and_says_what_it_replaced() {
    let ledger = ledger_of("link_line_made");
    let kept = document(&correct(&ledger, "made", '1', SESSION_A, Some(AGENT_A)));
    let at = kept["correction"]["made_at"].as_str().expect("a time");
    let lines = text_lines(&ledger, &["--estimates"]);
    // The link the correction made, as an estimate, with no claim to rest on.
    let link = format!(
        "link: {} to agent {AGENT_A}, started by main (session {SESSION_A}): made by a \
         correction at {at}, an estimate",
        hash('1')
    );
    assert!(lines.contains(&link), "{lines:?}");
    // What the rule judged of the commit and the correction replaced.
    let replaced = format!(
        "  replaced: linked to main (session {SESSION_A}) by record, named in the output and \
         added to a journal"
    );
    assert!(lines.contains(&replaced), "{lines:?}");
}

#[test]
fn the_text_of_a_link_a_correction_checked_ends_with_the_correction_that_checked_it() {
    let ledger = ledger_of("link_line_checked");
    let kept = document(&correct(&ledger, "made", '1', SESSION_A, None));
    let at = kept["correction"]["made_at"].as_str().expect("a time");
    let lines = text_lines(&ledger, &[]);
    let link = format!(
        "link: {} to main (session {SESSION_A}): record, named in the output and added to a \
         journal; checked by a correction at {at}",
        hash('1')
    );
    assert!(lines.contains(&link), "{lines:?}");
    // A correction that only checked the rule replaced nothing.
    assert!(
        !lines.iter().any(|line| line.starts_with("  replaced: ")),
        "{lines:?}"
    );
}

// ---- a run that is two runs, and corrections that overlap ------------------------

#[test]
fn a_run_that_is_two_runs_of_the_ledger_is_recorded_and_left_unlinked_under_every_policy() {
    let ledger = ambiguous_ledger("ambiguous");
    let said = document(&correct(&ledger, "made", '1', SESSION_A, Some(TWICE)));
    assert_eq!(said["kept"], "new");
    for arguments in [&[][..], &["--estimates"][..]] {
        let doc = links(&ledger, arguments);
        let unlinked = item(&doc, "unlinked", '1');
        assert_eq!(
            unlinked["reason"], "correction_run_ambiguous",
            "{arguments:?}"
        );
        assert_eq!(unlinked["ledger_runs"].as_array().expect("a list").len(), 2);
        assert_eq!(
            unlinked["correction"]["run"],
            json!({"kind": "agent", "id": TWICE})
        );
        assert_eq!(unlinked["replaced"]["made_by"], "sightings");
        assert_eq!(number(&doc["share"]["unlinked"]["by_correction"]), 1);
    }
    let text = in_ledger(&ledger, false, &["links"]);
    assert!(
        text.stdout
            .lines()
            .any(|line| line.contains("and that run matches two or more runs of the ledger")),
        "{}",
        text.stdout
    );
}

#[test]
fn a_later_made_wins_and_a_different_run_does_not_cancel_another() {
    let ledger = ledger_of("overlap");
    document(&correct(&ledger, "made", '1', SESSION_A, Some(AGENT_A)));
    document(&correct(&ledger, "made", '1', SESSION_B, None));
    // The later `made` takes the place of the earlier one.
    let doc = links(&ledger, &["--estimates"]);
    let link = item(&doc, "links", '1');
    assert_eq!(link["made_by"], "correction");
    assert_eq!(link["run"]["session"], SESSION_B);
    assert_eq!(link["corrections"].as_array().expect("a list").len(), 2);

    // A removal of one run and a `made` of another do not cancel each other: the
    // rule's link of commit 1 to the main run of session A is removed, and the
    // agent of session A is said to have made it. Commit 8, which the rule links
    // to a run with no calls, is said to be made by the main run of session B.
    let other = ledger_of("overlap_other");
    document(&correct(&other, "made", '8', SESSION_B, None));
    document(&correct(&other, "not-made", '1', SESSION_A, None));
    document(&correct(&other, "made", '1', SESSION_A, Some(AGENT_A)));
    let default = links(&other, &[]);
    assert_eq!(
        item(&default, "unlinked", '1')["reason"],
        "correction_not_counted"
    );
    let counted = links(&other, &["--estimates"]);
    let link = item(&counted, "links", '1');
    assert_eq!(link["made_by"], "correction");
    assert_eq!(link["run"]["id"], AGENT_A);
    // Commit 8 is decided by the run of session B, and the rule's link is not
    // checked, since the run is another.
    assert_eq!(item(&counted, "links", '8')["run"]["session"], SESSION_B);
}

#[test]
fn the_text_and_the_json_of_a_corrected_ledger_count_the_same() {
    let ledger = ledger_of("same_counts");
    document(&correct(&ledger, "made", '1', SESSION_A, Some(AGENT_A)));
    document(&correct(
        &ledger,
        "not-made",
        '8',
        SESSION_A,
        Some(NO_CALLS),
    ));
    for arguments in [&[][..], &["--estimates"][..]] {
        let doc = links(&ledger, arguments);
        let mut all = vec!["links"];
        all.extend_from_slice(arguments);
        let text = in_ledger(&ledger, false, &all);
        assert_eq!(text.code, Some(0), "stderr: {}", text.stderr);
        let lines: Vec<&str> = text.stdout.lines().collect();
        let count = |prefix: &str| lines.iter().filter(|line| line.starts_with(prefix)).count();
        assert_eq!(
            count("link: "),
            doc["links"].as_array().expect("a list").len()
        );
        let unlinked_in_text = lines
            .iter()
            .filter(|line| {
                line.starts_with("not linked: ") && line.len() > "not linked: ".len() + 40
            })
            .count();
        assert_eq!(
            unlinked_in_text,
            doc["unlinked"].as_array().expect("a list").len(),
            "{arguments:?}"
        );
        // A part of the share says how many a correction decided, in the text as
        // in the document.
        for (part, label) in [
            ("record", "linked by record: "),
            ("estimate", "linked by estimate: "),
            ("unlinked", "not linked: "),
        ] {
            let said = number(&doc["share"][part]["by_correction"]);
            let line = lines
                .iter()
                .find(|line| line.starts_with(label) && line.contains(" of "))
                .unwrap_or_else(|| panic!("no line {label}: {lines:?}"));
            let suffix = format!("({said} by a correction)");
            assert_eq!(line.ends_with(&suffix), said > 0, "{part}: {line}");
        }
    }
}
