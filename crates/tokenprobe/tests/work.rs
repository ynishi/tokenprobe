//! `work`, run as the program: a piece of work is named
//! with a mark, the hook stamps each prompt with the work open when it is
//! submitted, and the calls of the prompt are placed in that work (REQ-40;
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
//! where each call stands on the axis of work and the path it was placed
//! through, in the same bytes (ADR-101, ADR-106, ADR-108, ADR-109).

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

    /// `export --format json` with `further` options, which succeeds.
    fn export(&self, further: &[&str]) -> Lines {
        let mut arguments = vec!["export", "--format", "json"];
        arguments.extend_from_slice(further);
        self.lines(&arguments)
    }

    /// The line of the work `id` of `work export`.
    fn work_line(&self, id: &str) -> Value {
        self.lines(&["work", "export"])
            .calls
            .into_iter()
            .find(|line| line["kind"] == "work" && line["work"] == id)
            .unwrap_or_else(|| panic!("no line of the work {id}"))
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

    /// Checks that the prompt `prompt` has calls of the main run and that the
    /// `work` of each is `work`.
    fn assert_main_prompt_in(&self, prompt: &str, work: &Value) {
        let lines = self.of_main_prompt(prompt);
        assert!(!lines.is_empty(), "{prompt}");
        for line in lines {
            assert_eq!(line["work"], *work, "{line}");
        }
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
        other => panic!("{other:?} is not a place on the axis of work: {line}"),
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

/// The words of the reasons a route of a subagent's run reached no prompt
/// (ADR-109).
const RUN_REASONS: [&str; 18] = [
    "run_start_not_seen",
    "run_start_not_carried",
    "run_start_disputed",
    "run_start_loops",
    "tool_call_not_seen",
    "tie_disputed",
    "tool_use_disputed",
    "tool_call_run_disagrees",
    "tool_call_prompt_not_carried",
    "tool_call_prompt_unreadable",
    "tool_call_prompts_disagree",
    "instruction_not_seen",
    "instruction_disputed",
    "instruction_prompt_not_carried",
    "instruction_not_confirmed",
    "instruction_from_run",
    "instruction_not_reached",
    "instruction_opening_not_unique",
];

/// The lines of `export --format json`, each checked: its `work` has the
/// members of its part and no other, its `placed` says the route it was placed
/// through, and `classes --sorted` writes the same bytes of `work` and `placed`
/// for the same call. The export stops at nothing, and its standard error holds
/// no notice but the one of the files a place is decided from, when any could
/// not be read.
fn checked_export(case: &Case) -> Lines {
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
    assert_eq!(export.end["calls"], export.calls.len());
    for line in &export.calls {
        assert_work(line);
        let base = base_work(line);
        let run_reason = base["part"] == "outside"
            && base["reason"]
                .as_str()
                .is_some_and(|word| RUN_REASONS.contains(&word));
        assert_placed(line, run_reason);
    }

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

/// Checks that the `work` of `line` has the members of its part, and that what
/// it says agrees with the run and the placement of the line.
fn assert_work(line: &Value) {
    let work = &line["work"];
    let names = member_names(work);
    let late = &line["placed"]["late"];
    match (work["part"].as_str(), work["reason"].as_str()) {
        (Some("groups"), None) => match work["by"].as_str() {
            Some(by @ ("stamp" | "tool_mark")) => {
                assert_eq!(names, ["by", "part", "tie", "work"], "{line}");
                assert_eq!(work["tie"], "record", "{line}");
                assert!(late.is_null(), "{line}");
                // A call is put in work by a tool's mark only when a mark of a
                // tool reaches the prompt of its route.
                if by == "tool_mark" {
                    assert_ne!(line["placed"]["marks"], json!([]), "{line}");
                }
            }
            Some("placement") => {
                assert_eq!(names, ["basis", "by", "part", "tie", "work"], "{line}");
                // Only a placement of basis estimate gives the tie estimate
                // (REQ-4).
                assert_eq!(
                    work["tie"] == "estimate",
                    work["basis"] == "estimate",
                    "{line}"
                );
                assert!(late["writer"].is_string(), "{line}");
            }
            other => panic!("{other:?} is not what puts a call in work: {line}"),
        },
        (Some("outside"), Some("placed_none")) => {
            assert_eq!(names, ["basis", "part", "reason"], "{line}");
        }
        (Some("outside"), Some("placement_broken")) => {
            assert_eq!(names, ["part", "reason", "subject"], "{line}");
            assert!(late["broken"].is_string(), "{line}");
        }
        (Some("outside"), Some(word)) => {
            assert_eq!(names, ["part", "reason"], "{line}");
            assert!(late.is_null(), "{line}");
            // Only a call of a subagent's run has a route that can stop.
            if RUN_REASONS.contains(&word) {
                assert_eq!(line["run"]["kind"], "agent", "{line}");
            }
        }
        (Some("no_prompt"), Some(_)) => {
            assert_eq!(names, ["part", "reason"], "{line}");
            // Only a call placed as a call of the main run is here: one of the
            // main run, or a response of it copied into a subagent's file.
            assert_eq!(line["prompt"]["value"], Value::Null, "{line}");
            assert!(placed_as_a_call_of_the_main_run(line), "{line}");
        }
        other => panic!("{other:?} is not a place on the axis of work: {line}"),
    }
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

    // The calls of the main run of the prompt submitted under the work are in
    // it. The call of the subagent carries that prompt's id too, but its record
    // does not name the tool call that started its run: it is not placed by the
    // id it carries, and says where its path stopped (ADR-109).
    let export = checked_export(&case);
    export.assert_main_prompt_in(FIRST_PROMPT, &stamped_in("issue-12"));
    let of_agent = export.of_request(TWO_PROMPTS_AGENT_CALL);
    assert_eq!(of_agent["prompt"]["value"], FIRST_PROMPT);
    assert_eq!(of_agent["work"], outside("run_start_not_carried"));
    // The prompt submitted after the stop is in no work, and says why.
    export.assert_main_prompt_in(SECOND_PROMPT, &outside("stamped_none"));
    // Every call is on a line, those with no prompt id among them.
    assert_eq!(export.calls.len(), 7);

    let work = case.work_line("issue-12");
    assert_eq!(work["label"], "fix");
    assert_eq!(work["open"], false);
    let says: Vec<&Value> = work["marks"]
        .as_array()
        .expect("the marks")
        .iter()
        .map(|mark| &mark["says"])
        .collect();
    assert_eq!(says, ["start", "stop"]);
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

    let export = checked_export(&case);
    export.assert_main_prompt_in(FIRST_PROMPT, &outside("stamped_none"));
    // The second prompt has calls and no hook ran for it.
    export.assert_main_prompt_in(SECOND_PROMPT, &outside("submission_not_seen"));
    // The work is open and has no call.
    assert_eq!(case.work_line("late")["open"], true);
}

#[test]
fn the_variable_names_work_and_a_scope_that_names_another_disagrees() {
    let Some(case) = Case::new("variable") else {
        return;
    };

    case.submit_in(&case.root, FIRST_PROMPT, &[("TOKENPROBE_WORK", "task-9")]);
    case.json(&["work", "start", "other", "--session", SESSION]);
    case.submit_in(&case.root, SECOND_PROMPT, &[("TOKENPROBE_WORK", "task-9")]);

    let export = checked_export(&case);
    export.assert_main_prompt_in(FIRST_PROMPT, &stamped_in("task-9"));
    // The second prompt was named two pieces of work: it is in neither.
    export.assert_main_prompt_in(SECOND_PROMPT, &outside("sources_disagree"));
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

    let export = checked_export(&case);
    export.assert_main_prompt_in(FIRST_PROMPT, &stamped_in("t1"));
    export.assert_main_prompt_in(SECOND_PROMPT, &outside("stamped_none"));
    assert_eq!(case.work_line("t1")["open"], true);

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
fn each_line_says_where_its_call_stands_on_the_axis_of_work() {
    let Some(case) = Case::new("lines") else {
        return;
    };

    // No prompt submitted: every call with a prompt id is outside, not seen.
    checked_export(&case);

    case.json(&["work", "start", "issue-12", "--session", SESSION]);
    case.submit(FIRST_PROMPT);
    case.json(&["work", "stop", "--session", SESSION]);
    let export = checked_export(&case);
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
    let export = checked_export(&case);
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
                .is_some_and(|text| text.starts_with("where the call stands on the axis of work")),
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
    let export = checked_export(&case);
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
    let export = checked_export(&case);
    let of_agent = export.of_request(TWO_PROMPTS_AGENT_CALL);
    assert_eq!(of_agent["prompt"]["value"], FIRST_PROMPT);
    assert_eq!(
        of_agent["work"],
        json!({"part": "outside", "reason": "run_start_not_seen"})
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
fn marks_that_are_not_one_chain_do_not_stop_the_lines() {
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
/// made inside it started, every call of its main run, by `tool_mark`.
#[test]
fn a_commands_mark_places_by_the_stamp_and_a_tools_mark_by_the_mark() {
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

    let export = checked_export(&case);
    for line in export.of_main_prompt(FIRST_PROMPT) {
        assert_eq!(line["work"], stamped_in("by-command"), "{line}");
        assert_eq!(line["placed"]["marks"], json!([]), "{line}");
    }
    let lines = export.of_main_prompt(SECOND_PROMPT);
    assert!(!lines.is_empty());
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

/// ADR-112: the stamp names the work a command started, and a tool's mark made
/// inside the same prompt names other work. The prompt is in neither, for
/// `marks_disagree`, and each line names the mark that reached its prompt.
#[test]
fn a_stamp_and_a_tools_mark_that_name_different_work_put_the_prompt_outside() {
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

    let export = checked_export(&case);
    export.assert_main_prompt_in(SECOND_PROMPT, &outside("marks_disagree"));
    for line in export.of_main_prompt(SECOND_PROMPT) {
        assert_eq!(
            line["placed"]["marks"],
            json!([{"call": TOOL_MARK_CALL, "says": "start", "work": "by-tool"}]),
            "{line}"
        );
    }
}

/// A variable of the work that is not an id: the stamp does not decide.
const NOT_AN_ID: &str = "two\twords";

/// ADR-112: the stamp of the prompt did not decide (`stamp_undecided`) and a
/// tool's mark made inside it named work. The prompt keeps the stamp's reason,
/// and its lines name the mark.
#[test]
fn a_tools_mark_in_a_prompt_whose_stamp_did_not_decide_does_not_place_it() {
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

    let export = checked_export(&case);
    export.assert_main_prompt_in(SECOND_PROMPT, &outside("stamp_undecided"));
    for line in export.of_main_prompt(SECOND_PROMPT) {
        assert_eq!(
            line["placed"]["marks"],
            json!([{"call": TOOL_MARK_CALL, "says": "start", "work": "held"}]),
            "{line}"
        );
    }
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

    let export = checked_export(&case);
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

    // The order of the lines in the record changes no place.
    let Some(reordered) = subagent_case(
        "subagent_placed_reordered",
        AGENT,
        &[6, 7, 4, 5, 2, 3, 0, 1],
    ) else {
        return;
    };
    let again = checked_export(&reordered);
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

    let export = checked_export(&case);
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

    let export = checked_export(&case);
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

    let export = checked_export(&case);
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
    let export = checked_export(&case);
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

/// The `work` of a line whose call a placement of `basis` put in `id`.
fn placed_in(id: &str, basis: &str) -> Value {
    let tie = if basis == "estimate" {
        "estimate"
    } else {
        "record"
    };
    json!({"part": "groups", "work": id, "tie": tie, "by": "placement", "basis": basis})
}

/// The `work` of a line outside every piece of work for `reason`.
fn outside(reason: &str) -> Value {
    json!({"part": "outside", "reason": reason})
}

/// The `work` of a line whose call the stamp put in `id`.
fn stamped_in(id: &str) -> Value {
    json!({"part": "groups", "work": id, "tie": "record", "by": "stamp"})
}

#[test]
fn a_call_placed_by_an_estimate_says_so_and_keeps_the_place_it_had() {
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

    let export = checked_export(&case);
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
fn a_placement_of_basis_test_says_its_basis_and_a_line_that_is_not_one_writes_nothing() {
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

    // A placement of basis `test` is a record, and says its basis.
    let (code, output, stderr) = case.place_stdin("checker", &[valid]);
    assert_eq!(code, Some(0), "{stderr}");
    assert_eq!(place_end(&output)["written"], "all");
    let export = checked_export(&case);
    assert_eq!(
        export.of_request(TWO_PROMPTS_AGENT_CALL)["work"],
        placed_in("check-1", "test")
    );
    assert_eq!(case.work_line("check-1")["label"], "probe");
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
    let export = checked_export(&case);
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
    let export = checked_export(&case);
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
    let export = checked_export(&case);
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
        let export = checked_export(&case);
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

    // The lines do not stop; each subject is outside, named.
    let export = checked_export(&case);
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
    let export = checked_export(&case);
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
    let export = checked_export(&case);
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

    // Withdrawn, the call's placement no longer holds: the prompt's does.
    place(&["--call", OPENING], &["--withdraw"], &stated);
    let export = checked_export(&case);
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

    // Both are in the document of the works, though no call is in either.
    assert_eq!(case.work_line("issue-12")["open"], true);
    let line = case.work_line("w-decl");
    assert_eq!(line["label"], "s2");
    assert_eq!(line["open"], false);
    assert_eq!(line["marks"], json!([]));

    // A start with no label of a declared work: the work is shown with the
    // declaration's label, by `work status` and by `work export`.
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
    let line = case.work_line("w-decl");
    assert_eq!(line["open"], true);
    assert_eq!(line["label"], "s2");
    assert_eq!(
        line["marks"][0]["scope"],
        json!({"kind": "session", "id": OTHER_SESSION})
    );

    // The calls can be put in the declared work.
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
    checked_export(&case).assert_main_prompt_in(FIRST_PROMPT, &placed_in("w-decl", "stated"));

    // A declaration file that cannot be read decides no place: it is counted
    // with the mark files, not with the place facts' files, and the work is
    // read as not declared, so its label is gone.
    let declarations = case.files_of("work_declarations");
    assert_eq!(declarations.len(), 1, "{declarations:?}");
    fs::write(&declarations[0], "{").expect("the declaration file is damaged");
    assert_eq!(case.work_line("w-decl")["label"], Value::Null);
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
