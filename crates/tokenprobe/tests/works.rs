//! `work export`, run as the program (ADR-111, ADR-114, ADR-145): the works and
//! the commits are written as the document `tokenprobe.works`, each commit in
//! the piece of work of the tool calls that made it, or where its own work
//! placement puts it. The last test walks the documents of every command and
//! checks that one that writes a time states its form (ADR-136).
//!
//! The ledgers are made from records the test writes: a main run of one
//! session whose call in each prompt holds one Bash tool use, and, for the
//! tests of a subagent, a subagent's run started by a tool call of the first
//! prompt. Each prompt is submitted under the piece of work the test names, as
//! the hook of a submitted prompt stamps it. The commit sightings are written
//! by the core from the test, in the forms a hook keeps (ADR-75): the output
//! printed a short hash, an entry was added in the call's span, or a journal
//! could not be read. The repository is made with the real `git`; every test
//! passes without checking anything where git is missing.
#![cfg(feature = "cli")]

use std::fs;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicI64, Ordering};

use serde_json::{Value, json};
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
use tokenprobe::infra::rfc3339::{parse_time, time_text};

const SESSION: &str = "e1000000-0000-4000-8000-000000000000";
/// The prompts of the main run, in order.
const PROMPTS: [&str; 4] = [
    "e1000000-0000-4000-8000-0000000000b1",
    "e1000000-0000-4000-8000-0000000000b2",
    "e1000000-0000-4000-8000-0000000000b3",
    "e1000000-0000-4000-8000-0000000000b4",
];
/// The Bash tool call of the main run's call in each prompt.
const TOOLS: [&str; 4] = [
    "toolu_e1000000000000000000001",
    "toolu_e1000000000000000000002",
    "toolu_e1000000000000000000003",
    "toolu_e1000000000000000000004",
];
/// The main run's call in each prompt.
const REQUESTS: [&str; 4] = [
    "req_e10200000000000000000001",
    "req_e10200000000000000000002",
    "req_e10200000000000000000003",
    "req_e10200000000000000000004",
];
/// The subagent, the tool call of the first prompt that started it, its call
/// answering its opening instruction and the Bash tool call of that call.
const AGENT: &str = "ae100000000000001";
const STARTED_BY: &str = "toolu_e1000000000000000000011";
const AGENT_REQUEST: &str = "req_e10200000000000000000011";
const AGENT_TOOL: &str = "toolu_e1000000000000000000012";
/// A Bash tool call of the subagent no record holds the tool use of.
const AGENT_TOOL_NOT_SEEN: &str = "toolu_e1000000000000000000013";
/// The method an estimate names.
const METHOD: &str = "window-1";

// ---- the program ---------------------------------------------------------------------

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
        .join("works")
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

/// What a run of the program left.
struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

// ---- the repository ------------------------------------------------------------------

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
    Repo {
        dir: repo,
        on_main,
        dropped,
        wip,
        also_main,
    }
}

// ---- the records -----------------------------------------------------------------------

/// The uuid of the line `n` of the records.
fn line_id(n: u32) -> String {
    format!("e1000000-0000-4000-8000-{n:012x}")
}

/// A user line `n` of the record of `agent` (none: the main run) carrying
/// `prompt`, with no parent when `parent` is none.
fn user_line(n: u32, parent: Option<u32>, agent: Option<&str>, prompt: &str) -> Value {
    let mut line = json!({
        "type": "user",
        "uuid": line_id(n),
        "parentUuid": parent.map(line_id),
        "sessionId": SESSION,
        "timestamp": "2026-12-02T05:00:00.000Z",
        "promptId": prompt,
        "message": {"role": "user", "content": "placeholder"},
    });
    if let Some(agent) = agent {
        line["agentId"] = json!(agent);
        line["isSidechain"] = json!(true);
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
            "stop_reason": "tool_use",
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

/// A Bash tool use `id`.
fn bash(id: &str) -> Value {
    json!({"type": "tool_use", "id": id, "name": "Bash",
           "input": {"command": "placeholder"}})
}

/// The records of the session: in each of the four prompts the main run makes
/// one call holding the Bash tool use of that prompt. With `agent`, the call of
/// the first prompt also starts [`AGENT`] with [`STARTED_BY`], and the record of
/// [`AGENT`] holds its opening instruction and the call answering it, which
/// holds the Bash tool use [`AGENT_TOOL`]; its two lines are written in the
/// order `agent` gives (a permutation of `[0, 1]`).
fn records(agent: Option<[usize; 2]>) -> Vec<(String, String)> {
    let mut main = Vec::new();
    let mut parent = None;
    for (at, prompt) in PROMPTS.iter().enumerate() {
        let n = u32::try_from(at).expect("small") * 2 + 1;
        main.push(user_line(n, parent, None, prompt));
        let mut content = vec![bash(TOOLS[at])];
        if at == 0 && agent.is_some() {
            content.push(
                json!({"type": "tool_use", "id": STARTED_BY, "name": "Agent",
                                "input": {"description": "placeholder", "prompt": "placeholder"}}),
            );
        }
        main.push(response_line(n + 1, n, REQUESTS[at], None, json!(content)));
        parent = Some(n + 1);
    }
    let jsonl = |lines: Vec<&Value>| {
        lines
            .iter()
            .map(|line| format!("{line}\n"))
            .collect::<String>()
    };
    let mut files = vec![(format!("{SESSION}.jsonl"), jsonl(main.iter().collect()))];
    if let Some(order) = agent {
        let of_agent = [
            user_line(101, None, Some(AGENT), PROMPTS[0]),
            response_line(
                102,
                101,
                AGENT_REQUEST,
                Some(AGENT),
                json!([bash(AGENT_TOOL)]),
            ),
        ];
        files.push((
            format!("{SESSION}/subagents/agent-{AGENT}.jsonl"),
            jsonl(order.iter().map(|at| &of_agent[*at]).collect()),
        ));
        files.push((
            format!("{SESSION}/subagents/agent-{AGENT}.meta.json"),
            json!({"agentType": "general-purpose", "description": "placeholder",
                   "toolUseId": STARTED_BY})
            .to_string(),
        ));
    }
    files
}

// ---- what a hook keeps ----------------------------------------------------------------

fn hash_of(text: &str) -> CommitHash {
    CommitHash::from_object(ObjectHash::try_from(text).expect("a full hash"))
}

/// The main run of the session, or the run of `agent`.
fn run_of(agent: Option<&str>) -> SeenRun {
    let place = match agent {
        None => SeenPlace::Main,
        Some(id) => SeenPlace::Agent(AgentId::try_from(id).expect("valid")),
    };
    SeenRun::new(SessionId::try_from(SESSION).expect("valid"), place)
}

/// The short hash of `commit` printed in the output, as the repository
/// answered it.
fn printed(commit: &str) -> Printed {
    let short = ShortHash::try_from(&commit[..7]).expect("7 hex digits");
    Printed::Answered(
        HashLookup::new(short, vec![Candidate::Commit(hash_of(commit))]).expect("a prefix"),
    )
}

/// A call that succeeded and whose output printed the short hashes of
/// `commits`.
fn printing(commits: &[&str]) -> CallEnd {
    CallEnd::Succeeded(commits.iter().copied().map(printed).collect())
}

/// The span of a call over the one journal `journal`, marked with `mark`,
/// whose entries from the place of the mark are `tail`.
fn span_of(journal: u8, mark: JournalMark, tail: Vec<JournalEntry>) -> CallSpan {
    let marks = HeadMarks::new(NonEmpty::with_head(
        (JournalId::from_sha256(&[journal; 32]), mark),
        vec![],
    ))
    .expect("one journal");
    let now = JournalsNow::new(vec![]).expect("none listed");
    CallSpan::Journals(marks.since(&now, |_| Tail::Entries(tail.clone())))
}

/// The span of a call in which the entries of `added` were added to the
/// journal `journal` after its mark: none when `added` is empty. Two calls of
/// one run must not be given the same journal for the same commit, or their
/// spans hold one entry together.
fn adding(journal: u8, added: &[&str]) -> CallSpan {
    let place = JournalPlace::new(NonZeroU64::new(3).expect("1 or more"));
    let newest = JournalEntry::new(hash_of(&"0".repeat(40)), EntryKind::Other { old: None });
    let mark = JournalMark::Kept(Position::new(place, newest.clone()));
    let mut tail = vec![newest];
    tail.extend(
        added
            .iter()
            .map(|commit| JournalEntry::new(hash_of(commit), EntryKind::Other { old: None })),
    );
    span_of(journal, mark, tail)
}

/// What the hook after the tool call `id` of `run` keeps.
fn sighting(run: &SeenRun, id: &str, end: CallEnd, span: CallSpan) -> SightingContent {
    SightingContent::new(
        run.clone(),
        SightedCall::Identified {
            id: ToolCallId::try_from(id).expect("valid"),
            end,
            span,
        },
    )
}

/// What the hook after a tool call of `run` keeps when its input carried no id.
fn unidentified(run: &SeenRun, end: CallEnd) -> SightingContent {
    SightingContent::new(run.clone(), SightedCall::Unidentified { end })
}

// ---- one test's ledger -----------------------------------------------------------------

/// One test's directory: the ledger of [`records`], and the repository.
struct World {
    root: PathBuf,
    ledger: PathBuf,
    repo: Repo,
}

/// A document of `tokenprobe.works`: its header, its lines of works and of
/// commits, its end line, and the text written.
struct Works {
    header: Value,
    works: Vec<Value>,
    commits: Vec<Value>,
    end: Value,
}

impl Works {
    /// The line of the work `id`.
    fn work(&self, id: &str) -> &Value {
        self.works
            .iter()
            .find(|line| line["work"] == id)
            .unwrap_or_else(|| panic!("no line of the work {id}"))
    }

    /// The line of the commit `commit`.
    fn commit(&self, commit: &str) -> &Value {
        self.commits
            .iter()
            .find(|line| line["commit"] == commit)
            .unwrap_or_else(|| panic!("no line of the commit {commit}"))
    }
}

impl World {
    /// A ledger of [`records`] imported and a repository, or none where git is
    /// missing.
    fn new(name: &str, agent: Option<[usize; 2]>) -> Option<Self> {
        if !git_is_there() {
            return None;
        }
        let root = fresh_dir(name);
        let ledger = root.join("ledger");
        let records_dir = root.join("records");
        for (path, text) in records(agent) {
            let file = records_dir.join(path);
            fs::create_dir_all(file.parent().expect("a directory")).expect("the directory is made");
            fs::write(&file, text).expect("the record is written");
        }
        let repo = repository(&root);
        let world = Self { root, ledger, repo };
        let run = world.run(&["import", text_of(&records_dir)], b"");
        assert_eq!(run.code, Some(0), "{}", run.stderr);
        Some(world)
    }

    /// Runs `tokenprobe --ledger <the ledger> <arguments>` in the directory of
    /// the test, with `input` on standard input.
    fn run(&self, arguments: &[&str], input: &[u8]) -> Run {
        use std::io::Write as _;

        let mut command = Command::new(env!("CARGO_BIN_EXE_tokenprobe"));
        command
            .current_dir(&self.root)
            .arg("--ledger")
            .arg(&self.ledger)
            .args(arguments)
            .env_remove("TOKENPROBE_LEDGER")
            .env_remove("TOKENPROBE_WORK")
            .env_remove("CLAUDE_CODE_SESSION_ID")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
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
        let run = self.run(&all, b"");
        assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
        assert_eq!(run.stderr, "");
        serde_json::from_str(&run.stdout).expect("standard output is one JSON document")
    }

    /// Runs the hook a submitted prompt runs, for `prompt`.
    fn submit(&self, prompt: &str) {
        let input = json!({
            "hook_event_name": "UserPromptSubmit",
            "session_id": SESSION,
            "prompt_id": prompt,
            "prompt": "a prompt made up for the test",
            "cwd": text_of(&self.root),
        })
        .to_string();
        let run = self.run(&["hook"], input.as_bytes());
        assert_eq!(run.code, Some(0), "{}", run.stderr);
        assert_eq!(run.stdout, "");
        assert_eq!(run.stderr, "");
    }

    /// Submits `prompt` with the work `work` open, then stops it.
    fn in_work(&self, work: &str, prompt: &str) {
        self.json(&["work", "start", work, "--session", SESSION]);
        self.submit(prompt);
        self.json(&["work", "stop", "--session", SESSION]);
    }

    /// Calls the tool `tool` of tokenprobe's server with `arguments`, as the
    /// tool call `call` of the main run made in `prompt` (ADR-112): the hook
    /// before the call keeps its records, then `tokenprobe mcp` answers the
    /// call, which it does without an error.
    fn by_tool(&self, tool: &str, call: &str, prompt: &str, arguments: Value) {
        let input = json!({
            "hook_event_name": "PreToolUse",
            "session_id": SESSION,
            "prompt_id": prompt,
            "tool_name": format!("mcp__tokenprobe__{tool}"),
            "tool_use_id": call,
            "tool_input": {},
            "cwd": text_of(&self.root),
        })
        .to_string();
        let run = self.run(&["hook"], input.as_bytes());
        assert_eq!(run.code, Some(0), "{}", run.stderr);
        assert_eq!(run.stdout, "");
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
        let run = self.run(&["mcp"], format!("{request}\n").as_bytes());
        assert_eq!(run.code, Some(0), "{}", run.stderr);
        let answer: Value =
            serde_json::from_str(run.stdout.trim_end()).expect("one answer of JSON-RPC");
        assert_eq!(answer["result"]["isError"], json!(false), "{answer}");
    }

    /// Keeps `contents` as the hook after a tool call keeps them.
    fn keep(&self, contents: Vec<SightingContent>) {
        let files = FileLedger::open(&self.ledger).expect("opened");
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

    /// `work export`, which succeeds.
    fn works(&self) -> Works {
        let run = self.run(&["work", "export"], b"");
        assert_eq!(run.code, Some(0), "stderr: {}", run.stderr);
        let mut lines: Vec<Value> = run
            .stdout
            .lines()
            .map(|line| serde_json::from_str(line).expect("a line is one JSON value"))
            .collect();
        assert!(lines.len() >= 2, "{}", run.stdout);
        let end = lines.pop().expect("an end line");
        let header = lines.remove(0);
        assert_eq!(header["kind"], "header");
        assert_eq!(end["kind"], "end");
        let (works, commits): (Vec<Value>, Vec<Value>) =
            lines.into_iter().partition(|line| line["kind"] == "work");
        for line in &commits {
            assert_eq!(line["kind"], "commit", "{line}");
        }
        Works {
            header,
            works,
            commits,
            end,
        }
    }

    /// `work place --commit <commit>` sent by `person`, asked of the
    /// repository, saying `says` (`--work <ID>` or `--none`) with `basis` (and
    /// the method, for an estimate), which is kept; gives the files it wrote.
    fn place_commit(&self, commit: &str, says: &[&str], basis: &str) -> Vec<PathBuf> {
        let placements = self.ledger.join("work_placements");
        let before = files_under(&placements);
        let mut arguments = vec![
            "work",
            "place",
            "--writer",
            "person",
            "--repository",
            text_of(&self.repo.dir),
            "--commit",
            commit,
            "--basis",
            basis,
        ];
        arguments.extend_from_slice(says);
        if basis == "estimate" {
            arguments.extend_from_slice(&["--method", METHOD]);
        }
        let placed = self.json(&arguments);
        assert_eq!(placed["result"], "kept", "{placed}");
        assert_eq!(placed["subject"], "commit", "{placed}");
        assert_eq!(placed["session"], Value::Null, "{placed}");
        assert_eq!(placed["id"], commit, "{placed}");
        files_under(&placements)
            .into_iter()
            .filter(|file| !before.contains(file))
            .collect()
    }
}

/// The part of a commit's place in the work `id`, tied by `tie`.
fn groups(id: &str, tie: &str) -> Value {
    json!({"part": "groups", "work": id, "tie": tie})
}

/// The part of a commit's place in no work, for `reason`.
fn outside_for(reason: &str) -> Value {
    json!({"part": "outside", "reason": reason})
}

/// The place `part` with what decided it (ADR-114): `by` (`makers` or
/// `placement`), `over` (the makers' reason a placement decided over, or
/// null), `beside` (what the commit's own placement says beside its makers'
/// piece of work, or null) and `breakage` (the word of its broken chain, or
/// null); without `late`, which [`without_late`] checks apart.
fn decided(part: Value, by: &str, over: Value, beside: Value, breakage: Value) -> Value {
    let mut place = part;
    place["by"] = json!(by);
    place["over"] = over;
    place["beside"] = beside;
    place["breakage"] = breakage;
    place
}

/// The place of a commit its makers put in the work `id`, tied by `tie`, with
/// no placement of its own written beside it.
fn in_work(id: &str, tie: &str) -> Value {
    let mut place = decided(
        groups(id, tie),
        "makers",
        Value::Null,
        Value::Null,
        Value::Null,
    );
    place["late"] = Value::Null;
    place
}

/// The place of a commit its makers put in no work, for `reason`, with no
/// placement of its own deciding.
fn outside(reason: &str) -> Value {
    let mut place = decided(
        outside_for(reason),
        "makers",
        Value::Null,
        Value::Null,
        Value::Null,
    );
    place["late"] = Value::Null;
    place
}

/// The place `work` of a commit with its `late` taken out, once `late` is
/// checked: null when `basis` is none, else the placement `person` sent with
/// `work place --commit`, of `basis`, with the method when an estimate, no
/// batch and no key.
fn without_late(work: &Value, basis: Option<&str>) -> Value {
    let mut work = work.clone();
    let late = work
        .as_object_mut()
        .expect("a place is an object")
        .remove("late")
        .unwrap_or_else(|| panic!("a place has `late`"));
    match basis {
        None => assert_eq!(late, Value::Null),
        Some(basis) => {
            assert_eq!(late["basis"], basis, "{late}");
            let method = if basis == "estimate" {
                json!(METHOD)
            } else {
                Value::Null
            };
            assert_eq!(late["method"], method, "{late}");
            assert_eq!(late["writer"], "person", "{late}");
            assert_eq!(late["batch"], Value::Null, "{late}");
            assert_eq!(late["key"], Value::Null, "{late}");
            assert!(late["placed_at"].is_string(), "{late}");
        }
    }
    work
}

/// The tool calls of `made_by` of a commit line, in order.
fn makers(line: &Value) -> Vec<&str> {
    line["made_by"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|maker| maker["tool_call"].as_str().expect("an id"))
        .collect()
}

/// Every file under `dir`, at any depth, in the order of their paths; none
/// when `dir` is not there.
fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(at) = dirs.pop() {
        let Ok(entries) = fs::read_dir(&at) else {
            continue;
        };
        for entry in entries {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                dirs.push(path);
            } else {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

// ---- the tests ---------------------------------------------------------------------------

/// ADR-111, ADR-61: the commit is in the work of the call whose span added it,
/// not of a later call that only printed its hash (`git log`); the call that
/// printed it is not among its makers.
#[test]
fn a_commit_is_in_the_work_of_the_call_that_made_it_not_of_one_that_printed_it_later() {
    let Some(world) = World::new("made_and_printed", None) else {
        return;
    };
    world.in_work("w-made", PROMPTS[0]);
    world.in_work("w-printed", PROMPTS[1]);
    let run = run_of(None);
    let commit = world.repo.on_main.as_str();
    world.keep(vec![
        sighting(&run, TOOLS[0], printing(&[commit]), adding(1, &[commit])),
        sighting(&run, TOOLS[1], printing(&[commit]), adding(2, &[])),
    ]);

    let works = world.works();
    assert_eq!(works.commits.len(), 1);
    let line = works.commit(commit);
    assert_eq!(line["link"], "record");
    assert_eq!(line["work"], in_work("w-made", "record"));
    assert_eq!(makers(line), [TOOLS[0]]);
    assert_eq!(line["made_by"][0]["session"], SESSION);
    assert_eq!(line["made_by"][0]["evidence"], "named_and_added");
}

/// The tool call of tokenprobe's tools that marks work inside the first prompt.
const TOOL_MARK_CALL: &str = "toolu_e1000000000000000000091";

/// ADR-111, ADR-112: the first prompt is submitted with no work open, and a
/// tool's mark made inside it starts work. The commit the prompt's Bash tool
/// call made is in that work, tied by record, through the place of the tool
/// call that made it, as the calls of the prompt are.
#[test]
fn a_commit_made_in_a_prompt_a_tools_mark_put_in_work_is_in_that_work() {
    let Some(world) = World::new("tool_mark_commit", None) else {
        return;
    };
    world.submit(PROMPTS[0]);
    world.by_tool(
        "work_start",
        TOOL_MARK_CALL,
        PROMPTS[0],
        json!({ "id": "w-tool" }),
    );
    let run = run_of(None);
    let commit = world.repo.on_main.as_str();
    world.keep(vec![sighting(
        &run,
        TOOLS[0],
        printing(&[commit]),
        adding(1, &[commit]),
    )]);

    let works = world.works();
    let line = works.commit(commit);
    assert_eq!(line["link"], "record");
    assert_eq!(line["work"], in_work("w-tool", "record"));
    assert_eq!(makers(line), [TOOLS[0]]);
    assert_eq!(works.work("w-tool")["open"], true);
}

/// ADR-111, ADR-61 (an estimate): a failed call added the commit's entry in work A, a
/// later call of work B printed its hash. The link is an estimate, the commit
/// is in A, made by the failed call alone, and its makers do not disagree.
#[test]
fn a_commit_added_in_a_failed_call_is_in_its_work_and_a_later_print_does_not_split_it() {
    let Some(world) = World::new("failed_and_printed", None) else {
        return;
    };
    world.in_work("w-failed", PROMPTS[0]);
    world.in_work("w-printed", PROMPTS[1]);
    let run = run_of(None);
    let commit = world.repo.on_main.as_str();
    world.keep(vec![
        sighting(&run, TOOLS[0], CallEnd::Failed, adding(1, &[commit])),
        sighting(&run, TOOLS[1], printing(&[commit]), adding(2, &[])),
    ]);

    let works = world.works();
    let line = works.commit(commit);
    assert_eq!(line["link"], "estimate");
    assert_eq!(line["work"], in_work("w-failed", "record"));
    assert_eq!(makers(line), [TOOLS[0]]);
    assert_eq!(line["made_by"][0]["evidence"], "added_in_failed_call");
}

/// ADR-111: a commit is outside any work, with its reason: printed only, by an
/// identified call or by a call with no id (`maker_not_in_span`, no maker, not
/// in the work of the call that printed it); linked by a correction
/// (`linked_by_correction`); added by two calls of one run in two pieces of
/// work (`makers_disagree`).
#[test]
fn a_commit_no_tool_call_can_be_said_to_have_made_is_outside_with_its_reason() {
    let Some(world) = World::new("outside_reasons", None) else {
        return;
    };
    world.in_work("w-one", PROMPTS[0]);
    world.in_work("w-two", PROMPTS[1]);
    let run = run_of(None);
    let repo = &world.repo;
    world.keep(vec![
        // Two calls of one run each add an entry of `on_main`, in two journals,
        // in two pieces of work.
        sighting(
            &run,
            TOOLS[0],
            printing(&[]),
            adding(1, &[repo.on_main.as_str()]),
        ),
        // The second also prints `dropped`, which no span added.
        sighting(
            &run,
            TOOLS[1],
            printing(&[repo.dropped.as_str()]),
            adding(2, &[repo.on_main.as_str()]),
        ),
        // A call with no id prints `wip`.
        unidentified(&run, printing(&[repo.wip.as_str()])),
        // A call with no id of another run prints `also_main`: its claim lets
        // a correction reach the commit (ADR-78), and the correction below
        // names the main run, which the rule does not link it to, so the
        // correction makes the link (ADR-79). A correction naming the run the
        // rule links would only check the rule's link.
        unidentified(&run_of(Some(AGENT)), printing(&[repo.also_main.as_str()])),
    ]);
    let corrected = world.json(&[
        "correct",
        "made",
        repo.also_main.as_str(),
        "--session",
        SESSION,
    ]);
    assert_eq!(corrected["kept"], "new", "{corrected}");

    let works = world.works();
    for (commit, reason) in [
        (repo.on_main.as_str(), "makers_disagree"),
        (repo.dropped.as_str(), "maker_not_in_span"),
        (repo.wip.as_str(), "maker_not_in_span"),
        (repo.also_main.as_str(), "linked_by_correction"),
    ] {
        let line = works.commit(commit);
        assert_eq!(line["link"], "estimate", "{commit}");
        assert_eq!(line["work"], outside(reason), "{commit}");
    }
    // The makers of the commit that two calls added are both; the others have
    // none.
    assert_eq!(
        makers(works.commit(repo.on_main.as_str())),
        [TOOLS[0], TOOLS[1]]
    );
    for commit in [
        repo.dropped.as_str(),
        repo.wip.as_str(),
        repo.also_main.as_str(),
    ] {
        assert_eq!(works.commit(commit)["made_by"], json!([]), "{commit}");
    }
}

/// ADR-111, ADR-109: a subagent's commit is in the work of the instruction its run
/// answers, through the tool call that started the run (ADR-109), whatever the
/// order of the lines of its record; one whose tool use no record holds is
/// outside with `tool_call_not_seen`.
#[test]
fn a_subagents_commit_is_in_the_work_of_the_instruction_its_run_answers() {
    let mut placed = Vec::new();
    for (name, order) in [
        ("subagent_commit", [0, 1]),
        ("subagent_commit_reordered", [1, 0]),
    ] {
        let Some(world) = World::new(name, Some(order)) else {
            return;
        };
        world.in_work("w-started", PROMPTS[0]);
        world.in_work("w-later", PROMPTS[1]);
        let agent = run_of(Some(AGENT));
        let repo = &world.repo;
        world.keep(vec![
            sighting(
                &agent,
                AGENT_TOOL,
                printing(&[repo.on_main.as_str()]),
                adding(1, &[repo.on_main.as_str()]),
            ),
            sighting(
                &agent,
                AGENT_TOOL_NOT_SEEN,
                printing(&[repo.dropped.as_str()]),
                adding(2, &[repo.dropped.as_str()]),
            ),
        ]);

        let works = world.works();
        let made = works.commit(repo.on_main.as_str());
        assert_eq!(made["link"], "record");
        assert_eq!(made["work"], in_work("w-started", "record"));
        assert_eq!(makers(made), [AGENT_TOOL]);
        let not_seen = works.commit(repo.dropped.as_str());
        assert_eq!(not_seen["work"], outside("tool_call_not_seen"));
        assert_eq!(makers(not_seen), [AGENT_TOOL_NOT_SEEN]);
        placed.push((made["work"].clone(), not_seen["work"].clone()));
    }
    assert_eq!(placed[0], placed[1]);
}

/// The ledger of a placement of basis `estimate`: the first prompt is
/// submitted in no work, and a placement of basis `estimate` puts it in
/// `w-estimated`; the Bash call of that prompt printed `on_main` and added its
/// entry in its span, a record.
fn estimate_world(name: &str) -> Option<World> {
    let world = World::new(name, None)?;
    world.submit(PROMPTS[0]);
    world.json(&["work", "declare", "w-estimated"]);
    world.json(&[
        "work",
        "place",
        "--writer",
        "person",
        "--session",
        SESSION,
        "--prompt",
        PROMPTS[0],
        "--work",
        "w-estimated",
        "--basis",
        "estimate",
        "--method",
        METHOD,
    ]);
    let run = run_of(None);
    let commit = world.repo.on_main.as_str();
    world.keep(vec![sighting(
        &run,
        TOOLS[0],
        printing(&[commit]),
        adding(1, &[commit]),
    )]);
    Some(world)
}

/// A prompt put in a piece of work by a placement of basis `estimate` ties the
/// commit its call made by `estimate`, while its link is a record (ADR-111).
#[test]
fn a_commit_whose_maker_an_estimate_placed_is_tied_by_estimate() {
    let Some(world) = estimate_world("placed_by_estimate") else {
        return;
    };
    let works = world.works();
    let line = works.commit(world.repo.on_main.as_str());
    assert_eq!(line["link"], "record");
    assert_eq!(line["work"], in_work("w-estimated", "estimate"));
    assert_eq!(makers(line), [TOOLS[0]]);
}

/// ADR-110: a declaration file that cannot be read decides no place. The end
/// line of `work export` counts it in `work_damaged_files`, and not in
/// `place_damaged_files`, which names what an export names.
#[test]
fn a_damaged_declaration_file_is_a_work_file_and_not_a_place_file() {
    let Some(world) = World::new("work_damaged_files", None) else {
        return;
    };
    world.in_work("w-made", PROMPTS[0]);
    world.json(&["work", "declare", "w-declared", "--label", "later"]);
    let clean = world.works();
    for member in ["place_damaged_files", "work_damaged_files"] {
        assert_eq!(
            clean.end[member],
            json!({"count": 0, "files": []}),
            "{member}"
        );
    }

    let declarations = files_under(&world.ledger.join("work_declarations"));
    assert_eq!(declarations.len(), 1, "{declarations:?}");
    fs::write(&declarations[0], "{").expect("the declaration file is damaged");

    let run = world.run(&["work", "export"], b"");
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert!(run.stderr.contains("work_damaged_files"), "{}", run.stderr);
    let works = world.works();
    assert_eq!(
        works.end["place_damaged_files"],
        json!({"count": 0, "files": []})
    );
    assert_eq!(works.end["work_damaged_files"]["count"], 1);
    let paths: Vec<&str> = works.end["work_damaged_files"]["files"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|file| file["path"].as_str().expect("a path"))
        .collect();
    assert!(paths[0].contains("work_declarations"), "{paths:?}");
    // The work is not declared.
    assert!(works.works.iter().all(|line| line["work"] != "w-declared"));
}

/// The notice of a file that could not be read sends the reader to what names
/// it: the end line of the lines, for a label as for a commit sighting, which
/// `report` does not name.
#[test]
fn the_notice_of_a_damaged_file_names_where_the_file_is_named() {
    let Some(world) = World::new("damaged_notice", None) else {
        return;
    };
    let sorted = ["classes", "--template", "conventional", "--sorted"];
    let before = files_under(&world.ledger);
    world.json(&["label", "--session", SESSION, "fix"]);
    world.keep(vec![sighting(
        &run_of(None),
        TOOLS[0],
        printing(&[&world.repo.on_main]),
        adding(1, &[&world.repo.on_main]),
    )]);
    let kept: Vec<PathBuf> = files_under(&world.ledger)
        .into_iter()
        .filter(|path| !before.contains(path))
        .collect();
    assert!(kept.len() >= 2, "{kept:?}");
    for path in &kept {
        fs::write(path, "{").expect("the file is damaged");
    }
    for arguments in [&sorted[..], &["work", "export"]] {
        let run = world.run(arguments, b"");
        assert_eq!(run.code, Some(0), "{}", run.stderr);
        assert!(
            run.stderr.contains("damaged_files of the end line names"),
            "{arguments:?}: {}",
            run.stderr
        );
        assert!(!run.stderr.contains("report names"), "{}", run.stderr);
        let end: Value = serde_json::from_str(run.stdout.lines().last().expect("an end line"))
            .expect("a line is one JSON value");
        assert_ne!(end["damaged_files"]["count"], 0, "{arguments:?}: {end}");
    }
}

/// A ledger an unreleased build wrote `work_statements` in is read as one
/// without them: no file is damaged, and none is changed.
#[test]
fn the_statements_an_earlier_build_wrote_are_passed_over() {
    let Some(world) = World::new("work_statements", None) else {
        return;
    };
    let dir = world.ledger.join("work_statements/v1/e1");
    fs::create_dir_all(&dir).expect("the directory is made");
    let file = dir.join("e1000000.json");
    fs::write(&file, "{\"state\":\"done\"}").expect("the statement is written");

    world.json(&["report"]);
    world.json(&["links"]);
    let works = world.works();
    for member in ["damaged_files", "place_damaged_files", "work_damaged_files"] {
        assert_eq!(works.end[member], json!({"count": 0, "files": []}));
    }
    let run = world.run(&["export", "--format", "json"], b"");
    assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""));
    assert_eq!(
        fs::read_to_string(&file).expect("the statement is there"),
        "{\"state\":\"done\"}"
    );
}

/// ADR-145, REQ-40, REQ-56: the id of a piece of work is the same in the lines
/// of the calls, in `work status` and in `tokenprobe.works`; the members of a
/// line of a work and of a commit are these and no other, no figure and no
/// state among them; the end of the document counts its lines.
#[test]
fn the_document_of_works_counts_its_lines_and_names_the_work_as_every_output_does() {
    let Some(world) = World::new("works_document", None) else {
        return;
    };
    world.in_work("w-made", PROMPTS[0]);
    world.json(&["work", "declare", "w-declared", "--label", "later"]);
    world.json(&["work", "start", "w-open", "--session", SESSION]);
    let commit = world.repo.on_main.as_str();
    world.keep(vec![sighting(
        &run_of(None),
        TOOLS[0],
        printing(&[commit]),
        adding(1, &[commit]),
    )]);
    let works = world.works();

    assert_eq!(works.header["v"], 1);
    assert_eq!(works.header["format"], "tokenprobe.works");
    assert_eq!(works.end["works"], works.works.len());
    assert_eq!(works.end["commits"], works.commits.len());
    let ids: Vec<&Value> = works.works.iter().map(|line| &line["work"]).collect();
    assert_eq!(ids, ["w-declared", "w-made", "w-open"]);
    let members = |value: &Value| -> Vec<String> {
        value
            .as_object()
            .expect("an object")
            .keys()
            .cloned()
            .collect()
    };
    for line in &works.works {
        assert_eq!(members(line), ["kind", "label", "marks", "open", "work"]);
    }
    assert_eq!(
        members(works.commit(commit)),
        ["commit", "kind", "link", "made_by", "work"]
    );
    assert_eq!(works.work("w-declared")["label"], "later");
    assert_eq!(works.work("w-open")["open"], true);
    assert_eq!(works.work("w-made")["open"], false);

    let status = world.json(&["work", "status", "--session", SESSION]);
    assert_eq!(status["open"]["work"], "w-open");
    let run = world.run(&["export", "--format", "json"], b"");
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert!(run.stdout.contains(r#""work":"w-made""#), "{}", run.stdout);
}

/// The place of a commit its own placement put in no work: `placed_none`
/// with the basis `stated`.
fn placed_none_stated() -> Value {
    json!({"part": "outside", "reason": "placed_none", "basis": "stated"})
}

/// The place of a commit whose own placements are not one chain.
fn own_placement_broken() -> Value {
    json!({"part": "outside", "reason": "placement_broken", "subject": "commit"})
}

/// ADR-114, ADR-110: a commit no link places is placed by its own work
/// placement. The ledger holds the transcripts alone, with no sighting. Its
/// line has no link and no maker, `by` is `placement` and `over` null, and
/// `late` is the placement sent; an estimate ties it by `estimate`, and one
/// placed in none says so with its basis. A withdraw leaves no line.
#[test]
fn a_commit_with_no_link_is_placed_by_its_own_work_placement() {
    let Some(world) = World::new("commit_no_link", None) else {
        return;
    };
    world.json(&["work", "declare", "w-stated"]);
    world.json(&["work", "declare", "w-estimated"]);
    let repo = &world.repo;
    world.place_commit(&repo.on_main, &["--work", "w-stated"], "stated");
    world.place_commit(&repo.dropped, &["--work", "w-estimated"], "estimate");
    world.place_commit(&repo.wip, &["--none"], "stated");

    let works = world.works();
    assert_eq!(works.commits.len(), 3, "{:?}", works.commits);
    for (commit, basis, part) in [
        (&repo.on_main, "stated", groups("w-stated", "record")),
        (&repo.dropped, "estimate", groups("w-estimated", "estimate")),
        (&repo.wip, "stated", placed_none_stated()),
    ] {
        let line = works.commit(commit);
        assert_eq!(line["link"], Value::Null);
        assert_eq!(line["made_by"], json!([]));
        assert_eq!(
            without_late(&line["work"], Some(basis)),
            decided(part, "placement", Value::Null, Value::Null, Value::Null)
        );
    }

    world.place_commit(&repo.wip, &["--withdraw"], "stated");
    let works = world.works();
    assert!(
        works
            .commits
            .iter()
            .all(|line| line["commit"] != repo.wip.as_str()),
        "{:?}",
        works.commits
    );
}

/// ADR-114, ADR-111: a linked commit's own work placement. Where its makers
/// put it in a piece of work it stays there, by `makers`, and `beside` says
/// whether its own last placement agrees, differs (another piece of work, or
/// none) or is broken, with the word of the chain. Where its makers put it in
/// none (`maker_not_in_span`), its own placement decides, by `placement` over
/// the makers' reason: a piece of work, `placed_none` with its basis, or
/// `placement_broken` of the subject `commit`.
#[test]
fn a_linked_commits_own_placement_is_told_beside_its_makers_work_and_decides_where_they_give_none()
{
    let Some(world) = World::new("commit_linked_placed", None) else {
        return;
    };
    world.in_work("w-1", PROMPTS[0]);
    world.in_work("w-2", PROMPTS[1]);
    let run = run_of(None);
    let made = world.repo.on_main.clone();
    let printed = world.repo.dropped.clone();
    world.keep(vec![
        sighting(
            &run,
            TOOLS[0],
            printing(&[made.as_str()]),
            adding(1, &[made.as_str()]),
        ),
        // Printed only: no maker in its span.
        sighting(
            &run,
            TOOLS[1],
            printing(&[printed.as_str()]),
            adding(2, &[]),
        ),
    ]);
    let over = json!({"reason": "maker_not_in_span"});

    // No placement of their own: their makers decide.
    let works = world.works();
    assert_eq!(works.commit(&made)["work"], in_work("w-1", "record"));
    assert_eq!(works.commit(&printed)["work"], outside("maker_not_in_span"));

    // The makers' piece of work again: it agrees and decides nothing. Where
    // the makers give none, the placement decides, over their reason.
    let mut made_files = world.place_commit(&made, &["--work", "w-1"], "stated");
    let mut printed_files = world.place_commit(&printed, &["--work", "w-2"], "stated");
    let works = world.works();
    let line = works.commit(&made);
    assert_eq!(line["link"], "record");
    assert_eq!(makers(line), [TOOLS[0]]);
    assert_eq!(
        without_late(&line["work"], Some("stated")),
        decided(
            groups("w-1", "record"),
            "makers",
            Value::Null,
            json!("agrees"),
            Value::Null
        )
    );
    let line = works.commit(&printed);
    assert_eq!(line["link"], "estimate");
    assert_eq!(
        without_late(&line["work"], Some("stated")),
        decided(
            groups("w-2", "record"),
            "placement",
            over.clone(),
            Value::Null,
            Value::Null
        )
    );

    // Another piece of work, then none: the makers' piece of work stays and
    // `beside` says it differs; the commit the makers gave none is in none by
    // its own placement.
    made_files.extend(world.place_commit(&made, &["--work", "w-2"], "stated"));
    made_files.extend(world.place_commit(&made, &["--none"], "stated"));
    printed_files.extend(world.place_commit(&printed, &["--none"], "stated"));
    let works = world.works();
    assert_eq!(
        without_late(&works.commit(&made)["work"], Some("stated")),
        decided(
            groups("w-1", "record"),
            "makers",
            Value::Null,
            json!("differs"),
            Value::Null
        )
    );
    let line = works.commit(&printed);
    assert_eq!(
        without_late(&line["work"], Some("stated")),
        decided(
            placed_none_stated(),
            "placement",
            over.clone(),
            Value::Null,
            Value::Null
        )
    );

    // A placement file of each that cannot be read: the chain of each is
    // broken. The makers' piece of work stays, `beside` says broken with the
    // word of the chain, and no placement is written; the other is in none
    // with `placement_broken` of the subject `commit`.
    assert!(!made_files.is_empty() && !printed_files.is_empty());
    fs::write(&made_files[0], "{").expect("a placement file is damaged");
    fs::write(&printed_files[0], "{").expect("a placement file is damaged");
    let works = world.works();
    assert_eq!(
        without_late(&works.commit(&made)["work"], None),
        decided(
            groups("w-1", "record"),
            "makers",
            Value::Null,
            json!("broken"),
            json!("unread")
        )
    );
    assert_eq!(
        without_late(&works.commit(&printed)["work"], None),
        decided(
            own_placement_broken(),
            "placement",
            over,
            Value::Null,
            Value::Null
        )
    );
    assert_eq!(works.end["place_damaged_files"]["count"], 2);
}

// ---- a document that writes a time says its form --------------------------------------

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

/// ADR-136: a document that writes a moment states the form with the sentence
/// of the export, as `conventions.time`, in its one object or in its header.
#[test]
fn every_json_document_that_writes_a_time_states_its_form_as_the_export_does() {
    let Some(world) = World::new("times_stated", None) else {
        return;
    };
    world.in_work("w-made", PROMPTS[0]);
    let commit = world.repo.on_main.as_str();
    world.keep(vec![
        sighting(
            &run_of(None),
            TOOLS[0],
            printing(&[commit]),
            adding(1, &[commit]),
        ),
        // A call with no id is named by the moment it was seen at.
        unidentified(&run_of(None), printing(&[world.repo.wip.as_str()])),
    ]);
    world.place_commit(&world.repo.dropped, &["--work", "w-made"], "stated");

    // Each command, and whether it writes a moment here.
    let commands: [(&[&str], bool); 22] = [
        (&["export", "--format", "json"], true),
        (&["classes", "--template", "conventional", "--sorted"], true),
        (&["work", "export"], true),
        (&["label", "--session", SESSION, "fix"], true),
        (&["work", "start", "w-next", "--session", SESSION], true),
        (&["work", "status", "--session", SESSION], false),
        (&["work", "stop", "--session", SESSION], true),
        (&["work", "declare", "w-declared"], false),
        (&["import", "records"], false),
        (&["report"], false),
        (&["reconcile"], false),
        (&["setup", "--print"], false),
        (&["links"], true),
        (
            &["correct", "not-made", commit, "--session", SESSION],
            false,
        ),
        (&["chart", "list"], false),
        (
            &["chart", "derive", "mine", "--use", "--writer", "me"],
            true,
        ),
        (&["chart", "log"], true),
        (&["chart", "use", "conventional", "--writer", "me"], false),
        (&["account", "list"], false),
        (&["account", "show", "fix"], false),
        (
            &[
                "account", "retire", "fix", "--chart", "mine", "--writer", "me",
            ],
            true,
        ),
        (&["chart", "new", "empty", "--writer", "me"], true),
        // `chart export` is not here: it writes a file for `chart import`, whose
        // form is documented as a file format, its times included.
    ];
    let mut sentence = None;
    for (arguments, writes) in commands {
        let mut all = vec!["--json"];
        all.extend_from_slice(arguments);
        let run = world.run(&all, b"");
        // `reconcile` answers with 1 where the two paths do not agree.
        assert!(
            matches!(run.code, Some(0 | 1)),
            "{arguments:?}: {}",
            run.stderr
        );
        let values: Vec<Value> = serde_json::Deserializer::from_str(&run.stdout)
            .into_iter()
            .collect::<Result<_, _>>()
            .expect("JSON");
        let counted: usize = values.iter().map(moments).sum();
        if writes {
            assert!(counted > 0, "{arguments:?} writes no moment");
        }
        let stated = &values[0]["conventions"]["time"];
        let sentence = sentence.get_or_insert_with(|| stated.clone());
        assert!(sentence.is_string(), "{sentence}");
        if counted > 0 {
            assert_eq!(stated, sentence, "{arguments:?} does not state the form");
        }
    }
}
