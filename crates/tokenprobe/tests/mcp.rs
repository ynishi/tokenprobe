//! `tokenprobe mcp`, run as a program after `tokenprobe hook` kept the records
//! of the tool call (ADR-112): the server marks the session and the worktree the
//! records name, never those of its own environment or directory; a call the
//! hook kept no record of, or that carries no id of its tool call, writes
//! nothing; and what is kept holds no argument of the tool and no path.
#![cfg(feature = "cli")]

use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

#[allow(
    dead_code,
    reason = "a helper shared by several test targets; each uses part of it"
)]
#[path = "../../tokenprobe-core/tests/common/mod.rs"]
mod common;
use common::{Sandbox, text};

/// The session the tool call is made in, as the hook's input says.
const CALL_SESSION: &str = "session-of-the-call";
/// The session the server's environment names: never read.
const SERVER_SESSION: &str = "session-of-the-server";
const PROMPT: &str = "prompt-1";
/// A text given as an argument of the tool, which nothing may keep.
const MARKER: &str = "argument-marker-7f3a";

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

struct Case {
    sandbox: Sandbox,
    repo: PathBuf,
    ledger_dir: PathBuf,
}

impl Case {
    fn new(name: &str) -> Option<Self> {
        let sandbox = Sandbox::new(name)?;
        let repo = sandbox.repo("work");
        sandbox.commit(&repo, "initial");
        let ledger_dir = sandbox.path("ledger");
        Some(Self {
            sandbox,
            repo,
            ledger_dir,
        })
    }

    fn run(&self, arguments: &[&str], input: &[u8], env: &[(&str, &str)]) -> Run {
        let mut all = self.sandbox.env();
        all.extend(
            env.iter()
                .map(|(name, value)| (OsString::from(name), OsString::from(value))),
        );
        run_program(arguments, input, &all)
    }

    fn hook(&self, input: &Value) -> Run {
        let run = self.run(
            &["hook", "--ledger", text(&self.ledger_dir)],
            input.to_string().as_bytes(),
            &[],
        );
        assert_eq!(run.code, Some(0), "{}", run.stderr);
        assert_eq!(run.stdout, "", "the hook writes nothing on standard output");
        run
    }

    /// The input of `PreToolUse` for a call `call` of the tool `tool` of
    /// tokenprobe's server, made in the repository.
    fn before(&self, tool: &str, call: &str) -> Value {
        json!({
            "hook_event_name": "PreToolUse",
            "tool_name": format!("mcp__tokenprobe__{tool}"),
            "session_id": CALL_SESSION,
            "prompt_id": PROMPT,
            "cwd": text(&self.repo),
            "tool_use_id": call,
            "transcript_path": "/srv/tokenprobe-test/session.jsonl",
            "tool_input": { "id": MARKER, "label": MARKER }
        })
    }

    /// Serves the requests `lines`, one a line, with the environment naming
    /// another session than the call's; the answers, one a line.
    fn serve(&self, lines: &[Value]) -> Vec<Value> {
        let input: String = lines.iter().map(|line| format!("{line}\n")).collect();
        let run = self.run(
            &["mcp", "--ledger", text(&self.ledger_dir)],
            input.as_bytes(),
            &[("CLAUDE_CODE_SESSION_ID", SERVER_SESSION)],
        );
        assert_eq!(run.code, Some(0), "{}", run.stderr);
        run.stdout
            .lines()
            .map(|line| serde_json::from_str(line).expect("every line is JSON-RPC"))
            .collect()
    }

    fn status(&self, session: &str) -> Value {
        let run = self.run(
            &[
                "--json",
                "--ledger",
                text(&self.ledger_dir),
                "work",
                "status",
                "--session",
                session,
            ],
            b"",
            &[],
        );
        assert_eq!(run.code, Some(0), "{}", run.stderr);
        serde_json::from_str(&run.stdout).expect("JSON")
    }

    /// The files of the ledger, by path, with their bytes.
    fn files(&self) -> Vec<(PathBuf, Vec<u8>)> {
        let mut found = Vec::new();
        collect(&self.ledger_dir, &mut found);
        found.sort();
        found
    }
}

fn collect(dir: &Path, found: &mut Vec<(PathBuf, Vec<u8>)>) {
    for entry in fs::read_dir(dir).expect("the directory is read") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            collect(&path, found);
        } else {
            let bytes = fs::read(&path).expect("the file is read");
            found.push((path, bytes));
        }
    }
}

fn run_program(arguments: &[&str], input: &[u8], env: &[(OsString, OsString)]) -> Run {
    let mut command = Command::new(env!("CARGO_BIN_EXE_tokenprobe"));
    command
        .args(arguments)
        .env_remove("TOKENPROBE_LEDGER")
        .env_remove("TOKENPROBE_WORK")
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .env_remove("XDG_DATA_HOME")
        .env_remove("HOME")
        .env_remove("APPDATA");
    for (name, _) in std::env::vars_os() {
        if name.to_str().is_some_and(|name| name.starts_with("GIT_")) {
            command.env_remove(name);
        }
    }
    for (name, value) in env {
        command.env(name, value);
    }
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().expect("the program runs");
    child
        .stdin
        .take()
        .expect("the program has a standard input")
        .write_all(input)
        .expect("the input is written");
    let output = child.wait_with_output().expect("the program ends");
    Run {
        code: output.status.code(),
        stdout: String::from_utf8(output.stdout).expect("standard output is text"),
        stderr: String::from_utf8(output.stderr).expect("standard error is text"),
    }
}

fn call(id: u64, tool: &str, arguments: Value, tool_use_id: Option<&str>) -> Value {
    let mut params = json!({ "name": tool, "arguments": arguments });
    if let Some(tool_use_id) = tool_use_id {
        params["_meta"] = json!({ "claudecode/toolUseId": tool_use_id });
    }
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": params })
}

fn result_text(answer: &Value) -> &str {
    answer["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
}

fn submit(case: &Case) {
    case.hook(&json!({
        "hook_event_name": "UserPromptSubmit",
        "session_id": CALL_SESSION,
        "prompt_id": PROMPT,
        "prompt": "a prompt made up for the test",
        "cwd": text(&case.repo),
        "transcript_path": "/srv/tokenprobe-test/session.jsonl"
    }));
}

#[test]
fn the_server_marks_the_session_the_hook_kept_for_the_call_not_its_own() {
    let Some(case) = Case::new("mcp_session_of_the_call") else {
        return;
    };
    submit(&case);
    case.hook(&case.before("work_start", "toolu_start"));
    let answers = case.serve(&[
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18"}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        call(2, "work_start", json!({ "id": "w-151", "label": "tools" }), Some("toolu_start")),
    ]);
    assert_eq!(answers.len(), 2, "{answers:?}");
    assert_eq!(
        answers[1]["result"]["isError"],
        json!(false),
        "{}",
        result_text(&answers[1])
    );
    assert!(result_text(&answers[1]).contains("toolu_start"));
    assert!(result_text(&answers[1]).contains(PROMPT));
    // The mark is in the call's session, and none is in the server's.
    assert_eq!(case.status(CALL_SESSION)["open"]["work"], json!("w-151"));
    assert_eq!(case.status(SERVER_SESSION)["open"], Value::Null);

    // The same tool call sent again writes nothing more.
    let before = case.files();
    let again = case.serve(&[call(
        3,
        "work_start",
        json!({ "id": "w-151", "label": "tools" }),
        Some("toolu_start"),
    )]);
    assert_eq!(again[0]["result"]["isError"], json!(false));
    assert!(result_text(&again[0]).contains("nothing was written again"));
    assert_eq!(case.files(), before);
}

#[test]
fn the_worktree_of_a_mark_is_the_one_the_hook_kept_and_a_say_is_tied_to_its_call() {
    let Some(case) = Case::new("mcp_worktree_of_the_call") else {
        return;
    };
    submit(&case);
    case.hook(&case.before("work_start", "toolu_wt"));
    case.hook(&case.before("work_say", "toolu_say"));
    let answers = case.serve(&[
        call(
            1,
            "work_start",
            json!({ "id": "w-tree", "scope": "worktree" }),
            Some("toolu_wt"),
        ),
        call(
            2,
            "work_say",
            json!({ "id": "w-tree", "says": "done" }),
            Some("toolu_say"),
        ),
        call(3, "work_status", json!({}), None),
    ]);
    for answer in &answers {
        assert_eq!(
            answer["result"]["isError"],
            json!(false),
            "{}",
            result_text(answer)
        );
    }
    // The server ran in another directory, in no worktree of the sandbox: the
    // work is open in a worktree scope, the call's, and in no session scope.
    let status = result_text(&answers[2]);
    assert!(
        status.contains("scopes with work open, of the whole ledger: 1"),
        "{status}"
    );
    // The line of the open scope itself: `  worktree <12 characters>: w-tree`.
    let scopes: Vec<&str> = status
        .lines()
        .filter(|line| line.starts_with("  ") && line.ends_with(": w-tree"))
        .collect();
    assert_eq!(scopes.len(), 1, "{status}");
    let short = scopes[0]
        .strip_prefix("  worktree ")
        .and_then(|rest| rest.strip_suffix(": w-tree"))
        .unwrap_or_default();
    assert!(
        short.len() == 12 && short.chars().all(|c| c.is_ascii_hexdigit()),
        "{status}"
    );
    let json = case.status(CALL_SESSION);
    let open = json["open_scopes"].as_array().cloned().unwrap_or_default();
    assert_eq!(open.len(), 1, "{json}");
    assert_eq!(open[0]["scope"]["kind"], json!("worktree"), "{json}");
    assert_eq!(open[0]["scope"]["id"].as_str().map(str::len), Some(64));
    assert_eq!(open[0]["work"], json!("w-tree"), "{json}");
    assert_eq!(json["open"], Value::Null);
    assert_eq!(case.status(SERVER_SESSION)["open"], Value::Null);
    // The statement is tied to its tool call.
    assert!(
        result_text(&answers[1]).contains("toolu_say"),
        "{}",
        result_text(&answers[1])
    );
}

#[test]
fn a_call_with_no_record_or_no_id_or_another_tool_writes_nothing_and_says_why() {
    let Some(case) = Case::new("mcp_refused") else {
        return;
    };
    submit(&case);
    // The tie of a call of work_say does not let work_start write.
    case.hook(&case.before("work_say", "toolu_other_tool"));
    // A tie with no worktree: a call whose input had no directory.
    let mut no_dir = case.before("work_start", "toolu_no_dir");
    if let Some(input) = no_dir.as_object_mut() {
        input.remove("cwd");
    }
    case.hook(&no_dir);
    let before = case.files();
    let answers = case.serve(&[
        call(1, "work_start", json!({ "id": "w" }), None),
        call(
            2,
            "work_start",
            json!({ "id": "w" }),
            Some("toolu_never_hooked"),
        ),
        call(
            3,
            "work_start",
            json!({ "id": "w" }),
            Some("toolu_other_tool"),
        ),
        call(
            4,
            "work_start",
            json!({ "id": "w", "scope": "worktree" }),
            Some("toolu_no_dir"),
        ),
        call(
            5,
            "work_say",
            json!({ "id": "w", "says": "done" }),
            Some("toolu_never_hooked"),
        ),
    ]);
    let words: Vec<&str> = answers
        .iter()
        .map(|answer| {
            assert_eq!(answer["result"]["isError"], json!(true), "{answer}");
            result_text(answer).split(':').next().unwrap_or_default()
        })
        .collect();
    assert_eq!(
        words,
        [
            "no_tool_call",
            "not_tied",
            "other_tool",
            "worktree_not_tied",
            "not_tied"
        ]
    );
    assert_eq!(case.files(), before, "nothing was written");
}

#[test]
fn the_hook_keeps_no_argument_of_the_tool_and_no_path() {
    let Some(case) = Case::new("mcp_keeps_no_argument") else {
        return;
    };
    case.hook(&case.before("work_start", "toolu_kept"));
    case.hook(&case.before("work_say", "toolu_kept_say"));
    let repo = text(&case.repo).to_owned();
    for (path, bytes) in case.files() {
        let content = String::from_utf8_lossy(&bytes);
        assert!(!content.contains(MARKER), "{}", path.display());
        assert!(!content.contains(&repo), "{}", path.display());
    }
}

#[test]
fn the_status_of_the_tools_answers_without_a_record_of_its_call() {
    let Some(case) = Case::new("mcp_status_untied") else {
        return;
    };
    submit(&case);
    let answers = case.serve(&[call(1, "work_status", json!({}), None)]);
    assert_eq!(
        answers[0]["result"]["isError"],
        json!(false),
        "{}",
        result_text(&answers[0])
    );
    assert!(result_text(&answers[0]).contains("scopes with work open, of the whole ledger: 0"));
}
