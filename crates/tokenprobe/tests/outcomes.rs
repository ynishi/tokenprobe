//! `tokenprobe outcomes`, run as a program over a ledger and a repository the
//! test builds: the session records of the core's synthetic fixtures imported
//! with the command itself, a repository made with the real `git` in a
//! temporary directory, and the commit sightings a hook keeps, naming that
//! repository's commits, written by the core from the test (#67, #68).
#![cfg(feature = "cli")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicI64, Ordering};

use serde_json::Value;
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
use tokenprobe::infra::definition::{DEFAULT_BRANCH, MERGED_PULL_REQUEST, TAG, TEMPLATE_NAMES};
use tokenprobe::infra::fact_store::files::FileLedger;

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

fn document(run: &Run) -> Value {
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    assert_eq!(run.stderr, "");
    serde_json::from_str(&run.stdout).expect("standard output is one JSON document")
}

fn failure(run: &Run) -> &str {
    assert_eq!(run.code, Some(2), "stdout: {} stderr: {}", run.stdout, run.stderr);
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
    String::from_utf8(output.stdout).expect("UTF-8").trim().to_owned()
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
    let printed =
        Printed::Answered(HashLookup::new(short, vec![Candidate::Commit(hash.clone())]).expect("a prefix"));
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
            .put_sighting(&CommitSighting::new(Timestamp::from_unix_nanos(at), content), &adapter)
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
    let parts = &doc["parts"];
    let part_calls = |name: &str| number(&parts[name]["calls"]);
    assert!(part_calls("mixed") > 0);
    let sum: u64 = ["yield", "loss", "pending", "unknown", "mixed", "no_link"]
        .into_iter()
        .map(part_calls)
        .sum();
    assert_eq!(sum, number(&doc["totals"]["calls"]));
    let report = document(&in_ledger(&ledger, true, &["report"]));
    assert_eq!(doc["totals"]["calls"], report["calls"]);
    assert_eq!(doc["totals"]["tokens"], report["tokens"]);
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
    assert!(lines.iter().any(|line| line.starts_with("definition: test-states version 1")));
    assert!(lines.iter().any(|line| line.starts_with("judged at: ")));
    assert!(lines.contains(&"github: off (nothing sent)"));
    assert!(lines.iter().any(|line| line.starts_with(&format!("commit {}: yield", repo.on_main))));
    assert!(lines.contains(&"  decided by: not in repository at 9999999999999999999999999999999999999999"));
}

#[test]
fn each_template_is_read_and_judged() {
    let (ledger, repo, _) = built("templates");
    for name in TEMPLATE_NAMES {
        let doc = document(&in_ledger(
            &ledger,
            true,
            &["outcomes", "--template", name, "--repository", text_of(&repo.dir)],
        ));
        assert_eq!(doc["definition"]["id"], name);
        assert_eq!(number(&doc["states"]["yield"]) + number(&doc["states"]["loss"]) + number(&doc["states"]["pending"]) + number(&doc["states"]["unknown"]), 5);
    }
    let default = document(&in_ledger(
        &ledger,
        true,
        &["outcomes", "--template", "default-branch", "--repository", text_of(&repo.dir)],
    ));
    assert_eq!(state_of(&default, &repo.on_main), "yield");
    assert_eq!(state_of(&default, &repo.dropped), "pending");
    let tag = document(&in_ledger(
        &ledger,
        true,
        &["outcomes", "--template", "tag", "--repository", text_of(&repo.dir)],
    ));
    assert_eq!(state_of(&tag, &repo.also_main), "yield");
    assert_eq!(state_of(&tag, &repo.wip), "pending");
}

#[test]
fn without_github_a_pull_request_row_is_unknown_and_nothing_is_sent() {
    let (ledger, repo, _) = built("github_off");
    let doc = document(&in_ledger(
        &ledger,
        true,
        &["outcomes", "--template", "merged-pull-request", "--repository", text_of(&repo.dir)],
    ));
    assert_eq!(doc["github"], Value::Null);
    assert_eq!(doc["unknown_reasons"]["adapter_off"], 4);
    assert_eq!(doc["unknown_reasons"]["not_in_repository"], 1);
    assert_eq!(doc["states"]["unknown"], 5);
}

#[test]
fn a_template_is_printed_without_a_ledger() {
    for (name, text) in [
        ("merged-pull-request", MERGED_PULL_REQUEST),
        ("default-branch", DEFAULT_BRANCH),
        ("tag", TAG),
    ] {
        let dir = fresh_dir(&format!("print_{name}"));
        let run = in_ledger(&dir.join("absent"), false, &["outcomes", "--template", name, "--print"]);
        assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
        assert_eq!(run.stdout, text);
        assert!(!dir.join("absent").exists());
    }
}

#[test]
fn a_definition_that_is_wrong_or_missing_is_refused_before_the_ledger_is_read() {
    let dir = fresh_dir("refused");
    let ledger = imported(&dir);
    let wrong = dir.join("wrong.json");
    fs::write(&wrong, DEFAULT_BRANCH.replace("\"excluded\"", "\"maybe\"")).expect("written");
    let line = failure(&in_ledger(&ledger, false, &["outcomes", "--definition", text_of(&wrong)]))
        .to_owned();
    assert!(line.contains("estimates"), "{line}");
    let line = failure(&in_ledger(&ledger, false, &["outcomes"])).to_owned();
    assert!(line.contains("--definition"), "{line}");
    let line = failure(&in_ledger(
        &ledger,
        false,
        &["outcomes", "--template", "tag", "--github", "not-a-name"],
    ))
    .to_owned();
    assert!(line.contains("--github"), "{line}");
}
