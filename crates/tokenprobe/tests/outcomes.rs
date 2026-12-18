//! `tokenprobe outcomes`, run as a program over a ledger and a repository the
//! test builds: the session records of the core's synthetic fixtures imported
//! with the command itself, a repository made with the real `git` in a
//! temporary directory, and the commit sightings a hook keeps, naming that
//! repository's commits, written by the core from the test (#67, #68).
#![cfg(feature = "cli")]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicI64, Ordering};

use serde_json::value::RawValue;
use serde_json::{Value, json};
use tokenprobe::app::ports::AdapterId;
use tokenprobe::app::ports::hook::SightingStore;
use tokenprobe::domain::commit::{
    Candidate, CommitHash, EntryKind, HashLookup, JournalEntry, ObjectHash, ShortHash,
};
use tokenprobe::domain::cost::Decimal;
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
use tokenprobe::infra::definition::{DEFAULT_BRANCH, MERGED_PULL_REQUEST, TAG, TEMPLATE_NAMES};
use tokenprobe::infra::fact_store::files::FileLedger;
use tokenprobe::infra::rfc3339::{parse_time, time_text};

#[allow(
    dead_code,
    reason = "a helper shared by several test targets; each uses part of it"
)]
mod members;

const SESSION_A: &str = "a5000000-0000-4000-8000-000000000000";
const SESSION_B: &str = "b5000000-0000-4000-8000-000000000000";
const AGENT_A: &str = "a5555555555555555";
const AGENT_B: &str = "a6666666666666666";

// ---- the program ------------------------------------------------------------------

fn fixture(name: &str) -> PathBuf {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tokenprobe-core/tests/fixtures/claude_code"
    ))
    .join(name)
}

fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("outcomes")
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
    in_ledger_with(ledger, json, arguments, |_| {})
}

/// As [`in_ledger`], with `configure` given the command before it runs (a
/// working directory, a `PATH`).
fn in_ledger_with(
    ledger: &Path,
    json: bool,
    arguments: &[&str],
    configure: impl FnOnce(&mut Command),
) -> Run {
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
    configure(&mut command);
    let output = command.output().expect("the program runs");
    Run {
        code: output.status.code(),
        stdout: String::from_utf8(output.stdout).expect("standard output is text"),
        stderr: String::from_utf8(output.stderr).expect("standard error is text"),
    }
}

fn document(run: &Run) -> Value {
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    assert_eq!(run.stderr, "");
    serde_json::from_str(&run.stdout).expect("standard output is one JSON document")
}

fn failure(run: &Run) -> &str {
    assert_eq!(
        run.code,
        Some(2),
        "stdout: {} stderr: {}",
        run.stdout,
        run.stderr
    );
    assert_eq!(run.stdout, "");
    run.stderr.trim_end_matches('\n')
}

fn imported(dir: &Path) -> PathBuf {
    let ledger = dir.join("ledger");
    document(&in_ledger(
        &ledger,
        true,
        &["import", text_of(&fixture("two_sessions"))],
    ));
    ledger
}

fn number(value: &Value) -> u64 {
    value.as_u64().expect("a count")
}

/// The made-up price table `name` of the core's fixtures.
fn prices_fixture(name: &str) -> PathBuf {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tokenprobe-core/tests/fixtures/prices"
    ))
    .join(name)
}

/// Every integer of `value` that is not 0, by its path.
fn integers(value: &Value, path: &str, found: &mut BTreeMap<String, u64>) {
    match value {
        Value::Number(count) => {
            let count = count.as_u64().expect("an integer");
            if count != 0 {
                found.insert(path.to_owned(), count);
            }
        }
        Value::Object(members) => {
            for (name, member) in members {
                integers(member, &format!("{path}/{name}"), found);
            }
        }
        _ => {}
    }
}

/// Every amount of `value` (a decimal string, as an amount of a cost is
/// written), by its path.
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

/// `value` without the members that name a run rather than count its calls.
fn figures_of(value: &Value) -> Value {
    let mut figures = value.clone();
    if let Value::Object(members) = &mut figures {
        for name in ["session", "run", "part"] {
            members.remove(name);
        }
    }
    figures
}

/// `pieces` add up to `whole`, in every count (tokens included) and every
/// amount of a cost the whole holds.
fn assert_adds_up(whole: &Value, pieces: &[Value], what: &str) {
    let mut expected = BTreeMap::new();
    integers(whole, "", &mut expected);
    let mut found: BTreeMap<String, u64> = BTreeMap::new();
    for piece in pieces {
        let mut of_piece = BTreeMap::new();
        integers(piece, "", &mut of_piece);
        for (path, count) in of_piece {
            *found.entry(path).or_default() += count;
        }
    }
    assert_eq!(found, expected, "{what}: the counts");

    let mut expected = BTreeMap::new();
    amounts(whole, "", &mut expected);
    let mut found: BTreeMap<String, Decimal> = BTreeMap::new();
    for piece in pieces {
        let mut of_piece = BTreeMap::new();
        amounts(piece, "", &mut of_piece);
        for (path, amount) in of_piece {
            let sum = found
                .get(&path)
                .map_or(Ok(amount.clone()), |held| held.checked_add(&amount))
                .expect("fits");
            found.insert(path, sum);
        }
    }
    assert_eq!(found, expected, "{what}: the amounts");
}

const PARTS: [&str; 7] = [
    "yield",
    "loss",
    "pending",
    "unknown",
    "mixed",
    "no_link",
    "not_observed",
];

/// The seven parts add up to `totals`, and the runs of each part to that part.
fn assert_the_parts_and_runs_add_up(doc: &Value, what: &str) {
    let parts: Vec<Value> = PARTS
        .iter()
        .map(|name| figures_of(&doc["parts"][*name]))
        .collect();
    assert_adds_up(&figures_of(&doc["totals"]), &parts, what);
    let runs = doc["runs"].as_array().expect("runs");
    for name in PARTS {
        let of_part: Vec<Value> = runs
            .iter()
            .filter(|run| run["part"] == name)
            .map(figures_of)
            .collect();
        if of_part.is_empty() {
            assert_eq!(number(&doc["parts"][name]["calls"]), 0, "{what}: {name}");
            continue;
        }
        assert_adds_up(
            &figures_of(&doc["parts"][name]),
            &of_part,
            &format!("{what}: the runs of {name}"),
        );
    }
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
        .env("GIT_AUTHOR_DATE", "2026-12-12T00:00:00+0000")
        .env("GIT_COMMITTER_DATE", "2026-12-12T00:00:00+0000")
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

/// The commits of the repository: on main, on the branch `dropped`, on the
/// branch `wip`, and a second on main.
struct Repo {
    dir: PathBuf,
    on_main: String,
    dropped: String,
    wip: String,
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
    git(&repo, &["switch", "-c", "wip"]);
    let wip = commit_on(&repo, "work in progress");
    git(&repo, &["switch", "main"]);
    let also_main = commit_on(&repo, "also on main");
    git(&repo, &["tag", "v1"]);
    Repo {
        dir: repo,
        on_main,
        dropped,
        wip,
        also_main,
    }
}

// ---- what a hook keeps ----------------------------------------------------------------

fn hash_of(text: &str) -> CommitHash {
    CommitHash::from_object(ObjectHash::try_from(text).expect("a full hash"))
}

fn run_of(session: &str, agent: Option<&str>) -> SeenRun {
    let place = match agent {
        None => SeenPlace::Main,
        Some(id) => SeenPlace::Agent(AgentId::try_from(id).expect("valid")),
    };
    SeenRun::new(SessionId::try_from(session).expect("valid"), place)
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

/// A ledger and a repository, with: A's main run made a commit on main, A's
/// agent one on `dropped`, B's main run one on `wip` and a second on main, and
/// B's agent one the repository does not have.
fn built(name: &str) -> (PathBuf, Repo, PathBuf) {
    let dir = fresh_dir(name);
    let ledger = imported(&dir);
    let repo = repository(&dir);
    let absent = "9".repeat(40);
    keep(
        &ledger,
        vec![
            made_by(&run_of(SESSION_A, None), "t1", &repo.on_main),
            made_by(&run_of(SESSION_A, Some(AGENT_A)), "t2", &repo.dropped),
            made_by(&run_of(SESSION_B, None), "t3", &repo.wip),
            made_by(&run_of(SESSION_B, None), "t4", &repo.also_main),
            made_by(&run_of(SESSION_B, Some(AGENT_B)), "t5", &absent),
        ],
    );
    let definition = dir.join("definition.json");
    fs::write(
        &definition,
        r#"{
  "v": 1,
  "id": "test-states",
  "version": "1",
  "date": "2026-12-13",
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

fn state_of<'a>(doc: &'a Value, commit: &str) -> &'a str {
    doc["commits"]
        .as_array()
        .expect("a list")
        .iter()
        .find(|item| item["commit"] == commit)
        .unwrap_or_else(|| panic!("{commit} is listed"))["state"]
        .as_str()
        .expect("a state")
}

/// The member `member` of the document in `stdout`, as the bytes the program
/// wrote.
fn raw<'a>(stdout: &'a str, member: &str) -> &'a str {
    let document: BTreeMap<&str, &RawValue> =
        serde_json::from_str(stdout).expect("standard output is one JSON document");
    let value: &RawValue = document
        .get(member)
        .unwrap_or_else(|| panic!("{member} is written"));
    value.get()
}

/// The members of each commit of the document in `stdout`, as written.
fn raw_commits(stdout: &str) -> Vec<BTreeMap<&str, &RawValue>> {
    serde_json::from_str(raw(stdout, "commits")).expect("a list of commits")
}

/// The member `member` of the commit `commit`, as the bytes the program wrote.
fn raw_of<'a>(stdout: &'a str, commit: &str, member: &str) -> &'a str {
    let quoted = format!("\"{commit}\"");
    let item = raw_commits(stdout)
        .into_iter()
        .find(|item| item["commit"].get() == quoted)
        .unwrap_or_else(|| panic!("{commit} is listed"));
    let value: &RawValue = item[member];
    value.get()
}

/// The `count` lines of the text that follow the line of `commit`.
fn lines_after<'a>(stdout: &'a str, commit: &str, count: usize) -> Vec<&'a str> {
    let lines: Vec<&str> = stdout.lines().collect();
    let at = lines
        .iter()
        .position(|line| line.starts_with(&format!("commit {commit}:")))
        .unwrap_or_else(|| panic!("{commit} is in the text: {stdout}"));
    lines[at + 1..at + 1 + count].to_vec()
}

// The rows of the definition of `built` as the program writes them: row 0
// (`reachable` from main) and row 1 (`reachable` from `dropped`).
const MAIN_HOLDS: &str = r#"{"row":0,"condition":{"evidence":"reachable","ref":"refs/heads/main"},"answer":"holds","strength":"record"}"#;
const MAIN_DOES_NOT: &str = r#"{"row":0,"condition":{"evidence":"reachable","ref":"refs/heads/main"},"answer":"does_not_hold"}"#;
const DROPPED_HOLDS: &str = r#"{"row":1,"condition":{"evidence":"reachable","ref":"refs/heads/dropped"},"answer":"holds","strength":"record"}"#;
const DROPPED_DOES_NOT: &str = r#"{"row":1,"condition":{"evidence":"reachable","ref":"refs/heads/dropped"},"answer":"does_not_hold"}"#;

/// A ledger and a repository where the commit `commit`, made by session A's main
/// run, is reverted on main, with a definition for each switch of estimates:
/// row 0 `reverted` from main is a loss, and row 1 `reachable` from main a yield.
struct Reverted {
    ledger: PathBuf,
    repo: PathBuf,
    commit: String,
    excluded: PathBuf,
    counted: PathBuf,
}

fn reverted(name: &str) -> Reverted {
    let dir = fresh_dir(name);
    let ledger = imported(&dir);
    let repo = dir.join("repo");
    fs::create_dir_all(&repo).expect("made");
    git(&repo, &["init", "-b", "main"]);
    commit_on(&repo, "base");
    fs::write(repo.join("work.txt"), "work\n").expect("written");
    git(&repo, &["add", "work.txt"]);
    let commit = commit_on(&repo, "work to be reverted");
    git(&repo, &["revert", "--no-edit", &commit]);
    keep(
        &ledger,
        vec![made_by(&run_of(SESSION_A, None), "t1", &commit)],
    );
    let definition = |estimates: &str| {
        let path = dir.join(format!("definition_{estimates}.json"));
        fs::write(
            &path,
            format!(
                r#"{{
  "v": 1,
  "id": "test-reverted",
  "version": "1",
  "date": "2026-12-13",
  "estimates": "{estimates}",
  "rules": [
    {{ "evidence": "reverted", "condition": {{ "ref": "refs/heads/main" }}, "state": "loss" }},
    {{ "evidence": "reachable", "condition": {{ "ref": "refs/heads/main" }}, "state": "yield" }}
  ],
  "otherwise": "pending"
}}
"#
            ),
        )
        .expect("written");
        path
    };
    let excluded = definition("excluded");
    let counted = definition("counted");
    Reverted {
        ledger,
        repo,
        commit,
        excluded,
        counted,
    }
}

// ---- the tests ----------------------------------------------------------------------------

#[test]
fn each_commit_gets_its_state_and_the_parts_add_up_to_the_report() {
    let (ledger, repo, definition) = built("states");
    let doc = document(&in_ledger(
        &ledger,
        true,
        &[
            "outcomes",
            "--definition",
            text_of(&definition),
            "--repository",
            text_of(&repo.dir),
        ],
    ));
    assert_eq!(doc["definition"]["id"], "test-states");
    assert_eq!(doc["definition"]["sha256"].as_str().map(str::len), Some(64));
    assert_eq!(doc["estimates"], "excluded");
    assert_eq!(doc["github"], Value::Null);
    assert_eq!(state_of(&doc, &repo.on_main), "yield");
    assert_eq!(state_of(&doc, &repo.dropped), "loss");
    assert_eq!(state_of(&doc, &repo.wip), "pending");
    assert_eq!(state_of(&doc, &repo.also_main), "yield");
    assert_eq!(state_of(&doc, &"9".repeat(40)), "unknown");
    assert_eq!(doc["states"]["yield"], 2);
    assert_eq!(doc["states"]["loss"], 1);
    assert_eq!(doc["states"]["pending"], 1);
    assert_eq!(doc["states"]["unknown"], 1);
    assert_eq!(doc["unknown_reasons"]["not_in_repository"], 1);

    // Session B's main run has a pending and a yield commit: its calls are
    // apart, not split.
    assert!(number(&doc["parts"]["mixed"]["calls"]) > 0);
    assert_the_parts_and_runs_add_up(&doc, "without a table");
    let report = document(&in_ledger(&ledger, true, &["report"]));
    assert_eq!(doc["totals"]["calls"], report["calls"]);
    assert_eq!(doc["totals"]["tokens"], report["totals"]["tokens"]);
    // The document of `outcomes` is version 2, and every session here has a
    // commit sighting, so no run is not observed.
    assert_eq!(doc["v"], 2);
    assert_eq!(doc["parts"]["not_observed"]["calls"], 0);
}

#[test]
fn with_rules_the_commits_of_each_state_are_counted_by_the_kind_of_their_run() {
    let (ledger, repo, definition) = built("kinds");
    document(&in_ledger(
        &ledger,
        true,
        &["label", "--session", SESSION_B, "fix"],
    ));
    let doc = document(&in_ledger(
        &ledger,
        true,
        &[
            "outcomes",
            "--definition",
            text_of(&definition),
            "--repository",
            text_of(&repo.dir),
            "--rules-template",
            "conventional",
        ],
    ));
    let kinds = &doc["kinds"];
    assert_eq!(kinds["rules"]["id"], "conventional");
    // Every run of session B is labelled fix, so its commits are counted under
    // fix; session A has no label, and its runs are unclassified.
    assert_eq!(kinds["by_kind"]["fix"]["yield"], 1);
    assert_eq!(kinds["by_kind"]["fix"]["pending"], 1);
    assert_eq!(kinds["by_kind"]["fix"]["unknown"], 1);
    assert_eq!(kinds["by_kind"]["unclassified"]["yield"], 1);
    assert_eq!(kinds["by_kind"]["unclassified"]["loss"], 1);
    // The counts of all kinds add up to the states.
    for state in ["yield", "loss", "pending", "unknown"] {
        let sum: u64 = kinds["by_kind"]
            .as_object()
            .expect("an object")
            .values()
            .map(|counts| number(&counts[state]))
            .sum();
        assert_eq!(sum, number(&doc["states"][state]), "{state}");
    }
    // The calls of each kind are split by the part of their run (REQ-26): the
    // kinds' figures of a part add up to that part, tokens included.
    let calls_by_kind = kinds["calls_by_kind"].as_object().expect("an object");
    assert!(calls_by_kind.contains_key("fix"), "{calls_by_kind:?}");
    assert!(
        calls_by_kind.contains_key("unclassified"),
        "{calls_by_kind:?}"
    );
    assert!(!calls_by_kind.contains_key("mixed"), "{calls_by_kind:?}");
    for part in PARTS {
        let of_kinds: Vec<Value> = calls_by_kind
            .values()
            .map(|parts| figures_of(&parts[part]))
            .collect();
        assert_adds_up(
            &figures_of(&doc["parts"][part]),
            &of_kinds,
            &format!("the kinds of {part}"),
        );
    }
    // Session A's main run made the commit on main, which is a yield, and
    // session A is unclassified.
    assert!(number(&calls_by_kind["unclassified"]["yield"]["calls"]) > 0);
    let without = document(&in_ledger(
        &ledger,
        true,
        &[
            "outcomes",
            "--definition",
            text_of(&definition),
            "--repository",
            text_of(&repo.dir),
        ],
    ));
    assert_eq!(without["kinds"], Value::Null);
}

#[test]
fn rules_read_from_a_file_judge_as_the_template_of_the_same_text_does() {
    let (ledger, repo, definition) = built("rules_file");
    document(&in_ledger(
        &ledger,
        true,
        &["label", "--session", SESSION_B, "fix"],
    ));
    let rules = fresh_dir("rules_file_text").join("rules.json");
    fs::write(&rules, tokenprobe::infra::classes::CONVENTIONAL).expect("written");
    let judge = |option: &str, value: &str| {
        document(&in_ledger(
            &ledger,
            true,
            &[
                "outcomes",
                "--definition",
                text_of(&definition),
                "--repository",
                text_of(&repo.dir),
                option,
                value,
            ],
        ))
    };
    let from_file = judge("--rules", text_of(&rules));
    let from_template = judge("--rules-template", "conventional");
    assert_eq!(from_file["kinds"], from_template["kinds"]);
    assert_eq!(from_file["kinds"]["rules"]["id"], "conventional");
    assert_eq!(from_file["damaged_files"]["count"], 0);
}

#[test]
fn a_damaged_file_is_counted_beside_the_figures_in_the_text_and_the_json() {
    let (ledger, repo, definition) = built("damaged");
    let arguments = [
        "outcomes",
        "--definition",
        text_of(&definition),
        "--repository",
        text_of(&repo.dir),
    ];
    let before = document(&in_ledger(&ledger, true, &arguments));
    assert_eq!(before["damaged_files"]["count"], 0);
    let mut pending = vec![ledger.join("facts")];
    let mut damaged = None;
    while let Some(current) = pending.pop() {
        for entry in fs::read_dir(&current).expect("a directory") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                pending.push(path);
            } else if damaged.is_none() {
                fs::write(&path, "{").expect("damaged");
                damaged = Some(path);
            }
        }
    }
    assert!(damaged.is_some());
    let after = document(&in_ledger(&ledger, true, &arguments));
    assert_eq!(after["damaged_files"]["count"], 1);
    let path = after["damaged_files"]["files"][0]["path"]
        .as_str()
        .expect("a path");
    assert!(path.starts_with("facts/"), "{path}");
    let text = in_ledger(&ledger, false, &arguments);
    assert_eq!(text.code, Some(0), "stderr: {}", text.stderr);
    assert!(
        text.stdout.lines().any(|line| line == "damaged files: 1"),
        "{}",
        text.stdout
    );
}

#[test]
fn under_a_price_table_the_cost_of_the_parts_and_runs_adds_up_to_the_report() {
    let (ledger, repo, definition) = built("priced");
    let prices = prices_fixture("example-2026-12.json");
    let doc = document(&in_ledger(
        &ledger,
        true,
        &[
            "outcomes",
            "--definition",
            text_of(&definition),
            "--repository",
            text_of(&repo.dir),
            "--prices",
            text_of(&prices),
        ],
    ));
    let mut whole = BTreeMap::new();
    amounts(&doc["totals"], "", &mut whole);
    assert!(
        whole.keys().any(|path| path.starts_with("/computed_cost")),
        "a cost is computed: {whole:?}"
    );
    assert_the_parts_and_runs_add_up(&doc, "under a table");
    let report = document(&in_ledger(
        &ledger,
        true,
        &["report", "--prices", text_of(&prices)],
    ));
    assert_eq!(doc["totals"]["calls"], report["calls"]);
    assert_eq!(doc["totals"]["tokens"], report["totals"]["tokens"]);
    assert_eq!(
        doc["totals"]["computed_cost"],
        report["totals"]["computed_cost"]
    );
    assert_eq!(doc["cost"], report["cost"]);
}

#[test]
fn without_repository_the_current_directory_is_the_repository() {
    let (ledger, repo, definition) = built("current_dir");
    let doc = document(&in_ledger_with(
        &ledger,
        true,
        &["outcomes", "--definition", text_of(&definition)],
        |command| {
            command.current_dir(&repo.dir);
        },
    ));
    assert_eq!(state_of(&doc, &repo.on_main), "yield");
    assert_eq!(state_of(&doc, &repo.dropped), "loss");
    assert_eq!(state_of(&doc, &repo.wip), "pending");
    assert_eq!(state_of(&doc, &"9".repeat(40)), "unknown");
    assert_eq!(doc["unknown_reasons"]["not_in_repository"], 1);
}

/// With `--github`, a `gh` that fails (a stub on the `PATH`, in front of the
/// directories that hold `git`) leaves each commit a `pull_request` row reads
/// `unknown`, with the reason, and the exit code 0.
#[cfg(unix)]
#[test]
fn with_github_a_gh_that_fails_leaves_the_commit_unknown_and_the_code_0() {
    use std::os::unix::fs::PermissionsExt;

    let (ledger, repo, _) = built("github_fails");
    let bin = ledger.parent().expect("the test's directory").join("bin");
    fs::create_dir_all(&bin).expect("made");
    let gh = bin.join("gh");
    fs::write(&gh, "#!/bin/sh\necho 'gh: a stub that fails' >&2\nexit 1\n").expect("written");
    fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).expect("made runnable");
    let inherited = std::env::var_os("PATH").unwrap_or_default();
    let path = std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&inherited)))
        .expect("a PATH");

    let run = |json: bool| {
        in_ledger_with(
            &ledger,
            json,
            &[
                "outcomes",
                "--template",
                "merged-pull-request",
                "--repository",
                text_of(&repo.dir),
                "--github",
                "example-owner/example-repo",
            ],
            |command| {
                command.env("PATH", &path);
            },
        )
    };
    let written = run(true);
    let doc = document(&written);
    assert_eq!(doc["github"], "example-owner/example-repo");
    assert!(
        number(&doc["unknown_reasons"]["evidence_unreadable"]) > 0,
        "{}",
        doc["unknown_reasons"]
    );
    assert_eq!(
        doc["unknown_reasons"]["adapter_off"].as_u64().unwrap_or(0),
        0
    );
    assert_eq!(doc["unknown_reasons"]["not_in_repository"], 1);

    // The basis is the row that could not be read, with the reason the adapter
    // gave for the stub, and the row says the same reason.
    let reason = "gh api ended with 1: gh: a stub that fails";
    assert_eq!(
        raw_of(&written.stdout, &repo.on_main, "basis"),
        format!(r#"{{"kind":"evidence_unreadable","row":1,"reason":"{reason}"}}"#)
    );
    assert_eq!(
        raw_of(&written.stdout, &repo.on_main, "rows"),
        format!(
            concat!(
                r#"[{{"row":0,"condition":{{"evidence":"reverted","ref":"refs/heads/main"}},"answer":"does_not_hold"}},"#,
                r#"{{"row":1,"condition":{{"evidence":"pull_request","state":"merged"}},"answer":"unreadable","reason":"{reason}"}}]"#,
            ),
            reason = reason
        )
    );
    let said = run(false);
    assert_eq!(said.code, Some(0), "stderr: {}", said.stderr);
    assert_eq!(
        lines_after(&said.stdout, &repo.on_main, 3),
        [
            format!("  decided by: evidence unreadable (row 1): {reason}"),
            "  row 0: reverted on refs/heads/main: does not hold".to_owned(),
            format!("  row 1: pull request merged: unreadable: {reason}"),
        ]
    );
    let said_lines: Vec<&str> = said.stdout.lines().collect();
    let unreadable = format!(
        "  evidence unreadable: {}",
        number(&doc["unknown_reasons"]["evidence_unreadable"])
    );
    assert!(said_lines.contains(&unreadable.as_str()), "{}", said.stdout);
    assert!(
        said_lines.contains(&"  not in repository: 1"),
        "{}",
        said.stdout
    );
}

#[test]
fn the_text_names_the_definition_the_time_and_each_commits_basis() {
    let (ledger, repo, definition) = built("text");
    let run = in_ledger(
        &ledger,
        false,
        &[
            "outcomes",
            "--definition",
            text_of(&definition),
            "--repository",
            text_of(&repo.dir),
        ],
    );
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    let lines: Vec<&str> = run.stdout.lines().collect();
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("definition: test-states version 1"))
    );
    assert!(lines.iter().any(|line| line.starts_with("judged at: ")));
    assert!(lines.contains(&"github: off (nothing sent)"));
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with(&format!("commit {}: yield", repo.on_main)))
    );
    assert!(
        lines.contains(
            &"  decided by: not in repository at 9999999999999999999999999999999999999999"
        )
    );

    // Each state is said by its name in the line of its commit, with what the
    // link rests on.
    let absent = "9".repeat(40);
    for (commit, state) in [
        (&repo.on_main, "yield"),
        (&repo.dropped, "loss"),
        (&repo.wip, "pending"),
        (&repo.also_main, "yield"),
        (&absent, "unknown"),
    ] {
        let prefix = format!("commit {commit}: {state}, linked to ");
        let line = lines
            .iter()
            .find(|line| line.starts_with(&prefix))
            .unwrap_or_else(|| panic!("{commit} is told as {state}: {lines:?}"));
        assert!(line.ends_with(" by a record"), "{line}");
    }

    // Each run says its part in words: the main run of session A is a yield,
    // its agent's a loss, the main run of session B a mix of a pending commit
    // and a yield, and its agent's an unknown.
    let mut parts: Vec<&str> = lines
        .iter()
        .filter(|line| line.starts_with("run: "))
        .map(|line| line.rsplit_once("): ").expect("a part").1)
        .collect();
    parts.sort_unstable();
    assert_eq!(parts, ["loss", "mixed", "unknown", "yield"]);
}

#[test]
fn the_basis_and_rows_of_each_commit_are_written_member_for_member_and_said_so() {
    let (ledger, repo, definition) = built("basis_and_rows");
    let arguments = [
        "outcomes",
        "--definition",
        text_of(&definition),
        "--repository",
        text_of(&repo.dir),
    ];
    let written = in_ledger(&ledger, true, &arguments);
    assert_eq!(written.code, Some(0), "stderr: {}", written.stderr);
    let out = written.stdout.as_str();
    let absent = "9".repeat(40);

    assert_eq!(
        raw_of(out, &repo.on_main, "basis"),
        r#"{"kind":"row","row":0}"#
    );
    assert_eq!(
        raw_of(out, &repo.on_main, "rows"),
        format!("[{MAIN_HOLDS}]")
    );
    assert_eq!(
        raw_of(out, &repo.dropped, "basis"),
        r#"{"kind":"row","row":1}"#
    );
    assert_eq!(
        raw_of(out, &repo.dropped, "rows"),
        format!("[{MAIN_DOES_NOT},{DROPPED_HOLDS}]")
    );
    assert_eq!(raw_of(out, &repo.wip, "basis"), r#"{"kind":"otherwise"}"#);
    assert_eq!(
        raw_of(out, &repo.wip, "rows"),
        format!("[{MAIN_DOES_NOT},{DROPPED_DOES_NOT}]")
    );
    assert_eq!(
        raw_of(out, &repo.also_main, "basis"),
        r#"{"kind":"row","row":0}"#
    );
    assert_eq!(
        raw_of(out, &repo.also_main, "rows"),
        format!("[{MAIN_HOLDS}]")
    );
    assert_eq!(
        raw_of(out, &absent, "basis"),
        format!(r#"{{"kind":"not_in_repository","at":"{absent}"}}"#)
    );
    assert_eq!(raw_of(out, &absent, "rows"), "[]");

    // The run of a commit that is a run of the ledger: its session, its place and
    // `calls: true`.
    assert_eq!(
        raw_of(out, &repo.on_main, "run"),
        format!(r#"{{"session":"{SESSION_A}","run":{{"kind":"main"}},"calls":true}}"#)
    );

    // The link, where following ended and the state, as written.
    assert_eq!(raw_of(out, &repo.on_main, "link"), r#""record""#);
    assert_eq!(raw_of(out, &repo.on_main, "followed"), r#""stands""#);
    for (commit, state) in [
        (&repo.on_main, r#""yield""#),
        (&repo.dropped, r#""loss""#),
        (&repo.wip, r#""pending""#),
        (&repo.also_main, r#""yield""#),
        (&absent, r#""unknown""#),
    ] {
        assert_eq!(raw_of(out, commit, "state"), state, "{commit}");
    }

    let said = in_ledger(&ledger, false, &arguments);
    assert_eq!(said.code, Some(0), "stderr: {}", said.stderr);
    let text = said.stdout.as_str();
    assert!(
        text.lines()
            .any(|line| line == "estimates: excluded (records only)"),
        "{text}"
    );
    assert_eq!(
        lines_after(text, &repo.on_main, 2),
        [
            "  decided by: row (row 0)",
            "  row 0: reachable from refs/heads/main: holds, on record",
        ]
    );
    assert_eq!(
        lines_after(text, &repo.dropped, 3),
        [
            "  decided by: row (row 1)",
            "  row 0: reachable from refs/heads/main: does not hold",
            "  row 1: reachable from refs/heads/dropped: holds, on record",
        ]
    );
    assert_eq!(
        lines_after(text, &repo.wip, 3),
        [
            "  decided by: otherwise",
            "  row 0: reachable from refs/heads/main: does not hold",
            "  row 1: reachable from refs/heads/dropped: does not hold",
        ]
    );
    assert_eq!(
        lines_after(text, &repo.also_main, 2),
        [
            "  decided by: row (row 0)",
            "  row 0: reachable from refs/heads/main: holds, on record",
        ]
    );
    assert_eq!(
        lines_after(text, &absent, 1),
        [format!("  decided by: not in repository at {absent}")]
    );
    assert!(
        text.lines().any(|line| line
            == format!(
                "commit {}: yield, linked to main (session {SESSION_A}) by a record",
                repo.on_main
            )),
        "{text}"
    );
}

#[test]
fn an_estimate_excluded_decides_unknown_and_its_row_held_on_an_estimate() {
    let fixture = reverted("estimate_excluded");
    let run = |definition: &Path, json: bool| {
        in_ledger(
            &fixture.ledger,
            json,
            &[
                "outcomes",
                "--definition",
                text_of(definition),
                "--repository",
                text_of(&fixture.repo),
            ],
        )
    };
    let row = r#"{"row":0,"condition":{"evidence":"reverted","ref":"refs/heads/main"},"answer":"holds","strength":"estimate"}"#;

    // Estimates excluded: the row holds on an estimate, which does not count.
    let written = run(&fixture.excluded, true);
    let doc = document(&written);
    assert_eq!(doc["estimates"], "excluded");
    assert_eq!(state_of(&doc, &fixture.commit), "unknown");
    assert_eq!(doc["unknown_reasons"]["estimate_excluded"], 1);
    assert_eq!(
        raw(&written.stdout, "unknown_reasons"),
        r#"{"estimate_excluded":1}"#
    );
    let out = written.stdout.as_str();
    assert_eq!(
        raw_of(out, &fixture.commit, "basis"),
        r#"{"kind":"estimate_excluded","row":0}"#
    );
    assert_eq!(raw_of(out, &fixture.commit, "rows"), format!("[{row}]"));
    let said = run(&fixture.excluded, false);
    assert_eq!(said.code, Some(0), "stderr: {}", said.stderr);
    assert!(
        said.stdout
            .lines()
            .any(|line| line == "estimates: excluded (records only)"),
        "{}",
        said.stdout
    );
    assert_eq!(
        lines_after(&said.stdout, &fixture.commit, 2),
        [
            "  decided by: estimate excluded (row 0)",
            "  row 0: reverted on refs/heads/main: holds, on estimate",
        ]
    );
    let said_lines: Vec<&str> = said.stdout.lines().collect();
    let header = said_lines
        .iter()
        .position(|line| *line == "unknown by reason:")
        .expect("the reasons are listed");
    assert_eq!(said_lines[header + 1], "  estimate excluded: 1");
    assert!(
        !said_lines[header + 2].starts_with("  "),
        "{}",
        said_lines[header + 2]
    );

    // Estimates counted: the same row holds, and the commit is a loss. The
    // strength of the row that held is not written in the basis.
    let written = run(&fixture.counted, true);
    let doc = document(&written);
    assert_eq!(doc["estimates"], "counted");
    assert_eq!(state_of(&doc, &fixture.commit), "loss");
    assert_eq!(raw(&written.stdout, "unknown_reasons"), "{}");
    let out = written.stdout.as_str();
    assert_eq!(
        raw_of(out, &fixture.commit, "basis"),
        r#"{"kind":"row","row":0}"#
    );
    assert_eq!(raw_of(out, &fixture.commit, "rows"), format!("[{row}]"));
    let said = run(&fixture.counted, false);
    assert_eq!(said.code, Some(0), "stderr: {}", said.stderr);
    assert!(
        said.stdout.lines().any(|line| line == "estimates: counted"),
        "{}",
        said.stdout
    );
    assert!(
        said.stdout
            .lines()
            .any(|line| line == "unknown by reason: none"),
        "{}",
        said.stdout
    );
    assert_eq!(
        lines_after(&said.stdout, &fixture.commit, 2),
        [
            "  decided by: row (row 0)",
            "  row 0: reverted on refs/heads/main: holds, on estimate",
        ]
    );
}

#[test]
fn with_rules_the_text_shows_the_figures_of_each_kind_by_the_state_of_its_runs() {
    let (ledger, repo, definition) = built("kinds_text");
    document(&in_ledger(
        &ledger,
        true,
        &["label", "--session", SESSION_B, "fix"],
    ));
    let run = in_ledger(
        &ledger,
        false,
        &[
            "outcomes",
            "--definition",
            text_of(&definition),
            "--repository",
            text_of(&repo.dir),
            "--rules-template",
            "conventional",
        ],
    );
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    let lines: Vec<&str> = run.stdout.lines().collect();
    assert!(lines.contains(&"commits by the kind of their run:"));
    let start = lines
        .iter()
        .position(|line| *line == "calls by kind and by the state of their run:")
        .unwrap_or_else(|| panic!("the kinds section is written: {}", run.stdout));
    let section = &lines[start..];
    for kind in ["fix", "unclassified"] {
        let at = section
            .iter()
            .position(|line| *line == format!("  kind {kind}:"))
            .unwrap_or_else(|| panic!("kind {kind} is written: {}", run.stdout));
        assert_eq!(section[at + 1], "    runs whose commits are a yield:");
        assert!(
            section[at + 2].starts_with("      calls: "),
            "{}",
            section[at + 2]
        );
    }
    assert!(section.contains(&"    runs with no linked commit (not attributed):"));
}

#[test]
fn each_template_is_read_and_judged() {
    let (ledger, repo, _) = built("templates");
    for name in TEMPLATE_NAMES {
        let doc = document(&in_ledger(
            &ledger,
            true,
            &[
                "outcomes",
                "--template",
                name,
                "--repository",
                text_of(&repo.dir),
            ],
        ));
        assert_eq!(doc["definition"]["id"], name);
        assert_eq!(
            number(&doc["states"]["yield"])
                + number(&doc["states"]["loss"])
                + number(&doc["states"]["pending"])
                + number(&doc["states"]["unknown"]),
            5
        );
    }
    let default = document(&in_ledger(
        &ledger,
        true,
        &[
            "outcomes",
            "--template",
            "default-branch",
            "--repository",
            text_of(&repo.dir),
        ],
    ));
    assert_eq!(state_of(&default, &repo.on_main), "yield");
    assert_eq!(state_of(&default, &repo.dropped), "pending");
    let tag = document(&in_ledger(
        &ledger,
        true,
        &[
            "outcomes",
            "--template",
            "tag",
            "--repository",
            text_of(&repo.dir),
        ],
    ));
    assert_eq!(state_of(&tag, &repo.also_main), "yield");
    assert_eq!(state_of(&tag, &repo.wip), "pending");
}

#[test]
fn without_github_a_pull_request_row_is_unknown_and_nothing_is_sent() {
    let (ledger, repo, _) = built("github_off");
    let arguments = [
        "outcomes",
        "--template",
        "merged-pull-request",
        "--repository",
        text_of(&repo.dir),
    ];
    let written = in_ledger(&ledger, true, &arguments);
    let doc = document(&written);
    assert_eq!(doc["github"], Value::Null);
    assert_eq!(doc["unknown_reasons"]["adapter_off"], 4);
    assert_eq!(doc["unknown_reasons"]["not_in_repository"], 1);
    assert_eq!(doc["states"]["unknown"], 5);
    assert_eq!(
        raw(&written.stdout, "unknown_reasons"),
        r#"{"not_in_repository":1,"adapter_off":4}"#
    );

    // The basis is the row whose adapter is off, and the rows are the one
    // before it, which does not hold, and that one, which is off.
    assert_eq!(
        raw_of(&written.stdout, &repo.on_main, "basis"),
        r#"{"kind":"adapter_off","row":1}"#
    );
    assert_eq!(
        raw_of(&written.stdout, &repo.on_main, "rows"),
        concat!(
            r#"[{"row":0,"condition":{"evidence":"reverted","ref":"refs/heads/main"},"answer":"does_not_hold"},"#,
            r#"{"row":1,"condition":{"evidence":"pull_request","state":"merged"},"answer":"off"}]"#,
        )
    );
    let said = in_ledger(&ledger, false, &arguments);
    assert_eq!(said.code, Some(0), "stderr: {}", said.stderr);
    assert_eq!(
        lines_after(&said.stdout, &repo.on_main, 3),
        [
            "  decided by: adapter off (row 1)",
            "  row 0: reverted on refs/heads/main: does not hold",
            "  row 1: pull request merged: off",
        ]
    );
    let said_lines: Vec<&str> = said.stdout.lines().collect();
    let header = said_lines
        .iter()
        .position(|line| *line == "unknown by reason:")
        .expect("the reasons are listed");
    assert_eq!(
        said_lines[header + 1..header + 3],
        ["  not in repository: 1", "  adapter off: 4"]
    );
}

#[test]
fn a_template_is_printed_without_a_ledger() {
    for (name, text) in [
        ("merged-pull-request", MERGED_PULL_REQUEST),
        ("default-branch", DEFAULT_BRANCH),
        ("tag", TAG),
    ] {
        let dir = fresh_dir(&format!("print_{name}"));
        let run = in_ledger(
            &dir.join("absent"),
            false,
            &["outcomes", "--template", name, "--print"],
        );
        assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
        assert_eq!(run.stdout, text);
        assert!(!dir.join("absent").exists());
    }
}

#[test]
fn what_the_user_wrote_is_refused_before_the_ledger_is_looked_for() {
    let dir = fresh_dir("refused");
    let absent = dir.join("absent");
    let wrong = dir.join("wrong.json");
    fs::write(&wrong, DEFAULT_BRANCH.replace("\"excluded\"", "\"maybe\"")).expect("written");
    let missing = dir.join("missing.json");
    let table = dir.join("prices.json");
    fs::write(&table, "this is not a price table").expect("written");
    let rules = dir.join("rules.json");
    fs::write(
        &rules,
        r#"{"v": 1, "id": "b", "version": "1", "date": "2026-12-13", "kinds": ["a"], "kind_rules": [{"when": {}, "kind": "a"}], "share_rules": []}"#,
    )
    .expect("written");

    let cases: [(&[&str], &str); 5] = [
        (&["outcomes", "--definition", text_of(&wrong)], "estimates"),
        (
            &["outcomes", "--definition", text_of(&missing)],
            "missing.json",
        ),
        (
            &["outcomes", "--template", "tag", "--github", "not-a-name"],
            "--github",
        ),
        (
            &["outcomes", "--template", "tag", "--prices", text_of(&table)],
            "price table",
        ),
        (
            &["outcomes", "--template", "tag", "--rules", text_of(&rules)],
            "names no member",
        ),
    ];
    for (arguments, about) in cases {
        let line = failure(&in_ledger(&absent, false, arguments)).to_owned();
        // The error is about what was written, not that this is not a ledger,
        // and no ledger is made.
        assert!(line.contains(about), "{arguments:?}: {line}");
        assert!(!line.contains("not a ledger"), "{arguments:?}: {line}");
        assert!(!absent.exists(), "{arguments:?}");
    }
}

#[test]
fn the_definition_and_the_template_are_one_choice_the_parser_enforces() {
    let dir = fresh_dir("choice");
    let wrong = dir.join("wrong.json");
    let cases: [&[&str]; 2] = [
        &["outcomes"],
        &[
            "outcomes",
            "--definition",
            text_of(&wrong),
            "--template",
            "tag",
        ],
    ];
    for arguments in cases {
        let run = in_ledger(&dir.join("absent"), false, arguments);
        assert_eq!(run.code, Some(2), "{arguments:?}: {}", run.stderr);
        assert_eq!(run.stdout, "");
        assert!(run.stderr.contains("--definition"), "{}", run.stderr);
        assert!(run.stderr.contains("--template"), "{}", run.stderr);
    }
    assert!(!dir.join("absent").exists());
}

#[test]
fn a_directory_that_is_not_a_ledger_is_refused_and_nothing_is_made_in_it() {
    let dir = fresh_dir("not_a_ledger");
    let absent = dir.join("absent");
    let empty = dir.join("empty");
    fs::create_dir(&empty).expect("a directory");
    for path in [&absent, &empty] {
        let line = failure(&in_ledger(path, false, &["outcomes", "--template", "tag"])).to_owned();
        assert!(
            line.contains(&format!("{} is not a ledger", text_of(path))),
            "{line}"
        );
    }
    assert!(!absent.exists());
    assert_eq!(fs::read_dir(&empty).expect("a directory").count(), 0);
}

// ---- where following stopped ----------------------------------------------------------

/// A call of `run` that added to journal 1 an entry by which `new` took the place
/// of `replaced`, and printed the short hash of `new` when `named`: a record when
/// named, an estimate when not.
fn amended_by(run: &SeenRun, id: &str, replaced: &str, new: &str, named: bool) -> SightingContent {
    let hash = hash_of(new);
    let printed = if named {
        let short = ShortHash::try_from(&new[..7]).expect("7 hex digits");
        vec![Printed::Answered(
            HashLookup::new(short, vec![Candidate::Commit(hash.clone())]).expect("a prefix"),
        )]
    } else {
        vec![]
    };
    let place = JournalPlace::new(std::num::NonZeroU64::new(3).expect("1 or more"));
    let journal = JournalId::from_sha256(&[1; 32]);
    let newest = JournalEntry::new(hash_of(&"0".repeat(40)), EntryKind::Other { old: None });
    let mark = JournalMark::Kept(Position::new(place, newest.clone()));
    let marks = HeadMarks::new(NonEmpty::with_head((journal, mark), vec![])).expect("one journal");
    let now = JournalsNow::new(vec![]).expect("none listed");
    let entry = JournalEntry::new(
        hash,
        EntryKind::Amend {
            replaced: hash_of(replaced),
        },
    );
    let spans = marks.since(&now, |_| Tail::Entries(vec![newest.clone(), entry.clone()]));
    SightingContent::new(
        run.clone(),
        SightedCall::Identified {
            id: ToolCallId::try_from(id).expect("valid"),
            end: CallEnd::Succeeded(printed),
            span: CallSpan::Journals(spans),
        },
    )
}

/// The commit 40 times `digit`.
fn forty(digit: char) -> String {
    digit.to_string().repeat(40)
}

/// A ledger and a repository, with these commits made and amended by session A's
/// main run, every call its own, none of them in the repository:
///
/// | commits | what the calls say | following from the first |
/// |---------|--------------------|--------------------------|
/// | 1, 2, 3 | 1 was made, and both 2 and 3 amended it, as records | a fork at 1 |
/// | 4, 5 | 4 was made as a record, and 5 amended it, added and not named: an estimate | not counted at 4 |
/// | a, b | b amended a in one call, and a amended b in another, as records | returns, from a and from b |
///
/// Commits 2 and 3 stand, and 5 is no link under records only.
fn stopped(name: &str) -> (PathBuf, Repo) {
    let dir = fresh_dir(name);
    let ledger = imported(&dir);
    let repo = repository(&dir);
    let run = run_of(SESSION_A, None);
    keep(
        &ledger,
        vec![
            made_by(&run, "t1", &forty('1')),
            amended_by(&run, "t2", &forty('1'), &forty('2'), true),
            amended_by(&run, "t3", &forty('1'), &forty('3'), true),
            made_by(&run, "t4", &forty('4')),
            amended_by(&run, "t5", &forty('4'), &forty('5'), false),
            amended_by(&run, "t6", &forty('a'), &forty('b'), true),
            amended_by(&run, "t7", &forty('b'), &forty('a'), true),
        ],
    );
    (ledger, repo)
}

#[test]
fn a_commit_whose_following_stopped_is_unknown_with_where_and_why() {
    let (ledger, repo) = stopped("stopped");
    let arguments = [
        "outcomes",
        "--template",
        "default-branch",
        "--repository",
        text_of(&repo.dir),
    ];
    let stopped = [
        ('1', "forked"),
        ('4', "uncounted"),
        ('a', "returns"),
        ('b', "returns"),
    ];

    // The bytes: each stopped commit writes the same word as its `followed`, as
    // `basis.stopped` and, counted, as a member of `unknown_reasons`.
    let run = in_ledger(&ledger, true, &arguments);
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    let document: BTreeMap<String, Box<RawValue>> =
        serde_json::from_str(&run.stdout).expect("a document of members");
    assert_eq!(
        document["unknown_reasons"].get(),
        r#"{"forked":1,"uncounted":1,"returns":2,"not_in_repository":2}"#
    );
    let commits: Vec<Box<RawValue>> =
        serde_json::from_str(document["commits"].get()).expect("a list of commits");
    for (digit, word) in stopped {
        let at = forty(digit);
        let prefix = format!(r#"{{"commit":"{at}","#);
        let item = commits
            .iter()
            .map(|item| item.get())
            .find(|item| item.starts_with(&prefix))
            .unwrap_or_else(|| panic!("{at} is listed"));
        let rest = format!(
            r#""link":"record","followed":"{word}","now":null,"state":"unknown","basis":{{"kind":"not_followed","at":"{at}","stopped":"{word}"}},"rows":[],"work":null,"counted":null}}"#
        );
        assert!(item.ends_with(&rest), "{item}");
    }

    // The text: the block of reasons, and the line that says what decided each.
    let run = in_ledger(&ledger, false, &arguments);
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    let lines: Vec<&str> = run.stdout.lines().collect();
    let header = lines
        .iter()
        .position(|line| *line == "unknown by reason:")
        .expect("the reasons are listed");
    assert_eq!(
        lines[header + 1..header + 5],
        [
            "  forked: 1",
            "  uncounted: 1",
            "  returns: 2",
            "  not in repository: 2"
        ]
    );
    for (digit, word) in stopped {
        let at = forty(digit);
        let prefix = format!("commit {at}: unknown, ");
        let line = lines
            .iter()
            .position(|line| line.starts_with(&prefix))
            .unwrap_or_else(|| panic!("{at} is told: {lines:?}"));
        assert_eq!(
            lines[line + 1],
            format!("  decided by: not followed ({word}) at {at}")
        );
    }

    // The commits 2 and 3 stand and the repository does not have them: their
    // following ended where it began, `stands`, and the link is a record.
    let written = in_ledger(&ledger, true, &arguments);
    assert_eq!(written.code, Some(0), "stderr: {}", written.stderr);
    let document: BTreeMap<String, Box<RawValue>> =
        serde_json::from_str(&written.stdout).expect("a document of members");
    let commits: Vec<Box<RawValue>> =
        serde_json::from_str(document["commits"].get()).expect("a list of commits");
    for digit in ['2', '3'] {
        let at = forty(digit);
        let prefix = format!(r#"{{"commit":"{at}","#);
        let item = commits
            .iter()
            .map(|item| item.get())
            .find(|item| item.starts_with(&prefix))
            .unwrap_or_else(|| panic!("{at} is listed"));
        // The repository does not have the commit, so no commit stands now: `now`
        // is `null`.
        let rest = format!(
            r#""link":"record","followed":"stands","now":null,"state":"unknown","basis":{{"kind":"not_in_repository","at":"{at}"}},"rows":[],"work":null,"counted":null}}"#
        );
        assert!(item.ends_with(&rest), "{item}");
    }

    // The line of each of the six unknown commits says by what the link rests.
    for at in [
        forty('1'),
        forty('2'),
        forty('3'),
        forty('4'),
        forty('a'),
        forty('b'),
    ] {
        let prefix = format!("commit {at}: unknown, linked to ");
        let line = lines
            .iter()
            .find(|line| line.starts_with(&prefix))
            .unwrap_or_else(|| panic!("{at} is told: {lines:?}"));
        assert!(line.ends_with(" by a record"), "{line}");
    }
}

// ---- what no commit sighting observed -------------------------------------------------

/// `outcomes` under the template `default-branch`, over `repo`, with these further
/// arguments, as one JSON document.
fn judged(ledger: &Path, repo: &Repo, further: &[&str]) -> Value {
    let mut arguments = vec![
        "outcomes",
        "--template",
        "default-branch",
        "--repository",
        text_of(&repo.dir),
    ];
    arguments.extend_from_slice(further);
    document(&in_ledger(ledger, true, &arguments))
}

/// The part of the run of `session` (the main run, or the agent `agent`) in a
/// document of `outcomes`.
fn part_of<'a>(doc: &'a Value, session: &str, agent: Option<&str>) -> &'a str {
    doc["runs"]
        .as_array()
        .expect("a list")
        .iter()
        .find(|run| {
            run["session"] == session
                && match agent {
                    None => run["run"]["kind"] == "main",
                    Some(id) => run["run"]["id"] == id,
                }
        })
        .unwrap_or_else(|| panic!("the run of {session} {agent:?} is listed"))["part"]
        .as_str()
        .expect("a part")
}

/// A ledger and a repository where only session A's main run made a commit: the
/// hook was seen in session A, and never in session B.
fn seen_in_a_only(name: &str) -> (PathBuf, Repo) {
    let dir = fresh_dir(name);
    let ledger = imported(&dir);
    let repo = repository(&dir);
    keep(
        &ledger,
        vec![made_by(&run_of(SESSION_A, None), "t1", &repo.on_main)],
    );
    (ledger, repo)
}

#[test]
fn a_ledger_with_no_commit_sighting_has_every_run_not_observed_and_none_with_no_link() {
    let dir = fresh_dir("no_sighting");
    let ledger = imported(&dir);
    let repo = repository(&dir);
    let doc = judged(&ledger, &repo, &["--rules-template", "conventional"]);
    assert_eq!(doc["v"], 2);
    let whole = number(&doc["totals"]["calls"]);
    assert!(whole > 0);
    // Whether a run made a commit was not observed: it is not counted as a run
    // that made none, and the zero of `no_link` is a count that was made.
    assert_eq!(number(&doc["parts"]["not_observed"]["calls"]), whole);
    assert_eq!(doc["parts"]["no_link"]["calls"], 0);
    for run in doc["runs"].as_array().expect("a list") {
        assert_eq!(run["part"], "not_observed", "{run}");
    }
    assert_the_parts_and_runs_add_up(&doc, "no sighting");
    // The calls of each kind are in that part, too: the part is a part of the
    // kinds' figures like any other.
    let calls_by_kind = doc["kinds"]["calls_by_kind"]
        .as_object()
        .expect("an object");
    let in_not_observed: u64 = calls_by_kind
        .values()
        .map(|parts| number(&parts["not_observed"]["calls"]))
        .sum();
    assert_eq!(in_not_observed, whole);
    let report = document(&in_ledger(&ledger, true, &["report"]));
    assert_eq!(doc["totals"]["tokens"], report["totals"]["tokens"]);
}

#[test]
fn a_run_with_no_link_is_not_observed_when_no_sighting_of_its_session_exists_whatever_the_range() {
    let (ledger, repo) = seen_in_a_only("seen_in_a");
    let all = judged(&ledger, &repo, &[]);
    assert_eq!(part_of(&all, SESSION_A, None), "yield");
    // The hook was seen in session A: its agent made no commit.
    assert_eq!(part_of(&all, SESSION_A, Some(AGENT_A)), "no_link");
    // It was not seen in session B: whether its runs made one is not observed.
    assert_eq!(part_of(&all, SESSION_B, None), "not_observed");
    assert_eq!(part_of(&all, SESSION_B, Some(AGENT_B)), "not_observed");
    assert!(number(&all["parts"]["no_link"]["calls"]) > 0);
    assert!(number(&all["parts"]["not_observed"]["calls"]) > 0);
    assert_the_parts_and_runs_add_up(&all, "a sighting in session A only");

    // A session looked at alone is told by the sightings of the whole ledger.
    let only_b = judged(&ledger, &repo, &["--session", SESSION_B]);
    assert_eq!(part_of(&only_b, SESSION_B, None), "not_observed");
    assert_eq!(part_of(&only_b, SESSION_B, Some(AGENT_B)), "not_observed");
    assert_eq!(only_b["parts"]["no_link"]["calls"], 0);
    let only_a = judged(&ledger, &repo, &["--session", SESSION_A]);
    assert_eq!(part_of(&only_a, SESSION_A, Some(AGENT_A)), "no_link");
    assert_eq!(only_a["parts"]["not_observed"]["calls"], 0);
}

#[test]
fn the_text_says_why_a_part_is_not_observed_only_when_a_run_is_in_it() {
    let (ledger, repo) = seen_in_a_only("not_observed_text");
    let said =
        "not observed: no commit sighting of the session; tokenprobe setup --print shows the hook";
    let heading = "runs not observed (no commit sighting of their session):";
    let arguments = [
        "outcomes",
        "--template",
        "default-branch",
        "--repository",
        text_of(&repo.dir),
    ];
    let run = in_ledger(&ledger, false, &arguments);
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    let lines: Vec<&str> = run.stdout.lines().collect();
    assert!(lines.contains(&heading), "{}", run.stdout);
    assert!(lines.contains(&said), "{}", run.stdout);
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("run: ") && line.ends_with(": not observed")),
        "{}",
        run.stdout
    );

    // Where every session has a sighting, the part is written with none, and
    // nothing is said of why.
    let (ledger, repo, _) = built("not_observed_text_seen");
    let run = in_ledger(
        &ledger,
        false,
        &[
            "outcomes",
            "--template",
            "default-branch",
            "--repository",
            text_of(&repo.dir),
        ],
    );
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    let lines: Vec<&str> = run.stdout.lines().collect();
    assert!(lines.contains(&heading), "{}", run.stdout);
    assert!(!lines.contains(&said), "{}", run.stdout);
}

// ---- the calls as they were sorted ----------------------------------------------------

/// `outcomes --sorted` under the template `default-branch` and the rules template
/// `conventional`, over `repo`, with these further arguments.
fn sorted_run(ledger: &Path, repo: &Repo, further: &[&str]) -> Run {
    let mut arguments = vec![
        "outcomes",
        "--template",
        "default-branch",
        "--repository",
        text_of(&repo.dir),
        "--rules-template",
        "conventional",
        "--sorted",
    ];
    arguments.extend_from_slice(further);
    in_ledger(ledger, false, &arguments)
}

/// The header, the lines of the calls and the end of a document of sorted entries.
fn sorted_lines(run: &Run) -> (Value, Vec<Value>, Value) {
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    let mut lines: Vec<Value> = run
        .stdout
        .lines()
        .map(|line| serde_json::from_str(line).expect("a line is one JSON value"))
        .collect();
    assert!(lines.len() >= 2, "{}", run.stdout);
    let end = lines.pop().expect("an end line");
    let entries = lines.split_off(1);
    (lines.pop().expect("a header"), entries, end)
}

#[test]
fn the_members_of_a_line_are_written_in_this_order() {
    let (ledger, repo) = seen_in_a_only("sorted_order");
    document(&in_ledger(
        &ledger,
        true,
        &["label", "--session", SESSION_A, "fix"],
    ));
    let run = sorted_run(&ledger, &repo, &[]);
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    assert_eq!(run.stderr, "");
    let mut entries = 0;
    for line in run.stdout.lines() {
        let value: Value = serde_json::from_str(line).expect("a line is one JSON value");
        if value["kind"] == "sorted_entry" {
            entries += 1;
            members::assert_members_are(line, &members::outcomes_members());
        }
    }
    assert!(entries > 0, "{}", run.stdout);
}

#[test]
fn each_call_says_the_part_of_its_run_and_the_parts_are_those_of_the_summary() {
    let (ledger, repo) = seen_in_a_only("sorted_parts");
    document(&in_ledger(
        &ledger,
        true,
        &["label", "--session", SESSION_A, "fix"],
    ));
    let run = sorted_run(&ledger, &repo, &[]);
    assert_eq!(run.stderr, "");
    let (header, entries, end) = sorted_lines(&run);
    let summary = judged(&ledger, &repo, &["--rules-template", "conventional"]);

    assert_eq!(header["kind"], "header");
    assert_eq!(header["v"], 2);
    assert_eq!(header["format"], "tokenprobe.sorted_entries");
    assert_eq!(header["rules"]["id"], "conventional");
    // The definition the parts were judged under, and when.
    assert_eq!(header["definition"]["id"], summary["definition"]["id"]);
    assert_eq!(
        header["definition"]["sha256"],
        summary["definition"]["sha256"]
    );
    assert_eq!(header["definition"]["estimates"], summary["estimates"]);
    assert_eq!(header["definition"]["github"], Value::Null);
    assert!(
        header["definition"]["judged_at"]
            .as_str()
            .is_some_and(|time| time.ends_with('Z'))
    );
    assert_eq!(end["kind"], "end");
    assert_eq!(end["entries"], entries.len());
    assert_eq!(
        number(&summary["totals"]["calls"]),
        entries.len() as u64,
        "the calls of the summary"
    );

    // The part of a run is the one of the summary: a run that made a commit,
    // one the hook was seen with that made none, and runs the hook was not seen
    // with.
    let part_of_line = |session: &str, agent: Option<&str>| -> BTreeSet<String> {
        entries
            .iter()
            .filter(|entry| {
                entry["session"] == session
                    && match agent {
                        None => entry["run"]["kind"] == "main",
                        Some(id) => entry["run"]["id"] == id,
                    }
            })
            .map(|entry| {
                entry["outcome"]["part"]
                    .as_str()
                    .expect("a part")
                    .to_owned()
            })
            .collect()
    };
    assert_eq!(part_of_line(SESSION_A, None), set(&["yield"]));
    assert_eq!(part_of_line(SESSION_A, Some(AGENT_A)), set(&["no_link"]));
    assert_eq!(part_of_line(SESSION_B, None), set(&["not_observed"]));
    assert_eq!(
        part_of_line(SESSION_B, Some(AGENT_B)),
        set(&["not_observed"])
    );
    for entry in &entries {
        assert_eq!(
            entry["outcome"]["part"],
            *part_of_run(&summary, entry),
            "{entry}"
        );
        assert_eq!(entry["kind"], "sorted_entry");
    }

    // The calls of each part, and of each kind in each part, are the summary's.
    for part in PARTS {
        let in_lines = entries
            .iter()
            .filter(|entry| entry["outcome"]["part"] == part)
            .count() as u64;
        assert_eq!(in_lines, number(&summary["parts"][part]["calls"]), "{part}");
        // The tokens of the lines of a part are the tokens of that part.
        assert_eq!(
            tokens_of_lines(&entries, None, part),
            tokens_in(&summary["parts"][part]["tokens"]),
            "tokens of {part}"
        );
    }
    let calls_by_kind = summary["kinds"]["calls_by_kind"]
        .as_object()
        .expect("an object");
    for (kind, parts) in calls_by_kind {
        for part in PARTS {
            let counted = entries
                .iter()
                .filter(|entry| {
                    entry["class"]["kind"] == kind.as_str() && entry["outcome"]["part"] == part
                })
                .count() as u64;
            assert_eq!(counted, number(&parts[part]["calls"]), "{kind} {part}");
            assert_eq!(
                tokens_of_lines(&entries, Some(kind.as_str()), part),
                tokens_in(&parts[part]["tokens"]),
                "tokens of {kind} {part}"
            );
        }
    }

    // A session looked at alone is told by the sightings of the whole ledger.
    let (header, only_b, end) =
        sorted_lines(&sorted_run(&ledger, &repo, &["--session", SESSION_B]));
    assert_eq!(header["session"], SESSION_B);
    assert_eq!(end["entries"], only_b.len());
    assert!(!only_b.is_empty());
    for entry in &only_b {
        assert_eq!(entry["session"], SESSION_B);
        assert_eq!(entry["outcome"]["part"], "not_observed", "{entry}");
    }
}

/// The tokens of the lines in `part` of the outcome of their run (and of `kind`,
/// when one is given): the `total` of each line that has tokens, the lines
/// without left out as the summary leaves them out.
fn tokens_of_lines(entries: &[Value], kind: Option<&str>, part: &str) -> u64 {
    entries
        .iter()
        .filter(|entry| entry["outcome"]["part"] == part)
        .filter(|entry| kind.is_none_or(|kind| entry["class"]["kind"] == kind))
        .filter_map(|entry| entry["tokens"]["value"]["total"].as_u64())
        .sum()
}

/// The `total` of the tokens of a scope of a summary (`tokens` of the scope):
/// the summary writes a `null` value when no call of the scope was counted, and
/// an empty sum is 0 here.
fn tokens_in(tokens: &Value) -> u64 {
    tokens["value"]["total"].as_u64().unwrap_or(0)
}

/// The part the summary gives the run of `entry`.
fn part_of_run<'a>(summary: &'a Value, entry: &Value) -> &'a Value {
    &summary["runs"]
        .as_array()
        .expect("runs")
        .iter()
        .find(|run| run["session"] == entry["session"] && run["run"] == entry["run"])
        .unwrap_or_else(|| panic!("the run of {entry} is listed"))["part"]
}

/// What the user said in the transcripts of the test that checks no text of the
/// work is written: a sentence of its own (the fixtures say `placeholder`).
const PROMPT: &str = "Reorder the Quarterly-Ledger rows by tenant before the audit";

/// Copies the fixture directory `from` to `to`, with the text of every user line
/// of a transcript (`placeholder` in the fixture) replaced by [`PROMPT`]. Returns
/// how many lines were rewritten.
fn copy_with_prompt(from: &Path, to: &Path) -> usize {
    fs::create_dir_all(to).expect("the directory is created");
    let said = r#""content":"placeholder""#;
    let mut rewritten = 0;
    for item in fs::read_dir(from).expect("a directory") {
        let path = item.expect("an entry").path();
        let target = to.join(path.file_name().expect("a name"));
        if path.is_dir() {
            rewritten += copy_with_prompt(&path, &target);
        } else if path
            .extension()
            .is_some_and(|extension| extension == "jsonl")
        {
            let text = fs::read_to_string(&path).expect("a transcript");
            rewritten += text.matches(said).count();
            let replaced = text.replace(said, &format!(r#""content":"{PROMPT}""#));
            fs::write(&target, replaced).expect("written");
        } else {
            fs::copy(&path, &target).expect("copied");
        }
    }
    rewritten
}

fn set(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn the_lines_of_outcomes_name_no_path_and_are_the_same_with_json() {
    // A ledger of transcripts in which the user said a sentence of its own, so
    // that a check that it is not written has something to find if it is.
    let dir = fresh_dir("sorted_private");
    let input = dir.join("input");
    assert!(
        copy_with_prompt(&fixture("two_sessions"), &input) > 0,
        "the fixture has a user line"
    );
    let ledger = dir.join("ledger");
    document(&in_ledger(&ledger, true, &["import", text_of(&input)]));
    let repo = repository(&dir);
    keep(
        &ledger,
        vec![made_by(&run_of(SESSION_A, None), "t1", &repo.on_main)],
    );
    let transcript = input.join(format!("{SESSION_A}.jsonl"));
    assert!(
        fs::read_to_string(&transcript)
            .expect("the transcript")
            .contains(PROMPT)
    );
    let plain = sorted_run(&ledger, &repo, &[]);
    assert_eq!(plain.code, Some(0), "stderr: {}", plain.stderr);
    assert!(!plain.stdout.is_empty());
    for secret in [
        text_of(&dir),
        text_of(&ledger),
        text_of(&repo.dir),
        PROMPT,
        "Quarterly-Ledger",
    ] {
        assert!(!plain.stdout.contains(secret), "{secret} is written");
        assert!(!plain.stderr.contains(secret), "{secret} is told");
    }
    let mut arguments = vec![
        "outcomes",
        "--template",
        "default-branch",
        "--repository",
        text_of(&repo.dir),
        "--rules-template",
        "conventional",
        "--sorted",
    ];
    let with_json = in_ledger(&ledger, true, &arguments);
    assert_eq!(with_json.code, Some(0), "stderr: {}", with_json.stderr);
    // Only the time it was judged at, which is the time of the run, may differ.
    let strip = |text: &str| -> Vec<Value> {
        text.lines()
            .map(|line| {
                let mut value: Value = serde_json::from_str(line).expect("JSON");
                if let Some(definition) = value.get_mut("definition").and_then(Value::as_object_mut)
                {
                    definition.remove("judged_at");
                }
                value
            })
            .collect()
    };
    assert_eq!(strip(&plain.stdout), strip(&with_json.stdout));

    // The rules are needed: the parts alone are not a document of sorted calls.
    arguments.retain(|argument| *argument != "--rules-template" && *argument != "conventional");
    failure(&in_ledger(&ledger, false, &arguments));
}

// ---- the commits of the run of each call ---------------------------------------------

/// The name of a run in a document: its session, its kind and its agent id.
fn run_name(session: &Value, run: &Value) -> String {
    format!(
        "{} {} {}",
        session.as_str().expect("a session"),
        run["kind"].as_str().expect("a kind"),
        run["id"].as_str().unwrap_or("")
    )
}

/// The commits `links` names for each run that has calls in the ledger: the
/// `commit` of each link, under the run the link names.
fn commits_of_runs(links: &Value) -> BTreeMap<String, BTreeSet<String>> {
    let mut found: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for link in links["links"].as_array().expect("links") {
        let run = &link["run"];
        if run["in_ledger"] != true {
            continue;
        }
        found
            .entry(run_name(&run["session"], run))
            .or_default()
            .insert(link["commit"].as_str().expect("a commit").to_owned());
    }
    found
}

/// The commits on the lines of `outcomes --sorted` are the ones `links` names
/// for the same runs, for the same ledger and `--session` (the definition counts
/// no estimate, as `links` without `--estimates` does): a run `links` shows with
/// a link has them on every line, and any other run says it has none as its
/// part does. Returns the lines.
fn assert_the_lines_name_what_links_names(
    ledger: &Path,
    repo: &Repo,
    session: Option<&str>,
) -> Vec<Value> {
    let further: Vec<&str> = session.map_or_else(Vec::new, |session| vec!["--session", session]);
    let (_, entries, _) = sorted_lines(&sorted_run(ledger, repo, &further));
    assert!(!entries.is_empty());
    let mut arguments = vec!["links"];
    arguments.extend_from_slice(&further);
    let links = document(&in_ledger(ledger, true, &arguments));
    let commits = commits_of_runs(&links);
    let parts_by_run: BTreeMap<String, String> = links["runs"]
        .as_array()
        .expect("runs")
        .iter()
        .map(|run| {
            (
                run_name(&run["session"], &run["run"]),
                run["part"].as_str().expect("a part").to_owned(),
            )
        })
        .collect();
    let mut on_lines: BTreeMap<String, Value> = BTreeMap::new();
    for entry in &entries {
        let name = run_name(&entry["session"], &entry["run"]);
        let found = &entry["outcome"]["links"];
        let part = entry["outcome"]["part"].as_str().expect("a part");
        // Every line of a run carries the same links.
        let first = on_lines
            .entry(name.clone())
            .or_insert_with(|| found.clone());
        assert_eq!(&*first, found, "{name}");
        match parts_by_run.get(&name).map(String::as_str) {
            Some(linked @ "linked") => {
                assert_eq!(found["kind"], linked, "{name}");
                assert!(!["no_link", "not_observed"].contains(&part), "{name}");
                let named: Vec<&str> = found["commits"]
                    .as_array()
                    .expect("commits")
                    .iter()
                    .map(|commit| commit.as_str().expect("a commit"))
                    .collect();
                assert!(!named.is_empty(), "{name}");
                // In the order of the hashes, each once, as `links` lists them.
                let mut ordered = named.clone();
                ordered.sort_unstable();
                ordered.dedup();
                assert_eq!(named, ordered, "{name}");
                let named: BTreeSet<String> = named.into_iter().map(str::to_owned).collect();
                assert_eq!(Some(&named), commits.get(&name), "{name}");
            }
            Some(kind @ ("no_link" | "not_observed")) => {
                // No `commits` and no empty list, and the part says the same.
                assert_eq!(found, &json!({ "kind": kind }), "{name}");
                assert_eq!(part, kind, "{name}");
                assert!(!commits.contains_key(&name), "{name}");
            }
            other => panic!("{name} is a run of `links` with the part {other:?}"),
        }
    }
    assert_eq!(
        on_lines.keys().collect::<BTreeSet<_>>(),
        parts_by_run.keys().collect::<BTreeSet<_>>()
    );
    entries
}

/// The `links` member on the lines of the run of `session` (the main run, or the
/// agent `agent`): the one value every line of that run has.
fn links_of_lines(entries: &[Value], session: &str, agent: Option<&str>) -> Value {
    let found: Vec<&Value> = entries
        .iter()
        .filter(|entry| {
            entry["session"] == session
                && match agent {
                    None => entry["run"]["kind"] == "main",
                    Some(id) => entry["run"]["id"] == id,
                }
        })
        .map(|entry| &entry["outcome"]["links"])
        .collect();
    let first = found.first().expect("the run has a line");
    assert!(found.iter().all(|links| links == first), "{found:?}");
    (*first).clone()
}

#[test]
fn each_call_names_the_commits_its_run_is_linked_to_as_links_does() {
    let (ledger, repo, _) = built("sorted_links");
    for session in [None, Some(SESSION_A), Some(SESSION_B)] {
        assert_the_lines_name_what_links_names(&ledger, &repo, session);
    }
    let entries = assert_the_lines_name_what_links_names(&ledger, &repo, None);
    assert_eq!(
        links_of_lines(&entries, SESSION_A, None),
        json!({ "kind": "linked", "commits": [repo.on_main] })
    );
    assert_eq!(
        links_of_lines(&entries, SESSION_A, Some(AGENT_A)),
        json!({ "kind": "linked", "commits": [repo.dropped] })
    );
    // A run linked to two commits has both on each of its lines, in the order
    // of the hashes, and the tokens of a call are not split between them.
    let mut both = [repo.wip.clone(), repo.also_main.clone()];
    both.sort();
    assert_eq!(
        links_of_lines(&entries, SESSION_B, None),
        json!({ "kind": "linked", "commits": both })
    );
    // A commit the repository does not have is still a link the run has.
    let absent = "9".repeat(40);
    assert_eq!(
        links_of_lines(&entries, SESSION_B, Some(AGENT_B)),
        json!({ "kind": "linked", "commits": [absent] })
    );
    let summary = judged(&ledger, &repo, &["--rules-template", "conventional"]);
    let run_of_b = summary["runs"]
        .as_array()
        .expect("runs")
        .iter()
        .find(|run| run["session"] == SESSION_B && run["run"]["kind"] == "main")
        .expect("the main run of B is listed");
    assert_eq!(run_of_b["part"], "mixed");
    let b_tokens = tokens_in(&run_of_b["tokens"]);
    assert!(b_tokens > 0);
    // The lines of each of its commits are the calls of the run, whole: the
    // spending of a commit is the spending of the runs linked to it.
    for commit in &both {
        let on_lines: u64 = entries
            .iter()
            .filter(|entry| {
                entry["outcome"]["links"]["commits"]
                    .as_array()
                    .is_some_and(|named| named.iter().any(|named| named == commit))
            })
            .filter_map(|entry| entry["tokens"]["value"]["total"].as_u64())
            .sum();
        assert_eq!(on_lines, b_tokens, "{commit}");
    }
    let on_main: u64 = entries
        .iter()
        .filter(|entry| entry["outcome"]["links"]["commits"] == json!([repo.on_main]))
        .filter_map(|entry| entry["tokens"]["value"]["total"].as_u64())
        .sum();
    let run_of_a = summary["runs"]
        .as_array()
        .expect("runs")
        .iter()
        .find(|run| run["session"] == SESSION_A && run["run"]["kind"] == "main")
        .expect("the main run of A is listed");
    assert_eq!(on_main, tokens_in(&run_of_a["tokens"]));
}

#[test]
fn a_run_with_no_link_and_a_run_not_observed_say_so_and_name_no_commit() {
    // Session A's main run made a commit, its agent made none, and the hook
    // was never seen in session B.
    let (ledger, repo) = seen_in_a_only("sorted_links_none");
    for session in [None, Some(SESSION_A), Some(SESSION_B)] {
        assert_the_lines_name_what_links_names(&ledger, &repo, session);
    }
    let entries = assert_the_lines_name_what_links_names(&ledger, &repo, None);
    assert_eq!(
        links_of_lines(&entries, SESSION_A, None),
        json!({ "kind": "linked", "commits": [repo.on_main] })
    );
    assert_eq!(
        links_of_lines(&entries, SESSION_A, Some(AGENT_A)),
        json!({ "kind": "no_link" })
    );
    assert_eq!(
        links_of_lines(&entries, SESSION_B, None),
        json!({ "kind": "not_observed" })
    );
    assert_eq!(
        links_of_lines(&entries, SESSION_B, Some(AGENT_B)),
        json!({ "kind": "not_observed" })
    );

    // In a ledger with no sighting every line is not observed.
    let dir = fresh_dir("sorted_links_no_sighting");
    let ledger = imported(&dir);
    let repo = repository(&dir);
    let entries = assert_the_lines_name_what_links_names(&ledger, &repo, None);
    for entry in &entries {
        assert_eq!(
            entry["outcome"],
            json!({ "part": "not_observed", "links": { "kind": "not_observed" } }),
            "{entry}"
        );
    }
}

#[test]
fn links_and_outcomes_write_whether_estimates_count_in_the_same_words() {
    // One ledger and one definition for each switch, with `--estimates` given
    // exactly when the definition counts estimates (ADR-99).
    let fixture = reverted("links_estimates");
    for (definition, flag, words) in [
        (&fixture.excluded, None, "excluded"),
        (&fixture.counted, Some("--estimates"), "counted"),
    ] {
        let outcomes = document(&in_ledger(
            &fixture.ledger,
            true,
            &[
                "outcomes",
                "--definition",
                text_of(definition),
                "--repository",
                text_of(&fixture.repo),
            ],
        ));
        let mut arguments = vec!["links"];
        arguments.extend(flag);
        let links = document(&in_ledger(&fixture.ledger, true, &arguments));
        assert_eq!(links["estimates"], outcomes["estimates"], "{words}");
        assert_eq!(links["estimates"], words);
    }
}

// ---- the places of a run by its link, in the words of each document -----------------

/// The word `"part":"…"` of the text of a run of `runs`, written after the run
/// and before its figures.
fn raw_part_of_run(run: &str) -> &str {
    assert!(run.starts_with(r#"{"session":""#), "{run}");
    let (_, after) = run
        .split_once(r#"},"part":""#)
        .unwrap_or_else(|| panic!("a run has a part after its run: {run}"));
    let (word, rest) = after.split_once('"').expect("a word ends");
    assert!(rest.starts_with(r#","calls":"#), "{run}");
    word
}

/// `outcomes --rules-template conventional`, as the text the program wrote.
fn judged_text(ledger: &Path, repo: &Repo) -> String {
    let run = in_ledger(
        ledger,
        true,
        &[
            "outcomes",
            "--template",
            "default-branch",
            "--repository",
            text_of(&repo.dir),
            "--rules-template",
            "conventional",
        ],
    );
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    run.stdout
}

#[test]
fn the_parts_of_outcomes_are_written_in_this_order_and_these_words() {
    let (ledger, repo) = seen_in_a_only("parts_raw");
    let stdout = judged_text(&ledger, &repo);
    let doc: Value = serde_json::from_str(&stdout).expect("one JSON document");
    let top: BTreeMap<String, Box<RawValue>> =
        serde_json::from_str(&stdout).expect("a document of members");
    // The seven parts, in the order written, and no other.
    members::assert_members_are(top["parts"].get(), &PARTS);
    // The calls of each kind are in the same parts in the same order.
    let kinds: BTreeMap<String, Box<RawValue>> =
        serde_json::from_str(top["kinds"].get()).expect("members");
    let by_kind: BTreeMap<String, Box<RawValue>> =
        serde_json::from_str(kinds["calls_by_kind"].get()).expect("one member of each kind");
    assert!(!by_kind.is_empty());
    for (kind, parts) in &by_kind {
        members::assert_members_are(parts.get(), &PARTS);
        assert!(!kind.is_empty());
    }
    // The part of each run is written as one of them, after the run and before
    // its figures: a run with a link, a run the hook was seen with that made
    // none, and runs the hook was never seen with.
    let runs: Vec<Box<RawValue>> = serde_json::from_str(top["runs"].get()).expect("a list");
    let written: Vec<&str> = runs.iter().map(|run| raw_part_of_run(run.get())).collect();
    assert_eq!(
        written,
        ["yield", "no_link", "not_observed", "not_observed"]
    );
    assert_eq!(part_of(&doc, SESSION_A, None), "yield");
    assert_eq!(part_of(&doc, SESSION_A, Some(AGENT_A)), "no_link");
    assert_eq!(part_of(&doc, SESSION_B, None), "not_observed");
    assert_eq!(part_of(&doc, SESSION_B, Some(AGENT_B)), "not_observed");

    // The text says each run's part with the `_` of its name read as a space,
    // in the same order.
    let said = in_ledger(
        &ledger,
        false,
        &[
            "outcomes",
            "--template",
            "default-branch",
            "--repository",
            text_of(&repo.dir),
            "--rules-template",
            "conventional",
        ],
    );
    assert_eq!(said.code, Some(0), "stderr: {}", said.stderr);
    let said_parts: Vec<&str> = said
        .stdout
        .lines()
        .filter(|line| line.starts_with("run: "))
        .map(|line| line.rsplit_once("): ").expect("a part").1)
        .collect();
    assert_eq!(
        said_parts,
        ["yield", "no link", "not observed", "not observed"]
    );
}

/// The entries of `text`, an object whose every member is an object that
/// opens with the member `yield`, are exactly `names`, each written at the
/// place its name stands in `names`.
fn assert_entries_are(text: &str, names: &[&str]) {
    members::assert_members_are(text, names);
    let mut from = 0;
    for name in names {
        let key = format!("\"{name}\":{{\"yield\":");
        let at = text[from..]
            .find(&key)
            .unwrap_or_else(|| panic!("{name} is not an entry after byte {from} in {text}"));
        from += at + key.len();
    }
}

#[test]
fn the_places_of_the_axis_of_kinds_are_written_in_this_order_and_these_words() {
    let (ledger, repo) = seen_in_a_only("kinds_places_raw");
    let stdout = judged_text(&ledger, &repo);
    let top: BTreeMap<String, Box<RawValue>> =
        serde_json::from_str(&stdout).expect("a document of members");
    let kinds: BTreeMap<String, Box<RawValue>> =
        serde_json::from_str(top["kinds"].get()).expect("members");
    // The kinds of the template in the order its `kinds` lists them.
    let listed = [
        "feat", "fix", "refactor", "docs", "test", "chore", "research", "planning",
    ];
    // The commits of each state: the kinds, what no row covers, what no event
    // observed, a run of several kinds, and a commit whose run has no call in
    // range.
    let commits: Vec<&str> = listed
        .into_iter()
        .chain(["unclassified", "not_observed", "mixed", "no_calls"])
        .collect();
    assert_entries_are(kinds["by_kind"].get(), &commits);
    // The calls: the kinds, what no row covers and what no event observed.
    let calls: Vec<&str> = listed
        .into_iter()
        .chain(["unclassified", "not_observed"])
        .collect();
    assert_entries_are(kinds["calls_by_kind"].get(), &calls);
}

#[test]
fn the_outcome_of_a_line_is_written_with_these_bytes_in_each_place() {
    let (ledger, repo) = seen_in_a_only("outcome_raw");
    let run = sorted_run(&ledger, &repo, &[]);
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    let linked = format!(
        r#""outcome":{{"part":"yield","links":{{"kind":"linked","commits":["{}"]}}}}"#,
        repo.on_main
    );
    let no_link = r#""outcome":{"part":"no_link","links":{"kind":"no_link"}}"#;
    let not_observed = r#""outcome":{"part":"not_observed","links":{"kind":"not_observed"}}"#;
    let mut seen_by_text: BTreeSet<&str> = BTreeSet::new();
    for line in run.stdout.lines() {
        let value: Value = serde_json::from_str(line).expect("a line is one JSON value");
        if value["kind"] != "sorted_entry" {
            continue;
        }
        let expected: &str = match (value["session"].as_str(), value["run"]["kind"].as_str()) {
            (Some(SESSION_A), Some("main")) => &linked,
            (Some(SESSION_A), Some("agent")) => no_link,
            (Some(SESSION_B), _) => not_observed,
            other => panic!("a run of the ledger is not {other:?}"),
        };
        assert!(line.contains(expected), "{expected} is not in {line}");
        seen_by_text.insert(expected);
    }
    assert_eq!(seen_by_text.len(), 3);
}

/// The three places a run is in by its link, each with the one word every
/// document writes it with: `links`, the lines of `outcomes` and the summary.
const PLACES: [&str; 3] = ["linked", "no_link", "not_observed"];

/// Whether the part `part` of `outcomes` is in the place `place`: any state or
/// `mixed` is a run with a link, since `outcomes` has no part named `linked`.
fn part_is_in_place(part: &str, place: &str) -> bool {
    if place == "linked" {
        part != "no_link" && part != "not_observed"
    } else {
        part == place
    }
}

#[test]
fn links_outcomes_and_the_sorted_entries_name_the_same_runs_in_each_place_under_one_switch() {
    let (ledger, repo) = seen_in_a_only("same_runs");
    let run_names = |list: &[Value], word: &dyn Fn(&Value) -> bool| -> BTreeSet<String> {
        list.iter()
            .filter(|found| word(found))
            .map(|found| run_name(&found["session"], &found["run"]))
            .collect()
    };
    for session in [None, Some(SESSION_A), Some(SESSION_B)] {
        let further: Vec<&str> =
            session.map_or_else(Vec::new, |session| vec!["--session", session]);
        let mut arguments = vec!["links"];
        arguments.extend_from_slice(&further);
        let links = document(&in_ledger(&ledger, true, &arguments));
        let of_links = links["runs"].as_array().expect("runs").clone();
        let summary = judged(&ledger, &repo, &further);
        let of_outcomes = summary["runs"].as_array().expect("runs").clone();
        let (_, entries, _) = sorted_lines(&sorted_run(&ledger, &repo, &further));
        let all = run_names(&of_links, &|_| true);
        assert!(!all.is_empty(), "{session:?}");
        let mut covered = BTreeSet::new();
        for place in PLACES {
            let named_by_links = run_names(&of_links, &|found| found["part"] == place);
            let named_by_outcomes = run_names(&of_outcomes, &|found| {
                part_is_in_place(found["part"].as_str().expect("a part"), place)
            });
            let named_by_kind = run_names(&entries, &|found| {
                found["outcome"]["links"]["kind"] == place
            });
            let named_by_part = run_names(&entries, &|found| {
                part_is_in_place(found["outcome"]["part"].as_str().expect("a part"), place)
            });
            let what = format!("{session:?}: {place} of `links` and of `outcomes`");
            assert_eq!(named_by_links, named_by_outcomes, "{what}");
            assert_eq!(
                named_by_links, named_by_kind,
                "{what}: the kind of the links"
            );
            assert_eq!(
                named_by_links, named_by_part,
                "{what}: the part of the line"
            );
            if session.is_none() {
                assert!(!named_by_links.is_empty(), "{what}");
            }
            covered.extend(named_by_links);
        }
        // Every run is in one of the three places.
        assert_eq!(covered, all, "{session:?}");
    }
}

#[test]
fn the_header_says_how_the_commits_of_a_run_add_up() {
    let (ledger, repo) = seen_in_a_only("sorted_links_header");
    let (header, _, _) = sorted_lines(&sorted_run(&ledger, &repo, &[]));
    assert_eq!(header["v"], 2);
    let said = header["conventions"]["links"].as_str().expect("a sentence");
    assert!(said.contains("links[].commit"), "{said}");
    assert!(said.contains("once for each"), "{said}");
}

// ---- a document that writes a time says its form --------------------------------------

/// What a command printed: the one object of a document, or the lines of a
/// stream. In both the statement of the form is in the first value, as
/// `conventions.time`: among the members of the object, or in the header.
struct Walked {
    name: &'static str,
    values: Vec<Value>,
}

impl Walked {
    fn statement(&self) -> &Value {
        &self.values[0]["conventions"]["time"]
    }

    fn moments(&self) -> usize {
        self.values.iter().map(moments).sum()
    }
}

/// How many strings of `value`, at any depth, are a moment: a text that
/// `parse_time` reads and `time_text` writes back as it is. A date, a hash or an
/// id is not.
fn moments(value: &Value) -> usize {
    match value {
        Value::String(text) => {
            usize::from(parse_time(text).is_ok_and(|moment| time_text(moment) == *text))
        }
        Value::Array(items) => items.iter().map(moments).sum(),
        Value::Object(members) => members.values().map(moments).sum(),
        _ => 0,
    }
}

/// The document of a run that ends with one of `codes`.
fn printed_one(name: &'static str, run: &Run, codes: &[i32]) -> Walked {
    assert!(
        run.code.is_some_and(|code| codes.contains(&code)),
        "{name}: code {:?}, stderr: {}",
        run.code,
        run.stderr
    );
    let value = serde_json::from_str(&run.stdout).expect("standard output is one JSON document");
    Walked {
        name,
        values: vec![value],
    }
}

/// The document `name` of those walked.
fn walked_one<'a>(walked: &'a [Walked], name: &str) -> &'a Walked {
    walked
        .iter()
        .find(|document| document.name == name)
        .expect("walked")
}

/// The lines of a stream of a run that succeeded.
fn printed_lines(name: &'static str, run: &Run) -> Walked {
    assert_eq!(run.code, Some(0), "{name}: stderr: {}", run.stderr);
    let values = run
        .stdout
        .lines()
        .map(|line| serde_json::from_str(line).expect("a line is one JSON value"))
        .collect();
    Walked { name, values }
}

/// The names of the commands the program lists under `Commands:` of its help.
fn commands_of_the_program() -> Vec<String> {
    let output = Command::new(env!("CARGO_BIN_EXE_tokenprobe"))
        .arg("--help")
        .output()
        .expect("the program runs");
    assert!(output.status.success());
    let help = String::from_utf8(output.stdout).expect("the help is text");
    help.lines()
        .skip_while(|line| *line != "Commands:")
        .skip(1)
        .take_while(|line| !line.is_empty())
        .filter(|line| line.starts_with("  ") && !line.starts_with("   "))
        .map(|line| line.split_whitespace().next().expect("a name").to_owned())
        .collect()
}

#[test]
fn every_json_document_that_writes_a_time_states_its_form_as_the_export_does() {
    let (ledger, repo, definition) = built("times_stated");
    let definition = text_of(&definition);
    let repository = text_of(&repo.dir);

    // The sentence is the program's, read from the header of the export, and is
    // not written again here.
    let exported = in_ledger(&ledger, false, &["export", "--format", "json"]);
    let export = printed_lines("export", &exported);
    let sentence = export.statement().clone();
    assert!(
        sentence.as_str().is_some_and(|text| !text.is_empty()),
        "{sentence}"
    );

    let label_run = in_ledger(&ledger, true, &["label", "--session", SESSION_B, "fix"]);
    let outcomes_run = in_ledger(
        &ledger,
        true,
        &[
            "outcomes",
            "--definition",
            definition,
            "--repository",
            repository,
            "--rules-template",
            "conventional",
        ],
    );
    let measure_run = in_ledger(
        &ledger,
        true,
        &[
            "measure",
            "--definition",
            definition,
            "--repository",
            repository,
        ],
    );
    let by_prompt_run = in_ledger(&ledger, true, &["report", "--by", "prompt"]);
    let fixture_again = fixture("two_sessions");
    let mut walked = vec![
        printed_one(
            "import",
            &in_ledger(&ledger, true, &["import", text_of(&fixture_again)]),
            &[0],
        ),
        printed_one("report", &in_ledger(&ledger, true, &["report"]), &[0]),
        printed_one("report --by prompt", &by_prompt_run, &[0]),
        printed_one(
            "reconcile",
            &in_ledger(&ledger, true, &["reconcile"]),
            &[0, 1],
        ),
        printed_one("label", &label_run, &[0]),
        printed_one(
            "work start",
            &in_ledger(
                &ledger,
                true,
                &["work", "start", "issue-12", "--session", SESSION_B],
            ),
            &[0],
        ),
        printed_one(
            "work status",
            &in_ledger(&ledger, true, &["work", "status", "--session", SESSION_B]),
            &[0],
        ),
        printed_one(
            "report --by work",
            &in_ledger(&ledger, true, &["report", "--by", "work"]),
            &[0],
        ),
        printed_one(
            "classes",
            &in_ledger(&ledger, true, &["classes", "--template", "conventional"]),
            &[0],
        ),
        printed_one("outcomes", &outcomes_run, &[0]),
        printed_one("measure", &measure_run, &[0, 1]),
        export,
        printed_lines(
            "classes --sorted",
            &in_ledger(
                &ledger,
                false,
                &["classes", "--template", "conventional", "--sorted"],
            ),
        ),
        printed_lines("outcomes --sorted", &sorted_run(&ledger, &repo, &[])),
        printed_one(
            "setup",
            &in_ledger(&ledger, true, &["setup", "--print"]),
            &[0],
        ),
    ];
    // After the others: a correction changes what `outcomes` and `links` count.
    walked.push(printed_one(
        "correct",
        &in_ledger(
            &ledger,
            true,
            &[
                "correct",
                "not-made",
                repo.on_main.as_str(),
                "--session",
                SESSION_A,
            ],
        ),
        &[0],
    ));
    walked.push(printed_one(
        "links",
        &in_ledger(&ledger, true, &["links"]),
        &[0],
    ));

    // The rule: a document that writes a moment states the form with the
    // export's sentence. (A document with no moment may state it as well.)
    for document in &walked {
        if document.moments() > 0 {
            assert_eq!(
                document.statement(),
                &sentence,
                "{} writes a time and does not state its form",
                document.name
            );
        }
    }

    // Not vacuous: these write moments, which also shows that no time changed
    // its form.
    for name in [
        "label",
        "measure",
        "outcomes",
        "export",
        "report --by prompt",
        "work start",
    ] {
        assert!(
            walked_one(&walked, name).moments() > 0,
            "{name} writes no moment"
        );
    }

    // The versions were not raised for the member.
    assert_eq!(walked_one(&walked, "label").values[0]["v"], 1);
    assert_eq!(walked_one(&walked, "measure").values[0]["v"], 1);
    assert_eq!(walked_one(&walked, "outcomes").values[0]["v"], 2);
    assert_eq!(walked_one(&walked, "report --by prompt").values[0]["v"], 1);
    // `report` without the option states nothing of the form: it writes no moment.
    assert!(
        walked_one(&walked, "report").values[0]
            .get("conventions")
            .is_none()
    );

    // Where the member stands, in the text. The members searched for are found
    // by their first `"name":` after the one before, so each must not occur
    // nested before its top-level place: the members before them hold only
    // `v`, `path` and `from` (the ledger), `id`, `version`, `date` and `sha256`
    // (the definition), a time, a word, a name or `null`, and the sentence has
    // no `"name":` in it.
    members::assert_members_in_order(&label_run.stdout, &["kept", "conventions", "label"]);
    members::assert_members_in_order(&measure_run.stdout, &["github", "conventions", "bounds"]);
    members::assert_members_in_order(&outcomes_run.stdout, &["github", "conventions", "states"]);
    members::assert_members_in_order(&by_prompt_run.stdout, &["runs", "prompts", "conventions"]);

    // No command is missed: each is walked above, or has its reason here.
    let not_walked = [
        ("hook", "prints nothing on standard output"),
        (
            "listen",
            "its two documents hold an endpoint and counts, and it needs a port \
             and a signal; tests/listen.rs covers it",
        ),
        ("help", "clap's own"),
        (
            "mcp",
            "it answers JSON-RPC on standard input and writes no document of its own; \
             tests/mcp.rs covers it",
        ),
    ];
    // The command of a document is the first word of its name
    // (`classes --sorted` is `classes`), so the walked commands are not written
    // out a second time.
    let walked_commands: BTreeSet<&str> = walked
        .iter()
        .map(|document| {
            document
                .name
                .split_whitespace()
                .next()
                .expect("a document has a name")
        })
        .collect();
    for (name, _) in &not_walked {
        assert!(
            !walked_commands.contains(name),
            "{name} is walked and also listed as not walked"
        );
    }
    let commands = commands_of_the_program();
    assert!(commands.len() >= walked_commands.len(), "{commands:?}");
    for command in &commands {
        assert!(
            walked_commands.contains(command.as_str())
                || not_walked.iter().any(|(name, _)| name == command),
            "the command {command} is neither walked nor listed with a reason"
        );
    }
}
