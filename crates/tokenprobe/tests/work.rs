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
//!
//! The lines of a call of `export --format json` and of `classes --sorted` say
//! the part of `report --by work` each call is summed in, and the lines of each
//! part add up to that part (ADR-101, ADR-106, ADR-108).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::value::RawValue;
use serde_json::{Value, json};

const SESSION: &str = "c7000000-0000-4000-8000-000000000000";
/// A session the ledger holds no call of.
const OTHER_SESSION: &str = "d7000000-0000-4000-8000-000000000000";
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

    /// `export --format json` with `further` options, which succeeds.
    fn export(&self, further: &[&str]) -> Lines {
        let mut arguments = vec!["export", "--format", "json"];
        arguments.extend_from_slice(further);
        self.lines(&arguments)
    }

    /// `classes --template conventional --sorted`, which succeeds.
    fn sorted(&self) -> Lines {
        self.lines(&["classes", "--template", "conventional", "--sorted"])
    }

    /// A command that writes a document of lines and succeeds: its header, the
    /// lines of its calls and its end line.
    fn lines(&self, arguments: &[&str]) -> Lines {
        let run = self.run(arguments, &[], b"");
        assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
        let mut values: Vec<Value> = run
            .stdout
            .lines()
            .map(|line| serde_json::from_str(line).expect("a line is one JSON value"))
            .collect();
        assert!(values.len() >= 2, "{}", run.stdout);
        let end = values.pop().expect("an end line");
        let calls = values.split_off(1);
        Lines {
            header: values.pop().expect("a header"),
            calls,
            end,
            stdout: run.stdout,
            stderr: run.stderr,
        }
    }
}

/// A document of lines: the header, the lines of the calls, the end line, as
/// values, and what the command wrote, as text.
struct Lines {
    header: Value,
    calls: Vec<Value>,
    end: Value,
    stdout: String,
    stderr: String,
}

impl Lines {
    /// The lines of the calls whose prompt is `prompt`.
    fn of_prompt(&self, prompt: &str) -> Vec<&Value> {
        self.calls
            .iter()
            .filter(|line| line["prompt"]["value"] == prompt)
            .collect()
    }
}

/// The `work` of each line of a call in `stdout`, as its bytes are written, by
/// request id: the header and the end line have none.
fn written_work(stdout: &str) -> BTreeMap<String, String> {
    stdout
        .lines()
        .filter_map(|line| {
            let members: BTreeMap<&str, &RawValue> =
                serde_json::from_str(line).expect("a line is one JSON object");
            let work = members.get("work")?;
            let request: String =
                serde_json::from_str(members["request_id"].get()).expect("a request id");
            Some((request, work.get().to_owned()))
        })
        .collect()
}

/// Every file below `dir`, in the order of their paths.
fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(current) = pending.pop() {
        for item in fs::read_dir(&current).expect("a directory") {
            let path = item.expect("an entry").path();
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

/// The kinds of token a line and a block of a report both write.
const TOKEN_KINDS: [&str; 5] = ["input", "output", "cache_read", "cache_write", "total"];

/// The figures of some calls that the lines and `report --by work` are
/// compared on: how many calls, each kind of token, and the reported cost in
/// billionths.
#[derive(Debug, Default, PartialEq, Eq)]
struct Figures {
    calls: u64,
    tokens: [u64; 5],
    reported: u64,
}

impl Figures {
    /// Adds the call of `line`: a value that is absent adds nothing, as the
    /// report leaves it out of its sum.
    fn add(&mut self, line: &Value) {
        self.calls += 1;
        for (at, kind) in TOKEN_KINDS.iter().enumerate() {
            self.tokens[at] += line["tokens"]["value"][kind].as_u64().unwrap_or(0);
        }
        self.reported += nanos(line["reported_cost"]["value"]["amount"].as_str());
    }

    /// The figures of a block of `report --by work`: a group, `outside` or
    /// `no_prompt`.
    fn of_block(block: &Value) -> Self {
        let mut tokens = [0; 5];
        for (at, kind) in TOKEN_KINDS.iter().enumerate() {
            tokens[at] = block["tokens"]["value"][kind].as_u64().unwrap_or(0);
        }
        Self {
            calls: block["calls"].as_u64().expect("a count"),
            tokens,
            reported: nanos(block["reported_cost"]["value"]["amount"].as_str()),
        }
    }
}

/// The names of the members of an object, in the order written.
fn member_names(value: &Value) -> Vec<&str> {
    value
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect()
}

/// Checks that each reason `reasons` (an object of counts, as a report writes
/// it) names is counted as often among the lines (`counted`), and that the
/// lines name no other reason.
fn assert_reasons(mut counted: BTreeMap<String, u64>, reasons: &Value) {
    for (reason, count) in reasons.as_object().expect("the reasons") {
        assert_eq!(
            counted.remove(reason).unwrap_or(0),
            count.as_u64().expect("a count"),
            "{reason}"
        );
    }
    assert!(
        counted.is_empty(),
        "reasons the report has not: {counted:?}"
    );
}

/// Checks that the lines of `export --format json` say, for each call, the part
/// of `report --by work` it is summed in: the lines of each part add up to that
/// part in each figure compared and by reason, the work of a line is its part
/// and its id or reason only, and `classes --sorted` writes the same bytes of
/// `work` for the same call. Gives the lines of the export.
fn assert_the_lines_add_up_to_report_by_work(case: &Case) -> Lines {
    let report = case.by_work();
    let by_prompt = case.json(&["report", "--by", "prompt"]);
    let export = case.export(&[]);
    assert_eq!(export.stderr, "");
    assert_eq!(export.end["calls"], report["calls"]);

    let mut groups: BTreeMap<String, Figures> = BTreeMap::new();
    let mut outside = Figures::default();
    let mut no_prompt = Figures::default();
    let mut outside_reasons: BTreeMap<String, u64> = BTreeMap::new();
    let mut no_prompt_reasons: BTreeMap<String, u64> = BTreeMap::new();
    for line in &export.calls {
        let work = &line["work"];
        let reason = || work["reason"].as_str().expect("a reason").to_owned();
        match work["part"].as_str() {
            Some("groups") => {
                assert_eq!(member_names(work), ["part", "work"], "{line}");
                let id = work["work"].as_str().expect("a work id").to_owned();
                groups.entry(id).or_default().add(line);
            }
            Some("outside") => {
                assert_eq!(member_names(work), ["part", "reason"], "{line}");
                outside.add(line);
                *outside_reasons.entry(reason()).or_insert(0) += 1;
            }
            Some("no_prompt") => {
                assert_eq!(member_names(work), ["part", "reason"], "{line}");
                // A call with no prompt id has no prompt: never 0, never another
                // piece of work.
                assert_eq!(line["prompt"]["value"], Value::Null, "{line}");
                no_prompt.add(line);
                *no_prompt_reasons.entry(reason()).or_insert(0) += 1;
            }
            other => panic!("{other:?} is not a part of report --by work: {line}"),
        }
    }

    let reported: BTreeMap<String, Figures> = report["work"]["groups"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|group| {
            let id = group["work"].as_str().expect("a work id").to_owned();
            (id, Figures::of_block(group))
        })
        .collect();
    assert_eq!(groups, reported);
    assert_eq!(outside, Figures::of_block(&report["work"]["outside"]));
    assert_eq!(no_prompt, Figures::of_block(&report["work"]["no_prompt"]));
    assert_reasons(outside_reasons, &report["work"]["outside"]["reasons"]);
    // The path that carried no prompt id, as `report --by prompt` counts it.
    assert_reasons(
        no_prompt_reasons,
        &by_prompt["prompts"]["outside"]["reasons"],
    );

    // The sorted entries write the same bytes for the same call.
    let sorted = case.sorted();
    assert_eq!(sorted.stderr, "");
    let exported = written_work(&export.stdout);
    assert_eq!(exported.len(), export.calls.len());
    assert_eq!(written_work(&sorted.stdout), exported);
    export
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

#[test]
fn each_line_says_the_part_of_report_by_work_its_call_is_in_and_the_lines_add_up_to_it() {
    let Some(case) = Case::new("lines") else {
        return;
    };

    // No prompt submitted: every call with a prompt id is outside, not seen.
    assert_the_lines_add_up_to_report_by_work(&case);

    case.json(&["work", "start", "issue-12", "--session", SESSION]);
    case.submit(FIRST_PROMPT);
    case.json(&["work", "stop", "--session", SESSION]);
    let export = assert_the_lines_add_up_to_report_by_work(&case);
    for line in export.of_prompt(FIRST_PROMPT) {
        assert_eq!(line["work"], json!({"part": "groups", "work": "issue-12"}));
    }
    let second = export.of_prompt(SECOND_PROMPT);
    assert!(!second.is_empty());
    for line in second {
        assert_eq!(
            line["work"],
            json!({"part": "outside", "reason": "submission_not_seen"})
        );
    }

    // The second prompt in a second piece of work.
    case.submit_in(&case.root, SECOND_PROMPT, &[("TOKENPROBE_WORK", "task-9")]);
    let export = assert_the_lines_add_up_to_report_by_work(&case);
    for line in export.of_prompt(SECOND_PROMPT) {
        assert_eq!(line["work"], json!({"part": "groups", "work": "task-9"}));
    }
    // The calls with no prompt id, one by each path, each with its path.
    let mut paths: BTreeMap<&str, u64> = BTreeMap::new();
    for line in &export.calls {
        if line["prompt"]["value"].is_null() {
            assert_eq!(line["work"]["part"], "no_prompt", "{line}");
            *paths
                .entry(line["work"]["reason"].as_str().expect("a reason"))
                .or_insert(0) += 1;
        }
    }
    assert_eq!(
        paths,
        BTreeMap::from([
            ("event_carried_none", 1),
            ("event_carried_none_transcript_not_read", 1),
            ("transcript_carried_none", 1),
        ])
    );

    // Both headers say what `work` is, in the same sentence, and keep their
    // version.
    let sorted = case.sorted();
    for header in [&export.header, &sorted.header] {
        assert_eq!(header["v"], 2);
        assert!(
            header["conventions"]["work"]
                .as_str()
                .is_some_and(|text| text.starts_with("the part of report --by work")),
            "{header}"
        );
    }
    assert_eq!(
        export.header["conventions"]["work"],
        sorted.header["conventions"]["work"]
    );
}

#[test]
fn a_prompt_stamped_with_no_work_is_outside_on_its_lines_too() {
    let Some(case) = Case::new("lines_outside") else {
        return;
    };

    case.submit(FIRST_PROMPT);
    let export = assert_the_lines_add_up_to_report_by_work(&case);
    let first = export.of_prompt(FIRST_PROMPT);
    assert!(!first.is_empty());
    for line in first {
        assert_eq!(
            line["work"],
            json!({"part": "outside", "reason": "stamped_none"})
        );
    }
}

#[test]
fn a_ledger_no_hook_wrote_into_puts_each_call_with_a_prompt_id_outside_as_not_seen() {
    let Some(case) = Case::new("lines_format_1") else {
        return;
    };
    let marker: Value = serde_json::from_str(
        &fs::read_to_string(case.ledger.join("ledger.json")).expect("the marker is read"),
    )
    .expect("the marker is JSON");
    assert_eq!(marker["v"], 1);

    let export = case.export(&[]);
    assert_eq!(export.stderr, "");
    let mut with_a_prompt = 0;
    for line in &export.calls {
        if line["prompt"]["value"].is_string() {
            with_a_prompt += 1;
            assert_eq!(
                line["work"],
                json!({"part": "outside", "reason": "submission_not_seen"})
            );
        } else {
            assert_eq!(line["work"]["part"], "no_prompt", "{line}");
        }
    }
    assert!(with_a_prompt > 0);
    assert_eq!(
        export.end["place_damaged_files"],
        json!({"count": 0, "files": []})
    );
}

#[test]
fn a_stamp_file_that_cannot_be_read_is_named_apart_and_its_calls_are_on_the_lines() {
    let Some(case) = Case::new("lines_stamp_damaged") else {
        return;
    };
    case.json(&["work", "start", "issue-12", "--session", SESSION]);
    case.submit(FIRST_PROMPT);
    let stamps = files_under(&case.ledger.join("stamps"));
    assert_eq!(stamps.len(), 1, "{stamps:?}");
    fs::write(&stamps[0], "{").expect("the stamp file is damaged");

    let notice = "1 prompt or stamp file of the ledger could not be read";
    // Of the whole ledger, whatever the session asked for.
    for further in [
        &[][..],
        &["--session", SESSION][..],
        &["--session", OTHER_SESSION][..],
    ] {
        let export = case.export(further);
        assert_eq!(
            export.end["damaged_files"],
            json!({"count": 0, "files": []}),
            "{further:?}"
        );
        assert_eq!(export.end["place_damaged_files"]["count"], 1, "{further:?}");
        let path = export.end["place_damaged_files"]["files"][0]["path"]
            .as_str()
            .expect("a path");
        assert!(path.starts_with("stamps/"), "{path}");
        assert!(export.stderr.contains(notice), "{}", export.stderr);
        // The notice of the files whose facts are not in the output is not told.
        assert!(
            !export
                .stderr
                .contains("1 file of the ledger could not be read"),
            "{}",
            export.stderr
        );
    }

    // The calls of the prompt are on the lines, outside any work.
    let export = case.export(&[]);
    let first = export.of_prompt(FIRST_PROMPT);
    assert!(!first.is_empty());
    for line in &first {
        assert_eq!(
            line["work"],
            json!({"part": "outside", "reason": "stamp_missing"})
        );
    }
    assert_eq!(export.end["calls"], 7);

    // The sorted entries say the same.
    let sorted = case.sorted();
    assert_eq!(
        sorted.end["place_damaged_files"],
        export.end["place_damaged_files"]
    );
    assert_eq!(sorted.end["damaged_files"]["count"], 0);
    assert!(sorted.stderr.contains(notice), "{}", sorted.stderr);
    assert_eq!(written_work(&sorted.stdout), written_work(&export.stdout));

    // And `report --by work` counts them where the lines put them.
    let run = case.run(&["--json", "report", "--by", "work"], &[], b"");
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    let report: Value = serde_json::from_str(&run.stdout).expect("a document");
    assert_eq!(report["work"]["damaged_files"]["count"], 1);
    assert_eq!(
        report["work"]["outside"]["reasons"]["stamp_missing"],
        u64::try_from(first.len()).expect("a count")
    );
}

#[test]
fn a_prompt_file_that_cannot_be_read_leaves_a_prompt_whose_stamp_is_read_in_its_work() {
    let Some(case) = Case::new("lines_submission_damaged") else {
        return;
    };
    case.json(&["work", "start", "issue-12", "--session", SESSION]);
    case.submit(FIRST_PROMPT);
    let submissions = files_under(&case.ledger.join("prompts"));
    assert_eq!(submissions.len(), 1, "{submissions:?}");
    fs::write(&submissions[0], "{").expect("the prompt file is damaged");

    // The file is named apart, and the stamp still places the calls of its
    // prompt: the stamp is read before the submission.
    let notice = "1 prompt or stamp file of the ledger could not be read";
    let export = case.export(&[]);
    assert_eq!(
        export.end["damaged_files"],
        json!({"count": 0, "files": []})
    );
    assert_eq!(export.end["place_damaged_files"]["count"], 1);
    let path = export.end["place_damaged_files"]["files"][0]["path"]
        .as_str()
        .expect("a path");
    assert!(path.starts_with("prompts/"), "{path}");
    assert!(export.stderr.contains(notice), "{}", export.stderr);
    let first = export.of_prompt(FIRST_PROMPT);
    assert!(!first.is_empty());
    for line in &first {
        assert_eq!(line["work"], json!({"part": "groups", "work": "issue-12"}));
    }
    let sorted = case.sorted();
    assert_eq!(
        sorted.end["place_damaged_files"],
        export.end["place_damaged_files"]
    );
    assert_eq!(written_work(&sorted.stdout), written_work(&export.stdout));

    // `report --by work` counts them in the work, as the lines do.
    let run = case.run(&["--json", "report", "--by", "work"], &[], b"");
    assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
    let report: Value = serde_json::from_str(&run.stdout).expect("a document");
    assert_eq!(report["work"]["damaged_files"]["count"], 1);
    let group = report["work"]["groups"]
        .as_array()
        .expect("a list")
        .iter()
        .find(|group| group["work"] == "issue-12")
        .expect("the group of the work");
    assert_eq!(group["calls"], u64::try_from(first.len()).expect("a count"));

    // With no readable stamp, the prompt that cannot be read is not seen: its
    // calls are under `submission_not_seen`, and not `stamp_missing`.
    let stamps = files_under(&case.ledger.join("stamps"));
    assert_eq!(stamps.len(), 1, "{stamps:?}");
    fs::remove_file(&stamps[0]).expect("the stamp is moved out");
    let export = case.export(&[]);
    assert_eq!(export.end["place_damaged_files"]["count"], 1);
    let first = export.of_prompt(FIRST_PROMPT);
    assert!(!first.is_empty());
    for line in &first {
        assert_eq!(
            line["work"],
            json!({"part": "outside", "reason": "submission_not_seen"})
        );
    }
}

#[test]
fn marks_that_are_not_one_chain_stop_report_by_work_and_not_the_lines() {
    let Some(case) = Case::new("lines_broken_marks") else {
        return;
    };
    case.json(&["work", "start", "issue-12", "--session", SESSION]);
    let start = files_under(&case.ledger.join("work_marks"));
    assert_eq!(start.len(), 1, "{start:?}");
    case.submit(FIRST_PROMPT);
    case.json(&["work", "stop", "--session", SESSION]);
    assert_eq!(files_under(&case.ledger.join("work_marks")).len(), 2);
    // The start is moved out: the stop follows a mark that is not there, and
    // the chain of the scope does not reach it.
    fs::remove_file(&start[0]).expect("the start is removed");

    let refused = case.run(&["--json", "report", "--by", "work"], &[], b"");
    assert_ne!(refused.code, Some(0), "{}", refused.stdout);
    assert_eq!(refused.stdout, "");

    // The lines read no mark: the stamp written under the start still places
    // the calls of its prompt.
    let export = case.export(&[]);
    assert_eq!(export.stderr, "");
    let first = export.of_prompt(FIRST_PROMPT);
    assert!(!first.is_empty());
    for line in first {
        assert_eq!(line["work"], json!({"part": "groups", "work": "issue-12"}));
    }
    let sorted = case.sorted();
    assert_eq!(sorted.stderr, "");
    assert_eq!(written_work(&sorted.stdout), written_work(&export.stdout));
}
