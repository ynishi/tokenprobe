//! `work` and `report --by work`, run as the program: a piece of work is named
//! with a mark, the hook stamps each prompt with the work open when it is
//! submitted, and the calls of the prompt are bundled into that work (REQ-40;
//! ADR-106).
//!
//! The ledgers are made from the fixture `two_prompts`: seven calls of one
//! session, of which the events of three carry no prompt id. The hook of a
//! prompt submitted asks git for the worktree of its directory, so every test
//! here needs git and passes without checking anything where it is missing, as
//! the tests of the hook do.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

const SESSION: &str = "c7000000-0000-4000-8000-000000000000";
const FIRST_PROMPT: &str = "c7000000-0000-4000-8000-0000000000b1";
const SECOND_PROMPT: &str = "c7000000-0000-4000-8000-0000000000b2";

/// Whether git can be run.
fn git_is_there() -> bool {
    Command::new("git")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// An empty directory for the test `name`.
fn fresh_dir(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("work")
        .join(name);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory is removed");
    }
    fs::create_dir_all(&dir).expect("the directory is created");
    fs::canonicalize(&dir).expect("the directory has a path")
}

/// What a run of the program left.
struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

/// One test's directory: the ledger, and a directory to run in.
struct Case {
    root: PathBuf,
    ledger: PathBuf,
}

impl Case {
    /// A ledger of the fixture `two_prompts` (its records imported and its
    /// events received), or none where git is missing.
    fn new(name: &str) -> Option<Self> {
        if !git_is_there() {
            return None;
        }
        let root = fresh_dir(name);
        let ledger = root.join("ledger");
        let case = Self { root, ledger };
        let fixture = Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../tokenprobe-core/tests/fixtures/claude_code/two_prompts"
        ));
        let run = case.run(
            &["import", fixture.to_str().expect("a text path")],
            &[],
            b"",
        );
        assert_eq!(run.code, Some(0), "{}", run.stderr);
        let events = fs::read(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../tokenprobe-core/tests/fixtures/claude_code_events/two_prompts_events.json"
        ))
        .expect("the fixture is read");
        tokenprobe::infra::ledger::open(&case.ledger)
            .expect("the ledger is opened")
            .receive_events(&events)
            .expect("the events are received");
        Some(case)
    }

    /// Runs `tokenprobe --ledger <the ledger> <arguments>` in the directory of
    /// the case, with `input` on standard input and `variables` set. The
    /// variables that name work or a session are those given and no other.
    fn run(&self, arguments: &[&str], variables: &[(&str, &str)], input: &[u8]) -> Run {
        self.run_in(&self.root, arguments, variables, input)
    }

    /// Like [`Case::run`], in `directory`.
    fn run_in(
        &self,
        directory: &Path,
        arguments: &[&str],
        variables: &[(&str, &str)],
        input: &[u8],
    ) -> Run {
        use std::io::Write as _;

        let mut command = Command::new(env!("CARGO_BIN_EXE_tokenprobe"));
        command
            .current_dir(directory)
            .arg("--ledger")
            .arg(&self.ledger)
            .args(arguments)
            .env_remove("TOKENPROBE_LEDGER")
            .env_remove("TOKENPROBE_WORK")
            .env_remove("CLAUDE_CODE_SESSION_ID")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (name, value) in variables {
            command.env(name, value);
        }
        let mut child = command.spawn().expect("the program starts");
        child
            .stdin
            .take()
            .expect("standard input is piped")
            .write_all(input)
            .expect("the input is written");
        let output = child.wait_with_output().expect("the program ends");
        Run {
            code: output.status.code(),
            stdout: String::from_utf8(output.stdout).expect("standard output is text"),
            stderr: String::from_utf8(output.stderr).expect("standard error is text"),
        }
    }

    /// Runs a command that succeeds with `--json`, and gives its document.
    fn json(&self, arguments: &[&str]) -> Value {
        let mut all = vec!["--json"];
        all.extend_from_slice(arguments);
        let run = self.run(&all, &[], b"");
        assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
        assert_eq!(run.stderr, "");
        serde_json::from_str(&run.stdout).expect("standard output is one JSON document")
    }

    /// Runs a command that is refused: exit 2, nothing on standard output, one
    /// line on standard error, which is given.
    fn refused(&self, arguments: &[&str]) -> String {
        let run = self.run(arguments, &[], b"");
        assert_eq!(run.code, Some(2), "stdout: {}", run.stdout);
        assert_eq!(run.stdout, "");
        let line = run.stderr.trim_end_matches('\n').to_owned();
        assert!(!line.contains('\n'), "{line:?}");
        line
    }

    /// Submits the prompt `prompt` of the session in `directory`, as the hook is
    /// run, with `variables` in its environment.
    fn submit_in(&self, directory: &Path, prompt: &str, variables: &[(&str, &str)]) {
        let input = json!({
            "hook_event_name": "UserPromptSubmit",
            "session_id": SESSION,
            "prompt_id": prompt,
            "prompt": "a prompt made up for the test",
            "cwd": directory.to_str().expect("a text path"),
        })
        .to_string();
        let run = self.run(&["hook"], variables, input.as_bytes());
        assert_eq!(run.code, Some(0));
        assert_eq!(run.stdout, "");
        assert_eq!(run.stderr, "");
    }

    /// Submits the prompt `prompt` in the directory of the case.
    fn submit(&self, prompt: &str) {
        self.submit_in(&self.root, prompt, &[]);
    }

    /// `report --by work --json`.
    fn by_work(&self) -> Value {
        self.json(&["report", "--by", "work"])
    }

    /// How many calls `report --by prompt` puts in the prompt `prompt`.
    fn calls_of_prompt(&self, prompt: &str) -> u64 {
        let report = self.json(&["report", "--by", "prompt"]);
        report["prompts"]["groups"]
            .as_array()
            .expect("a list")
            .iter()
            .find(|group| group["prompt"] == prompt)
            .unwrap_or_else(|| panic!("no group of the prompt {prompt}"))["calls"]
            .as_u64()
            .expect("a count")
    }
}

/// A decimal amount as the documents write it (`0.019`), in billionths; 0 for a
/// part that counted no cost, whose amount is null.
fn nanos(amount: Option<&str>) -> u64 {
    let Some(text) = amount else {
        return 0;
    };
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    assert!(fraction.len() <= 9, "{text}");
    let padded = format!("{fraction:0<9}");
    whole.parse::<u64>().expect("digits") * 1_000_000_000 + padded.parse::<u64>().expect("digits")
}

/// The calls of the three parts of a document of `report --by work`: in the
/// groups, outside every piece of work, and without a prompt id.
fn parts(report: &Value) -> (u64, u64, u64) {
    let count = |value: &Value| value.as_u64().expect("a count");
    let in_groups = report["work"]["groups"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|group| count(&group["calls"]))
        .sum();
    (
        in_groups,
        count(&report["work"]["outside"]["calls"]),
        count(&report["work"]["no_prompt"]["calls"]),
    )
}

#[test]
fn the_calls_of_a_prompt_are_in_the_work_open_when_it_was_submitted() {
    let Some(case) = Case::new("bundled") else {
        return;
    };

    let started = case.json(&[
        "work",
        "start",
        "issue-12",
        "--label",
        "fix",
        "--session",
        SESSION,
    ]);
    assert_eq!(started["kept"], "new");
    assert_eq!(started["mark"]["says"], "start");
    assert_eq!(started["mark"]["work"], "issue-12");
    assert_eq!(
        started["mark"]["scope"],
        json!({"kind": "session", "id": SESSION})
    );
    assert_eq!(started["closed"], Value::Null);
    case.submit(FIRST_PROMPT);
    let stopped = case.json(&["work", "stop", "--session", SESSION]);
    assert_eq!(stopped["closed"], "issue-12");
    case.submit(SECOND_PROMPT);

    let report = case.by_work();
    let groups = report["work"]["groups"].as_array().expect("a list");
    assert_eq!(groups.len(), 1, "{report}");
    let group = &groups[0];
    assert_eq!(group["work"], "issue-12");
    assert_eq!(group["label"], "fix");
    assert_eq!(group["open"], false);
    assert_eq!(group["prompts"], 1);
    assert_eq!(group["sessions"], json!([SESSION]));
    // The work holds the calls of the prompt submitted under it, and no other.
    let first = case.calls_of_prompt(FIRST_PROMPT);
    let second = case.calls_of_prompt(SECOND_PROMPT);
    assert_eq!(group["calls"], first);
    // The prompt submitted after the stop is in no work, and says why.
    let outside = &report["work"]["outside"];
    assert_eq!(outside["reasons"]["stamped_none"], second);
    assert_eq!(outside["prompts"]["stamped_none"], 1);
    assert_eq!(outside["calls"], second);
    // The calls with no prompt id are apart: their work is not observed.
    assert_eq!(
        report["work"]["no_prompt"]["calls"],
        report["without_prompt"]
    );
    // The parts add up to the whole, and the whole is what `report` says.
    let (in_groups, outside_calls, unknown) = parts(&report);
    assert_eq!(in_groups + outside_calls + unknown, 7);
    assert_eq!(report["calls"], 7);
    // Not the calls alone: every kind of token and the reported cost of the three
    // parts add up to the totals, which are the fixture's own figures.
    let blocks = [group, outside, &report["work"]["no_prompt"]];
    for kind in ["input", "output", "cache_read", "cache_write", "total"] {
        let of = |block: &Value| block["tokens"]["value"][kind].as_u64().unwrap_or(0);
        let sum: u64 = blocks.iter().map(|block| of(block)).sum();
        assert_eq!(sum, of(&report["totals"]), "{kind}");
    }
    assert_eq!(report["totals"]["tokens"]["value"]["total"], 111_396);
    let cost = |block: &Value| nanos(block["reported_cost"]["value"]["amount"].as_str());
    let sum: u64 = blocks.iter().map(|block| cost(block)).sum();
    assert_eq!(sum, cost(&report["totals"]));
    assert_eq!(sum, 19_000_000, "0.019 usd, as the fixture's report says");
    let counted = |block: &Value| block["reported_cost"]["counted"].as_u64().unwrap_or(0);
    let sum: u64 = blocks.iter().map(|block| counted(block)).sum();
    assert_eq!(sum, counted(&report["totals"]));
    assert_eq!(report["work"]["findings"]["work_without_calls"], json!([]));
    assert_eq!(report["work"]["findings"]["open_work"], json!([]));

    // The text names the work with its label.
    let text = case.run(&["report", "--by", "work"], &[], b"");
    assert_eq!(text.code, Some(0), "{}", text.stderr);
    assert!(
        text.stdout
            .lines()
            .any(|line| line.starts_with("work issue-12 \"fix\"  prompts: 1  sessions: 1")),
        "{}",
        text.stdout
    );
    assert!(text.stdout.contains("by work: 1 piece of work with calls"));
}

#[test]
fn a_prompt_already_submitted_keeps_its_stamp_when_work_starts_later() {
    let Some(case) = Case::new("stamp_stays") else {
        return;
    };

    case.submit(FIRST_PROMPT);
    case.json(&["work", "start", "late", "--session", SESSION]);
    // Received again after the start: the first stamp stays.
    case.submit(FIRST_PROMPT);

    let report = case.by_work();
    assert_eq!(report["work"]["groups"], json!([]));
    assert_eq!(
        report["work"]["outside"]["reasons"]["stamped_none"],
        case.calls_of_prompt(FIRST_PROMPT)
    );
    // The second prompt has calls and no hook ran for it.
    assert_eq!(
        report["work"]["outside"]["reasons"]["submission_not_seen"],
        case.calls_of_prompt(SECOND_PROMPT)
    );
    // The work is open and has no call: named, and never a group.
    assert_eq!(
        report["work"]["findings"]["work_without_calls"],
        json!(["late"])
    );
    assert_eq!(report["work"]["findings"]["open_work"][0]["work"], "late");
}

#[test]
fn the_variable_names_work_and_a_scope_that_names_another_disagrees() {
    let Some(case) = Case::new("variable") else {
        return;
    };

    case.submit_in(&case.root, FIRST_PROMPT, &[("TOKENPROBE_WORK", "task-9")]);
    case.json(&["work", "start", "other", "--session", SESSION]);
    case.submit_in(&case.root, SECOND_PROMPT, &[("TOKENPROBE_WORK", "task-9")]);

    let report = case.by_work();
    let groups = report["work"]["groups"].as_array().expect("a list");
    assert_eq!(groups.len(), 1, "{report}");
    assert_eq!(groups[0]["work"], "task-9");
    assert_eq!(groups[0]["label"], Value::Null);
    assert_eq!(groups[0]["calls"], case.calls_of_prompt(FIRST_PROMPT));
    // The second prompt was named two pieces of work: it is in neither.
    assert_eq!(
        report["work"]["outside"]["reasons"]["sources_disagree"],
        case.calls_of_prompt(SECOND_PROMPT)
    );
    let disagreements = report["work"]["findings"]["disagreements"]
        .as_array()
        .expect("a list");
    assert_eq!(disagreements.len(), 1);
    assert_eq!(disagreements[0]["prompt"], SECOND_PROMPT);
    assert_eq!(
        disagreements[0]["named"],
        json!([
            {"work": "other", "from": ["session_scope"]},
            {"work": "task-9", "from": ["variable"]},
        ])
    );
    let (in_groups, outside, unknown) = parts(&report);
    assert_eq!(in_groups + outside + unknown, 7);
}

#[test]
fn a_mark_the_scope_cannot_take_is_refused_and_writes_nothing() {
    let Some(case) = Case::new("refused") else {
        return;
    };

    let stop = case.refused(&["work", "stop", "--session", SESSION]);
    assert!(stop.contains("no work is open in this scope"), "{stop}");
    let unknown = case.refused(&["work", "continue", "nope", "--session", SESSION]);
    assert!(
        unknown.contains("no start declared the work nope"),
        "{unknown}"
    );
    let nothing = case.refused(&["work", "continue", "--session", SESSION]);
    assert!(nothing.contains("no stopped work to continue"), "{nothing}");
    // `--session` with no id needs the variable the agent sets.
    let no_session = case.refused(&["work", "start", "a", "--session"]);
    assert!(no_session.contains("no session is named"), "{no_session}");
    let empty = case.refused(&["work", "start", "", "--session", SESSION]);
    assert!(empty.contains("the work id given is not valid"), "{empty}");

    let status = case.json(&["work", "status", "--session", SESSION]);
    assert_eq!(status["marks"], 0);
    assert_eq!(status["open"], Value::Null);
    assert!(!case.ledger.join("work_marks").exists());

    // A label is the work's: another one is refused, the same one is not.
    case.json(&["work", "start", "a", "--label", "fix", "--session", SESSION]);
    let differs = case.refused(&[
        "work",
        "start",
        "a",
        "--label",
        "docs",
        "--session",
        SESSION,
    ]);
    assert!(differs.contains("has the label fix, not docs"), "{differs}");
    case.json(&["work", "start", "a", "--label", "fix", "--session", SESSION]);
}

#[test]
fn status_shows_what_the_scope_has_open_and_what_a_continue_would_reopen() {
    let Some(case) = Case::new("status") else {
        return;
    };

    case.json(&[
        "work",
        "start",
        "issue-12",
        "--label",
        "fix",
        "--session",
        SESSION,
    ]);
    let open = case.json(&["work", "status", "--session", SESSION]);
    assert_eq!(open["open"], json!({"work": "issue-12", "label": "fix"}));
    assert_eq!(open["last_stopped"], Value::Null);
    assert_eq!(open["marks"], 1);
    assert_eq!(open["open_scopes"].as_array().map(Vec::len), Some(1));

    case.json(&["work", "stop", "--session", SESSION]);
    let stopped = case.json(&["work", "status", "--session", SESSION]);
    assert_eq!(stopped["open"], Value::Null);
    assert_eq!(stopped["last_stopped"]["work"], "issue-12");

    let again = case.json(&["work", "continue", "--session", SESSION]);
    assert_eq!(again["mark"]["says"], "continue");
    assert_eq!(again["mark"]["work"], "issue-12");
    let text = case.run(&["work", "status", "--session", SESSION], &[], b"");
    assert_eq!(text.code, Some(0), "{}", text.stderr);
    assert!(
        text.stdout.contains("open: issue-12 \"fix\""),
        "{}",
        text.stdout
    );

    // The session of the environment is the scope of `--session` with no id,
    // and is kept with the mark.
    let run = case.run(
        &["--json", "work", "stop", "--session"],
        &[("CLAUDE_CODE_SESSION_ID", SESSION)],
        b"",
    );
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    let stopped: Value = serde_json::from_str(&run.stdout).expect("a document");
    assert_eq!(stopped["mark"]["made_in"], SESSION);
    assert_eq!(stopped["closed"], "issue-12");
}

#[test]
fn work_started_in_a_worktree_takes_the_prompts_of_every_session_submitted_there() {
    let Some(case) = Case::new("worktree") else {
        return;
    };
    let repository = case.root.join("repo");
    fs::create_dir_all(repository.join("deep")).expect("the directories are made");
    let made = Command::new("git")
        .arg("init")
        .arg("--quiet")
        .current_dir(&repository)
        .status()
        .expect("git runs");
    assert!(made.success());
    let elsewhere = case.root.join("elsewhere");
    fs::create_dir_all(&elsewhere).expect("the directory is made");

    // No option: the scope is the worktree of the directory the command runs in.
    let run = case.run_in(&repository, &["--json", "work", "start", "t1"], &[], b"");
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    let started: Value = serde_json::from_str(&run.stdout).expect("a document");
    assert_eq!(started["mark"]["scope"]["kind"], "worktree");
    // A directory below the top of the worktree is the same worktree.
    case.submit_in(&repository.join("deep"), FIRST_PROMPT, &[]);
    // A directory that is not in it is not.
    case.submit_in(&elsewhere, SECOND_PROMPT, &[]);

    let report = case.by_work();
    let groups = report["work"]["groups"].as_array().expect("a list");
    assert_eq!(groups.len(), 1, "{report}");
    assert_eq!(groups[0]["work"], "t1");
    assert_eq!(groups[0]["open"], true);
    assert_eq!(groups[0]["calls"], case.calls_of_prompt(FIRST_PROMPT));
    assert_eq!(
        report["work"]["outside"]["reasons"]["stamped_none"],
        case.calls_of_prompt(SECOND_PROMPT)
    );

    // Outside every repository there is no worktree to name.
    let outside = fresh_dir("worktree_outside_repository");
    if Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .current_dir(&outside)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| !status.success())
    {
        let run = case.run_in(&outside, &["work", "start", "t2"], &[], b"");
        assert_eq!(run.code, Some(2));
        assert!(run.stderr.contains("is in no worktree"), "{}", run.stderr);
    }
}
