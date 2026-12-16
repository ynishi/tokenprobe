//! `tokenprobe outcomes`, run as a program over a ledger and a repository the
//! test builds: the session records of the core's synthetic fixtures imported
//! with the command itself, a repository made with the real `git` in a
//! temporary directory, and the commit sightings a hook keeps, naming that
//! repository's commits, written by the core from the test (#67, #68).
#![cfg(feature = "cli")]

use std::collections::BTreeMap;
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

const PARTS: [&str; 6] = ["yield", "loss", "pending", "unknown", "mixed", "no_link"];

/// The six parts add up to `totals`, and the runs of each part to that part.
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

    let doc = document(&in_ledger_with(
        &ledger,
        true,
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
    ));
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
    let doc = document(&in_ledger(
        &ledger,
        true,
        &[
            "outcomes",
            "--template",
            "merged-pull-request",
            "--repository",
            text_of(&repo.dir),
        ],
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
