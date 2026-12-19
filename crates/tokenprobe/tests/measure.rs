//! `tokenprobe measure`, run as a program over a ledger and a repository the
//! test builds: the session record of the core's synthetic case `nested`
//! imported with the command itself, its events received into the ledger by
//! the core called from the test (so that no `listen` has to run), a repository
//! made with the real `git` in a temporary directory, and the commit sightings
//! a hook keeps, naming that repository's commits, written by the core from
//! the test (#74).
//!
//! The case has one session of three runs: the main run (one call, a reported
//! cost of 0.001), an agent (two calls, 0.005) and the agent that agent started
//! (one call, 0.004).
#![cfg(feature = "cli")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicI64, Ordering};

use serde_json::Value;
use serde_json::value::RawValue;
use tokenprobe::app::ports::AdapterId;
use tokenprobe::app::ports::hook::SightingStore;
use tokenprobe::domain::commit::{
    Candidate, CommitHash, EntryKind, HashLookup, JournalEntry, ObjectHash, ShortHash,
};
use tokenprobe::domain::ids::{AgentId, SessionId, ToolCallId};
use tokenprobe::domain::journal::{
    HeadMarks, JournalId, JournalMark, JournalPlace, JournalsNow, Position, Tail,
};
use tokenprobe::domain::link::sighting::{
    CallEnd, CallSpan, CommitSighting, Printed, SightedCall, SightingContent,
};
use tokenprobe::domain::nonempty::NonEmpty;
use tokenprobe::domain::observation::{SeenPlace, SeenRun};
use tokenprobe::domain::time::Timestamp;
use tokenprobe::infra::fact_store::files::FileLedger;
use tokenprobe::infra::ledger::open;

const SESSION: &str = "e1000000-0000-4000-8000-000000000000";
const AGENT: &str = "a0123456789abcdef";
const GRANDCHILD: &str = "a1111111111111111";

/// The cost attribute of the main run's call in the events of the case.
const MAIN_COST: &str = "{\"key\":\"cost_usd_micros\",\"value\":{\"intValue\":1000}},\n";

// ---- the program ------------------------------------------------------------------

fn core_fixture(path: &str) -> PathBuf {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tokenprobe-core/tests/fixtures"
    ))
    .join(path)
}

fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("measure")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory is removed");
    }
    fs::create_dir_all(&dir).expect("the directory is created");
    fs::canonicalize(&dir).expect("the directory has a path")
}

fn text_of(path: &Path) -> &str {
    path.to_str().expect("a text path")
}

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

fn in_ledger(ledger: &Path, json: bool, arguments: &[&str]) -> Run {
    let output = Command::new(env!("CARGO_BIN_EXE_tokenprobe"))
        .arg("--ledger")
        .arg(ledger)
        .args(if json { &["--json"][..] } else { &[][..] })
        .args(arguments)
        .env_remove("TOKENPROBE_LEDGER")
        .env_remove("XDG_DATA_HOME")
        .env_remove("HOME")
        .env_remove("APPDATA")
        .output()
        .expect("the program runs");
    Run {
        code: output.status.code(),
        stdout: String::from_utf8(output.stdout).expect("standard output is text"),
        stderr: String::from_utf8(output.stderr).expect("standard error is text"),
    }
}

/// The JSON document of a run that answered with `code`.
fn document(run: &Run, code: i32) -> Value {
    assert_eq!(run.code, Some(code), "stderr: {}", run.stderr);
    assert_eq!(run.stderr, "");
    serde_json::from_str(&run.stdout).expect("standard output is one JSON document")
}

// ---- the repository -----------------------------------------------------------------

/// `git args` in `dir`, isolated from the settings of the user and the system.
fn git(dir: &Path, args: &[&str]) -> String {
    let mut command = Command::new("git");
    for (name, _) in std::env::vars_os() {
        if name.to_str().is_some_and(|name| name.starts_with("GIT_")) {
            command.env_remove(name);
        }
    }
    command
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("LC_ALL", "C")
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
        .env("GIT_AUTHOR_DATE", "2026-12-14T00:00:00+0000")
        .env("GIT_COMMITTER_DATE", "2026-12-14T00:00:00+0000")
        .args(args);
    let output = command.output().expect("git is started");
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .expect("UTF-8")
        .trim()
        .to_owned()
}

fn commit_on(dir: &Path, message: &str) -> String {
    git(dir, &["commit", "--allow-empty", "-m", message]);
    git(dir, &["rev-parse", "HEAD"])
}

/// The commits of the repository: one on main, one on the branch `dropped`,
/// and a second on main.
struct Repo {
    dir: PathBuf,
    on_main: String,
    dropped: String,
    also_main: String,
}

fn repository(dir: &Path) -> Repo {
    let repo = dir.join("repo");
    fs::create_dir_all(&repo).expect("made");
    git(&repo, &["init", "-b", "main"]);
    let on_main = commit_on(&repo, "on main");
    git(&repo, &["switch", "-c", "dropped"]);
    let dropped = commit_on(&repo, "dropped");
    git(&repo, &["switch", "main"]);
    let also_main = commit_on(&repo, "also on main");
    Repo {
        dir: repo,
        on_main,
        dropped,
        also_main,
    }
}

// ---- what a hook keeps ----------------------------------------------------------------

fn hash_of(text: &str) -> CommitHash {
    CommitHash::from_object(ObjectHash::try_from(text).expect("a full hash"))
}

fn run_of(agent: Option<&str>) -> SeenRun {
    let place = match agent {
        None => SeenPlace::Main,
        Some(id) => SeenPlace::Agent(AgentId::try_from(id).expect("valid")),
    };
    SeenRun::new(SessionId::try_from(SESSION).expect("valid"), place)
}

/// A call of `run` that printed `commit`'s short hash and added it to journal 1:
/// a record.
fn made_by(run: &SeenRun, id: &str, commit: &str) -> SightingContent {
    let hash = hash_of(commit);
    let short = ShortHash::try_from(&commit[..7]).expect("7 hex digits");
    let printed = Printed::Answered(
        HashLookup::new(short, vec![Candidate::Commit(hash.clone())]).expect("a prefix"),
    );
    let place = JournalPlace::new(std::num::NonZeroU64::new(3).expect("1 or more"));
    let journal = JournalId::from_sha256(&[1; 32]);
    let newest = JournalEntry::new(hash_of(&"0".repeat(40)), EntryKind::Other { old: None });
    let mark = JournalMark::Kept(Position::new(place, newest.clone()));
    let marks = HeadMarks::new(NonEmpty::with_head((journal, mark), vec![])).expect("one journal");
    let now = JournalsNow::new(vec![]).expect("none listed");
    let entry = JournalEntry::new(hash, EntryKind::Other { old: None });
    let spans = marks.since(&now, |_| Tail::Entries(vec![newest.clone(), entry.clone()]));
    SightingContent::new(
        run.clone(),
        SightedCall::Identified {
            id: ToolCallId::try_from(id).expect("valid"),
            end: CallEnd::Succeeded(vec![printed]),
            span: CallSpan::Journals(spans),
        },
    )
}

fn keep(ledger: &Path, contents: Vec<SightingContent>) {
    let files = FileLedger::open(ledger).expect("opened");
    let adapter = AdapterId::new("test-hook", "1").expect("valid");
    let clock = AtomicI64::new(1_700_000_000_000_000_000);
    for content in contents {
        let at = clock.fetch_add(1, Ordering::SeqCst);
        files
            .put_sighting(
                &CommitSighting::new(Timestamp::from_unix_nanos(at), content),
                &adapter,
            )
            .expect("kept");
    }
}

// ---- the ledgers ----------------------------------------------------------------------

/// What the events of the ledger are.
enum Events {
    /// None: the transcript alone.
    None,
    /// The events of the case, as they are.
    AsTheyAre,
    /// The events of the case, the main run's call without its reported cost.
    WithoutMainCost,
    /// The events of the case but the grandchild's call: the events hold the
    /// other three calls.
    WithoutGrandchild,
}

/// The start of the grandchild's call in the events of the case, with the
/// separator before it.
const GRANDCHILD_EVENT: &str = ",\n{\"timeUnixNano\":\"1796184006000000000\"";

/// The end of the records of the events of the case.
const END_OF_EVENTS: &str = "\n]}]}]}";

/// Which commit the grandchild agent made.
enum Grandchild {
    /// The second commit on main.
    OnMain,
    /// A commit the repository does not have.
    Absent,
    /// None: no sighting is kept at all, of any run.
    NoSightings,
}

/// A ledger of the case and a repository, with: the main run made the commit
/// on main, the agent the commit on `dropped`, and the grandchild as `grandchild`
/// says; and the definition: reachable from main is a yield, from `dropped` a
/// loss, otherwise pending.
fn built(name: &str, events: Events, grandchild: Grandchild) -> (PathBuf, Repo, PathBuf) {
    let dir = fresh_dir(name);
    let ledger = dir.join("ledger");
    document(
        &in_ledger(
            &ledger,
            true,
            &["import", text_of(&core_fixture("claude_code/nested"))],
        ),
        0,
    );
    let body = fs::read_to_string(core_fixture("claude_code_events/nested_events.json"))
        .expect("the events are read");
    let body = match events {
        Events::None => None,
        Events::AsTheyAre => Some((body, 4)),
        Events::WithoutMainCost => {
            assert!(body.contains(MAIN_COST), "the fixture has the cost");
            Some((body.replace(MAIN_COST, ""), 4))
        }
        Events::WithoutGrandchild => {
            let from = body
                .find(GRANDCHILD_EVENT)
                .expect("the fixture has the grandchild's call");
            let to = body
                .rfind(END_OF_EVENTS)
                .expect("the fixture ends its records");
            Some((format!("{}{}", &body[..from], &body[to..]), 3))
        }
    };
    if let Some((body, created)) = body {
        let opened = open(&ledger).expect("the ledger is opened");
        let report = opened
            .receive_events(body.as_bytes())
            .expect("the events are received");
        assert_eq!(report.ingest().created(), created);
    }
    let repo = repository(&dir);
    let absent = "9".repeat(40);
    let third = match grandchild {
        Grandchild::OnMain => Some(repo.also_main.as_str()),
        Grandchild::Absent => Some(absent.as_str()),
        Grandchild::NoSightings => None,
    };
    if let Some(third) = third {
        keep(
            &ledger,
            vec![
                made_by(&run_of(None), "t1", &repo.on_main),
                made_by(&run_of(Some(AGENT)), "t2", &repo.dropped),
                made_by(&run_of(Some(GRANDCHILD)), "t3", third),
            ],
        );
    }
    let definition = dir.join("definition.json");
    fs::write(
        &definition,
        r#"{
  "v": 1,
  "id": "test-measure",
  "version": "1",
  "date": "2026-12-14",
  "estimates": "excluded",
  "rules": [
    { "evidence": "reachable", "condition": { "ref": "refs/heads/main" }, "state": "yield" },
    { "evidence": "reachable", "condition": { "ref": "refs/heads/dropped" }, "state": "loss" }
  ],
  "otherwise": "pending"
}
"#,
    )
    .expect("written");
    (ledger, repo, definition)
}

/// The definition of `built` with `"estimates": "counted"`, written beside it.
fn counting_estimates(definition: &Path) -> PathBuf {
    let text = fs::read_to_string(definition).expect("the definition is read");
    let excluded = "\"estimates\": \"excluded\"";
    assert!(text.contains(excluded), "the definition excludes estimates");
    let counting = definition.with_file_name("definition-counting-estimates.json");
    let text = text.replace(excluded, "\"estimates\": \"counted\"");
    fs::write(&counting, text).expect("written");
    counting
}

fn measured(ledger: &Path, repo: &Repo, definition: &Path, json: bool, extra: &[&str]) -> Run {
    let mut arguments = vec![
        "measure",
        "--definition",
        text_of(definition),
        "--repository",
        text_of(&repo.dir),
    ];
    arguments.extend_from_slice(extra);
    in_ledger(ledger, json, &arguments)
}

fn reason_kinds(doc: &Value) -> Vec<&str> {
    doc["reasons"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|reason| reason["kind"].as_str().expect("a kind"))
        .collect()
}

/// The document of a run whose figures cannot be trusted: code 1, no measure.
fn withheld(run: &Run) -> Value {
    let doc = document(run, 1);
    assert_eq!(doc["trusted"], false);
    assert_eq!(doc["measure"], Value::Null);
    doc
}

/// The member `member` of the document of `stdout`, as the bytes the program
/// wrote.
fn raw<'a>(stdout: &'a str, member: &str) -> &'a str {
    let document: std::collections::BTreeMap<&str, &RawValue> =
        serde_json::from_str(stdout).expect("standard output is one JSON document");
    let value: &RawValue = document
        .get(member)
        .unwrap_or_else(|| panic!("{member} is written"));
    value.get()
}

/// The lines of the text of a run whose figures cannot be trusted that say why,
/// one for each reason, between `trusted: no` and the line that says no measure
/// is offered.
fn said_reasons(run: &Run) -> Vec<&str> {
    assert_eq!(run.code, Some(1), "stderr: {}", run.stderr);
    let lines: Vec<&str> = run.stdout.lines().collect();
    let from = lines
        .iter()
        .position(|line| *line == "trusted: no")
        .unwrap_or_else(|| panic!("the text says it is not trusted: {}", run.stdout));
    let to = lines
        .iter()
        .position(|line| *line == "measure: none offered, as the figures cannot be trusted")
        .unwrap_or_else(|| panic!("the text says no measure is offered: {}", run.stdout));
    lines[from + 1..to].to_vec()
}

// ---- the tests ----------------------------------------------------------------------------

#[test]
fn a_ledger_that_can_be_trusted_gives_the_measure_as_a_set_with_no_baseline() {
    let (ledger, repo, definition) = built("trusted", Events::AsTheyAre, Grandchild::OnMain);
    let doc = document(&measured(&ledger, &repo, &definition, true, &[]), 0);
    assert_eq!(doc["v"], 1);
    assert_eq!(doc["definition"]["id"], "test-measure");
    assert_eq!(doc["definition"]["version"], "1");
    assert_eq!(doc["definition"]["sha256"].as_str().map(str::len), Some(64));
    assert_eq!(doc["bounds"]["version"], "1");
    assert_eq!(doc["bounds"]["share_at_most"]["numerator"], 1);
    assert_eq!(doc["bounds"]["share_at_most"]["denominator"], 10);
    assert_eq!(doc["trusted"], true);
    assert_eq!(doc["reasons"], serde_json::json!([]));
    let checks = &doc["checks"];
    assert_eq!(checks["calls"], 4);
    assert_eq!(checks["disagreeing"], 0);
    assert_eq!(checks["agreement"]["numerator"], 4);
    assert_eq!(checks["agreement"]["denominator"], 4);
    assert_eq!(checks["cost_absent"], 0);
    assert_eq!(checks["unreadable_records"], 0);
    assert_eq!(checks["unreadable_beside"], 0);
    assert_eq!(checks["commits_judged"], 3);
    assert_eq!(checks["cost"], "0.01");
    assert_eq!(checks["unsettled_cost"], "0");
    assert_eq!(doc["damaged_files"]["count"], 0);
    assert_eq!(doc["damaged_files"]["files"], serde_json::json!([]));

    let set = &doc["measure"];
    // The main run (0.001) and the grandchild (0.004) are a yield; the agent
    // (0.005) a loss. A share is its two numbers and nothing else: no float.
    assert_eq!(set["yield"]["numerator"], "0.005");
    assert_eq!(set["yield"]["denominator"], "0.01");
    assert_eq!(
        set["yield"].as_object().map(|members| members.len()),
        Some(2)
    );
    assert!(
        set["four_summed"]["denominator"]
            .as_u64()
            .is_some_and(|whole| whole > 0)
    );
    assert!(
        set["output_only"]["denominator"]
            .as_u64()
            .is_some_and(|whole| whole > 0)
    );
    assert_eq!(set["baseline"], "not_kept");
    assert_eq!(set["spread"]["sessions_with_share"], 1);
    assert_eq!(set["spread"]["lowest"], set["spread"]["highest"]);
    assert_eq!(set["counts"]["commits"], 3);
    assert_eq!(set["counts"]["sessions"], 1);
    assert_eq!(set["counts"]["calls"], 4);
}

#[test]
fn the_text_says_it_is_trusted_and_writes_the_set() {
    let (ledger, repo, definition) = built("text", Events::AsTheyAre, Grandchild::OnMain);
    let run = measured(&ledger, &repo, &definition, false, &[]);
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    let lines: Vec<&str> = run.stdout.lines().collect();
    assert!(lines.contains(&"trusted: yes"), "{}", run.stdout);
    assert!(lines.contains(&"yield over the reported cost: 0.5000 (0.005 of 0.01)"));
    assert!(lines.contains(&"baseline: none kept"));
    assert!(lines.contains(&"counts: commits 3, sessions 1, calls 4"));
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("definition: test-measure version 1 (2026-12-14"))
    );
}

#[test]
fn the_text_says_whether_estimates_are_counted() {
    let (ledger, repo, definition) = built("estimates-text", Events::AsTheyAre, Grandchild::OnMain);
    let excluded = measured(&ledger, &repo, &definition, false, &[]);
    assert_eq!(excluded.code, Some(0), "stderr: {}", excluded.stderr);
    assert!(
        excluded
            .stdout
            .lines()
            .any(|line| line == "estimates: excluded (records only)"),
        "{}",
        excluded.stdout
    );
    let counting = counting_estimates(&definition);
    let counted = measured(&ledger, &repo, &counting, false, &[]);
    assert_eq!(counted.code, Some(0), "stderr: {}", counted.stderr);
    assert!(
        counted
            .stdout
            .lines()
            .any(|line| line == "estimates: counted"),
        "{}",
        counted.stdout
    );
    let written = document(&measured(&ledger, &repo, &counting, true, &[]), 0);
    assert_eq!(written["estimates"], "counted");
}

#[test]
fn a_transcript_with_no_events_cannot_be_trusted_for_the_paths_and_the_cost() {
    let (ledger, repo, definition) = built("no-events", Events::None, Grandchild::OnMain);
    let run = measured(&ledger, &repo, &definition, true, &[]);
    let doc = withheld(&run);
    // A transcript carries no cost, so the range's reported cost is zero too.
    assert_eq!(
        reason_kinds(&doc),
        ["paths_disagree", "cost_absent", "no_cost"]
    );
    assert_eq!(doc["reasons"][0]["calls"], 4);
    assert_eq!(doc["checks"]["disagreeing"], 4);
    assert_eq!(
        raw(&run.stdout, "reasons"),
        r#"[{"kind":"paths_disagree","calls":4,"events":"none_received"},{"kind":"cost_absent","calls":4},{"kind":"no_cost"}]"#
    );
    let said = measured(&ledger, &repo, &definition, false, &[]);
    assert_eq!(
        said_reasons(&said),
        [
            "  the two paths disagree on 4 calls: no call of the range was received as an event (none was listened to, or every one was lost); see reconcile, and report for the figures of the transcripts",
            "  4 calls with no reported cost, which the yield is over",
            "  the reported cost of the range is zero: a yield over it has no value",
        ]
    );
}

#[test]
fn a_call_whose_event_was_lost_among_events_is_told_as_the_paths_disagreeing_and_no_more() {
    let (ledger, repo, definition) =
        built("lost-event", Events::WithoutGrandchild, Grandchild::OnMain);
    let run = measured(&ledger, &repo, &definition, true, &[]);
    let doc = withheld(&run);
    assert_eq!(reason_kinds(&doc)[0], "paths_disagree");
    // The events hold calls of the range, so the reason has no `events`.
    assert_eq!(
        doc["reasons"][0],
        serde_json::json!({"kind": "paths_disagree", "calls": 1})
    );
    assert_eq!(doc["checks"]["disagreeing"], 1);
    let said = measured(&ledger, &repo, &definition, false, &[]);
    assert_eq!(
        said_reasons(&said)[0],
        "  the two paths disagree on 1 call (see reconcile)"
    );
}

#[test]
fn a_call_with_no_reported_cost_withholds_the_measure() {
    let (ledger, repo, definition) = built("no-cost", Events::WithoutMainCost, Grandchild::OnMain);
    let run = measured(&ledger, &repo, &definition, true, &[]);
    let doc = withheld(&run);
    assert_eq!(reason_kinds(&doc), ["cost_absent"]);
    assert_eq!(doc["reasons"][0]["calls"], 1);
    assert_eq!(
        raw(&run.stdout, "reasons"),
        r#"[{"kind":"cost_absent","calls":1}]"#
    );
    let said = measured(&ledger, &repo, &definition, false, &[]);
    assert_eq!(
        said_reasons(&said),
        ["  1 call with no reported cost, which the yield is over"]
    );
}

#[test]
fn an_unreadable_record_withholds_the_measure() {
    let (ledger, repo, definition) = built("unreadable", Events::AsTheyAre, Grandchild::OnMain);
    // A body that is not events is kept as an unreadable input, whatever the
    // receiving answers.
    let opened = open(&ledger).expect("the ledger is opened");
    let _answered = opened.receive_events(b"not events");
    assert_eq!(opened.unreadable_count().expect("counted"), 1);
    let run = measured(&ledger, &repo, &definition, true, &[]);
    let doc = withheld(&run);
    assert_eq!(reason_kinds(&doc), ["unreadable_records"]);
    assert_eq!(doc["reasons"][0]["count"], 1);
    assert_eq!(
        raw(&run.stdout, "reasons"),
        r#"[{"kind":"unreadable_records","count":1}]"#
    );
    let said = measured(&ledger, &repo, &definition, false, &[]);
    assert_eq!(
        said_reasons(&said),
        ["  1 unreadable records: what they held is not counted"]
    );
}

#[test]
fn a_ledger_with_no_link_cannot_be_trusted() {
    let (ledger, repo, definition) = built("no-link", Events::AsTheyAre, Grandchild::NoSightings);
    let run = measured(&ledger, &repo, &definition, true, &[]);
    let doc = withheld(&run);
    assert_eq!(reason_kinds(&doc), ["nothing_judged", "unsettled"]);
    assert_eq!(doc["reasons"][1]["share"]["numerator"], "0.01");
    assert_eq!(
        raw(&run.stdout, "reasons"),
        r#"[{"kind":"nothing_judged"},{"kind":"unsettled","share":{"numerator":"0.01","denominator":"0.01"}}]"#
    );
    let said = measured(&ledger, &repo, &definition, false, &[]);
    assert_eq!(
        said_reasons(&said),
        [
            "  no commit is linked to a run of the range",
            "  1.0000 (0.01 of 0.01) of the reported cost is in runs not settled, more than the bounds allow",
        ]
    );
}

#[test]
fn cost_not_settled_above_a_tenth_withholds_the_measure() {
    let (ledger, repo, definition) = built("unsettled", Events::AsTheyAre, Grandchild::Absent);
    let written = measured(&ledger, &repo, &definition, true, &[]);
    let doc = withheld(&written);
    assert_eq!(reason_kinds(&doc), ["unsettled"]);
    // The grandchild's 0.004 of the 0.01 is in a run whose commit is unknown.
    assert_eq!(doc["reasons"][0]["share"]["numerator"], "0.004");
    assert_eq!(doc["reasons"][0]["share"]["denominator"], "0.01");
    assert_eq!(
        raw(&written.stdout, "reasons"),
        r#"[{"kind":"unsettled","share":{"numerator":"0.004","denominator":"0.01"}}]"#
    );
    let run = measured(&ledger, &repo, &definition, false, &[]);
    assert_eq!(
        said_reasons(&run),
        [
            "  0.4000 (0.004 of 0.01) of the reported cost is in runs not settled, more than the bounds allow"
        ]
    );
    assert_eq!(run.code, Some(1));
    assert!(run.stdout.lines().any(|line| line == "trusted: no"));
    assert!(
        run.stdout
            .lines()
            .any(|line| line == "measure: none offered, as the figures cannot be trusted")
    );
    assert!(!run.stdout.contains("yield over the reported cost"));
}

#[test]
fn links_on_an_estimate_above_a_tenth_withhold_the_measure() {
    // The commit on main, which the sightings say the main run made, is
    // corrected to have been made by the grandchild agent instead: a correction
    // is made after the work, so the link it makes is an estimate, and the
    // definition counts estimates, so the commit is still judged, now on an
    // estimate. The three commits stay judged, 1 of them on an estimate, above
    // a tenth. Every run that has a commit stays settled: the grandchild has two
    // commits on main, both a yield, and the agent its loss. The main run is
    // left with no link, but its 0.001 of the 0.01 is a tenth, not above it, so
    // the cost not settled gives no reason.
    let (ledger, repo, definition) = built("estimates", Events::AsTheyAre, Grandchild::OnMain);
    let definition = counting_estimates(&definition);
    let correction = [
        "correct",
        "made",
        repo.on_main.as_str(),
        "--session",
        SESSION,
        "--agent",
        GRANDCHILD,
    ];
    let said = document(&in_ledger(&ledger, true, &correction), 0);
    assert_eq!(said["kept"], "new");
    let run = measured(&ledger, &repo, &definition, true, &[]);
    let doc = withheld(&run);
    assert_eq!(doc["estimates"], "counted");
    assert_eq!(reason_kinds(&doc), ["estimate_links"]);
    assert_eq!(doc["reasons"][0]["links"], 1);
    assert_eq!(doc["reasons"][0]["judged"], 3);
    assert_eq!(doc["checks"]["commits_judged"], 3);
    assert_eq!(doc["checks"]["estimate_links"], 1);
    assert_eq!(doc["checks"]["unsettled_cost"], "0.001");
    assert_eq!(
        raw(&run.stdout, "reasons"),
        r#"[{"kind":"estimate_links","links":1,"judged":3}]"#
    );
    let said = measured(&ledger, &repo, &definition, false, &[]);
    assert_eq!(
        said_reasons(&said),
        ["  1 of 3 commits judged are linked on an estimate, more than the bounds allow"]
    );
}

#[test]
fn a_session_with_no_call_has_nothing_to_measure() {
    let (ledger, repo, definition) = built("no-calls", Events::AsTheyAre, Grandchild::OnMain);
    let session = ["--session", "f1000000-0000-4000-8000-000000000000"];
    let run = measured(&ledger, &repo, &definition, true, &session);
    let doc = withheld(&run);
    assert_eq!(reason_kinds(&doc), ["no_calls"]);
    assert_eq!(raw(&run.stdout, "reasons"), r#"[{"kind":"no_calls"}]"#);
    let said = measured(&ledger, &repo, &definition, false, &session);
    assert_eq!(said_reasons(&said), ["  the range has no call"]);
}

#[test]
fn a_definition_must_be_given_before_the_ledger_is_looked_for() {
    let dir = fresh_dir("no-definition");
    let both = ["measure", "--definition", "d.json", "--template", "tag"];
    for arguments in [&["measure"][..], &both[..]] {
        let run = in_ledger(&dir.join("absent"), false, arguments);
        // The parser refuses it, naming both options.
        assert_eq!(run.code, Some(2), "{arguments:?}: {}", run.stderr);
        assert_eq!(run.stdout, "");
        assert!(run.stderr.contains("--definition"), "{}", run.stderr);
        assert!(run.stderr.contains("--template"), "{}", run.stderr);
    }
    assert!(!dir.join("absent").exists());
}

#[test]
fn a_directory_that_is_not_a_ledger_is_refused_and_nothing_is_made_in_it() {
    let dir = fresh_dir("not-a-ledger");
    let absent = dir.join("absent");
    let empty = dir.join("empty");
    fs::create_dir(&empty).expect("a directory");
    for path in [&absent, &empty] {
        let run = in_ledger(path, false, &["measure", "--template", "tag"]);
        assert_eq!(run.code, Some(2), "stderr: {}", run.stderr);
        assert_eq!(run.stdout, "");
        assert_eq!(
            run.stderr.trim_end(),
            format!(
                "tokenprobe: {} is not a ledger; import makes one",
                text_of(path)
            )
        );
    }
    assert!(!absent.exists());
    assert_eq!(fs::read_dir(&empty).expect("a directory").count(), 0);
}

/// Keeps a correction that changes no figure of the case, then makes its file
/// unreadable. Returns nothing: the file is one damaged file of the ledger.
fn with_a_damaged_correction(ledger: &Path, repo: &Repo) {
    let correction = [
        "correct",
        "made",
        repo.on_main.as_str(),
        "--session",
        SESSION,
        "--agent",
        GRANDCHILD,
    ];
    let said = document(&in_ledger(ledger, true, &correction), 0);
    let key = said["correction"]["key"].as_str().expect("a key");
    let path = ledger
        .join("corrections")
        .join("v1")
        .join(&key[..2])
        .join(format!("{key}.json"));
    fs::write(path, "{").expect("damaged");
}

#[test]
fn a_damaged_file_withholds_a_measure_of_the_whole_ledger_and_is_named() {
    let (ledger, repo, definition) = built("damaged-whole", Events::AsTheyAre, Grandchild::OnMain);
    with_a_damaged_correction(&ledger, &repo);
    let written = measured(&ledger, &repo, &definition, true, &[]);
    let doc = withheld(&written);
    assert_eq!(reason_kinds(&doc), ["unreadable_records"]);
    assert_eq!(doc["reasons"][0]["count"], 1);
    assert_eq!(
        raw(&written.stdout, "reasons"),
        r#"[{"kind":"unreadable_records","count":1}]"#
    );
    assert_eq!(doc["checks"]["unreadable_records"], 1);
    assert_eq!(doc["checks"]["unreadable_beside"], 0);
    assert_eq!(doc["damaged_files"]["count"], 1);
    let path = doc["damaged_files"]["files"][0]["path"]
        .as_str()
        .expect("a path");
    assert!(path.starts_with("corrections/"), "{path}");
    let run = measured(&ledger, &repo, &definition, false, &[]);
    assert_eq!(run.code, Some(1));
    assert!(run.stdout.lines().any(|line| line == "damaged files: 1"));
    assert_eq!(
        said_reasons(&run),
        ["  1 unreadable records: what they held is not counted"]
    );
}

#[test]
fn what_is_of_no_session_is_told_beside_a_measure_of_a_session_and_does_not_withhold_it() {
    let (ledger, repo, definition) = built("beside", Events::AsTheyAre, Grandchild::OnMain);
    // A body that is not events is an unreadable input of no session; and one
    // damaged file. Neither is of the session measured.
    let opened = open(&ledger).expect("the ledger is opened");
    let _answered = opened.receive_events(b"not events");
    with_a_damaged_correction(&ledger, &repo);
    let doc = document(
        &measured(&ledger, &repo, &definition, true, &["--session", SESSION]),
        0,
    );
    assert_eq!(doc["trusted"], true);
    assert_eq!(doc["checks"]["unreadable_records"], 0);
    assert_eq!(doc["checks"]["unreadable_beside"], 2);
    assert_eq!(doc["damaged_files"]["count"], 1);
    let run = measured(&ledger, &repo, &definition, false, &["--session", SESSION]);
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    let lines: Vec<&str> = run.stdout.lines().collect();
    assert!(
        lines.contains(&"  unreadable records of the range, which withhold it: 0"),
        "{}",
        run.stdout
    );
    assert!(
        lines.contains(&"  unreadable records of no session and damaged files, told beside it: 2"),
        "{}",
        run.stdout
    );
}

#[test]
fn a_session_with_no_call_is_not_given_the_unreadable_records_of_no_session_as_a_reason() {
    let (ledger, repo, definition) = built("both", Events::AsTheyAre, Grandchild::OnMain);
    let opened = open(&ledger).expect("the ledger is opened");
    let _answered = opened.receive_events(b"not events");
    let session = ["--session", "f1000000-0000-4000-8000-000000000000"];
    let run = measured(&ledger, &repo, &definition, true, &session);
    let doc = withheld(&run);
    // The session has no call. What is of no session withholds nothing of it.
    assert_eq!(reason_kinds(&doc), ["no_calls"]);
    assert_eq!(doc["checks"]["unreadable_records"], 0);
    assert_eq!(doc["checks"]["unreadable_beside"], 1);
    assert_eq!(raw(&run.stdout, "reasons"), r#"[{"kind":"no_calls"}]"#);
    let said = measured(&ledger, &repo, &definition, false, &session);
    assert_eq!(said_reasons(&said), ["  the range has no call"]);
}

// ---- what measure offers: the place, the bytes and the text of three members -----------

/// The lines of the text of `run` from the line `first` on, `count` of them.
fn block_from<'a>(run: &'a Run, first: &str, count: usize) -> Vec<&'a str> {
    let lines: Vec<&str> = run.stdout.lines().collect();
    let from = lines
        .iter()
        .position(|line| *line == first)
        .unwrap_or_else(|| panic!("the text has the line {first}: {}", run.stdout));
    lines.iter().skip(from).take(count).copied().collect()
}

#[test]
fn a_trusted_measure_is_written_between_the_damaged_files_and_the_currency() {
    let (ledger, repo, definition) = built("pin-trusted", Events::AsTheyAre, Grandchild::OnMain);
    let run = measured(&ledger, &repo, &definition, true, &[]);
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    let written = format!(
        r#""damaged_files":{},"trusted":true,"reasons":[],"measure":{},"currency":{}"#,
        raw(&run.stdout, "damaged_files"),
        raw(&run.stdout, "measure"),
        raw(&run.stdout, "currency")
    );
    assert!(run.stdout.contains(&written), "{}", run.stdout);
}

#[test]
fn a_trusted_measure_is_written_as_these_bytes() {
    let (ledger, repo, definition) = built("pin-set", Events::AsTheyAre, Grandchild::OnMain);
    let run = measured(&ledger, &repo, &definition, true, &[]);
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    // The yield is the main run and the grandchild, the loss the agent; the
    // one session's share is the yield's, so its lowest and highest are it.
    assert_eq!(
        raw(&run.stdout, "measure"),
        concat!(
            r#"{"yield":{"numerator":"0.005","denominator":"0.01"},"#,
            r#""four_summed":{"numerator":10010,"denominator":11110},"#,
            r#""output_only":{"numerator":2002,"denominator":2222},"#,
            r#""baseline":"not_kept","#,
            r#""spread":{"sessions_with_share":1,"sessions_without_share":0,"#,
            r#""lowest":{"numerator":"0.005","denominator":"0.01"},"#,
            r#""highest":{"numerator":"0.005","denominator":"0.01"}},"#,
            r#""counts":{"commits":3,"sessions":1,"calls":4}}"#
        )
    );
}

#[test]
fn the_text_of_a_trusted_measure_is_this_block_in_this_order() {
    let (ledger, repo, definition) = built("pin-text", Events::AsTheyAre, Grandchild::OnMain);
    let run = measured(&ledger, &repo, &definition, false, &[]);
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    assert_eq!(
        block_from(&run, "trusted: yes", 8),
        [
            "trusted: yes",
            "yield over the reported cost: 0.5000 (0.005 of 0.01)",
            "yield over the four kinds of tokens summed: 0.9010 (10010 of 11110)",
            "yield over output tokens: 0.9010 (2002 of 2222)",
            "baseline: none kept",
            "spread over sessions: lowest 0.5000 (0.005 of 0.01), highest 0.5000 (0.005 of 0.01); sessions with a share 1, without 0",
            "counts: commits 3, sessions 1, calls 4",
            "currency of the reported cost: usd",
        ]
    );
}

#[test]
fn a_session_with_no_call_is_written_withheld_with_its_measure_null_and_in_place() {
    let (ledger, repo, definition) = built("pin-no-calls", Events::AsTheyAre, Grandchild::OnMain);
    let session = ["--session", "f1000000-0000-4000-8000-000000000000"];
    let run = measured(&ledger, &repo, &definition, true, &session);
    assert_eq!(run.code, Some(1), "stderr: {}", run.stderr);
    let written = format!(
        r#""damaged_files":{},"trusted":false,"reasons":[{{"kind":"no_calls"}}],"measure":null,"currency":{}"#,
        raw(&run.stdout, "damaged_files"),
        raw(&run.stdout, "currency")
    );
    assert!(run.stdout.contains(&written), "{}", run.stdout);
}

#[test]
fn the_text_of_a_session_with_no_call_is_this_block_and_has_no_figure() {
    let (ledger, repo, definition) =
        built("pin-no-calls-text", Events::AsTheyAre, Grandchild::OnMain);
    let session = ["--session", "f1000000-0000-4000-8000-000000000000"];
    let run = measured(&ledger, &repo, &definition, false, &session);
    assert_eq!(run.code, Some(1), "stderr: {}", run.stderr);
    assert_eq!(
        block_from(&run, "trusted: no", 4),
        [
            "trusted: no",
            "  the range has no call",
            "measure: none offered, as the figures cannot be trusted",
            "currency of the reported cost: usd",
        ]
    );
    for line in run.stdout.lines() {
        assert!(!line.starts_with("yield over"), "{line}");
        assert!(!line.starts_with("baseline:"), "{line}");
        assert!(!line.starts_with("spread over"), "{line}");
    }
}

#[test]
fn a_withheld_measure_with_three_reasons_is_written_in_place_with_its_measure_null() {
    let (ledger, repo, definition) = built("pin-no-events", Events::None, Grandchild::OnMain);
    let run = measured(&ledger, &repo, &definition, true, &[]);
    assert_eq!(run.code, Some(1), "stderr: {}", run.stderr);
    let written = format!(
        r#""damaged_files":{},"trusted":false,"reasons":[{{"kind":"paths_disagree","calls":4,"events":"none_received"}},{{"kind":"cost_absent","calls":4}},{{"kind":"no_cost"}}],"measure":null,"currency":{}"#,
        raw(&run.stdout, "damaged_files"),
        raw(&run.stdout, "currency")
    );
    assert!(run.stdout.contains(&written), "{}", run.stdout);
}

// ---- a measure by piece of work (ADR-119) ---------------------------------------

/// The definition of `built` in format 2, of unit `work`, written beside it.
fn of_unit_work(definition: &Path) -> PathBuf {
    let text = fs::read_to_string(definition).expect("the definition is read");
    let first = "\"v\": 1,";
    assert!(text.contains(first), "the definition is of format 1");
    let by_work = definition.with_file_name("definition-by-work.json");
    let text = text.replace(first, "\"v\": 2,\n  \"unit\": \"work\",");
    fs::write(&by_work, text).expect("written");
    by_work
}

#[test]
fn a_definition_of_unit_work_measures_by_piece_of_work_in_members_of_its_own() {
    let (ledger, repo, definition) = built("by-work", Events::AsTheyAre, Grandchild::OnMain);
    let by_work = of_unit_work(&definition);
    let doc = withheld(&measured(&ledger, &repo, &by_work, true, &[]));
    // The definition is named as under the unit `run`; the bounds name the
    // reading by work.
    assert_eq!(doc["definition"]["unit"], Value::Null);
    assert_eq!(doc["bounds"]["version"], "work-1");
    assert_eq!(doc["bounds"]["share_at_most"]["numerator"], 1);
    assert_eq!(doc["bounds"]["share_at_most"]["denominator"], 10);
    // The members of a measure by run are null; the figures by work are in
    // members of their own.
    assert_eq!(doc["checks"], Value::Null);
    assert_eq!(doc["measure_by_work"], Value::Null);
    let checks = &doc["checks_by_work"];
    assert_eq!(checks["calls"], 4);
    assert_eq!(checks["disagreeing"], 0);
    assert_eq!(checks["commits_judged"], 3);
    assert_eq!(checks["commits_placed"], 0);
    assert_eq!(checks["unreadable_records"], 0);
    assert_eq!(checks["work_damaged_files"], 0);
    assert_eq!(checks["cost"], "0.01");
    // No call of the case is in a piece of work: every one is outside, for a
    // reason or for having no prompt id, and its cost is not settled by work.
    let outside = checks["calls_outside_work"].as_u64().expect("a count");
    let no_prompt = checks["calls_no_prompt"].as_u64().expect("a count");
    assert_eq!(outside + no_prompt, 4);
    assert_eq!(checks["unsettled_work_cost"], "0.01");
    // The definition excludes estimates: none were counted, which is not 0.
    assert_eq!(checks["estimate_tie_cost"], Value::Null);
    assert!(checks["estimates_passed_over"].is_object(), "{checks}");
    assert!(checks.get("unsettled_cost").is_none(), "{checks}");
    let kinds = reason_kinds(&doc);
    assert!(kinds.contains(&"unsettled_work"), "{kinds:?}");
    assert!(!kinds.contains(&"unsettled"), "{kinds:?}");
    assert!(
        kinds.contains(&"outside_work") || kinds.contains(&"no_prompt_id"),
        "{kinds:?}"
    );
}

/// The request ids of the four calls of the case.
const REQUESTS: [&str; 4] = [
    "req_ee0200000000000000000001",
    "req_ee0200000000000000000002",
    "req_ee0200000000000000000003",
    "req_ee0200000000000000000004",
];

/// `work place` with `arguments`, sent by `person` with the basis `stated`,
/// which is kept.
fn placed_by_statement(ledger: &Path, arguments: &[&str]) {
    let mut all = vec!["work", "place", "--writer", "person", "--basis", "stated"];
    all.extend_from_slice(arguments);
    let doc = document(&in_ledger(ledger, true, &all), 0);
    assert_eq!(doc["result"], "kept", "{doc}");
}

/// Every call of the case is put in the piece of work `w-measured` by a
/// statement (the tie `record`), with the two commits on main: the measure by
/// piece of work is within `work-1` and offered, with exit code 0.
#[test]
fn a_ledger_whose_calls_are_tied_to_work_by_record_gives_the_measure_by_work() {
    let (ledger, repo, definition) =
        built("by-work-trusted", Events::AsTheyAre, Grandchild::OnMain);
    let by_work = of_unit_work(&definition);
    document(
        &in_ledger(&ledger, true, &["work", "declare", "w-measured"]),
        0,
    );
    for request in REQUESTS {
        placed_by_statement(
            &ledger,
            &[
                "--session",
                SESSION,
                "--call",
                request,
                "--work",
                "w-measured",
            ],
        );
    }
    for commit in [&repo.on_main, &repo.also_main] {
        placed_by_statement(
            &ledger,
            &[
                "--repository",
                text_of(&repo.dir),
                "--commit",
                commit,
                "--work",
                "w-measured",
            ],
        );
    }
    let doc = document(&measured(&ledger, &repo, &by_work, true, &[]), 0);
    assert_eq!(doc["bounds"]["version"], "work-1");
    assert_eq!(doc["trusted"], true, "{doc}");
    assert_eq!(doc["reasons"], serde_json::json!([]));
    assert_eq!(doc["checks"], Value::Null);
    assert_eq!(doc["measure"], Value::Null);
    let checks = &doc["checks_by_work"];
    assert_eq!(checks["calls"], 4);
    assert_eq!(checks["calls_outside_work"], 0);
    assert_eq!(checks["calls_no_prompt"], 0);
    assert_eq!(checks["unsettled_work_cost"], "0");
    let set = &doc["measure_by_work"];
    assert!(set.is_object(), "{doc}");
    assert_eq!(set["yield"]["denominator"], "0.01");
    assert_eq!(set["yield"]["numerator"], "0.01");
    assert_eq!(set["spread"]["works"], 1);
    assert_eq!(set["spread"]["works_without_record_call"], 0);
    let works = set["works"].as_array().expect("a list");
    assert_eq!(works.len(), 1, "{set}");
    assert_eq!(works[0]["work"], "w-measured");
    assert_eq!(works[0]["part"], "yield");
    assert_eq!(works[0]["record"]["calls"], 4);
    // The definition excludes estimates: the estimate tie is not counted.
    assert_eq!(works[0]["estimate"], Value::Null);
    let text = measured(&ledger, &repo, &by_work, false, &[]);
    assert_eq!(text.code, Some(0), "stderr: {}", text.stderr);
    assert!(
        text.stdout.lines().any(|line| line == "trusted: yes"),
        "{}",
        text.stdout
    );
}

#[test]
fn a_definition_of_unit_run_writes_no_member_by_work() {
    let (ledger, repo, definition) = built("by-run", Events::AsTheyAre, Grandchild::OnMain);
    let doc = document(&measured(&ledger, &repo, &definition, true, &[]), 0);
    assert_eq!(doc["bounds"]["version"], "1");
    assert!(doc.get("checks_by_work").is_none(), "{doc}");
    assert!(doc.get("measure_by_work").is_none(), "{doc}");
}

#[test]
fn one_session_under_a_definition_of_unit_work_is_refused() {
    let (ledger, repo, definition) =
        built("by-work-session", Events::AsTheyAre, Grandchild::OnMain);
    let by_work = of_unit_work(&definition);
    let run = measured(&ledger, &repo, &by_work, true, &["--session", SESSION]);
    assert_eq!(run.code, Some(2), "stdout: {}", run.stdout);
    assert_eq!(run.stdout, "");
    assert!(run.stderr.contains("unit work"), "{}", run.stderr);
}

#[test]
fn the_text_of_a_measure_by_work_names_its_bounds_and_its_checks() {
    let (ledger, repo, definition) = built("by-work-text", Events::AsTheyAre, Grandchild::OnMain);
    let by_work = of_unit_work(&definition);
    let run = measured(&ledger, &repo, &by_work, false, &[]);
    let lines: Vec<&str> = run.stdout.lines().collect();
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("bounds: version work-1: ")),
        "{}",
        run.stdout
    );
    assert!(
        lines.contains(&"checks by piece of work:"),
        "{}",
        run.stdout
    );
    assert!(!lines.contains(&"checks:"), "{}", run.stdout);
    let said = said_reasons(&run);
    assert!(
        said.iter().any(|line| line
            .ends_with("of the reported cost is not settled by work, more than the bounds allow")),
        "{said:?}"
    );
}
