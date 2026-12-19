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
        self.before_tool_in(None, tool, tool_use_id, prompt, input);
    }

    /// Like [`Case::before_tool`], for a call of the run of the subagent
    /// `agent` when one is given.
    fn before_tool_in(
        &self,
        agent: Option<&str>,
        tool: &str,
        tool_use_id: &str,
        prompt: &str,
        input: Value,
    ) {
        let mut hook_input = json!({
            "hook_event_name": "PreToolUse",
            "session_id": SESSION,
            "prompt_id": prompt,
            "tool_name": tool,
            "tool_use_id": tool_use_id,
            "tool_input": input,
            "cwd": self.root.to_str().expect("a text path"),
        });
        if let Some(agent) = agent {
            hook_input["agent_id"] = json!(agent);
        }
        let hook_input = hook_input.to_string();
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

    /// Calls the tool `tool` of tokenprobe's server with `arguments`, as the
    /// tool call `call` of the main run made in `prompt` (ADR-112): the hook
    /// before the call keeps its records, then `tokenprobe mcp` answers the
    /// call, which it does without an error.
    fn by_tool(&self, tool: &str, call: &str, prompt: &str, arguments: Value) {
        let answer = self.tool_answer(None, tool, call, prompt, arguments);
        assert_eq!(answer["result"]["isError"], json!(false), "{answer}");
    }

    /// Like [`Case::by_tool`], as a call of the run of the subagent `agent`
    /// when one is given: the answer of JSON-RPC, whatever it is.
    fn tool_answer(
        &self,
        agent: Option<&str>,
        tool: &str,
        call: &str,
        prompt: &str,
        arguments: Value,
    ) -> Value {
        self.before_tool_in(
            agent,
            &format!("mcp__tokenprobe__{tool}"),
            call,
            prompt,
            json!({}),
        );
        let request = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": tool,
                "arguments": arguments,
                "_meta": {"claudecode/toolUseId": call}
            }
        });
        let run = self.run(&["mcp"], &[], format!("{request}\n").as_bytes());
        assert_eq!(run.code, Some(0), "{}", run.stderr);
        serde_json::from_str(run.stdout.trim_end()).expect("one answer of JSON-RPC")
    }

    /// `work place --stdin --writer <writer>` with the JSON lines `lines` on
    /// standard input: the exit code, the lines of standard output as values,
    /// and standard error.
    fn place_stdin(&self, writer: &str, lines: &[Value]) -> (Option<i32>, Vec<Value>, String) {
        let input: String = lines.iter().map(|line| format!("{line}\n")).collect();
        let run = self.run(
            &["work", "place", "--stdin", "--writer", writer],
            &[],
            input.as_bytes(),
        );
        let values = run
            .stdout
            .lines()
            .map(|line| serde_json::from_str(line).expect("a line is one JSON value"))
            .collect();
        (run.code, values, run.stderr)
    }

    /// Every file of the kind `kind` the ledger holds; none when it has none.
    fn files_of(&self, kind: &str) -> Vec<PathBuf> {
        let dir = self.ledger.join(kind);
        if dir.exists() {
            files_under(&dir)
        } else {
            Vec::new()
        }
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

/// The members of a line's `placed`, in the order written (ADR-109, ADR-110,
/// ADR-112).
const PLACED_MEMBERS: [&str; 9] = [
    "steps",
    "end",
    "prompt",
    "reached_through",
    "prompt_from",
    "instructed_by",
    "stopped_at",
    "marks",
    "late",
];

/// The place of the call of `line` without work placements: `placed.late.base`
/// when a placement holds over it, else the line's `work` (ADR-110).
fn base_work(line: &Value) -> &Value {
    let late = &line["placed"]["late"];
    if late.is_null() {
        &line["work"]
    } else {
        &late["base"]
    }
}

/// Checks that the `placed` of `line` has every member and no other, that its
/// `late` has the members of a placement that holds or of a broken chain, and
/// that its end is the one the place without placements names: a prompt
/// reached for `groups` and for the reasons of a prompt in no work, a stop for
/// the reasons of a run's path, and `no_prompt` for `no_prompt`. `run_reason`
/// says whether the reason of that place is one of the reasons of a run's
/// path. The order the members are written in is checked on the bytes, by
/// `written_member_names`.
fn assert_placed(line: &Value, run_reason: bool) {
    let placed = &line["placed"];
    let mut members = PLACED_MEMBERS.to_vec();
    members.sort_unstable();
    assert_eq!(member_names(placed), members, "{line}");
    let late = &placed["late"];
    if !late.is_null() {
        let names = member_names(late);
        assert!(
            names
                == [
                    "base",
                    "batch",
                    "key",
                    "method",
                    "placed_at",
                    "subject",
                    "writer"
                ]
                || names == ["base", "broken", "subject"],
            "{line}"
        );
    }
    let end = placed["end"].as_str().expect("an end");
    match base_work(line)["part"].as_str() {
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
/// `placed` for the same call. The export stops at nothing, and its standard
/// error holds no notice but the one of the files a place is decided from, when
/// any could not be read. Gives the lines of the export.
fn assert_the_lines_add_up_to_report_by_work(case: &Case) -> Lines {
    let report = case.by_work();
    let by_prompt = case.json(&["report", "--by", "prompt"]);
    let export = case.export(&[]);
    match export.end["place_damaged_files"]["count"]
        .as_u64()
        .expect("a count")
    {
        0 => assert_eq!(export.stderr, ""),
        number => {
            let files = if number == 1 { "file" } else { "files" };
            let notice = format!(
                "tokenprobe: notice: {number} {files} of the ledger a place is decided from \
                 could not be read: "
            );
            assert_eq!(export.stderr.lines().count(), 1, "{}", export.stderr);
            assert!(export.stderr.starts_with(&notice), "{}", export.stderr);
        }
    }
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

    // A group's calls are compared tie by tie, and the parts of its record by
    // what put them there: the two ties are never one figure (ADR-110).
    let mut groups: BTreeMap<(String, String), Figures> = BTreeMap::new();
    let mut record_by: BTreeMap<(String, String), Figures> = BTreeMap::new();
    let mut outside = Figures::default();
    let mut no_prompt = Figures::default();
    let mut outside_reasons: BTreeMap<String, u64> = BTreeMap::new();
    let mut run_reasons: BTreeMap<String, u64> = BTreeMap::new();
    let mut runs: BTreeMap<String, std::collections::BTreeSet<(String, String)>> = BTreeMap::new();
    let mut placed_none: BTreeMap<String, u64> = BTreeMap::new();
    let mut placement_broken: BTreeMap<String, u64> = BTreeMap::new();
    let mut no_prompt_reasons: BTreeMap<String, u64> = BTreeMap::new();
    for line in &export.calls {
        let work = &line["work"];
        let reason = || work["reason"].as_str().expect("a reason").to_owned();
        let base = base_work(line);
        let run_reason = base["part"] == "outside"
            && base["reason"]
                .as_str()
                .is_some_and(|word| run_words.contains_key(word));
        match work["part"].as_str() {
            Some("groups") => {
                let id = work["work"].as_str().expect("a work id").to_owned();
                let tie = work["tie"].as_str().expect("a tie").to_owned();
                let by = match work["by"].as_str() {
                    Some(by @ ("stamp" | "tool_mark")) => {
                        assert_eq!(member_names(work), ["by", "part", "tie", "work"], "{line}");
                        assert_eq!(tie, "record", "{line}");
                        assert!(line["placed"]["late"].is_null(), "{line}");
                        // A call is put in work by a tool's mark only when a
                        // mark of a tool reaches the prompt of its route.
                        if by == "tool_mark" {
                            assert_ne!(line["placed"]["marks"], json!([]), "{line}");
                        }
                        by.to_owned()
                    }
                    Some("placement") => {
                        assert_eq!(
                            member_names(work),
                            ["basis", "by", "part", "tie", "work"],
                            "{line}"
                        );
                        let basis = work["basis"].as_str().expect("a basis").to_owned();
                        // Only a placement of basis estimate is summed in
                        // the estimate.
                        assert_eq!(tie == "estimate", basis == "estimate", "{line}");
                        assert!(line["placed"]["late"]["writer"].is_string(), "{line}");
                        basis
                    }
                    other => panic!("{other:?} is not what puts a call in work: {line}"),
                };
                if tie == "record" {
                    record_by.entry((id.clone(), by)).or_default().add(line);
                }
                groups.entry((id, tie)).or_default().add(line);
            }
            Some("outside") if reason() == "placed_none" => {
                assert_eq!(member_names(work), ["basis", "part", "reason"], "{line}");
                outside.add(line);
                let basis = work["basis"].as_str().expect("a basis").to_owned();
                *placed_none.entry(basis).or_insert(0) += 1;
            }
            Some("outside") if reason() == "placement_broken" => {
                assert_eq!(member_names(work), ["part", "reason", "subject"], "{line}");
                assert!(line["placed"]["late"]["broken"].is_string(), "{line}");
                outside.add(line);
                let subject = work["subject"].as_str().expect("a subject").to_owned();
                *placement_broken.entry(subject).or_insert(0) += 1;
            }
            Some("outside") => {
                assert_eq!(member_names(work), ["part", "reason"], "{line}");
                assert!(line["placed"]["late"].is_null(), "{line}");
                outside.add(line);
                let word = reason();
                if run_words.contains_key(&word) {
                    // Only a call of a subagent's run has a route that can stop.
                    assert_eq!(line["run"]["kind"], "agent", "{line}");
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
    // The four parts of the calls outside add up to them (ADR-110).
    assert_eq!(
        counted(&outside_reasons)
            + counted(&run_reasons)
            + counted(&placed_none)
            + counted(&placement_broken),
        report["work"]["outside"]["calls"]
            .as_u64()
            .expect("a count")
    );
    assert_reasons(
        placed_none,
        &report["work"]["outside"]["placed_none"]["calls"],
    );
    assert_reasons(
        placement_broken,
        &report["work"]["outside"]["placement_broken"]["calls"],
    );
    let run_counts: BTreeMap<String, u64> = runs
        .into_iter()
        .map(|(word, runs)| (word, u64::try_from(runs.len()).expect("a count")))
        .collect();
    assert_reasons(run_reasons, &report["work"]["outside"]["run_reasons"]);
    assert_reasons(run_counts, &report["work"]["outside"]["runs"]);

    // Each tie of a group, and each part of its record, is the sum of its
    // lines; a tie or part with no call is written with 0 and has no line.
    let mut reported: BTreeMap<(String, String), Figures> = BTreeMap::new();
    let mut reported_by: BTreeMap<(String, String), Figures> = BTreeMap::new();
    for group in report["work"]["groups"].as_array().expect("a list") {
        let id = group["work"].as_str().expect("a work id").to_owned();
        // No figure of a group adds the record and the estimate (REQ-4).
        assert_eq!(group.get("calls"), None, "{group}");
        assert_eq!(group.get("tokens"), None, "{group}");
        let mut by_calls = 0;
        for (by, block) in group["record"]["by"].as_object().expect("the parts") {
            let figures = Figures::of_block(block);
            by_calls += figures.calls;
            if figures.calls > 0 {
                reported_by.insert((id.clone(), by.clone()), figures);
            }
        }
        assert_eq!(
            member_names(&group["record"]["by"]),
            ["stamp", "stated", "test", "tool_mark"],
            "{group}"
        );
        assert_eq!(Value::from(by_calls), group["record"]["calls"], "{group}");
        for tie in ["record", "estimate"] {
            let figures = Figures::of_block(&group[tie]);
            if figures.calls > 0 {
                reported.insert((id.clone(), tie.to_owned()), figures);
            }
        }
    }
    assert_eq!(groups, reported);
    assert_eq!(record_by, reported_by);
    assert_eq!(outside, Figures::of_block(&report["work"]["outside"]));
    assert_eq!(no_prompt, Figures::of_block(&report["work"]["no_prompt"]));
    assert_reasons(outside_reasons, &report["work"]["outside"]["reasons"]);
    // The path that carried no prompt id, as `report --by prompt` counts it.
    assert_reasons(
        no_prompt_reasons,
        &by_prompt["prompts"]["outside"]["reasons"],
    );

    // The sorted entries write the same bytes for the same call, and the same
    // notice as the export, or none when the export has none.
    let sorted = case.sorted();
    assert_eq!(sorted.stderr, export.stderr);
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
/// groups (their record and their estimate), outside every piece of work, and
/// without a prompt id.
fn parts(report: &Value) -> (u64, u64, u64) {
    let count = |value: &Value| value.as_u64().expect("a count");
    let in_groups = report["work"]["groups"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|group| count(&group["record"]["calls"]) + count(&group["estimate"]["calls"]))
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
    assert_eq!(group["record"]["calls"], first);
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
    // parts add up to the totals, which are the fixture's own figures. A group
    // has no figure of its own: its two ties are (ADR-110).
    let blocks = [
        &group["record"],
        &group["estimate"],
        outside,
        &report["work"]["no_prompt"],
    ];
    for kind in ["input", "output", "cache_read", "cache_write", "total"] {
        // A block with no `tokens` member is a wrong shape, never a 0.
        let of = |block: &Value| {
            let tokens = block.get("tokens").unwrap_or_else(|| panic!("{block}"));
            tokens["value"][kind].as_u64().unwrap_or(0)
        };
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
    assert_eq!(
        groups[0]["record"]["calls"],
        case.main_calls_of_prompt(FIRST_PROMPT)
    );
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
    assert_eq!(
        groups[0]["record"]["calls"],
        case.main_calls_of_prompt(FIRST_PROMPT)
    );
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
        assert_eq!(
            line["work"],
            json!({"part": "groups", "tie": "record", "by": "stamp", "work":"issue-12"})
        );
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
        assert_eq!(
            line["work"],
            json!({"part": "groups", "tie": "record", "by": "stamp", "work":"task-9"})
        );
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

    let notice = "1 file of the ledger a place is decided from could not be read";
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
    let notice = "1 file of the ledger a place is decided from could not be read";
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
        assert_eq!(
            line["work"],
            json!({"part": "groups", "tie": "record", "by": "stamp", "work":"issue-12"})
        );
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
    assert_eq!(
        group["record"]["calls"],
        u64::try_from(first.len()).expect("a count")
    );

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
        assert_eq!(
            line["work"],
            json!({"part": "groups", "tie": "record", "by": "stamp", "work":"issue-12"})
        );
    }
    let sorted = case.sorted();
    assert_eq!(sorted.stderr, "");
    assert_eq!(written_work(&sorted.stdout), written_work(&export.stdout));
}

/// The tool call of tokenprobe's tools that marks work inside the second
/// prompt of the fixture `two_prompts`.
const TOOL_MARK_CALL: &str = "toolu_c7000000000000000000091";

/// ADR-112: a ledger of a command's marks and of a tool's mark. The first
/// prompt is in the work the command started, by its stamp; the second,
/// submitted after the command stopped that work, is in the work a tool's mark
/// made inside it started, every call of its main run, by `tool_mark`. The
/// lines of each part add up to that part of `report --by work`, the parts of
/// a group's record by what put the calls there included.
#[test]
fn the_lines_add_up_to_report_by_work_with_a_commands_mark_and_a_tools_mark() {
    let Some(case) = Case::new("command_and_tool_marks") else {
        return;
    };
    case.json(&["work", "start", "by-command", "--session", SESSION]);
    case.submit(FIRST_PROMPT);
    case.json(&["work", "stop", "--session", SESSION]);
    case.submit(SECOND_PROMPT);
    case.by_tool(
        "work_start",
        TOOL_MARK_CALL,
        SECOND_PROMPT,
        json!({ "id": "by-tool" }),
    );

    let first = case.main_calls_of_prompt(FIRST_PROMPT);
    let second = case.main_calls_of_prompt(SECOND_PROMPT);
    assert!(first > 0 && second > 0, "{first} {second}");
    let report = case.by_work();
    let command = group_of(&report, "by-command");
    assert_eq!(command["record"]["calls"], first, "{report}");
    assert_eq!(command["record"]["by"]["stamp"]["calls"], first, "{report}");
    assert_eq!(command["record"]["by"]["tool_mark"]["calls"], 0, "{report}");
    let tool = group_of(&report, "by-tool");
    assert_eq!(tool["open"], true, "{report}");
    assert_eq!(tool["record"]["calls"], second, "{report}");
    assert_eq!(
        tool["record"]["by"]["tool_mark"]["calls"], second,
        "{report}"
    );
    assert_eq!(tool["record"]["by"]["stamp"]["calls"], 0, "{report}");
    // The second prompt is no longer outside for its stamp of no work, and the
    // tool's mark reached its prompt.
    assert_eq!(
        report["work"]["outside"]["reasons"]["stamped_none"], 0,
        "{report}"
    );
    for (reason, count) in report["work"]["findings"]["tool_marks_unplaced"]
        .as_object()
        .expect("the reasons")
    {
        assert_eq!(count, 0, "{reason}");
    }

    let export = assert_the_lines_add_up_to_report_by_work(&case);
    for line in export.of_main_prompt(FIRST_PROMPT) {
        assert_eq!(line["work"], stamped_in("by-command"), "{line}");
        assert_eq!(line["placed"]["marks"], json!([]), "{line}");
    }
    let lines = export.of_main_prompt(SECOND_PROMPT);
    assert_eq!(u64::try_from(lines.len()).expect("a count"), second);
    for line in lines {
        assert_eq!(
            line["work"],
            json!({"part": "groups", "work": "by-tool", "tie": "record", "by": "tool_mark"}),
            "{line}"
        );
        assert_eq!(
            line["placed"]["marks"],
            json!([{"call": TOOL_MARK_CALL, "says": "start", "work": "by-tool"}]),
            "{line}"
        );
    }
}

/// The keys of the marks a source `tool_mark` names in an item of `named`,
/// each checked to be the hexadecimal text of a key.
fn named_mark_keys(named: &Value) -> Vec<String> {
    let keys: Vec<String> = named["marks"]
        .as_array()
        .expect("the keys of the marks")
        .iter()
        .map(|key| key.as_str().expect("a key is a text").to_owned())
        .collect();
    for key in &keys {
        assert!(
            !key.is_empty() && key.chars().all(|c| c.is_ascii_hexdigit()),
            "{key}"
        );
    }
    keys
}

/// ADR-112: the stamp names the work a command started, and a tool's mark made
/// inside the same prompt names other work. The prompt is in neither, for
/// `marks_disagree`, and `findings.disagreements` lists it with its reason and
/// what each source named: the stamp's source by its word, the tool's mark by
/// `tool_mark` and the key of the mark.
#[test]
fn a_stamp_and_a_tools_mark_that_name_different_work_put_the_prompt_outside_with_both() {
    let Some(case) = Case::new("stamp_and_tool_mark_disagree") else {
        return;
    };
    case.submit(FIRST_PROMPT);
    case.json(&["work", "start", "by-command", "--session", SESSION]);
    case.submit(SECOND_PROMPT);
    case.by_tool(
        "work_start",
        TOOL_MARK_CALL,
        SECOND_PROMPT,
        json!({ "id": "by-tool" }),
    );

    let report = case.by_work();
    let second = case.calls_of_prompt(SECOND_PROMPT);
    assert!(second > 0);
    assert_eq!(
        report["work"]["outside"]["reasons"]["marks_disagree"], second,
        "{report}"
    );
    assert_eq!(
        report["work"]["outside"]["reasons"]["sources_disagree"], 0,
        "{report}"
    );
    let disagreements = report["work"]["findings"]["disagreements"]
        .as_array()
        .expect("a list");
    assert_eq!(disagreements.len(), 1, "{report}");
    let disagreement = &disagreements[0];
    assert_eq!(disagreement["session"], SESSION);
    assert_eq!(disagreement["prompt"], SECOND_PROMPT);
    assert_eq!(disagreement["reason"], "marks_disagree");
    let named = disagreement["named"].as_array().expect("a list");
    assert_eq!(named.len(), 2, "{disagreement}");
    assert_eq!(
        named[0],
        json!({"work": "by-command", "from": ["session_scope"]}),
        "{disagreement}"
    );
    assert_eq!(named[1]["work"], "by-tool", "{disagreement}");
    assert_eq!(named[1]["from"], json!(["tool_mark"]), "{disagreement}");
    assert_eq!(named_mark_keys(&named[1]).len(), 1, "{disagreement}");
    assert_eq!(
        report["work"]["findings"]["held_back"],
        json!([]),
        "{report}"
    );
    assert_the_lines_add_up_to_report_by_work(&case);
}

/// A variable of the work that is not an id: the stamp does not decide.
const NOT_AN_ID: &str = "two\twords";

/// ADR-112: the stamp of the prompt did not decide (`stamp_undecided`) and a
/// tool's mark made inside it named work. The prompt keeps the stamp's reason,
/// and `findings.held_back` lists the work the mark named.
#[test]
fn the_work_a_tools_mark_names_in_a_prompt_whose_stamp_did_not_decide_is_held_back() {
    let Some(case) = Case::new("tool_mark_held_back") else {
        return;
    };
    case.submit(FIRST_PROMPT);
    case.submit_in(&case.root, SECOND_PROMPT, &[("TOKENPROBE_WORK", NOT_AN_ID)]);
    case.by_tool(
        "work_start",
        TOOL_MARK_CALL,
        SECOND_PROMPT,
        json!({ "id": "held" }),
    );

    let report = case.by_work();
    let second = case.calls_of_prompt(SECOND_PROMPT);
    assert!(second > 0);
    assert_eq!(
        report["work"]["outside"]["reasons"]["stamp_undecided"], second,
        "{report}"
    );
    assert_eq!(
        report["work"]["outside"]["reasons"]["marks_disagree"], 0,
        "{report}"
    );
    let held_back = report["work"]["findings"]["held_back"]
        .as_array()
        .expect("a list");
    assert_eq!(held_back.len(), 1, "{report}");
    assert_eq!(held_back[0]["prompt"], SECOND_PROMPT);
    assert_eq!(held_back[0]["reason"], "stamp_undecided");
    let named = held_back[0]["named"].as_array().expect("a list");
    assert_eq!(named.len(), 1, "{report}");
    assert_eq!(named[0]["work"], "held");
    assert_eq!(named[0]["from"], json!(["tool_mark"]));
    assert_eq!(named_mark_keys(&named[0]).len(), 1);
    assert_eq!(
        report["work"]["findings"]["disagreements"],
        json!([]),
        "{report}"
    );
    assert_the_lines_add_up_to_report_by_work(&case);
}

/// A subagent the ledger has no start of.
const UNSEEN_AGENT: &str = "a7777777777777777";

/// ADR-112: a tool's mark made inside a subagent whose transcript was never
/// imported is kept in its scope's chain, and its tool call's route reaches no
/// prompt: `findings.tool_marks_unplaced` counts it under the reason the route
/// stopped (`tool_call_not_seen`: the transcript's tool use is not there), of
/// the whole ledger.
#[test]
fn a_tools_mark_whose_call_reaches_no_prompt_is_counted_unplaced() {
    let Some(case) = Case::new("tool_mark_unplaced") else {
        return;
    };
    case.submit(FIRST_PROMPT);
    case.submit(SECOND_PROMPT);
    let answer = case.tool_answer(
        Some(UNSEEN_AGENT),
        "work_start",
        "toolu_c7000000000000000000092",
        SECOND_PROMPT,
        json!({ "id": "lost" }),
    );
    assert_eq!(answer["result"]["isError"], json!(false), "{answer}");
    assert_eq!(
        case.json(&["work", "status", "--session", SESSION])["open"]["work"],
        "lost"
    );

    let report = case.by_work();
    let unplaced = report["work"]["findings"]["tool_marks_unplaced"]
        .as_object()
        .expect("the reasons");
    let counted: Vec<(&String, &Value)> = unplaced
        .iter()
        .filter(|(_, count)| **count != json!(0))
        .collect();
    assert_eq!(
        counted,
        [(&"tool_call_not_seen".to_owned(), &json!(1))],
        "{report}"
    );
}

/// ADR-112: a statement the `work say` command kept is found by the tool
/// `work_say` that says the same: the tool answers without an error that it
/// wrote nothing and that a command made the one kept.
#[test]
fn a_tools_statement_found_kept_by_a_command_says_it_wrote_nothing_and_who_did() {
    let Some(case) = Case::new("tool_say_after_command") else {
        return;
    };
    case.submit(FIRST_PROMPT);
    case.json(&["work", "start", "said", "--session", SESSION]);
    case.json(&["work", "say", "said", "done"]);
    let statements = case.files_of("work_statements");
    let answer = case.tool_answer(
        None,
        "work_say",
        "toolu_c7000000000000000000093",
        FIRST_PROMPT,
        json!({ "id": "said", "says": "done" }),
    );
    assert_eq!(answer["result"]["isError"], json!(false), "{answer}");
    let text = answer["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_default();
    assert!(
        text.lines().any(|line| line
            == "this tool call wrote nothing: the statement kept, which says the same, was made \
                by a `work say` command"),
        "{text}"
    );
    assert_eq!(case.files_of("work_statements"), statements);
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
        r#"{{"steps":[{{"step":"start","run":"{AGENT}","started_by":"{STARTED_BY}","started_in":{{"kind":"main"}}}}],"end":"tool_call","prompt":"{FIRST_PROMPT}","reached_through":"{STARTED_BY}","prompt_from":"{from}","instructed_by":null,"stopped_at":null,"marks":[],"late":null}}"#
    )
}

#[test]
fn a_subagents_calls_are_in_the_work_of_the_instruction_they_answer() {
    let Some(case) = subagent_case("subagent_placed", AGENT, &IN_ORDER) else {
        return;
    };

    let export = assert_the_lines_add_up_to_report_by_work(&case);
    let work = |request: &str| export.of_request(request)["work"].clone();
    let groups = |id: &str| json!({"part": "groups", "tie": "record", "by": "stamp", "work":id});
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
            r#"{{"steps":[],"end":"instruction","prompt":"{SECOND_PROMPT}","reached_through":null,"prompt_from":null,"instructed_by":["{SENT_BY}"],"stopped_at":null,"marks":[],"late":null}}"#
        )
    );
    assert_eq!(
        placed[FROM_OTHER_RUN],
        format!(
            r#"{{"steps":[],"end":"stopped","prompt":null,"reached_through":null,"prompt_from":null,"instructed_by":null,"stopped_at":{{"at":"instruction","id":"{OTHER_AGENT}"}},"marks":[],"late":null}}"#
        )
    );
    assert_eq!(
        placed[MAIN_FIRST],
        format!(
            r#"{{"steps":[],"end":"own_prompt","prompt":"{FIRST_PROMPT}","reached_through":null,"prompt_from":null,"instructed_by":null,"stopped_at":null,"marks":[],"late":null}}"#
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
    assert_eq!(group("w-first")["record"]["calls"], 3);
    assert_eq!(group("w-first")["prompts"], 1);
    assert_eq!(group("w-second")["record"]["calls"], 2);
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
        json!({"part": "groups", "tie": "record", "by": "stamp", "work":"w-first"})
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
            r#"{{"steps":[{{"step":"copied","run":"{AGENT}","starter":{{"kind":"main"}}}}],"end":"no_prompt","prompt":null,"reached_through":null,"prompt_from":null,"instructed_by":null,"stopped_at":null,"marks":[],"late":null}}"#
        )
    );
    // The run's own call answers its opening instruction.
    assert_eq!(
        export.of_request(OPENING)["work"],
        json!({"part": "groups", "tie": "record", "by": "stamp", "work":"w-first"})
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
        json!({"part": "groups", "tie": "record", "by": "stamp", "work":"w-first"})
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
                r#"{{"steps":[{{"step":"start","run":"{AGENT}","started_by":"{STARTED_BY}","started_in":{{"kind":"main"}}}}],"end":"stopped","prompt":null,"reached_through":null,"prompt_from":null,"instructed_by":null,"stopped_at":{{"at":"tool_call","id":"{STARTED_BY}"}},"marks":[],"late":null}}"#
            )
        );
    }
    // The later instruction is not placed through that tool call: still in the
    // work of the prompt that sent it.
    assert_eq!(
        export.of_request(LATER)["work"],
        json!({"part": "groups", "tie": "record", "by": "stamp", "work":"w-second"})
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

// ---- work placements and declarations (ADR-110) --------------------------------

/// The method an estimate of the tests names.
const METHOD: &str = "window-1";

/// The result and the reason of each line of the output of `work place
/// --stdin`, between its first line and its last; each line names its number.
fn line_results(output: &[Value]) -> Vec<(String, Value)> {
    assert!(output.len() >= 2, "{output:?}");
    output[1..output.len() - 1]
        .iter()
        .enumerate()
        .map(|(at, line)| {
            assert_eq!(line["line"], at + 1, "{line}");
            (
                line["result"].as_str().expect("a result").to_owned(),
                line["reason"].clone(),
            )
        })
        .collect()
}

/// The last line of the output of `work place --stdin`.
fn place_end(output: &[Value]) -> &Value {
    output.last().expect("a last line")
}

/// The files of `after` that are not among `before`.
fn new_files(before: &[PathBuf], after: Vec<PathBuf>) -> Vec<PathBuf> {
    after
        .into_iter()
        .filter(|file| !before.contains(file))
        .collect()
}

/// The group of the work `id` of a document of `report --by work`.
fn group_of<'r>(report: &'r Value, id: &str) -> &'r Value {
    report["work"]["groups"]
        .as_array()
        .expect("a list")
        .iter()
        .find(|group| group["work"] == id)
        .unwrap_or_else(|| panic!("no group {id}: {report}"))
}

/// The `work` of a line whose call a placement of `basis` put in `id`.
fn placed_in(id: &str, basis: &str) -> Value {
    let tie = if basis == "estimate" {
        "estimate"
    } else {
        "record"
    };
    json!({"part": "groups", "work": id, "tie": tie, "by": "placement", "basis": basis})
}

/// The `work` of a line whose call the stamp put in `id`.
fn stamped_in(id: &str) -> Value {
    json!({"part": "groups", "work": id, "tie": "record", "by": "stamp"})
}

#[test]
fn a_call_placed_by_an_estimate_is_in_the_estimate_of_its_group_and_never_in_its_record() {
    let Some(case) = Case::new("late_estimate") else {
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
    case.submit(FIRST_PROMPT);
    case.json(&["work", "stop", "--session", SESSION]);

    // An estimate names the method that made it, and the work must be one a
    // start or a declaration made known: refused, and nothing is written.
    let no_method = case.refused(&[
        "work",
        "place",
        "--writer",
        "reader",
        "--session",
        SESSION,
        "--call",
        TWO_PROMPTS_AGENT_CALL,
        "--work",
        "issue-12",
        "--basis",
        "estimate",
    ]);
    assert!(no_method.contains("names the method"), "{no_method}");
    let undeclared = case.refused(&[
        "work",
        "place",
        "--writer",
        "reader",
        "--session",
        SESSION,
        "--call",
        TWO_PROMPTS_AGENT_CALL,
        "--work",
        "nope",
        "--basis",
        "stated",
    ]);
    assert!(
        undeclared.contains("no start or declaration made the work nope known"),
        "{undeclared}"
    );
    assert!(case.files_of("work_placements").is_empty());

    // The call of the subagent, whose route stops at the start of its run, is
    // put in the work by an estimate.
    let send = [
        "work",
        "place",
        "--writer",
        "reader",
        "--batch",
        "b-1",
        "--key",
        "k-1",
        "--session",
        SESSION,
        "--call",
        TWO_PROMPTS_AGENT_CALL,
        "--work",
        "issue-12",
        "--basis",
        "estimate",
        "--method",
        METHOD,
    ];
    let placed = case.json(&send);
    assert_eq!(placed["result"], "kept");
    assert_eq!(placed["subject"], "call");
    assert_eq!(placed["work"], "issue-12");

    let export = assert_the_lines_add_up_to_report_by_work(&case);
    let line = export.of_request(TWO_PROMPTS_AGENT_CALL);
    assert_eq!(line["work"], placed_in("issue-12", "estimate"));
    let late = &line["placed"]["late"];
    assert_eq!(late["subject"], "call");
    assert_eq!(late["method"], METHOD);
    assert_eq!(late["writer"], "reader");
    assert_eq!(late["key"], "k-1");
    assert_eq!(late["batch"], "b-1");
    assert!(late["placed_at"].is_string(), "{late}");
    // The place without placements stays on the line.
    assert_eq!(
        late["base"],
        json!({"part": "outside", "reason": "run_start_not_carried"})
    );
    // The stamp is not changed: the calls of the prompt are where it put them.
    let first = export.of_main_prompt(FIRST_PROMPT);
    assert!(!first.is_empty());
    for line in first {
        assert_eq!(line["work"], stamped_in("issue-12"));
    }

    // The group says the record and the estimate apart, and never adds them
    // into one figure (REQ-4, REQ-11).
    let report = case.by_work();
    let group = group_of(&report, "issue-12");
    let stamped = case.main_calls_of_prompt(FIRST_PROMPT);
    assert_eq!(group["label"], "fix");
    assert_eq!(group["record"]["calls"], stamped);
    assert_eq!(group["record"]["by"]["stamp"]["calls"], stamped);
    assert_eq!(group["record"]["by"]["stated"]["calls"], 0);
    assert_eq!(group["record"]["by"]["test"]["calls"], 0);
    assert_eq!(group["estimate"]["calls"], 1);
    assert_eq!(group.get("calls"), None, "{group}");
    assert_eq!(
        report["work"]["outside"]["run_reasons"]["run_start_not_carried"],
        0
    );
    let (in_groups, outside, unknown) = parts(&report);
    assert_eq!(in_groups + outside + unknown, 7);

    // The same send again is already kept, and writes nothing.
    let placements = case.files_of("work_placements");
    let keys = case.files_of("work_placement_keys");
    assert_eq!(placements.len(), 1);
    assert_eq!(keys.len(), 1);
    let again = case.json(&send);
    assert_eq!(again["result"], "already");
    assert_eq!(case.files_of("work_placements"), placements);
    assert_eq!(case.files_of("work_placement_keys"), keys);
}

#[test]
fn a_placement_of_basis_test_is_read_apart_in_the_record_and_a_line_that_is_not_one_writes_nothing()
{
    let Some(case) = Case::new("late_test_basis") else {
        return;
    };
    case.json(&["work", "declare", "check-1", "--label", "probe"]);

    // A line of standard input that is not a placement is refused before the
    // ledger is opened: exit 2, and nothing is written.
    let valid = json!({
        "call": {"session": SESSION, "request": TWO_PROMPTS_AGENT_CALL},
        "says": {"work": "check-1"},
        "basis": "test",
    });
    let input = format!("{valid}\nnot a placement\n");
    let run = case.run(
        &["work", "place", "--stdin", "--writer", "checker"],
        &[],
        input.as_bytes(),
    );
    assert_eq!(run.code, Some(2), "stdout: {}", run.stdout);
    assert_eq!(run.stdout, "");
    assert!(run.stderr.contains("line 2"), "{}", run.stderr);
    assert!(case.files_of("work_placements").is_empty());
    assert!(case.files_of("work_placement_keys").is_empty());

    // A placement of basis `test` is summed in the record, and read apart in
    // `record.by.test`; it is never in the estimate.
    let (code, output, stderr) = case.place_stdin("checker", &[valid]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(place_end(&output)["written"], "all");
    let export = assert_the_lines_add_up_to_report_by_work(&case);
    assert_eq!(
        export.of_request(TWO_PROMPTS_AGENT_CALL)["work"],
        placed_in("check-1", "test")
    );
    let report = case.by_work();
    let group = group_of(&report, "check-1");
    assert_eq!(group["label"], "probe");
    assert_eq!(group["record"]["calls"], 1);
    assert_eq!(group["record"]["by"]["test"]["calls"], 1);
    assert_eq!(group["record"]["by"]["stamp"]["calls"], 0);
    assert_eq!(group["record"]["by"]["stated"]["calls"], 0);
    assert_eq!(group["estimate"]["calls"], 0);

    // The text says the two ties of the group under their own headings.
    let run = case.run(&["report", "--by", "work"], &[], b"");
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    let lines: Vec<&str> = run.stdout.lines().collect();
    assert!(
        lines.contains(&"  by record (stamp, tool_mark, stated, test): calls: 1"),
        "{}",
        run.stdout
    );
    assert!(lines.contains(&"    test: calls: 1"), "{}", run.stdout);
    assert!(
        lines.contains(&"  by estimate, never added to the record: calls: 0"),
        "{}",
        run.stdout
    );
}

#[test]
fn a_reader_sending_its_placements_again_never_writes_over_what_a_person_stated() {
    let Some(case) = Case::new("late_key") else {
        return;
    };
    case.json(&["work", "declare", "w-reader"]);
    case.json(&["work", "declare", "w-person"]);
    case.submit(FIRST_PROMPT);

    let reader = [json!({
        "prompt": {"session": SESSION, "prompt": FIRST_PROMPT},
        "says": {"work": "w-reader"}, "basis": "estimate", "method": METHOD, "key": "k-first"
    })];
    let (code, output, stderr) = case.place_stdin("reader", &reader);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(line_results(&output), [("kept".to_owned(), Value::Null)]);
    assert_eq!(place_end(&output)["written"], "all");

    // A person states another place, with no key.
    case.json(&[
        "work",
        "place",
        "--writer",
        "person",
        "--session",
        SESSION,
        "--prompt",
        FIRST_PROMPT,
        "--work",
        "w-person",
        "--basis",
        "stated",
    ]);
    // The reader sends the same input again: already kept, and the person's
    // place holds.
    let (code, output, stderr) = case.place_stdin("reader", &reader);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(line_results(&output), [("already".to_owned(), Value::Null)]);
    assert_eq!(place_end(&output)["written"], "all");
    let export = assert_the_lines_add_up_to_report_by_work(&case);
    let first = export.of_main_prompt(FIRST_PROMPT);
    assert!(!first.is_empty());
    for line in first {
        assert_eq!(line["work"], placed_in("w-person", "stated"), "{line}");
        assert_eq!(line["placed"]["late"]["writer"], "person");
        assert_eq!(line["placed"]["late"]["key"], Value::Null);
        assert_eq!(
            line["placed"]["late"]["base"],
            json!({"part": "outside", "reason": "stamped_none"})
        );
    }

    // Something else under the same key is refused, and so is the same send
    // by another writer: nothing is written.
    let placements = case.files_of("work_placements");
    let other = [json!({
        "prompt": {"session": SESSION, "prompt": FIRST_PROMPT},
        "says": {"work": "w-person"}, "basis": "estimate", "method": METHOD, "key": "k-first"
    })];
    for (writer, lines) in [("reader", &other), ("other-reader", &reader)] {
        let (code, output, _) = case.place_stdin(writer, lines);
        assert_eq!(code, Some(1), "{writer}");
        assert_eq!(
            line_results(&output),
            [("refused".to_owned(), json!("key_differs"))],
            "{writer}"
        );
        assert_eq!(place_end(&output)["written"], "none");
    }
    assert_eq!(case.files_of("work_placements"), placements);

    // A send that stopped after the file of its key was written and before
    // its placement: sent again, the placement is written, since the subject
    // has not moved since.
    let second = [json!({
        "prompt": {"session": SESSION, "prompt": SECOND_PROMPT},
        "says": {"work": "w-reader"}, "basis": "estimate", "method": METHOD, "key": "k-second"
    })];
    let before = case.files_of("work_placements");
    let (code, _, stderr) = case.place_stdin("reader", &second);
    assert_eq!(code, Some(0), "{stderr}");
    let written = new_files(&before, case.files_of("work_placements"));
    assert_eq!(written.len(), 1, "{written:?}");
    fs::remove_file(&written[0]).expect("the placement is moved out");
    let (code, output, stderr) = case.place_stdin("reader", &second);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(line_results(&output), [("kept".to_owned(), Value::Null)]);
    for line in case.export(&[]).of_main_prompt(SECOND_PROMPT) {
        assert_eq!(line["work"], placed_in("w-reader", "estimate"), "{line}");
    }

    // The same stop, and a person placed the subject in between: sent again,
    // it is refused, and the person's place holds.
    let third = [json!({
        "prompt": {"session": SESSION, "prompt": SECOND_PROMPT},
        "says": "none", "basis": "estimate", "method": METHOD, "key": "k-third"
    })];
    let before = case.files_of("work_placements");
    let (code, _, stderr) = case.place_stdin("reader", &third);
    assert_eq!(code, Some(0), "{stderr}");
    let written = new_files(&before, case.files_of("work_placements"));
    assert_eq!(written.len(), 1, "{written:?}");
    fs::remove_file(&written[0]).expect("the placement is moved out");
    case.json(&[
        "work",
        "place",
        "--writer",
        "person",
        "--session",
        SESSION,
        "--prompt",
        SECOND_PROMPT,
        "--work",
        "w-person",
        "--basis",
        "stated",
    ]);
    let placements = case.files_of("work_placements");
    let keys = case.files_of("work_placement_keys");
    let (code, output, _) = case.place_stdin("reader", &third);
    assert_eq!(code, Some(1));
    assert_eq!(
        line_results(&output),
        [("refused".to_owned(), json!("key_chain_moved"))]
    );
    assert_eq!(place_end(&output)["written"], "none");
    assert_eq!(case.files_of("work_placements"), placements);
    assert_eq!(case.files_of("work_placement_keys"), keys);
    let export = assert_the_lines_add_up_to_report_by_work(&case);
    let second = export.of_main_prompt(SECOND_PROMPT);
    assert!(!second.is_empty());
    for line in second {
        assert_eq!(line["work"], placed_in("w-person", "stated"), "{line}");
    }
}

#[test]
fn a_batch_says_what_each_line_came_to_and_how_much_of_it_was_written() {
    let Some(case) = Case::new("late_batch") else {
        return;
    };
    case.json(&["work", "declare", "w-1"]);
    let prompt = |id: &str| json!({"session": SESSION, "prompt": id});

    // One line refused: nothing is written, and each line says why.
    let refused = [
        json!({"prompt": prompt(FIRST_PROMPT), "says": {"work": "w-1"}, "basis": "stated"}),
        json!({"prompt": prompt(SECOND_PROMPT), "says": {"work": "nope"}, "basis": "stated"}),
        // It rests on the line refused before it: not checked.
        json!({"prompt": prompt(SECOND_PROMPT), "says": "none", "basis": "stated"}),
    ];
    let (code, output, _) = case.place_stdin("reader", &refused);
    assert_eq!(code, Some(1));
    assert_eq!(output[0]["writer"], "reader");
    assert_eq!(output[0]["batch"], Value::Null);
    assert_eq!(
        line_results(&output),
        [
            ("not_written".to_owned(), Value::Null),
            ("refused".to_owned(), json!("undeclared")),
            ("not_checked".to_owned(), Value::Null),
        ]
    );
    assert_eq!(
        *place_end(&output),
        json!({"kept": 0, "already": 0, "refused": 1, "not_checked": 1, "not_written": 1,
               "written": "none"})
    );
    assert!(case.files_of("work_placements").is_empty());

    // Two lines of one subject: the second follows the first.
    let keyed = [
        json!({"prompt": prompt(FIRST_PROMPT), "says": {"work": "w-1"}, "basis": "stated",
               "key": "b-1"}),
        json!({"prompt": prompt(FIRST_PROMPT), "says": "none", "basis": "stated", "key": "b-2"}),
    ];
    let (code, output, stderr) = case.place_stdin("reader", &keyed);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        line_results(&output),
        [
            ("kept".to_owned(), Value::Null),
            ("kept".to_owned(), Value::Null)
        ]
    );
    assert_eq!(place_end(&output)["written"], "all");
    let export = assert_the_lines_add_up_to_report_by_work(&case);
    for line in export.of_main_prompt(FIRST_PROMPT) {
        assert_eq!(
            line["work"],
            json!({"part": "outside", "reason": "placed_none", "basis": "stated"})
        );
    }
    // Sent again: every line already kept, and nothing written.
    let placements = case.files_of("work_placements");
    let (code, output, stderr) = case.place_stdin("reader", &keyed);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(
        line_results(&output),
        [
            ("already".to_owned(), Value::Null),
            ("already".to_owned(), Value::Null)
        ]
    );
    assert_eq!(place_end(&output)["written"], "all");
    assert_eq!(case.files_of("work_placements"), placements);

    // One key with two sayings in one batch: the second is refused, and
    // nothing is written.
    let twice = [
        json!({"prompt": prompt(SECOND_PROMPT), "says": {"work": "w-1"}, "basis": "stated",
               "key": "b-3"}),
        json!({"prompt": prompt(SECOND_PROMPT), "says": "none", "basis": "stated", "key": "b-3"}),
    ];
    let (code, output, _) = case.place_stdin("reader", &twice);
    assert_eq!(code, Some(1));
    assert_eq!(
        line_results(&output),
        [
            ("not_written".to_owned(), Value::Null),
            ("refused".to_owned(), json!("key_differs"))
        ]
    );
    assert_eq!(place_end(&output)["written"], "none");
    assert_eq!(case.files_of("work_placements"), placements);

    // The store stops the writing part-way: the lines written are said, the
    // rest are not written, and the code is not 0.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;

        case.json(&[
            "work",
            "place",
            "--writer",
            "person",
            "--session",
            SESSION,
            "--prompt",
            SECOND_PROMPT,
            "--work",
            "w-1",
            "--basis",
            "stated",
        ]);
        let written = new_files(&placements, case.files_of("work_placements"));
        assert_eq!(written.len(), 1, "{written:?}");
        let subject_dir = written[0].parent().expect("the subject's directory");
        fs::set_permissions(subject_dir, fs::Permissions::from_mode(0o555))
            .expect("the directory is made read-only");
        let probe = subject_dir.join("probe");
        if fs::write(&probe, "").is_ok() {
            // Run with the right to write anyway (as root): the store cannot be
            // stopped this way.
            fs::remove_file(&probe).expect("the probe is removed");
            fs::set_permissions(subject_dir, fs::Permissions::from_mode(0o755))
                .expect("the directory is made writable");
            return;
        }
        let stopped = [
            json!({"prompt": prompt(FIRST_PROMPT), "says": "withdraw", "basis": "stated"}),
            json!({"prompt": prompt(SECOND_PROMPT), "says": "none", "basis": "stated"}),
            json!({"call": {"session": SESSION, "request": TWO_PROMPTS_AGENT_CALL},
                   "says": {"work": "w-1"}, "basis": "stated"}),
        ];
        let (code, output, stderr) = case.place_stdin("reader", &stopped);
        fs::set_permissions(subject_dir, fs::Permissions::from_mode(0o755))
            .expect("the directory is made writable");
        assert_eq!(code, Some(1));
        assert_eq!(
            line_results(&output),
            [
                ("kept".to_owned(), Value::Null),
                ("not_written".to_owned(), Value::Null),
                ("not_written".to_owned(), Value::Null),
            ]
        );
        assert_eq!(place_end(&output)["written"], "part");
        assert!(!stderr.is_empty());
        let export = assert_the_lines_add_up_to_report_by_work(&case);
        // The withdraw was written: the prompt is back at its place without
        // placements.
        for line in export.of_main_prompt(FIRST_PROMPT) {
            assert_eq!(
                line["work"],
                json!({"part": "outside", "reason": "submission_not_seen"})
            );
            assert_eq!(line["placed"]["late"], Value::Null);
        }
        for line in export.of_main_prompt(SECOND_PROMPT) {
            assert_eq!(line["work"], placed_in("w-1", "stated"), "{line}");
        }
        assert_eq!(
            export.of_request(TWO_PROMPTS_AGENT_CALL)["work"],
            json!({"part": "outside", "reason": "run_start_not_carried"})
        );
    }
}

#[test]
fn placements_that_are_not_one_chain_put_their_subject_outside_by_name_and_stop_nothing() {
    let Some(case) = Case::new("late_broken") else {
        return;
    };
    case.json(&["work", "declare", "w-1"]);
    case.json(&["work", "declare", "w-2"]);
    let place = |subject: &[&str], work: &str| {
        let mut arguments = vec!["work", "place", "--writer", "person", "--session", SESSION];
        arguments.extend_from_slice(subject);
        arguments.extend_from_slice(&["--work", work, "--basis", "stated"]);
        case.json(&arguments)
    };

    // Two placements of the prompt, the first moved out: the second follows a
    // placement that is not there.
    let before = case.files_of("work_placements");
    place(&["--prompt", FIRST_PROMPT], "w-1");
    let first = new_files(&before, case.files_of("work_placements"));
    assert_eq!(first.len(), 1, "{first:?}");
    place(&["--prompt", FIRST_PROMPT], "w-2");
    fs::remove_file(&first[0]).expect("the first placement is moved out");
    // A placement of the call whose file cannot be read.
    let before = case.files_of("work_placements");
    place(&["--call", TWO_PROMPTS_AGENT_CALL], "w-1");
    let of_call = new_files(&before, case.files_of("work_placements"));
    assert_eq!(of_call.len(), 1, "{of_call:?}");
    fs::write(&of_call[0], "{").expect("the placement file is damaged");

    // Neither the lines nor the report stop; each subject is outside, named.
    let export = assert_the_lines_add_up_to_report_by_work(&case);
    let main_first = export.of_main_prompt(FIRST_PROMPT);
    assert!(!main_first.is_empty());
    for line in &main_first {
        assert_eq!(
            line["work"],
            json!({"part": "outside", "reason": "placement_broken", "subject": "prompt"})
        );
        assert_eq!(
            line["placed"]["late"],
            json!({"subject": "prompt", "broken": "unreached",
                   "base": {"part": "outside", "reason": "submission_not_seen"}})
        );
    }
    let of_agent = export.of_request(TWO_PROMPTS_AGENT_CALL);
    assert_eq!(
        of_agent["work"],
        json!({"part": "outside", "reason": "placement_broken", "subject": "call"})
    );
    assert_eq!(
        of_agent["placed"]["late"],
        json!({"subject": "call", "broken": "unread",
               "base": {"part": "outside", "reason": "run_start_not_carried"}})
    );
    // The file that cannot be read decides a place: it is named with the place
    // facts' files.
    assert_eq!(export.end["place_damaged_files"]["count"], 1);
    let path = export.end["place_damaged_files"]["files"][0]["path"]
        .as_str()
        .expect("a path");
    assert!(path.starts_with("work_placements/"), "{path}");

    let report = case.by_work();
    assert_eq!(report["work"]["damaged_files"]["count"], 1);
    let broken = &report["work"]["outside"]["placement_broken"];
    let main_calls = u64::try_from(main_first.len()).expect("a count");
    assert_eq!(broken["calls"], json!({"call": 1, "prompt": main_calls}));
    // The call whose route reaches no prompt is counted by its run.
    assert_eq!(broken["prompts"], json!({"call": 0, "prompt": 1}));
    assert_eq!(broken["runs"], json!({"call": 1, "prompt": 0}));

    // Nothing is put after a chain that is broken.
    let refused = case.refused(&[
        "work",
        "place",
        "--writer",
        "person",
        "--session",
        SESSION,
        "--prompt",
        FIRST_PROMPT,
        "--work",
        "w-1",
        "--basis",
        "stated",
    ]);
    assert!(refused.contains("not one chain"), "{refused}");
}

#[test]
fn a_placement_of_a_prompt_reaches_every_call_its_route_reaches_and_one_of_a_call_comes_first() {
    let Some(case) = subagent_case("late_route", AGENT, &IN_ORDER) else {
        return;
    };
    case.json(&["work", "declare", "w-third", "--label", "later"]);
    case.json(&["work", "declare", "w-call"]);
    let place = |subject: &[&str], says: &[&str], basis: &[&str]| {
        let mut arguments = vec!["work", "place", "--writer", "person", "--session", SESSION];
        arguments.extend_from_slice(subject);
        arguments.extend_from_slice(says);
        arguments.extend_from_slice(basis);
        case.json(&arguments)
    };
    let stated = ["--basis", "stated"];

    // The placement of the first prompt reaches the main run's call and the
    // calls of the subagent's run its tool call started.
    place(&["--prompt", FIRST_PROMPT], &["--work", "w-third"], &stated);
    let export = assert_the_lines_add_up_to_report_by_work(&case);
    for request in [MAIN_FIRST, OPENING, AFTER_RESULT] {
        let line = export.of_request(request);
        assert_eq!(line["work"], placed_in("w-third", "stated"), "{request}");
        assert_eq!(line["placed"]["late"]["subject"], "prompt", "{request}");
        assert_eq!(
            line["placed"]["late"]["base"],
            stamped_in("w-first"),
            "{request}"
        );
    }
    assert_eq!(export.of_request(LATER)["work"], stamped_in("w-second"));

    // A placement of a call comes before the one of its prompt.
    place(
        &["--call", OPENING],
        &["--work", "w-call"],
        &["--basis", "estimate", "--method", METHOD],
    );
    // A call whose route reaches no prompt is put in no work.
    place(&["--call", FROM_OTHER_RUN], &["--none"], &stated);
    let export = assert_the_lines_add_up_to_report_by_work(&case);
    let opening = export.of_request(OPENING);
    assert_eq!(opening["work"], placed_in("w-call", "estimate"));
    assert_eq!(opening["placed"]["late"]["subject"], "call");
    assert_eq!(opening["placed"]["late"]["base"], stamped_in("w-first"));
    assert_eq!(
        export.of_request(AFTER_RESULT)["work"],
        placed_in("w-third", "stated")
    );
    assert_eq!(
        export.of_request(FROM_OTHER_RUN)["work"],
        json!({"part": "outside", "reason": "placed_none", "basis": "stated"})
    );

    let report = case.by_work();
    let third = group_of(&report, "w-third");
    assert_eq!(third["label"], "later");
    assert_eq!(third["record"]["by"]["stated"]["calls"], 2);
    assert_eq!(third["prompts"], 1);
    let of_call = group_of(&report, "w-call");
    assert_eq!(of_call["record"]["calls"], 0);
    assert_eq!(of_call["estimate"]["calls"], 1);
    // The prompt is in both groups: the prompts of groups are not added.
    assert_eq!(of_call["prompts"], 1);
    // Every call of the work the stamp named is placed elsewhere.
    assert_eq!(
        report["work"]["findings"]["work_without_calls"],
        json!(["w-first"])
    );
    let none = &report["work"]["outside"]["placed_none"];
    assert_eq!(none["calls"]["stated"], 1);
    assert_eq!(none["prompts"]["stated"], 0);
    assert_eq!(none["runs"]["stated"], 1);
    assert_eq!(
        report["work"]["outside"]["run_reasons"]["instruction_from_run"],
        0
    );

    // Withdrawn, the call's placement no longer holds: the prompt's does.
    place(&["--call", OPENING], &["--withdraw"], &stated);
    let export = assert_the_lines_add_up_to_report_by_work(&case);
    assert_eq!(
        export.of_request(OPENING)["work"],
        placed_in("w-third", "stated")
    );
}

#[test]
fn a_declared_work_has_its_label_opens_nothing_and_cannot_be_continued() {
    let Some(case) = Case::new("declared") else {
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

    let declared = case.json(&["work", "declare", "w-decl", "--label", "s2"]);
    assert_eq!(declared["kept"], "new");
    assert_eq!(declared["work"], "w-decl");
    assert_eq!(declared["label"], "s2");
    // Declared once: the same label again is already kept, another refused.
    assert_eq!(
        case.json(&["work", "declare", "w-decl", "--label", "s2"])["kept"],
        "already"
    );
    case.refused(&["work", "declare", "w-decl", "--label", "docs"]);
    // A declaration of started work with another label is refused too.
    case.refused(&["work", "declare", "issue-12", "--label", "docs"]);
    assert_eq!(case.files_of("work_declarations").len(), 1);

    // The declaration opens and closes nothing, and a continue does not read it.
    let status = case.json(&["work", "status", "--session", SESSION]);
    assert_eq!(status["open"], json!({"work": "issue-12", "label": "fix"}));
    assert_eq!(status["marks"], 1);
    let continued = case.refused(&["work", "continue", "w-decl", "--session", SESSION]);
    assert!(
        continued.contains("no start declared the work w-decl"),
        "{continued}"
    );
    // A start with another label than the declaration's is refused.
    let differs = case.refused(&[
        "work",
        "start",
        "w-decl",
        "--label",
        "docs",
        "--session",
        SESSION,
    ]);
    assert!(differs.contains("has the label s2, not docs"), "{differs}");

    // A declared work with no call is named among the work without calls.
    let report = case.by_work();
    assert_eq!(
        report["work"]["findings"]["work_without_calls"],
        json!(["issue-12", "w-decl"])
    );

    // A start with no label of a declared work: the work is shown with the
    // declaration's label, by `work status` and among the open work.
    case.json(&["work", "start", "w-decl", "--session", OTHER_SESSION]);
    let status = case.json(&["work", "status", "--session", OTHER_SESSION]);
    assert_eq!(status["open"], json!({"work": "w-decl", "label": "s2"}));
    let text = case.run(&["work", "status", "--session", OTHER_SESSION], &[], b"");
    assert_eq!(text.code, Some(0), "{}", text.stderr);
    assert!(
        text.stdout.contains("open: w-decl \"s2\""),
        "{}",
        text.stdout
    );
    let report = case.by_work();
    let open_work = report["work"]["findings"]["open_work"]
        .as_array()
        .expect("a list");
    let decl = open_work
        .iter()
        .find(|open| open["work"] == "w-decl")
        .unwrap_or_else(|| panic!("w-decl is not open: {report}"));
    assert_eq!(decl["label"], "s2");
    assert_eq!(
        decl["scope"],
        json!({"kind": "session", "id": OTHER_SESSION})
    );

    // Put in the declared work, the calls are its group, with its label.
    case.json(&[
        "work",
        "place",
        "--writer",
        "person",
        "--session",
        SESSION,
        "--prompt",
        FIRST_PROMPT,
        "--work",
        "w-decl",
        "--basis",
        "stated",
    ]);
    let report = case.by_work();
    let group = group_of(&report, "w-decl");
    assert_eq!(group["label"], "s2");
    assert_eq!(
        group["record"]["by"]["stated"]["calls"],
        case.main_calls_of_prompt(FIRST_PROMPT)
    );

    // A declaration file that cannot be read decides no place: it is counted
    // with the mark files, not with the place facts' files, and the work is
    // read as not declared, so its label is gone.
    let declarations = case.files_of("work_declarations");
    assert_eq!(declarations.len(), 1, "{declarations:?}");
    fs::write(&declarations[0], "{").expect("the declaration file is damaged");
    let report = case.by_work();
    assert_eq!(report["work"]["damaged_files"]["count"], 1);
    assert_eq!(group_of(&report, "w-decl")["label"], Value::Null);
    let export = case.export(&[]);
    assert_eq!(
        export.end["place_damaged_files"],
        json!({"count": 0, "files": []})
    );
    for line in export.of_main_prompt(FIRST_PROMPT) {
        assert_eq!(line["work"], placed_in("w-decl", "stated"));
    }
    let status = case.json(&["work", "status", "--session", OTHER_SESSION]);
    assert_eq!(status["open"], json!({"work": "w-decl", "label": null}));
    // `work status` counts the damaged declaration file with the mark files.
    assert_eq!(status["damaged_files"]["count"], 1);
}

/// ADR-111: `work say` keeps that a piece of work is done or dropped, of work
/// a start or a declaration made known, one chain per work. The same word as
/// the last statement is already kept; work nothing made known is refused and
/// nothing is written; `work status` shows the last statement of the work it
/// names, by the same id.
#[test]
fn a_statement_of_known_work_is_kept_once_and_shown_by_status() {
    let Some(case) = Case::new("say") else {
        return;
    };

    // Work nothing made known: refused, and no statement file is made.
    let refused = case.refused(&["work", "say", "w-unknown", "done"]);
    assert!(refused.contains("declare it with"), "{refused}");
    assert!(case.files_of("work_statements").is_empty());

    case.json(&["work", "declare", "w-say"]);
    let first = case.json(&["work", "say", "w-say", "done"]);
    assert_eq!(first["kept"], "new");
    assert_eq!(first["statement"]["work"], "w-say");
    assert_eq!(first["statement"]["says"], "done");
    assert_eq!(first["statement"]["after"], Value::Null);

    // The same word again writes nothing: the last statement is the one.
    let again = case.json(&["work", "say", "w-say", "done"]);
    assert_eq!(again["kept"], "already");
    assert_eq!(again["statement"]["key"], first["statement"]["key"]);
    assert_eq!(case.files_of("work_statements").len(), 1);

    // Another word follows the last one, which stays.
    let dropped = case.json(&["work", "say", "w-say", "dropped"]);
    assert_eq!(dropped["kept"], "new");
    assert_eq!(dropped["statement"]["after"], first["statement"]["key"]);
    assert_eq!(case.files_of("work_statements").len(), 2);

    // A start of the same work names it in the scope; status shows its last
    // statement under the same id.
    case.json(&["work", "start", "w-say", "--session", SESSION]);
    let status = case.json(&["work", "status", "--session", SESSION]);
    assert_eq!(status["open"]["work"], "w-say");
    assert_eq!(status["stated"]["work"], "w-say");
    assert_eq!(status["stated"]["last"]["says"], "dropped");
    let text = case.run(&["work", "status", "--session", SESSION], &[], b"");
    assert_eq!(text.code, Some(0), "{}", text.stderr);
    assert!(
        text.stdout.contains("last statement of w-say: dropped"),
        "{}",
        text.stdout
    );

    // Work a start made known, with no statement: none.
    case.json(&["work", "start", "w-quiet", "--session", OTHER_SESSION]);
    let quiet = case.json(&["work", "status", "--session", OTHER_SESSION]);
    assert_eq!(quiet["stated"], json!({"work": "w-quiet", "last": null}));
    let said = case.json(&["work", "say", "w-quiet", "done"]);
    assert_eq!(said["kept"], "new");

    // A statement file that cannot be read breaks its work's chain: status
    // says so and counts the file, and nothing is put after it.
    for file in case.files_of("work_statements") {
        fs::write(&file, "{").expect("the statement file is damaged");
    }
    let broken = case.json(&["work", "status", "--session", SESSION]);
    assert_eq!(broken["stated"]["last"], "broken");
    assert_eq!(broken["damaged_files"]["count"], 3);
    let refused = case.refused(&["work", "say", "w-say", "done"]);
    assert!(refused.contains("not one chain"), "{refused}");
}

/// A repository at `dir` with one commit, made with the real git isolated
/// from the settings of the user and the system; gives the commit's full hash.
fn repository_with_a_commit(dir: &Path) -> String {
    fs::create_dir_all(dir).expect("the directory is made");
    let git = |args: &[&str]| -> String {
        let mut command = Command::new("git");
        for (name, _) in std::env::vars_os() {
            if name.to_str().is_some_and(|name| name.starts_with("GIT_")) {
                command.env_remove(name);
            }
        }
        let output = command
            .current_dir(dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("LC_ALL", "C")
            .env("GIT_AUTHOR_NAME", "Test")
            .env("GIT_AUTHOR_EMAIL", "test@example.invalid")
            .env("GIT_COMMITTER_NAME", "Test")
            .env("GIT_COMMITTER_EMAIL", "test@example.invalid")
            .args(args)
            .output()
            .expect("git is started");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout)
            .expect("UTF-8")
            .trim()
            .to_owned()
    };
    git(&["init", "--quiet", "-b", "main"]);
    git(&["commit", "--quiet", "--allow-empty", "-m", "placed"]);
    git(&["rev-parse", "HEAD"])
}

/// ADR-114, ADR-110: `work place --commit` keeps a placement of a commit, named
/// by its full hash, when the repository it is asked of has it, and writes it
/// as of no session; the ledger keeps it under the commit. A commit the
/// repository has not is refused (`commit_not_in_repository`), and one a
/// repository cannot answer of is refused with git's reason
/// (`repository_unreadable`): as the one placement, and as a line of
/// `--stdin`, where nothing of the batch is written and the line carries
/// git's reason in `detail`. A hash that is not 40 lowercase hexadecimal
/// characters is refused before the ledger is opened.
#[test]
fn a_commit_is_placed_by_its_full_hash_only_when_the_repository_has_it() {
    let Some(case) = Case::new("late_commit") else {
        return;
    };
    case.json(&["work", "declare", "w-1"]);
    let repository_dir = case.root.join("repo");
    let commit = repository_with_a_commit(&repository_dir);
    let repository = repository_dir.to_str().expect("a text path");
    let missing = "0123456789abcdef0123456789abcdef01234567";
    let nowhere_dir = case.root.join("no-such-directory");
    let nowhere = nowhere_dir.to_str().expect("a text path");
    let place = |repository: &str, commit: &str, says: &[&str]| -> Vec<String> {
        let mut arguments = vec![
            "work",
            "place",
            "--writer",
            "person",
            "--repository",
            repository,
            "--commit",
            commit,
            "--basis",
            "stated",
        ];
        arguments.extend_from_slice(says);
        arguments.into_iter().map(str::to_owned).collect()
    };
    fn as_args(owned: &[String]) -> Vec<&str> {
        owned.iter().map(String::as_str).collect()
    }

    // One placement, kept, of no session.
    let kept = case.json(&as_args(&place(repository, &commit, &["--work", "w-1"])));
    assert_eq!(kept["result"], "kept");
    assert_eq!(kept["subject"], "commit");
    assert_eq!(kept["session"], Value::Null);
    assert_eq!(kept["id"], commit.as_str());
    assert_eq!(kept["says"], "work");
    assert_eq!(kept["work"], "w-1");
    let files = case.files_of("work_placements");
    assert_eq!(files.len(), 1, "{files:?}");
    let kept_text = fs::read_to_string(&files[0]).expect("the placement file is read");
    assert!(
        kept_text.contains("\"commit\"") && kept_text.contains(commit.as_str()),
        "{kept_text}"
    );
    // The text names the commit by its hash, and no session.
    let text = case.run(&as_args(&place(repository, &commit, &["--none"])), &[], b"");
    assert_eq!(text.code, Some(0), "{}", text.stderr);
    assert!(
        text.stdout
            .contains(&format!("kept: the commit {commit} is placed in no work")),
        "{}",
        text.stdout
    );
    assert!(!text.stdout.contains("of the session"), "{}", text.stdout);
    let placements = case.files_of("work_placements");
    assert_eq!(placements.len(), 2, "{placements:?}");

    // Refused: a commit the repository has not, a repository that cannot
    // answer, and a hash that is not a full one. Nothing is written.
    let refused = case.refused(&as_args(&place(repository, missing, &["--work", "w-1"])));
    assert!(
        refused.contains(&format!("the repository has no commit {missing}")),
        "{refused}"
    );
    let refused = case.refused(&as_args(&place(nowhere, &commit, &["--work", "w-1"])));
    let unreadable = format!("the repository could not say whether it has the commit {commit}: ");
    let at = refused
        .find(&unreadable)
        .unwrap_or_else(|| panic!("{refused}"));
    assert!(
        refused.len() > at + unreadable.len(),
        "git's reason: {refused}"
    );
    let refused = case.refused(&as_args(&place(repository, "ABC", &["--work", "w-1"])));
    assert!(
        refused.contains("the commit given is not a full hash"),
        "{refused}"
    );
    assert_eq!(case.files_of("work_placements"), placements);

    // The same from standard input.
    let stdin = |repository: &str, lines: &[Value]| -> (Option<i32>, Vec<Value>) {
        let input: String = lines.iter().map(|line| format!("{line}\n")).collect();
        let run = case.run(
            &[
                "work",
                "place",
                "--stdin",
                "--writer",
                "reader",
                "--repository",
                repository,
            ],
            &[],
            input.as_bytes(),
        );
        let values = run
            .stdout
            .lines()
            .map(|line| serde_json::from_str(line).expect("a line is one JSON value"))
            .collect();
        (run.code, values)
    };
    let prompt_line = json!({"prompt": {"session": SESSION, "prompt": FIRST_PROMPT},
                             "says": {"work": "w-1"}, "basis": "stated"});

    let (code, output) = stdin(
        repository,
        &[
            prompt_line.clone(),
            json!({"commit": missing, "says": {"work": "w-1"}, "basis": "stated"}),
        ],
    );
    assert_eq!(code, Some(1));
    assert_eq!(
        line_results(&output),
        [
            ("not_written".to_owned(), Value::Null),
            ("refused".to_owned(), json!("commit_not_in_repository")),
        ]
    );
    assert_eq!(output[1]["detail"], Value::Null);
    assert_eq!(output[2]["detail"], Value::Null);
    assert_eq!(place_end(&output)["written"], "none");
    assert_eq!(case.files_of("work_placements"), placements);

    let (code, output) = stdin(
        nowhere,
        &[
            prompt_line.clone(),
            json!({"commit": commit, "says": {"work": "w-1"}, "basis": "stated"}),
        ],
    );
    assert_eq!(code, Some(1));
    assert_eq!(
        line_results(&output),
        [
            ("not_written".to_owned(), Value::Null),
            ("refused".to_owned(), json!("repository_unreadable")),
        ]
    );
    assert_eq!(output[1]["detail"], Value::Null);
    let detail = output[2]["detail"].as_str().expect("git's reason");
    assert!(!detail.is_empty(), "{output:?}");
    assert_eq!(place_end(&output)["written"], "none");
    assert_eq!(case.files_of("work_placements"), placements);

    let (code, output) = stdin(
        repository,
        &[
            prompt_line,
            json!({"commit": commit, "says": "none", "basis": "stated", "key": "c-1"}),
        ],
    );
    assert_eq!(code, Some(0), "{output:?}");
    assert_eq!(
        line_results(&output),
        [
            ("kept".to_owned(), Value::Null),
            ("kept".to_owned(), Value::Null),
        ]
    );
    assert_eq!(output[2]["detail"], Value::Null);
    assert_eq!(place_end(&output)["written"], "all");
}
