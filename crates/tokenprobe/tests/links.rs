//! `tokenprobe links`, run as a program over a ledger the test builds: the
//! session records of the core's synthetic fixtures (made-up data; see their
//! README) imported with the command itself, and the commit sightings a hook
//! keeps written into the same directory by the core, called from the test, so
//! that neither `tokenprobe hook` nor git has to run. Each test has a ledger
//! directory of its own under the target directory.
#![cfg(feature = "cli")]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicI64, Ordering};

use serde_json::Value;
use serde_json::value::RawValue;
use tokenprobe::app::ports::AdapterId;
use tokenprobe::app::ports::hook::SightingStore;
use tokenprobe::domain::attributes::Attributes;
use tokenprobe::domain::commit::{
    Candidate, CommitHash, EntryKind, HashLookup, JournalEntry, ObjectHash, ShortHash,
};
use tokenprobe::domain::cost::Decimal;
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

#[allow(
    dead_code,
    reason = "a helper shared by several test targets; each uses part of it"
)]
mod members;

/// The two sessions of the fixture `two_sessions`, each with a main run and one
/// agent.
const SESSION_A: &str = "a5000000-0000-4000-8000-000000000000";
const SESSION_B: &str = "b5000000-0000-4000-8000-000000000000";
const AGENT_A: &str = "a5555555555555555";
const AGENT_B: &str = "a6666666666666666";
/// An agent id that two runs of session A have, under different parents.
const TWICE: &str = "a7777777777777777";
/// An agent id no run of the ledger has.
const NO_CALLS: &str = "a9999999999999999";

const NOTICE: &str = "Neither the reported cost nor a computed cost is a bill.";

/// What `conventions.time` says of every time the document writes.
const TIME_SENTENCE: &str = "RFC 3339 in UTC: YYYY-MM-DDTHH:MM:SS[.fraction]Z, the fraction of up to 9 digits written only when there is one";

// ---- running the program ------------------------------------------------------

/// The directory of the transcript fixture `name`.
fn fixture(name: &str) -> PathBuf {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tokenprobe-core/tests/fixtures/claude_code"
    ))
    .join(name)
}

/// The made-up price table `name` of the core's fixtures.
fn prices_fixture(name: &str) -> PathBuf {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tokenprobe-core/tests/fixtures/prices"
    ))
    .join(name)
}

/// An empty directory for the test `name`, to hold a ledger.
fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("links")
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

/// A ledger with the fixture `case` imported.
fn imported(name: &str, case: &str) -> PathBuf {
    let ledger = fresh_dir(name);
    let run = in_ledger(&ledger, true, &["import", text_of(&fixture(case))]);
    document(&run);
    ledger
}

fn links(ledger: &Path, arguments: &[&str]) -> Value {
    let mut all = vec!["links"];
    all.extend_from_slice(arguments);
    document(&in_ledger(ledger, true, &all))
}

fn report(ledger: &Path, arguments: &[&str]) -> Value {
    let mut all = vec!["report"];
    all.extend_from_slice(arguments);
    document(&in_ledger(ledger, true, &all))
}

fn text_lines(ledger: &Path, arguments: &[&str]) -> Vec<String> {
    let mut all = vec!["links"];
    all.extend_from_slice(arguments);
    let run = in_ledger(ledger, false, &all);
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    assert_eq!(run.stderr, "");
    run.stdout.lines().map(str::to_owned).collect()
}

// ---- writing what a hook keeps ------------------------------------------------

/// The hook's store, over the ledger's directory.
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

    /// Keeps the sighting of `content`, seen a moment after the last one.
    fn keep(&self, content: SightingContent) {
        let seen_at = self.clock.fetch_add(1, Ordering::SeqCst);
        let sighting = CommitSighting::new(Timestamp::from_unix_nanos(seen_at), content);
        self.files
            .put_sighting(&sighting, &self.adapter)
            .expect("the sighting is kept");
    }
}

fn session(text: &str) -> SessionId {
    SessionId::try_from(text).expect("a valid session id")
}

fn agent(text: &str) -> AgentId {
    AgentId::try_from(text).expect("a valid agent id")
}

/// The run a hook names: the main run of `session_text`, or the agent's.
fn named(session_text: &str, agent_text: Option<&str>) -> SeenRun {
    let place = match agent_text {
        None => SeenPlace::Main,
        Some(text) => SeenPlace::Agent(agent(text)),
    };
    SeenRun::new(session(session_text), place)
}

/// The commit whose name is 40 times `digit`.
fn commit(digit: char) -> CommitHash {
    let text = digit.to_string().repeat(40);
    CommitHash::from_object(ObjectHash::try_from(text.as_str()).expect("40 hex digits"))
}

/// The text of the commit whose name is 40 times `digit`.
fn hash(digit: char) -> String {
    commit(digit).as_str().to_owned()
}

/// An entry of a journal of HEAD that made `new`.
fn made(new: char) -> JournalEntry {
    JournalEntry::new(commit(new), EntryKind::Other { old: None })
}

/// An entry of a journal of HEAD that amended `replaced` into `new`.
fn amended(replaced: char, new: char) -> JournalEntry {
    JournalEntry::new(
        commit(new),
        EntryKind::Amend {
            replaced: commit(replaced),
        },
    )
}

/// The entry every journal had at the position kept before a call.
fn newest() -> JournalEntry {
    made('0')
}

/// What journal 1 said when it held its position, at place 3, and gained
/// `entries`.
fn adding(entries: Vec<JournalEntry>) -> CallSpan {
    let place = JournalPlace::new(std::num::NonZeroU64::new(3).expect("a place is 1 or more"));
    let journal = JournalId::from_sha256(&[1; 32]);
    let mark = JournalMark::Kept(Position::new(place, newest()));
    let marks = HeadMarks::new(NonEmpty::with_head((journal, mark), vec![])).expect("one journal");
    let now = JournalsNow::new(vec![]).expect("none listed");
    let spans = marks.since(&now, |_| {
        let mut read = vec![newest()];
        read.extend(entries.clone());
        Tail::Entries(read)
    });
    CallSpan::Journals(spans)
}

/// What journal 1 said when its position was lost: it ends before it.
fn lost() -> CallSpan {
    let place = JournalPlace::new(std::num::NonZeroU64::new(3).expect("a place is 1 or more"));
    let journal = JournalId::from_sha256(&[1; 32]);
    let mark = JournalMark::Kept(Position::new(place, newest()));
    let marks = HeadMarks::new(NonEmpty::with_head((journal, mark), vec![])).expect("one journal");
    let now = JournalsNow::new(vec![]).expect("none listed");
    CallSpan::Journals(marks.since(&now, |_| Tail::Entries(vec![])))
}

/// A short hash, of a commit, as the output of a call printed it, with the
/// repository's answer: that commit.
fn printed(digit: char) -> Printed {
    let short = ShortHash::try_from(&hash(digit)[..7]).expect("7 hex digits");
    let candidates = vec![Candidate::Commit(commit(digit))];
    Printed::Answered(HashLookup::new(short, candidates).expect("a prefix"))
}

/// A short hash the repository found no object for.
fn unresolved() -> Printed {
    let short = ShortHash::try_from("eeeeeee").expect("7 hex digits");
    Printed::Answered(HashLookup::new(short, vec![]).expect("a prefix"))
}

/// A call of `run` with the id `id`, that succeeded and printed `named`.
fn call(run: &SeenRun, id: &str, named: &[char], span: CallSpan) -> SightingContent {
    let end = CallEnd::Succeeded(named.iter().map(|digit| printed(*digit)).collect());
    call_with(run, id, end, span)
}

fn call_with(run: &SeenRun, id: &str, end: CallEnd, span: CallSpan) -> SightingContent {
    let id = ToolCallId::try_from(id).expect("a valid tool call id");
    SightingContent::new(run.clone(), SightedCall::Identified { id, end, span })
}

/// A call of `run` the hook input of which had no id of the call.
fn unidentified(run: &SeenRun, named: &[char]) -> SightingContent {
    let end = CallEnd::Succeeded(named.iter().map(|digit| printed(*digit)).collect());
    SightingContent::new(run.clone(), SightedCall::Unidentified { end })
}

/// A fact of the event path, for `session_text`, in `run`.
fn fact(session_text: &str, request: &str, run: RunRef) -> Fact {
    Fact::new(
        ObservationKey::Event(RequestId::try_from(request).expect("a valid request id")),
        session(session_text),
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

/// The fixture `two_sessions`, and two runs of session A with one agent id under
/// two parents, which a hook's run, that names no parent, cannot tell apart.
fn with_ambiguous_agent(name: &str) -> PathBuf {
    let ledger = imported(name, "two_sessions");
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

/// A ledger with a commit for each reason a commit is left unlinked, a record, an
/// estimate, short hashes that name no commit and journals that could not be
/// read:
///
/// | commit | what the sightings say |
/// |--------|------------------------|
/// | 1 | session A, main: named and added: a record |
/// | 2 | session A, the agent: added, not named: an estimate |
/// | 3 | session A, main: one call names it and adds it, another adds it: one entry in two spans |
/// | 4 | session A, main, and session B, main: both only name it |
/// | 5 | session A, an agent id of two runs: named and added |
/// | 6 | session A, main, with no id of the call: only names it |
/// | 7 | session B, the agent: named and added |
/// | 8 | session A, an agent the ledger has no calls of: named and added |
fn reasons_ledger(name: &str) -> PathBuf {
    let ledger = with_ambiguous_agent(name);
    let hook = Hook::at(&ledger);
    let main_a = named(SESSION_A, None);
    let agent_a = named(SESSION_A, Some(AGENT_A));
    let main_b = named(SESSION_B, None);
    let agent_b = named(SESSION_B, Some(AGENT_B));
    let twice = named(SESSION_A, Some(TWICE));
    let nowhere = named(SESSION_A, Some(NO_CALLS));

    hook.keep(call(&main_a, "toolu_a1", &['1'], adding(vec![made('1')])));
    hook.keep(call(&agent_a, "toolu_a2", &[], adding(vec![made('2')])));
    hook.keep(call(&main_a, "toolu_a3", &['3'], adding(vec![made('3')])));
    hook.keep(call(&main_a, "toolu_a4", &[], adding(vec![made('3')])));
    hook.keep(call(&main_a, "toolu_a5", &['4'], CallSpan::NoMark));
    hook.keep(call(&main_b, "toolu_b1", &['4'], CallSpan::NoMark));
    hook.keep(call(&twice, "toolu_a6", &['5'], adding(vec![made('5')])));
    hook.keep(unidentified(&main_a, &['6']));
    hook.keep(call(&agent_b, "toolu_b2", &['7'], adding(vec![made('7')])));
    hook.keep(call(&nowhere, "toolu_a7", &['8'], adding(vec![made('8')])));
    // A call that printed a short hash no object has, and whose journal lost the
    // position kept before it.
    hook.keep(call_with(
        &main_a,
        "toolu_a8",
        CallEnd::Succeeded(vec![unresolved()]),
        lost(),
    ));
    ledger
}

// ---- reading the output -------------------------------------------------------

/// The entry of `list` (`links` or `unlinked`) of the commit 40 times `digit`.
fn item<'a>(doc: &'a Value, list: &str, digit: char) -> &'a Value {
    doc[list]
        .as_array()
        .unwrap_or_else(|| panic!("{list} is a list"))
        .iter()
        .find(|entry| entry["commit"] == hash(digit))
        .unwrap_or_else(|| panic!("no commit {digit} in {list}: {doc}"))
}

fn commits_of(doc: &Value, list: &str) -> Vec<String> {
    doc[list]
        .as_array()
        .expect("a list")
        .iter()
        .map(|entry| entry["commit"].as_str().expect("a text").to_owned())
        .collect()
}

fn number(value: &Value) -> u64 {
    value.as_u64().expect("a count")
}

/// What `<run>` says for a run of the ledger, a main run.
fn main_run(session_text: &str) -> Value {
    serde_json::json!({"in_ledger": true, "session": session_text, "kind": "main"})
}

/// Each of the items of `list` of the document in `stdout` as the text it was
/// written as, so that a member written twice is seen.
fn raw_items(stdout: &str, list: &str) -> Vec<String> {
    let document: BTreeMap<String, Box<RawValue>> =
        serde_json::from_str(stdout).expect("a document of members");
    let items: Vec<Box<RawValue>> =
        serde_json::from_str(document[list].get()).expect("a list of items");
    items.iter().map(|item| item.get().to_owned()).collect()
}

/// The member `now` of the item of `links` of the commit 40 times `digit`, as
/// the text the program wrote, so that the order of its members is seen. `now` is
/// the last member of an item.
fn raw_now(ledger: &Path, arguments: &[&str], digit: char) -> String {
    let mut all = vec!["links"];
    all.extend_from_slice(arguments);
    let stdout = in_ledger(ledger, true, &all).stdout;
    let prefix = format!(r#"{{"commit":"{}","#, hash(digit));
    let item = raw_items(&stdout, "links")
        .into_iter()
        .find(|item| item.starts_with(&prefix))
        .unwrap_or_else(|| panic!("no commit {digit} in links: {stdout}"));
    let (_, now) = item.split_once(r#","now":"#).expect("an item has a now");
    now.strip_suffix('}')
        .expect("now is the last member of an item")
        .to_owned()
}

/// The line `  now: …` of the link of the commit 40 times `digit` in the text of
/// `links`.
fn now_line(lines: &[String], digit: char) -> &str {
    let prefix = format!("link: {} ", hash(digit));
    let at = lines
        .iter()
        .position(|line| line.starts_with(&prefix))
        .unwrap_or_else(|| panic!("no link of commit {digit}: {lines:?}"));
    lines[at..]
        .iter()
        .find(|line| line.starts_with("  now: "))
        .expect("a link says where following ended")
}

/// The line `link: …` of the commit 40 times `digit` in the text of `links`.
fn link_line(lines: &[String], digit: char) -> &str {
    let prefix = format!("link: {} ", hash(digit));
    lines
        .iter()
        .find(|line| line.starts_with(&prefix))
        .unwrap_or_else(|| panic!("no link of commit {digit}: {lines:?}"))
}

/// One replacement as the text the program writes it.
fn step(before: char, after: char, strength: &str) -> String {
    format!(
        r#"{{"before":"{}","after":"{}","strength":"{strength}"}}"#,
        hash(before),
        hash(after)
    )
}

// ---- the acceptance: a record, an estimate, each reason ------------------------

#[test]
fn a_record_is_a_link_to_the_run_that_made_it_with_what_it_rests_on() {
    let ledger = reasons_ledger("record");
    let doc = links(&ledger, &[]);
    assert_eq!(doc["v"], 5);
    assert_eq!(doc["session"], Value::Null);
    assert_eq!(doc["estimates"], "excluded");
    assert_eq!(
        doc["conventions"],
        serde_json::json!({"time": TIME_SENTENCE})
    );
    // `conventions` is written right after `estimates`, in the order of the text.
    let raw = in_ledger(&ledger, true, &["links"]).stdout;
    let estimates = raw.find(r#""estimates":"excluded""#).expect("estimates");
    let conventions = raw.find(r#""conventions":"#).expect("conventions");
    let share = raw.find(r#""share":"#).expect("share");
    assert!(estimates < conventions && conventions < share, "{raw}");

    let link = item(&doc, "links", '1');
    assert_eq!(link["made_by"], "sightings");
    assert_eq!(link["run"], main_run(SESSION_A));
    assert_eq!(link["evidence"], "named_and_added");
    assert_eq!(link["strength"], "record");
    let journal: String = [1u8; 32].iter().map(|byte| format!("{byte:02x}")).collect();
    assert_eq!(
        link["claims"],
        serde_json::json!([{
            "sighting": {"session": SESSION_A, "call": "toolu_a1"},
            "evidence": "named_and_added",
            "strength": "record",
            "entries": [{"journal": journal, "place": 4}],
            "differing": []
        }])
    );
    assert_eq!(
        link["now"],
        serde_json::json!({"state": "stands", "commit": hash('1'), "through": []})
    );
    // The share is over the commits sightings claim, each once.
    assert_eq!(doc["share"]["commits"], 8);
    assert_eq!(doc["share"]["record"]["count"], 3);
    assert_eq!(
        doc["share"]["record"]["ratio"],
        serde_json::json!({"numerator": 3, "denominator": 8})
    );
    assert_eq!(doc["share"]["estimate"]["count"], 0);
    assert_eq!(doc["share"]["unlinked"]["count"], 5);
    assert_eq!(doc["cost"]["notice"], NOTICE);
}

#[test]
fn an_estimate_is_not_a_link_by_default_and_is_one_with_estimates_and_the_output_says_so() {
    let ledger = reasons_ledger("estimate");
    let records = links(&ledger, &[]);
    let counted = item(&records, "unlinked", '2');
    assert_eq!(counted["reason"], "estimate_not_counted");
    // The run it would be linked to, as a link writes a run, with its parent.
    assert_eq!(
        counted["run"],
        serde_json::json!({
            "in_ledger": true, "session": SESSION_A, "kind": "agent",
            "id": AGENT_A, "parent": {"kind": "main"}
        })
    );
    // The run each claim names, as the hook named it: no `in_ledger`, no parent.
    assert_eq!(
        counted["claims"],
        serde_json::json!([{
            "session": SESSION_A,
            "run": {"kind": "agent", "id": AGENT_A},
            "claims": [{
                "sighting": {"session": SESSION_A, "call": "toolu_a2"},
                "evidence": "added_only",
                "strength": "estimate",
                "entries": [{"journal": "01".repeat(32), "place": 4}],
                "differing": []
            }]
        }])
    );

    let estimates = links(&ledger, &["--estimates"]);
    assert_eq!(estimates["estimates"], "counted");
    let link = item(&estimates, "links", '2');
    assert_eq!(link["evidence"], "added_only");
    assert_eq!(link["strength"], "estimate");
    assert_eq!(estimates["share"]["estimate"]["count"], 2);
    assert_eq!(estimates["share"]["record"]["count"], 3);
    assert_eq!(estimates["share"]["unlinked"]["count"], 3);
    let lines = text_lines(&ledger, &["--estimates"]);
    assert!(lines.contains(&"evidence: records and estimates (--estimates)".to_owned()));
    let lines = text_lines(&ledger, &[]);
    assert!(lines.contains(&"evidence: records only".to_owned()));
}

#[test]
fn the_text_of_a_link_the_rule_made_is_one_line_with_the_run_the_strength_and_the_evidence() {
    let ledger = reasons_ledger("link_lines");
    // A record the sightings name and add.
    let records = links(&ledger, &[]);
    assert_eq!(item(&records, "links", '1')["made_by"], "sightings");
    let lines = text_lines(&ledger, &[]);
    assert_eq!(
        link_line(&lines, '1'),
        format!(
            "link: {} to main (session {SESSION_A}): record, named in the output and added to a \
             journal",
            hash('1')
        )
    );
    // An estimate, a link only with `--estimates`: the sightings add the commit
    // and do not name it.
    let estimates = links(&ledger, &["--estimates"]);
    assert_eq!(item(&estimates, "links", '2')["made_by"], "sightings");
    let lines = text_lines(&ledger, &["--estimates"]);
    assert_eq!(
        link_line(&lines, '2'),
        format!(
            "link: {} to agent {AGENT_A}, started by main (session {SESSION_A}): estimate, added \
             to a journal, and not named in the output",
            hash('2')
        )
    );
}

#[test]
fn an_entry_in_the_spans_of_two_calls_leaves_the_commit_unlinked_with_every_claim_on_it() {
    let ledger = reasons_ledger("spans_overlap");
    let doc = links(&ledger, &[]);
    let overlap = item(&doc, "unlinked", '3');
    assert_eq!(overlap["reason"], "spans_overlap");
    let entries = overlap["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["place"], 4);
    // The holders of the entry are named, not claimed.
    assert_eq!(
        entries[0]["sightings"],
        serde_json::json!([
            {"session": SESSION_A, "call": "toolu_a3"},
            {"session": SESSION_A, "call": "toolu_a4"}
        ])
    );
    let claims = overlap["claims"].as_array().expect("claims");
    assert_eq!(claims.len(), 1);
    assert_eq!(claims[0]["session"], SESSION_A);
    assert_eq!(claims[0]["run"], serde_json::json!({"kind": "main"}));
    let evidence: Vec<&Value> = claims[0]["claims"]
        .as_array()
        .expect("claims of the run")
        .iter()
        .map(|claim| &claim["evidence"])
        .collect();
    assert_eq!(evidence, vec!["named_and_added", "added_only"]);
    // The claims are written once, not beside a second list of the same.
    let raw = raw_items(&in_ledger(&ledger, true, &["links"]).stdout, "unlinked");
    let written = raw
        .iter()
        .find(|text| text.contains(&hash('3')))
        .expect("the item of the commit");
    assert_eq!(written.matches("\"claims\":").count(), 1 + claims.len());
}

#[test]
fn two_runs_that_claim_a_commit_leave_it_unlinked_whatever_the_evidence() {
    let ledger = reasons_ledger("several_runs");
    let doc = links(&ledger, &["--estimates"]);
    let several = item(&doc, "unlinked", '4');
    assert_eq!(several["reason"], "several_runs");
    let claims = several["claims"].as_array().expect("claims");
    let sessions: Vec<&str> = claims
        .iter()
        .map(|run| run["session"].as_str().expect("a session"))
        .collect();
    assert_eq!(sessions, vec![SESSION_A, SESSION_B]);
    for run in claims {
        let only = run["claims"].as_array().expect("claims");
        assert_eq!(only.len(), 1);
        assert_eq!(only[0]["evidence"], "named_only");
        assert_eq!(only[0]["strength"], "estimate");
        assert_eq!(only[0]["entries"], serde_json::json!([]));
    }
    assert!(several.get("entries").is_none());
}

#[test]
fn a_run_that_matches_two_runs_of_the_ledger_leaves_the_commit_unlinked() {
    let ledger = reasons_ledger("run_ambiguous");
    let doc = links(&ledger, &[]);
    let ambiguous = item(&doc, "unlinked", '5');
    assert_eq!(ambiguous["reason"], "run_ambiguous");
    assert_eq!(
        ambiguous["ledger_runs"],
        serde_json::json!([
            {"kind": "agent", "id": TWICE, "parent": {"kind": "main"}},
            {"kind": "agent", "id": TWICE, "parent": {"kind": "agent", "id": AGENT_A}}
        ])
    );
    let claims = ambiguous["claims"].as_array().expect("claims");
    assert_eq!(claims.len(), 1);
    assert_eq!(
        claims[0]["run"],
        serde_json::json!({"kind": "agent", "id": TWICE})
    );
    assert_eq!(claims[0]["claims"][0]["evidence"], "named_and_added");
}

#[test]
fn an_estimate_that_does_not_count_says_where_it_would_link_and_what_claimed_it() {
    let ledger = reasons_ledger("not_counted");
    let doc = links(&ledger, &[]);
    // Commit 6 was seen by a call with no id: it is named by its run and the time.
    let named_only = item(&doc, "unlinked", '6');
    assert_eq!(named_only["reason"], "estimate_not_counted");
    assert_eq!(named_only["run"], main_run(SESSION_A));
    let claim = &named_only["claims"][0]["claims"][0];
    assert_eq!(claim["evidence"], "named_only");
    assert_eq!(claim["sighting"]["session"], SESSION_A);
    assert_eq!(
        claim["sighting"]["run"],
        serde_json::json!({"kind": "main"})
    );
    // The time is an RFC 3339 moment in UTC, the form `conventions.time` states,
    // and it is the instant the hook's clock gave (consecutive nanoseconds from
    // 1_700_000_000_000_000_000, so the fraction has nine digits).
    let seen_at = claim["sighting"]["seen_at"].as_str().expect("a moment");
    assert!(seen_at.ends_with('Z'), "{seen_at}");
    let seen = parse_time(seen_at).expect("an RFC 3339 moment");
    assert_eq!(time_text(seen), seen_at);
    assert!(seen.as_unix_nanos() >= 1_700_000_000_000_000_000);
    assert!(seen_at.starts_with("2023-11-14T22:13:20"), "{seen_at}");
    assert!(claim["sighting"].get("call").is_none());
}

#[test]
fn the_text_of_links_writes_the_moment_the_json_writes() {
    let ledger = reasons_ledger("not_counted_text");
    let doc = links(&ledger, &[]);
    let named_only = item(&doc, "unlinked", '6');
    let seen_at = named_only["claims"][0]["claims"][0]["sighting"]["seen_at"]
        .as_str()
        .expect("a moment");
    let wanted = format!("a call with no id, seen at {seen_at} in main (session {SESSION_A})");
    let lines = text_lines(&ledger, &[]);
    assert!(
        lines.iter().any(|line| line.contains(&wanted)),
        "no line holds {wanted}: {lines:?}"
    );
}

#[test]
fn a_link_to_a_run_the_ledger_has_no_calls_of_is_kept_and_told_apart() {
    let ledger = reasons_ledger("no_calls");
    let doc = links(&ledger, &[]);
    let link = item(&doc, "links", '8');
    assert_eq!(
        link["run"],
        serde_json::json!({
            "in_ledger": false, "session": SESSION_A, "kind": "agent", "id": NO_CALLS
        })
    );
    assert_eq!(doc["linked_without_calls"], 1);
    // No call to put in a part: the run is in none.
    let in_runs = doc["runs"]
        .as_array()
        .expect("runs")
        .iter()
        .any(|run| run["run"]["id"] == NO_CALLS);
    assert!(!in_runs);
    let lines = text_lines(&ledger, &[]);
    assert!(lines.contains(&"links to runs with no calls: 1".to_owned()));
}

// ---- the range of a session ----------------------------------------------------

#[test]
fn the_range_of_a_session_has_the_commits_a_sighting_of_it_claims_judged_over_the_whole() {
    let ledger = reasons_ledger("range");
    let whole = links(&ledger, &[]);
    let in_a = links(&ledger, &["--session", SESSION_A]);
    let in_b = links(&ledger, &["--session", SESSION_B]);
    assert_eq!(in_a["session"], SESSION_A);

    let all = |doc: &Value| {
        let mut found = commits_of(doc, "links");
        found.extend(commits_of(doc, "unlinked"));
        found.sort();
        found
    };
    assert_eq!(all(&whole).len(), 8);
    assert_eq!(all(&in_a).len(), 7);
    assert_eq!(all(&in_b), vec![hash('4'), hash('7')]);
    // The commit both sessions claim is still claimed by two runs in each range.
    for doc in [&in_a, &in_b] {
        let several = item(doc, "unlinked", '4');
        assert_eq!(several["reason"], "several_runs");
        assert_eq!(several["claims"].as_array().expect("claims").len(), 2);
        assert_eq!(several, item(&whole, "unlinked", '4'));
    }
    // Each judgement is the whole ledger's.
    for digit in ['1', '3', '5', '6', '8'] {
        for list in ["links", "unlinked"] {
            if let Some(entry) = in_a[list]
                .as_array()
                .expect("a list")
                .iter()
                .find(|entry| entry["commit"] == hash(digit))
            {
                assert_eq!(entry, item(&whole, list, digit));
            }
        }
    }
    // A commit two sessions claim is in the share of each: the shares of the
    // sessions do not add up to the share of the whole ledger.
    let commits = |doc: &Value| number(&doc["share"]["commits"]);
    assert_eq!(commits(&whole), 8);
    assert_eq!(commits(&in_a), 7);
    assert_eq!(commits(&in_b), 2);
    assert_ne!(commits(&in_a) + commits(&in_b), commits(&whole));
    // Only the calls of the session are in the range.
    let sessions: Vec<&str> = in_b["runs"]
        .as_array()
        .expect("runs")
        .iter()
        .map(|run| run["session"].as_str().expect("a session"))
        .collect();
    assert!(!sessions.is_empty());
    assert!(sessions.iter().all(|found| *found == SESSION_B));
}

#[test]
fn a_commit_a_session_only_names_stays_in_its_range_when_another_sessions_calls_share_its_entry() {
    let ledger = imported("only_named", "two_sessions");
    let hook = Hook::at(&ledger);
    let main_a = named(SESSION_A, None);
    let main_b = named(SESSION_B, None);
    hook.keep(call(&main_a, "toolu_x1", &['a'], CallSpan::NoMark));
    hook.keep(call(&main_b, "toolu_y1", &[], adding(vec![made('a')])));
    hook.keep(call(&main_b, "toolu_y2", &[], adding(vec![made('a')])));

    let whole = links(&ledger, &[]);
    assert_eq!(whole["share"]["commits"], 1);
    assert_eq!(item(&whole, "unlinked", 'a')["reason"], "spans_overlap");

    for (id, other) in [(SESSION_A, SESSION_B), (SESSION_B, SESSION_A)] {
        let doc = links(&ledger, &["--session", id]);
        assert_eq!(doc["share"]["commits"], 1, "{id}");
        let overlap = item(&doc, "unlinked", 'a');
        assert_eq!(overlap["reason"], "spans_overlap", "{id}");
        // The holders of the entry are the two calls of session B.
        let holders = overlap["entries"][0]["sightings"]
            .as_array()
            .expect("holders");
        assert_eq!(holders.len(), 2);
        assert!(holders.iter().all(|name| name["session"] == SESSION_B));
        // Every run that claims the commit is there, with its evidence, the claim
        // that only names the commit included, whatever the session asked for.
        let claims = overlap["claims"].as_array().expect("claims");
        let by_session: Vec<(&str, &Value)> = claims
            .iter()
            .map(|run| {
                (
                    run["session"].as_str().expect("a session"),
                    &run["claims"][0],
                )
            })
            .collect();
        assert_eq!(by_session.len(), 2, "{id} and {other}");
        assert_eq!(by_session[0].0, SESSION_A);
        assert_eq!(by_session[0].1["evidence"], "named_only");
        assert_eq!(by_session[1].0, SESSION_B);
        assert_eq!(by_session[1].1["evidence"], "added_only");
    }
    // One commit in the whole ledger, and in the range of each of the sessions.
    assert_eq!(
        links(&ledger, &["--session", "no-such-session"])["share"]["commits"],
        0
    );
}

#[test]
fn the_short_hashes_and_the_readings_of_a_session_are_those_of_its_own_sightings() {
    let ledger = reasons_ledger("readings");
    let whole = links(&ledger, &[]);
    let in_a = links(&ledger, &["--session", SESSION_A]);
    let in_b = links(&ledger, &["--session", SESSION_B]);

    let short = |doc: &Value| doc["short_hashes"].clone();
    assert_eq!(
        short(&whole),
        serde_json::json!({"not_found": 1, "several": 0, "not_a_commit": 0, "unanswered": 0})
    );
    assert_eq!(short(&in_a), short(&whole));
    assert_eq!(
        short(&in_b),
        serde_json::json!({"not_found": 0, "several": 0, "not_a_commit": 0, "unanswered": 0})
    );

    let unread = |doc: &Value| doc["readings"]["journals_unread"].clone();
    let none = serde_json::json!({
        "lost_too_short": 0, "lost_entry_differs": 0, "worktree_gone": 0, "off_now": 0,
        "unreadable_now": 0, "no_position_off": 0, "no_position_no_entries": 0,
        "no_position_unreadable": 0, "unmarked_on": 0, "unmarked_unreadable": 0
    });
    let mut lost = none.clone();
    lost["lost_too_short"] = Value::from(1);
    assert_eq!(unread(&whole), lost);
    assert_eq!(unread(&in_a), lost);
    assert_eq!(unread(&in_b), none);
    // The journals read are counted apart from the journals that were not.
    assert_eq!(whole["readings"]["no_call_id"], 1);
    assert_eq!(in_b["readings"]["no_call_id"], 0);
    assert!(number(&whole["readings"]["journals_read"]) >= 6);
    // The counts of the sessions add up to the whole's.
    for member in [
        "no_call_id",
        "no_mark",
        "mark_elsewhere",
        "repository_unread",
        "journals_read",
    ] {
        assert_eq!(
            number(&in_a["readings"][member]) + number(&in_b["readings"][member]),
            number(&whole["readings"][member]),
            "{member}"
        );
    }
    let lines = text_lines(&ledger, &[]);
    assert!(lines.iter().any(|line| line.starts_with(
        "short hashes that name no commit: not found 1, several 0, not a commit 0, unanswered 0"
    )));
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("journals that gave no span: lost (too short) 1, "))
    );
}

// ---- replacements ---------------------------------------------------------------

/// A ledger of session A, main run, with an amend chain, a fork and an estimate
/// that amends a commit:
///
/// | commits | what the journals say |
/// |---------|-----------------------|
/// | 1, 2, 8 | 1 was made, 2 amended it and 8 amended 2: a chain of two steps, all named and added |
/// | 3, 4, 5 | 3 was made, and both 4 and 5 amended it: a fork |
/// | 6, 7 | 6 was made, and 7 amended it, but 7 was added and not named |
fn amends_ledger(name: &str) -> PathBuf {
    let ledger = imported(name, "two_sessions");
    let hook = Hook::at(&ledger);
    let main_a = named(SESSION_A, None);
    let steps: [(&str, char, JournalEntry); 8] = [
        ("toolu_c1", '1', made('1')),
        ("toolu_c2", '2', amended('1', '2')),
        ("toolu_c8", '8', amended('2', '8')),
        ("toolu_c3", '3', made('3')),
        ("toolu_c4", '4', amended('3', '4')),
        ("toolu_c5", '5', amended('3', '5')),
        ("toolu_c6", '6', made('6')),
        ("toolu_c7", ' ', amended('6', '7')),
    ];
    for (id, named_digit, entry) in steps {
        let printed = if named_digit == ' ' {
            vec![]
        } else {
            vec![named_digit]
        };
        hook.keep(call(&main_a, id, &printed, adding(vec![entry])));
    }
    ledger
}

#[test]
fn an_amend_chain_is_followed_to_the_commit_that_stands_now() {
    let ledger = amends_ledger("amend_chain");
    let doc = links(&ledger, &[]);
    // Two steps, in the order they were followed.
    assert_eq!(
        item(&doc, "links", '1')["now"],
        serde_json::json!({
            "state": "stands",
            "commit": hash('8'),
            "through": [
                {"before": hash('1'), "after": hash('2'), "strength": "record"},
                {"before": hash('2'), "after": hash('8'), "strength": "record"}
            ]
        })
    );
    // From the middle of the chain it is one step.
    assert_eq!(
        item(&doc, "links", '2')["now"],
        serde_json::json!({
            "state": "stands",
            "commit": hash('8'),
            "through": [{"before": hash('2'), "after": hash('8'), "strength": "record"}]
        })
    );
    // The commit that stands is its own end.
    assert_eq!(
        item(&doc, "links", '8')["now"],
        serde_json::json!({"state": "stands", "commit": hash('8'), "through": []})
    );
    let lines = text_lines(&ledger, &[]);
    let eights = "8".repeat(40);
    assert!(lines.contains(&format!("  now: replaced, now {eights} (2 replacements)")));
    assert!(lines.contains(&format!("  now: replaced, now {eights} (1 replacement)")));
}

#[test]
fn a_commit_that_two_commits_replaced_is_a_fork_whatever_their_strength() {
    let ledger = amends_ledger("amend_fork");
    let doc = links(&ledger, &[]);
    assert_eq!(
        item(&doc, "links", '3')["now"],
        serde_json::json!({
            "state": "forked",
            "at": hash('3'),
            "afters": [hash('4'), hash('5')],
            "through": []
        })
    );
    // The members are written in this order, and the text says it as a fork.
    assert_eq!(
        raw_now(&ledger, &[], '3'),
        format!(
            r#"{{"state":"forked","at":"{}","afters":["{}","{}"],"through":[]}}"#,
            hash('3'),
            hash('4'),
            hash('5')
        )
    );
    let lines = text_lines(&ledger, &[]);
    assert_eq!(
        now_line(&lines, '3'),
        format!("  now: fork at {}", hash('3'))
    );
}

#[test]
fn a_replacement_that_is_an_estimate_is_not_followed_unless_estimates_count() {
    let ledger = amends_ledger("amend_uncounted");
    let records = links(&ledger, &[]);
    assert_eq!(
        item(&records, "links", '6')["now"],
        serde_json::json!({
            "state": "uncounted",
            "at": hash('6'),
            "next": {"before": hash('6'), "after": hash('7'), "strength": "estimate"},
            "through": []
        })
    );
    // The members are written in this order, and the text says the strength of
    // the replacement that was not followed.
    assert_eq!(
        raw_now(&ledger, &[], '6'),
        format!(
            r#"{{"state":"uncounted","at":"{}","next":{},"through":[]}}"#,
            hash('6'),
            step('6', '7', "estimate")
        )
    );
    let lines = text_lines(&ledger, &[]);
    assert_eq!(
        now_line(&lines, '6'),
        format!("  now: not followed past {} (estimate)", hash('6'))
    );
    let estimates = links(&ledger, &["--estimates"]);
    assert_eq!(
        item(&estimates, "links", '6')["now"],
        serde_json::json!({
            "state": "stands",
            "commit": hash('7'),
            "through": [{"before": hash('6'), "after": hash('7'), "strength": "estimate"}]
        })
    );
}

/// A ledger of session A, main run, with the ends of following that come after a
/// replacement, each call adding one entry:
///
/// | commits | what the journals say |
/// |---------|-----------------------|
/// | a, b | b amended a in one call, and a amended b in another: the chain comes back |
/// | 1, 2, 3, 4 | 1 was made, 2 amended it, and both 3 and 4 amended 2: a fork after one step |
/// | 5, 6, 7 | 5 was made, 6 amended it, and 7 amended 6 but was added and not named: not counted after one step |
/// | c, d, e | c was made, d amended it and e amended d: a chain of two steps |
fn stops_ledger(name: &str) -> PathBuf {
    let ledger = imported(name, "two_sessions");
    let hook = Hook::at(&ledger);
    let main_a = named(SESSION_A, None);
    let steps: [(&str, char, JournalEntry); 12] = [
        ("toolu_d1", 'b', amended('a', 'b')),
        ("toolu_d2", 'a', amended('b', 'a')),
        ("toolu_d3", '1', made('1')),
        ("toolu_d4", '2', amended('1', '2')),
        ("toolu_d5", '3', amended('2', '3')),
        ("toolu_d6", '4', amended('2', '4')),
        ("toolu_d7", '5', made('5')),
        ("toolu_d8", '6', amended('5', '6')),
        ("toolu_d9", ' ', amended('6', '7')),
        ("toolu_d10", 'c', made('c')),
        ("toolu_d11", 'd', amended('c', 'd')),
        ("toolu_d12", 'e', amended('d', 'e')),
    ];
    for (id, named_digit, entry) in steps {
        let printed = if named_digit == ' ' {
            vec![]
        } else {
            vec![named_digit]
        };
        hook.keep(call(&main_a, id, &printed, adding(vec![entry])));
    }
    ledger
}

#[test]
fn where_following_stopped_is_written_as_bytes_and_as_text_for_every_end() {
    let ledger = stops_ledger("stops_after_replacements");
    let lines = text_lines(&ledger, &[]);
    let record = |before, after| step(before, after, "record");
    let cases: Vec<(char, String, String)> = vec![
        // The chain a to b and b to a comes back to where it began, from either.
        (
            'a',
            format!(
                r#"{{"state":"returns","at":"{}","through":[{},{}]}}"#,
                hash('a'),
                record('a', 'b'),
                record('b', 'a')
            ),
            format!("  now: returns to {}", hash('a')),
        ),
        (
            'b',
            format!(
                r#"{{"state":"returns","at":"{}","through":[{},{}]}}"#,
                hash('b'),
                record('b', 'a'),
                record('a', 'b')
            ),
            format!("  now: returns to {}", hash('b')),
        ),
        // A fork after one step keeps the step.
        (
            '1',
            format!(
                r#"{{"state":"forked","at":"{}","afters":["{}","{}"],"through":[{}]}}"#,
                hash('2'),
                hash('3'),
                hash('4'),
                record('1', '2')
            ),
            format!("  now: fork at {}", hash('2')),
        ),
        // A replacement not counted, after one step, keeps the step.
        (
            '5',
            format!(
                r#"{{"state":"uncounted","at":"{}","next":{},"through":[{}]}}"#,
                hash('6'),
                step('6', '7', "estimate"),
                record('5', '6')
            ),
            format!("  now: not followed past {} (estimate)", hash('6')),
        ),
        // The commit that stands, after one step and after two.
        (
            'd',
            format!(
                r#"{{"state":"stands","commit":"{}","through":[{}]}}"#,
                hash('e'),
                record('d', 'e')
            ),
            format!("  now: replaced, now {} (1 replacement)", hash('e')),
        ),
        (
            'c',
            format!(
                r#"{{"state":"stands","commit":"{}","through":[{},{}]}}"#,
                hash('e'),
                record('c', 'd'),
                record('d', 'e')
            ),
            format!("  now: replaced, now {} (2 replacements)", hash('e')),
        ),
        (
            'e',
            format!(
                r#"{{"state":"stands","commit":"{}","through":[]}}"#,
                hash('e')
            ),
            "  now: stands".to_owned(),
        ),
    ];
    for (digit, written, said) in cases {
        assert_eq!(raw_now(&ledger, &[], digit), written, "commit {digit}");
        assert_eq!(now_line(&lines, digit), said, "commit {digit}");
    }
}

// ---- the parts and their sum ------------------------------------------------------

/// The part of each run of `doc`, by session, kind and id.
fn parts_of(doc: &Value) -> Vec<(String, String, String, String)> {
    doc["runs"]
        .as_array()
        .expect("runs")
        .iter()
        .map(|run| {
            let name = |member: &str| run["run"][member].as_str().unwrap_or("").to_owned();
            (
                run["session"].as_str().expect("a session").to_owned(),
                name("kind"),
                name("id"),
                run["part"].as_str().expect("a part").to_owned(),
            )
        })
        .collect()
}

fn part(session_text: &str, kind: &str, id: &str, part: &str) -> (String, String, String, String) {
    (
        session_text.to_owned(),
        kind.to_owned(),
        id.to_owned(),
        part.to_owned(),
    )
}

/// The member `name` of the document in `stdout`, as the text the program wrote.
fn raw_member(stdout: &str, name: &str) -> String {
    let document: BTreeMap<String, Box<RawValue>> =
        serde_json::from_str(stdout).expect("a document of members");
    document[name].get().to_owned()
}

/// The word `"part":"…"` of the text of a run of `runs`, which is written after
/// the run and before its figures.
fn raw_part_of_run(run: &str) -> &str {
    assert!(run.starts_with(r#"{"session":""#), "{run}");
    let (_, after) = run
        .split_once(r#"},"part":""#)
        .unwrap_or_else(|| panic!("a run has a part after its run: {run}"));
    let (word, rest) = after.split_once('"').expect("a word ends");
    assert!(rest.starts_with(r#","calls":"#), "{run}");
    word
}

/// A ledger where the hook was seen in session A only: A's main run made a
/// commit, its agent made none, and no commit was seen in session B.
fn seen_in_a_only(name: &str) -> PathBuf {
    let ledger = imported(name, "two_sessions");
    Hook::at(&ledger).keep(call(
        &named(SESSION_A, None),
        "toolu_a1",
        &['1'],
        adding(vec![made('1')]),
    ));
    ledger
}

#[test]
fn the_parts_and_the_part_of_each_run_are_written_in_this_order_and_these_words() {
    let ledger = seen_in_a_only("parts_raw");
    let stdout = in_ledger(&ledger, true, &["links"]).stdout;
    // The members of `parts`, in the order written, and no other.
    let parts = raw_member(&stdout, "parts");
    members::assert_members_are(&parts, &["linked", "no_link", "not_observed"]);
    // The part of each run is one of the three words, written after the run
    // and before its figures, for a run with a link, one the hook was seen with
    // that made none, and runs the hook was never seen with.
    let doc = links(&ledger, &[]);
    let written: Vec<String> = raw_items(&stdout, "runs")
        .iter()
        .map(|run| raw_part_of_run(run).to_owned())
        .collect();
    let expected = vec![
        part(SESSION_A, "main", "", "linked"),
        part(SESSION_A, "agent", AGENT_A, "no_link"),
        part(SESSION_B, "main", "", "not_observed"),
        part(SESSION_B, "agent", AGENT_B, "not_observed"),
    ];
    assert_eq!(parts_of(&doc), expected);
    let words: Vec<String> = expected.into_iter().map(|found| found.3).collect();
    assert_eq!(written, words);
}

#[test]
fn a_run_with_a_counted_link_is_with_a_link_and_the_others_are_without_one() {
    let ledger = reasons_ledger("parts");
    let records = links(&ledger, &[]);
    assert_eq!(
        parts_of(&records),
        vec![
            part(SESSION_A, "main", "", "linked"),
            part(SESSION_A, "agent", AGENT_A, "no_link"),
            part(SESSION_A, "agent", TWICE, "no_link"),
            part(SESSION_A, "agent", TWICE, "no_link"),
            part(SESSION_B, "main", "", "no_link"),
            part(SESSION_B, "agent", AGENT_B, "linked"),
        ]
    );
    // An estimate counts as a link only when estimates count.
    let estimates = links(&ledger, &["--estimates"]);
    assert_eq!(
        parts_of(&estimates),
        vec![
            part(SESSION_A, "main", "", "linked"),
            part(SESSION_A, "agent", AGENT_A, "linked"),
            part(SESSION_A, "agent", TWICE, "no_link"),
            part(SESSION_A, "agent", TWICE, "no_link"),
            part(SESSION_B, "main", "", "no_link"),
            part(SESSION_B, "agent", AGENT_B, "linked"),
        ]
    );
    // All of the cost of a run with a link is there, though the run also claimed
    // a commit that is not linked (commit 3, of session A's main run).
    let main_a = &records["runs"][0];
    assert_eq!(main_a["part"], "linked");
    assert!(number(&main_a["calls"]) > 0);
}

/// Every integer of `value`, by its path.
fn integers(value: &Value, path: &str, found: &mut BTreeMap<String, u64>) {
    match value {
        Value::Number(count) => {
            found.insert(path.to_owned(), count.as_u64().expect("an integer"));
        }
        Value::Object(members) => {
            for (name, member) in members {
                integers(member, &format!("{path}/{name}"), found);
            }
        }
        _ => {}
    }
}

/// Every amount of `value` (a decimal string, as an amount of a cost is written),
/// by its path.
fn amounts(value: &Value, path: &str, found: &mut BTreeMap<String, Decimal>) {
    if let Value::Object(members) = value {
        for (name, member) in members {
            let here = format!("{path}/{name}");
            match (name.as_str(), member) {
                ("amount", Value::String(text)) => {
                    found.insert(here, text.parse().expect("a decimal"));
                }
                _ => amounts(member, &here, found),
            }
        }
    }
}

/// The parts add up to the whole, in everything the whole holds.
fn assert_the_parts_add_up(doc: &Value, what: &str) {
    let whole = &doc["totals"];
    let parts = [
        &doc["parts"]["linked"],
        &doc["parts"]["no_link"],
        &doc["parts"]["not_observed"],
    ];

    let mut expected = BTreeMap::new();
    integers(whole, "", &mut expected);
    let mut found: BTreeMap<String, u64> = BTreeMap::new();
    for part in parts {
        let mut of_part = BTreeMap::new();
        integers(part, "", &mut of_part);
        for (path, count) in of_part {
            *found.entry(path).or_default() += count;
        }
    }
    assert_eq!(
        found, expected,
        "{what}: the counts of the parts and of the whole"
    );

    let mut expected = BTreeMap::new();
    amounts(whole, "", &mut expected);
    let mut found: BTreeMap<String, Decimal> = BTreeMap::new();
    for part in parts {
        let mut of_part = BTreeMap::new();
        amounts(part, "", &mut of_part);
        for (path, amount) in of_part {
            let sum = found
                .get(&path)
                .map_or(Ok(amount.clone()), |held| held.checked_add(&amount))
                .expect("fits");
            found.insert(path, sum);
        }
    }
    assert_eq!(
        found, expected,
        "{what}: the amounts of the parts and of the whole"
    );

    // The runs add up to the parts, too.
    let mut by_part: BTreeMap<String, u64> = BTreeMap::new();
    for run in doc["runs"].as_array().expect("runs") {
        let part = run["part"].as_str().expect("a part").to_owned();
        *by_part.entry(part).or_default() += number(&run["calls"]);
    }
    for name in ["linked", "no_link", "not_observed"] {
        let calls = by_part.get(name).copied().unwrap_or(0);
        assert_eq!(
            calls,
            number(&doc["parts"][name]["calls"]),
            "{what}: {name}"
        );
    }
}

/// The whole of `links` is what `report` says of the same ledger.
fn assert_the_whole_is_the_report(links_doc: &Value, report_doc: &Value, what: &str) {
    let whole = &links_doc["totals"];
    assert_eq!(whole["calls"], report_doc["calls"], "{what}: calls");
    assert_eq!(
        whole["without_prompt"], report_doc["without_prompt"],
        "{what}"
    );
    assert_eq!(
        whole["findings"], report_doc["findings"],
        "{what}: findings"
    );
    for figure in [
        "tokens",
        "cache_write_split",
        "reported_cost",
        "computed_cost",
    ] {
        assert_eq!(
            whole.get(figure),
            report_doc["totals"].get(figure),
            "{what}: {figure}"
        );
    }
    assert_eq!(links_doc["cost"], report_doc["cost"], "{what}: cost");
    assert_eq!(
        links_doc["session"], report_doc["session"],
        "{what}: session"
    );
}

#[test]
fn the_cost_of_the_runs_with_and_without_a_link_adds_up_to_the_report() {
    let ledger = reasons_ledger("sum");
    let prices = prices_fixture("example-2026-12.json");
    for arguments in [
        vec![],
        vec!["--estimates"],
        vec!["--prices", text_of(&prices)],
        vec!["--session", SESSION_A],
        vec![
            "--session",
            SESSION_B,
            "--estimates",
            "--prices",
            text_of(&prices),
        ],
        vec!["--session", "no-such-session"],
    ] {
        let what = arguments.join(" ");
        let linked = links(&ledger, &arguments);
        // `report` takes the same `--session` and `--prices`, and no `--estimates`.
        let same: Vec<&str> = arguments
            .iter()
            .copied()
            .filter(|argument| *argument != "--estimates")
            .collect();
        let reported = report(&ledger, &same);
        assert_the_parts_add_up(&linked, &what);
        assert_the_whole_is_the_report(&linked, &reported, &what);
    }
}

#[test]
fn a_ledger_with_no_sighting_has_no_commit_and_every_run_not_observed() {
    let ledger = imported("no_sightings", "two_sessions");
    let doc = links(&ledger, &[]);
    assert_eq!(doc["share"]["commits"], 0);
    for part in ["record", "estimate", "unlinked"] {
        assert_eq!(doc["share"][part]["count"], 0, "{part}");
        assert_eq!(doc["share"][part]["ratio"], Value::Null, "{part}");
    }
    assert_eq!(doc["links"], serde_json::json!([]));
    assert_eq!(doc["unlinked"], serde_json::json!([]));
    assert_eq!(doc["linked_without_calls"], 0);
    let parts = parts_of(&doc);
    assert_eq!(parts.len(), 4);
    // No sighting of any session exists, so no run can be said to have no link.
    assert!(parts.iter().all(|found| found.3 == "not_observed"));
    assert_eq!(doc["parts"]["linked"]["calls"], 0);
    assert_eq!(doc["parts"]["no_link"]["calls"], 0);
    assert!(doc["parts"]["not_observed"]["calls"].as_u64().unwrap_or(0) > 0);
    assert_the_parts_add_up(&doc, "no sighting");
    assert_the_whole_is_the_report(&doc, &report(&ledger, &[]), "no sighting");

    let lines = text_lines(&ledger, &[]);
    assert!(lines.contains(&"commits: 0".to_owned()));
    assert!(lines.contains(&"linked by record: 0 (no commit)".to_owned()));
    assert!(lines.contains(&"linked by estimate: 0 (no commit)".to_owned()));
    assert!(lines.contains(&"not linked: 0 (no commit)".to_owned()));
}

// ---- the text and the JSON say the same -------------------------------------------

#[test]
fn the_text_says_what_the_json_says() {
    let ledger = reasons_ledger("text");
    let doc = links(&ledger, &[]);
    let lines = text_lines(&ledger, &[]);
    let line = |wanted: &str| -> String {
        lines
            .iter()
            .find(|line| line.starts_with(wanted))
            .unwrap_or_else(|| panic!("no line {wanted}: {lines:?}"))
            .clone()
    };
    assert_eq!(line("session:"), "session: all");
    assert_eq!(
        line("commits:"),
        format!("commits: {}", doc["share"]["commits"])
    );
    let share = |part: &str| {
        let ratio = &doc["share"][part]["ratio"];
        format!("{} of {}", ratio["numerator"], ratio["denominator"])
    };
    assert_eq!(
        line("linked by record:"),
        format!("linked by record: {}", share("record"))
    );
    assert_eq!(
        line("linked by estimate:"),
        format!("linked by estimate: {}", share("estimate"))
    );
    assert_eq!(
        line("not linked:"),
        format!("not linked: {}", share("unlinked"))
    );
    assert_eq!(line("calls:"), format!("calls: {}", doc["totals"]["calls"]));
    assert_eq!(
        line("links to runs with no calls:"),
        format!(
            "links to runs with no calls: {}",
            doc["linked_without_calls"]
        )
    );
    assert_eq!(line("notice:"), format!("notice: {NOTICE}"));
    // A line for each link and each commit that is not linked.
    let links_in_text = lines
        .iter()
        .filter(|line| line.starts_with("link: "))
        .count();
    let unlinked_in_text = lines
        .iter()
        .filter(|line| line.starts_with("not linked: ") && line.contains(": "))
        .filter(|line| line.len() > "not linked: ".len() + 40)
        .count();
    assert_eq!(links_in_text, doc["links"].as_array().expect("links").len());
    assert_eq!(
        unlinked_in_text,
        doc["unlinked"].as_array().expect("unlinked").len()
    );
    // Every run has its part, in words.
    for run in doc["runs"].as_array().expect("runs") {
        let part = match run["part"].as_str().expect("a part") {
            "linked" => "with a link",
            "no_link" => "without a link",
            "not_observed" => "not observed",
            other => panic!("a part this test does not know: {other}"),
        };
        let session = run["session"].as_str().expect("a session");
        assert!(
            lines
                .iter()
                .any(|line| line.contains(&format!("(session {session}): {part}"))),
            "{session} {part}"
        );
    }
    // Each run's block is the one a part has: its calls, figures, findings and
    // the calls without a prompt id, in the order of the runs of the JSON.
    let starts: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.starts_with("run: "))
        .map(|(at, _)| at)
        .collect();
    let runs = doc["runs"].as_array().expect("runs");
    assert_eq!(starts.len(), runs.len());
    for (at, run) in starts.iter().zip(runs) {
        let end = lines[*at + 1..]
            .iter()
            .position(|line| !line.starts_with("  "))
            .map_or(lines.len(), |found| *at + 1 + found);
        let block = &lines[*at + 1..end];
        assert_eq!(block[0], format!("  calls: {}", run["calls"]));
        assert!(
            block.contains(&"  findings: no findings".to_owned())
                || block.contains(&"  findings:".to_owned()),
            "{block:?}"
        );
        assert_eq!(
            block.last().expect("a line"),
            &format!("  calls without a prompt id: {}", run["without_prompt"])
        );
    }
    // The calls of each part, the line after the heading of the part.
    for (heading, part) in [
        ("runs with a link (records only):", "linked"),
        ("runs without a link (records only):", "no_link"),
        ("runs not observed (records only):", "not_observed"),
    ] {
        let at = lines
            .iter()
            .position(|line| line == heading)
            .unwrap_or_else(|| panic!("no heading {heading}"));
        assert_eq!(
            lines[at + 1],
            format!("  calls: {}", doc["parts"][part]["calls"]),
            "{part}"
        );
    }
}

// ---- what is refused ---------------------------------------------------------------

#[test]
fn a_directory_that_is_not_a_ledger_is_refused_and_nothing_is_created() {
    let parent = fresh_dir("missing");
    let missing = parent.join("no-ledger");
    let run = in_ledger(&missing, true, &["links"]);
    let line = failure(&run);
    assert!(line.contains("no-ledger is not a ledger"), "{line}");
    assert!(!missing.exists());
    // A directory that is there and holds nothing is not a ledger either, and
    // a reading command lays nothing out in it.
    let empty = parent.join("empty");
    fs::create_dir(&empty).expect("a directory");
    let line = failure(&in_ledger(&empty, true, &["links"])).to_owned();
    assert!(line.contains("empty is not a ledger"), "{line}");
    assert_eq!(fs::read_dir(&empty).expect("a directory").count(), 0);
}

#[test]
fn a_price_table_that_is_wrong_is_refused_before_the_ledger_is_looked_for() {
    let missing = fresh_dir("table_first").join("no-ledger");
    let table = fresh_dir("table_first_file").join("prices.json");
    fs::write(&table, "this is not a price table").expect("written");
    let run = in_ledger(&missing, true, &["links", "--prices", text_of(&table)]);
    let line = failure(&run);
    // The error is the table's, not that there is no ledger, and nothing is made.
    assert!(line.contains("price table"), "{line}");
    assert!(!line.contains("not a ledger"), "{line}");
    assert!(!missing.exists());
}

#[test]
fn a_price_table_that_is_wrong_is_refused_and_so_is_a_session_id_that_is_not_valid() {
    let ledger = reasons_ledger("refused");
    let table = fresh_dir("refused_table").join("prices.json");
    fs::write(&table, "this is not a price table").expect("written");
    let run = in_ledger(&ledger, true, &["links", "--prices", text_of(&table)]);
    let line = failure(&run);
    assert!(line.contains("price table"), "{line}");

    let run = in_ledger(&ledger, true, &["links", "--session", ""]);
    let line = failure(&run);
    assert!(line.contains("--session"), "{line}");
}

#[test]
fn a_sighting_file_that_cannot_be_read_is_a_damaged_file_and_links_goes_on() {
    let ledger = reasons_ledger("damaged");
    let sightings = ledger.join("sightings");
    let mut damaged = false;
    let mut pending = vec![sightings];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).expect("a readable directory") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                pending.push(path);
            } else if !damaged {
                fs::write(&path, "damaged").expect("overwritten");
                damaged = true;
            }
        }
    }
    assert!(damaged, "a sighting file was there to damage");
    // The links are told as they are without that sighting, and the file is
    // named beside them, with its reason (ADR-85).
    let run = in_ledger(&ledger, true, &["links"]);
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    let doc: Value = serde_json::from_str(&run.stdout).expect("one JSON document");
    assert_eq!(doc["damaged_files"]["count"], 1, "{doc}");
    let path = doc["damaged_files"]["files"][0]["path"]
        .as_str()
        .expect("a path");
    assert!(path.starts_with("sightings/"), "{path}");
    assert!(
        doc["damaged_files"]["files"][0]["reason"]
            .as_str()
            .is_some_and(|reason| !reason.is_empty()),
        "{doc}"
    );
    let text = in_ledger(&ledger, false, &["links"]);
    assert_eq!(text.code, Some(0), "stderr: {}", text.stderr);
    assert!(
        text.stdout.lines().any(|line| line == "damaged files: 1"),
        "{}",
        text.stdout
    );
}
