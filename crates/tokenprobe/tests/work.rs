//! `work` and `report --by work`, run as the program: a piece of work is named
//! with a mark, the hook stamps each prompt with the work open when it is
//! submitted, and the calls of the prompt are bundled into that work (REQ-40;
//! ADR-106).
//!
//! The ledgers are made from the fixture `two_prompts`: seven calls of one
//! session, of which the events of three carry no prompt id. One call is of a
//! subagent's run whose record does not name the tool call that started it, so
//! its path stops at the start of its run (`run_start_not_carried`), whatever
//! prompt id it carries (ADR-109). The hook of a prompt submitted asks git for
//! the worktree of its directory, so every test here needs git and passes
//! without checking anything where it is missing, as the tests of the hook do.
//!
//! The ledgers of the tests of a subagent's path are made from records the test
//! writes: a main run that starts a subagent with one tool call and sends it a
//! later instruction with another, and the subagent's record, whose calls
//! answer its opening instruction, the later instruction, and a message of
//! another run.
//!
//! The lines of a call of `export --format json` and of `classes --sorted` say
//! the part of `report --by work` each call is summed in and the path it was
//! placed through, and the lines of each part add up to that part (ADR-101,
//! ADR-106, ADR-108, ADR-109).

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
/// The subagent of the fixture `two_prompts`, and its one call.
const TWO_PROMPTS_AGENT: &str = "a8888888888888888";
const TWO_PROMPTS_AGENT_CALL: &str = "req_c70200000000000000000002";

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
        let case = Self::empty(name)?;
        case.import(Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../tokenprobe-core/tests/fixtures/claude_code/two_prompts"
        )));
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

    /// A ledger of the records `files` (each a path below the directory of the
    /// records, and its text) imported, or none where git is missing.
    fn of_records(name: &str, files: &[(String, String)]) -> Option<Self> {
        let case = Self::empty(name)?;
        let records = case.root.join("records");
        for (path, text) in files {
            let file = records.join(path);
            fs::create_dir_all(file.parent().expect("a directory")).expect("the directory is made");
            fs::write(&file, text).expect("the record is written");
        }
        case.import(&records);
        Some(case)
    }

    /// The directory of the test `name` with no ledger yet, or none where git
    /// is missing.
    fn empty(name: &str) -> Option<Self> {
        if !git_is_there() {
            return None;
        }
        let root = fresh_dir(name);
        let ledger = root.join("ledger");
        Some(Self { root, ledger })
    }

    /// `import` of the records under `dir`, which succeeds.
    fn import(&self, dir: &Path) {
        let run = self.run(&["import", dir.to_str().expect("a text path")], &[], b"");
        assert_eq!(run.code, Some(0), "{}", run.stderr);
    }

    /// Runs the hook before the tool call `tool_use_id` of the main run of the
    /// session, of the tool `tool`, made in the prompt `prompt`, with `input` as
    /// the tool's input.
    fn before_tool(&self, tool: &str, tool_use_id: &str, prompt: &str, input: Value) {
        let hook_input = json!({
            "hook_event_name": "PreToolUse",
            "session_id": SESSION,
            "prompt_id": prompt,
            "tool_name": tool,
            "tool_use_id": tool_use_id,
            "tool_input": input,
            "cwd": self.root.to_str().expect("a text path"),
        })
        .to_string();
        let run = self.run(&["hook"], &[], hook_input.as_bytes());
        assert_eq!(run.code, Some(0));
        assert_eq!(run.stdout, "");
        assert_eq!(run.stderr, "");
    }

    /// How many calls of the main run carry the prompt id `prompt`: the calls
    /// placed by it as their own (ADR-109).
    fn main_calls_of_prompt(&self, prompt: &str) -> u64 {
        u64::try_from(self.export(&[]).of_main_prompt(prompt).len()).expect("a count")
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

    /// The lines of the calls of the main run whose prompt is `prompt`: those
    /// placed by the prompt id they carry (ADR-109).
    fn of_main_prompt(&self, prompt: &str) -> Vec<&Value> {
        self.of_prompt(prompt)
            .into_iter()
            .filter(|line| line["run"]["kind"] == "main")
            .collect()
    }

    /// The line of the call `request`.
    fn of_request(&self, request: &str) -> &Value {
        self.calls
            .iter()
            .find(|line| line["request_id"] == request)
            .unwrap_or_else(|| panic!("no line of {request}"))
    }
}

/// The `work` of each line of a call in `stdout`, as its bytes are written, by
/// request id: the header and the end line have none.
fn written_work(stdout: &str) -> BTreeMap<String, String> {
    written_member(stdout, "work")
}

/// The member `name` of each line of a call in `stdout`, as its bytes are
/// written, by request id: the header and the end line have none.
fn written_member(stdout: &str, name: &str) -> BTreeMap<String, String> {
    stdout
        .lines()
        .filter_map(|line| {
            let members: BTreeMap<&str, &RawValue> =
                serde_json::from_str(line).expect("a line is one JSON object");
            let member = members.get(name)?;
            let request: String =
                serde_json::from_str(members["request_id"].get()).expect("a request id");
            Some((request, member.get().to_owned()))
        })
        .collect()
}

/// The members of a line's `placed`, in the order written (ADR-109).
const PLACED_MEMBERS: [&str; 7] = [
    "steps",
    "end",
    "prompt",
    "reached_through",
    "prompt_from",
    "instructed_by",
    "stopped_at",
];

/// Checks that the `placed` of `line` has every member and no other, and that
/// its end is the one the line's `work` names: a prompt reached for `groups`
/// and for the reasons of a prompt in no work, a stop for the reasons of a
/// run's path, and `no_prompt` for `no_prompt`. `run_reason` says whether the
/// line's reason is one of the reasons of a run's path. The order the members
/// are written in is checked on the bytes, by `written_member_names`.
fn assert_placed(line: &Value, run_reason: bool) {
    let placed = &line["placed"];
    let mut members = PLACED_MEMBERS.to_vec();
    members.sort_unstable();
    assert_eq!(member_names(placed), members, "{line}");
    let end = placed["end"].as_str().expect("an end");
    match line["work"]["part"].as_str() {
        Some("groups" | "outside") if !run_reason => {
            assert!(
                ["own_prompt", "tool_call", "instruction"].contains(&end),
                "{line}"
            );
            assert!(placed["prompt"].is_string(), "{line}");
            assert_eq!(placed["stopped_at"], Value::Null, "{line}");
        }
        Some("outside") => {
            assert_eq!(end, "stopped", "{line}");
            assert_eq!(placed["prompt"], Value::Null, "{line}");
            assert!(placed["stopped_at"].is_object(), "{line}");
        }
        Some("no_prompt") => {
            assert_eq!(end, "no_prompt", "{line}");
            assert!(placed_as_a_call_of_the_main_run(line), "{line}");
            assert_eq!(placed["prompt"], Value::Null, "{line}");
        }
        other => panic!("{other:?} is not a part of report --by work: {line}"),
    }
    // A call of the main run is placed by its own prompt id, through no run.
    if line["run"]["kind"] == "main" {
        assert_eq!(placed["steps"], json!([]), "{line}");
        assert!(["own_prompt", "no_prompt"].contains(&end), "{line}");
    }
    // A route that ends at the call's own prompt id went up no run but by
    // copies: the call is placed as a call of the main run.
    if ["own_prompt", "no_prompt"].contains(&end) {
        assert!(placed_as_a_call_of_the_main_run(line), "{line}");
    }
}

/// Whether the call of `line` is placed as a call of the main run: one of the
/// main run, or a response of the main run copied into a subagent's file, whose
/// steps are all `copied`.
fn placed_as_a_call_of_the_main_run(line: &Value) -> bool {
    let steps = line["placed"]["steps"].as_array().expect("the steps");
    match line["run"]["kind"].as_str() {
        Some("main") => steps.is_empty(),
        Some("agent") => !steps.is_empty() && steps.iter().all(|step| step["step"] == "copied"),
        _ => false,
    }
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

/// The names of the members of an object, in the order of the names: a
/// `Value` keeps no other order. `written_member_names` gives the order written.
fn member_names(value: &Value) -> Vec<&str> {
    value
        .as_object()
        .expect("an object")
        .keys()
        .map(String::as_str)
        .collect()
}

/// The names of the members of the JSON object `written`, in the order its
/// bytes write them.
fn written_member_names(written: &str) -> Vec<String> {
    /// The names of an object's members, read in order.
    struct Names(Vec<String>);

    /// Reads each name of an object and skips its value.
    struct Visit;

    impl<'de> serde::de::Visitor<'de> for Visit {
        type Value = Names;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a JSON object")
        }

        fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Names, A::Error> {
            let mut names = Vec::new();
            while let Some(name) = map.next_key::<String>()? {
                map.next_value::<serde::de::IgnoredAny>()?;
                names.push(name);
            }
            Ok(Names(names))
        }
    }

    impl<'de> serde::Deserialize<'de> for Names {
        fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            deserializer.deserialize_map(Visit)
        }
    }

    serde_json::from_str::<Names>(written)
        .expect("a JSON object")
        .0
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
/// part in each figure compared and by reason, the reasons of a prompt in no
/// work (`reasons`) and of a run's path that reached no prompt (`run_reasons`,
/// with the runs of each in `runs`) add up to the calls outside, the work of a
/// line is its part and its id or reason only, every line says the path it was
/// placed through, and `classes --sorted` writes the same bytes of `work` and
/// `placed` for the same call. Gives the lines of the export.
fn assert_the_lines_add_up_to_report_by_work(case: &Case) -> Lines {
    let report = case.by_work();
    let by_prompt = case.json(&["report", "--by", "prompt"]);
    let export = case.export(&[]);
    assert_eq!(export.stderr, "");
    assert_eq!(export.end["calls"], report["calls"]);
    let run_words = report["work"]["outside"]["run_reasons"]
        .as_object()
        .expect("the reasons of a run's path");
    // Every reason of a run's path is written, 0 included (ADR-109).
    assert_eq!(run_words.len(), 18, "{report}");
    assert_eq!(
        member_names(&report["work"]["outside"]["runs"]),
        member_names(&report["work"]["outside"]["run_reasons"])
    );

    let mut groups: BTreeMap<String, Figures> = BTreeMap::new();
    let mut outside = Figures::default();
    let mut no_prompt = Figures::default();
    let mut outside_reasons: BTreeMap<String, u64> = BTreeMap::new();
    let mut run_reasons: BTreeMap<String, u64> = BTreeMap::new();
    let mut runs: BTreeMap<String, std::collections::BTreeSet<(String, String)>> = BTreeMap::new();
    let mut no_prompt_reasons: BTreeMap<String, u64> = BTreeMap::new();
    for line in &export.calls {
        let work = &line["work"];
        let reason = || work["reason"].as_str().expect("a reason").to_owned();
        let mut run_reason = false;
        match work["part"].as_str() {
            Some("groups") => {
                assert_eq!(member_names(work), ["part", "work"], "{line}");
                let id = work["work"].as_str().expect("a work id").to_owned();
                groups.entry(id).or_default().add(line);
            }
            Some("outside") => {
                assert_eq!(member_names(work), ["part", "reason"], "{line}");
                outside.add(line);
                let word = reason();
                if run_words.contains_key(&word) {
                    // Only a call of a subagent's run has a route that can stop.
                    assert_eq!(line["run"]["kind"], "agent", "{line}");
                    run_reason = true;
                    let run = (
                        line["session"].as_str().expect("a session").to_owned(),
                        line["run"]["id"].as_str().expect("an agent id").to_owned(),
                    );
                    runs.entry(word.clone()).or_default().insert(run);
                    *run_reasons.entry(word).or_insert(0) += 1;
                } else {
                    *outside_reasons.entry(word).or_insert(0) += 1;
                }
            }
            Some("no_prompt") => {
                assert_eq!(member_names(work), ["part", "reason"], "{line}");
                // A call with no prompt id has no prompt: never 0, never another
                // piece of work. Only a call placed as a call of the main run is
                // here: one of the main run, or a response of the main run
                // copied into a subagent's file.
                assert_eq!(line["prompt"]["value"], Value::Null, "{line}");
                assert!(placed_as_a_call_of_the_main_run(line), "{line}");
                no_prompt.add(line);
                *no_prompt_reasons.entry(reason()).or_insert(0) += 1;
            }
            other => panic!("{other:?} is not a part of report --by work: {line}"),
        }
        assert_placed(line, run_reason);
    }
    let counted = |of: &BTreeMap<String, u64>| of.values().sum::<u64>();
    assert_eq!(
        counted(&outside_reasons) + counted(&run_reasons),
        report["work"]["outside"]["calls"]
            .as_u64()
            .expect("a count")
    );
    let run_counts: BTreeMap<String, u64> = runs
        .into_iter()
        .map(|(word, runs)| (word, u64::try_from(runs.len()).expect("a count")))
        .collect();
    assert_reasons(run_reasons, &report["work"]["outside"]["run_reasons"]);
    assert_reasons(run_counts, &report["work"]["outside"]["runs"]);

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
    for name in ["work", "placed"] {
        let exported = written_member(&export.stdout, name);
        assert_eq!(exported.len(), export.calls.len(), "{name}");
        assert_eq!(written_member(&sorted.stdout, name), exported, "{name}");
    }
    // The members of `placed` are written in the order ADR-109 gives them.
    for placed in written_member(&export.stdout, "placed").values() {
        assert_eq!(written_member_names(placed), PLACED_MEMBERS, "{placed}");
    }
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
    // The work holds the calls of the main run of the prompt submitted under
    // it, and no other. The call of the subagent carries that prompt's id too,
    // but its record does not name the tool call that started its run: it is
    // not placed by the id it carries (ADR-109).
    let first = case.main_calls_of_prompt(FIRST_PROMPT);
    assert_eq!(case.calls_of_prompt(FIRST_PROMPT), first + 1);
    let second = case.calls_of_prompt(SECOND_PROMPT);
    assert_eq!(case.main_calls_of_prompt(SECOND_PROMPT), second);
    assert_eq!(group["calls"], first);
    // The prompt submitted after the stop is in no work, and says why; the
    // call of the subagent is outside too, by where its path stopped.
    let outside = &report["work"]["outside"];
    assert_eq!(outside["reasons"]["stamped_none"], second);
    assert_eq!(outside["prompts"]["stamped_none"], 1);
    assert_eq!(outside["run_reasons"]["run_start_not_carried"], 1);
    assert_eq!(outside["runs"]["run_start_not_carried"], 1);
    assert_eq!(outside["calls"], second + 1);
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
        case.main_calls_of_prompt(FIRST_PROMPT)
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
    assert_eq!(groups[0]["calls"], case.main_calls_of_prompt(FIRST_PROMPT));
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
    assert_eq!(groups[0]["calls"], case.main_calls_of_prompt(FIRST_PROMPT));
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
    for line in export.of_main_prompt(FIRST_PROMPT) {
        assert_eq!(line["work"], json!({"part": "groups", "work": "issue-12"}));
    }
    // The call of the subagent carries the first prompt's id and is not placed
    // by it: its record does not name the tool call that started its run.
    let of_agent = export.of_request(TWO_PROMPTS_AGENT_CALL);
    assert_eq!(of_agent["prompt"]["value"], FIRST_PROMPT);
    assert_eq!(
        of_agent["work"],
        json!({"part": "outside", "reason": "run_start_not_carried"})
    );
    assert_eq!(
        of_agent["placed"]["stopped_at"],
        json!({"at": "start", "id": TWO_PROMPTS_AGENT})
    );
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

    // Both headers say what `work` and `placed` are, in the same sentences, and
    // keep their version.
    let sorted = case.sorted();
    for header in [&export.header, &sorted.header] {
        assert_eq!(header["v"], 2);
        assert!(
            header["conventions"]["work"]
                .as_str()
                .is_some_and(|text| text.starts_with("the part of report --by work")),
            "{header}"
        );
        assert!(
            header["conventions"]["placed"]
                .as_str()
                .is_some_and(|text| text.starts_with("the route the call was placed through")),
            "{header}"
        );
    }
    for name in ["work", "placed"] {
        assert_eq!(
            export.header["conventions"][name],
            sorted.header["conventions"][name]
        );
    }
}

#[test]
fn a_prompt_stamped_with_no_work_is_outside_on_its_lines_too() {
    let Some(case) = Case::new("lines_outside") else {
        return;
    };

    case.submit(FIRST_PROMPT);
    let export = assert_the_lines_add_up_to_report_by_work(&case);
    let first = export.of_main_prompt(FIRST_PROMPT);
    assert!(!first.is_empty());
    for line in first {
        assert_eq!(
            line["work"],
            json!({"part": "outside", "reason": "stamped_none"})
        );
    }
}

#[test]
fn a_ledger_no_hook_wrote_into_puts_each_call_of_the_main_run_with_a_prompt_id_outside_as_not_seen()
{
    let Some(case) = Case::new("lines_format_1") else {
        return;
    };
    // The import of the subagent's record wrote the start of its run and the
    // instruction its call answers, kinds of format 2 (ADR-109); no hook wrote.
    let marker: Value = serde_json::from_str(
        &fs::read_to_string(case.ledger.join("ledger.json")).expect("the marker is read"),
    )
    .expect("the marker is JSON");
    assert_eq!(marker["v"], 2);
    assert!(!case.ledger.join("prompts").exists());

    let export = case.export(&[]);
    assert_eq!(export.stderr, "");
    let mut with_a_prompt = 0;
    for line in &export.calls {
        if line["request_id"] == TWO_PROMPTS_AGENT_CALL {
            assert_eq!(
                line["work"],
                json!({"part": "outside", "reason": "run_start_not_carried"})
            );
        } else if line["prompt"]["value"].is_string() {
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

    // A ledger with none of the kinds that record a run's path, as one written
    // before them: every command reads it, and the call of the subagent, which
    // carries a prompt id, is outside as its run's start not seen (ADR-109).
    for kind in [
        "tool_call_ties",
        "tie_disputes",
        "transcript_tool_uses",
        "tool_use_disputes",
        "run_starts",
        "run_start_disputes",
        "call_instructions",
        "call_instruction_disputes",
    ] {
        let dir = case.ledger.join(kind);
        if dir.exists() {
            fs::remove_dir_all(&dir).expect("the directory is removed");
        }
    }
    let export = assert_the_lines_add_up_to_report_by_work(&case);
    let of_agent = export.of_request(TWO_PROMPTS_AGENT_CALL);
    assert_eq!(of_agent["prompt"]["value"], FIRST_PROMPT);
    assert_eq!(
        of_agent["work"],
        json!({"part": "outside", "reason": "run_start_not_seen"})
    );
    let report = case.by_work();
    assert_eq!(
        report["work"]["outside"]["run_reasons"]["run_start_not_seen"],
        1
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
    let first = export.of_main_prompt(FIRST_PROMPT);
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
    let first = export.of_main_prompt(FIRST_PROMPT);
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
    let first = export.of_main_prompt(FIRST_PROMPT);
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
    let first = export.of_main_prompt(FIRST_PROMPT);
    assert!(!first.is_empty());
    for line in first {
        assert_eq!(line["work"], json!({"part": "groups", "work": "issue-12"}));
    }
    let sorted = case.sorted();
    assert_eq!(sorted.stderr, "");
    assert_eq!(written_work(&sorted.stdout), written_work(&export.stdout));
}

/// The subagent of the records the tests of a subagent's path write, and the
/// run that sends it a message of its own.
const AGENT: &str = "a9000000000000001";
const OTHER_AGENT: &str = "a9000000000000002";
/// The tool call of the main run that starts [`AGENT`], made in the first
/// prompt, and the one that sends it a later instruction, made in the second.
const STARTED_BY: &str = "toolu_c9000000000000000000001";
const SENT_BY: &str = "toolu_c9000000000000000000002";
/// The calls of the main run, one in each prompt.
const MAIN_FIRST: &str = "req_c90200000000000000000001";
const MAIN_SECOND: &str = "req_c90200000000000000000002";
/// The calls of [`AGENT`]: one answering its opening instruction, one after a
/// tool's result that carries the second prompt's id, one answering the later
/// instruction, one answering the message of [`OTHER_AGENT`].
const OPENING: &str = "req_c90200000000000000000011";
const AFTER_RESULT: &str = "req_c90200000000000000000012";
const LATER: &str = "req_c90200000000000000000013";
const FROM_OTHER_RUN: &str = "req_c90200000000000000000014";
/// A response of the main run copied into the file of [`AGENT`]: it holds
/// [`STARTED_BY`], and no line its parent links reach carries a prompt id.
const COPIED: &str = "req_c90200000000000000000015";

/// The uuid of the line `n` of the records.
fn line_id(n: u32) -> String {
    format!("c9000000-0000-4000-8000-{n:012x}")
}

/// A user line `n` of the record of `agent` (none: the main run), with no
/// parent when `parent` is none, and the members `more`.
fn user_line(n: u32, parent: Option<u32>, agent: Option<&str>, more: Value) -> Value {
    let mut line = json!({
        "type": "user",
        "uuid": line_id(n),
        "parentUuid": parent.map(line_id),
        "sessionId": SESSION,
        "timestamp": "2026-12-02T05:00:00.000Z",
        "message": {"role": "user", "content": "placeholder"},
    });
    if let Some(agent) = agent {
        line["agentId"] = json!(agent);
        line["isSidechain"] = json!(true);
    }
    for (name, value) in more.as_object().expect("members") {
        line[name] = value.clone();
    }
    line
}

/// A response `request` of the record of `agent` (none: the main run), line
/// `n` after line `parent`, whose content is `content`.
fn response_line(n: u32, parent: u32, request: &str, agent: Option<&str>, content: Value) -> Value {
    let mut line = json!({
        "type": "assistant",
        "uuid": line_id(n),
        "parentUuid": line_id(parent),
        "sessionId": SESSION,
        "timestamp": "2026-12-02T05:00:01.000Z",
        "requestId": request,
        "message": {
            "id": format!("msg_{request}"),
            "model": "model-a",
            "role": "assistant",
            "content": content,
            "stop_reason": "end_turn",
            "usage": {"input_tokens": 1, "output_tokens": 2,
                      "cache_read_input_tokens": 3, "cache_creation_input_tokens": 4}
        }
    });
    if let Some(agent) = agent {
        line["agentId"] = json!(agent);
        line["isSidechain"] = json!(true);
    }
    line
}

/// One text block, as the content of a response.
fn text() -> Value {
    json!([{"type": "text", "text": "placeholder"}])
}

/// The records of a session whose main run starts [`AGENT`] in the first
/// prompt with the tool call [`STARTED_BY`], and in the second sends a
/// message to `to` with the tool call [`SENT_BY`]; and the record of
/// [`AGENT`], whose meta file names [`STARTED_BY`]. The lines are written in
/// `order` (a permutation of the agent's lines, by their place in the list
/// below), which must not change any place: places are decided by the links of
/// the lines, never by their order.
fn subagent_records(to: &str, order: &[usize]) -> Vec<(String, String)> {
    let main = [
        user_line(1, None, None, json!({"promptId": FIRST_PROMPT})),
        response_line(
            2,
            1,
            MAIN_FIRST,
            None,
            json!([{"type": "tool_use", "id": STARTED_BY, "name": "Agent",
                    "input": {"description": "placeholder", "prompt": "placeholder"}}]),
        ),
        user_line(3, Some(2), None, json!({"promptId": SECOND_PROMPT})),
        response_line(
            4,
            3,
            MAIN_SECOND,
            None,
            json!([{"type": "tool_use", "id": SENT_BY, "name": "SendMessage",
                    "input": {"to": to, "message": "placeholder"}}]),
        ),
    ];
    let agent = Some(AGENT);
    let of_agent = [
        // The opening instruction: the user line with no parent.
        user_line(11, None, agent, json!({"promptId": FIRST_PROMPT})),
        response_line(12, 11, OPENING, agent, text()),
        // A tool's result, written while the main run was in the second prompt:
        // no instruction, so the call after it still answers the opening.
        user_line(
            13,
            Some(12),
            agent,
            json!({"promptId": SECOND_PROMPT,
                   "message": {"role": "user", "content": [
                       {"type": "tool_result", "tool_use_id": "toolu_c9000000000000000000003",
                        "content": "placeholder"}]}}),
        ),
        response_line(14, 13, AFTER_RESULT, agent, text()),
        // The later instruction of the main run.
        user_line(
            15,
            Some(14),
            agent,
            json!({"isMeta": true, "origin": {"kind": "coordinator"}, "promptId": SECOND_PROMPT}),
        ),
        response_line(16, 15, LATER, agent, text()),
        // A message of another run.
        user_line(
            17,
            Some(16),
            agent,
            json!({"isMeta": true, "origin": {"kind": "peer", "from": OTHER_AGENT},
                   "promptId": SECOND_PROMPT}),
        ),
        response_line(18, 17, FROM_OTHER_RUN, agent, text()),
    ];
    let jsonl = |lines: Vec<&Value>| {
        lines
            .iter()
            .map(|line| format!("{line}\n"))
            .collect::<String>()
    };
    vec![
        (format!("{SESSION}.jsonl"), jsonl(main.iter().collect())),
        (
            format!("{SESSION}/subagents/agent-{AGENT}.jsonl"),
            jsonl(order.iter().map(|at| &of_agent[*at]).collect()),
        ),
        (
            format!("{SESSION}/subagents/agent-{AGENT}.meta.json"),
            json!({"agentType": "general-purpose", "description": "placeholder",
                   "toolUseId": STARTED_BY})
            .to_string(),
        ),
    ]
}

/// The lines of the agent in the order of the list.
const IN_ORDER: [usize; 8] = [0, 1, 2, 3, 4, 5, 6, 7];

/// A ledger of [`subagent_records`] with the first prompt submitted in the
/// work `w-first` and the second in `w-second`.
fn subagent_case(name: &str, to: &str, order: &[usize]) -> Option<Case> {
    let case = Case::of_records(name, &subagent_records(to, order))?;
    case.json(&["work", "start", "w-first", "--session", SESSION]);
    case.submit(FIRST_PROMPT);
    case.json(&["work", "stop", "--session", SESSION]);
    case.json(&["work", "start", "w-second", "--session", SESSION]);
    case.submit(SECOND_PROMPT);
    Some(case)
}

/// The text of `report --by work` says, among the calls outside any work, the
/// calls and the runs of each of the 18 reasons a subagent's route stopped for,
/// 0 included, with `stopped` among them as `reason 1`, and the calls of
/// `no_prompt` under their heading.
fn assert_the_text_of_the_outside_parts(case: &Case, stopped: Option<&str>, no_prompt: u64) {
    let text = case.run(&["report", "--by", "work"], &[], b"");
    assert_eq!(text.code, Some(0), "{}", text.stderr);
    let lines: Vec<&str> = text.stdout.lines().collect();
    let words_after = |prefix: &str| -> Vec<String> {
        let line = lines
            .iter()
            .find_map(|line| line.strip_prefix(prefix))
            .unwrap_or_else(|| panic!("no line {prefix:?}: {}", text.stdout));
        line.split(", ").map(str::to_owned).collect()
    };
    for prefix in [
        "  calls of a subagent's run whose route reached no prompt, by reason: ",
        "  runs by reason: ",
    ] {
        let words = words_after(prefix);
        assert_eq!(words.len(), 18, "{words:?}");
        assert!(
            words.contains(&"run_start_not_seen 0".to_owned()),
            "{words:?}"
        );
        if let Some(stopped) = stopped {
            assert!(words.contains(&format!("{stopped} 1")), "{words:?}");
        }
    }
    let heading = lines
        .iter()
        .position(|line| {
            *line
                == "no prompt id: calls placed as calls of a main run; the work of these calls is \
                    not observed"
        })
        .unwrap_or_else(|| panic!("no heading of no_prompt: {}", text.stdout));
    assert_eq!(lines[heading + 1], format!("  calls: {no_prompt}"));
}

/// The `placed` of a call placed through the start of [`AGENT`] by
/// [`STARTED_BY`] in the first prompt, named by `from`.
fn placed_by_start(from: &str) -> String {
    format!(
        r#"{{"steps":[{{"step":"start","run":"{AGENT}","started_by":"{STARTED_BY}","started_in":{{"kind":"main"}}}}],"end":"tool_call","prompt":"{FIRST_PROMPT}","reached_through":"{STARTED_BY}","prompt_from":"{from}","instructed_by":null,"stopped_at":null}}"#
    )
}

#[test]
fn a_subagents_calls_are_in_the_work_of_the_instruction_they_answer() {
    let Some(case) = subagent_case("subagent_placed", AGENT, &IN_ORDER) else {
        return;
    };

    let export = assert_the_lines_add_up_to_report_by_work(&case);
    let work = |request: &str| export.of_request(request)["work"].clone();
    let groups = |id: &str| json!({"part": "groups", "work": id});
    // The main run's calls, by their own prompt ids.
    assert_eq!(work(MAIN_FIRST), groups("w-first"));
    assert_eq!(work(MAIN_SECOND), groups("w-second"));
    // The calls answering the opening instruction are in the work of the tool
    // call that started the run, even the one that carries the second prompt's
    // id (REQ-9, ADR-109).
    assert_eq!(work(OPENING), groups("w-first"));
    assert_eq!(work(AFTER_RESULT), groups("w-first"));
    assert_eq!(
        export.of_request(AFTER_RESULT)["prompt"]["value"],
        SECOND_PROMPT
    );
    // The call answering the later instruction is in the work of the prompt
    // whose tool call sent it.
    assert_eq!(work(LATER), groups("w-second"));
    // The call answering another run's message is in none, and says why.
    assert_eq!(
        work(FROM_OTHER_RUN),
        json!({"part": "outside", "reason": "instruction_from_run"})
    );

    // The path of each, as its bytes are written.
    let placed = written_member(&export.stdout, "placed");
    assert_eq!(placed[OPENING], placed_by_start("transcript"));
    assert_eq!(placed[AFTER_RESULT], placed_by_start("transcript"));
    assert_eq!(
        placed[LATER],
        format!(
            r#"{{"steps":[],"end":"instruction","prompt":"{SECOND_PROMPT}","reached_through":null,"prompt_from":null,"instructed_by":["{SENT_BY}"],"stopped_at":null}}"#
        )
    );
    assert_eq!(
        placed[FROM_OTHER_RUN],
        format!(
            r#"{{"steps":[],"end":"stopped","prompt":null,"reached_through":null,"prompt_from":null,"instructed_by":null,"stopped_at":{{"at":"instruction","id":"{OTHER_AGENT}"}}}}"#
        )
    );
    assert_eq!(
        placed[MAIN_FIRST],
        format!(
            r#"{{"steps":[],"end":"own_prompt","prompt":"{FIRST_PROMPT}","reached_through":null,"prompt_from":null,"instructed_by":null,"stopped_at":null}}"#
        )
    );

    // `report --by work` counts the prompts the calls were placed by.
    let report = case.by_work();
    let group = |id: &str| {
        report["work"]["groups"]
            .as_array()
            .expect("a list")
            .iter()
            .find(|group| group["work"] == id)
            .unwrap_or_else(|| panic!("no group {id}: {report}"))
            .clone()
    };
    assert_eq!(group("w-first")["calls"], 3);
    assert_eq!(group("w-first")["prompts"], 1);
    assert_eq!(group("w-second")["calls"], 2);
    assert_eq!(group("w-second")["prompts"], 1);
    let outside = &report["work"]["outside"];
    assert_eq!(outside["calls"], 1);
    assert_eq!(outside["run_reasons"]["instruction_from_run"], 1);
    assert_eq!(outside["runs"]["instruction_from_run"], 1);
    assert_eq!(report["work"]["no_prompt"]["calls"], 0);
    assert_the_text_of_the_outside_parts(&case, Some("instruction_from_run"), 0);

    // The order of the lines in the record changes no place.
    let Some(reordered) = subagent_case(
        "subagent_placed_reordered",
        AGENT,
        &[6, 7, 4, 5, 2, 3, 0, 1],
    ) else {
        return;
    };
    let again = assert_the_lines_add_up_to_report_by_work(&reordered);
    assert_eq!(
        written_member(&again.stdout, "placed"),
        written_member(&export.stdout, "placed")
    );
    assert_eq!(written_work(&again.stdout), written_work(&export.stdout));
}

#[test]
fn a_later_instruction_no_tool_call_of_the_main_run_sent_is_not_placed() {
    // The main run's message went to another agent: no tool call of the main
    // run sent the later instruction to this one.
    let Some(case) = subagent_case("subagent_not_confirmed", OTHER_AGENT, &IN_ORDER) else {
        return;
    };

    let export = assert_the_lines_add_up_to_report_by_work(&case);
    let later = export.of_request(LATER);
    assert_eq!(
        later["work"],
        json!({"part": "outside", "reason": "instruction_not_confirmed"})
    );
    assert_eq!(
        later["placed"]["stopped_at"],
        json!({"at": "instruction", "id": AGENT})
    );
    // It is not placed by the prompt id it carries, nor by the tool call that
    // started its run.
    assert_eq!(later["prompt"]["value"], SECOND_PROMPT);
    assert_eq!(later["placed"]["prompt"], Value::Null);
    assert_eq!(
        export.of_request(OPENING)["work"],
        json!({"part": "groups", "work": "w-first"})
    );
}

#[test]
fn a_copied_response_of_the_main_run_with_no_prompt_id_is_in_no_prompt() {
    let main = [
        user_line(1, None, None, json!({"promptId": FIRST_PROMPT})),
        response_line(
            2,
            1,
            MAIN_FIRST,
            None,
            json!([{"type": "tool_use", "id": STARTED_BY, "name": "Agent",
                    "input": {"description": "placeholder", "prompt": "placeholder"}}]),
        ),
    ];
    let agent = Some(AGENT);
    let of_agent = [
        // The copy: a top line with no prompt id, and a response holding the
        // starting `tool_use`, written as the agent's.
        user_line(31, None, agent, json!({})),
        response_line(
            32,
            31,
            COPIED,
            agent,
            json!([{"type": "tool_use", "id": STARTED_BY, "name": "Agent",
                    "input": {"description": "placeholder", "prompt": "placeholder"}}]),
        ),
        // The run's opening instruction: the result of that `tool_use`.
        user_line(
            33,
            Some(32),
            agent,
            json!({"promptId": FIRST_PROMPT,
                   "message": {"role": "user", "content": [
                       {"type": "tool_result", "tool_use_id": STARTED_BY,
                        "content": "placeholder"}]}}),
        ),
        response_line(34, 33, OPENING, agent, text()),
    ];
    let jsonl = |lines: &[Value]| {
        lines
            .iter()
            .map(|line| format!("{line}\n"))
            .collect::<String>()
    };
    let records = vec![
        (format!("{SESSION}.jsonl"), jsonl(&main)),
        (
            format!("{SESSION}/subagents/agent-{AGENT}.jsonl"),
            jsonl(&of_agent),
        ),
        (
            format!("{SESSION}/subagents/agent-{AGENT}.meta.json"),
            json!({"agentType": "general-purpose", "description": "placeholder",
                   "toolUseId": STARTED_BY})
            .to_string(),
        ),
    ];
    let Some(case) = Case::of_records("subagent_copied_no_prompt", &records) else {
        return;
    };
    case.json(&["work", "start", "w-first", "--session", SESSION]);
    case.submit(FIRST_PROMPT);

    let export = assert_the_lines_add_up_to_report_by_work(&case);
    // The copy is a line of the subagent's run, placed as a call of the main
    // run that started it: by its own prompt id, and it carries none.
    let copied = export.of_request(COPIED);
    assert_eq!(copied["run"]["kind"], "agent");
    assert_eq!(
        copied["work"],
        json!({"part": "no_prompt", "reason": "transcript_carried_none"})
    );
    let placed = written_member(&export.stdout, "placed");
    assert_eq!(
        placed[COPIED],
        format!(
            r#"{{"steps":[{{"step":"copied","run":"{AGENT}","starter":{{"kind":"main"}}}}],"end":"no_prompt","prompt":null,"reached_through":null,"prompt_from":null,"instructed_by":null,"stopped_at":null}}"#
        )
    );
    // The run's own call answers its opening instruction.
    assert_eq!(
        export.of_request(OPENING)["work"],
        json!({"part": "groups", "work": "w-first"})
    );
    assert_eq!(case.by_work()["work"]["no_prompt"]["calls"], 1);
    assert_the_text_of_the_outside_parts(&case, None, 1);
}

#[test]
fn the_hooks_record_of_the_tool_call_that_started_a_run_is_read_with_the_transcripts() {
    // The hook's record names the same prompt as the transcript's: both.
    let Some(case) = subagent_case("subagent_tie_agrees", AGENT, &IN_ORDER) else {
        return;
    };
    case.before_tool(
        "Agent",
        STARTED_BY,
        FIRST_PROMPT,
        json!({"description": "placeholder", "prompt": "placeholder"}),
    );
    // The record holds ids and words, and nothing of the tool's input.
    let ties = files_under(&case.ledger.join("tool_call_ties"));
    assert_eq!(ties.len(), 1, "{ties:?}");
    let tie = fs::read_to_string(&ties[0]).expect("the tie is read");
    assert!(!tie.contains("placeholder"), "{tie}");

    let export = assert_the_lines_add_up_to_report_by_work(&case);
    let placed = written_member(&export.stdout, "placed");
    assert_eq!(placed[OPENING], placed_by_start("both"));
    assert_eq!(
        export.of_request(OPENING)["work"],
        json!({"part": "groups", "work": "w-first"})
    );

    // The hook's record names another prompt than the transcript's: neither is
    // chosen, and the calls answering the opening instruction are in no work.
    let Some(case) = subagent_case("subagent_tie_disagrees", AGENT, &IN_ORDER) else {
        return;
    };
    case.before_tool(
        "Agent",
        STARTED_BY,
        SECOND_PROMPT,
        json!({"description": "placeholder", "prompt": "placeholder"}),
    );
    let export = assert_the_lines_add_up_to_report_by_work(&case);
    let placed = written_member(&export.stdout, "placed");
    for request in [OPENING, AFTER_RESULT] {
        assert_eq!(
            export.of_request(request)["work"],
            json!({"part": "outside", "reason": "tool_call_prompts_disagree"})
        );
        assert_eq!(
            placed[request],
            format!(
                r#"{{"steps":[{{"step":"start","run":"{AGENT}","started_by":"{STARTED_BY}","started_in":{{"kind":"main"}}}}],"end":"stopped","prompt":null,"reached_through":null,"prompt_from":null,"instructed_by":null,"stopped_at":{{"at":"tool_call","id":"{STARTED_BY}"}}}}"#
            )
        );
    }
    // The later instruction is not placed through that tool call: still in the
    // work of the prompt that sent it.
    assert_eq!(
        export.of_request(LATER)["work"],
        json!({"part": "groups", "work": "w-second"})
    );
    let report = case.by_work();
    assert_eq!(
        report["work"]["outside"]["run_reasons"]["tool_call_prompts_disagree"],
        2
    );
    assert_eq!(
        report["work"]["outside"]["runs"]["tool_call_prompts_disagree"],
        1
    );
}
